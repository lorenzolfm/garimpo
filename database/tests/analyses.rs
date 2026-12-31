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
                 input_tokens, output_tokens, requested_at)
             SELECT uuidv7(), id, '{kind}', '{trigger}', 'queued', 0, 0, 0, now()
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
    async fn retiring_loops_preserves_issue_tracking_and_rolls_back_with_new_analyses() {
        let (database, client) = setup().await;
        let switches = database::testing::Switcher::new(database.url()).await.unwrap();
        switches.switch("track-suggestions", true).await.unwrap();
        client.batch_execute(&ask("elo", "investigate", "manual")).await.unwrap();
        let down = include_str!("../../migrations/2026-12-30-194113-0000_retire_loops/down.sql");
        let up = include_str!("../../migrations/2026-12-30-194113-0000_retire_loops/up.sql");
        let old = "SELECT tour_json = '[]' FROM analyses";
        assert!(client.query_one(old, &[]).await.unwrap().get::<_, bool>(0));
        client.batch_execute(down).await.unwrap();
        assert!(client.query_one(old, &[]).await.unwrap().get::<_, bool>(0));
        client.batch_execute(up).await.unwrap();
        let select = "SELECT enabled FROM crons WHERE key = 'follow-issues'";
        assert!(client.query_one(select, &[]).await.unwrap().get::<_, bool>(0));
        switches.switch("follow-issues", false).await.unwrap();
        client.batch_execute(down).await.unwrap();
        client.batch_execute(up).await.unwrap();
        assert!(!client.query_one(select, &[]).await.unwrap().get::<_, bool>(0));
    }

    async fn lease_retired_analysis(client: &tokio_postgres::Client) {
        let held = "INSERT INTO loops (public_id, project_id, name, objective, cadence, reads_runs,
                reads_job_logs, reads_tests, reads_signals, reads_insights, runs_per_week_max,
                tokens_per_week_max, tour_json, created_at, updated_at)
            SELECT uuidv7(), id, 'Tests', 'Keep it green.', 'weekly', true, true, false,
                false, true, 2, 100000, '[]', now(), now() FROM projects WHERE slug = 'elo';
            INSERT INTO analyses (public_id, project_id, kind, trigger, loop_id, state, attempts,
                input_tokens, output_tokens, requested_at, tour_json)
            SELECT uuidv7(), project_id, 'suggest', 'cadence', id, 'queued', 0, 0, 0, now(), '[]'
              FROM loops;";
        client.batch_execute(held).await.unwrap();
        client.batch_execute(&set(LEASE)).await.unwrap();
        let token = "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at,
                expires_at, project_id, analysis_id)
            SELECT uuidv7(), 'held', 'analyst', decode(repeat('cd', 32), 'hex'), now(),
                now() + INTERVAL '21 minutes', project_id, id FROM analyses";
        client.batch_execute(token).await.unwrap();
    }

    async fn assert_lease_released(client: &tokio_postgres::Client) {
        let ended = "SELECT state = 'cancelled', revoked_at IS NOT NULL AND token_sha256 IS NULL
                       FROM analyses a JOIN mcp_tokens t ON t.analysis_id = a.id";
        let row = client.query_one(ended, &[]).await.unwrap();
        assert!(row.get::<_, bool>(0));
        assert!(row.get::<_, bool>(1));
        client.batch_execute(&ask("elo", "observe", "manual")).await.unwrap();
        let lease = format!("UPDATE analyses SET {LEASE} WHERE kind = 'observe'");
        assert_eq!(client.execute(&lease, &[]).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn retiring_loops_frees_the_analyst_and_revokes_the_lease_token() {
        let (_database, client) = setup().await;
        let down = include_str!("../../migrations/2026-12-30-194113-0000_retire_loops/down.sql");
        let up = include_str!("../../migrations/2026-12-30-194113-0000_retire_loops/up.sql");
        client.batch_execute(down).await.unwrap();
        lease_retired_analysis(&client).await;
        client.batch_execute(up).await.unwrap();
        assert_lease_released(&client).await;
    }

    #[tokio::test]
    async fn an_analyst_can_return_a_retired_lease_taken_during_a_rollback() {
        let (db, client) = setup().await;
        lease_retired_analysis(&client).await;
        let pool = database::testing::pool(
            db.url(),
            std::num::NonZeroU16::MIN,
            database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let returned = pool.write(async |connection| {
            let analysts = database::queries::analysts::list(connection).await?;
            assert_eq!(analysts.len(), 1);
            let why = database::queries::analyses::Return::Unused;
            database::queries::analyses::return_held(connection, analysts[0].id, why).await
        });
        database::within(database::Budget::of(1), returned).await.unwrap();
        assert_lease_released(&client).await;
    }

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

    #[tokio::test]
    async fn list_findings_never_analyzed_for_projects_rejects_invalid_sql_arguments() {
        let (_test_database, client) = setup().await;
        for sql in [
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               NULL, ARRAY['elo']::ci_slug[], ARRAY[now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], NULL, ARRAY[now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], ARRAY['elo']::ci_slug[], NULL, 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], ARRAY['elo']::ci_slug[], ARRAY[now()], NULL)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[[1]]::bigint[], ARRAY['elo']::ci_slug[], ARRAY[now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1, 2]::bigint[], ARRAY['elo']::ci_slug[], ARRAY[now(), now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1, 2]::bigint[], ARRAY['elo', 'hello']::ci_slug[], ARRAY[now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[NULL]::bigint[], ARRAY['elo']::ci_slug[], ARRAY[now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], ARRAY[NULL]::ci_slug[], ARRAY[now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], ARRAY['elo']::ci_slug[], ARRAY[NULL]::timestamptz[], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], ARRAY['elo']::ci_slug[], ARRAY['infinity'::timestamptz], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], ARRAY['elo']::ci_slug[], ARRAY['-infinity'::timestamptz], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1, 1]::bigint[], ARRAY['elo', 'hello']::ci_slug[], ARRAY[now(), now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1, 2]::bigint[], ARRAY['elo', 'elo']::ci_slug[], ARRAY[now(), now()], 5)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], ARRAY['elo']::ci_slug[], ARRAY[now()], 0)",
            "SELECT * FROM list_findings_never_analyzed_for_projects(\
               ARRAY[1]::bigint[], ARRAY['elo']::ci_slug[], ARRAY[now()], -1)",
        ] {
            let error = client
                .query(sql, &[])
                .await
                .expect_err("list_findings_never_analyzed_for_projects must reject invalid args");
            assert!(error.as_db_error().is_some(), "{sql}: {error}");
        }
    }

    #[tokio::test]
    async fn list_findings_never_analyzed_for_projects_respects_per_project_cutoff_and_limit() {
        let (test_database, client) = setup().await;
        let connections = std::num::NonZeroU16::new(2).unwrap();
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
        let pool = database::testing::pool(test_database.url(), connections, wait).unwrap();
        let project_rows =
            client.query("SELECT id, slug::text FROM projects ORDER BY id", &[]).await.unwrap();
        let (elo_id, hello_id) = (
            database::types::ProjectId::try_from(project_rows[0].get::<_, i64>(0)).unwrap(),
            database::types::ProjectId::try_from(project_rows[1].get::<_, i64>(0)).unwrap(),
        );
        let base = time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap();
        let insert = "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity,
                 title, state, hold_reason, evidence_json, first_seen, last_seen,
                 absent_sweeps, updated_at)
             VALUES ($1::text, 'project-probe', 'metric', $2::text, $3::text::sentinel_severity,
                 'Errors rise', 'held', 'no issue yet',
                 jsonb_build_object('project_slug', $2::text),
                 to_timestamp($4::double precision), to_timestamp($4::double precision),
                 0, to_timestamp($4::double precision))";
        for index in 0..8_i64 {
            let fingerprint = format!("aa000000000000{index:02x}");
            let seen = i32::try_from(base.unix_timestamp() + index * 10).unwrap();
            client
                .execute(insert, &[&fingerprint, &"elo", &"critical", &f64::from(seen)])
                .await
                .unwrap();
        }
        let old_hello = "bb00000000000001";
        let old_seen = i32::try_from(base.unix_timestamp() - 3_600).unwrap();
        client
            .execute(insert, &[&old_hello, &"hello", &"critical", &f64::from(old_seen)])
            .await
            .unwrap();
        let due_hello = "bb00000000000002";
        let due_seen = i32::try_from(base.unix_timestamp() + 5).unwrap();
        client
            .execute(insert, &[&due_hello, &"hello", &"warning", &f64::from(due_seen)])
            .await
            .unwrap();

        let opted_in = vec![
            database::queries::analyses::OptedIn {
                project_id: elo_id,
                slug: "elo".parse().unwrap(),
                enabled_at: base - time::Duration::hours(2),
            },
            database::queries::analyses::OptedIn {
                project_id: hello_id,
                slug: "hello".parse().unwrap(),
                enabled_at: base,
            },
        ];
        let limit = std::num::NonZeroU16::new(2).unwrap();
        let found = database::within(
            database::Budget::of(1),
            pool.read(async |connection| {
                database::queries::analyses::list_findings_never_analyzed_for_projects(
                    connection,
                    &opted_in,
                    base - time::Duration::hours(24),
                    limit,
                )
                .await
            }),
        )
        .await
        .unwrap();
        let fingerprints: Vec<(database::types::ProjectId, String)> = found
            .into_iter()
            .map(|(project_id, finding)| (project_id, finding.fingerprint.as_str().to_owned()))
            .collect();
        assert_eq!(
            fingerprints,
            vec![
                (elo_id, "aa00000000000000".to_owned()),
                (elo_id, "aa00000000000001".to_owned()),
                (hello_id, due_hello.to_owned()),
            ]
        );

        let batch = vec![
            database::queries::analyses::NewAnalysis {
                project_id: elo_id,
                ask: database::queries::analyses::Ask::Explain("aa00000000000000".parse().unwrap()),
                trigger: database::types::analyses::AnalysisTrigger::Finding,
            },
            database::queries::analyses::NewAnalysis {
                project_id: hello_id,
                ask: database::queries::analyses::Ask::Review,
                trigger: database::types::analyses::AnalysisTrigger::Daily,
            },
        ];
        let (open_reviews, had_daily, requested_counts) = database::within(
            database::Budget::of(1),
            pool.write(async |connection| {
                database::queries::analyses::insert_queued_batch(connection, &batch).await?;
                let since = connection.now().get() - time::Duration::minutes(1);
                let duplicate_ids = [elo_id, hello_id, elo_id];
                let open = database::queries::analyses::open_reviews_for_projects(
                    connection,
                    &duplicate_ids,
                )
                .await?;
                let daily = database::queries::analyses::projects_with_daily_since(
                    connection,
                    &duplicate_ids,
                    since,
                )
                .await?;
                let counts = database::queries::analyses::count_requested_for_projects_since(
                    connection,
                    &duplicate_ids,
                    since,
                )
                .await?;
                Ok((open, daily, counts))
            }),
        )
        .await
        .unwrap();
        assert_eq!(open_reviews, std::collections::BTreeSet::from([hello_id]));
        assert_eq!(had_daily, std::collections::BTreeSet::from([hello_id]));
        assert_eq!(
            requested_counts,
            std::collections::BTreeMap::from([(elo_id, 1), (hello_id, 1)])
        );

        let after_insert = database::within(
            database::Budget::of(1),
            pool.read(async |connection| {
                database::queries::analyses::list_findings_never_analyzed_for_projects(
                    connection,
                    &opted_in,
                    base - time::Duration::hours(24),
                    limit,
                )
                .await
            }),
        )
        .await
        .unwrap();
        let after_fingerprints: Vec<String> = after_insert
            .into_iter()
            .map(|(_, finding)| finding.fingerprint.as_str().to_owned())
            .collect();
        assert_eq!(after_fingerprints, vec!["aa00000000000001", "aa00000000000002", due_hello]);
    }

    #[tokio::test]
    async fn latest_explanations_of_returns_latest_completed_per_fingerprint() {
        let (test_database, client) = setup().await;
        let fp_a =
            database::types::sentinel::SentinelFingerprint::parse("aaaaaaaaaaaaaaaa".to_owned())
                .unwrap();
        let fp_b =
            database::types::sentinel::SentinelFingerprint::parse("bbbbbbbbbbbbbbbb".to_owned())
                .unwrap();
        let fp_c =
            database::types::sentinel::SentinelFingerprint::parse("cccccccccccccccc".to_owned())
                .unwrap();
        client
            .batch_execute(
                "INSERT INTO sentinel_findings (
                     fingerprint, probe, kind, subject, severity, title, state,
                     evidence_json, first_seen, last_seen, absent_sweeps, updated_at
                 )
                 SELECT fp::sentinel_fingerprint, 'probe-a', 'alert', 'garimpo', 'warning',
                     'alert', 'held', '{\"kind\":\"alert\"}'::jsonb, now(), now(), 0, now()
                   FROM unnest(ARRAY['aaaaaaaaaaaaaaaa', 'bbbbbbbbbbbbbbbb', 'cccccccccccccccc'])
                     AS fp;
                 INSERT INTO analyses (
                     public_id, project_id, kind, trigger, finding_fingerprint, state, attempts,
                     analyst_id, harness, input_tokens, output_tokens, summary,
                     requested_at, finished_at
                 )
                 SELECT uuidv7(), p.id, 'investigate', 'finding', 'aaaaaaaaaaaaaaaa',
                     'completed', 1, a.id, 'claude', 1, 1, 'older summary',
                     TIMESTAMPTZ '2026-12-28 00:00:00+00',
                     TIMESTAMPTZ '2026-12-28 01:00:00+00'
                   FROM projects p, analysts a WHERE p.slug = 'elo';
                 INSERT INTO analyses (
                     public_id, project_id, kind, trigger, finding_fingerprint, state, attempts,
                     analyst_id, harness, input_tokens, output_tokens, summary,
                     requested_at, finished_at
                 )
                 SELECT uuidv7(), p.id, 'investigate', 'finding', 'aaaaaaaaaaaaaaaa',
                     'completed', 1, a.id, 'claude', 1, 1, 'newer summary',
                     TIMESTAMPTZ '2026-12-28 02:00:00+00',
                     TIMESTAMPTZ '2026-12-28 03:00:00+00'
                   FROM projects p, analysts a WHERE p.slug = 'elo';
                 INSERT INTO analyses (
                     public_id, project_id, kind, trigger, finding_fingerprint, state, attempts,
                     input_tokens, output_tokens, requested_at
                 )
                 SELECT uuidv7(), p.id, 'investigate', 'finding', 'aaaaaaaaaaaaaaaa',
                     'queued', 0, 0, 0, TIMESTAMPTZ '2026-12-28 04:00:00+00'
                   FROM projects p WHERE p.slug = 'elo';
                 INSERT INTO analyses (
                     public_id, project_id, kind, trigger, finding_fingerprint, state, attempts,
                     analyst_id, harness, input_tokens, output_tokens, last_failure,
                     requested_at, finished_at
                 )
                 SELECT uuidv7(), p.id, 'investigate', 'finding', 'bbbbbbbbbbbbbbbb',
                     'failed', 3, a.id, 'claude', 1, 1, 'timeout',
                     TIMESTAMPTZ '2026-12-28 02:00:00+00',
                     TIMESTAMPTZ '2026-12-28 03:00:00+00'
                   FROM projects p, analysts a WHERE p.slug = 'elo';
                 INSERT INTO analyses (
                     public_id, project_id, kind, trigger, finding_fingerprint, state, attempts,
                     analyst_id, harness, input_tokens, output_tokens, summary,
                     requested_at, finished_at
                 )
                 SELECT uuidv7(), p.id, 'investigate', 'finding', 'cccccccccccccccc',
                     'completed', 1, a.id, 'claude', 1, 1, 'tie loser',
                     TIMESTAMPTZ '2026-12-28 02:00:00+00',
                     TIMESTAMPTZ '2026-12-28 03:00:00+00'
                   FROM projects p, analysts a WHERE p.slug = 'elo';
                 INSERT INTO analyses (
                     public_id, project_id, kind, trigger, finding_fingerprint, state, attempts,
                     analyst_id, harness, input_tokens, output_tokens, summary,
                     requested_at, finished_at
                 )
                 SELECT uuidv7(), p.id, 'investigate', 'finding', 'cccccccccccccccc',
                     'completed', 1, a.id, 'claude', 1, 1, 'tie winner',
                     TIMESTAMPTZ '2026-12-28 02:00:00+00',
                     TIMESTAMPTZ '2026-12-28 03:00:00+00'
                   FROM projects p, analysts a WHERE p.slug = 'elo';",
            )
            .await
            .unwrap();

        let pool = database::testing::pool(
            test_database.url(),
            std::num::NonZeroU16::new(2).unwrap(),
            database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let (empty, batch, single_a, single_b, single_c) = Box::pin(database::within(
            database::Budget::of(1),
            pool.read(async |connection| {
                let empty =
                    database::queries::analyses::latest_explanations_of(connection, &[]).await?;
                let batch = database::queries::analyses::latest_explanations_of(
                    connection,
                    &[fp_c.clone(), fp_a.clone(), fp_b.clone(), fp_a.clone()],
                )
                .await?;
                let single_a =
                    database::queries::analyses::latest_explanation_of(connection, &fp_a).await?;
                let single_b =
                    database::queries::analyses::latest_explanation_of(connection, &fp_b).await?;
                let single_c =
                    database::queries::analyses::latest_explanation_of(connection, &fp_c).await?;
                Ok((empty, batch, single_a, single_b, single_c))
            }),
        ))
        .await
        .unwrap();

        assert_eq!(empty, Vec::new());
        assert!(single_b.is_none());
        let by_fp: std::collections::BTreeMap<_, _> =
            batch.into_iter().map(|row| (row.finding_fingerprint.clone().unwrap(), row)).collect();
        assert_eq!(by_fp.len(), 2);
        assert_eq!(by_fp.get(&fp_a), single_a.as_ref());
        assert_eq!(by_fp.get(&fp_c), single_c.as_ref());
        assert_eq!(
            by_fp[&fp_a].summary.as_ref().map(database::types::analyses::AnalystProse::as_str),
            Some("newer summary")
        );
        assert_eq!(
            by_fp[&fp_c].summary.as_ref().map(database::types::analyses::AnalystProse::as_str),
            Some("tie winner")
        );
    }
}
