const PROJECT: &str = "
    INSERT INTO projects (
      public_id, slug, github_owner, github_repo, default_branch, visibility,
      trusted_authors_only, trusted_authors, allow_forks, default_labels,
      enabled, created_at, updated_at
    ) VALUES (
      '019a0000-0000-7000-8000-000000000001', 'sched-demo', 'lorenzolfm', 'sched-demo', 'main',
      'public', FALSE, ARRAY[]::TEXT[], FALSE, ARRAY[]::TEXT[],
      TRUE, '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
    )";

const RUN_SQL: &str = "
    INSERT INTO runs (
      public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
      version, created_at, started_at, updated_at
    ) VALUES (
      '019a0000-0000-7000-8000-000000000002',
      (SELECT id FROM projects WHERE slug = 'sched-demo'),
      'schedule', 'refs/heads/main', '0123456789abcdef0123456789abcdef01234567',
      'garimpo[bot]', 'running', 1,
      '2026-12-16 04:00:00+00', '2026-12-16 04:00:00+00', '2026-12-16 04:00:00+00'
    )";

async fn setup()
-> Result<(database::testing::TestDatabase, tokio_postgres::Client), tokio_postgres::Error> {
    let test_database = database::testing::test_database().await;
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    client.batch_execute(PROJECT).await?;
    Ok((test_database, client))
}

fn db_error(
    result: &Result<(), tokio_postgres::Error>,
) -> Option<(tokio_postgres::error::SqlState, Option<String>)> {
    let error = result.as_ref().err()?.as_db_error()?;
    Some((error.code().clone(), error.constraint().map(str::to_owned)))
}

#[tokio::test]
async fn schedule_domains_time_zone_trigger_and_dst_conversion_are_enforced() {
    let (_db, client) = setup().await.unwrap();

    let valid_insert = "
        INSERT INTO schedules (
          public_id, project_id, kind, capacity_unit, days_of_week,
          start_minute_of_day, time_zone, duration_seconds, enabled, created_at, updated_at
        ) VALUES (
          '019a0000-0000-7000-8000-000000000010',
          (SELECT id FROM projects WHERE slug = 'sched-demo'),
          'fuzz', 'unit-a', 127, 60, 'America/Sao_Paulo', 14400, TRUE,
          '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
        )";
    client.batch_execute(valid_insert).await.unwrap();

    let starts: Vec<String> = client
        .query_one(
            "SELECT ARRAY(
               SELECT to_char(ts AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
               FROM unnest(schedule_starts_for_dates(
                 ARRAY[DATE '2026-12-17', DATE '2026-12-18'],
                 60::minute_of_day,
                 'America/Sao_Paulo'::iana_time_zone
               )) AS ts
             )",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(starts, vec!["2026-12-17T04:00:00Z", "2026-12-18T04:00:00Z"]);

    let bad_tz = client
        .batch_execute(
            "INSERT INTO schedules (
               public_id, project_id, kind, capacity_unit, days_of_week,
               start_minute_of_day, time_zone, duration_seconds, enabled, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000011',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-a', 127, 60, 'Mars/Olympus', 14400, TRUE,
               '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await;
    assert_eq!(
        db_error(&bad_tz),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("schedules_valid_time_zone".to_owned()),
        )),
    );

    let bad_days = client
        .batch_execute("SELECT 0::days_of_week_mask")
        .await
        .map_err(|error| error.as_db_error().map(|db| db.code().clone()));
    assert_eq!(bad_days, Err(Some(tokio_postgres::error::SqlState::CHECK_VIOLATION)));

    let bad_minute = client
        .batch_execute("SELECT 1440::minute_of_day")
        .await
        .map_err(|error| error.as_db_error().map(|db| db.code().clone()));
    assert_eq!(bad_minute, Err(Some(tokio_postgres::error::SqlState::CHECK_VIOLATION)));

    let bad_unit = client
        .batch_execute("SELECT 'UPPER_CASE'::capacity_unit_id")
        .await
        .map_err(|error| error.as_db_error().map(|db| db.code().clone()));
    assert_eq!(bad_unit, Err(Some(tokio_postgres::error::SqlState::CHECK_VIOLATION)));
}

#[tokio::test]
async fn slots_enforce_half_open_non_overlap_state_transitions_and_schedule_uniqueness() {
    let (_db, client) = setup().await.unwrap();
    client.batch_execute(RUN_SQL).await.unwrap();

    client
        .batch_execute(
            "INSERT INTO schedules (
               public_id, project_id, kind, capacity_unit, days_of_week,
               start_minute_of_day, time_zone, duration_seconds, enabled, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000020',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-a', 127, 60, 'America/Sao_Paulo', 14400, TRUE,
               '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await
        .unwrap();

    client
        .batch_execute(
            "INSERT INTO slots (
               public_id, schedule_id, schedule_date, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000021',
               (SELECT id FROM schedules LIMIT 1),
               DATE '2026-12-17',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-a',
               '2026-12-17 04:00:00+00', '2026-12-17 08:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await
        .unwrap();

    let overlap = client
        .batch_execute(
            "INSERT INTO slots (
               public_id, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000022',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'mutation', 'unit-a',
               '2026-12-17 07:00:00+00', '2026-12-17 09:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await;
    assert_eq!(
        db_error(&overlap),
        Some((
            tokio_postgres::error::SqlState::EXCLUSION_VIOLATION,
            Some("slots_no_overlap".to_owned()),
        )),
    );

    client
        .batch_execute(
            "INSERT INTO slots (
               public_id, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000023',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'mutation', 'unit-a',
               '2026-12-17 08:00:00+00', '2026-12-17 10:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await
        .unwrap();

    client
        .batch_execute(
            "INSERT INTO slots (
               public_id, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000024',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-b',
               '2026-12-17 04:00:00+00', '2026-12-17 08:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await
        .unwrap();

    client
        .batch_execute(
            "UPDATE slots SET status = 'cancelled', updated_at = '2026-12-16 01:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-000000000021'",
        )
        .await
        .unwrap();

    let resurrect = client
        .batch_execute(
            "UPDATE slots SET status = 'scheduled', updated_at = '2026-12-16 02:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-000000000021'",
        )
        .await;
    assert_eq!(
        db_error(&resurrect),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("slots_state_transition".to_owned()),
        )),
    );

    client
        .batch_execute(
            "INSERT INTO slots (
               public_id, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000025',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-a',
               '2026-12-17 04:00:00+00', '2026-12-17 08:00:00+00',
               'scheduled', '2026-12-16 01:05:00+00', '2026-12-16 01:05:00+00'
             )",
        )
        .await
        .unwrap();

    let duplicate_night = client
        .batch_execute(
            "INSERT INTO slots (
               public_id, schedule_id, schedule_date, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000026',
               (SELECT id FROM schedules LIMIT 1),
               DATE '2026-12-17',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-c',
               '2026-12-17 12:00:00+00', '2026-12-17 14:00:00+00',
               'scheduled', '2026-12-16 01:05:00+00', '2026-12-16 01:05:00+00'
             )",
        )
        .await;
    assert_eq!(
        db_error(&duplicate_night),
        Some((
            tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
            Some("slots_one_per_schedule_date".to_owned()),
        )),
    );

    let delete_cancelled = client
        .batch_execute("DELETE FROM slots WHERE public_id = '019a0000-0000-7000-8000-000000000021'")
        .await;
    assert_eq!(
        db_error(&delete_cancelled),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("slots_delete_only_scheduled_from_schedule".to_owned()),
        )),
    );

    client
        .batch_execute(
            "UPDATE slots
             SET status = 'active',
                 run_id = (SELECT id FROM runs LIMIT 1),
                 updated_at = '2026-12-17 04:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-000000000025'",
        )
        .await
        .unwrap();
    client
        .batch_execute(
            "UPDATE slots
             SET status = 'completed',
                 updated_at = '2026-12-17 08:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-000000000025'",
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn concurrent_overlapping_inserts_on_one_capacity_unit_admit_only_one() {
    let (test_database, _setup_client) = setup().await.unwrap();
    let url = test_database.url().to_owned();
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));

    let run_one = |uuid: &'static str| {
        let url = url.clone();
        let barrier = std::sync::Arc::clone(&barrier);
        async move {
            let (client, connection) =
                tokio_postgres::connect(&url, tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(connection);
            barrier.wait().await;
            client
                .batch_execute(&format!(
                    "BEGIN ISOLATION LEVEL READ COMMITTED;
                     INSERT INTO slots (
                       public_id, project_id, kind, capacity_unit,
                       starts_at, ends_at, status, created_at, updated_at
                     ) VALUES (
                       '{uuid}',
                       (SELECT id FROM projects WHERE slug = 'sched-demo'),
                       'fuzz', 'unit-race',
                       '2026-12-18 04:00:00+00', '2026-12-18 08:00:00+00',
                       'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
                     );
                     COMMIT;"
                ))
                .await
        }
    };

    let (first, second) = tokio::join!(
        run_one("019a0000-0000-7000-8000-000000000031"),
        run_one("019a0000-0000-7000-8000-000000000032"),
    );

    let results = [first, second];
    let ok_count = results.iter().filter(|result| result.is_ok()).count();
    let err_count = results.iter().filter(|result| result.is_err()).count();
    assert_eq!((ok_count, err_count), (1, 1), "expected one success and one refusal: {results:?}");
    let refused = results.iter().find(|result| result.is_err()).unwrap();
    assert_eq!(
        db_error(refused),
        Some((
            tokio_postgres::error::SqlState::EXCLUSION_VIOLATION,
            Some("slots_no_overlap".to_owned()),
        )),
    );
}

#[tokio::test]
async fn multi_row_insert_with_overlapping_slots_is_rejected() {
    let (_db, client) = setup().await.unwrap();
    let result = client
        .batch_execute(
            "INSERT INTO slots (
               public_id, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES
             (
               '019a0000-0000-7000-8000-000000000041',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-multi',
               '2026-12-18 04:00:00+00', '2026-12-18 08:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             ),
             (
               '019a0000-0000-7000-8000-000000000042',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-multi',
               '2026-12-18 07:00:00+00', '2026-12-18 09:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await;
    assert_eq!(
        db_error(&result),
        Some((
            tokio_postgres::error::SqlState::EXCLUSION_VIOLATION,
            Some("slots_no_overlap".to_owned()),
        )),
    );
}

#[tokio::test]
async fn concurrent_serializable_overlapping_inserts_admit_only_one() {
    let (test_database, setup_client) = setup().await.unwrap();
    let url = test_database.url().to_owned();
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));

    let run_one = |uuid: &'static str| {
        let url = url.clone();
        let barrier = std::sync::Arc::clone(&barrier);
        async move {
            let (client, connection) =
                tokio_postgres::connect(&url, tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(connection);
            barrier.wait().await;
            client
                .batch_execute(&format!(
                    "BEGIN ISOLATION LEVEL SERIALIZABLE;
                     INSERT INTO slots (
                       public_id, project_id, kind, capacity_unit,
                       starts_at, ends_at, status, created_at, updated_at
                     ) VALUES (
                       '{uuid}',
                       (SELECT id FROM projects WHERE slug = 'sched-demo'),
                       'fuzz', 'unit-serializable',
                       '2026-12-19 04:00:00+00', '2026-12-19 08:00:00+00',
                       'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
                     );
                     COMMIT;"
                ))
                .await
        }
    };

    let (first, second) = tokio::join!(
        run_one("019a0000-0000-7000-8000-000000000051"),
        run_one("019a0000-0000-7000-8000-000000000052"),
    );

    let results = [first, second];
    let ok_count = results.iter().filter(|result| result.is_ok()).count();
    let err_count = results.iter().filter(|result| result.is_err()).count();
    assert_eq!((ok_count, err_count), (1, 1), "expected one commit and one abort: {results:?}");

    let count: i64 = setup_client
        .query_one("SELECT count(*) FROM slots WHERE capacity_unit = 'unit-serializable'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 1);
}

#[tokio::test]
async fn admin_logs_accepts_schedules_service_methods_and_refuses_other_public_services() {
    let (_db, client) = setup().await.unwrap();
    client
        .batch_execute(
            "INSERT INTO admin_logs (method, at)
             VALUES ('/garimpo.v1.SchedulesService/BookSlot', '2026-12-16 00:00:00+00')",
        )
        .await
        .unwrap();

    let bad = client
        .batch_execute(
            "INSERT INTO admin_logs (method, at)
             VALUES ('/garimpo.v1.GarimpoService/Ping', '2026-12-16 00:00:00+00')",
        )
        .await;
    assert_eq!(
        db_error(&bad),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("admin_method_of_the_admin_service".to_owned()),
        )),
    );
}

#[tokio::test]
async fn store_enforces_single_active_per_unit_cross_project_agreement_and_finite_timestamps() {
    let (_db, client) = setup().await.unwrap();
    client.batch_execute(RUN_SQL).await.unwrap();
    client
        .batch_execute(
            "INSERT INTO projects (
               public_id, slug, github_owner, github_repo, default_branch, visibility,
               trusted_authors_only, trusted_authors, allow_forks, default_labels,
               enabled, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000091', 'other-demo', 'lorenzolfm', 'other-demo',
               'main', 'public', FALSE, ARRAY[]::TEXT[], FALSE, ARRAY[]::TEXT[],
               TRUE, '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             );
             INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
               version, created_at, started_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000092',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'schedule', 'refs/heads/main', '0123456789abcdef0123456789abcdef01234567',
               'garimpo[bot]', 'running', 1,
               '2026-12-16 08:00:00+00', '2026-12-16 08:00:00+00', '2026-12-16 08:00:00+00'
             );
             INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
               version, created_at, started_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000093',
               (SELECT id FROM projects WHERE slug = 'other-demo'),
               'schedule', 'refs/heads/main', '0123456789abcdef0123456789abcdef01234567',
               'garimpo[bot]', 'running', 1,
               '2026-12-16 08:00:00+00', '2026-12-16 08:00:00+00', '2026-12-16 08:00:00+00'
             );
             INSERT INTO schedules (
               public_id, project_id, kind, capacity_unit, days_of_week,
               start_minute_of_day, time_zone, duration_seconds, enabled, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000094',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-strict', 127, 60, 'UTC', 3600, TRUE,
               '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             );",
        )
        .await
        .unwrap();

    let bad_duration = client
        .batch_execute("SELECT 86401::schedule_duration_seconds")
        .await
        .map_err(|error| error.as_db_error().map(|db| db.code().clone()));
    assert_eq!(bad_duration, Err(Some(tokio_postgres::error::SqlState::CHECK_VIOLATION)));

    let infinite_ts = client
        .batch_execute(
            "INSERT INTO schedules (
               public_id, project_id, kind, capacity_unit, days_of_week,
               start_minute_of_day, time_zone, duration_seconds, enabled, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000095',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-strict', 127, 60, 'UTC', 3600, TRUE,
               '2026-12-16 00:00:00+00', 'infinity'
             )",
        )
        .await;
    assert_eq!(
        db_error(&infinite_ts),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("schedules_timestamps_ordered".to_owned()),
        )),
    );

    let wrong_schedule_project = client
        .batch_execute(
            "INSERT INTO slots (
               public_id, schedule_id, schedule_date, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-000000000096',
               (SELECT id FROM schedules WHERE public_id = '019a0000-0000-7000-8000-000000000094'),
               DATE '2026-12-17',
               (SELECT id FROM projects WHERE slug = 'other-demo'),
               'fuzz', 'unit-strict',
               '2026-12-17 01:00:00+00', '2026-12-17 02:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await;
    assert_eq!(
        db_error(&wrong_schedule_project),
        Some((
            tokio_postgres::error::SqlState::FOREIGN_KEY_VIOLATION,
            Some("slots_schedule_same_project".to_owned()),
        )),
    );

    client
        .batch_execute(
            "INSERT INTO slots (
               public_id, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES
             (
               '019a0000-0000-7000-8000-000000000097',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-strict',
               '2026-12-17 04:00:00+00', '2026-12-17 08:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             ),
             (
               '019a0000-0000-7000-8000-000000000098',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-strict',
               '2026-12-17 08:00:00+00', '2026-12-17 12:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             );",
        )
        .await
        .unwrap();

    let wrong_run_project = client
        .batch_execute(
            "UPDATE slots
             SET status = 'active',
                 run_id = (SELECT id FROM runs
                           WHERE public_id = '019a0000-0000-7000-8000-000000000093'),
                 updated_at = '2026-12-17 04:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-000000000097'",
        )
        .await;
    assert_eq!(
        db_error(&wrong_run_project),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("slots_run_matches_project".to_owned()),
        )),
    );

    client
        .batch_execute(
            "UPDATE slots
             SET status = 'active',
                 run_id = (SELECT id FROM runs
                           WHERE public_id = '019a0000-0000-7000-8000-000000000002'),
                 updated_at = '2026-12-17 04:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-000000000097'",
        )
        .await
        .unwrap();

    let second_active = client
        .batch_execute(
            "UPDATE slots
             SET status = 'active',
                 run_id = (SELECT id FROM runs
                           WHERE public_id = '019a0000-0000-7000-8000-000000000092'),
                 updated_at = '2026-12-17 08:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-000000000098'",
        )
        .await;
    assert_eq!(
        db_error(&second_active),
        Some((
            tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
            Some("slots_one_active_per_capacity_unit".to_owned()),
        )),
    );
}

#[tokio::test]
async fn mutation_sharding_domains_constraints_and_slot_immutability_are_enforced() {
    let (_database, client) = setup().await.unwrap();
    client.batch_execute(RUN_SQL).await.unwrap();

    let fuzz_with_shard = client
        .batch_execute(
            "INSERT INTO schedules (
               public_id, project_id, kind, capacity_unit, days_of_week,
               start_minute_of_day, time_zone, duration_seconds, enabled,
               created_at, updated_at, shard_count, next_shard
             ) VALUES (
               '019a0000-0000-7000-8000-0000000000a1',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'fuzz', 'unit-shard-schema', 127, 60, 'UTC', 3600, TRUE,
               '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00', 7, 0
             )",
        )
        .await;
    assert_eq!(
        db_error(&fuzz_with_shard),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("schedules_mutation_sharding".to_owned()),
        )),
    );

    let mutation_missing_shard = client
        .batch_execute(
            "INSERT INTO schedules (
               public_id, project_id, kind, capacity_unit, days_of_week,
               start_minute_of_day, time_zone, duration_seconds, enabled,
               created_at, updated_at, shard_count, next_shard
             ) VALUES (
               '019a0000-0000-7000-8000-0000000000a2',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'mutation', 'unit-shard-schema', 127, 60, 'UTC', 3600, TRUE,
               '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00', NULL, NULL
             )",
        )
        .await;
    assert_eq!(
        db_error(&mutation_missing_shard),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("schedules_mutation_sharding".to_owned()),
        )),
    );

    let next_out_of_range = client
        .batch_execute(
            "INSERT INTO schedules (
               public_id, project_id, kind, capacity_unit, days_of_week,
               start_minute_of_day, time_zone, duration_seconds, enabled,
               created_at, updated_at, shard_count, next_shard
             ) VALUES (
               '019a0000-0000-7000-8000-0000000000a3',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'mutation', 'unit-shard-schema', 127, 60, 'UTC', 3600, TRUE,
               '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00', 7, 7
             )",
        )
        .await;
    assert_eq!(
        db_error(&next_out_of_range),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("schedules_mutation_sharding".to_owned()),
        )),
    );

    let count_too_large = client.batch_execute("SELECT 32::mutation_shard_count").await;
    assert_eq!(
        db_error(&count_too_large),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("mutation_shard_count_range".to_owned()),
        )),
    );

    let scheduled_with_shard = client
        .batch_execute(
            "INSERT INTO slots (
               public_id, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at,
               shard_index, shard_count
             ) VALUES (
               '019a0000-0000-7000-8000-0000000000a5',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'mutation', 'unit-shard-slot',
               '2026-12-17 08:00:00+00', '2026-12-17 10:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00',
               0, 7
             )",
        )
        .await;
    assert_eq!(
        db_error(&scheduled_with_shard),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("slots_shard_consistent".to_owned()),
        )),
    );

    client
        .batch_execute(
            "INSERT INTO slots (
               public_id, project_id, kind, capacity_unit,
               starts_at, ends_at, status, created_at, updated_at
             ) VALUES (
               '019a0000-0000-7000-8000-0000000000a4',
               (SELECT id FROM projects WHERE slug = 'sched-demo'),
               'mutation', 'unit-shard-slot',
               '2026-12-17 04:00:00+00', '2026-12-17 06:00:00+00',
               'scheduled', '2026-12-16 00:00:00+00', '2026-12-16 00:00:00+00'
             )",
        )
        .await
        .unwrap();

    let update_scheduled_shard = client
        .batch_execute(
            "UPDATE slots
             SET shard_index = 2,
                 shard_count = 7,
                 updated_at = '2026-12-16 01:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-0000000000a4'",
        )
        .await;
    assert_eq!(
        db_error(&update_scheduled_shard),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("slots_shard_consistent".to_owned()),
        )),
    );

    client
        .batch_execute(
            "UPDATE slots
             SET status = 'active',
                 run_id = (SELECT id FROM runs
                           WHERE public_id = '019a0000-0000-7000-8000-000000000002'),
                 shard_index = 2,
                 shard_count = 7,
                 updated_at = '2026-12-17 04:00:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-0000000000a4';",
        )
        .await
        .unwrap();

    let mutate_shard = client
        .batch_execute(
            "UPDATE slots
             SET shard_index = 3,
                 updated_at = '2026-12-17 04:05:00+00'
             WHERE public_id = '019a0000-0000-7000-8000-0000000000a4'",
        )
        .await;
    assert_eq!(
        db_error(&mutate_shard),
        Some((
            tokio_postgres::error::SqlState::CHECK_VIOLATION,
            Some("slots_state_transition".to_owned()),
        )),
    );
}
