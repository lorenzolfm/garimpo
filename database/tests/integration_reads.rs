#[cfg(test)]
mod tests {
    const PROJECTS_AND_TOKEN: &str = "
      INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
          installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
          allow_forks, default_labels, enabled, created_at, updated_at)
      SELECT uuidv7(), name, 'acme', name, at, 1, 'main', 'private', false, '{}', false, '{}',
          true, now(), now()
        FROM unnest(ARRAY['elo', 'hello']) WITH ORDINALITY AS named (name, at);
      INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at,
          project_id)
      SELECT uuidv7(), 'loop', 'analyst', decode(md5('a') || md5('b'), 'hex'), now(),
          now() + INTERVAL '1 hour', id
        FROM projects WHERE slug = 'elo';";

    async fn setup() -> (database::testing::TestDatabase, tokio_postgres::Client) {
        let test_database = database::testing::test_database().await;
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        client.batch_execute(PROJECTS_AND_TOKEN).await.unwrap();
        (test_database, client)
    }

    async fn refusal(client: &tokio_postgres::Client, sql: &str) -> Option<String> {
        match client.batch_execute(sql).await {
            Ok(()) => None,
            Err(error) => {
                Some(error.as_db_error().and_then(|error| error.constraint()).unwrap().to_owned())
            },
        }
    }

    fn read(project: &str, kind: &str, saved_query: &str, request: &str) -> String {
        format!(
            "INSERT INTO integration_reads (public_id, token_id, project_id, kind, saved_query,
                 request, asked_at)
             SELECT uuidv7(), t.id, p.id, '{kind}', {saved_query}, {request}, now()
               FROM mcp_tokens t, projects p WHERE p.slug = '{project}'"
        )
    }

    fn outcome(outcome: &str, items: i32, cost: &str) -> String {
        format!(
            "INSERT INTO integration_read_outcomes (read_id, outcome, items, bytes, elapsed_ms,
                 cost, finished_at)
             SELECT min(id), '{outcome}', {items}, 0, 5, {cost}, now() FROM integration_reads"
        )
    }

    #[tokio::test]
    async fn a_logged_read_is_of_its_tokens_project_and_never_changes() {
        let (_test_database, client) = setup().await;
        for (sql, expected) in [
            (read("elo", "postgres", "'stuck'", "'SELECT 1'"), None),
            (read("elo", "site", "NULL", "'/'"), None),
            (read("hello", "site", "NULL", "'/'"), Some("integration_reads_token_fkey")),
            (
                read("elo", "github", "'stuck'", "'issues'"),
                Some("integration_reads_saved_query_is_sql"),
            ),
            (read("elo", "site", "NULL", "''"), Some("integration_request_bounds")),
            (
                read("elo", "postgres", "NULL", "repeat('x', 4097)"),
                Some("integration_request_bounds"),
            ),
            (
                "UPDATE integration_reads SET request = 'other'".to_owned(),
                Some("integration_reads_immutable"),
            ),
            ("DELETE FROM mcp_tokens".to_owned(), Some("integration_reads_token_fkey")),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn a_read_ends_once_and_only_an_answer_has_items() {
        let (_test_database, client) = setup().await;
        client.batch_execute(&read("elo", "postgres", "NULL", "'SELECT 1'")).await.unwrap();
        for (sql, expected) in [
            (
                outcome("refused", 1, "NULL"),
                Some("integration_read_outcomes_only_answers_have_items"),
            ),
            (
                outcome("refused", 0, "8.5"),
                Some("integration_read_outcomes_only_answers_have_items"),
            ),
            (outcome("answered", 1, "-1"), Some("integration_read_outcomes_cost_valid")),
            (outcome("answered", 1, "'NaN'"), Some("integration_read_outcomes_cost_valid")),
            (outcome("answered", 1, "8.5"), None),
            (outcome("failed", 0, "NULL"), Some("integration_read_outcomes_pkey")),
            (
                "UPDATE integration_read_outcomes SET items = 2".to_owned(),
                Some("integration_reads_immutable"),
            ),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
        client.batch_execute("DELETE FROM integration_reads").await.unwrap();
        let left =
            client.query_one("SELECT count(*) FROM integration_read_outcomes", &[]).await.unwrap();
        assert_eq!(left.get::<_, i64>(0), 0);
    }
}
