const ALERTS_CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"
default_visibility = "private"

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;

const HOURLY_CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"
default_visibility = "private"

[[log_probe]]
name = "error-logs"
datasource_uid = "loki"
selector = '{namespace="default"}'
window_minutes = 60
"#;

const MANY_ERRORS: &str = r#"{"status":"success","data":{"resultType":"vector","result":[
    {"metric":{"service_name":"web"},"value":[1765000000,"900"]}
]}}"#;

const OPEN: crate::proto::SentinelActionKind = crate::proto::SentinelActionKind::Open;

fn with_policy(line: &str) -> String {
    ALERTS_CONFIG.replacen("[sentinel]\n", &format!("[sentinel]\n{line}\n"), 1)
}

async fn age_findings(db: &tokio_postgres::Client, minutes: i32) {
    let sql = "UPDATE sentinel_findings SET first_seen = now() - INTERVAL '9 days',
                   last_seen = now() - make_interval(mins => $1)";
    db.execute(sql, &[&minutes]).await.unwrap();
}

async fn age_suggestions(db: &tokio_postgres::Client) {
    let sql = "UPDATE sentinel_actions SET created_at = created_at - INTERVAL '2 hours',
                   explained_at = explained_at - INTERVAL '2 hours'";
    db.execute(sql, &[]).await.unwrap();
}

async fn day_used(harness: &mut crate::serve::sentinel_tests::SentinelHarness) -> u32 {
    harness.status().await.budget.unwrap().suggested_last_day
}

#[tokio::test]
async fn a_finding_that_stops_gives_its_place_in_the_day_to_a_held_one_and_no_model_call_back() {
    let alerts = |name| crate::serve::sentinel_tests::alerts_json(&[(name, "db", "warning")]);
    let config = with_policy("max_suggestions_per_day = 1");
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(&config, alerts("DiskFull")).await;
    let stops = harness.sweep().await.actions[0].fingerprint.clone();
    harness.suggestion(&stops, OPEN).await;
    let db = harness.sql().await;
    db.execute("UPDATE sentinel_actions SET explained_at = created_at", &[]).await.unwrap();
    age_suggestions(&db).await;

    harness.mocks.set_alerts(alerts("PoolEmpty"));
    let held = harness.sweep().await;
    assert_eq!((held.tally.unwrap().held, held.actions.len()), (1, 1));
    let waits = held.actions[0].fingerprint.clone();
    let reason = harness.detail(&waits).await.finding.unwrap().hold_reason.unwrap();
    assert_eq!(reason, "today's suggestions are used up");
    assert!(harness.detail(&stops).await.suggestion.is_some(), "it was missed once");
    assert_eq!(day_used(&mut harness).await, 1);

    db.execute(
        "UPDATE sentinel_findings SET first_seen = now() - INTERVAL '9 days',
             last_seen = now() - INTERVAL '59 minutes' WHERE fingerprint = $1::text",
        &[&stops],
    )
    .await
    .unwrap();
    harness.sweep().await;
    assert!(harness.detail(&stops).await.suggestion.is_some(), "it was seen less than 1 h ago");
    db.execute(
        "UPDATE sentinel_findings SET last_seen = now() - INTERVAL '1 hour'
         WHERE fingerprint = $1::text",
        &[&stops],
    )
    .await
    .unwrap();
    harness.sweep().await;
    let stopped = harness.detail(&stops).await;
    assert_eq!(stopped.suggestion, None);
    let withdrawn = stopped
        .actions
        .iter()
        .find(|action| action.status == i32::from(crate::proto::SentinelActionStatus::Withdrawn))
        .unwrap();
    assert_eq!(withdrawn.reason.as_deref(), Some("the finding stopped before anyone acted"));
    assert_eq!(day_used(&mut harness).await, 0);

    assert_eq!(harness.sweep().await.tally.unwrap().opened, 1);
    harness.suggestion(&waits, OPEN).await;
    assert_eq!(day_used(&mut harness).await, 1);
    let history = features::sentinel::load_history(&harness.pool);
    let history = database::within(database::Budget::of(1), history).await.unwrap();
    assert_eq!(history.suggested.len(), 2);
    assert_eq!(history.explained_at.len(), 1, "a model call isn't given back");
    assert_eq!(harness.mocks.github_writes(), []);
    harness.stop().await;
}

#[tokio::test]
async fn a_finding_that_comes_and_goes_still_counts_for_the_hour() {
    let alerts = crate::serve::sentinel_tests::alerts_json(&[("DiskFull", "db", "warning")]);
    let config = with_policy("max_suggestions_per_hour = 2");
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(&config, alerts.clone()).await;
    let db = harness.sql().await;
    for round in 1..=2 {
        harness.mocks.set_alerts(alerts.clone());
        assert_eq!(harness.sweep().await.tally.unwrap().opened, 1, "round {round}");
        harness.mocks.set_alerts("[]".to_owned());
        harness.sweep().await;
        age_findings(&db, 60).await;
        harness.sweep().await;
        assert_eq!(harness.status().await.waiting, 0, "round {round}");
        let budget = harness.status().await.budget.unwrap();
        assert_eq!((budget.suggested_last_hour, budget.suggested_last_day), (round, 0));
    }
    harness.mocks.set_alerts(alerts);
    let held = harness.sweep().await;
    assert_eq!(held.tally.unwrap().held, 1);
    let detail = harness.detail(&held.actions[0].fingerprint).await;
    let reason = detail.finding.unwrap().hold_reason.unwrap();
    assert_eq!(reason, "this hour's suggestions are used up");
    let sql = "SELECT cardinality(came_back_at), stopped FROM sentinel_findings";
    let row = db.query_one(sql, &[]).await.unwrap();
    assert_eq!((row.get::<_, i32>(0), row.get::<_, bool>(1)), (2, false));
    harness.stop().await;
}

#[tokio::test]
async fn an_hourly_probe_keeps_its_suggestion_over_one_gap_and_loses_it_after_two() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(HOURLY_CONFIG, "[]".to_owned()).await;
    let db = harness.sql().await;
    let an_hour_later = async || {
        let sql = "UPDATE sentinel_control SET slow_swept_at = slow_swept_at - INTERVAL '1 hour'";
        db.execute(sql, &[]).await.unwrap();
        let sql = "UPDATE sentinel_findings SET first_seen = now() - INTERVAL '9 days',
                       last_seen = last_seen - INTERVAL '1 hour'";
        db.execute(sql, &[]).await.unwrap();
    };
    harness.mocks.set_loki(MANY_ERRORS.to_owned());
    assert!(Box::pin(harness.sweep_on_schedule()).await.unwrap().slow);
    let sql = "SELECT fingerprint::text FROM sentinel_findings";
    let fingerprint: String = db.query_one(sql, &[]).await.unwrap().get(0);
    let first = harness.suggestion(&fingerprint, OPEN).await;

    harness.mocks.set_loki(crate::serve::sentinel_tests::NO_LOG_LINES.to_owned());
    an_hour_later().await;
    assert!(Box::pin(harness.sweep_on_schedule()).await.unwrap().slow);
    for _ in 0..3 {
        assert!(!Box::pin(harness.sweep_on_schedule()).await.unwrap().slow);
    }
    let gap = harness.detail(&fingerprint).await;
    assert_eq!(gap.finding.unwrap().absent_sweeps, 1, "only a slow sweep reads this probe");
    assert_eq!(gap.suggestion.unwrap().id, first.id);

    harness.mocks.set_loki(MANY_ERRORS.to_owned());
    an_hour_later().await;
    assert!(Box::pin(harness.sweep_on_schedule()).await.unwrap().slow);
    let seen = harness.detail(&fingerprint).await;
    assert_eq!(seen.finding.unwrap().absent_sweeps, 0);
    assert_eq!(seen.suggestion.unwrap().id, first.id);

    harness.mocks.set_loki(crate::serve::sentinel_tests::NO_LOG_LINES.to_owned());
    for missed in 1..=2 {
        an_hour_later().await;
        assert!(Box::pin(harness.sweep_on_schedule()).await.unwrap().slow);
        let waits = harness.detail(&fingerprint).await.suggestion.is_some();
        assert_eq!(waits, missed < 2, "missed {missed}");
    }
    harness.stop().await;
}

#[tokio::test]
async fn a_suggestion_to_reopen_is_withdrawn_when_the_finding_stops_again() {
    let alerts = crate::serve::sentinel_tests::alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(ALERTS_CONFIG, alerts).await;
    let fingerprint = harness.sweep().await.actions[0].fingerprint.clone();
    harness.press(&fingerprint, OPEN).await;
    harness.wait_for_state(&fingerprint, crate::proto::SentinelFindingState::Open).await;
    harness.mocks.set_issue_state(1, "closed", Some("completed"));
    assert_eq!(harness.sweep().await.tally.unwrap().reopened, 1);
    harness.suggestion(&fingerprint, crate::proto::SentinelActionKind::Reopen).await;

    harness.mocks.set_alerts("[]".to_owned());
    harness.sweep().await;
    age_findings(&harness.sql().await, 90).await;
    harness.sweep().await;
    let stopped = harness.detail(&fingerprint).await;
    assert_eq!(stopped.suggestion, None);
    let closed = crate::proto::SentinelFindingState::ClosedCompleted;
    assert_eq!(stopped.finding.unwrap().state, i32::from(closed));
    harness.stop().await;
}

#[tokio::test]
async fn a_commit_counts_the_notes_that_were_made_since_the_plan() {
    let alerts = [("DiskFull", "db", "warning"), ("PoolEmpty", "db", "warning")];
    let alerts = crate::serve::sentinel_tests::alerts_json(&alerts);
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(ALERTS_CONFIG, alerts).await;
    let raised = harness.sweep().await.actions;
    assert_eq!(raised.len(), 2);
    for action in &raised {
        harness.press(&action.fingerprint, OPEN).await;
        let open = crate::proto::SentinelFindingState::Open;
        harness.wait_for_state(&action.fingerprint, open).await;
    }
    let db = harness.sql().await;
    age_findings(&db, 2 * 24 * 60).await;
    let sql = "UPDATE sentinel_findings SET absent_sweeps = 2, stopped = TRUE";
    db.execute(sql, &[]).await.unwrap();
    let sql = "UPDATE sentinel_actions SET created_at = created_at - INTERVAL '2 days'";
    db.execute(sql, &[]).await.unwrap();

    let mut quieted = Vec::new();
    for action in &raised {
        let fingerprint = action.fingerprint.parse().unwrap();
        let committing = harness.pool.write(async move |connection| {
            let row = database::queries::sentinel::get_finding(connection, &fingerprint);
            let input = one_note(&row.await?.unwrap(), connection.now().get());
            features::sentinel::commit_plan(connection, &input).await
        });
        match Box::pin(database::within(database::Budget::of(1), committing)).await.unwrap() {
            features::sentinel::CommitPlanOutcome::Committed(plan) => {
                quieted.push((plan.tally.quieted, plan.tally.held));
            },
            features::sentinel::CommitPlanOutcome::Paused => panic!("nobody paused it"),
        }
    }
    assert_eq!(quieted, [(1, 0), (0, 1)], "the first note used up the limit of 1");
    harness.stop().await;
}

fn one_note(
    row: &database::queries::sentinel::SentinelFinding,
    now: time::OffsetDateTime,
) -> features::sentinel::CommitSweepInput {
    let fingerprint = sentinel::fingerprint::Fingerprint::parse(row.fingerprint.as_str()).unwrap();
    let issue = row.issue_link().unwrap();
    let number = u64::try_from(*issue.reference.number).unwrap();
    let probe = sentinel::config::ProbeName::parse(row.probe.as_str()).unwrap();
    let snapshot = sentinel::ledger::IssueSnapshot {
        repo: &sentinel::config::Repo::parse(issue.reference.repo.as_str()).unwrap(),
        number,
        url: &issue.reference.url,
        author: "garimpo",
        body: &sentinel::ledger::marker(fingerprint, &probe),
        has_label: true,
        is_pull_request: false,
        state: "open",
        state_reason: None,
        created_at: issue.created_at,
        updated_at: issue.updated_at,
    };
    let write = features::sentinel::suggestions::SentinelWrite {
        audience: sentinel::render::Audience::Public,
        write: features::sentinel::SentinelWritePayload::Quiet {
            repo: issue.reference.repo.as_str().to_owned(),
            number,
            body: "It stopped.".to_owned(),
            close: false,
        },
    };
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
        active_items: Vec::new(),
        quiet_items: vec![features::sentinel::PlannedQuietItem {
            last_seen: row.last_seen,
            fingerprint,
            decision: features::sentinel::PlannedQuietDecision::Quiet {
                entry: Box::new(sentinel::ledger::entry(&snapshot, "garimpo").unwrap()),
                write: Box::new(write),
            },
        }],
        coverage: features::sentinel::Coverage::Sweep {
            started_at: now,
            slow: false,
            unswept_probes: Vec::new(),
        },
        over: Vec::new(),
        study: None,
    }
}
