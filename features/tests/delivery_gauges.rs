type TestResult = Result<(), Box<dyn std::error::Error>>;

async fn insert_worker(client: &tokio_postgres::Client) -> Result<i64, tokio_postgres::Error> {
    let row = client
        .query_one(
            "WITH token AS (
               INSERT INTO pairing_tokens (
                 code_rule, token_sha256, labels, created_at, expires_at, consumed_at
               ) VALUES (
                 'any_run', sha256(convert_to('pair-delivery', 'UTF8')), '{}',
                 now() - INTERVAL '30 days', now() - INTERVAL '29 days', now() - INTERVAL '30 days'
               ) RETURNING id
             )
             INSERT INTO workers (
               code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores,
               memory_mib, disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker,
               labels, max_concurrency, paused, accepting_work, created_at, last_heartbeat_at
             ) SELECT
               'any_run', 'delivery-worker'::ci_worker_name, id,
               sha256(convert_to('delivery-worker', 'UTF8')), 'online', 'linux', 'x86_64', 8,
               16384, 100000, TRUE, TRUE, TRUE, FALSE, '{}', 4, FALSE, TRUE,
               now() - INTERVAL '30 days', now()
             FROM token
             RETURNING id",
            &[],
        )
        .await?;
    Ok(row.get(0))
}

async fn insert_project(
    client: &tokio_postgres::Client,
    slug: &str,
) -> Result<i64, tokio_postgres::Error> {
    let row = client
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

async fn insert_run(
    client: &tokio_postgres::Client,
    project: i64,
    state: &str,
    minutes_ago: i32,
) -> Result<i64, tokio_postgres::Error> {
    let row = client
        .query_one(
            "WITH dated AS (SELECT now() - make_interval(mins => $3) AS at)
             INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state, version,
               created_at, started_at, finished_at, updated_at, state_since
             ) SELECT
               uuidv7(), $1, 'push'::run_trigger_event, 'refs/heads/main', repeat('a', 40),
               'lorenzolfm', $2::text::run_state, 1, at, at,
               CASE WHEN $2 = 'succeeded' THEN at END, at, at
             FROM dated
             RETURNING id",
            &[&project, &state, &minutes_ago],
        )
        .await?;
    Ok(row.get(0))
}

async fn insert_job(
    client: &tokio_postgres::Client,
    run: i64,
    worker: i64,
    name: &str,
    state: &str,
    minutes_ago: i32,
) -> Result<i64, tokio_postgres::Error> {
    let row = client
        .query_one(
            "WITH dated AS (SELECT now() - make_interval(mins => $5) AS at)
             INSERT INTO jobs (
               public_id, run_id, name, kind, depends_on, required_arch, required_labels,
               spec_json, state, attempt, max_attempts, worker_id, lease_id, lease_expires_at,
               summary_json, created_at, started_at, finished_at, updated_at
             ) SELECT
               uuidv7(), $1, $3::text::job_name, 'step'::job_kind, '{}', 'x86_64', '{}',
               '{}'::jsonb, $4::text::job_state, 1, 3, $2, 1,
               CASE WHEN $4 = 'running' THEN now() + INTERVAL '1 minute' END,
               '{}', at, at, CASE WHEN $4 = 'succeeded' THEN at END, at
             FROM dated
             RETURNING id",
            &[&run, &worker, &name, &state, &minutes_ago],
        )
        .await?;
    Ok(row.get(0))
}

async fn insert_samples(
    client: &tokio_postgres::Client,
    job: i64,
    project: i64,
    worker: i64,
    name: &str,
    count: i32,
    step_ms: i64,
) -> Result<(), tokio_postgres::Error> {
    if count == 0 {
        return Ok(());
    }
    client
        .execute(
            "INSERT INTO job_attempt_resources (
               job_id, attempt, project_id, job_name, required_arch, job_kind, worker_id, outcome,
               is_default_branch, from_cache, wall_time_ms, recorded_at
             ) SELECT
               $1, n::smallint, $2, $4::text::job_name, 'x86_64', 'step', $3,
               'succeeded'::job_state, FALSE, FALSE, n::bigint * $6,
               now() - make_interval(mins => 60 - n)
             FROM generate_series(1, $5) AS n",
            &[&job, &project, &worker, &name, &count, &step_ms],
        )
        .await?;
    Ok(())
}

fn check_readings(readings: &[features::delivery::Reading], metric: &str) -> Vec<(String, f64)> {
    readings
        .iter()
        .filter(|reading| reading.metric == metric)
        .filter_map(|reading| {
            reading
                .labels
                .iter()
                .find(|(key, _)| *key == features::metrics::ATTR_CHECK_NAME)
                .map(|(_, value)| (value.clone(), reading.value))
        })
        .collect()
}

fn check_names(readings: &[features::delivery::Reading], metric: &str) -> Vec<String> {
    check_readings(readings, metric).into_iter().map(|(name, _)| name).collect()
}

#[tokio::test]
async fn long_running_job_durations_use_constant_select_queries() -> TestResult {
    let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let connections = std::num::NonZeroU16::new(2).ok_or("two connections")?;
    let wait =
        database::WaitTimeout::new(std::time::Duration::from_secs(10)).ok_or("ten second wait")?;
    let pool = database::testing::pool(test_database.url(), connections, wait)?;

    let worker = insert_worker(&client).await?;
    let project = insert_project(&client, "garimpo").await?;
    let running = insert_run(&client, project, "running", 60).await?;
    let earlier = insert_run(&client, project, "succeeded", 600).await?;

    let count_selects = || -> u64 {
        meters.force_flush().unwrap();
        let exported = metrics.get_finished_metrics().unwrap();
        let last = exported.last().unwrap();
        last.scope_metrics()
            .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
            .filter(|metric| metric.name() == "db.client.operation.duration")
            .flat_map(|metric| {
                let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                    opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
                ) = metric.data()
                else {
                    panic!("db.client.operation.duration is a histogram");
                };
                histogram.data_points().cloned().collect::<Vec<_>>()
            })
            .filter(|point| {
                point.attributes().any(|kv| {
                    kv.key.as_str() == "db.operation.name" && kv.value.as_str() == "SELECT"
                })
            })
            .map(|point| point.count())
            .sum()
    };

    let _warm = pool.read(async |conn| features::delivery::read(conn).await).await?;

    let before_zero = count_selects();
    let zero_readings = pool.read(async |conn| features::delivery::read(conn).await).await?;
    let selects_with_zero = count_selects() - before_zero;
    assert_eq!(
        check_names(&zero_readings, features::delivery::JOB_RUNNING_DURATION),
        Vec::<String>::new()
    );
    assert_eq!(
        check_names(&zero_readings, features::delivery::JOB_RUNNING_P95),
        Vec::<String>::new()
    );

    insert_job(&client, running, worker, "check-0", "running", 50).await?;
    let done_0 = insert_job(&client, earlier, worker, "check-0", "succeeded", 600).await?;
    insert_samples(&client, done_0, project, worker, "check-0", 5, 10_000).await?;

    let before_one = count_selects();
    let one_readings = pool.read(async |conn| features::delivery::read(conn).await).await?;
    let selects_with_one = count_selects() - before_one;
    assert_eq!(selects_with_one, selects_with_zero + 1);
    assert_eq!(check_names(&one_readings, features::delivery::JOB_RUNNING_DURATION), ["check-0"]);
    assert_eq!(
        check_readings(&one_readings, features::delivery::JOB_RUNNING_P95),
        [("check-0".to_owned(), 48.0)]
    );

    for (index, (name, samples, step_ms)) in [
        ("check-1", 5, 20_000_i64),
        ("check-2", 5, 30_000_i64),
        ("check-3", 4, 40_000_i64),
        ("check-4", 0, 50_000_i64),
    ]
    .into_iter()
    .enumerate()
    {
        let ago = 45 - i32::try_from(index)?;
        insert_job(&client, running, worker, name, "running", ago).await?;
        let done = insert_job(&client, earlier, worker, name, "succeeded", 600).await?;
        insert_samples(&client, done, project, worker, name, samples, step_ms).await?;
    }

    let before_five = count_selects();
    let five_readings = pool.read(async |conn| features::delivery::read(conn).await).await?;
    let selects_with_five = count_selects() - before_five;
    assert_eq!(selects_with_five, selects_with_one);
    assert_eq!(
        check_names(&five_readings, features::delivery::JOB_RUNNING_DURATION),
        ["check-0", "check-1", "check-2", "check-3", "check-4"]
    );
    assert_eq!(
        check_readings(&five_readings, features::delivery::JOB_RUNNING_P95),
        [("check-0".to_owned(), 48.0), ("check-1".to_owned(), 96.0), ("check-2".to_owned(), 144.0),]
    );
    Ok(())
}
