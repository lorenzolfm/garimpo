const INTEGRATION_READS_DOWN: &str =
    include_str!("../../migrations/2026-12-23-180000-0000_integration_reads/down.sql");

#[cfg(test)]
mod tests {
    const PROJECTS_AND_ANALYST: &str = "
      INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
          installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
          allow_forks, default_labels, enabled, created_at, updated_at)
      SELECT uuidv7(), name, 'acme', name, at, 1, 'main', 'private', false, '{}', false, '{}',
          true, now(), now()
        FROM unnest(ARRAY['elo', 'hello']) WITH ORDINALITY AS named (name, at);
      INSERT INTO analysts (name, token_sha256, pairing_expires_at, created_at, paired_at,
          last_seen_at)
      VALUES ('desk', decode(repeat('ab', 32), 'hex'), now() + INTERVAL '15 minutes', now(),
          now(), now());";

    const GRAFANA: &str = "
      INSERT INTO data_sources (public_id, name, kind, base_url, token, token_access, enabled,
          last_checked_at, last_check_outcome, created_at, updated_at)
      VALUES (uuidv7(), 'grafana', 'grafana', 'https://grafana.example.com',
          decode('0001' || repeat('00', 40), 'hex'), 'viewer', true, now(), 'healthy', now(),
          now());
      INSERT INTO data_source_feeds (public_id, data_source_id, uid, name, feed_type, created_at,
          updated_at)
      SELECT uuidv7(), id, 'mimir', 'Mimir', 'prometheus', now(), now() FROM data_sources;";

    async fn setup() -> (database::testing::TestDatabase, tokio_postgres::Client) {
        let test_database = database::testing::test_database().await;
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        client.batch_execute(PROJECTS_AND_ANALYST).await.unwrap();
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

    fn ask(project: &str, kind: &str, trigger: &str) -> String {
        format!(
            "INSERT INTO analyses (public_id, project_id, kind, trigger, state, attempts,
                 input_tokens, output_tokens, requested_at, tour_json)
             SELECT uuidv7(), id, '{kind}', '{trigger}', 'queued', 0, 0, 0, now(), '[]'
               FROM projects WHERE slug = '{project}'"
        )
    }

    fn set(columns: &str) -> String {
        format!("UPDATE analyses SET {columns}")
    }

    fn propose(name: &str, kind: &str, fired: u32) -> String {
        format!(
            "INSERT INTO probe_proposals (public_id, analysis_id, project_id, name, kind,
                 feed_id, feed_type, query, threshold_value, threshold_comparator,
                 window_seconds, severity, rationale, points_evaluated, points_fired,
                 created_at)
             SELECT uuidv7(), a.id, a.project_id, '{name}', '{kind}', f.id, f.feed_type, 'up',
                 1, 'gt', 600, 'warning', 'Users notice.', 10, {fired}, now()
               FROM analyses a, data_source_feeds f"
        )
    }

    const LEASE: &str = "state = 'leased', attempts = attempts + 1,
        analyst_id = (SELECT id FROM analysts), lease_expires_at = now() + INTERVAL '1 minute',
        deadline_at = now() + INTERVAL '20 minutes'";

    #[tokio::test]
    async fn an_analysis_moves_only_through_its_states() {
        let (_test_database, client) = setup().await;
        let (machine, moves) = ("analyses_state_machine", "analyses_transitions");
        let returned = "state = 'queued', analyst_id = NULL, lease_expires_at = NULL,
            deadline_at = NULL";
        let ended = "lease_expires_at = NULL, deadline_at = NULL, finished_at = now()";
        for (sql, expected) in [
            (ask("elo", "observe", "daily"), Some("analyses_kind_by_trigger")),
            (ask("elo", "investigate", "finding"), Some("analyses_kind_by_trigger")),
            (ask("elo", "investigate", "daily"), None),
            (ask("elo", "investigate", "manual"), Some("analyses_one_open")),
            (set("kind = 'observe'"), Some(moves)),
            (set(&format!("state = 'completed', harness = 'claude', {ended}")), Some(moves)),
            (set("state = 'leased', attempts = attempts + 1"), Some(machine)),
            (set(&LEASE.replace("attempts + 1", "attempts + 2")), Some(moves)),
            (set(&LEASE.replace("1 minute", "21 minutes")), Some("analyses_times_valid")),
            (set(LEASE), None),
            (set("attempts = attempts + 1"), Some(moves)),
            (set("analyst_id = NULL"), Some(moves)),
            (set(returned), None),
            (set(LEASE), None),
            (set("input_tokens = 5"), None),
            (set("input_tokens = 4"), Some(moves)),
            (set("summary = 'early'"), Some(machine)),
            (set("state = 'verifying'"), None),
            (set("input_tokens = 6"), Some(moves)),
            (set(&format!("state = 'failed', {ended}")), Some(machine)),
            (set(&format!("state = 'completed', {ended}")), Some(machine)),
            (set(&format!("state = 'completed', harness = 'claude', {ended}")), Some(machine)),
            (
                set(&format!(
                    "state = 'completed', harness = 'claude', summary = 'All is well.', {ended}"
                )),
                None,
            ),
            (set("output_tokens = 9"), Some(moves)),
            (ask("elo", "investigate", "manual"), None),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn an_analyst_holds_one_lease_and_an_analysis_one_active_token() {
        let (_test_database, client) = setup().await;
        for project in ["elo", "hello"] {
            client.batch_execute(&ask(project, "observe", "manual")).await.unwrap();
        }
        let held = refusal(&client, &set(LEASE)).await;
        assert_eq!(held.as_deref(), Some("analyses_one_held_by_analyst"));

        let token = |name: &str, analysis_of: &str, project: &str| {
            format!(
                "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at,
                     expires_at, project_id, analysis_id)
                 SELECT uuidv7(), '{name}', 'analyst', decode(md5('{name}') || md5('b'), 'hex'),
                     now(), now() + INTERVAL '21 minutes', p.id, a.id
                   FROM projects p, analyses a JOIN projects of ON of.id = a.project_id
                  WHERE p.slug = '{project}' AND of.slug = '{analysis_of}'"
            )
        };
        let revoked = "UPDATE mcp_tokens SET revoked_at = now(), token_sha256 = NULL";
        let another = "UPDATE mcp_tokens SET analysis_id = NULL WHERE name = 'a'";
        for (sql, expected) in [
            (token("x", "elo", "hello"), Some("mcp_tokens_analysis_fkey")),
            (token("a", "elo", "elo"), None),
            (token("b", "elo", "elo"), Some("mcp_tokens_one_active_per_analysis")),
            (another.to_owned(), Some("mcp_tokens_analysis_immutable")),
            (revoked.to_owned(), None),
            (token("b", "elo", "elo"), None),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn a_runner_has_a_pairing_token_or_a_credential_and_never_both() {
        let (_test_database, client) = setup().await;
        let credentials = Some("analysts_credentials_by_state");
        for (sql, expected) in [
            ("UPDATE analysts SET pairing_sha256 = decode(repeat('cd', 32), 'hex')", credentials),
            ("UPDATE analysts SET revoked_at = now()", credentials),
            ("UPDATE analysts SET revoked_at = now(), token_sha256 = NULL", None),
        ] {
            assert_eq!(refusal(&client, sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn a_proposal_that_fires_most_of_the_time_is_not_stored() {
        let (_test_database, client) = setup().await;
        client.batch_execute(GRAFANA).await.unwrap();
        client.batch_execute(&ask("elo", "observe", "manual")).await.unwrap();
        for (sql, expected) in [
            (propose("a", "metrics", 6), Some("probe_proposals_mostly_quiet")),
            (propose("a", "traces", 5), Some("probe_proposals_kind_feed_type_valid")),
            (propose("a", "metrics", 5), None),
            (propose("a", "metrics", 0), Some("probe_proposals_project_name_unique")),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn a_proposal_is_answered_once_and_frees_its_name() {
        let (_test_database, client) = setup().await;
        client.batch_execute(GRAFANA).await.unwrap();
        client.batch_execute(&ask("elo", "observe", "manual")).await.unwrap();
        let probe = "INSERT INTO project_probes (public_id, project_id, name, kind, feed_id,
                 feed_type, query, threshold_value, threshold_comparator, window_seconds,
                 severity, enabled, created_at, updated_at)
             SELECT uuidv7(), a.project_id, 'a', 'metrics', f.id, f.feed_type, 'up', 1, 'gt', 600,
                 'warning', true, now(), now()
               FROM analyses a, data_source_feeds f";
        client.batch_execute(probe).await.unwrap();
        let set = |columns: &str| format!("UPDATE probe_proposals SET {columns} WHERE name = 'a'");
        let accept = "decided_at = now(), probe_id = (SELECT id FROM project_probes)";
        let (once, moves) = ("probe_proposals_decided_once", "probe_proposals_transitions");
        let in_order = "probe_proposals_decided_at_valid";
        for (sql, expected) in [
            (propose("a", "metrics", 0), None),
            (set("reject_reason = 'No.'"), Some(once)),
            (set(&format!("reject_reason = 'No.', {accept}")), Some(once)),
            (set("query = 'down'"), Some(moves)),
            (set("decided_at = now()"), Some(moves)),
            (set(&accept.replace("now()", "created_at - INTERVAL '1 second'")), Some(in_order)),
            (set(accept), None),
            (set("decided_at = NULL, probe_id = NULL"), Some(moves)),
            (set("reject_reason = 'No.', probe_id = NULL"), Some(moves)),
            ("DELETE FROM project_probes".to_owned(), None),
            (set(accept), Some(moves)),
            (propose("a", "metrics", 0), None),
            (propose("a", "metrics", 0), Some("probe_proposals_project_name_unique")),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn an_insight_moves_only_through_its_states() {
        let (_test_database, client) = setup().await;
        client.batch_execute(&ask("elo", "investigate", "manual")).await.unwrap();
        let found = |title: &str| {
            format!(
                "BEGIN;
                 INSERT INTO analyst_insights (public_id, analysis_id, project_id, severity, title,
                     summary, action, fingerprint_sha256, created_at, importance, confidence,
                     recommended_position, tracked_position, tracked_better)
                 SELECT uuidv7(), id, project_id, 'warning', '{title}', 'It is slow.', 'Look.',
                     decode(repeat('ab', 32), 'hex'), now(), 'People wait.', 'high', 0, 0, 'lower'
                   FROM analyses;
                 INSERT INTO analyst_insight_options (insight_id, position, title, summary, impact,
                     scope, risk, risk_level, brief)
                 SELECT max(id), 0, 'Fix', 'Fix it.', 'Fast.', 'One file.', 'Little.', 'low', 'Go.'
                   FROM analyst_insights;
                 INSERT INTO analyst_insight_evidence (insight_id, position, result_id, kind, query,
                     window_start, window_end, measure, cited_value, observed_value)
                 SELECT max(id), 0, uuidv7(), 'logs', '|= \"slow\"', now() - INTERVAL '1 hour',
                     now(), 'lines', 4, 4
                   FROM analyst_insights;
                 COMMIT"
            )
        };
        let set =
            |columns: &str| format!("UPDATE analyst_insights SET {columns} WHERE title = 'a'");
        let issue = "issue_number = 7, filed_at = now(),
            issue_url = 'https://github.com/acme/elo/issues/7'";
        let measured = "outcome = 'improved', measured_at = now(), outcome_value = 1,
            outcome_window_start = now() - INTERVAL '1 hour', outcome_window_end = now(),
            outcome_points_json = '[]'";
        let forgotten = "outcome = NULL, measured_at = NULL, outcome_value = NULL,
            outcome_window_start = NULL, outcome_window_end = NULL, outcome_points_json = NULL";
        let of_b =
            |columns: &str| format!("UPDATE analyst_insights SET {columns} WHERE title = 'b'");
        let (machine, moves) = ("analyst_insights_state_machine", "analyst_insights_transitions");
        let (whole, unique) =
            ("analyst_insights_outcome_measured", "analyst_insights_fingerprint_unique");
        for (sql, expected) in [
            (found("a"), None),
            (set("summary = 'It is fine.'"), Some(moves)),
            (set("dismissed_at = now()"), Some(machine)),
            (set("dismiss_note = 'No.'"), Some(machine)),
            (set("issue_number = 7"), Some(machine)),
            (set("chosen_position = 0"), Some(machine)),
            (set("issue_closed_at = now()"), Some(machine)),
            (set(&format!("handoff_until = now(), {issue}")), Some(machine)),
            (set(&format!("chosen_position = 1, {issue}")), Some("analyst_insights_chosen_fkey")),
            (set("handoff_until = now()"), None),
            (set(&format!("handoff_until = NULL, chosen_position = 0, {issue}")), None),
            (set("dismissed_at = now(), dismissal = 'known'"), Some(machine)),
            (set("issue_number = 8"), Some(moves)),
            (set("measure_after = now()"), Some(machine)),
            (set(measured), Some(machine)),
            (set("issue_closed_at = now(), measure_after = now()"), None),
            (set("issue_closed_at = NULL, measure_after = NULL"), Some(moves)),
            (set("outcome = 'worse'"), Some(whole)),
            (set(&measured.replace("outcome_value = 1", "outcome_value = NULL")), Some(whole)),
            (set(measured), None),
            (set(forgotten), Some(moves)),
            (found("b"), None),
            (of_b("dismissed_at = now(), dismissal = 'wrong'"), None),
            (of_b("dismissal = 'known'"), Some(moves)),
            (found("c"), None),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
        assert_eq!(refusal(&client, &found("d")).await.as_deref(), Some(unique));
    }

    #[tokio::test]
    async fn a_rollback_of_database_evidence_leaves_no_insight_that_cites_nothing() {
        let (_test_database, client) = setup().await;
        client.batch_execute(&ask("elo", "investigate", "manual")).await.unwrap();
        let insight = |title: &str| {
            format!(
                "INSERT INTO analyst_insights (public_id, analysis_id, project_id, severity, title,
                     summary, action, fingerprint_sha256, created_at)
                 SELECT uuidv7(), id, project_id, 'warning', '{title}', 'It is stuck.', 'Look.',
                     decode(md5('{title}') || md5('b'), 'hex'), now()
                   FROM analyses"
            )
        };
        let signal = "INSERT INTO analyst_insight_evidence (insight_id, position, result_id, kind,
                 query, window_start, window_end, measure, cited_value, observed_value)
             SELECT id, 0, uuidv7(), 'logs', '|= \"stuck\"', now() - INTERVAL '1 hour', now(),
                 'lines', 4, 4
               FROM analyst_insights WHERE title IN ('Logs', 'Both')";
        let database = "INSERT INTO analyst_insight_database_evidence (insight_id, position,
                 result_id, query, asked_at, cited_value, observed_value)
             SELECT id, 0, uuidv7(), 'SELECT 1 AS n', now(), 1, 1
               FROM analyst_insights WHERE title IN ('Rows', 'Both')";
        for sql in [&insight("Logs"), &insight("Rows"), &insight("Both"), signal, database] {
            client.batch_execute(sql).await.unwrap();
        }
        client.batch_execute(crate::INTEGRATION_READS_DOWN).await.unwrap();
        let left = client
            .query("SELECT title::text FROM analyst_insights ORDER BY id", &[])
            .await
            .unwrap();
        let left: Vec<&str> = left.iter().map(|row| row.get(0)).collect();
        assert_eq!(left, ["Logs", "Both"]);
    }
}
