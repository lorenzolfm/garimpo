type TestResult = Result<(), Box<dyn std::error::Error>>;

const SECRET_STEP: &str = r#"{"ci_toml_step": "deploy", "secrets": ["DEPLOY_KEY"]}"#;

struct Ci {
    _test_database: database::testing::TestDatabase,
    client: tokio_postgres::Client,
    pool: database::Pool,
    worker: i64,
}

impl Ci {
    async fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let test_database = database::testing::test_database().await;
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await?;
        tokio::spawn(connection);
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10))
            .ok_or("a wait of 10 seconds is valid")?;
        let connections = std::num::NonZeroU16::new(2).ok_or("two connections")?;
        let pool = database::testing::pool(test_database.url(), connections, wait)?;
        let worker = worker(&client, "ci-server").await?;
        Ok(Self { _test_database: test_database, client, pool, worker })
    }

    async fn project(&self, slug: &str) -> Result<i64, tokio_postgres::Error> {
        let row = self
            .client
            .query_one(
                "INSERT INTO projects (
                   public_id, slug, github_owner, github_repo, default_branch, visibility,
                   trusted_authors_only, trusted_authors, allow_forks, default_labels, enabled,
                   created_at, updated_at
                 ) VALUES (
                   uuidv7(), $1::text::ci_slug, 'lorenzolfm', $1::text::github_repo_name, 'main',
                   'private', FALSE, '{}', FALSE, '{}', TRUE,
                   now() - INTERVAL '60 days', now() - INTERVAL '60 days'
                 ) RETURNING id",
                &[&slug],
            )
            .await?;
        Ok(row.get(0))
    }

    async fn run(
        &self,
        project: i64,
        (event, branch, state): (&str, &str, &str),
        minutes_ago: i32,
    ) -> Result<i64, tokio_postgres::Error> {
        let row = self
            .client
            .query_one(
                "WITH dated AS (SELECT now() - make_interval(mins => $5) AS at)
                 INSERT INTO runs (
                   public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
                   pr_sender_is_bot, actor, state, cancel_reason, version,
                   created_at, started_at, finished_at, updated_at, state_since
                 ) SELECT
                   uuidv7(), $1, $2::text::run_trigger_event,
                   CASE WHEN $2 = 'pull_request' THEN 'refs/pull/' ELSE 'refs/heads/' END
                     || $3::text,
                   repeat('a', 40),
                   CASE WHEN $2 = 'pull_request' THEN repeat('b', 40) END,
                   CASE WHEN $2 = 'pull_request' THEN 1 END,
                   CASE WHEN $2 = 'pull_request' THEN TRUE END,
                   'lorenzolfm',
                   CASE WHEN $4 IN ('timeout', 'user_requested') THEN 'cancelled'
                     ELSE $4::text END::run_state,
                   CASE WHEN $4 IN ('timeout', 'user_requested') THEN $4::text END
                     ::run_cancel_reason,
                   1, at,
                   CASE WHEN $4 NOT IN ('held', 'timeout') THEN at END,
                   CASE WHEN $4 IN ('succeeded', 'failed', 'timeout', 'user_requested') THEN at END,
                   at, at
                 FROM dated
                 RETURNING id",
                &[&project, &event, &branch, &state, &minutes_ago],
            )
            .await?;
        Ok(row.get(0))
    }

    async fn job(
        &self,
        run: i64,
        name: &str,
        (kind, spec, state): (&str, &str, &str),
        (began_minutes_ago, took_minutes): (i32, i32),
    ) -> Result<i64, tokio_postgres::Error> {
        let row = self
            .client
            .query_one(
                "WITH dated AS (
                   SELECT
                     now() - make_interval(mins => $7) AS began,
                     now() - make_interval(mins => $7) + make_interval(mins => $8) AS ended
                 )
                 INSERT INTO jobs (
                   public_id, run_id, name, kind, depends_on, required_arch, required_labels,
                   spec_json, state, attempt, max_attempts, worker_id, lease_id, lease_expires_at,
                   network_failure, summary_markdown, summary_json, created_at, started_at,
                   finished_at, updated_at
                 ) SELECT
                   uuidv7(), $1, $2::text::job_name, $3::text::job_kind, '{}', 'x86_64', '{}',
                   $4::text::jsonb,
                   CASE WHEN $5 = 'network_failed' THEN 'worker_lost' ELSE $5::text END::job_state,
                   CASE WHEN $5 = 'queued' THEN 0 ELSE 1 END, 3,
                   CASE WHEN $5 <> 'queued' THEN $6::bigint END,
                   CASE WHEN $5 = 'queued' THEN 0 ELSE 1 END,
                   CASE WHEN $5 = 'running' THEN now() + INTERVAL '1 minute' END,
                   CASE WHEN $5 = 'network_failed' THEN TRUE END,
                   CASE WHEN $5 = 'network_failed' THEN 'GitHub answered 502' END, '{}', began,
                   CASE WHEN $5 <> 'queued' THEN began END,
                   CASE WHEN $5 NOT IN ('queued', 'running') THEN ended END,
                   CASE WHEN $5 IN ('queued', 'running') THEN began ELSE ended END
                 FROM dated
                 RETURNING id",
                &[
                    &run,
                    &name,
                    &kind,
                    &spec,
                    &state,
                    &self.worker,
                    &began_minutes_ago,
                    &took_minutes,
                ],
            )
            .await?;
        Ok(row.get(0))
    }

    async fn read<T: Send>(
        &self,
        query: impl AsyncFn(&mut database::ReadConnection<'_>) -> Result<T, database::Error> + Send,
    ) -> Result<T, database::Error> {
        self.pool.read(query).await
    }
}

async fn worker(client: &tokio_postgres::Client, name: &str) -> Result<i64, tokio_postgres::Error> {
    let row = client
        .query_one(
            "WITH token AS (
               INSERT INTO pairing_tokens (
                 code_rule, token_sha256, labels, created_at, expires_at, consumed_at
               ) VALUES (
                 'any_run', sha256(convert_to('pair-' || $1, 'UTF8')), '{}',
                 now() - INTERVAL '30 days', now() - INTERVAL '29 days', now() - INTERVAL '30 days'
               ) RETURNING id
             )
             INSERT INTO workers (
               code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores,
               memory_mib, disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker,
               labels, max_concurrency, paused, accepting_work, created_at, last_heartbeat_at
             ) SELECT
               'any_run', $1::text::ci_worker_name, id, sha256(convert_to($1, 'UTF8')), 'online',
               'linux', 'x86_64', 8, 16384, 100000, TRUE, TRUE, TRUE, FALSE, '{}', 4, FALSE, TRUE,
               now() - INTERVAL '30 days', now()
             FROM token
             RETURNING id",
            &[&name],
        )
        .await?;
    Ok(row.get(0))
}

#[tokio::test]
async fn a_long_job_comes_with_the_durations_of_its_own_uncached_successes() -> TestResult {
    let ci = Ci::new().await?;
    let garimpo = ci.project("garimpo").await?;
    let elo = ci.project("elo").await?;
    let running = ci.run(garimpo, ("push", "main", "running"), 130).await?;
    let elo_running = ci.run(elo, ("push", "main", "running"), 100).await?;
    let step = |state| ("step", "{}", state);
    ci.job(running, "runnerEntrypoint", step("running"), (130, 0)).await?;
    ci.job(running, "busyCheck", step("running"), (120, 0)).await?;
    ci.job(running, "noHistory", step("running"), (110, 0)).await?;
    ci.job(elo_running, "runnerEntrypoint", step("running"), (100, 0)).await?;
    ci.job(running, "clippy", step("running"), (3, 0)).await?;
    ci.job(running, "fuzz", ("fuzz", "{}", "running"), (120, 0)).await?;
    let earlier = ci.run(garimpo, ("push", "main", "succeeded"), 600).await?;
    let elo_earlier = ci.run(elo, ("push", "main", "succeeded"), 600).await?;
    let done = ci.job(earlier, "runnerEntrypoint", step("succeeded"), (600, 2)).await?;
    let busy_done = ci.job(earlier, "busyCheck", step("succeeded"), (600, 2)).await?;
    let elo_done = ci.job(elo_earlier, "runnerEntrypoint", step("succeeded"), (600, 2)).await?;
    ci.client
        .execute(
            "INSERT INTO job_attempt_resources (
               job_id, attempt, project_id, job_name, required_arch, job_kind, worker_id, outcome,
               is_default_branch, from_cache, wall_time_ms, recorded_at
             ) SELECT
               $1, listed.attempt, $2, listed.name, listed.arch::worker_arch, 'step', $3,
               listed.outcome::job_state, FALSE, listed.cached, listed.millis,
               now() - make_interval(days => listed.days_ago) - INTERVAL '1 hour'
             FROM (VALUES
               (1, 'runnerEntrypoint', 'x86_64', 'succeeded', FALSE, 120000::bigint, 0),
               (2, 'runnerEntrypoint', 'x86_64', 'succeeded', TRUE, 1000::bigint, 0),
               (3, 'runnerEntrypoint', 'x86_64', 'failed', FALSE, 9000::bigint, 0),
               (4, 'clippy', 'x86_64', 'succeeded', FALSE, 7000::bigint, 0),
               (5, 'runnerEntrypoint', 'x86_64', 'succeeded', FALSE, NULL::bigint, 0),
               (6, 'runnerEntrypoint', 'x86_64', 'succeeded', FALSE, 50000::bigint, 31),
               (7, 'runnerEntrypoint', 'aarch64', 'succeeded', FALSE, 444000::bigint, 0)
             ) AS listed (attempt, name, arch, outcome, cached, millis, days_ago)",
            &[&done, &garimpo, &ci.worker],
        )
        .await?;
    ci.client
        .execute(
            "INSERT INTO job_attempt_resources (
               job_id, attempt, project_id, job_name, required_arch, job_kind, worker_id, outcome,
               is_default_branch, from_cache, wall_time_ms, recorded_at
             ) VALUES (
               $1, 1, $2, 'runnerEntrypoint', 'x86_64', 'step', $3, 'succeeded'::job_state,
               FALSE, FALSE, 333000::bigint, now() - INTERVAL '1 hour'
             )",
            &[&elo_done, &elo, &ci.worker],
        )
        .await?;
    ci.client
        .execute(
            "INSERT INTO job_attempt_resources (
               job_id, attempt, project_id, job_name, required_arch, job_kind, worker_id, outcome,
               is_default_branch, from_cache, wall_time_ms, recorded_at
             ) SELECT
               $1, n::smallint, $2, 'busyCheck', 'x86_64', 'step', $3, 'succeeded'::job_state,
               FALSE, FALSE, (n * 1000)::bigint, now() - make_interval(mins => 200 - n)
             FROM generate_series(1, 105) AS n",
            &[&busy_done, &garimpo, &ci.worker],
        )
        .await?;

    let (empty, jobs, durations, deduplicated) = ci
        .read(async |connection| {
            let empty = database::queries::delivery::list_recent_durations(connection, &[]).await?;
            let before = connection.now().get() - time::Duration::minutes(10);
            let jobs =
                database::queries::delivery::list_long_running_jobs(connection, before).await?;
            let durations =
                database::queries::delivery::list_recent_durations(connection, &jobs).await?;
            let duplicate_input = [jobs[0].clone(), jobs[0].clone()];
            let deduplicated =
                database::queries::delivery::list_recent_durations(connection, &duplicate_input)
                    .await?;
            Ok((empty, jobs, durations, deduplicated))
        })
        .await?;
    assert!(empty.is_empty());
    let names: Vec<(&str, &str)> =
        jobs.iter().map(|job| (job.project_slug.as_str(), job.name.as_str())).collect();
    assert_eq!(
        names,
        [
            ("garimpo", "runnerEntrypoint"),
            ("garimpo", "busyCheck"),
            ("garimpo", "noHistory"),
            ("elo", "runnerEntrypoint"),
        ]
    );
    assert_eq!(
        durations.get(&jobs[0].duration_key()),
        Some(&vec![std::time::Duration::from_mins(2)])
    );
    let busy = durations.get(&jobs[1].duration_key()).ok_or("busyCheck key present")?;
    assert_eq!(busy.len(), usize::from(database::queries::delivery::DURATION_SAMPLES_MAX.get()));
    assert_eq!(busy.first(), Some(&std::time::Duration::from_secs(105)));
    assert_eq!(busy.last(), Some(&std::time::Duration::from_secs(6)));
    assert_eq!(durations.get(&jobs[2].duration_key()), Some(&Vec::new()));
    assert_eq!(
        durations.get(&jobs[3].duration_key()),
        Some(&vec![std::time::Duration::from_secs(333)])
    );
    assert_eq!(deduplicated.len(), 1);
    assert_eq!(
        deduplicated.get(&jobs[0].duration_key()),
        Some(&vec![std::time::Duration::from_mins(2)])
    );
    Ok(())
}

#[tokio::test]
async fn recent_job_durations_batch_rejects_invalid_sql_arguments() -> TestResult {
    let ci = Ci::new().await?;
    let empty_rows = ci
        .client
        .query(
            "SELECT * FROM recent_job_durations_batch(
               ARRAY[]::bigint[], ARRAY[]::job_name[], ARRAY[]::worker_arch[], now(), 10
             )",
            &[],
        )
        .await?;
    assert!(empty_rows.is_empty());

    let cases = [
        (
            "SELECT * FROM recent_job_durations_batch(\
               NULL, ARRAY['a']::job_name[], ARRAY['x86_64']::worker_arch[], now(), 10)",
            tokio_postgres::error::SqlState::NULL_VALUE_NOT_ALLOWED,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[1]::bigint[], ARRAY['a']::job_name[], ARRAY['x86_64']::worker_arch[],\
               NULL, 10)",
            tokio_postgres::error::SqlState::NULL_VALUE_NOT_ALLOWED,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[1]::bigint[], ARRAY['a']::job_name[], ARRAY['x86_64']::worker_arch[],\
               now(), NULL)",
            tokio_postgres::error::SqlState::NULL_VALUE_NOT_ALLOWED,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[1]::bigint[], ARRAY['a']::job_name[], ARRAY['x86_64']::worker_arch[],\
               now(), 0)",
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[1]::bigint[], ARRAY['a']::job_name[], ARRAY['x86_64']::worker_arch[],\
               '-infinity'::timestamptz, 10)",
            tokio_postgres::error::SqlState::INVALID_PARAMETER_VALUE,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[1, 2]::bigint[], ARRAY['a']::job_name[], ARRAY['x86_64']::worker_arch[],\
               now(), 10)",
            tokio_postgres::error::SqlState::ARRAY_SUBSCRIPT_ERROR,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[[1]]::bigint[], ARRAY['a']::job_name[], ARRAY['x86_64']::worker_arch[],\
               now(), 10)",
            tokio_postgres::error::SqlState::ARRAY_SUBSCRIPT_ERROR,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[NULL::bigint], ARRAY['a']::job_name[], ARRAY['x86_64']::worker_arch[],\
               now(), 10)",
            tokio_postgres::error::SqlState::NULL_VALUE_NOT_ALLOWED,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[1]::bigint[], ARRAY[NULL::job_name], ARRAY['x86_64']::worker_arch[],\
               now(), 10)",
            tokio_postgres::error::SqlState::NULL_VALUE_NOT_ALLOWED,
        ),
        (
            "SELECT * FROM recent_job_durations_batch(\
               ARRAY[1]::bigint[], ARRAY['a']::job_name[], ARRAY[NULL::worker_arch],\
               now(), 10)",
            tokio_postgres::error::SqlState::NULL_VALUE_NOT_ALLOWED,
        ),
    ];

    for (sql, expected) in cases {
        let error = ci
            .client
            .query(sql, &[])
            .await
            .expect_err("recent_job_durations_batch must reject invalid arguments");
        assert_eq!(error.code(), Some(&expected), "unexpected SQLSTATE for: {sql}");
    }
    Ok(())
}

#[tokio::test]
async fn the_oldest_ready_job_of_each_project_counts_in_its_own_lane() -> TestResult {
    let ci = Ci::new().await?;
    let lune = ci.project("lune").await?;
    let despesas = ci.project("despesas").await?;
    ci.client
        .execute(
            "INSERT INTO project_secrets (
               project_id, name, branch_pattern, ciphertext, created_at, updated_at
             ) VALUES (
               $1, 'DEPLOY_KEY', 'refs/heads/main', decode('0001' || repeat('ab', 64), 'hex'),
               now(), now()
             )",
            &[&despesas],
        )
        .await?;
    let waiting = ci.run(lune, ("push", "main", "running"), 145).await?;
    ci.job(waiting, "ios", ("step", "{}", "queued"), (145, 0)).await?;
    ci.job(waiting, "web", ("step", "{}", "queued"), (20, 0)).await?;
    ci.job(waiting, "nightly", ("mutation", "{}", "queued"), (400, 0)).await?;
    let held = ci.run(lune, ("pull_request", "1/head", "held"), 900).await?;
    ci.job(held, "ios", ("step", "{}", "queued"), (900, 0)).await?;
    let deploying = ci.run(despesas, ("push", "main", "running"), 14).await?;
    ci.job(deploying, "deploy", ("step", SECRET_STEP, "queued"), (14, 0)).await?;

    let (build, deploy, now) = ci
        .read(async |connection| {
            let now = connection.now().get();
            let build = database::queries::delivery::QueueLane::Build;
            let deploy = database::queries::delivery::QueueLane::Deploy;
            Ok((
                database::queries::delivery::list_oldest_queued_jobs(connection, build).await?,
                database::queries::delivery::list_oldest_queued_jobs(connection, deploy).await?,
                now,
            ))
        })
        .await?;
    let waits = |jobs: &[database::queries::delivery::OldestQueuedJob]| -> Vec<(String, i64)> {
        jobs.iter()
            .map(|job| (job.project_slug.to_string(), (now - job.queued_at).whole_minutes()))
            .collect()
    };
    assert_eq!(waits(&build), [("lune".to_owned(), 145)]);
    assert_eq!(waits(&deploy), [("despesas".to_owned(), 14)]);
    Ok(())
}

#[tokio::test]
async fn the_latest_finished_deploy_of_the_default_branch_decides() -> TestResult {
    let ci = Ci::new().await?;
    let deploy = |state| ("step", SECRET_STEP, state);
    let despesas = ci.project("despesas").await?;
    let serialmint = ci.project("serialmint").await?;
    for (project, branch, state, ago, took) in [
        (despesas, "main", "succeeded", 90, 3),
        (despesas, "main", "failed", 60, 14),
        (despesas, "main", "cancelled", 30, 1),
        (serialmint, "main", "failed", 90, 2),
        (serialmint, "main", "succeeded", 50, 4),
        (serialmint, "feature", "failed", 10, 1),
    ] {
        let run = ci.run(project, ("push", branch, "running"), ago).await?;
        ci.job(run, "deploy", deploy(state), (ago, took)).await?;
        ci.job(run, "test", ("step", r#"{"ci_toml_step": "test"}"#, "failed"), (ago, took)).await?;
    }
    let deploys = ci
        .read(async |connection| database::queries::delivery::list_latest_deploys(connection).await)
        .await?;
    let shown: Vec<(&str, &str, database::types::JobState)> = deploys
        .iter()
        .map(|deploy| (&*deploy.project_slug, deploy.name.as_str(), deploy.state))
        .collect();
    assert_eq!(
        shown,
        [
            ("despesas", "deploy", database::types::JobState::Failed),
            ("serialmint", "deploy", database::types::JobState::Succeeded),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn the_newest_push_or_schedule_decides_deploy_state_and_duration() -> TestResult {
    let ci = Ci::new().await?;
    let elo = ci.project("elo").await?;
    let mutirao = ci.project("mutirao").await?;
    let scaffold = ci.project("scaffold").await?;
    let name = "publish-mutants";
    let spec = serde_json::json!({"ci_toml_step": name, "secrets": ["DEPLOY_KEY"]}).to_string();
    for (project, event, state, minutes_ago, duration_minutes) in [
        (elo, "push", "succeeded", 30, 2),
        (elo, "schedule", "failed", 90, 1),
        (mutirao, "push", "failed", 90, 1),
        (mutirao, "schedule", "succeeded", 30, 3),
        (scaffold, "push", "succeeded", 90, 1),
        (scaffold, "schedule", "failed", 30, 4),
        (scaffold, "manual", "succeeded", 10, 1),
    ] {
        let run = ci.run(project, (event, "main", "running"), minutes_ago).await?;
        ci.job(run, name, ("step", &spec, state), (minutes_ago, duration_minutes)).await?;
    }
    let deploys = ci
        .read(async |connection| database::queries::delivery::list_latest_deploys(connection).await)
        .await?;
    let expected = [
        ("elo", database::types::JobState::Succeeded, 2),
        ("mutirao", database::types::JobState::Succeeded, 3),
        ("scaffold", database::types::JobState::Failed, 4),
    ];
    assert_eq!(deploys.len(), expected.len());
    for (deploy, (slug, state, minutes)) in deploys.iter().zip(expected) {
        assert_eq!(deploy.project_slug.as_str(), slug);
        assert_eq!(deploy.name.as_str(), name);
        assert_eq!(deploy.state, state);
        let started = deploy.started_at.ok_or("the publish step ran")?;
        assert_eq!(deploy.finished_at - started, time::Duration::minutes(minutes));
    }
    Ok(())
}

#[tokio::test]
async fn network_failures_count_for_a_day() -> TestResult {
    let ci = Ci::new().await?;
    let project = ci.project("serialmint").await?;
    let hours = |count: i32| count * 60;
    for (name, ago, state) in [
        ("deploy", hours(3), "network_failed"),
        ("build", hours(30), "network_failed"),
        ("test", hours(1), "failed"),
    ] {
        let run = ci.run(project, ("push", "main", "running"), ago).await?;
        ci.job(run, name, ("step", "{}", state), (ago, 1)).await?;
    }
    let counted = ci
        .read(async |connection| {
            database::queries::delivery::count_network_failures(connection).await
        })
        .await?;
    let shown: Vec<(&str, i64)> =
        counted.iter().map(|failures| (&*failures.project_slug, failures.jobs)).collect();
    assert_eq!(shown, [("serialmint", 1)]);
    Ok(())
}

#[tokio::test]
async fn a_slot_counts_by_what_its_run_left_unless_a_person_cancelled_it() -> TestResult {
    let ci = Ci::new().await?;
    let elo = ci.project("elo").await?;
    let schedule: i64 = ci
        .client
        .query_one(
            "INSERT INTO schedules (
               public_id, project_id, kind, capacity_unit, days_of_week, start_minute_of_day,
               time_zone, duration_seconds, enabled, created_at, updated_at
             ) VALUES (
               uuidv7(), $1, 'fuzz', 'unit-a', 127, 60, 'America/Sao_Paulo', 3600, TRUE,
               now() - INTERVAL '30 days', now() - INTERVAL '30 days'
             ) RETURNING id",
            &[&elo],
        )
        .await?
        .get(0);
    let failed = database::queries::delivery::SlotResult::Failed;
    let missed = database::queries::delivery::SlotResult::Missed;
    let worked = database::queries::delivery::SlotResult::Worked;
    let slots: [(Option<&str>, &[&str], Option<database::queries::delivery::SlotResult>); 9] = [
        (Some("failed"), &["worker_lost"], Some(failed)),
        (None, &[], Some(missed)),
        (Some("failed"), &["crashed"], Some(worked)),
        (Some("succeeded"), &["succeeded"], Some(worked)),
        (Some("timeout"), &["cancelled"], Some(missed)),
        (Some("failed"), &["cancelled", "cancelled"], Some(missed)),
        (Some("failed"), &["succeeded", "cancelled"], Some(worked)),
        (Some("failed"), &["succeeded", "preempted"], Some(failed)),
        (Some("user_requested"), &["cancelled"], None),
    ];
    for (days_ago, (run_state, job_states, _)) in (1..).zip(slots) {
        let ago = days_ago * 24 * 60;
        let run = match run_state {
            None => None,
            Some(state) => Some(ci.run(elo, ("schedule", "main", state), ago).await?),
        };
        for (target, state) in ["parse", "render"].iter().zip(job_states) {
            let run = run.ok_or("a job belongs to a run")?;
            ci.job(run, target, ("fuzz", "{}", state), (ago, 30)).await?;
        }
        ci.client
            .execute(
                "INSERT INTO slots (
                   public_id, schedule_id, schedule_date, project_id, kind, capacity_unit,
                   starts_at, ends_at, status, run_id, created_at, updated_at
                 ) VALUES (
                   uuidv7(), $1, current_date - $3::int, $2, 'fuzz', 'unit-a',
                   now() - make_interval(days => $3),
                   now() - make_interval(days => $3, hours => -1),
                   CASE WHEN $4::bigint IS NULL THEN 'missed' ELSE 'completed' END::slot_status,
                   $4, now() - INTERVAL '30 days', now()
                 )",
                &[&schedule, &elo, &days_ago, &run],
            )
            .await?;
    }
    let ended = ci
        .read(async |connection| {
            database::queries::delivery::list_ended_scheduled_slots(connection).await
        })
        .await?;
    let results: Vec<database::queries::delivery::SlotResult> =
        ended.iter().map(|slot| slot.result).collect();
    let expected: Vec<database::queries::delivery::SlotResult> =
        slots.iter().filter_map(|(_, _, result)| *result).collect();
    assert_eq!(results, expected);
    Ok(())
}

#[tokio::test]
async fn mutation_incomplete_counts_as_failed_and_stale_schedules_are_reported() -> TestResult {
    let ci = Ci::new().await?;
    let garimpo = ci.project("garimpo").await?;
    let elo = ci.project("elo").await?;
    let insert_schedule = async |project: i64,
                                 kind: &str,
                                 unit: &str,
                                 enabled: bool,
                                 created_days_ago: i32|
           -> Result<i64, tokio_postgres::Error> {
        let row = ci
            .client
            .query_one(
                "INSERT INTO schedules (
                   public_id, project_id, kind, capacity_unit, days_of_week, start_minute_of_day,
                   time_zone, duration_seconds, enabled, shard_count, next_shard, created_at,
                   updated_at
                 ) VALUES (
                   uuidv7(), $1, $2::text::batch_kind, $3::text::capacity_unit_id, 127, 60, 'UTC',
                   3600, $4, CASE WHEN $2 = 'mutation' THEN 7::mutation_shard_count END,
                   CASE WHEN $2 = 'mutation' THEN 0::mutation_shard_index END,
                   now() - make_interval(days => $5), now() - make_interval(days => $5)
                 ) RETURNING id",
                &[&project, &kind, &unit, &enabled, &created_days_ago],
            )
            .await?;
        Ok(row.get(0))
    };
    let active_mutation = insert_schedule(elo, "mutation", "unit-elo", true, 30).await?;
    let stale_mutation = insert_schedule(garimpo, "mutation", "unit-garimpo", true, 30).await?;
    let _new_mutation = insert_schedule(garimpo, "mutation", "unit-new", true, 27).await?;
    let _disabled_mutation =
        insert_schedule(garimpo, "mutation", "unit-disabled", false, 30).await?;
    let _stale_fuzz = insert_schedule(garimpo, "fuzz", "unit-fuzz", true, 30).await?;

    let incomplete_run = ci.run(elo, ("schedule", "main", "succeeded"), 24 * 60).await?;
    ci.job(incomplete_run, "mutation:elo", ("mutation", "{}", "incomplete"), (24 * 60, 30)).await?;
    let clean_run = ci.run(elo, ("schedule", "main", "succeeded"), 48 * 60).await?;
    ci.job(clean_run, "mutation:elo", ("mutation", "{}", "succeeded"), (48 * 60, 30)).await?;

    for (days_ago, run) in [(1_i32, incomplete_run), (2_i32, clean_run)] {
        ci.client
            .execute(
                "INSERT INTO slots (
                   public_id, schedule_id, schedule_date, project_id, kind, capacity_unit,
                   starts_at, ends_at, status, run_id, created_at, updated_at
                 ) VALUES (
                   uuidv7(), $1, current_date - $3::int, $2, 'mutation', 'unit-elo',
                   now() - make_interval(days => $3),
                   now() - make_interval(days => $3, hours => -1),
                   'completed'::slot_status, $4, now() - INTERVAL '30 days', now()
                 )",
                &[&active_mutation, &elo, &days_ago, &run],
            )
            .await?;
    }

    let (ended, stale) = ci
        .read(async |connection| {
            Ok((
                database::queries::delivery::list_ended_scheduled_slots(connection).await?,
                database::queries::delivery::list_stale_mutation_schedules(connection).await?,
            ))
        })
        .await?;
    let results: Vec<database::queries::delivery::SlotResult> =
        ended.iter().map(|slot| slot.result).collect();
    assert_eq!(
        results,
        [
            database::queries::delivery::SlotResult::Failed,
            database::queries::delivery::SlotResult::Worked,
        ],
    );
    let stale_ids: Vec<(i64, &str)> =
        stale.iter().map(|row| (*row.schedule_id, row.project_slug.as_str())).collect();
    assert_eq!(stale_ids, [(stale_mutation, "garimpo")]);
    Ok(())
}

#[tokio::test]
async fn a_heartbeat_dates_the_build_from_when_the_worker_first_reported_it() -> TestResult {
    let ci = Ci::new().await?;
    let id = database::types::WorkerId::try_from(ci.worker)?;
    let beat = async |build: Option<&str>| -> Result<
        database::queries::delivery::WorkerStanding,
        Box<dyn std::error::Error>,
    > {
        let build: Option<database::types::WorkerBuild> = build.map(str::parse).transpose()?;
        let hardware = database::queries::ci_workers::WorkerHardware {
            cpu_cores: 8.try_into()?,
            memory_mib: 16_384.try_into()?,
            disk_free_mib: 100_000.try_into()?,
        };
        let capabilities = database::types::ci::WorkerCapabilities::new(
            database::types::ci::NixCapability::Available { eval_jobs: true },
            true,
            false,
        );
        let outcome = ci
            .pool
            .write(async |connection| {
                database::queries::ci_workers::heartbeat_with_gate_and_budget(
                    connection,
                    id,
                    hardware,
                    capabilities,
                    true,
                    None,
                    None,
                    None,
                    database::queries::ci_workers::WorkerBudgetReport::Unsupported,
                    database::queries::ci_workers::NixDaemonMemoryReport::Unlimited,
                    build.as_ref(),
                )
                .await
            })
            .await?;
        assert!(matches!(outcome, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));
        let workers = ci
            .read(async |connection| {
                database::queries::delivery::list_worker_standings(connection).await
            })
            .await?;
        Ok(workers.into_iter().next().ok_or("one worker")?)
    };
    let reported = |build: &str, since| -> Result<_, Box<dyn std::error::Error>> {
        Ok(Some(database::queries::delivery::ReportedBuild { build: build.parse()?, since }))
    };
    let first = beat(Some("aaaaaaaa")).await?;
    assert_eq!(first.build, reported("aaaaaaaa", first.last_heartbeat_at)?);
    let again = beat(Some("aaaaaaaa")).await?;
    assert!(again.last_heartbeat_at > first.last_heartbeat_at);
    assert_eq!(again.build, first.build);
    let updated = beat(Some("bbbbbbbb")).await?;
    assert_eq!(updated.build, reported("bbbbbbbb", updated.last_heartbeat_at)?);
    let unknown = beat(None).await?;
    assert_eq!(unknown.build, None);
    Ok(())
}

#[tokio::test]
async fn default_branch_builds_are_recent_real_builds_of_the_named_ci_jobs() -> TestResult {
    let ci = Ci::new().await?;
    let garimpo = ci.project("garimpo").await?;
    let other = ci.project("elo").await?;
    let run = ci.run(garimpo, ("push", "main", "succeeded"), 600).await?;
    let done = ci.job(run, "quickstart", ("nix_build", "{}", "succeeded"), (600, 2)).await?;
    ci.client
        .execute(
            "INSERT INTO job_attempt_resources (
               job_id, attempt, project_id, job_name, required_arch, job_kind, worker_id, outcome,
               is_default_branch, from_cache, wall_time_ms, cpu_time_ms, recorded_at
             ) SELECT
               $1, listed.attempt, CASE WHEN listed.elsewhere THEN $3::bigint ELSE $2 END,
               listed.name::job_name,
               'x86_64', listed.kind::job_kind, $4, listed.outcome::job_state, listed.on_main,
               listed.cached, listed.millis, listed.millis * 2,
               now() - make_interval(days => listed.days_ago)
             FROM (VALUES
               (1, 'quickstart', 'nix_build', 'succeeded', TRUE, FALSE, FALSE, 1000, 29),
               (2, 'quickstart', 'step', 'succeeded', TRUE, FALSE, FALSE, 2000, 1),
               (3, 'quickstart', 'nix_build', 'succeeded', TRUE, FALSE, FALSE, 3000, 31),
               (4, 'quickstart', 'nix_build', 'failed', TRUE, FALSE, FALSE, 4000, 1),
               (5, 'quickstart', 'nix_build', 'succeeded', FALSE, FALSE, FALSE, 5000, 1),
               (6, 'quickstart', 'nix_build', 'succeeded', TRUE, TRUE, FALSE, 6000, 1),
               (7, 'quickstart', 'nix_build', 'succeeded', TRUE, FALSE, TRUE, 7000, 1),
               (8, 'quickstart', 'mutation', 'succeeded', TRUE, FALSE, FALSE, 8000, 1),
               (9, 'clippy', 'nix_build', 'succeeded', TRUE, FALSE, FALSE, 9000, 1)
             ) AS listed (
               attempt, name, kind, outcome, on_main, cached, elsewhere, millis, days_ago
             )",
            &[&done, &garimpo, &other, &ci.worker],
        )
        .await?;

    let project = database::types::ProjectId::try_from(garimpo)?;
    let name = database::types::JobName::try_from("quickstart")?;
    let builds = ci
        .read(async |connection| {
            database::queries::machine_minutes::list_default_branch_builds(
                connection,
                project,
                &[&name],
            )
            .await
        })
        .await?;
    let times: Vec<_> = builds
        .iter()
        .map(|build| (build.wall_time_ms.map(|ms| *ms), build.cpu_time_ms.map(|ms| *ms)))
        .collect();
    assert_eq!(times, [(Some(2_000), Some(4_000)), (Some(1_000), Some(2_000))]);
    assert!(builds.iter().all(|build| build.job_name == name));
    Ok(())
}

#[tokio::test]
async fn finished_pull_request_runs_include_the_ones_that_a_newer_push_cancelled() -> TestResult {
    let ci = Ci::new().await?;
    let garimpo = ci.project("garimpo").await?;
    let other = ci.project("elo").await?;
    let succeeded = ci.run(garimpo, ("pull_request", "1/head", "succeeded"), 60).await?;
    let cancelled = ci.run(garimpo, ("pull_request", "1/head", "user_requested"), 50).await?;
    let failed = ci.run(garimpo, ("pull_request", "1/head", "failed"), 40).await?;
    ci.run(garimpo, ("pull_request", "1/head", "running"), 30).await?;
    ci.run(garimpo, ("push", "main", "succeeded"), 20).await?;
    ci.run(other, ("pull_request", "1/head", "succeeded"), 10).await?;
    let newest = ci.run(garimpo, ("pull_request", "1/head", "succeeded"), 5).await?;
    ci.run(garimpo, ("pull_request", "1/head", "succeeded"), 1).await?;

    let project = database::types::ProjectId::try_from(garimpo)?;
    let newest_run = database::types::RunId::try_from(newest)?;
    let runs = ci
        .read(async |connection| {
            database::queries::machine_minutes::list_finished_pull_request_runs(
                connection, project, newest_run,
            )
            .await
        })
        .await?;
    let ids: Vec<i64> = runs.iter().map(|run| *run.id).collect();
    assert_eq!(ids, [newest, failed, cancelled, succeeded]);
    Ok(())
}
