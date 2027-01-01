async fn connect()
-> Result<(database::testing::TestDatabase, tokio_postgres::Client), tokio_postgres::Error> {
    let test_database = database::testing::test_database().await;
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    Ok((test_database, client))
}

async fn seed_project_and_worker(
    client: &tokio_postgres::Client,
) -> Result<(i64, i64, i64, i64), tokio_postgres::Error> {
    let project_id: i64 = client
        .query_one(
            "INSERT INTO projects (
               public_id, slug, github_owner, github_repo, github_repo_id, installation_id,
               default_branch, visibility, trusted_authors_only, trusted_authors, allow_forks,
               default_labels, synced_config_toml, config_override_toml, enabled,
               created_at, updated_at
             ) VALUES (
               uuidv7(), 'elo', 'lorenzolfm', 'elo', 1001, 2001,
               'main', 'private', true, ARRAY['lorenzolfm'], false,
               ARRAY['builder'], NULL, NULL, true,
               now(), now()
             ) RETURNING id",
            &[],
        )
        .await?
        .get(0);

    let fuzz_target_id: i64 = client
        .query_one(
            "INSERT INTO targets (
               public_id, project_id, name, kind, image, cpu_millicores, memory_mib,
               default_duration_seconds, enabled, created_at, updated_at
             ) VALUES (
               uuidv7(), $1, 'cbor_reader', 'fuzz', 'ghcr.io/lorenzolfm/elo-fuzz:main', 2000, 2048,
               3600, true, now(), now()
             ) RETURNING id",
            &[&project_id],
        )
        .await?
        .get(0);

    let mutation_target_id: i64 = client
        .query_one(
            "INSERT INTO targets (
               public_id, project_id, name, kind, image, cpu_millicores, memory_mib,
               default_duration_seconds, enabled, created_at, updated_at
             ) VALUES (
               uuidv7(), $1, 'mutants_core', 'mutation', NULL, 4000, 4096,
               7200, true, now(), now()
             ) RETURNING id",
            &[&project_id],
        )
        .await?
        .get(0);

    let token_id: i64 = client
        .query_one(
            "INSERT INTO pairing_tokens (
               code_rule, token_sha256, labels, created_at, expires_at, consumed_at
             ) VALUES (
               'any_run', decode(repeat('aa', 32), 'hex'), ARRAY['builder'],
               now(), now() + INTERVAL '1 hour', now()
             ) RETURNING id",
            &[],
        )
        .await?
        .get(0);

    let worker_id: i64 = client
        .query_one(
            "INSERT INTO workers (
               code_rule, name, paired_from_token_id, token_sha256, status, os, arch,
               cpu_cores, memory_mib, disk_free_mib, cap_nix, cap_nix_eval_jobs,
               cap_podman, cap_docker, labels, max_concurrency, paused,
               accepting_work, created_at, last_heartbeat_at, revoked_at
             ) VALUES (
               'any_run', 'ci-server', $1, decode(repeat('bb', 32), 'hex'), 'online', 'linux',
               'x86_64',
               8, 16384, 100000, true, true,
               true, false, ARRAY['builder'], 2, false,
               true, now(), now(), NULL
             ) RETURNING id",
            &[&token_id],
        )
        .await?
        .get(0);

    Ok((project_id, fuzz_target_id, mutation_target_id, worker_id))
}

#[tokio::test]
async fn extended_batch_job_states_and_kind_invariants_are_enforced_in_postgres() {
    let (_db, client) = connect().await.unwrap();
    let (project_id, fuzz_target_id, mutation_target_id, worker_id) =
        seed_project_and_worker(&client).await.unwrap();

    let run_id: i64 = client
        .query_one(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, base_sha,
               pr_number, actor, state, cancel_reason, version,
               created_at, started_at, finished_at, updated_at
             ) VALUES (
               uuidv7(), $1, 'schedule', 'refs/heads/main', repeat('a', 40), NULL,
               NULL, 'lorenzolfm', 'running', NULL, 1,
               now(), now(), NULL, now()
             ) RETURNING id",
            &[&project_id],
        )
        .await
        .unwrap()
        .get(0);

    let fuzz_job_id: i64 = client
        .query_one(
            "INSERT INTO jobs (
               public_id, run_id, target_id, name, kind, depends_on, required_arch,
               required_labels, spec_json, state, attempt, max_attempts, worker_id,
               lease_id, lease_expires_at, github_check_run_id, summary_markdown,
               summary_json, exit_code, created_at, started_at, stopping_at,
               finished_at, updated_at
             ) VALUES (
               uuidv7(), $1, $2, 'fuzz:cbor_reader', 'fuzz', ARRAY[]::text[], 'x86_64',
               ARRAY['builder'], '{}'::jsonb, 'queued', 0, 3, NULL,
               0, NULL, NULL, NULL,
               '{}'::jsonb, NULL, now(), NULL, NULL,
               NULL, now()
             ) RETURNING id",
            &[&run_id, &fuzz_target_id],
        )
        .await
        .unwrap()
        .get(0);

    client
        .execute(
            "UPDATE jobs
                SET state = 'leased', worker_id = $2, lease_id = 1, attempt = 1,
                    lease_expires_at = now() + INTERVAL '5 minutes', updated_at = now()
              WHERE id = $1",
            &[&fuzz_job_id, &worker_id],
        )
        .await
        .unwrap();

    client
        .execute(
            "UPDATE jobs
                SET state = 'running', started_at = now(), updated_at = now()
              WHERE id = $1",
            &[&fuzz_job_id],
        )
        .await
        .unwrap();

    client
        .execute(
            "UPDATE jobs
                SET state = 'stopping', stopping_at = now(),
                    lease_expires_at = now() + INTERVAL '10 minutes', updated_at = now()
              WHERE id = $1",
            &[&fuzz_job_id],
        )
        .await
        .unwrap();

    let wrong_incomplete = client
        .execute(
            "UPDATE jobs
                SET state = 'incomplete', lease_expires_at = NULL,
                    finished_at = now(), updated_at = now()
              WHERE id = $1",
            &[&fuzz_job_id],
        )
        .await;
    assert!(wrong_incomplete.is_err(), "fuzz job must not transition to incomplete");

    client
        .execute(
            "UPDATE jobs
                SET state = 'crashed', lease_expires_at = NULL,
                    finished_at = now(), updated_at = now()
              WHERE id = $1",
            &[&fuzz_job_id],
        )
        .await
        .unwrap();

    let mutation_job_id: i64 = client
        .query_one(
            "INSERT INTO jobs (
               public_id, run_id, target_id, name, kind, depends_on, required_arch,
               required_labels, spec_json, state, attempt, max_attempts, worker_id,
               lease_id, lease_expires_at, github_check_run_id, summary_markdown,
               summary_json, exit_code, created_at, started_at, stopping_at,
               finished_at, updated_at
             ) VALUES (
               uuidv7(), $1, $2, 'mutants:core', 'mutation', ARRAY[]::text[], 'x86_64',
               ARRAY['builder'], '{}'::jsonb, 'queued', 0, 3, NULL,
               0, NULL, NULL, NULL,
               '{}'::jsonb, NULL, now(), NULL, NULL,
               NULL, now()
             ) RETURNING id",
            &[&run_id, &mutation_target_id],
        )
        .await
        .unwrap()
        .get(0);

    client
        .execute(
            "UPDATE jobs
                SET state = 'leased', worker_id = $2, lease_id = 1, attempt = 1,
                    lease_expires_at = now() + INTERVAL '5 minutes', updated_at = now()
              WHERE id = $1",
            &[&mutation_job_id, &worker_id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE jobs
                SET state = 'running', started_at = now(), updated_at = now()
              WHERE id = $1",
            &[&mutation_job_id],
        )
        .await
        .unwrap();

    let wrong_crashed = client
        .execute(
            "UPDATE jobs
                SET state = 'crashed', lease_expires_at = NULL,
                    finished_at = now(), updated_at = now()
              WHERE id = $1",
            &[&mutation_job_id],
        )
        .await;
    assert!(wrong_crashed.is_err(), "mutation job must not transition to crashed");

    client
        .execute(
            "UPDATE jobs
                SET state = 'incomplete', lease_expires_at = NULL,
                    finished_at = now(), updated_at = now()
              WHERE id = $1",
            &[&mutation_job_id],
        )
        .await
        .unwrap();

    let preempted_job_id: i64 = client
        .query_one(
            "INSERT INTO jobs (
               public_id, run_id, target_id, name, kind, depends_on, required_arch,
               required_labels, spec_json, state, attempt, max_attempts, worker_id,
               lease_id, lease_expires_at, github_check_run_id, summary_markdown,
               summary_json, exit_code, created_at, started_at, stopping_at,
               finished_at, updated_at
             ) VALUES (
               uuidv7(), $1, $2, 'fuzz:preempted', 'fuzz', ARRAY[]::text[], 'x86_64',
               ARRAY['builder'], '{}'::jsonb, 'queued', 0, 2, NULL,
               0, NULL, NULL, NULL,
               '{}'::jsonb, NULL, now(), NULL, NULL,
               NULL, now()
             ) RETURNING id",
            &[&run_id, &fuzz_target_id],
        )
        .await
        .unwrap()
        .get(0);

    client
        .execute(
            "UPDATE jobs
                SET state = 'leased', worker_id = $2, lease_id = 1, attempt = 1,
                    lease_expires_at = now() + INTERVAL '5 minutes', updated_at = now()
              WHERE id = $1",
            &[&preempted_job_id, &worker_id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE jobs
                SET state = 'preempted', lease_expires_at = NULL,
                    finished_at = now(), updated_at = now()
              WHERE id = $1",
            &[&preempted_job_id],
        )
        .await
        .unwrap();

    let mismatched_target = client
        .execute(
            "INSERT INTO jobs (
               public_id, run_id, target_id, name, kind, depends_on, required_arch,
               required_labels, spec_json, state, attempt, max_attempts, worker_id,
               lease_id, lease_expires_at, github_check_run_id, summary_markdown,
               summary_json, exit_code, created_at, started_at, stopping_at,
               finished_at, updated_at
             ) VALUES (
               uuidv7(), $1, $2, 'bad:kind', 'fuzz', ARRAY[]::text[], 'x86_64',
               ARRAY[]::text[], '{}'::jsonb, 'queued', 0, 1, NULL,
               0, NULL, NULL, NULL,
               '{}'::jsonb, NULL, now(), NULL, NULL,
               NULL, now()
             )",
            &[&run_id, &mutation_target_id],
        )
        .await;
    assert!(mismatched_target.is_err(), "job target kind must match job kind");

    let non_crash_ack = client
        .execute(
            "INSERT INTO job_artifacts (
               public_id, job_id, kind, relative_path, size_bytes, sha256,
               metadata_json, acknowledged_at, created_at
             ) VALUES (
               uuidv7(), $1, 'mutation_report', 'projects/elo/reports/run-1.json', 128,
               decode(repeat('cc', 32), 'hex'), '{}'::jsonb, now(), now()
             )",
            &[&mutation_job_id],
        )
        .await;
    assert!(non_crash_ack.is_err(), "only crash artifacts may be acknowledged");

    let crash_artifact_id: i64 = client
        .query_one(
            "INSERT INTO job_artifacts (
               public_id, job_id, kind, relative_path, size_bytes, sha256,
               metadata_json, acknowledged_at, created_at
             ) VALUES (
               uuidv7(), $1, 'crash', 'projects/elo/crashes/cbor-deadbeef-panic-aa', 64,
               decode(repeat('dd', 32), 'hex'), '{}'::jsonb, NULL, now()
             ) RETURNING id",
            &[&fuzz_job_id],
        )
        .await
        .unwrap()
        .get(0);
    assert!(crash_artifact_id > 0);

    let mutation_artifact_id: i64 = client
        .query_one(
            "INSERT INTO job_artifacts (
               public_id, job_id, kind, relative_path, size_bytes, sha256,
               metadata_json, acknowledged_at, created_at
             ) VALUES (
               uuidv7(), $1, 'mutation_report', 'projects/elo/reports/run-1/outcomes.json', 64,
               decode(repeat('ee', 32), 'hex'), '{}'::jsonb, NULL, now()
             ) RETURNING id",
            &[&mutation_job_id],
        )
        .await
        .unwrap()
        .get(0);
    let store_payload = async |artifact_id: i64, len: i32| {
        client
            .execute(
                "INSERT INTO job_artifact_payloads (artifact_id, content)
                 VALUES ($1, decode(repeat('00', $2), 'hex'))",
                &[&artifact_id, &len],
            )
            .await
    };
    let crash_over = store_payload(crash_artifact_id, 16_777_217).await;
    assert!(crash_over.is_err(), "a crash payload stays within 16 MiB");
    store_payload(crash_artifact_id, 16_777_216).await.unwrap();
    let mutation_over = store_payload(mutation_artifact_id, 33_554_433).await;
    assert!(mutation_over.is_err(), "a mutation report payload stays within 32 MiB");
    store_payload(mutation_artifact_id, 33_554_432).await.unwrap();
    let crash_grown = client
        .execute(
            "UPDATE job_artifact_payloads SET content = content || '\\x00'::bytea
              WHERE artifact_id = $1",
            &[&crash_artifact_id],
        )
        .await;
    assert!(crash_grown.is_err(), "an update can't grow a crash payload past 16 MiB");
}

#[tokio::test]
#[expect(
    clippy::disallowed_types,
    reason = "integration test builds a database_runtime pool to exercise project queries"
)]
async fn project_config_sync_error_lifecycle_and_truncation() {
    let (test_db, client) = connect().await.unwrap();
    let (project_id_raw, _, _, _) = seed_project_and_worker(&client).await.unwrap();
    let project_id = database::types::ProjectId::try_from(project_id_raw).unwrap();
    let (db, _close) = database_runtime::Database::build_with_budgeting(
        test_db.database_url(),
        database_runtime::PoolOptions::new(
            "test",
            std::num::NonZeroU16::new(2).unwrap(),
            database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        ),
        database::Budgeting::WhenScoped,
    );
    let pool = db.pool();

    let valid_toml: database::types::ConfigToml = "[project]\nslug = \"elo\"\n".parse().unwrap();
    let synced = database::within(
        database::Budget::of(1),
        pool.write({
            let valid_toml = valid_toml.clone();
            async move |connection| {
                database::queries::projects::save_synced_config(connection, project_id, &valid_toml)
                    .await
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(synced.synced_config_toml.as_ref(), Some(&valid_toml));
    assert_eq!(synced.config_sync_error, None);
    assert_eq!(synced.config_sync_error_at, None);

    let oversized =
        format!("{}é", "x".repeat(database::queries::projects::CONFIG_SYNC_ERROR_BYTES_MAX - 1));
    let errored = database::within(
        database::Budget::of(1),
        pool.write({
            let oversized = oversized.clone();
            async move |connection| {
                database::queries::projects::record_config_sync_error(
                    connection, project_id, &oversized,
                )
                .await
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(errored.synced_config_toml.as_ref(), Some(&valid_toml));
    assert_eq!(
        errored.config_sync_error.as_deref().map(str::len),
        Some(database::queries::projects::CONFIG_SYNC_ERROR_BYTES_MAX - 1),
    );
    assert!(errored.config_sync_error_at.is_some());

    let cleared = database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            database::queries::projects::clear_config_sync_error(connection, project_id).await
        }),
    )
    .await
    .unwrap()
    .expect("clearing an existing error returns updated row");
    assert_eq!(cleared.synced_config_toml.as_ref(), Some(&valid_toml));
    assert_eq!(cleared.config_sync_error, None);
    assert_eq!(cleared.config_sync_error_at, None);

    let oversized_error = "x".repeat(database::queries::projects::CONFIG_SYNC_ERROR_BYTES_MAX + 1);
    for (error, at, constraint) in [
        (Some("unpaired"), None, "projects_config_sync_error_paired"),
        (None, Some("2026-12-18T00:00:00Z"), "projects_config_sync_error_paired"),
        (Some(""), Some("2026-12-18T00:00:00Z"), "projects_config_sync_error_bounds"),
        (
            Some(oversized_error.as_str()),
            Some("2026-12-18T00:00:00Z"),
            "projects_config_sync_error_bounds",
        ),
    ] {
        let rejected = client
            .execute(
                "UPDATE projects
                    SET config_sync_error = $2, config_sync_error_at = $3::text::timestamptz
                  WHERE id = $1",
                &[&project_id_raw, &error, &at],
            )
            .await
            .unwrap_err();
        assert_eq!(rejected.as_db_error().unwrap().constraint(), Some(constraint));
    }

    let already_clear = database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            database::queries::projects::clear_config_sync_error(connection, project_id).await
        }),
    )
    .await
    .unwrap();
    assert!(already_clear.is_none());

    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            database::queries::projects::record_config_sync_error(
                connection,
                project_id,
                "unknown field `foo`",
            )
            .await
        }),
    )
    .await
    .unwrap();

    let recovered = database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            database::queries::projects::save_synced_config(connection, project_id, &valid_toml)
                .await
        }),
    )
    .await
    .unwrap();
    assert_eq!(recovered.config_sync_error, None);
    assert_eq!(recovered.config_sync_error_at, None);
}
