#[cfg(test)]
mod tests {
    const PROJECTS_FEEDS_AND_TOKEN: &str = "
      INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
          installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
          allow_forks, default_labels, enabled, created_at, updated_at)
      SELECT uuidv7(), name, 'acme', name, at, 1, 'main', 'private', false, '{}', false, '{}',
          true, now(), now()
        FROM unnest(ARRAY['elo', 'hello']) WITH ORDINALITY AS named (name, at);
      INSERT INTO data_sources (public_id, name, kind, base_url, token, token_access, enabled,
          last_checked_at, last_check_outcome, created_at, updated_at)
      VALUES (uuidv7(), 'grafana', 'grafana', 'https://grafana.example.com',
          decode('0001' || repeat('00', 40), 'hex'), 'viewer', true, now(), 'healthy',
          now(), now());
      INSERT INTO data_source_feeds (public_id, data_source_id, uid, name, feed_type, created_at,
          updated_at)
      SELECT uuidv7(), id, feed, feed, feed::data_source_feed_type, now(), now()
        FROM data_sources, unnest(ARRAY['loki', 'prometheus', 'tempo']) AS feed;";

    async fn setup() -> (database::testing::TestDatabase, tokio_postgres::Client) {
        let test_database = database::testing::test_database().await;
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        client.batch_execute(PROJECTS_FEEDS_AND_TOKEN).await.unwrap();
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

    fn token(name: &str, scope: &str, project: &str, ttl: &str) -> String {
        format!(
            "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at,
                 project_id)
             VALUES (uuidv7(), '{name}', '{scope}', decode(md5('{name}') || md5('b'), 'hex'),
                 now(), now() + INTERVAL '{ttl}',
                 (SELECT id FROM projects WHERE slug = '{project}'))"
        )
    }

    fn query(project: &str, feed: &str, kind: &str, step: &str, window: &str) -> String {
        format!(
            "INSERT INTO signal_queries (public_id, token_id, project_id, feed_id, feed_type, kind,
                 query, window_start, window_end, step_seconds, asked_at)
             SELECT uuidv7(), t.id, p.id, f.id, f.feed_type, '{kind}', '', {window}, {step}, now()
               FROM mcp_tokens t, projects p, data_source_feeds f
              WHERE t.name = 'analyst' AND p.slug = '{project}' AND f.uid = '{feed}'"
        )
    }

    #[tokio::test]
    async fn only_an_analyst_token_has_a_project_and_it_lasts_a_day_at_most() {
        let (_test_database, client) = setup().await;
        let one_project = "mcp_tokens_analyst_has_one_project";
        for (sql, expected) in [
            (token("a", "analyst", "nobody", "1 hour"), Some(one_project)),
            (token("b", "read", "elo", "1 hour"), Some(one_project)),
            (token("c", "write", "elo", "1 hour"), Some(one_project)),
            (
                token("d", "analyst", "elo", "24 hours 1 second"),
                Some("mcp_tokens_analyst_ttl_short"),
            ),
            (token("e", "analyst", "elo", "24 hours"), None),
            (token("f", "read", "nobody", "30 days"), None),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
        for moved in ["(SELECT id FROM projects WHERE slug = 'hello')", "NULL"] {
            let sql = format!("UPDATE mcp_tokens SET project_id = {moved} WHERE name = 'e'");
            assert_eq!(
                refusal(&client, &sql).await.as_deref(),
                Some("mcp_tokens_project_immutable")
            );
        }
    }

    #[tokio::test]
    async fn a_recorded_query_is_one_its_token_could_run_and_never_changes() {
        let (_test_database, client) = setup().await;
        client.batch_execute(&token("analyst", "analyst", "elo", "1 hour")).await.unwrap();
        let hour = "now() - INTERVAL '1 hour', now()";
        let (kind_fits, window) =
            ("signal_queries_kind_feed_type_valid", "signal_queries_window_valid");
        for (sql, expected) in [
            (query("elo", "prometheus", "metrics", "60", hour), None),
            (query("elo", "loki", "logs", "NULL", hour), None),
            (query("elo", "tempo", "traces", "NULL", hour), None),
            (query("hello", "loki", "logs", "NULL", hour), Some("signal_queries_token_fkey")),
            (query("elo", "loki", "traces", "NULL", hour), Some(kind_fits)),
            (
                query("elo", "prometheus", "metrics", "NULL", hour),
                Some("signal_queries_step_valid"),
            ),
            (query("elo", "loki", "logs", "60", hour), Some("signal_queries_step_valid")),
            (query("elo", "loki", "logs", "NULL", "now(), now()"), Some(window)),
            (
                query("elo", "loki", "logs", "NULL", "now() - INTERVAL '169 hours', now()"),
                Some(window),
            ),
            (
                query("elo", "loki", "logs", "NULL", "now(), now() + INTERVAL '1 hour'"),
                Some(window),
            ),
            (
                "UPDATE signal_queries SET query = 'other'".to_owned(),
                Some("signal_queries_immutable"),
            ),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
        client.batch_execute("DELETE FROM data_sources").await.unwrap();
        let left = client.query_one("SELECT count(*) FROM signal_queries", &[]).await.unwrap();
        assert_eq!(left.get::<_, i64>(0), 0);
    }
}
