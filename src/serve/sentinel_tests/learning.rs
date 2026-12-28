const RESTARTS_CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"
default_visibility = "private"
max_suggestions_per_hour = 10
max_suggestions_per_repo_per_hour = 10

[[metric_probe]]
name = "restarts"
title = "{subject} restarts"
datasource_uid = "mimir"
promql = "sum by (app) (restarts)"
op = ">"
threshold = 3
severity = "warning"
subject_label = "app"
"#;

const BUILDER: &str = "
    INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
        installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
        allow_forks, default_labels, enabled, created_at, updated_at)
    VALUES (uuidv7(), 'sample', 'acme', 'ops', 1001, 42, 'main', 'private', false,
        '{}', false, '{}', true, now(), now());
    INSERT INTO pairing_tokens (code_rule, token_sha256, labels, created_at, expires_at,
        consumed_at)
    VALUES ('any_run', decode(repeat('aa', 32), 'hex'), '{ci}', now(),
        now() + interval '1 hour', now());
    INSERT INTO workers (code_rule, name, paired_from_token_id, token_sha256, status, os, arch,
        cpu_cores, memory_mib, disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman,
        cap_docker, labels, max_concurrency, paused, accepting_work, created_at,
        last_heartbeat_at)
    SELECT 'any_run', 'builder', id, decode(repeat('bb', 32), 'hex'), 'online', 'linux',
        'x86_64', 4, 8192, 16384, true, true, true, false, '{ci}', 1, false, true, now(), now()
      FROM pairing_tokens;";

const CHECK_RUN: &str = "
    WITH run AS (
        INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
            version, created_at, started_at, finished_at, updated_at)
        SELECT uuidv7(), id, 'manual', 'refs/heads/main', repeat('a', 40), 'acme',
            $1::text::run_state, 1, now() - $2::int * interval '1 hour',
            now() - $2::int * interval '1 hour',
            now() - $2::int * interval '1 hour' + interval '1 minute', now()
          FROM projects RETURNING id, created_at, finished_at
    )
    INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch, required_labels,
        spec_json, state, attempt, max_attempts, worker_id, lease_id, summary_json, created_at,
        started_at, finished_at, updated_at)
    SELECT uuidv7(), run.id, 'test', 'step', '{}', 'x86_64', '{}', '{}', $1::text::job_state, 1, 1,
        workers.id, 1, '{}', run.created_at, run.created_at, run.finished_at, now()
      FROM run, workers RETURNING id";

fn mimir(values: &[(&str, u32)]) -> String {
    let result: Vec<_> = values
        .iter()
        .map(|(app, value)| {
            serde_json::json!({ "metric": { "app": app }, "value": [0, value.to_string()] })
        })
        .collect();
    let data = serde_json::json!({ "resultType": "vector", "result": result });
    serde_json::json!({ "status": "success", "data": data }).to_string()
}

impl crate::serve::sentinel_tests::SentinelHarness {
    async fn learning(&mut self) -> crate::proto::GetLearningResponse {
        self.client.get_learning(crate::proto::GetLearningRequest {}).await.unwrap().into_inner()
    }

    async fn decide(
        &mut self,
        change: &crate::proto::SentinelChange,
        decision: crate::proto::SentinelChangeDecision,
    ) -> Result<crate::proto::SentinelChange, tonic::Status> {
        self.client
            .decide_change(crate::proto::DecideChangeRequest {
                id: change.id,
                decision: decision.into(),
                digest: change.digest.clone(),
            })
            .await
            .map(|decided| decided.into_inner().change.unwrap())
    }

    async fn finding_of(&mut self, kind: crate::proto::SentinelProbeKind) -> Option<String> {
        let listed = self
            .client
            .list_findings(crate::proto::ListFindingsRequest::default())
            .await
            .unwrap()
            .into_inner();
        let found = listed.findings.into_iter().find(|finding| finding.kind == i32::from(kind));
        found.map(|finding| finding.fingerprint)
    }
}

#[tokio::test]
async fn sentinel_suggests_a_threshold_from_what_people_mute_and_can_take_it_back() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    let noise = [("a", 4), ("b", 4), ("c", 5), ("d", 5), ("e", 6)];
    harness.mocks.set_mimir(mimir(&noise));
    let raised = harness.sweep().await;
    assert_eq!(raised.tally.unwrap().opened, 5);
    assert_eq!(harness.learning().await.changes, []);
    for action in &raised.actions {
        let request = crate::proto::MuteRequest {
            fingerprint: action.fingerprint.clone(),
            reason: "normal here".to_owned(),
        };
        harness.client.mute(request).await.unwrap();
    }
    harness.sweep().await;

    let learned = harness.learning().await;
    let scorecard = learned.scorecard.unwrap();
    let total = scorecard.total.unwrap();
    assert_eq!((total.raised, total.dismissed, total.acted), (5, 5, 0));
    assert_eq!((total.precision, total.minutes_to_action), (Some(0.0), Some(0)));
    assert_eq!(scorecard.probes[0].probe, "restarts");
    let [change] = &learned.changes[..] else { panic!("{:?}", learned.changes) };
    assert_eq!(change.title, "Change the limit of “Restarts” from 3 to 6.1");
    assert!(change.file_text.as_deref().unwrap().contains("threshold = 6.1"));

    harness.mocks.set_mimir(mimir(&[("new", 5)]));
    assert_eq!(harness.sweep().await.findings_observed, 1, "a suggestion changes nothing");
    let changes = harness.learning().await.changes;
    let accept = crate::proto::SentinelChangeDecision::Accept;
    let stale = crate::proto::SentinelChange { digest: "0".repeat(64), ..changes[0].clone() };
    assert_eq!(harness.decide(&stale, accept).await.unwrap_err().code(), tonic::Code::Aborted);
    let accepted = harness.decide(&changes[0], accept).await.unwrap();
    assert_eq!(accepted.status, i32::from(crate::proto::SentinelChangeStatus::Accepted));
    let twice = harness.decide(&changes[0], accept).await.unwrap_err();
    assert_eq!(twice.code(), tonic::Code::FailedPrecondition);
    assert_eq!(harness.sweep().await.findings_observed, 0);

    let revert = crate::proto::SentinelChangeDecision::Revert;
    harness.decide(&accepted, revert).await.unwrap();
    assert_eq!(harness.sweep().await.findings_observed, 1);
    let after = harness.learning().await.changes;
    assert_eq!(after.len(), 1, "a reverted change is not suggested again: {after:?}");
    assert_eq!(after[0].status, i32::from(crate::proto::SentinelChangeStatus::Reverted));
    assert_eq!(harness.mocks.github_writes(), []);
    harness.stop().await;
}

#[tokio::test]
async fn old_suggestions_are_summed_up_once_and_the_week_ends_with_a_digest() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    harness.mocks.set_mimir(mimir(&[("a", 4)]));
    let fingerprint = harness.sweep().await.actions[0].fingerprint.clone();
    let digest = crate::proto::SentinelProbeKind::Digest;
    assert_eq!(harness.finding_of(digest).await, None);
    let db = harness.sql().await;
    db.execute("UPDATE sentinel_actions SET created_at = created_at - INTERVAL '15 days'", &[])
        .await
        .unwrap();
    harness.sweep().await;

    let weekly = harness.finding_of(digest).await.unwrap();
    let suggestion = harness.suggestion(&weekly, crate::proto::SentinelActionKind::Open).await;
    assert!(suggestion.title.unwrap().contains("Sentinel digest for "));
    assert!(suggestion.body.contains("1. Snooze 1 suggestion from “Restarts” for 30 days"));
    let change = harness.learning().await.changes.remove(0);
    assert_eq!(change.title, "Snooze 1 suggestion from “Restarts” for 30 days");
    assert_eq!(change.fingerprints, [fingerprint.as_str()]);

    let accept = crate::proto::SentinelChangeDecision::Accept;
    let accepted = harness.decide(&change, accept).await.unwrap();
    let snoozed = harness.detail(&fingerprint).await;
    assert_eq!(snoozed.suggestion, None);
    assert!(snoozed.finding.unwrap().snoozed_until.is_some());
    assert_eq!(harness.sweep().await.tally.unwrap().opened, 0);

    let revert = crate::proto::SentinelChangeDecision::Revert;
    harness.decide(&accepted, revert).await.unwrap();
    assert_eq!(harness.detail(&fingerprint).await.finding.unwrap().snoozed_until, None);
    assert_eq!(harness.sweep().await.tally.unwrap().opened, 1);
    harness.stop().await;
}

#[tokio::test]
async fn a_suggested_change_is_withdrawn_when_its_reason_is_gone() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    harness.mocks.set_mimir(mimir(&[("a", 4)]));
    let fingerprint = harness.sweep().await.actions[0].fingerprint.clone();
    let db = harness.sql().await;
    let refuse = "INSERT INTO sentinel_outcomes (fingerprint, outcome, happened_at)
        SELECT fingerprint, 'not_planned', now() - n * interval '1 day'
          FROM sentinel_findings, generate_series(1, 2) n";
    db.execute(refuse, &[]).await.unwrap();
    harness.sweep().await;
    let change = harness.learning().await.changes.remove(0);
    assert_eq!(change.title, "Mute “a restarted again and again”");
    db.execute("DELETE FROM sentinel_outcomes", &[]).await.unwrap();
    harness.sweep().await;
    assert_eq!(harness.learning().await.changes, []);

    db.execute(refuse, &[]).await.unwrap();
    harness.sweep().await;
    let change = harness.learning().await.changes.remove(0);
    harness.decide(&change, crate::proto::SentinelChangeDecision::Accept).await.unwrap();
    harness.sweep().await;
    let held = harness.detail(&fingerprint).await;
    assert_eq!(held.suggestion, None);
    let reason = held.finding.unwrap().hold_reason.unwrap();
    assert!(reason.contains("Mute a problem that people keep closing"), "{reason}");
    harness.stop().await;
}

#[tokio::test]
async fn a_test_that_fails_and_then_passes_on_the_same_commit_is_suggested_as_flaky() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    let db = harness.sql().await;
    db.batch_execute(BUILDER).await.unwrap();
    let failed: i64 = db.query_one(CHECK_RUN, &[&"failed", &3]).await.unwrap().get(0);
    db.execute(
        "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
         SELECT id, 0, 'stderr', convert_to($2::text, 'UTF8'), 0, started_at
           FROM jobs WHERE id = $1",
        &[&failed, &"        FAIL [   1.2s] (3/9) garimpo::serve shutdown::drains\n"],
    )
    .await
    .unwrap();
    let flaky = crate::proto::SentinelProbeKind::Flaky;
    assert_eq!(harness.sweep().await.probe_failures, 0);
    assert_eq!(harness.finding_of(flaky).await, None, "one failure proves nothing");
    db.query_one(CHECK_RUN, &[&"succeeded", &1]).await.unwrap();
    assert_eq!(harness.sweep().await.probe_failures, 0);

    let fingerprint = harness.finding_of(flaky).await.unwrap();
    let suggestion = harness.suggestion(&fingerprint, crate::proto::SentinelActionKind::Open).await;
    assert_eq!(suggestion.repo, "acme/ops");
    assert!(suggestion.body.contains("shutdown::drains"), "{}", suggestion.body);
    assert!(suggestion.body.contains("50%"), "{}", suggestion.body);
    assert_eq!(harness.mocks.github_writes(), [], "a person files it");
    harness.sweep().await;
    assert_eq!(harness.finding_of(flaky).await.as_deref(), Some(fingerprint.as_str()));

    db.execute(
        "INSERT INTO sentinel_outcomes (fingerprint, outcome, happened_at)
         VALUES ($1::text, 'completed', now())",
        &[&fingerprint],
    )
    .await
    .unwrap();
    let fixed = harness.sweep().await;
    assert_eq!(fixed.findings_observed, 0, "failures from before a fix don't count");
    harness.stop().await;
}

#[tokio::test]
async fn a_flaky_test_leaves_after_enough_passes_and_only_a_new_failure_brings_it_back() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    let db = harness.sql().await;
    db.batch_execute(BUILDER).await.unwrap();
    let run = async |state: &str, hours_ago: i32| -> i64 {
        db.query_one(CHECK_RUN, &[&state, &hours_ago]).await.unwrap().get(0)
    };
    let fail = async |hours_ago: i32| {
        let job = run("failed", hours_ago).await;
        let named = "INSERT INTO job_failed_tests (job_id, attempt, tests_json)
             VALUES ($1, 1, '[\"lib drains\"]')";
        db.execute(named, &[&job]).await.unwrap();
    };
    let flaky = crate::proto::SentinelProbeKind::Flaky;
    fail(9).await;
    run("succeeded", 8).await;
    assert_eq!(harness.sweep().await.findings_observed, 1);
    let fingerprint = harness.finding_of(flaky).await.unwrap();
    let suggestion = harness.suggestion(&fingerprint, crate::proto::SentinelActionKind::Open).await;
    assert!(suggestion.body.contains("and has passed once since."), "{}", suggestion.body);

    for hours_ago in [7, 6, 5, 4] {
        run("succeeded", hours_ago).await;
    }
    assert_eq!(harness.sweep().await.findings_observed, 0, "five passes in a row");
    db.batch_execute("ALTER TABLE runs DISABLE TRIGGER runs_state_transition").await.unwrap();
    let forgotten = db
        .execute(
            "UPDATE runs SET created_at = created_at - INTERVAL '15 days'
              WHERE state = 'succeeded' AND created_at > now() - INTERVAL '7 hours 30 minutes'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(forgotten, 4);
    db.batch_execute("ALTER TABLE runs ENABLE TRIGGER runs_state_transition").await.unwrap();
    assert_eq!(harness.sweep().await.findings_observed, 0, "it hasn't failed again");

    let stored = "SELECT evidence_json::text FROM sentinel_findings WHERE fingerprint = $1::text";
    let evidence: String = db.query_one(stored, &[&fingerprint]).await.unwrap().get(0);
    let forget_streak = "UPDATE sentinel_findings
        SET evidence_json = evidence_json #- '{signal,streak}' WHERE fingerprint = $1::text";
    db.execute(forget_streak, &[&fingerprint]).await.unwrap();
    assert_eq!(harness.sweep().await.findings_observed, 0, "it left before streaks were stored");
    let restore = "UPDATE sentinel_findings SET evidence_json = $2::text::jsonb
        WHERE fingerprint = $1::text";
    db.execute(restore, &[&fingerprint, &evidence]).await.unwrap();

    fail(1).await;
    let late = harness.sweep().await;
    assert_eq!(late.findings_observed, 1, "a failure from before the last sighting is new too");
    assert_eq!(harness.finding_of(flaky).await.as_deref(), Some(fingerprint.as_str()));
    let back = harness.detail(&fingerprint).await.finding.unwrap();
    let evidence: serde_json::Value = serde_json::from_str(&back.evidence_json).unwrap();
    assert_eq!(evidence["signal"]["failures"], 2, "{evidence}");
    assert_eq!(evidence["signal"]["streak"]["passes"], 0, "{evidence}");
    harness.stop().await;
}

const ALERTS_CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;

async fn store_accepted(db: &tokio_postgres::Client, change: serde_json::Value) {
    let proposal = serde_json::json!({ "change": change, "evidence": [], "affected": 1 });
    db.execute(
        "INSERT INTO sentinel_changes (key, proposal_json, status, suggested_at, decided_at)
         VALUES ('stored by a test', $1::text::jsonb, 'accepted', now(), now())",
        &[&proposal.to_string()],
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn a_flaky_test_keeps_following_its_issue_in_a_repository_without_probes() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    let db = harness.sql().await;
    let elsewhere = BUILDER.replace("'ops'", "'default'").replace("'private'", "'public'");
    db.batch_execute(&elsewhere).await.unwrap();
    for (state, hours_ago) in [("failed", 3), ("succeeded", 1), ("failed", 4), ("succeeded", 2)] {
        db.query_one(CHECK_RUN, &[&state, &hours_ago]).await.unwrap();
    }
    db.execute(
        "INSERT INTO job_failed_tests (job_id, attempt, tests_json)
         SELECT id, 1, '[\"lib drains\"]' FROM jobs WHERE state = 'failed'",
        &[],
    )
    .await
    .unwrap();
    let ledger_reads = |harness: &crate::serve::sentinel_tests::SentinelHarness| {
        let requests = harness.mocks.github_requests();
        let of_project = |target: &str| target.starts_with("/repos/acme/default/issues?");
        requests.iter().filter(|request| of_project(&request.target)).count()
    };
    harness.sweep().await;
    assert_eq!(ledger_reads(&harness), 0, "nothing is filed there yet");
    let fingerprint = harness.finding_of(crate::proto::SentinelProbeKind::Flaky).await.unwrap();
    harness.press(&fingerprint, crate::proto::SentinelActionKind::Open).await;
    let open = crate::proto::SentinelFindingState::Open;
    let filed = harness.wait_for_state(&fingerprint, open).await;
    assert_eq!(filed.finding.unwrap().issue_repo.as_deref(), Some("acme/default"));
    harness.sweep().await;
    assert_eq!(ledger_reads(&harness), 1);
    harness.stop().await;
}

#[tokio::test]
async fn a_suggestion_that_waited_for_more_than_a_month_is_still_summed_up() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    harness.mocks.set_mimir(mimir(&[("a", 4)]));
    let fingerprint = harness.sweep().await.actions[0].fingerprint.clone();
    let db = harness.sql().await;
    db.execute("UPDATE sentinel_actions SET created_at = created_at - INTERVAL '40 days'", &[])
        .await
        .unwrap();
    harness.sweep().await;
    let learned = harness.learning().await;
    assert_eq!(learned.scorecard.unwrap().total.unwrap().raised, 0);
    let [change] = &learned.changes[..] else { panic!("{:?}", learned.changes) };
    assert_eq!(change.fingerprints, [fingerprint]);
    harness.stop().await;
}

#[tokio::test]
async fn an_accepted_snooze_leaves_out_what_someone_filed_in_the_meantime() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    harness.mocks.set_mimir(mimir(&[("a", 4), ("b", 4)]));
    let raised = harness.sweep().await.actions;
    let db = harness.sql().await;
    db.execute("UPDATE sentinel_actions SET created_at = created_at - INTERVAL '15 days'", &[])
        .await
        .unwrap();
    harness.sweep().await;
    let change = harness.learning().await.changes.remove(0);
    assert_eq!(change.title, "Snooze 2 suggestions from “Restarts” for 30 days");

    let [filed, waiting] = [&raised[0].fingerprint, &raised[1].fingerprint];
    harness.press(filed, crate::proto::SentinelActionKind::Open).await;
    harness.wait_for_state(filed, crate::proto::SentinelFindingState::Open).await;
    harness.decide(&change, crate::proto::SentinelChangeDecision::Accept).await.unwrap();
    assert_eq!(harness.detail(filed).await.finding.unwrap().snoozed_until, None);
    assert!(harness.detail(waiting).await.finding.unwrap().snoozed_until.is_some());
    harness.stop().await;
}

#[tokio::test]
async fn an_alert_that_grafana_pushes_is_held_to_the_accepted_limit() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(ALERTS_CONFIG, "[]".to_owned()).await;
    let db = harness.sql().await;
    let limit = serde_json::json!({
        "type": "threshold", "probe": "alerts", "project": null,
        "dial": "min_active_minutes", "from": 0.0, "to": 100_000_000.0,
    });
    store_accepted(&db, limit).await;
    let alerts = crate::serve::sentinel_tests::alerts_json(&[("DiskFull", "db", "critical")]);
    let mut alerts: Vec<serde_json::Value> = serde_json::from_str(&alerts).unwrap();
    alerts[0]["status"] = "firing".into();
    crate::serve::sentinel_tests::send_alert(&harness.router, &alerts[0]).await;
    crate::serve::sentinel_tests::wait_for_webhook_sql(
        &db,
        "SELECT NOT EXISTS (SELECT FROM outbox WHERE address = 'sentinel-webhook-triage')",
    )
    .await;
    let fingerprint = harness.finding_of(crate::proto::SentinelProbeKind::Alert).await.unwrap();
    assert_eq!(harness.detail(&fingerprint).await.suggestion, None);

    db.execute("UPDATE sentinel_changes SET status = 'reverted', reverted_at = now()", &[])
        .await
        .unwrap();
    crate::serve::sentinel_tests::send_alert(&harness.router, &alerts[0]).await;
    harness.suggestion(&fingerprint, crate::proto::SentinelActionKind::Open).await;
    harness.stop().await;
}

#[tokio::test]
async fn an_accepted_test_probe_of_a_project_that_is_gone_does_not_stop_the_sweeps() {
    let mut harness =
        crate::serve::sentinel_tests::SentinelHarness::start(RESTARTS_CONFIG, "[]".to_owned())
            .await;
    harness.mocks.set_mimir(mimir(&[("a", 4)]));
    let probe = serde_json::json!({
        "type": "add_test_probe", "name": "tests-gone", "project": "gone",
        "consecutive_failures": 3,
    });
    store_accepted(&harness.sql().await, probe).await;
    let swept = harness.sweep().await;
    assert_eq!((swept.findings_observed, swept.probe_failures), (1, 0));
    harness.stop().await;
}

#[tokio::test]
async fn flaky_observe_batches_queries_across_projects_and_filters_non_build_kinds() {
    use opentelemetry::trace::TracerProvider as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    let spans = opentelemetry_sdk::trace::InMemorySpanExporter::default();
    let traces = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_simple_exporter(spans.clone())
        .build();
    let layer = tracing_opentelemetry::layer().with_tracer(traces.tracer("flaky-test"));
    let subscriber = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));

    let test_db = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
    let pool = database::testing::pool(test_db.url(), std::num::NonZeroU16::new(2).unwrap(), wait)
        .unwrap();
    let (db, conn) = tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    let db_task = tokio::spawn(conn);
    db.batch_execute(
        "INSERT INTO pairing_tokens (code_rule, token_sha256, labels, created_at, expires_at,
             consumed_at)
         VALUES ('any_run', decode(repeat('aa', 32), 'hex'), '{ci}', now(),
             now() + interval '1 hour', now());
         INSERT INTO workers (code_rule, name, paired_from_token_id, token_sha256, status, os,
             arch, cpu_cores, memory_mib, disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman,
             cap_docker, labels, max_concurrency, paused, accepting_work, created_at,
             last_heartbeat_at)
         SELECT 'any_run', 'builder', id, decode(repeat('bb', 32), 'hex'), 'online', 'linux',
             'x86_64', 4, 8192, 16384, true, true, true, false, '{ci}', 1, false, true, now(),
             now()
           FROM pairing_tokens;",
    )
    .await
    .unwrap();

    let count_statements = || -> usize {
        spans.get_finished_spans().unwrap().iter().map(|span| span.events.len()).sum()
    };

    spans.reset();
    let empty =
        database::within(database::Budget::of(1), features::sentinel::flaky::observe(&pool))
            .await
            .unwrap();
    assert_eq!(empty.findings.len(), 0);
    assert_eq!(count_statements(), 3, "empty project set must skip batched queries");

    let add_project = async |slug: &str, repo: &str, repo_id: i64| -> i64 {
        db.query_one(
            "INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
                 installation_id, default_branch, visibility, trusted_authors_only,
                 trusted_authors, allow_forks, default_labels, enabled, created_at, updated_at)
             VALUES (uuidv7(), $1::text, 'acme', $2::text, $3::bigint, 42, 'main', 'private',
                 false, '{}', false, '{}', true, now(), now())
             RETURNING id",
            &[&slug, &repo, &repo_id],
        )
        .await
        .unwrap()
        .get(0)
    };

    let add_job = async |project_id: i64,
                         name: &str,
                         kind: &str,
                         state: &str,
                         hours_ago: i32,
                         attempt: i16|
           -> i64 {
        db.query_one(
            "WITH run AS (
                 INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, actor,
                     state, version, created_at, started_at, finished_at, updated_at)
                 VALUES (uuidv7(), $1::bigint, 'manual', 'refs/heads/main', repeat('a', 40),
                     'acme', $4::text::run_state, 1, now() - $5::int * interval '1 hour',
                     now() - $5::int * interval '1 hour',
                     now() - $5::int * interval '1 hour' + interval '1 minute', now())
                 RETURNING id, created_at, finished_at
             )
             INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch,
                 required_labels, spec_json, state, attempt, max_attempts, worker_id, lease_id,
                 summary_json, created_at, started_at, finished_at, updated_at)
             SELECT uuidv7(), run.id, $2::text, $3::text::job_kind, '{}', 'x86_64', '{}', '{}',
                 $4::text::job_state, $6::smallint, $6::smallint, workers.id, 1, '{}',
                 run.created_at, run.created_at, run.finished_at, now()
               FROM run, workers
             RETURNING id",
            &[&project_id, &name, &kind, &state, &hours_ago, &attempt],
        )
        .await
        .unwrap()
        .get(0)
    };

    let record_failed = async |job_id: i64, attempt: i16, test_name: &str| {
        let json = serde_json::json!([test_name]).to_string();
        db.execute(
            "INSERT INTO job_failed_tests (job_id, attempt, tests_json)
             VALUES ($1::bigint, $2::smallint, $3::text::jsonb)",
            &[&job_id, &attempt, &json],
        )
        .await
        .unwrap();
    };

    let alpha = add_project("alpha", "alpha", 2001).await;

    for (kind, name) in [("nix_eval", "eval"), ("fuzz", "fuzz"), ("mutation", "mut")] {
        let failed = add_job(alpha, name, kind, "failed", 4, 1).await;
        record_failed(failed, 1, &format!("ignored::{kind}")).await;
        add_job(alpha, name, kind, "succeeded", 3, 1).await;
    }

    spans.reset();
    let non_build_only =
        database::within(database::Budget::of(1), features::sentinel::flaky::observe(&pool))
            .await
            .unwrap();
    assert_eq!(non_build_only.findings.len(), 0);
    assert_eq!(
        count_statements(),
        4,
        "no build jobs must skip attempts, branches, and failed tests"
    );

    let alpha_fail = add_job(alpha, "check", "step", "failed", 4, 1).await;
    record_failed(alpha_fail, 1, "alpha::flake").await;
    add_job(alpha, "check", "step", "succeeded", 3, 1).await;

    spans.reset();
    let one = database::within(database::Budget::of(1), features::sentinel::flaky::observe(&pool))
        .await
        .unwrap();
    assert_eq!(one.findings.len(), 1);
    assert_eq!(one.findings[0].project_repo().unwrap().to_string(), "acme/alpha");
    assert!(one.findings[0].title().contains("alpha::flake"), "{}", one.findings[0].title());
    assert_eq!(count_statements(), 7, "1 project must run exactly 7 statements");

    let beta = add_project("beta", "beta", 2002).await;
    let beta_fail = add_job(beta, "build", "nix_build", "failed", 4, 1).await;
    record_failed(beta_fail, 1, "beta::flake").await;
    add_job(beta, "build", "nix_build", "succeeded", 3, 1).await;
    let beta_eval = add_job(beta, "eval", "nix_eval", "failed", 4, 1).await;
    record_failed(beta_eval, 1, "ignored::beta_eval").await;
    add_job(beta, "eval", "nix_eval", "succeeded", 3, 1).await;

    let gamma = add_project("gamma", "gamma", 2003).await;
    let gamma_retry = add_job(gamma, "check", "step", "succeeded", 2, 2).await;
    db.execute(
        "INSERT INTO job_attempt_outcomes (job_id, attempt, state, finished_at)
         VALUES ($1::bigint, 1, 'failed', now() - interval '3 hours')",
        &[&gamma_retry],
    )
    .await
    .unwrap();
    record_failed(gamma_retry, 1, "gamma::flake").await;

    spans.reset();
    let three =
        database::within(database::Budget::of(1), features::sentinel::flaky::observe(&pool))
            .await
            .unwrap();
    let mut repos_and_titles: Vec<(String, String)> = three
        .findings
        .iter()
        .map(|finding| (finding.project_repo().unwrap().to_string(), finding.title().to_owned()))
        .collect();
    repos_and_titles.sort();
    assert_eq!(repos_and_titles.len(), 3, "{repos_and_titles:?}");
    assert_eq!(repos_and_titles[0].0, "acme/alpha");
    assert!(repos_and_titles[0].1.contains("alpha::flake"), "{:?}", repos_and_titles[0]);
    assert_eq!(repos_and_titles[1].0, "acme/beta");
    assert!(repos_and_titles[1].1.contains("beta::flake"), "{:?}", repos_and_titles[1]);
    assert_eq!(repos_and_titles[2].0, "acme/gamma");
    assert!(repos_and_titles[2].1.contains("gamma::flake"), "{:?}", repos_and_titles[2]);
    assert_eq!(count_statements(), 7, "3 projects must still run exactly 7 statements");

    drop(db);
    db_task.abort();
    drop(subscriber);
}
