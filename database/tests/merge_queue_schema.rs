#[cfg(test)]
mod tests {
    const PROJECTS_WITH_LINES: &str = "
        INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
            installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
            allow_forks, default_labels, enabled, created_at, updated_at)
        SELECT uuidv7(), name, 'acme', name, at, 1, 'main', 'private', false, '{}', false, '{}',
            true, now(), now()
          FROM unnest(ARRAY['elo', 'hello']) WITH ORDINALITY AS named (name, at);
        INSERT INTO merge_queue_lines (project_id, main_moves_in_a_row, created_at, updated_at)
        SELECT id, 0, now(), now() FROM projects;";

    const LAST_BATCH: &str = "(SELECT max(id) FROM merge_queue_batches)";
    const LAST_RUN: &str = "(SELECT max(id) FROM runs)";

    const FIXED: Option<&str> = Some("merge_queue_batch_entries_fixed");
    const RUNS_CHECK: Option<&str> = Some("merge_queue_batch_runs_check");

    async fn setup() -> (database::testing::TestDatabase, tokio_postgres::Client) {
        let test_database = database::testing::test_database().await;
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        client.batch_execute(PROJECTS_WITH_LINES).await.unwrap();
        (test_database, client)
    }

    async fn refusal(client: &tokio_postgres::Client, sql: &str) -> Option<String> {
        let error = client.batch_execute(sql).await.err()?;
        if sql.starts_with("BEGIN") {
            client.batch_execute("ROLLBACK").await.unwrap();
        }
        let refused = error.as_db_error().unwrap();
        Some(refused.constraint().unwrap_or_else(|| panic!("{refused}: {sql}")).to_owned())
    }

    async fn check(client: &tokio_postgres::Client, cases: &[(String, Option<&str>)]) {
        for (sql, expected) in cases {
            assert_eq!(refusal(client, sql).await.as_deref(), *expected, "{sql}");
        }
    }

    async fn run_all(client: &tokio_postgres::Client, statements: &[String]) {
        for sql in statements {
            assert_eq!(refusal(client, sql).await, None, "{sql}");
        }
    }

    fn project(slug: &str) -> String {
        format!("(SELECT id FROM projects WHERE slug = '{slug}')")
    }

    fn entry(slug: &str, pr: u32) -> String {
        format!(
            "(SELECT max(id) FROM merge_queue_entries
               WHERE project_id = {} AND pr_number = {pr})",
            project(slug)
        )
    }

    fn sha(digit: &str) -> String {
        format!("'{}'", digit.repeat(40))
    }

    fn join(slug: &str, pr: u32, place: &str) -> String {
        format!(
            "INSERT INTO merge_queue_entries (public_id, project_id, pr_number, head_sha, place,
                 joined_at)
             VALUES (uuidv7(), {}, {pr}, {}, {place}, now())",
            project(slug),
            sha("e")
        )
    }

    fn leave(slug: &str, pr: u32, reason: &str) -> String {
        format!(
            "UPDATE merge_queue_entries SET place = NULL, left_reason = '{reason}', left_at = now()
              WHERE id = {}",
            entry(slug, pr)
        )
    }

    fn batch(slug: &str, entry_count: u32) -> String {
        format!(
            "INSERT INTO merge_queue_batches (public_id, project_id, main_sha, entry_count,
                 formed_at)
             VALUES (uuidv7(), {}, {}, {entry_count}, now())",
            project(slug),
            sha("a")
        )
    }

    fn take(slug: &str, place: u32, entry: &str) -> String {
        format!(
            "INSERT INTO merge_queue_batch_entries (batch_id, place, project_id, entry_id)
             VALUES ({LAST_BATCH}, {place}, {}, {entry})",
            project(slug)
        )
    }

    fn form(slug: &str, entry_count: u32, taken: &[(u32, u32)]) -> String {
        let taken: Vec<String> =
            taken.iter().map(|&(place, pr)| take(slug, place, &entry(slug, pr))).collect();
        format!("BEGIN; {}; {}; COMMIT", batch(slug, entry_count), taken.join("; "))
    }

    fn combine(place: u32, digit: &str) -> String {
        format!(
            "UPDATE merge_queue_batch_entries SET combined_sha = {}
              WHERE batch_id = {LAST_BATCH} AND place = {place}",
            sha(digit)
        )
    }

    fn pull_request_run(slug: &str, base: &str, head: &str) -> String {
        format!(
            "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, base_sha,
                 pr_number, actor, state, version, created_at, started_at, updated_at)
             VALUES (uuidv7(), {}, 'pull_request', 'refs/pull/9/head', {}, {}, 9, 'garimpo',
                 'running', 1, now(), now(), now())",
            project(slug),
            sha(head),
            sha(base)
        )
    }

    fn finish_run(state: &str) -> String {
        format!(
            "UPDATE runs SET state = '{state}', version = version + 1, finished_at = now(),
                 updated_at = now()
              WHERE id = {LAST_RUN}"
        )
    }

    fn rerun() -> String {
        format!(
            "UPDATE runs SET state = 'running', version = version + 1, finished_at = NULL,
                 updated_at = now()
              WHERE id = {LAST_RUN}"
        )
    }

    fn test(number: u32, last_place: u32) -> String {
        format!(
            "INSERT INTO merge_queue_batch_runs (batch_id, number, project_id, last_place, run_id,
                 created_at)
             SELECT id, {number}, project_id, {last_place}, {LAST_RUN}, now()
               FROM merge_queue_batches WHERE id = {LAST_BATCH}"
        )
    }

    fn record(number: u32, result: &str) -> String {
        format!(
            "UPDATE merge_queue_batch_runs SET result = '{result}', finished_at = now()
              WHERE batch_id = {LAST_BATCH} AND number = {number}"
        )
    }

    fn land(number: u32) -> String {
        format!(
            "UPDATE merge_queue_batches SET landed_run_number = {number}, ended_at = now()
              WHERE id = {LAST_BATCH}"
        )
    }

    fn give_up(cause: &str) -> String {
        format!(
            "UPDATE merge_queue_batches SET give_up_cause = '{cause}', ended_at = now()
              WHERE id = {LAST_BATCH}"
        )
    }

    fn set_batch(columns: &str) -> String {
        format!("UPDATE merge_queue_batches SET {columns} WHERE id = {LAST_BATCH}")
    }

    #[tokio::test]
    async fn a_line_runs_or_is_paused_for_one_cause() {
        let (_test_database, client) = setup().await;
        let state = |moves: &str, cause: &str| {
            format!(
                "UPDATE merge_queue_lines SET main_moves_in_a_row = {moves}, pause_cause = {cause}
                  WHERE project_id = {}",
                project("elo")
            )
        };
        let run_or_paused = Some("merge_queue_lines_run_or_paused");
        check(
            &client,
            &[
                (state("NULL", "NULL"), run_or_paused),
                (state("0", "'main_is_red'"), run_or_paused),
                (state("NULL", "'main_is_red'"), None),
                (state("2", "NULL"), None),
                (state("3", "NULL"), Some("merge_queue_lines_main_moves_below_limit")),
                (state("-1", "NULL"), Some("non_negative_smallint_not_negative")),
                (
                    format!(
                        "INSERT INTO merge_queue_lines (project_id, main_moves_in_a_row, created_at,
                             updated_at)
                         VALUES ({}, 0, now(), now())",
                        project("elo")
                    ),
                    Some("merge_queue_lines_pkey"),
                ),
            ],
        )
        .await;
        let unknown = client.batch_execute(&state("NULL", "'bored'")).await.unwrap_err();
        assert_eq!(
            unknown.code(),
            Some(&tokio_postgres::error::SqlState::INVALID_TEXT_REPRESENTATION)
        );
    }

    #[tokio::test]
    async fn a_project_has_at_most_one_open_batch() {
        let (_test_database, client) = setup().await;
        run_all(&client, &[join("elo", 1, "1"), join("elo", 2, "2"), join("hello", 1, "1")]).await;
        check(
            &client,
            &[
                (form("elo", 1, &[(1, 1)]), None),
                (form("elo", 1, &[(1, 2)]), Some("merge_queue_batches_one_open")),
                (form("hello", 1, &[(1, 1)]), None),
                (
                    "UPDATE merge_queue_batches SET give_up_cause = 'main_moved', ended_at = now()"
                        .to_owned(),
                    None,
                ),
                (form("elo", 1, &[(1, 2)]), None),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn a_paused_line_forms_no_batch_and_keeps_the_open_one() {
        let (_test_database, client) = setup().await;
        let set_lines = |columns: &str| format!("UPDATE merge_queue_lines SET {columns}");
        let pause = set_lines("main_moves_in_a_row = NULL, pause_cause = 'work_failed'");
        let resume = set_lines("main_moves_in_a_row = 0, pause_cause = NULL");
        check(
            &client,
            &[
                (join("elo", 1, "1"), None),
                (pause.clone(), None),
                (form("elo", 1, &[(1, 1)]), Some("merge_queue_batches_transitions")),
                (resume, None),
                (form("elo", 1, &[(1, 1)]), None),
                (pause, None),
                (combine(1, "1"), None),
                (pull_request_run("elo", "a", "1"), None),
                (test(1, 1), None),
                (finish_run("succeeded"), None),
                (record(1, "passed"), None),
                (land(1), None),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn a_pull_request_has_at_most_one_entry_that_has_not_left() {
        let (_test_database, client) = setup().await;
        let one_entry = Some("merge_queue_entries_one_per_pull_request");
        check(
            &client,
            &[
                (join("elo", 1, "1"), None),
                (join("elo", 1, "2"), one_entry),
                (join("hello", 1, "1"), None),
                (leave("elo", 1, "changed"), None),
                (join("elo", 1, "1"), None),
                (join("elo", 1, "2"), one_entry),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn an_entry_has_a_place_of_its_own_among_a_hundred() {
        let (_test_database, client) = setup().await;
        let at_most_a_hundred = Some("merge_queue_entries_at_most_a_hundred");
        check(
            &client,
            &[
                (join("elo", 1, "1"), None),
                (join("elo", 2, "1"), Some("merge_queue_entries_place_unique")),
                (join("elo", 2, "0"), at_most_a_hundred),
                (join("elo", 2, "101"), at_most_a_hundred),
                (join("elo", 2, "100"), None),
                (join("elo", 3, "NULL"), Some("merge_queue_entries_wait_or_left")),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn an_entry_that_has_left_has_one_reason_and_never_comes_back() {
        let (_test_database, client) = setup().await;
        run_all(&client, &[join("elo", 1, "1"), join("elo", 2, "2")]).await;
        let set = |columns: &str| {
            format!("UPDATE merge_queue_entries SET {columns} WHERE id = {}", entry("elo", 1))
        };
        let wait_or_left = Some("merge_queue_entries_wait_or_left");
        let transitions = Some("merge_queue_entries_transitions");
        check(
            &client,
            &[
                (set("left_reason = 'failed', left_at = now()"), wait_or_left),
                (set("place = NULL, left_at = now()"), wait_or_left),
                (set("place = NULL, left_reason = 'failed'"), wait_or_left),
                (leave("elo", 1, "failed"), None),
                (set("left_reason = 'withdrawn'"), transitions),
                (set("place = 1, left_reason = NULL, left_at = NULL"), transitions),
                (join("elo", 1, "1"), None),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn an_entry_its_batch_and_the_runs_of_the_batch_are_of_one_project() {
        let (_test_database, client) = setup().await;
        run_all(&client, &[join("elo", 1, "1"), join("hello", 1, "1")]).await;
        let of_two_projects = |slug: &str, entry: &str| {
            format!("BEGIN; {}; {}; COMMIT", batch("elo", 1), take(slug, 1, entry))
        };
        check(
            &client,
            &[
                (
                    of_two_projects("elo", &entry("hello", 1)),
                    Some("merge_queue_batch_entries_entry_fkey"),
                ),
                (
                    of_two_projects("hello", &entry("hello", 1)),
                    Some("merge_queue_batch_entries_batch_fkey"),
                ),
                (form("elo", 1, &[(1, 1)]), None),
                (combine(1, "1"), None),
                (pull_request_run("hello", "a", "1"), None),
                (test(1, 1), RUNS_CHECK),
                (pull_request_run("elo", "a", "1"), None),
                (
                    test(1, 1).replace("project_id, 1, (", &format!("{}, 1, (", project("hello"))),
                    Some("merge_queue_batch_runs_batch_fkey"),
                ),
                (test(1, 1), None),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn a_batch_has_one_to_four_entries_at_fixed_commits_and_places() {
        let (_test_database, client) = setup().await;
        for pr in 1..=6 {
            run_all(&client, &[join("elo", pr, &pr.to_string())]).await;
        }
        run_all(&client, &[leave("elo", 6, "withdrawn")]).await;
        let set = |columns: &str| {
            format!(
                "UPDATE merge_queue_batch_entries SET {columns}
                  WHERE batch_id = {LAST_BATCH} AND place = 1"
            )
        };
        let entry_count = Some("merge_queue_batches_entry_count");
        check(
            &client,
            &[
                (format!("BEGIN; {}; COMMIT", batch("elo", 1)), entry_count),
                (batch("elo", 0), Some("positive_smallint_positive")),
                (batch("elo", 5), Some("merge_queue_batches_at_most_four")),
                (form("elo", 2, &[(1, 1)]), entry_count),
                (form("elo", 1, &[(1, 1), (2, 2)]), FIXED),
                (form("elo", 2, &[(1, 1), (3, 2)]), FIXED),
                (form("elo", 2, &[(1, 1), (1, 2)]), Some("merge_queue_batch_entries_pkey")),
                (form("elo", 2, &[(1, 1), (2, 1)]), Some("merge_queue_batch_entries_entry_unique")),
                (form("elo", 1, &[(1, 6)]), FIXED),
                (form("elo", 4, &[(1, 1), (2, 2), (3, 3), (4, 4)]), None),
                (take("elo", 5, &entry("elo", 5)), FIXED),
                (set("place = 5"), FIXED),
                (set(&format!("entry_id = {}", entry("elo", 5))), FIXED),
                ("DELETE FROM merge_queue_batch_entries WHERE place = 4".to_owned(), FIXED),
                (set_batch("entry_count = 3"), Some("merge_queue_batches_transitions")),
                (
                    format!("UPDATE merge_queue_entries SET head_sha = {}", sha("f")),
                    Some("merge_queue_entries_transitions"),
                ),
                (
                    format!("DELETE FROM merge_queue_entries WHERE id = {}", entry("elo", 1)),
                    Some("merge_queue_batch_entries_entry_fkey"),
                ),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn a_batch_combines_each_entry_once_before_its_first_run() {
        let (_test_database, client) = setup().await;
        run_all(&client, &[join("elo", 1, "1"), join("elo", 2, "2"), join("elo", 3, "3")]).await;
        check(
            &client,
            &[
                (form("elo", 3, &[(1, 1), (2, 2), (3, 3)]), None),
                (combine(1, "1"), None),
                (combine(1, "2"), FIXED),
                (combine(3, "1"), Some("merge_queue_batch_entries_commit_unique")),
                (combine(3, "3"), None),
                (pull_request_run("elo", "a", "3"), None),
                (test(1, 2), RUNS_CHECK),
                (test(1, 3), None),
                (combine(2, "2"), FIXED),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn a_batch_keeps_its_commit_of_main_and_its_runs_are_on_top_of_it() {
        let (_test_database, client) = setup().await;
        let push = pull_request_run("elo", "a", "1")
            .replace("'pull_request', 'refs/pull/9/head'", "'push', 'refs/heads/main'")
            .replace(", 9, 'garimpo'", ", NULL, 'garimpo'");
        let set_run = |columns: &str| format!("UPDATE merge_queue_batch_runs SET {columns}");
        check(
            &client,
            &[
                (join("elo", 1, "1"), None),
                (form("elo", 1, &[(1, 1)]), None),
                (combine(1, "1"), None),
                (
                    set_batch(&format!("main_sha = {}", sha("b"))),
                    Some("merge_queue_batches_transitions"),
                ),
                (pull_request_run("elo", "b", "1"), None),
                (test(1, 1), RUNS_CHECK),
                (pull_request_run("elo", "a", "2"), None),
                (test(1, 1), RUNS_CHECK),
                (push, None),
                (test(1, 1), RUNS_CHECK),
                (pull_request_run("elo", "a", "1"), None),
                (test(5, 1), Some("merge_queue_batch_runs_at_most_four")),
                (test(1, 1), None),
                (test(2, 1), Some("merge_queue_batch_runs_one_unfinished")),
                (set_run("run_id = (SELECT min(id) FROM runs)"), RUNS_CHECK),
                (set_run("last_place = 2"), RUNS_CHECK),
                ("DELETE FROM merge_queue_batch_runs".to_owned(), RUNS_CHECK),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn a_batch_lands_only_at_a_commit_whose_run_succeeded() {
        let (_test_database, client) = setup().await;
        let not_passed = Some("merge_queue_batches_landed_run_passed");
        check(
            &client,
            &[
                (join("elo", 1, "1"), None),
                (join("elo", 2, "2"), None),
                (form("elo", 2, &[(1, 1), (2, 2)]), None),
                (combine(1, "1"), None),
                (combine(2, "2"), None),
                (land(1), not_passed),
                (pull_request_run("elo", "a", "2"), None),
                (test(1, 2), None),
                (land(1), not_passed),
                (record(1, "passed"), RUNS_CHECK),
                (record(1, "failed"), RUNS_CHECK),
                (finish_run("failed"), None),
                (record(1, "passed"), RUNS_CHECK),
                (
                    record(1, "failed").replace(", finished_at = now()", ""),
                    Some("merge_queue_batch_runs_finished_with_a_result"),
                ),
                (record(1, "failed"), None),
                (land(1), not_passed),
                (pull_request_run("elo", "a", "1"), None),
                (test(2, 1), None),
                (finish_run("succeeded"), None),
                (record(2, "failed"), RUNS_CHECK),
                (record(2, "passed"), None),
                (record(2, "failed"), RUNS_CHECK),
                (land(1), not_passed),
                (land(3), not_passed),
                (land(2), None),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn a_failure_counts_again_only_once_its_run_runs_again() {
        let (_test_database, client) = setup().await;
        check(
            &client,
            &[
                (join("elo", 1, "1"), None),
                (form("elo", 1, &[(1, 1)]), None),
                (combine(1, "1"), None),
                (pull_request_run("elo", "a", "1"), None),
                (test(1, 1), None),
                (finish_run("failed"), None),
                (record(1, "failed"), None),
                (test(2, 1), RUNS_CHECK),
                (rerun(), None),
                (test(2, 1), None),
                (record(2, "failed"), RUNS_CHECK),
                (finish_run("failed"), None),
                (record(2, "failed"), None),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn a_batch_ends_once_as_landed_or_given_up() {
        let (_test_database, client) = setup().await;
        let landed_or_given_up = Some("merge_queue_batches_landed_or_given_up");
        let transitions = Some("merge_queue_batches_transitions");
        let reopen = set_batch("give_up_cause = NULL, landed_run_number = NULL, ended_at = NULL");
        check(
            &client,
            &[
                (join("elo", 1, "1"), None),
                (form("elo", 1, &[(1, 1)]), None),
                (combine(1, "1"), None),
                (pull_request_run("elo", "a", "1"), None),
                (finish_run("succeeded"), None),
                (test(1, 1), None),
                (record(1, "passed"), None),
                (set_batch("ended_at = now()"), landed_or_given_up),
                (set_batch("landed_run_number = 1"), landed_or_given_up),
                (
                    set_batch(
                        "landed_run_number = 1, give_up_cause = 'main_moved', ended_at = now()",
                    ),
                    landed_or_given_up,
                ),
                (land(1), None),
                (give_up("main_moved"), transitions),
                (reopen.clone(), transitions),
                (form("elo", 1, &[(1, 1)]), None),
                (give_up("entry_left"), None),
                (land(1), transitions),
                (reopen, transitions),
                (combine(1, "1"), FIXED),
                (form("elo", 1, &[(1, 1)]), None),
                (combine(1, "1"), None),
                (test(1, 1), None),
                (give_up("main_moved"), None),
                (record(1, "passed"), RUNS_CHECK),
                (test(2, 1), RUNS_CHECK),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn postgres_has_the_limits_of_the_rules() {
        let (_test_database, client) = setup().await;
        let limits = client
            .query(
                "SELECT conname::text, (regexp_matches(pg_get_constraintdef(oid), '\\d+', 'g'))[1]
                   FROM pg_constraint
                  WHERE conname IN ('merge_queue_lines_main_moves_below_limit',
                    'merge_queue_entries_at_most_a_hundred', 'merge_queue_batches_at_most_four',
                    'merge_queue_batch_runs_at_most_four')
                  ORDER BY conname, oid",
                &[],
            )
            .await
            .unwrap();
        let limits: Vec<(String, usize)> = limits
            .iter()
            .map(|row| (row.get(0), row.get::<_, String>(1).parse().unwrap()))
            .collect();
        let of = |name: &str| {
            limits.iter().filter(|(of, _)| of == name).map(|&(_, limit)| limit).max().unwrap()
        };
        assert_eq!(
            of("merge_queue_lines_main_moves_below_limit"),
            usize::try_from(merge_queue::MAIN_MOVES_MAX).unwrap()
        );
        assert_eq!(of("merge_queue_entries_at_most_a_hundred"), merge_queue::LINE_ENTRIES_MAX);
        assert_eq!(of("merge_queue_batches_at_most_four"), merge_queue::BATCH_ENTRIES_MAX);
        assert_eq!(of("merge_queue_batch_runs_at_most_four"), merge_queue::BATCH_RUNS_MAX);
    }
}
