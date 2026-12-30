const UP: &str = include_str!("../../migrations/2026-12-19-100500-0000_data_sources/up.sql");
const DOWN: &str = include_str!("../../migrations/2026-12-19-100500-0000_data_sources/down.sql");

const RETIRE_LOOPS_DOWN: &str =
    include_str!("../../migrations/2026-12-30-194113-0000_retire_loops/down.sql");
const LOOP_CONTEXT_FILES_DOWN: &str =
    include_str!("../../migrations/2026-12-29-131500-0000_loop_context_files/down.sql");
const ONE_INBOX_DOWN: &str =
    include_str!("../../migrations/2026-12-24-150000-0000_one_inbox/down.sql");
const FIX_CHECKS_DOWN: &str =
    include_str!("../../migrations/2026-12-24-130000-0000_fix_checks/down.sql");
const REVIEW_DOWN: &str =
    include_str!("../../migrations/2026-12-24-120000-0000_review_analyst_output/down.sql");
const ITEM_DETAIL_DOWN: &str =
    include_str!("../../migrations/2026-12-24-100000-0000_item_detail/down.sql");
const INBOX_GRADES_DOWN: &str =
    include_str!("../../migrations/2026-12-24-030000-0000_inbox_grades/down.sql");
const INTEGRATION_READS_DOWN: &str =
    include_str!("../../migrations/2026-12-23-180000-0000_integration_reads/down.sql");
const LOOP_TEMPLATES_DOWN: &str =
    include_str!("../../migrations/2026-12-23-120000-0000_loop_templates/down.sql");
const DESIGN_CANVAS_DOWN: &str =
    include_str!("../../migrations/2026-12-23-060000-0000_design_canvas/down.sql");
const LOOPS_DOWN: &str = include_str!("../../migrations/2026-12-23-020000-0000_loops/down.sql");
const ANALYST_RUNNER_DOWN: &str =
    include_str!("../../migrations/2026-12-19-143000-0000_analyst_runner/down.sql");

const SIGNAL_QUERIES_DOWN: &str =
    include_str!("../../migrations/2026-12-19-110000-0000_analyst_signal_queries/down.sql");

const OLD_PROBE: &str = "
  INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
      installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
      allow_forks, default_labels, enabled, created_at, updated_at)
  VALUES (uuidv7(), 'elo', 'acme', 'elo', 1, 1, 'main', 'private', false, '{}', false, '{}',
      true, now(), now());
  INSERT INTO project_probes (public_id, project_id, name, kind, datasource_uid, query,
      window_seconds, severity, enabled, created_at, updated_at)
  SELECT uuidv7(), id, 'errors', 'metrics', 'mimir', 'up', 3600, 'warning', true, now(), now()
    FROM projects;";

#[tokio::test]
async fn the_migration_refuses_probes_that_name_no_data_source_and_keeps_them() {
    let test_database = database::testing::test_database().await;
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client.batch_execute(RETIRE_LOOPS_DOWN).await.unwrap();
    client.batch_execute(LOOP_CONTEXT_FILES_DOWN).await.unwrap();
    client.batch_execute(ONE_INBOX_DOWN).await.unwrap();
    client.batch_execute(FIX_CHECKS_DOWN).await.unwrap();
    client.batch_execute(REVIEW_DOWN).await.unwrap();
    client.batch_execute(ITEM_DETAIL_DOWN).await.unwrap();
    client.batch_execute(INBOX_GRADES_DOWN).await.unwrap();
    client.batch_execute(INTEGRATION_READS_DOWN).await.unwrap();
    client.batch_execute(LOOP_TEMPLATES_DOWN).await.unwrap();
    client.batch_execute(DESIGN_CANVAS_DOWN).await.unwrap();
    client.batch_execute(LOOPS_DOWN).await.unwrap();
    client.batch_execute(ANALYST_RUNNER_DOWN).await.unwrap();
    client.batch_execute(SIGNAL_QUERIES_DOWN).await.unwrap();
    client.batch_execute(DOWN).await.unwrap();
    client.batch_execute(OLD_PROBE).await.unwrap();

    let refused = client.batch_execute(UP).await.unwrap_err();
    assert_eq!(
        refused.as_db_error().unwrap().constraint(),
        Some("delete_project_probes_then_connect_grafana_and_add_them_again")
    );
    let kept = client.query_one("SELECT datasource_uid::text FROM project_probes", &[]).await;
    assert_eq!(kept.unwrap().get::<_, String>(0), "mimir");

    client.batch_execute("DELETE FROM project_probes").await.unwrap();
    client.batch_execute(UP).await.unwrap();
}
