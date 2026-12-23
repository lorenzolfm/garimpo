#[cfg(test)]
mod tests {
    const PROJECTS_AND_LOOP: &str = "
      INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
          installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
          allow_forks, default_labels, enabled, created_at, updated_at)
      SELECT uuidv7(), name, 'acme', name, at, 1, 'main', 'private', false, '{}', false, '{}',
          true, now(), now()
        FROM unnest(ARRAY['elo', 'hello']) WITH ORDINALITY AS named (name, at);";

    async fn setup() -> (database::testing::TestDatabase, tokio_postgres::Client) {
        let test_database = database::testing::test_database().await;
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        client.batch_execute(PROJECTS_AND_LOOP).await.unwrap();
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

    fn new_loop(name: &str, reads_runs: bool, runs: u32, tokens: u32) -> String {
        format!(
            "INSERT INTO loops (public_id, project_id, name, objective, cadence, reads_runs,
                 reads_job_logs, reads_tests, reads_signals, reads_insights, runs_per_week_max,
                 tokens_per_week_max, created_at, updated_at)
             SELECT uuidv7(), id, '{name}', 'Keep it green.', 'weekly', {reads_runs}, true, false,
                 false, true, {runs}, {tokens}, now(), now()
               FROM projects WHERE slug = 'elo'"
        )
    }

    fn ask(project: &str, kind: &str, trigger: &str, loop_id: &str) -> String {
        format!(
            "INSERT INTO analyses (public_id, project_id, kind, trigger, loop_id, state, attempts,
                 input_tokens, output_tokens, requested_at)
             SELECT uuidv7(), id, '{kind}', '{trigger}', {loop_id}, 'queued', 0, 0, 0, now()
               FROM projects WHERE slug = '{project}'"
        )
    }

    fn suggest(options: u16, recommended: u16) -> String {
        format!(
            "BEGIN;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, created_at, state_changed_at)
             SELECT uuidv7(), loop_id, project_id, id, 'Flaky', 'It fails.', 'high',
                 {recommended}, 'new', now(), now()
               FROM analyses WHERE loop_id IS NOT NULL;
             INSERT INTO suggestion_options (suggestion_id, position, title, summary, impact,
                 scope, risk, risk_level, brief)
             SELECT id, position, 'Do it', 'So.', 'Much.', 'Small.', 'None.', 'low', 'Do it.'
               FROM suggestions, generate_series(0, {options} - 1) AS position;
             COMMIT"
        )
    }

    fn set(columns: &str) -> String {
        format!("UPDATE suggestions SET {columns}")
    }

    #[tokio::test]
    async fn a_loop_reads_evidence_has_a_budget_and_runs_one_at_a_time() {
        let (_test_database, client) = setup().await;
        let the_loop = "(SELECT min(id) FROM loops)";
        let context = |kind: &str, url: &str, body: &str| {
            format!(
                "INSERT INTO project_context_items (public_id, project_id, kind, title, url, body,
                     created_at)
                 SELECT uuidv7(), id, '{kind}', 'Docs', {url}, {body}, now()
                   FROM projects WHERE slug = 'elo'"
            )
        };
        let by_kind = Some("project_context_items_fields_by_kind");
        for (sql, expected) in [
            (new_loop("Tests", false, 2, 100_000), Some("loops_read_evidence")),
            (new_loop("Tests", true, 36, 100_000), Some("loops_budget_bounded")),
            (new_loop("Tests", true, 2, 99_999), Some("loops_budget_bounded")),
            (new_loop("Tests ", true, 2, 100_000), Some("loop_name_bounds")),
            (new_loop("Tests", true, 2, 100_000), None),
            (new_loop("Tests", true, 2, 100_000), Some("loops_name_unique")),
            (ask("elo", "suggest", "manual", "NULL"), Some("analyses_loop_by_kind")),
            (ask("elo", "observe", "manual", the_loop), Some("analyses_loop_by_kind")),
            (ask("elo", "suggest", "daily", the_loop), Some("analyses_kind_by_trigger")),
            (ask("hello", "suggest", "cadence", the_loop), Some("analyses_loop_fkey")),
            (ask("elo", "suggest", "cadence", the_loop), None),
            (ask("elo", "suggest", "manual", the_loop), Some("analyses_one_open")),
            (ask("elo", "observe", "manual", "NULL"), None),
            (new_loop("Speed", true, 2, 100_000), None),
            (ask("elo", "suggest", "manual", "(SELECT max(id) FROM loops)"), None),
            (
                "UPDATE analyses SET loop_id = (SELECT max(id) FROM loops)
                  WHERE loop_id = (SELECT min(id) FROM loops)"
                    .to_owned(),
                Some("analyses_loop_immutable"),
            ),
            (context("link", "NULL", "'x'"), by_kind),
            (context("note", "'https://a.example'", "'x'"), by_kind),
            (context("note", "NULL", "NULL"), by_kind),
            (context("link", "'http://a.example'", "NULL"), Some("context_url_https")),
            (context("link", "'https://a.example/b'", "NULL"), None),
            (context("instruction", "NULL", "'Be brief.'"), None),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn a_suggestion_moves_only_through_its_states() {
        let (_test_database, client) = setup().await;
        client.batch_execute(&new_loop("Tests", true, 2, 100_000)).await.unwrap();
        client
            .batch_execute(&ask("elo", "suggest", "manual", "(SELECT id FROM loops)"))
            .await
            .unwrap();
        for (sql, expected) in [
            (suggest(4, 0), "suggestion_options_at_most_three"),
            (suggest(2, 2), "suggestions_recommended_fkey"),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), Some(expected), "{sql}");
            client.batch_execute("ROLLBACK").await.unwrap();
        }
        client.batch_execute(&new_loop("Speed", true, 2, 100_000)).await.unwrap();
        let of_another_loop =
            suggest(2, 1).replace("uuidv7(), loop_id,", "uuidv7(), (SELECT max(id) FROM loops),");
        assert_eq!(
            refusal(&client, &of_another_loop).await.as_deref(),
            Some("suggestions_analysis_fkey")
        );
        client.batch_execute("ROLLBACK").await.unwrap();
        client.batch_execute(&suggest(2, 1)).await.unwrap();

        let (machine, moves) = ("suggestions_state_machine", "suggestions_transitions");
        let issue = "issue_number = 7, issue_url = 'https://github.com/acme/elo/issues/7'";
        for (sql, expected) in [
            (set("title = 'Other'"), Some(moves)),
            (set("state = 'started'"), Some(machine)),
            (set("state = 'dismissed'"), Some(machine)),
            (set("dismiss_reason = 'No.'"), Some(machine)),
            (set(&format!("state = 'merged', chosen_position = 0, {issue}")), Some(moves)),
            (set("handoff_until = now()"), None),
            (set(&format!("state = 'started', chosen_position = 0, {issue}")), Some(machine)),
            (
                set(&format!(
                    "state = 'started', handoff_until = NULL, chosen_position = 2, {issue}"
                )),
                Some("suggestions_chosen_fkey"),
            ),
            (
                set(&format!(
                    "state = 'started', handoff_until = NULL, chosen_position = 0, {issue}"
                )),
                None,
            ),
            (set("issue_number = 8"), Some(moves)),
            (set("state = 'new'"), Some(moves)),
            (set("state = 'in_progress'"), Some(machine)),
            (set("state = 'in_progress', pull_request_number = 9"), None),
            (set("state = 'started'"), Some(machine)),
            (set("state = 'started', pull_request_number = NULL"), None),
            (set("state = 'merged', pull_request_number = 9"), None),
            (set("state = 'started', pull_request_number = NULL"), Some(moves)),
            (set("state = 'reflected'"), Some(machine)),
            (set("state = 'reflected', outcome = 'worked'"), None),
            (set("outcome = 'unclear'"), Some(moves)),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }
}
