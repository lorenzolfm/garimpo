type Harness = crate::serve::sentinel_tests::SentinelHarness;
type Shown = crate::proto::get_inbox_item_response::Start;

const CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"
console_url = "https://garimpo.test"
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

    async fn start_at(alerts: &[(&str, &str, &str)], now: time::OffsetDateTime) -> Self {
        let alerts = crate::serve::sentinel_tests::alerts_json(alerts);
        let harness = Harness::start_at(CONFIG, alerts, now).await;
        let token = crate::serve::sentinel_tests::mint_full_admin_token(&harness.pool).await;
        Self { harness, token }
    }

    fn signed<T>(&self, message: T) -> tonic::Request<T> {
        crate::serve::sentinel_tests::with_admin_bearer(message, &self.token)
    }

    async fn get(&self, item: crate::proto::InboxRef) -> crate::proto::GetInboxItemResponse {
        let request = self.signed(crate::proto::GetInboxItemRequest { item: Some(item) });
        self.harness.inbox_client.clone().get_inbox_item(request).await.unwrap().into_inner()
    }

    async fn list(&self, tray: crate::proto::InboxTray) -> crate::proto::ListInboxResponse {
        let request = crate::proto::ListInboxRequest { tray: tray.into(), ..Default::default() };
        let request = self.signed(request);
        self.harness.inbox_client.clone().list_inbox(request).await.unwrap().into_inner()
    }

    async fn unmute(&self, item: crate::proto::InboxRef) -> Result<(), tonic::Status> {
        let request = self.signed(crate::proto::UnmuteInboxItemRequest { item: Some(item) });
        self.harness.inbox_client.clone().unmute_inbox_item(request).await.map(drop)
    }

    async fn mute(&self, item: crate::proto::InboxRef) {
        let archive = self.signed(crate::proto::ArchiveInboxItemRequest {
            item: Some(item),
            reason: crate::proto::InboxArchiveReason::Expected.into(),
            note: String::new(),
        });
        self.harness.inbox_client.clone().archive_inbox_item(archive).await.unwrap();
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
    let opener = crate::serve::inbox_tests::FakeOpener::default();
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
        .inbox_client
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
async fn a_failed_fix_takes_a_comment_but_no_reopening_while_its_finding_is_under_way() {
    let mut watched = Watched::start(&[("PoolEmpty", "payroll", "critical")]).await;
    let fingerprint = watched.harness.sweep().await.actions[0].fingerprint.clone();
    let copy = watched.add_copy(&fingerprint).await;
    let sql = watched.harness.sql().await;
    sql.execute("UPDATE insights SET github_issue_number = 7", &[]).await.unwrap();
    let insight: database::types::InsightId = copy.id.parse::<i64>().unwrap().try_into().unwrap();
    let id = features::inbox::item::ItemId::Insight(insight);
    let pool = &watched.harness.pool;
    let problem = sentinel::check::Proposal {
        title: "Pods".to_owned(),
        source: sentinel::check::Source::Metrics,
        query: "up".to_owned(),
        comparison: sentinel::config::Comparison::Above,
        threshold: 0.0,
    };
    let checks = vec![problem.into_check(15)];
    let plan = sentinel::check::Plan::new(checks, sentinel::check::Deploy::Merge);
    let opening = features::fixes::acts::open(pool, id.clone(), &plan, None, None);
    let watched_from_now = database::within(database::Budget::of(1), opening).await.unwrap();
    assert_eq!(watched_from_now, features::fixes::acts::OpenOutcome::Opened);
    let judging = pool.write(async move |connection| {
        let of = database::queries::inbox::Item::Insight(insight);
        let watch = database::queries::fixes::watches_of(connection, &of).await?.remove(0);
        let reason = "Still reported.".to_owned().try_into().unwrap();
        let verdict = database::types::fixes::FixVerdict::NotFixed;
        database::queries::fixes::judge(connection, watch.id, verdict, &reason).await
    });
    assert!(database::within(database::Budget::of(1), judging).await.unwrap());
    assert!(watched.get(copy.clone()).await.fix.unwrap().can_reopen);

    let file = "UPDATE sentinel_findings SET state = 'open', hold_reason = NULL,
        issue_repo = 'acme/ops', issue_number = 3,
        issue_url = 'https://github.com/acme/ops/issues/3', issue_created_at = now(),
        issue_updated_at = now()";
    sql.execute(file, &[]).await.unwrap();
    assert!(!watched.get(copy).await.fix.unwrap().can_reopen);
    let opener = crate::serve::inbox_tests::FakeOpener::default();
    let answer = async |answer| {
        let around =
            features::inbox::detail::Around { config: None, base_url: None, can_file: true };
        let answering =
            features::fixes::acts::answer(pool, Some(&opener), around, id.clone(), answer, None);
        Box::pin(database::within(database::Budget::of(2), answering)).await.unwrap()
    };
    assert_eq!(
        answer(features::fixes::acts::Answer::Reopen).await,
        features::fixes::acts::AnswerOutcome::NotNow(features::inbox::problem::STARTED)
    );
    let commented = answer(features::fixes::acts::Answer::Comment).await;
    assert!(
        matches!(commented, features::fixes::acts::AnswerOutcome::Answered { .. }),
        "{commented:?}"
    );
    let said = opener.opened.lock().unwrap().clone();
    assert_eq!(said.iter().map(|(kind, _)| kind.as_str()).collect::<Vec<_>>(), ["comment"]);
    watched.harness.stop().await;
}

fn planned_while_muted(
    fingerprint: &str,
    now: time::OffsetDateTime,
) -> features::sentinel::CommitSweepInput {
    let evidence = serde_json::json!({
        "kind": "alert", "alertname": "PoolEmpty", "labels": [], "summary": null,
        "description": null, "generator_url": null, "starts_at": "2026-12-01T08:00:00Z",
    });
    let finding = sentinel::finding::Finding::from_parts(
        sentinel::fingerprint::Fingerprint::parse(fingerprint).unwrap(),
        sentinel::config::ProbeName::parse("alerts").unwrap(),
        sentinel::finding::ProbeKind::Alert,
        sentinel::finding::Subject::from_label(Some("payroll")),
        sentinel::finding::Severity::Critical,
        "PoolEmpty",
        None,
        serde_json::from_value(evidence).unwrap(),
    );
    let hold = sentinel::triage::Hold::MutedInLedger { reason: "expected".to_owned() };
    features::sentinel::CommitSweepInput {
        ledger_started_at: now,
        limits: sentinel::budget::Limits {
            per_hour: 1,
            per_day: 1,
            per_repo_per_hour: 1,
            per_repo_per_day: 1,
        },
        withdraw_after: time::Duration::HOUR,
        quiet_after: time::Duration::DAY,
        ledger: Vec::new(),
        active_items: vec![features::sentinel::PlannedActiveItem {
            finding,
            grade: sentinel::grade::Grade::Critical,
            decision: features::sentinel::PlannedActiveDecision::Held { hold, entry: None },
            explanation: None,
        }],
        quiet_items: Vec::new(),
        coverage: features::sentinel::Coverage::Sweep {
            started_at: now,
            slow: false,
            unswept_probes: Vec::new(),
        },
        over: Vec::new(),
        study: None,
    }
}

#[tokio::test]
async fn a_sweep_that_began_before_the_unmute_does_not_hold_the_finding_as_muted() {
    let mut watched = Watched::start(&[("PoolEmpty", "payroll", "critical")]).await;
    let fingerprint = watched.harness.sweep().await.actions[0].fingerprint.clone();
    let item = finding(&fingerprint);
    let commit = async || {
        let committing = watched.harness.pool.write(async |connection| {
            let input = planned_while_muted(&fingerprint, connection.now().get());
            features::sentinel::commit_plan(connection, &input).await
        });
        match Box::pin(database::within(database::Budget::of(1), committing)).await.unwrap() {
            features::sentinel::CommitPlanOutcome::Committed(plan) => plan.actions.len(),
            features::sentinel::CommitPlanOutcome::Paused => panic!("nobody paused it"),
        }
    };
    watched.mute(item.clone()).await;
    assert_eq!(commit().await, 1, "it is still muted, and the plan says so");
    assert!(watched.get(item.clone()).await.can_unmute);

    watched.unmute(item.clone()).await.unwrap();
    assert_eq!(commit().await, 0);
    let member = watched.get(item).await.member.unwrap();
    assert_eq!(member.state(), crate::proto::InboxState::Held);
    assert_eq!(member.note, "someone unmuted it, and the next sweep decides");
    watched.harness.stop().await;
}

#[tokio::test]
async fn an_unmuted_finding_waits_for_the_next_sweep_and_stops_counting_as_refused() {
    let mid_week = crate::serve::sentinel_tests::mid_week();
    let mut watched = Watched::start_at(&[("PoolEmpty", "payroll", "critical")], mid_week).await;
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

    watched.mute(item.clone()).await;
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
    let swept = watched.harness.sweep().await.tally.unwrap();
    assert_eq!((swept.opened, swept.held), (1, 0));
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
    assert_eq!(suggested.title, "payroll: Pool empty");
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
