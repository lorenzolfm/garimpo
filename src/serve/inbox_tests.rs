type InboxClient =
    crate::proto::loops_service_client::LoopsServiceClient<tonic::transport::Channel>;

pub(super) struct Bench {
    pub(super) analyses: crate::serve::analyses_tests::Bench,
    pub(super) inbox: InboxClient,
}

impl Bench {
    pub(super) async fn start() -> Self {
        let analyses = Box::pin(crate::serve::analyses_tests::Bench::start()).await;
        let inbox = InboxClient::connect(analyses.served.grpc_url.clone()).await.unwrap();
        analyses
            .signals
            .client
            .batch_execute(
                "INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
                     installation_id, default_branch, visibility, trusted_authors_only,
                     trusted_authors, allow_forks, default_labels, enabled, created_at, updated_at)
                 VALUES (uuidv7(), 'elsewhere', 'acme', 'elsewhere', 987654, 1, 'main', 'private',
                     false, '{}', false, '{}', true, now(), now())",
            )
            .await
            .unwrap();
        Self { analyses, inbox }
    }

    pub(super) fn pool(&self) -> &database::Pool {
        &self.analyses.signals.pool
    }

    pub(super) fn client(&self) -> &tokio_postgres::Client {
        &self.analyses.signals.client
    }

    pub(super) async fn track(&self, tracker: &FakeTracker) -> features::fixes::tracking::Tracked {
        let tracking = features::fixes::tracking::follow(self.pool(), tracker);
        let budget = database::Budget::of(features::fixes::tracking::TRANSACTIONS_MAX);
        database::within(budget, tracking).await.unwrap()
    }
}

#[derive(Default)]
pub(super) struct FakeOpener {
    pub(super) fails: Option<features::insights::IssueOpenError>,
    pub(super) is_slow: bool,
    pub(super) opened: std::sync::Mutex<Vec<(String, String)>>,
}

impl features::insights::IssueOpener for FakeOpener {
    fn details_base_url(&self) -> Option<&str> {
        Some("https://garimpo.test/")
    }

    fn answer_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
        answer: features::insights::IssueAnswer<'a>,
    ) -> features::insights::Answering<'a> {
        assert_eq!(*issue_number, 7);
        let said = match answer {
            features::insights::IssueAnswer::Comment(text) => {
                ("comment".to_owned(), text.to_owned())
            },
            features::insights::IssueAnswer::Reopen => ("reopen".to_owned(), String::new()),
        };
        self.opened.lock().unwrap().push(said);
        Box::pin(std::future::ready(Ok(())))
    }

    fn open_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        title: &'a str,
        body: &'a str,
        labels: &'a [String],
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::insights::OpenedIssue,
                        features::insights::IssueOpenError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            assert_eq!(labels, ["garimpo-insight"]);
            if self.is_slow {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            if let Some(error) = &self.fails {
                return Err(error.clone());
            }
            self.opened.lock().unwrap().push((title.to_owned(), body.to_owned()));
            Ok(features::insights::OpenedIssue {
                number: 7.try_into().unwrap(),
                url: format!("https://github.com/{}/{}/issues/7", owner.as_str(), repo.as_str()),
            })
        })
    }
}

pub(super) struct FakeTracker(Result<features::fixes::tracking::TrackedIssue, ()>);

impl FakeTracker {
    pub(super) fn saw(
        is_open: bool,
        closed_by: Option<features::fixes::tracking::PullRequestState>,
    ) -> Self {
        let closed_by = closed_by
            .map(|state| features::fixes::tracking::ClosingPullRequest {
                merge: None,
                number: 8.try_into().unwrap(),
                state,
            })
            .into_iter()
            .collect();
        Self(Ok(features::fixes::tracking::TrackedIssue { is_open, closed_by }))
    }
}

impl features::fixes::tracking::IssueTracker for FakeTracker {
    fn track_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> features::fixes::tracking::Tracking<'a> {
        assert_eq!(*issue_number, 7);
        let answer =
            self.0.clone().map_err(|()| features::insights::IssueFetchError::new("GitHub is down"));
        Box::pin(std::future::ready(answer))
    }
}

pub(super) const DOWN: &str = "00000000000000d1";
pub(super) const SLOW: &str = "00000000000000d2";

const FILE: &str = "UPDATE insights SET github_issue_number = 7";

const CLOSE: &str = "UPDATE sentinel_findings SET state = 'closed_completed',
    issue_repo = 'acme/elo', issue_number = 1, issue_url = 'https://github.com/acme/elo/issues/1',
    issue_created_at = now(), issue_updated_at = now()";

const CLOSED_EARLIER: &str = "UPDATE sentinel_outcomes SET happened_at = now() - INTERVAL '2 days'";

const DOWN_TITLE: &str = "The public site of elo can't be reached";

pub(super) async fn add_alert(bench: &Bench, fingerprint: &str, alertname: &str) {
    let evidence = serde_json::json!({
        "kind": "alert", "alertname": alertname, "labels": [], "summary": null,
        "description": null, "generator_url": null, "starts_at": "2026-12-01T08:00:00Z",
    });
    bench
        .client()
        .execute(
            "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity, title,
                 state, hold_reason, evidence_json, first_seen, last_seen, absent_sweeps,
                 updated_at)
             VALUES ($1::text, 'grafana-alerts', 'alert', 'elo', 'warning', $2::text, 'held',
                 'today''s suggestions are used up', $3::text::jsonb, now() - INTERVAL '2 hours',
                 now(), 0, now())",
            &[&fingerprint, &alertname, &evidence.to_string()],
        )
        .await
        .unwrap();
}

pub(super) async fn add_insight(bench: &Bench, title: &str, fingerprint: &str) -> String {
    let row = bench
        .client()
        .query_one(
            "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric,
                 scope_kind, title, action, evidence_json, options_json, confidence, rank_score,
                 baseline_value, baseline_window_start, baseline_window_end,
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs,
                 state, created_at, updated_at)
             SELECT uuidv7(), id, 'metrics', $2::text, 'run_duration_p95', 'project', $1::text,
                 'Warm the cache', '{}', '[]', 0.5, 7.0, 240.0, now() - INTERVAL '30 days',
                 now() - INTERVAL '1 day', 60, 0.1, 7, 50, 'open', now(), now()
               FROM projects WHERE slug = 'elo'
             RETURNING id",
            &[&title, &fingerprint],
        )
        .await
        .unwrap();
    row.get::<_, i64>(0).to_string()
}

pub(super) fn asks(tray: crate::proto::InboxTray) -> crate::proto::ListInboxRequest {
    crate::proto::ListInboxRequest { tray: tray.into(), ..Default::default() }
}

pub(super) async fn list(
    bench: &Bench,
    request: crate::proto::ListInboxRequest,
) -> Result<crate::proto::ListInboxResponse, tonic::Status> {
    let request = bench.analyses.with_session(request);
    Ok(bench.inbox.clone().list_inbox(request).await?.into_inner())
}

async fn count(bench: &Bench) -> (u32, bool) {
    let request = bench.analyses.with_session(crate::proto::CountActNowRequest {});
    let found = bench.inbox.clone().count_act_now(request).await.unwrap().into_inner();
    (found.problems, found.is_partial)
}

async fn set_grade(
    bench: &Bench,
    kind: crate::proto::InboxKind,
    id: &str,
    grade: crate::proto::InboxGrade,
) -> Result<crate::proto::SetInboxGradeResponse, tonic::Status> {
    let item = crate::proto::InboxRef { kind: kind.into(), id: id.to_owned() };
    let request = crate::proto::SetInboxGradeRequest { item: Some(item), grade: grade.into() };
    let request = bench.analyses.with_session(request);
    Ok(bench.inbox.clone().set_inbox_grade(request).await?.into_inner())
}

fn titles(rows: &[crate::proto::InboxRow]) -> Vec<&str> {
    rows.iter().map(|row| row.title.as_str()).collect()
}

#[tokio::test]
async fn the_inbox_lists_findings_and_insights_and_pins_what_is_critical() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    add_alert(&bench, SLOW, "Slow requests").await;
    add_insight(&bench, "Slow clippy", "metrics:slowest-check:clippy").await;
    add_insight(&bench, "Slow again", &format!("metrics:sentinel:{SLOW}")).await;
    add_insight(&bench, "It has no finding", "metrics:sentinel:00000000000000d9").await;

    let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
    assert_eq!((inbox.needs_you, inbox.in_flight, inbox.snoozed, inbox.done), (3, 0, 0, 0));
    assert_eq!(titles(&inbox.act_now), [DOWN_TITLE]);
    assert_eq!(inbox.act_now[0].reason, "A public site is down.");
    let pinned = &inbox.act_now[0].members[0];
    assert_eq!(pinned.note, "today's suggestions are used up");
    assert_eq!(
        (pinned.project_slug.as_str(), pinned.state()),
        ("elo", crate::proto::InboxState::Held)
    );
    let cards: Vec<_> =
        inbox.groups.iter().map(|group| (group.name.as_str(), titles(&group.rows))).collect();
    assert_eq!(
        cards,
        [("CI and delivery", vec!["Slow clippy"]), ("Performance", vec!["elo: Slow requests"]),]
    );
    let repeated = &inbox.groups[1].rows[0];
    assert_eq!(repeated.members.len(), 1, "nobody started the insight that repeats the finding");
    assert_eq!((inbox.missing.len(), inbox.is_cut, inbox.sentinel_paused), (0, false, false));
    assert_eq!(count(&bench).await, (1, false));

    let only_insights = crate::proto::ListInboxRequest {
        kind: crate::proto::InboxKind::Insight.into(),
        grouping: crate::proto::InboxGrouping::Project.into(),
        ..asks(crate::proto::InboxTray::NeedsYou)
    };
    let found = list(&bench, only_insights).await.unwrap();
    assert_eq!((found.needs_you, found.act_now_total), (1, 1));
    assert_eq!(found.groups[0].key, "project:elo");

    let anonymous = bench.inbox.clone().count_act_now(crate::proto::CountActNowRequest {}).await;
    assert_eq!(anonymous.unwrap_err().code(), tonic::Code::Unauthenticated);
    for refused in [
        crate::proto::ListInboxRequest::default(),
        crate::proto::ListInboxRequest {
            search: "a".repeat(201),
            ..asks(crate::proto::InboxTray::Done)
        },
    ] {
        let refused = list(&bench, refused).await.unwrap_err();
        assert_eq!(refused.code(), tonic::Code::InvalidArgument);
    }
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_source_that_fails_is_named_and_the_others_still_show() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    add_insight(&bench, "Slow clippy", "metrics:slowest-check:clippy").await;
    let hide = async |table: &str| {
        let sql = format!("ALTER TABLE {table} RENAME TO {table}_gone");
        bench.client().batch_execute(&sql).await.unwrap();
    };
    let sentinel = database::types::inbox::CheckSource::Sentinel;
    let failing = features::checks::failed(bench.pool(), sentinel, "Grafana is down");
    database::within(database::Budget::of(1), failing).await;
    let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
    assert_eq!((inbox.needs_you, inbox.act_now_total), (2, 1));
    hide("sentinel_findings").await;
    let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
    assert_eq!(inbox.missing().collect::<Vec<_>>(), [crate::proto::InboxKind::Finding]);
    assert_eq!((inbox.needs_you, inbox.act_now_total), (1, 0));
    assert_eq!(inbox.checks.len(), 1, "a missing source doesn't hide when it was last checked");
    assert_eq!(count(&bench).await, (0, true));
    hide("source_checks").await;
    let unknown = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await;
    assert!(unknown.is_err(), "garimpo doesn't say that it never checked when it can't know");
    bench
        .client()
        .batch_execute("ALTER TABLE source_checks_gone RENAME TO source_checks")
        .await
        .unwrap();
    hide("insights").await;
    assert!(list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.is_err());
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_person_changes_a_grade_and_the_scorecard_counts_it() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    let insight = add_insight(&bench, "Slow clippy", "metrics:slowest-check:clippy").await;
    let low = crate::proto::InboxGrade::Low;
    let critical = crate::proto::InboxGrade::Critical;
    let by_rules = crate::proto::InboxGrade::Unspecified;
    let finding = crate::proto::InboxKind::Finding;

    let lowered = set_grade(&bench, finding, DOWN, low).await.unwrap();
    assert_eq!(lowered.grade(), low);
    assert_eq!(lowered.reason, "Someone graded it Low. By the rules it's Critical.");
    assert_eq!(count(&bench).await, (0, false));
    let kind = crate::proto::InboxKind::Insight;
    assert_eq!(set_grade(&bench, kind, &insight, critical).await.unwrap().grade(), critical);
    assert_eq!(count(&bench).await, (1, false));

    let config = "[sentinel]\ndefault_repo = \"acme/ops\"\ndefault_visibility = \"private\"\n\
                  console_url = \"https://garimpo.test\"\n\
                  [[alert_probe]]\nname = \"grafana-alerts\"\n";
    let config = std::sync::Arc::new(sentinel::config::parse(config).unwrap());
    let studying = features::sentinel::learning::study(bench.pool(), config, Vec::new());
    let study = database::within(database::Budget::of(1), studying).await.unwrap();
    assert_eq!(study.scorecard.regrades, sentinel::learn::Regrades { up: 0, down: 1 });
    assert_eq!(study.scorecard.probes[0].regrades.down, 1);

    assert_eq!(set_grade(&bench, finding, DOWN, by_rules).await.unwrap().grade(), critical);
    assert_eq!(count(&bench).await, (2, false));
    let sql = "SELECT count(*) FROM inbox_regrades WHERE finding_fingerprint = $1::text";
    let kept: i64 = bench.client().query_one(sql, &[&DOWN]).await.unwrap().get(0);
    assert_eq!(kept, 2, "each change is kept");
    let sql = "SELECT count(*) FROM admin_logs WHERE method LIKE '%SetInboxGrade%'";
    let logged: i64 = bench.client().query_one(sql, &[]).await.unwrap().get(0);
    assert_eq!(logged, 3);

    for (kind, id, code) in [
        (finding, SLOW, tonic::Code::NotFound),
        (finding, "nope", tonic::Code::InvalidArgument),
        (crate::proto::InboxKind::Insight, "999999", tonic::Code::NotFound),
        (crate::proto::InboxKind::Insight, "-1", tonic::Code::InvalidArgument),
        (crate::proto::InboxKind::Unspecified, DOWN, tonic::Code::InvalidArgument),
    ] {
        assert_eq!(set_grade(&bench, kind, id, low).await.unwrap_err().code(), code, "{id}");
    }
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn grading_an_insight_that_follows_a_finding_grades_the_finding() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    let insight = add_insight(&bench, "Site down", &format!("metrics:sentinel:{DOWN}")).await;
    bench.client().execute(FILE, &[]).await.unwrap();
    assert_eq!(count(&bench).await, (1, false));
    let low = crate::proto::InboxGrade::Low;
    let lowered = set_grade(&bench, crate::proto::InboxKind::Insight, &insight, low).await.unwrap();
    assert_eq!(lowered.grade(), low);
    assert_eq!(count(&bench).await, (0, false));
    let inbox = list(&bench, asks(crate::proto::InboxTray::InFlight)).await.unwrap();
    assert_eq!((inbox.needs_you, inbox.in_flight), (0, 1));
    assert_eq!((inbox.groups[0].rows.len(), inbox.groups[0].rows[0].problems), (1, 1));
    let members = &inbox.groups[0].rows[0].members;
    assert_eq!(members.len(), 2);
    assert!(members.iter().all(|item| item.grade() == low && item.chosen_grade() == low));
    let sql = "SELECT count(*) FROM inbox_regrades WHERE finding_fingerprint = $1::text";
    let kept: i64 = bench.client().query_one(sql, &[&DOWN]).await.unwrap().get(0);
    assert_eq!(kept, 1);
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_closed_finding_that_nobody_sees_any_more_leaves_act_now() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    bench.client().execute(CLOSE, &[]).await.unwrap();
    assert_eq!(count(&bench).await, (1, false), "it came back and its reopening is held");
    stop(&bench, "2 hours").await;
    assert_eq!(count(&bench).await, (0, false));
    let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
    assert_eq!((inbox.needs_you, inbox.act_now_total, inbox.done), (0, 0, 1));
    assert_eq!(titles(&inbox.stopped), [""; 0], "its fix worked, so it didn't stop on its own");

    bench.client().execute(CLOSED_EARLIER, &[]).await.unwrap();
    let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
    assert_eq!((inbox.needs_you, inbox.done), (0, 1));
    assert_eq!(titles(&inbox.stopped), [DOWN_TITLE], "it came back, and stopped again");
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_closed_finding_that_came_back_is_listed_until_it_stops_unless_it_is_muted() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, SLOW, "Slow requests").await;
    bench.client().execute(CLOSE, &[]).await.unwrap();
    bench.client().execute(CLOSED_EARLIER, &[]).await.unwrap();
    let shown = async |change: &str| {
        let sql = format!("UPDATE sentinel_findings SET {change}");
        bench.client().execute(&sql, &[]).await.unwrap();
        let state = async |tray: crate::proto::InboxTray| {
            let inbox = list(&bench, asks(tray)).await.unwrap();
            let row = inbox.groups.first().map(|group| group.rows[0].members[0].state());
            (row, inbox.stopped.len())
        };
        let (listed, stopped) = state(crate::proto::InboxTray::NeedsYou).await;
        (listed, stopped, state(crate::proto::InboxTray::Done).await.0)
    };
    let held = crate::proto::InboxState::Held;
    let missed = "first_seen = now() - INTERVAL '9 days', absent_sweeps = 6,
                  last_seen = now() - INTERVAL '30 minutes'";
    assert_eq!(shown(missed).await, (Some(held), 0, None), "it didn't stop yet");

    stop(&bench, "2 hours").await;
    let stopped = crate::proto::InboxState::Stopped;
    assert_eq!(shown("updated_at = now()").await, (None, 1, Some(stopped)));
    let often = "came_back_at = ARRAY[now() - INTERVAL '2 days', now() - INTERVAL '1 day']";
    assert_eq!(shown(often).await, (Some(held), 0, None));
    let muted = crate::proto::InboxState::Muted;
    let mute = "hold_reason = 'muted in sentinel.toml: noise'";
    assert_eq!(shown(mute).await, (None, 0, Some(muted)), "a rule mutes it");

    let nothing = sentinel::learn::Scorecard::measure(&[], &[], time::OffsetDateTime::UNIX_EPOCH);
    let digest = serde_json::json!({
        "kind": "digest", "week": "2026-W51", "scorecard": nothing, "flaky_tests": 0,
        "improvements": [],
    });
    let digest = format!("kind = 'digest', hold_reason = NULL, evidence_json = '{digest}'");
    let closed = crate::proto::InboxState::Closed;
    assert_eq!(shown(&digest).await, (None, 0, Some(closed)), "a person closed the summary");
    bench.analyses.signals.closer.close();
}

async fn stop(bench: &Bench, ago: &str) {
    let sql = "UPDATE sentinel_findings SET first_seen = now() - INTERVAL '9 days',
                   last_seen = now() - $1::text::interval, absent_sweeps = 2, stopped = TRUE";
    bench.client().execute(sql, &[&ago]).await.unwrap();
}

async fn come_back(bench: &Bench) {
    let sql = "UPDATE sentinel_findings SET last_seen = now(), absent_sweeps = 0";
    bench.client().execute(sql, &[]).await.unwrap();
}

#[tokio::test]
async fn a_finding_that_stopped_leaves_the_list_and_stays_in_its_own_group_for_a_day() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    let shown = async || {
        let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
        assert_eq!(inbox.stopped_total, u32::try_from(inbox.stopped.len()).unwrap());
        (inbox.needs_you, inbox.act_now_total, inbox.done, inbox.stopped)
    };
    let (needs_you, act_now, done, stopped) = shown().await;
    assert_eq!((needs_you, act_now, done, stopped.len()), (1, 1, 0, 0));
    assert_eq!(count(&bench).await, (1, false));

    stop(&bench, "2 hours").await;
    let (needs_you, act_now, done, stopped) = shown().await;
    assert_eq!((needs_you, act_now, done), (0, 0, 1));
    assert_eq!(count(&bench).await, (0, false));
    assert_eq!(titles(&stopped), [DOWN_TITLE]);
    let member = &stopped[0].members[0];
    assert_eq!((member.state(), member.comebacks), (crate::proto::InboxState::Stopped, 0));
    let (started, ended) = (member.started_at.unwrap(), member.stopped_at.unwrap());
    assert!(started.seconds < ended.seconds, "it says when it started and stopped");

    stop(&bench, "25 hours").await;
    let (needs_you, _, done, stopped) = shown().await;
    assert_eq!((needs_you, done, stopped.len()), (0, 1, 0));
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_finding_that_keeps_coming_back_stays_in_the_list_and_says_how_often() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, SLOW, "Slow requests").await;
    let shown = async || {
        let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
        let listed = inbox.groups.first().map(|group| group.rows[0].members[0].clone());
        (listed, inbox.stopped.first().map(|row| row.members[0].comebacks))
    };
    stop(&bench, "2 hours").await;
    come_back(&bench).await;
    let (listed, stopped) = shown().await;
    let once = listed.unwrap();
    assert_eq!((once.comebacks, once.stopped_at, stopped), (1, None, None));
    stop(&bench, "2 hours").await;
    assert_eq!(shown().await, (None, Some(1)), "once can be a coincidence");

    come_back(&bench).await;
    stop(&bench, "2 hours").await;
    let (listed, stopped) = shown().await;
    let often = listed.unwrap();
    assert_eq!(stopped, None);
    assert_eq!((often.state(), often.comebacks), (crate::proto::InboxState::Held, 2));
    assert_eq!(often.note, "it stopped for now, but it keeps coming back");
    assert!(often.stopped_at.is_some());
    assert_eq!(count(&bench).await, (0, false));

    let older = "UPDATE sentinel_findings
                 SET came_back_at = ARRAY[now() - INTERVAL '8 days', now() - INTERVAL '1 day']";
    bench.client().execute(older, &[]).await.unwrap();
    assert_eq!(shown().await, (None, Some(1)), "only the last 7 days count");
    come_back(&bench).await;
    let sql = "SELECT cardinality(came_back_at) FROM sentinel_findings";
    let kept: i32 = bench.client().query_one(sql, &[]).await.unwrap().get(0);
    assert_eq!(kept, 2, "what is older than 7 days goes when it comes back");
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn act_now_counts_what_the_inbox_pins_when_a_followed_finding_is_muted() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    add_insight(&bench, "Site down", &format!("metrics:sentinel:{DOWN}")).await;
    let mute = "UPDATE sentinel_findings SET state = 'muted', hold_reason = NULL,
                    mute_reason = 'known'";
    bench.client().execute(mute, &[]).await.unwrap();
    bench.client().execute(FILE, &[]).await.unwrap();
    let inbox = list(&bench, asks(crate::proto::InboxTray::InFlight)).await.unwrap();
    assert_eq!((inbox.in_flight, inbox.done, inbox.act_now_total), (1, 1, 1));
    assert_eq!(count(&bench).await, (inbox.act_now_total, false));
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn a_finding_starts_again_after_three_sweeps_or_a_day_without_it() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    let restarted = async |last_seen: &str, absent: i32| {
        let reset = "UPDATE sentinel_findings SET first_seen = now() - INTERVAL '9 days',
                         last_seen = now() - $1::text::interval, absent_sweeps = $2::int";
        let client = bench.client();
        client.execute(reset, &[&last_seen, &absent]).await.unwrap();
        let sql = "UPDATE sentinel_findings SET active_since = first_seen";
        client.execute(sql, &[]).await.unwrap();
        let sql = "UPDATE sentinel_findings SET last_seen = now(), absent_sweeps = 0
                   RETURNING active_since = last_seen";
        client.query_one(sql, &[]).await.unwrap().get::<_, bool>(0)
    };
    assert!(!restarted("1 hour", 0).await);
    assert!(!restarted("1 hour", 2).await);
    assert!(restarted("1 hour", 3).await);
    assert!(!restarted("23 hours", 0).await);
    assert!(restarted("25 hours", 0).await);
    stop(&bench, "2 hours").await;
    let sql = "UPDATE sentinel_findings SET last_seen = now(), absent_sweeps = 0
               RETURNING active_since = last_seen AND NOT stopped
                   AND cardinality(came_back_at) = 1";
    let again: bool = bench.client().query_one(sql, &[]).await.unwrap().get(0);
    assert!(again, "a finding that stopped after two missed sweeps starts again too");
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn an_open_copy_leaves_the_inbox_and_started_or_answered_ones_stay_in_their_tray() {
    let bench = Box::pin(Bench::start()).await;
    add_alert(&bench, DOWN, "PublicSiteDown").await;
    let add_copy = async |change: &str| {
        let copy = add_insight(&bench, "Site down", &format!("metrics:sentinel:{DOWN}")).await;
        let sql = format!("UPDATE insights SET {change} WHERE id = {copy}");
        bench.client().batch_execute(&sql).await.unwrap();
        let inbox = list(&bench, asks(crate::proto::InboxTray::Done)).await.unwrap();
        let shown: Vec<_> = inbox
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .flat_map(|row| &row.members)
            .map(crate::proto::InboxMember::state)
            .collect();
        ((inbox.needs_you, inbox.in_flight, inbox.done), shown)
    };
    assert_eq!(add_copy("title = title").await, ((1, 0, 0), vec![]));
    bench.client().execute("DELETE FROM insights", &[]).await.unwrap();
    let expired = "state = 'dismissed', expiry_reason = 'The inbox shows its finding.'";
    assert_eq!(add_copy(expired).await, ((1, 0, 0), vec![]));
    let answered = vec![crate::proto::InboxState::Dismissed];
    assert_eq!(add_copy("state = 'dismissed'").await, ((1, 0, 1), answered));
    bench.client().execute("DELETE FROM insights", &[]).await.unwrap();
    let started = add_copy("github_issue_number = 7").await;
    assert_eq!(started, ((0, 1, 0), vec![]), "the finding follows its started copy");
    assert_eq!(count(&bench).await, (1, false));
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn the_inbox_names_the_source_whose_sweep_fails_until_it_works_again() {
    let bench = Box::pin(Bench::start()).await;
    let sweep = async || {
        let days = features::insights::BaselineDays::DEFAULT;
        let sweeping = features::insights::suggest::sweep_all_projects(bench.pool(), days);
        let most = features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX;
        Box::pin(database::within(database::Budget::of(most), sweeping)).await
    };
    let checks = async || {
        let inbox = list(&bench, asks(crate::proto::InboxTray::NeedsYou)).await.unwrap();
        inbox.checks.into_iter().next()
    };
    let rename = async |from: &str, to: &str| {
        let sql = format!("ALTER TABLE {from} RENAME TO {to}");
        bench.client().batch_execute(&sql).await.unwrap();
    };
    assert_eq!(checks().await, None, "nothing was checked yet");
    sweep().await.unwrap();
    let worked = checks().await.unwrap();
    assert_eq!(worked.source(), crate::proto::InboxCheckSource::Insights);
    assert_eq!(worked.failure, None);

    rename("workers", "workers_gone").await;
    assert!(sweep().await.is_err());
    let failing = checks().await.unwrap();
    assert_eq!(failing.checked_at, worked.checked_at);
    assert_ne!(failing.failure.unwrap().error, "");
    rename("workers_gone", "workers").await;
    sweep().await.unwrap();
    let again = checks().await.unwrap();
    assert_eq!(again.failure, None);
    assert_ne!(again.checked_at, worked.checked_at);
    bench.analyses.signals.closer.close();
}

#[tokio::test]
async fn list_source_checks_requires_auth_and_reads_only_source_checks() {
    let bench = Box::pin(Bench::start()).await;
    let anonymous =
        bench.inbox.clone().list_source_checks(crate::proto::ListSourceChecksRequest {}).await;
    assert_eq!(anonymous.unwrap_err().code(), tonic::Code::Unauthenticated);

    let list_checks = async || {
        let request = bench.analyses.with_session(crate::proto::ListSourceChecksRequest {});
        bench.inbox.clone().list_source_checks(request).await.unwrap().into_inner().checks
    };
    assert_eq!(list_checks().await, []);

    let sentinel = database::types::inbox::CheckSource::Sentinel;
    let worked = features::checks::worked(bench.pool(), features::checks::Success::Insights);
    database::within(database::Budget::of(1), worked).await;
    let failing = features::checks::failed(bench.pool(), sentinel, "Grafana timed out");
    database::within(database::Budget::of(1), failing).await;

    for table in ["sentinel_findings", "insights"] {
        let sql = format!("ALTER TABLE {table} RENAME TO {table}_gone");
        bench.client().batch_execute(&sql).await.unwrap();
    }

    let checks = list_checks().await;
    assert_eq!(checks.len(), 2);
    let insights = checks
        .iter()
        .find(|check| check.source() == crate::proto::InboxCheckSource::Insights)
        .expect("insights check is returned");
    assert!(insights.checked_at.is_some());
    assert_eq!(insights.failure, None);

    let sentinel_check = checks
        .iter()
        .find(|check| check.source() == crate::proto::InboxCheckSource::Sentinel)
        .expect("sentinel check is returned");
    let failure = sentinel_check.failure.as_ref().expect("sentinel failure is returned");
    assert_eq!(failure.error, "Grafana timed out");
    assert!(failure.since.is_some());
    bench.analyses.signals.closer.close();
}
