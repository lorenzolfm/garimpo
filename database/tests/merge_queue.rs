#[cfg(test)]
mod tests {
    type Entries = Vec<database::queries::merge_queue::WaitingEntry>;

    const MAIN: &str = "a";

    struct Bench {
        _test_database: database::testing::TestDatabase,
        pool: database::Pool,
        client: tokio_postgres::Client,
        project: database::types::ProjectId,
    }

    fn commit(digit: &str) -> database::types::Commit {
        digit.repeat(database::types::COMMIT_DIGITS).parse().unwrap()
    }

    fn number(pr: i32) -> database::types::PositiveInteger {
        database::types::PositiveInteger::try_from(pr).unwrap()
    }

    fn order(entries: &Entries) -> Vec<(i32, i16)> {
        entries.iter().map(|entry| (*entry.pr_number, entry.place)).collect()
    }

    impl Bench {
        async fn new() -> Self {
            let test_database = database::testing::test_database().await;
            let pool = database::testing::pool(
                test_database.url(),
                std::num::NonZeroU16::new(8).unwrap(),
                database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap(),
            )
            .unwrap();
            let (client, connection) =
                tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(connection);
            let id: i64 = client
                .query_one(
                    "INSERT INTO projects (public_id, slug, github_owner, github_repo,
                         github_repo_id, installation_id, default_branch, visibility,
                         trusted_authors_only, trusted_authors, allow_forks, default_labels,
                         enabled, created_at, updated_at)
                     VALUES (uuidv7(), 'elo', 'acme', 'elo', 1, 1, 'main', 'private', false, '{}',
                         false, '{}', true, now(), now())
                     RETURNING id",
                    &[],
                )
                .await
                .unwrap()
                .get(0);
            let project = database::types::ProjectId::try_from(id).unwrap();
            let bench = Self { _test_database: test_database, pool, client, project };
            assert_eq!(bench.find_line().await, None);
            for _ in 0..2 {
                let line = bench
                    .pool
                    .write(async |connection| {
                        database::queries::merge_queue::open_line(connection, project).await
                    })
                    .await
                    .unwrap();
                assert_eq!(line.state, merge_queue::LineState::STARTED);
                assert_eq!(bench.find_line().await, Some(line));
            }
            bench
        }

        async fn find_line(&self) -> Option<database::queries::merge_queue::Line> {
            self.pool
                .read(async |connection| {
                    database::queries::merge_queue::find_line(connection, self.project).await
                })
                .await
                .unwrap()
        }

        async fn state(&self) -> merge_queue::LineState {
            self.find_line().await.unwrap().state
        }

        async fn record(&self, event: merge_queue::LineEvent) -> merge_queue::LineState {
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::record_event(connection, self.project, event)
                        .await
                })
                .await
                .unwrap()
        }

        async fn join(&self, pr: i32) -> database::queries::merge_queue::JoinOutcome {
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::join(
                        connection,
                        self.project,
                        number(pr),
                        commit("e"),
                    )
                    .await
                })
                .await
                .unwrap()
        }

        async fn joined(&self, pr: i32) -> database::types::MergeQueueEntryId {
            match self.join(pr).await {
                database::queries::merge_queue::JoinOutcome::Joined(entry) => entry.id,
                other => panic!("{other:?}"),
            }
        }

        async fn leave(
            &self,
            entry: database::types::MergeQueueEntryId,
            reason: database::types::merge_queue::LeaveReason,
        ) -> bool {
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::leave(connection, self.project, entry, reason)
                        .await
                })
                .await
                .unwrap()
        }

        async fn put(
            &self,
            entry: database::types::MergeQueueEntryId,
            to: database::queries::merge_queue::MoveTo,
        ) -> database::queries::merge_queue::MoveOutcome {
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::move_waiting(
                        connection,
                        self.project,
                        entry,
                        to,
                    )
                    .await
                })
                .await
                .unwrap()
        }

        async fn order(&self) -> Vec<(i32, i16)> {
            let entries = self
                .pool
                .read(async |connection| {
                    database::queries::merge_queue::list_waiting(connection, self.project).await
                })
                .await
                .unwrap();
            order(&entries)
        }

        async fn left(&self) -> Vec<(i32, String)> {
            self.client
                .query(
                    "SELECT pr_number::int, left_reason::text FROM merge_queue_entries
                      WHERE left_reason IS NOT NULL ORDER BY pr_number",
                    &[],
                )
                .await
                .unwrap()
                .iter()
                .map(|row| (row.get(0), row.get(1)))
                .collect()
        }

        async fn form(&self, entries: &[database::types::MergeQueueEntryId]) {
            let batch = merge_queue::Batch::new(entries.to_vec()).unwrap();
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::form_batch(
                        connection,
                        self.project,
                        commit(MAIN),
                        &batch,
                    )
                    .await
                })
                .await
                .unwrap();
        }

        async fn find_batch(&self) -> Option<database::queries::merge_queue::OpenBatch> {
            self.pool
                .read(async |connection| {
                    database::queries::merge_queue::find_open_batch(connection, self.project).await
                })
                .await
                .unwrap()
        }

        async fn batch(&self) -> database::queries::merge_queue::OpenBatch {
            self.find_batch().await.unwrap()
        }

        async fn combine(&self, commits: &[(database::types::MergeQueueEntryId, &str)]) {
            let batch = self.batch().await;
            let commits: Vec<_> =
                commits.iter().map(|&(entry, digit)| (entry, commit(digit))).collect();
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::combine(connection, &batch, &commits).await
                })
                .await
                .unwrap();
        }

        async fn run_at(&self, head: &str) -> database::types::RunId {
            let id: i64 = self
                .client
                .query_one(
                    "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha,
                         base_sha, pr_number, actor, state, version, created_at, started_at,
                         updated_at)
                     SELECT uuidv7(), id, 'pull_request', 'refs/pull/9/head', repeat($1, 40),
                         repeat($2, 40), 9, 'garimpo', 'running', 1, now(), now(), now()
                       FROM projects
                     RETURNING id",
                    &[&head, &MAIN],
                )
                .await
                .unwrap()
                .get(0);
            database::types::RunId::try_from(id).unwrap()
        }

        async fn start(&self, run: database::types::RunId) {
            let batch = self.batch().await;
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::start_run(connection, &batch, run).await
                })
                .await
                .unwrap();
        }

        async fn finish(&self, run: database::types::RunId, result: merge_queue::RunResult) {
            let state = match result {
                merge_queue::RunResult::Passed => "succeeded",
                merge_queue::RunResult::Failed => "failed",
            };
            self.client
                .execute(
                    "UPDATE runs SET state = $2::text::run_state, version = version + 1,
                         finished_at = now(), updated_at = now()
                      WHERE id = $1",
                    &[&*run, &state],
                )
                .await
                .unwrap();
            let batch = self.batch().await;
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::finish_run(connection, batch.id, result).await
                })
                .await
                .unwrap();
        }

        async fn rerun(&self, run: database::types::RunId) {
            self.client
                .execute(
                    "UPDATE runs SET state = 'running', version = version + 1, finished_at = NULL,
                         updated_at = now()
                      WHERE id = $1",
                    &[&*run],
                )
                .await
                .unwrap();
        }

        async fn next_step(&self) -> merge_queue::NextStep<database::types::MergeQueueEntryId> {
            let batch = self.batch().await;
            batch
                .combined()
                .unwrap()
                .next_step(&batch.finished_runs(), merge_queue::MainHealth::Green)
        }

        async fn land(&self, entries: usize) -> merge_queue::LineState {
            let batch = self.batch().await;
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::land(connection, &batch, entries).await
                })
                .await
                .unwrap()
        }

        async fn give_up(&self, cause: merge_queue::GiveUp) -> merge_queue::LineState {
            let batch = self.batch().await;
            self.pool
                .write(async |connection| {
                    database::queries::merge_queue::give_up(connection, &batch, cause).await
                })
                .await
                .unwrap()
        }
    }

    fn running(main_moves: u32) -> merge_queue::LineState {
        merge_queue::LineState::Running {
            main_moves_in_a_row: merge_queue::MainMoves::new(main_moves).unwrap(),
        }
    }

    #[tokio::test]
    async fn a_line_keeps_the_state_that_each_event_leaves() {
        let bench = Bench::new().await;
        for (event, expected) in [
            (merge_queue::LineEvent::MainPassed, running(0)),
            (merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::MainMoved), running(1)),
            (merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::MainMoved), running(2)),
            (
                merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::MainMoved),
                merge_queue::LineState::Paused(merge_queue::PauseCause::MainKeptMoving),
            ),
            (merge_queue::LineEvent::PersonResumed, running(0)),
        ] {
            assert_eq!(bench.record(event).await, expected, "{event:?}");
            assert_eq!(bench.state().await, expected, "{event:?}");
        }
        let started = bench.find_line().await;
        assert_eq!(bench.record(merge_queue::LineEvent::BatchLanded).await, running(0));
        assert_eq!(bench.find_line().await, started);

        for (event, cause, end) in [
            (
                merge_queue::LineEvent::WorkFailed { tries: merge_queue::WORK_TRIES_MAX },
                merge_queue::PauseCause::WorkFailed,
                merge_queue::LineEvent::PersonResumed,
            ),
            (
                merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::ClientTreeDiffers),
                merge_queue::PauseCause::ClientTreeDiffers,
                merge_queue::LineEvent::PersonResumed,
            ),
            (
                merge_queue::LineEvent::LandedTreeDiffers,
                merge_queue::PauseCause::LandedTreeDiffers,
                merge_queue::LineEvent::PersonResumed,
            ),
            (
                merge_queue::LineEvent::RuleMissing,
                merge_queue::PauseCause::RuleMissing,
                merge_queue::LineEvent::RulesComplete,
            ),
            (
                merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::MainIsRed),
                merge_queue::PauseCause::MainIsRed,
                merge_queue::LineEvent::MainPassed,
            ),
        ] {
            let paused = merge_queue::LineState::Paused(cause);
            assert_eq!(bench.record(event).await, paused);
            assert_eq!(bench.state().await, paused);
            assert_eq!(bench.record(end).await, running(0));
        }
    }

    #[tokio::test]
    async fn entries_join_at_the_end_and_close_the_gap_of_one_that_leaves() {
        let bench = Bench::new().await;
        let first = bench.joined(12).await;
        let second = bench.joined(15).await;
        let third = bench.joined(16).await;
        assert_eq!(bench.order().await, [(12, 1), (15, 2), (16, 3)]);
        match bench.join(15).await {
            database::queries::merge_queue::JoinOutcome::AlreadyWaits(entry) => {
                assert_eq!((entry.id, entry.place), (second, 2));
            },
            other => panic!("{other:?}"),
        }

        let withdrawn = database::types::merge_queue::LeaveReason::Withdrawn;
        assert!(bench.leave(first, withdrawn).await);
        assert!(!bench.leave(first, database::types::merge_queue::LeaveReason::Failed).await);
        assert_eq!(bench.order().await, [(15, 1), (16, 2)]);
        assert_eq!(bench.left().await, [(12, "withdrawn".to_owned())]);

        let again = bench.joined(12).await;
        assert_ne!(again, first);
        assert_eq!(bench.order().await, [(15, 1), (16, 2), (12, 3)]);
        assert!(bench.leave(third, withdrawn).await);
        assert_eq!(bench.order().await, [(15, 1), (12, 2)]);
    }

    #[tokio::test]
    async fn an_entry_moves_to_the_front_or_before_another_one() {
        let bench = Bench::new().await;
        let mut entries = Vec::new();
        for pr in 1..=4 {
            entries.push(bench.joined(pr).await);
        }
        let [one, two, three, four] = entries[..] else { unreachable!() };
        let front = database::queries::merge_queue::MoveTo::Front;
        let before = database::queries::merge_queue::MoveTo::Before;
        for (entry, to, expected) in [
            (three, front, [3, 1, 2, 4]),
            (three, front, [3, 1, 2, 4]),
            (four, before(one), [3, 4, 1, 2]),
            (three, before(two), [4, 1, 3, 2]),
            (three, before(two), [4, 1, 3, 2]),
            (one, before(one), [4, 1, 3, 2]),
            (four, before(one), [4, 1, 3, 2]),
        ] {
            let moved = bench.put(entry, to).await;
            assert_eq!(moved, database::queries::merge_queue::MoveOutcome::Moved);
            let order: Vec<_> = expected.into_iter().zip(1..).collect();
            assert_eq!(bench.order().await, order, "{entry:?} {to:?}");
        }
        assert!(bench.leave(one, database::types::merge_queue::LeaveReason::Closed).await);
        for (entry, to) in [(one, front), (two, before(one))] {
            let moved = bench.put(entry, to).await;
            assert_eq!(moved, database::queries::merge_queue::MoveOutcome::NotWaiting);
        }
        assert_eq!(bench.order().await, [(4, 1), (3, 2), (2, 3)]);
    }

    #[tokio::test]
    async fn a_line_takes_a_hundred_entries() {
        let bench = Bench::new().await;
        let max = i32::try_from(merge_queue::LINE_ENTRIES_MAX).unwrap();
        bench
            .client
            .execute(
                "INSERT INTO merge_queue_entries (public_id, project_id, pr_number, head_sha, place,
                     joined_at)
                 SELECT uuidv7(), project_id, at, repeat('e', 40), at, now()
                   FROM merge_queue_lines, generate_series(1, $1::int) AS at",
                &[&(max - 1)],
            )
            .await
            .unwrap();
        let last = bench.joined(max).await;
        assert_eq!(
            bench.join(max + 1).await,
            database::queries::merge_queue::JoinOutcome::LineFull
        );
        let front = database::queries::merge_queue::MoveTo::Front;
        assert_eq!(
            bench.put(last, front).await,
            database::queries::merge_queue::MoveOutcome::Moved
        );
        assert!(bench.leave(last, database::types::merge_queue::LeaveReason::Changed).await);
        bench.joined(max + 1).await;
        let order = bench.order().await;
        assert_eq!(order.len(), merge_queue::LINE_ENTRIES_MAX);
        assert_eq!(order.first(), Some(&(1, 1)));
        assert_eq!(order.last(), Some(&(max + 1, 100)));
    }

    #[tokio::test]
    async fn pull_requests_that_join_at_the_same_time_get_places_of_their_own() {
        let bench = Bench::new().await;
        let (one, two, three, again) =
            tokio::join!(bench.join(1), bench.join(2), bench.join(3), bench.join(1));
        let joined = [&one, &two, &three, &again]
            .into_iter()
            .filter(|outcome| {
                matches!(outcome, database::queries::merge_queue::JoinOutcome::Joined(_))
            })
            .count();
        assert_eq!(joined, 3);
        let mut order = bench.order().await;
        assert_eq!(order.iter().map(|&(_, place)| place).collect::<Vec<_>>(), [1, 2, 3]);
        order.sort_unstable();
        assert_eq!(order.iter().map(|&(pr, _)| pr).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[tokio::test]
    async fn the_rules_find_the_bad_entry_of_a_batch_read_from_postgres() {
        let bench = Bench::new().await;
        let mut entries = Vec::new();
        for pr in [12, 15, 16, 18, 20] {
            entries.push(bench.joined(pr).await);
        }
        let [first, conflicting, third, bad, behind] = entries[..] else { unreachable!() };
        assert_eq!(bench.find_batch().await, None);
        bench.form(&[first, conflicting, third, bad]).await;
        assert_eq!(bench.batch().await.combined(), None);

        bench.combine(&[(first, "1"), (third, "3"), (bad, "4")]).await;
        let batch = bench.batch().await;
        assert_eq!(batch.main_sha, commit(MAIN));
        assert_eq!(
            batch
                .entries
                .iter()
                .map(|entry| (*entry.pr_number, entry.head_sha, entry.combined_sha))
                .collect::<Vec<_>>(),
            [
                (12, commit("e"), Some(commit("1"))),
                (15, commit("e"), None),
                (16, commit("e"), Some(commit("3"))),
                (18, commit("e"), Some(commit("4"))),
            ]
        );
        assert_eq!(batch.combined(), merge_queue::Batch::new(vec![first, third, bad]));

        assert_eq!(bench.next_step().await, merge_queue::NextStep::Test { entries: 3 });
        let whole = bench.run_at("4").await;
        bench.start(whole).await;
        assert_eq!(bench.batch().await.finished_runs(), []);
        bench.finish(whole, merge_queue::RunResult::Failed).await;

        assert_eq!(bench.next_step().await, merge_queue::NextStep::RerunFailedJobs);
        bench.rerun(whole).await;
        bench.start(whole).await;
        bench.finish(whole, merge_queue::RunResult::Failed).await;

        assert_eq!(bench.next_step().await, merge_queue::NextStep::Test { entries: 2 });
        let part = bench.run_at("3").await;
        bench.start(part).await;
        bench.finish(part, merge_queue::RunResult::Passed).await;
        assert_eq!(
            bench.batch().await.finished_runs(),
            [
                merge_queue::FinishedRun { entries: 3, result: merge_queue::RunResult::Failed },
                merge_queue::FinishedRun { entries: 3, result: merge_queue::RunResult::Failed },
                merge_queue::FinishedRun { entries: 2, result: merge_queue::RunResult::Passed },
            ]
        );
        assert_eq!(
            bench.next_step().await,
            merge_queue::NextStep::End(merge_queue::BatchEnd::OneLeaves {
                landing: merge_queue::Batch::new(vec![first, third]),
                leaving: bad,
                staying: vec![],
            })
        );

        assert_eq!(bench.land(2).await, running(0));
        assert!(bench.leave(bad, database::types::merge_queue::LeaveReason::Failed).await);
        assert_eq!(bench.find_batch().await, None);
        assert_eq!(bench.order().await, [(15, 1), (20, 2)]);
        assert_eq!(
            bench.left().await,
            [(12, "landed".to_owned()), (16, "landed".to_owned()), (18, "failed".to_owned())]
        );

        bench.form(&[conflicting, behind]).await;
        let next: Vec<_> =
            bench.batch().await.entries.iter().map(|entry| *entry.pr_number).collect();
        assert_eq!(next, [15, 20]);
    }

    #[tokio::test]
    async fn a_batch_that_lands_keeps_the_reason_of_an_entry_that_left_it() {
        let bench = Bench::new().await;
        let first = bench.joined(1).await;
        let pushed = bench.joined(2).await;
        bench.form(&[first, pushed]).await;
        bench.combine(&[(first, "1"), (pushed, "2")]).await;
        let run = bench.run_at("2").await;
        bench.start(run).await;
        bench.finish(run, merge_queue::RunResult::Passed).await;
        assert!(bench.leave(pushed, database::types::merge_queue::LeaveReason::Changed).await);
        assert_eq!(bench.land(2).await, running(0));
        assert_eq!(bench.left().await, [(1, "landed".to_owned()), (2, "changed".to_owned())]);
        assert_eq!(bench.order().await, []);
    }

    #[tokio::test]
    #[should_panic = "has nothing to test"]
    async fn a_batch_that_passed_starts_no_other_run() {
        let bench = Bench::new().await;
        let entry = bench.joined(1).await;
        bench.form(&[entry]).await;
        bench.combine(&[(entry, "1")]).await;
        let run = bench.run_at("1").await;
        bench.start(run).await;
        bench.finish(run, merge_queue::RunResult::Passed).await;
        bench.start(run).await;
    }

    #[tokio::test]
    async fn three_batches_given_up_because_main_moved_pause_the_line() {
        let bench = Bench::new().await;
        let entry = bench.joined(1).await;
        let paused = merge_queue::LineState::Paused(merge_queue::PauseCause::MainKeptMoving);
        for expected in [running(1), running(2), paused] {
            bench.form(&[entry]).await;
            assert_eq!(bench.give_up(merge_queue::GiveUp::MainMoved).await, expected);
            assert_eq!(bench.find_batch().await, None);
            assert_eq!(bench.state().await, expected);
        }
        assert_eq!(bench.order().await, [(1, 1)]);
        for cause in [
            merge_queue::GiveUp::EntryLeft,
            merge_queue::GiveUp::NothingLands,
            merge_queue::GiveUp::MainIsRed,
            merge_queue::GiveUp::ClientTreeDiffers,
        ] {
            assert_eq!(bench.record(merge_queue::LineEvent::PersonResumed).await, running(0));
            bench.form(&[entry]).await;
            bench.give_up(cause).await;
        }
        let causes: Vec<String> = bench
            .client
            .query("SELECT give_up_cause::text FROM merge_queue_batches ORDER BY id", &[])
            .await
            .unwrap()
            .iter()
            .map(|row| row.get(0))
            .collect();
        assert_eq!(
            causes,
            [
                "main_moved",
                "main_moved",
                "main_moved",
                "entry_left",
                "nothing_lands",
                "main_is_red",
                "client_tree_differs",
            ]
        );
    }
}
