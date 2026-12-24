type Harness = crate::serve::sentinel_tests::SentinelHarness;
type Shown = crate::proto::get_inbox_item_response::Start;

const CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"
garimpo_url = "https://garimpo.test"
default_visibility = "private"
max_suggestions_per_day = 1

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;

const PROJECT: &str = "INSERT INTO projects (public_id, slug, github_owner, github_repo,
        github_repo_id, installation_id, default_branch, visibility, trusted_authors_only,
        trusted_authors, allow_forks, default_labels, enabled, created_at, updated_at)
    VALUES (uuidv7(), 'ops', 'acme', 'ops', 1001, 42, 'main', 'private', false, '{}', false, '{}',
        true, now(), now())";

const COPY: &str = "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
        scope_kind, title, action, evidence_json, options_json, confidence, rank_score,
        baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count,
        threshold_ratio, reflect_window_days, reflect_min_runs, state, created_at, updated_at)
    SELECT uuidv7(), id, 'metrics', $1::text, 'run_duration_p95', 'project',
        'Resolve metric regression: it fires', 'Look at it', '{}', '[]', 0.5, 7.0, 240.0,
        now() - INTERVAL '30 days', now() - INTERVAL '1 day', 60, 0.1, 7, 50, 'open', now(), now()
      FROM projects RETURNING id";

struct Watched {
    harness: Harness,
    token: String,
}

impl Watched {
    async fn start(alerts: &[(&str, &str, &str)]) -> Self {
        let alerts = crate::serve::sentinel_tests::alerts_json(alerts);
        let harness = Harness::start(CONFIG, alerts).await;
        let token = crate::serve::sentinel_tests::mint_full_admin_token(&harness.pool).await;
        Self { harness, token }
    }

    fn signed<T>(&self, message: T) -> tonic::Request<T> {
        crate::serve::sentinel_tests::with_admin_bearer(message, &self.token)
    }

    async fn get(&self, item: crate::proto::InboxRef) -> crate::proto::GetInboxItemResponse {
        let request = self.signed(crate::proto::GetInboxItemRequest { item: Some(item) });
        self.harness.loops_client.clone().get_inbox_item(request).await.unwrap().into_inner()
    }

    async fn list(&self, tray: crate::proto::InboxTray) -> crate::proto::ListInboxResponse {
        let request = crate::proto::ListInboxRequest { tray: tray.into(), ..Default::default() };
        let request = self.signed(request);
        self.harness.loops_client.clone().list_inbox(request).await.unwrap().into_inner()
    }

    async fn unmute(&self, item: crate::proto::InboxRef) -> Result<(), tonic::Status> {
        let request = self.signed(crate::proto::UnmuteInboxItemRequest { item: Some(item) });
        self.harness.loops_client.clone().unmute_inbox_item(request).await.map(drop)
    }

    async fn add_copy(&self, fingerprint: &str) -> crate::proto::InboxRef {
        let client = self.harness.sql().await;
        client.execute(PROJECT, &[]).await.unwrap();
        let copied = format!("metrics:sentinel:{fingerprint}");
        let id: i64 = client.query_one(COPY, &[&copied]).await.unwrap().get(0);
        crate::proto::InboxRef { kind: crate::proto::InboxKind::Insight.into(), id: id.to_string() }
    }
}

fn finding(fingerprint: &str) -> crate::proto::InboxRef {
    let kind = crate::proto::InboxKind::Finding.into();
    crate::proto::InboxRef { kind, id: fingerprint.to_owned() }
}

#[tokio::test]
async fn nobody_starts_a_problem_again_that_an_old_copy_already_started() {
    let mut watched = Watched::start(&[("PoolEmpty", "payroll", "critical")]).await;
    let fingerprint = watched.harness.sweep().await.actions[0].fingerprint.clone();
    let copy = watched.add_copy(&fingerprint).await;

    let shown = watched.get(copy.clone()).await;
    assert_eq!(shown.covering_fingerprint.as_deref(), Some(fingerprint.as_str()));
    let Some(Shown::BlockedReason(reason)) = shown.start else { panic!("{:?}", shown.start) };
    assert_eq!(reason, "The inbox shows its Sentinel finding instead. Start that one.");
    let id: database::types::InsightId = copy.id.parse::<i64>().unwrap().try_into().unwrap();
    let opener = crate::serve::loops_tests::FakeOpener::default();
    let handoff = features::insights::handoff_insight_to_github(
        &watched.harness.pool,
        Some(&opener),
        id,
        None,
    );
    let refused = database::within(database::Budget::of(1), handoff).await.unwrap();
    assert_eq!(refused, features::insights::HandoffInsightOutcome::NotOpenOrAlreadyFiled);
    let shown = watched.get(finding(&fingerprint)).await;
    let Some(Shown::Ready(ready)) = shown.start else { panic!("{:?}", shown.start) };
    assert_eq!(shown.same_problem, []);

    let sql = watched.harness.sql().await;
    sql.execute("UPDATE insights SET github_issue_number = 7", &[]).await.unwrap();
    let shown = watched.get(finding(&fingerprint)).await;
    let Some(Shown::BlockedReason(reason)) = &shown.start else { panic!("{:?}", shown.start) };
    assert_eq!(reason, features::inbox::problem::STARTED);
    let other = &shown.same_problem[0];
    assert_eq!((other.item.as_ref(), other.is_under_way), (Some(&copy), true));
    let followed = watched.get(copy.clone()).await;
    assert_eq!(followed.covering_fingerprint, None);
    assert_eq!(followed.same_problem[0].item, Some(finding(&fingerprint)));
    assert!(!followed.same_problem[0].is_under_way);

    let suggestion = watched.harness.detail(&fingerprint).await.suggestion.unwrap();
    let refused = watched.harness.file(&fingerprint, Some(suggestion.digest)).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    let refused = watched
        .harness
        .loops_client
        .clone()
        .start_inbox_item(watched.signed(crate::proto::StartInboxItemRequest {
            item: Some(finding(&fingerprint)),
            text: Some(crate::proto::InboxText {
                title: "Again".to_owned(),
                body: "A second start.".to_owned(),
            }),
            digest: ready.digest,
            ..Default::default()
        }))
        .await
        .unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    assert_eq!(watched.harness.mocks.github_writes(), []);

    sql.execute("UPDATE insights SET state = 'dismissed'", &[]).await.unwrap();
    let shown = watched.get(finding(&fingerprint)).await;
    assert!(matches!(shown.start, Some(Shown::Ready(_))), "{:?}", shown.start);
    assert_eq!(shown.same_problem.len(), 1, "the dismissed copy keeps its history");
    assert_eq!(watched.get(copy).await.covering_fingerprint, None);
    watched.harness.stop().await;
}

#[tokio::test]
async fn an_unmuted_finding_waits_for_the_next_sweep_and_stops_counting_as_refused() {
    let mut watched = Watched::start(&[("PoolEmpty", "payroll", "critical")]).await;
    let fingerprint = watched.harness.sweep().await.actions[0].fingerprint.clone();
    let item = finding(&fingerprint);
    let refused = watched.unmute(item.clone()).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    let missing = watched.unmute(finding("00000000000000ff")).await.unwrap_err();
    assert_eq!(missing.code(), tonic::Code::NotFound);
    let insight =
        crate::proto::InboxRef { kind: crate::proto::InboxKind::Insight.into(), id: "1".into() };
    let wrong = watched.unmute(insight).await.unwrap_err();
    assert_eq!(wrong.code(), tonic::Code::InvalidArgument);

    let archive = watched.signed(crate::proto::ArchiveInboxItemRequest {
        item: Some(item.clone()),
        reason: crate::proto::InboxArchiveReason::Expected.into(),
        note: String::new(),
    });
    watched.harness.loops_client.clone().archive_inbox_item(archive).await.unwrap();
    assert!(watched.get(item.clone()).await.can_unmute);
    let opinions = async || {
        let config = std::sync::Arc::new(sentinel::config::parse(CONFIG).unwrap());
        let pool = &watched.harness.pool;
        let studying = features::sentinel::learning::study(pool, config, Vec::new());
        let study = database::within(database::Budget::of(1), studying).await.unwrap();
        (study.scorecard.opinions.expected, study.scorecard.total.dismissed)
    };
    assert_eq!(opinions().await, (1, 1));

    watched.unmute(item.clone()).await.unwrap();
    assert_eq!(opinions().await, (0, 0));
    let shown = watched.get(item.clone()).await;
    let member = shown.member.unwrap();
    assert_eq!(member.state(), crate::proto::InboxState::Held);
    assert_eq!(member.note, "someone unmuted it, and the next sweep decides");
    assert!(!shown.can_unmute);
    assert!(shown.events.iter().any(|event| event.title == "Unmuted" && event.is_by_person));
    let sql = "SELECT count(*) FROM admin_logs WHERE method LIKE '%UnmuteInboxItem%'";
    let logged: i64 = watched.harness.sql().await.query_one(sql, &[]).await.unwrap().get(0);
    assert!(logged > 0);

    let critical = "UPDATE sentinel_actions SET grade = NULL WHERE kind = 'open'";
    watched.harness.sql().await.execute(critical, &[]).await.unwrap();
    watched.harness.sql().await.execute(YESTERDAY, &[]).await.unwrap();
    assert_eq!(watched.harness.sweep().await.tally.unwrap().opened, 1);
    watched.harness.stop().await;
}

const YESTERDAY: &str = "UPDATE sentinel_actions SET created_at = created_at - INTERVAL '2 days',
    completed_at = completed_at - INTERVAL '2 days'";

#[tokio::test]
async fn a_critical_finding_is_suggested_after_less_urgent_ones_used_up_the_day() {
    let slow = ("SlowRequests", "api", "warning");
    let down = ("PublicSiteDown", "web", "critical");
    let mut watched = Watched::start(&[slow, ("Latency", "api", "warning")]).await;
    let first = watched.harness.sweep().await.tally.unwrap();
    assert_eq!((first.opened, first.held), (1, 1));
    let alerts = [slow, down, ("PublicSiteDown", "docs", "critical")];
    watched.harness.mocks.set_alerts(crate::serve::sentinel_tests::alerts_json(&alerts));
    let second = watched.harness.sweep().await.tally.unwrap();
    assert_eq!(second.opened, 1, "one Critical finding passes, and the limit holds the other");
    let budget = watched.harness.status().await.budget.unwrap();
    assert_eq!((budget.suggested_last_day, budget.max_per_day), (2, 1));
    assert_eq!((budget.critical_last_hour, budget.critical_last_day), (1, 1));
    assert_eq!(watched.harness.mocks.github_writes(), []);
    watched.harness.stop().await;
}

#[tokio::test]
async fn the_last_sweep_keeps_its_plan_and_a_failing_one_is_named_with_its_reason() {
    let alerts = [("PoolEmpty", "payroll", "critical"), ("SlowRequests", "api", "warning")];
    let mut watched = Watched::start(&alerts).await;
    assert_eq!(watched.harness.status().await.last_sweep, None);
    watched.harness.sweep().await;
    let report = watched.harness.status().await.last_sweep.unwrap();
    assert_eq!((report.findings_observed, report.probe_failures), (2, 0));
    assert_eq!((report.steps_total, report.steps.len()), (2, 2));
    let suggested = &report.steps[0];
    assert_eq!(suggested.decided(), crate::proto::SentinelDecided::Suggested);
    assert!(suggested.title.contains("PoolEmpty"), "{}", suggested.title);
    let held = &report.steps[1];
    assert_eq!(held.decided(), crate::proto::SentinelDecided::Held);
    assert!(held.reason.as_ref().unwrap().contains("suggestions"), "{:?}", held.reason);
    let checks = watched.list(crate::proto::InboxTray::NeedsYou).await.checks;
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].source(), crate::proto::InboxCheckSource::Sentinel);
    assert_eq!(checks[0].failure, None);

    watched.harness.mocks.set_github_refuses(true);
    let sweeping = watched.harness.client.sweep_now(crate::proto::SweepNowRequest {}).await;
    assert_eq!(sweeping.unwrap_err().code(), tonic::Code::Unavailable);
    let failing = watched.list(crate::proto::InboxTray::NeedsYou).await.checks;
    assert_eq!(failing[0].checked_at, checks[0].checked_at);
    assert_ne!(failing[0].failure.as_ref().unwrap().error, "");
    assert_eq!(watched.harness.status().await.last_sweep, Some(report), "its last plan stays");

    let reason = database::types::NonEmptyText::try_from("a move".to_owned()).unwrap();
    let pausing = features::sentinel::suggestions::pause(&watched.harness.pool, reason);
    database::within(database::Budget::of(1), pausing).await.unwrap();
    watched.harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap_err();
    let paused = watched.list(crate::proto::InboxTray::NeedsYou).await;
    assert!(paused.sentinel_paused);
    assert_eq!(paused.checks, failing, "a pause isn't a failure");
    watched.harness.stop().await;
}
