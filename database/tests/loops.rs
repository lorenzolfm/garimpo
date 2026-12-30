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
                 tokens_per_week_max, tour_json, created_at, updated_at)
             SELECT uuidv7(), id, '{name}', 'Keep it green.', 'weekly', {reads_runs}, true, false,
                 false, true, {runs}, {tokens}, '[]', now(), now()
               FROM projects WHERE slug = 'elo'"
        )
    }

    fn ask(project: &str, kind: &str, trigger: &str, loop_id: &str) -> String {
        format!(
            "INSERT INTO analyses (public_id, project_id, kind, trigger, loop_id, state, attempts,
                 input_tokens, output_tokens, requested_at, tour_json)
             SELECT uuidv7(), id, '{kind}', '{trigger}', {loop_id}, 'queued', 0, 0, 0, now(), '[]'
               FROM projects WHERE slug = '{project}'"
        )
    }

    fn suggest(options: u16, recommended: u16) -> String {
        format!(
            "BEGIN;
             INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title, problem,
                 impact, recommended_position, state, created_at, state_changed_at,
                 comparison_json)
             SELECT uuidv7(), loop_id, project_id, id, 'Flaky', 'It fails.', 'high',
                 {recommended}, 'new', now(), now(), '[]'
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

    async fn designed(client: &tokio_postgres::Client) {
        let mut asked = ask("elo", "suggest", "manual", "(SELECT id FROM loops)");
        asked = asked.replace("tour_json)", "tour_json, page_url)");
        asked = asked.replace("'[]'", "'[]', 'https://a.example/'");
        for sql in [new_loop("Page", true, 2, 100_000), asked, suggest(2, 0)] {
            client.batch_execute(&sql).await.unwrap();
        }
        client
            .batch_execute(
                "INSERT INTO design_pages (suggestion_id, url, system_json, captured_at)
                 SELECT id, 'https://a.example/', '{}', now() FROM suggestions",
            )
            .await
            .unwrap();
    }

    fn version(position: u16, number: u16, revises: &str, html: &str, improves: bool) -> String {
        let findings = if number == 1 { r#"[{"blocks": false}, {"blocks": true}]"# } else { "[]" };
        format!(
            "INSERT INTO design_versions (public_id, suggestion_id, position, number, analysis_id,
                 revises_id, rationale, improves_clarity, improves_conversion,
                 improves_accessibility, improves_consistency, html, css, findings_json, created_at)
             SELECT uuidv7(), id, {position}, {number}, analysis_id, {revises}, 'Clearer.',
                 {improves}, false, false, false, {html}, '', '{findings}', now()
               FROM suggestions"
        )
    }

    fn comment(region: &str) -> String {
        format!(
            "INSERT INTO design_comments (public_id, suggestion_id, viewport, left_permille,
                 top_permille, width_permille, height_permille, body, created_at)
             SELECT uuidv7(), id, 'mobile', {region}, 'Bigger', now() FROM suggestions"
        )
    }

    fn screen(version: &str, image: &str) -> String {
        format!(
            "INSERT INTO design_screens (public_id, suggestion_id, version_id, viewport, width,
                 height, image)
             SELECT uuidv7(), id, {version}, 'desktop', 1280, 800, {image} FROM suggestions"
        )
    }

    #[tokio::test]
    async fn a_design_has_whole_versions_screens_and_regions() {
        let (_test_database, client) = setup().await;
        designed(&client).await;
        let first = "(SELECT min(id) FROM design_versions)";
        let webp = "'RIFF0000WEBP0'::BYTEA";
        for (sql, expected) in [
            (version(0, 1, "NULL", "''", true), Some("design_versions_html_not_empty")),
            (version(0, 1, "NULL", "repeat('a', 16385)", true), Some("design_code_bounds")),
            (version(0, 1, "NULL", "'<p>'", false), Some("design_versions_improve_something")),
            (version(2, 1, "NULL", "'<p>'", true), Some("design_versions_option_fkey")),
            (version(0, 2, "NULL", "'<p>'", true), Some("design_versions_first_revises_nothing")),
            (version(0, 1, "NULL", "'<p>'", true), None),
            (version(0, 1, "NULL", "'<p>'", true), Some("design_versions_number_unique")),
            (version(1, 2, first, "'<p>'", true), Some("design_versions_revises_fkey")),
            (version(0, 9, first, "'<p>'", true), Some("design_versions_number_bounded")),
            (version(0, 2, first, "'<p>'", true), None),
            (screen("NULL", "'GIF89a0000000'::BYTEA"), Some("webp_image_bounds")),
            (screen("NULL", webp), None),
            (screen("NULL", webp), Some("design_screens_one_per_viewport")),
            (screen(first, webp), None),
            (comment("0, 0, 1000, NULL"), Some("design_comments_region_whole")),
            (comment("1, 0, 1000, 10"), Some("design_comments_region_inside")),
            (comment("0, 0, 1000, 1000"), None),
            (comment("NULL, NULL, NULL, NULL"), None),
            (
                "UPDATE analyses SET page_url = 'https://b.example/'".to_owned(),
                Some("analyses_design_immutable"),
            ),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn an_issue_needs_a_picked_version_that_passed_its_checks() {
        let (_test_database, client) = setup().await;
        designed(&client).await;
        let first = "(SELECT min(id) FROM design_versions)";
        let last = "(SELECT max(id) FROM design_versions)";
        for sql in [version(0, 1, "NULL", "'<p>'", true), version(0, 2, first, "'<p>'", true)] {
            client.batch_execute(&sql).await.unwrap();
        }
        let start = |option: u16, version: &str| {
            set(&format!(
                "state = 'started', state_changed_at = now(), issue_number = 7,
                 issue_url = 'https://github.com/acme/elo/issues/7', chosen_position = {option},
                 chosen_version_id = {version}"
            ))
        };
        let picks = Some("suggestions_pick_a_design");
        for (sql, expected) in [
            (start(0, "NULL"), picks),
            (start(0, first), picks),
            (start(1, last), Some("suggestions_chosen_version_fkey")),
            (start(0, last), None),
            (set(&format!("chosen_version_id = {first}")), picks),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn a_loop_tours_pages_or_redesigns_one() {
        let (_test_database, client) = setup().await;
        client.batch_execute(&new_loop("Tour", true, 2, 100_000)).await.unwrap();
        client.batch_execute(&ask("elo", "observe", "manual", "NULL")).await.unwrap();
        let page = "[{\"url\": \"https://a.example\", \"label\": \"Home\"}]";
        let nine = "(SELECT jsonb_agg(n) FROM generate_series(1, 9) AS n)";
        for (sql, expected) in [
            ("UPDATE loops SET reads_runs = false".to_owned(), Some("loops_read_evidence")),
            (format!("UPDATE loops SET tour_json = '{page}', reads_runs = false"), None),
            (
                "UPDATE loops SET page_url = 'https://a.example'".to_owned(),
                Some("loops_tour_or_redesign"),
            ),
            (format!("UPDATE loops SET tour_json = {nine}"), Some("loops_tour_bounded")),
            ("UPDATE loops SET tour_json = '{}'".to_owned(), Some("loops_tour_bounded")),
            ("UPDATE loops SET template = 'UX review'".to_owned(), Some("loop_template_format")),
            ("UPDATE loops SET template = 'ux-review'".to_owned(), None),
            (
                ask("elo", "observe", "manual", "NULL").replace("'[]'", &format!("'{page}'")),
                Some("analyses_tour_by_kind"),
            ),
            (
                format!("UPDATE analyses SET tour_json = '{page}'"),
                Some("analyses_design_immutable"),
            ),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn a_cited_page_has_a_whole_measure_and_one_screen_per_size() {
        let (_test_database, client) = setup().await;
        client.batch_execute(&new_loop("Tour", true, 2, 100_000)).await.unwrap();
        client
            .batch_execute(&ask("elo", "suggest", "manual", "(SELECT id FROM loops)"))
            .await
            .unwrap();
        client.batch_execute(&suggest(2, 1)).await.unwrap();
        let screen = |page: u16| {
            format!(
                "INSERT INTO tour_screens (public_id, analysis_id, page, viewport, width, height,
                     image, captured_at)
                 SELECT uuidv7(), id, {page}, 'mobile', 390, 844,
                     convert_to('RIFF0000WEBPVP8 ', 'UTF8'), now()
                   FROM analyses"
            )
        };
        let cited = |position: u16, measure: &str, observed: &str| {
            format!(
                "INSERT INTO suggestion_pages (suggestion_id, position, screen_id, url, label,
                     is_competitor, note, measure, cited_value, observed_value)
                 SELECT s.id, {position}, t.id, 'https://a.example', 'Home', false, 'Slow.',
                     {measure}, 4200, {observed}
                   FROM suggestions s, tour_screens t"
            )
        };
        for (sql, expected) in [
            (screen(0), None),
            (screen(0), Some("tour_screens_one_per_viewport")),
            (screen(8), Some("tour_screens_page_bounded")),
            (cited(0, "'lcp_ms'", "NULL"), Some("suggestion_pages_measure_whole")),
            (cited(0, "NULL", "4200"), Some("suggestion_pages_measure_whole")),
            (cited(0, "'lcp_ms'", "'NaN'"), Some("suggestion_pages_values_finite")),
            (cited(8, "'lcp_ms'", "4200"), Some("suggestion_pages_position_bounded")),
            (cited(0, "'lcp_ms'", "4200"), None),
            (cited(0, "'lcp_ms'", "4200"), Some("suggestion_pages_position_unique")),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }

    #[tokio::test]
    async fn templates_arrive_where_loops_have_already_run() {
        let up = include_str!("../../migrations/2026-12-23-120000-0000_loop_templates/up.sql");
        let down = include_str!("../../migrations/2026-12-23-120000-0000_loop_templates/down.sql");
        let (_test_database, client) = setup().await;
        client.batch_execute(&new_loop("Tests", true, 2, 100_000)).await.unwrap();
        let loop_id = "(SELECT id FROM loops)";
        client.batch_execute(&ask("elo", "suggest", "manual", loop_id)).await.unwrap();
        client.batch_execute(&suggest(2, 1)).await.unwrap();
        client
            .batch_execute(&set("state = 'dismissed', dismiss_reason = 'Not now.'"))
            .await
            .unwrap();
        client.batch_execute(down).await.unwrap();
        client.batch_execute(up).await.unwrap();
        let kept = "SELECT format('%s %s %s', l.tour_json, a.tour_json, s.comparison_json)
                      FROM loops l, analyses a, suggestions s WHERE s.state = 'dismissed'";
        let kept: String = client.query_one(kept, &[]).await.unwrap().get(0);
        assert_eq!(kept, "[] [] []");
    }

    #[tokio::test]
    async fn batched_loop_queries_aggregate_usage_latest_runs_and_new_suggestions() {
        let (test_database, client) = setup().await;
        let connections = std::num::NonZeroU16::new(2).unwrap();
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
        let pool = database::testing::pool(test_database.url(), connections, wait).unwrap();

        client
            .batch_execute(
                "INSERT INTO analysts (name, pairing_sha256, pairing_expires_at, created_at)
                 VALUES ('analyst-1', decode(repeat('aa', 32), 'hex'),
                     now() + INTERVAL '1 hour', now())",
            )
            .await
            .unwrap();
        let analyst_id: i64 =
            client.query_one("SELECT id FROM analysts", &[]).await.unwrap().get(0);

        for name in ["Mixed", "NullCost", "ZeroCost", "Empty"] {
            client.batch_execute(&new_loop(name, true, 5, 100_000)).await.unwrap();
        }
        let rows = client.query("SELECT id FROM loops ORDER BY id ASC", &[]).await.unwrap();
        let ids: Vec<database::types::LoopId> = rows
            .iter()
            .map(|row| database::types::LoopId::try_from(row.get::<_, i64>(0)).unwrap())
            .collect();
        let [mixed, null_cost, zero_cost, empty] = [ids[0], ids[1], ids[2], ids[3]];

        let insert_analysis = async |loop_id: database::types::LoopId,
                                     state: &str,
                                     analyst: Option<i64>,
                                     input: i64,
                                     output: i64,
                                     cost: Option<i64>,
                                     age_hours: i32|
               -> i64 {
            let (harness, summary) =
                if state == "completed" { (Some("claude"), Some("Done.")) } else { (None, None) };
            let sql = "
                INSERT INTO analyses (public_id, project_id, kind, trigger, loop_id, state,
                    attempts, analyst_id, harness, summary, input_tokens, output_tokens,
                    cost_microusd, requested_at, finished_at, tour_json)
                SELECT uuidv7(), id, 'suggest', 'manual', $1, $2::text::analysis_state, 1, $3,
                    $4::text::analysis_harness, $5::text, $6::bigint, $7::bigint, $8::bigint,
                    now() - make_interval(hours => $9), now(), '[]'
                  FROM projects WHERE slug = 'elo'
                RETURNING id";
            client
                .query_one(
                    sql,
                    &[
                        &*loop_id, &state, &analyst, &harness, &summary, &input, &output, &cost,
                        &age_hours,
                    ],
                )
                .await
                .unwrap()
                .get(0)
        };

        let _old_mixed =
            insert_analysis(mixed, "completed", Some(analyst_id), 9_000, 1_000, Some(9_999), 200)
                .await;
        let _unstarted_cancelled =
            insert_analysis(mixed, "cancelled", None, 777, 888, Some(5_000), 20).await;
        let _started_cancelled =
            insert_analysis(mixed, "cancelled", Some(analyst_id), 100, 50, Some(200), 10).await;
        let latest_mixed =
            insert_analysis(mixed, "completed", Some(analyst_id), 300, 40, None, 2).await;

        let latest_null_cost =
            insert_analysis(null_cost, "completed", Some(analyst_id), 10, 5, None, 3).await;
        let large_half: i64 = (i64::MAX / 2) + 100;
        let _large_first =
            insert_analysis(zero_cost, "completed", Some(analyst_id), large_half, 0, Some(0), 2)
                .await;
        let latest_zero_cost =
            insert_analysis(zero_cost, "completed", Some(analyst_id), large_half, 0, Some(0), 1)
                .await;

        let add_suggestion = async |loop_id: database::types::LoopId,
                                    analysis_id: i64,
                                    title: &str,
                                    dismissed: bool| {
            let dismiss_sql = if dismissed {
                format!(
                    "UPDATE suggestions SET state = 'dismissed', dismiss_reason = 'No.'
                      WHERE loop_id = {} AND title = '{title}';",
                    *loop_id
                )
            } else {
                String::new()
            };
            let sql = format!(
                "BEGIN;
                 INSERT INTO suggestions (public_id, loop_id, project_id, analysis_id, title,
                     problem, impact, recommended_position, state, created_at, state_changed_at,
                     comparison_json)
                 SELECT uuidv7(), {}, id, {analysis_id}, '{title}', 'Problem.', 'high', 0, 'new',
                     now(), now(), '[]'
                   FROM projects WHERE slug = 'elo';
                 INSERT INTO suggestion_options (suggestion_id, position, title, summary, impact,
                     scope, risk, risk_level, brief)
                 SELECT id, position, 'Opt', 'So.', 'Much.', 'Small.', 'None.', 'low', 'Do it.'
                   FROM suggestions, generate_series(0, 1) AS position
                  WHERE loop_id = {} AND title = '{title}';
                 {dismiss_sql}
                 COMMIT",
                *loop_id, *loop_id
            );
            client.batch_execute(&sql).await.unwrap();
        };

        add_suggestion(mixed, latest_mixed, "One", false).await;
        add_suggestion(mixed, latest_mixed, "Two", false).await;
        add_suggestion(mixed, latest_mixed, "Three", true).await;
        add_suggestion(null_cost, latest_null_cost, "Gone", true).await;
        add_suggestion(zero_cost, latest_zero_cost, "Fresh", false).await;

        let revise_sql = format!(
            "WITH target AS (
                 SELECT id FROM suggestions WHERE loop_id = {} AND title = 'One'
             ),
             page AS (
                 INSERT INTO design_pages (suggestion_id, url, system_json, captured_at)
                 SELECT id, 'https://elo.example/', '{{}}', now() FROM target
                 RETURNING suggestion_id
             ),
             version AS (
                 INSERT INTO design_versions (public_id, suggestion_id, position, number,
                     analysis_id, rationale, improves_clarity, improves_conversion,
                     improves_accessibility, improves_consistency, html, css, findings_json,
                     created_at)
                 SELECT uuidv7(), suggestion_id, 0, 1, {latest_mixed}, 'Cleaner.', true, false,
                     false, false, '<main>ok</main>', '', '[]', now()
                   FROM page
                 RETURNING id
             )
             INSERT INTO analyses (public_id, project_id, kind, trigger, loop_id,
                 revises_version_id, state, attempts, analyst_id, harness, summary,
                 input_tokens, output_tokens, cost_microusd, requested_at, finished_at,
                 tour_json)
             SELECT uuidv7(), projects.id, 'revise', 'manual', {}, version.id, 'completed', 1,
                 {analyst_id}, 'claude', 'Revised.', 50, 10, 25,
                 now() - INTERVAL '1 hour', now(), '[]'
               FROM projects, version WHERE projects.slug = 'elo'",
            *mixed, *mixed
        );
        client.batch_execute(&revise_sql).await.unwrap();

        let expected_large_tokens = u64::try_from(large_half).unwrap() * 2;
        assert!(expected_large_tokens > u64::try_from(i64::MAX).unwrap());

        pool.read(async move |connection| {
            let since = connection.now().get() - time::Duration::days(7);

            assert!(
                database::queries::loops::used_since_for_loops(connection, &[], since)
                    .await?
                    .is_empty()
            );
            assert!(
                database::queries::loops::last_runs_for_loops(connection, &[]).await?.is_empty()
            );
            assert!(
                database::queries::loops::last_run_requested_at_for_loops(connection, &[])
                    .await?
                    .is_empty()
            );
            assert!(
                database::queries::suggestions::count_new_for_loops(connection, &[])
                    .await?
                    .is_empty()
            );

            let used =
                database::queries::loops::used_since_for_loops(connection, &ids, since).await?;
            assert_eq!(
                used.get(&mixed).copied(),
                Some(database::queries::loops::Used {
                    runs: 3,
                    tokens: 550,
                    cost_microusd: Some(225),
                })
            );
            assert_eq!(
                used.get(&null_cost).copied(),
                Some(database::queries::loops::Used { runs: 1, tokens: 15, cost_microusd: None })
            );
            assert_eq!(
                used.get(&zero_cost).copied(),
                Some(database::queries::loops::Used {
                    runs: 2,
                    tokens: expected_large_tokens,
                    cost_microusd: Some(0),
                })
            );
            assert!(!used.contains_key(&empty));

            let dup_used =
                database::queries::loops::used_since_for_loops(connection, &[mixed, mixed], since)
                    .await?;
            assert_eq!(dup_used.len(), 1);
            assert_eq!(dup_used.get(&mixed), used.get(&mixed));

            for &loop_id in &ids {
                let single =
                    database::queries::loops::used_since(connection, loop_id, since).await?;
                assert_eq!(single, used.get(&loop_id).copied().unwrap_or_default());
            }

            let last_runs = database::queries::loops::last_runs_for_loops(connection, &ids).await?;
            assert_eq!(last_runs.len(), 3);
            assert_eq!(*last_runs[&mixed].id, latest_mixed);
            assert_eq!(*last_runs[&null_cost].id, latest_null_cost);
            assert_eq!(*last_runs[&zero_cost].id, latest_zero_cost);
            assert!(!last_runs.contains_key(&empty));

            let last_requested =
                database::queries::loops::last_run_requested_at_for_loops(connection, &ids).await?;
            assert_eq!(last_requested.len(), 3);
            for (&loop_id, run) in &last_runs {
                assert_eq!(last_requested.get(&loop_id), Some(&run.requested_at));
            }

            let counts =
                database::queries::suggestions::count_new_for_loops(connection, &ids).await?;
            assert_eq!(counts.len(), 2);
            assert_eq!(counts.get(&mixed), Some(&2));
            assert_eq!(counts.get(&zero_cost), Some(&1));
            assert!(!counts.contains_key(&null_cost));
            assert!(!counts.contains_key(&empty));

            Ok(())
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn repo_file_context_and_analysis_context_files_enforce_schema_invariants() {
        let (_test_database, client) = setup().await;
        client.batch_execute(&new_loop("Tests", true, 2, 100_000)).await.unwrap();
        client
            .batch_execute(&ask("elo", "suggest", "manual", "(SELECT id FROM loops)"))
            .await
            .unwrap();

        let insert_context = |kind: &str, url: &str, body: &str, path: &str, instruction: &str| {
            format!(
                "INSERT INTO project_context_items (public_id, project_id, kind, title, url, body,
                     file_path, as_instruction, created_at)
                 SELECT uuidv7(), id, '{kind}', 'Doc', {url}, {body}, {path}, {instruction}, now()
                   FROM projects WHERE slug = 'elo'"
            )
        };
        let by_kind = Some("project_context_items_fields_by_kind");
        for (sql, expected) in [
            (insert_context("repo_file", "NULL", "NULL", "NULL", "NULL"), by_kind),
            (
                insert_context("repo_file", "'https://a.example'", "NULL", "'AGENTS.md'", "NULL"),
                by_kind,
            ),
            (insert_context("note", "NULL", "'x'", "'AGENTS.md'", "NULL"), by_kind),
            (insert_context("note", "NULL", "'x'", "NULL", "TRUE"), by_kind),
            (
                insert_context("repo_file", "NULL", "NULL", "'AGENTS.md'", "FALSE"),
                Some("tautology_true"),
            ),
            (
                insert_context("repo_file", "NULL", "NULL", "'../secret.md'", "NULL"),
                Some("context_file_path_valid"),
            ),
            (insert_context("repo_file", "NULL", "NULL", "'AGENTS.md'", "NULL"), None),
            (insert_context("repo_file", "NULL", "'Rules'", "'.claude/skill.md'", "TRUE"), None),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }

        let sha = "'8eb6fc8c243a142cb9cff81b559ad4b6ab2140a5'";
        let insert_file = |pos: i16, status: &str, commit: &str, byte_len: &str| {
            format!(
                "INSERT INTO analysis_context_files (analysis_id, position, title, file_path,
                     commit_sha, byte_len, status)
                 SELECT id, {pos}, 'Doc', 'AGENTS.md', {commit}, {byte_len}, '{status}'
                   FROM analyses WHERE loop_id IS NOT NULL"
            )
        };
        let by_status = Some("analysis_context_files_fields_by_status");
        for (sql, expected) in [
            (
                insert_file(20, "unreadable", "NULL", "NULL"),
                Some("analysis_context_files_position_bounded"),
            ),
            (insert_file(0, "loaded", "NULL", "10"), by_status),
            (insert_file(0, "loaded", sha, "NULL"), by_status),
            (insert_file(0, "loaded", sha, "32769"), by_status),
            (insert_file(0, "missing", "NULL", "NULL"), by_status),
            (insert_file(0, "missing", sha, "10"), by_status),
            (insert_file(0, "oversized", "NULL", "40000"), by_status),
            (insert_file(0, "oversized", sha, "32768"), by_status),
            (insert_file(0, "unreadable", "NULL", "10"), by_status),
            (insert_file(0, "loaded", sha, "32768"), None),
            (insert_file(1, "missing", sha, "NULL"), None),
            (insert_file(2, "oversized", sha, "NULL"), None),
            (insert_file(3, "oversized", sha, "32769"), None),
            (insert_file(4, "unreadable", "NULL", "NULL"), None),
            (insert_file(5, "unreadable", sha, "NULL"), None),
        ] {
            assert_eq!(refusal(&client, &sql).await.as_deref(), expected, "{sql}");
        }
    }
}
