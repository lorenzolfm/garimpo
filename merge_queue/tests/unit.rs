const PASSED: merge_queue::RunResult = merge_queue::RunResult::Passed;
const FAILED: merge_queue::RunResult = merge_queue::RunResult::Failed;
const GREEN: merge_queue::MainHealth = merge_queue::MainHealth::Green;
const RED: merge_queue::MainHealth = merge_queue::MainHealth::Red;

const PAUSE_CAUSES: [merge_queue::PauseCause; 6] = [
    merge_queue::PauseCause::WorkFailed,
    merge_queue::PauseCause::ClientTreeDiffers,
    merge_queue::PauseCause::LandedTreeDiffers,
    merge_queue::PauseCause::MainKeptMoving,
    merge_queue::PauseCause::RuleMissing,
    merge_queue::PauseCause::MainIsRed,
];

const EVENTS_WITHOUT_A_PAUSE: [merge_queue::LineEvent; 8] = [
    merge_queue::LineEvent::BatchLanded,
    merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::MainMoved),
    merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::EntryLeft),
    merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::NothingLands),
    merge_queue::LineEvent::WorkFailed { tries: 2 },
    merge_queue::LineEvent::RulesComplete,
    merge_queue::LineEvent::MainPassed,
    merge_queue::LineEvent::PersonResumed,
];

fn pausing_event(cause: merge_queue::PauseCause) -> Option<merge_queue::LineEvent> {
    match cause {
        merge_queue::PauseCause::WorkFailed => {
            Some(merge_queue::LineEvent::WorkFailed { tries: 3 })
        },
        merge_queue::PauseCause::ClientTreeDiffers => {
            Some(merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::ClientTreeDiffers))
        },
        merge_queue::PauseCause::LandedTreeDiffers => {
            Some(merge_queue::LineEvent::LandedTreeDiffers)
        },
        merge_queue::PauseCause::MainKeptMoving => None,
        merge_queue::PauseCause::RuleMissing => Some(merge_queue::LineEvent::RuleMissing),
        merge_queue::PauseCause::MainIsRed => {
            Some(merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::MainIsRed))
        },
    }
}

fn line_of(readiness: &[merge_queue::Readiness]) -> Vec<merge_queue::Entry<u32>> {
    (1..).zip(readiness).map(|(id, &readiness)| merge_queue::Entry { id, readiness }).collect()
}

fn formed(
    main: merge_queue::MainHealth,
    readiness: &[merge_queue::Readiness],
) -> Option<merge_queue::NextBatch<u32>> {
    merge_queue::form_batch(merge_queue::LineState::STARTED, main, &line_of(readiness))
}

fn batch_of(size: usize) -> merge_queue::Batch<u32> {
    match formed(GREEN, &vec![merge_queue::Readiness::Ready; size]) {
        Some(merge_queue::NextBatch::Test(batch)) => batch,
        other => unreachable!("{size} ready entries form a batch: {other:?}"),
    }
}

fn finished(runs: &[(usize, merge_queue::RunResult)]) -> Vec<merge_queue::FinishedRun> {
    runs.iter().map(|&(entries, result)| merge_queue::FinishedRun { entries, result }).collect()
}

fn one_leaves(end: merge_queue::BatchEnd<u32>) -> (Vec<u32>, u32, Vec<u32>) {
    match end {
        merge_queue::BatchEnd::OneLeaves { landing, leaving, staying } => {
            let landing = landing.map_or_default(|batch| batch.entries().to_vec());
            (landing, leaving, staying)
        },
        other => unreachable!("one entry leaves: {other:?}"),
    }
}

fn after_all(events: &[merge_queue::LineEvent]) -> merge_queue::LineState {
    events.iter().fold(merge_queue::LineState::STARTED, |line, &event| line.after(event))
}

#[test]
fn a_batch_takes_the_first_four_ready_entries_and_passes_over_the_others() {
    let not_ready = merge_queue::Readiness::NotReady;
    let ready = merge_queue::Readiness::Ready;
    let on_tip = merge_queue::Readiness::ReadyOnTipOfMain;

    assert_eq!(formed(GREEN, &[]), None);
    assert_eq!(formed(GREEN, &[not_ready, not_ready]), None);
    let Some(merge_queue::NextBatch::Test(batch)) =
        formed(GREEN, &[not_ready, ready, not_ready, on_tip, ready, ready, ready])
    else {
        panic!("the ready entries form a batch");
    };
    assert_eq!(batch.entries(), [2, 4, 5, 6]);
}

#[test]
fn the_first_ready_entry_lands_without_a_run_if_its_own_was_on_the_tip_of_main() {
    let not_ready = merge_queue::Readiness::NotReady;
    let ready = merge_queue::Readiness::Ready;
    let on_tip = merge_queue::Readiness::ReadyOnTipOfMain;

    for main in [GREEN, RED] {
        assert_eq!(
            formed(main, &[not_ready, on_tip, ready]),
            Some(merge_queue::NextBatch::LandWithoutRun(2))
        );
    }
}

#[test]
fn a_batch_has_one_entry_while_main_is_red_and_a_paused_line_forms_none() {
    let ready = [merge_queue::Readiness::Ready; 5];
    let Some(merge_queue::NextBatch::Test(batch)) = formed(RED, &ready) else {
        panic!("a red main still gets a batch");
    };
    assert_eq!(batch.entries(), [1]);

    let on_tip = [merge_queue::Readiness::ReadyOnTipOfMain];
    for cause in PAUSE_CAUSES {
        let paused = merge_queue::LineState::Paused(cause);
        for main in [GREEN, RED] {
            assert_eq!(merge_queue::form_batch(paused, main, &line_of(&ready)), None);
            assert_eq!(merge_queue::form_batch(paused, main, &line_of(&on_tip)), None);
        }
    }
}

#[test]
fn a_batch_can_be_made_again_from_its_entries() {
    for size in 1..=merge_queue::BATCH_ENTRIES_MAX {
        let batch = batch_of(size);
        assert_eq!(merge_queue::Batch::new(batch.entries().to_vec()), Some(batch));
    }
    assert_eq!(merge_queue::Batch::<u32>::new(Vec::new()), None);
}

#[test]
#[should_panic(expected = "assertion")]
fn a_batch_of_five_is_refused() {
    drop(merge_queue::Batch::new(vec![1, 2, 3, 4, 5]));
}

#[test]
#[should_panic(expected = "assertion")]
fn a_batch_with_the_same_entry_twice_is_refused() {
    drop(merge_queue::Batch::new(vec![1, 2, 1]));
}

#[test]
fn an_entry_leaves_for_a_conflict_with_main_and_stays_for_one_with_an_earlier_entry() {
    let clean = merge_queue::Merge::Clean;
    let with_main = merge_queue::Merge::ConflictsWithMain;
    let with_earlier = merge_queue::Merge::ConflictsWithEarlierEntry;

    let combined = batch_of(4).combine(&[with_main, clean, with_earlier, clean]).unwrap();
    assert_eq!(combined.batch.unwrap().entries(), [2, 4]);
    assert_eq!(combined.leaving, [1]);
    assert_eq!(combined.staying, [3]);

    let combined = batch_of(2).combine(&[with_main, with_main]).unwrap();
    assert_eq!(combined.batch, None);
    assert_eq!(combined.leaving, [1, 2]);
    assert_eq!(combined.staying, Vec::<u32>::new());
}

#[test]
fn merges_that_cannot_have_happened_are_refused() {
    let clean = merge_queue::Merge::Clean;
    let with_main = merge_queue::Merge::ConflictsWithMain;
    let with_earlier = merge_queue::Merge::ConflictsWithEarlierEntry;

    for merges in [vec![], vec![clean], vec![clean; 3]] {
        let error = batch_of(2).combine(&merges).unwrap_err();
        assert_eq!(error, merge_queue::CombineError::WrongNumberOfMerges);
        assert_eq!(error.to_string(), "a batch needs one merge for each of its entries");
    }
    for merges in [[with_earlier, clean], [with_main, with_earlier]] {
        let error = batch_of(2).combine(&merges).unwrap_err();
        assert_eq!(error, merge_queue::CombineError::NoEarlierEntry);
        assert_eq!(
            error.to_string(),
            "an entry can't conflict with an earlier one when none before it merged"
        );
    }
}

#[test]
fn a_batch_lands_if_its_first_run_or_the_rerun_of_the_failed_jobs_passes() {
    for size in 1..=merge_queue::BATCH_ENTRIES_MAX {
        let batch = batch_of(size);
        for main in [GREEN, RED] {
            let step = |runs: &[_]| batch.next_step(&finished(runs), main);
            let all_land = merge_queue::NextStep::End(merge_queue::BatchEnd::AllLand);
            assert_eq!(step(&[]), merge_queue::NextStep::Test { entries: size });
            assert_eq!(step(&[(size, PASSED)]), all_land);
            assert_eq!(step(&[(size, FAILED)]), merge_queue::NextStep::RerunFailedJobs);
            assert_eq!(step(&[(size, FAILED), (size, PASSED)]), all_land);
        }
    }
}

#[test]
fn the_search_runs_and_ends_as_the_design_lists() {
    type Case = (usize, &'static [(usize, merge_queue::RunResult)], usize);
    const CASES: [Case; 10] = [
        (1, &[], 1),
        (2, &[(1, FAILED)], 1),
        (2, &[(1, PASSED)], 2),
        (3, &[(2, FAILED), (1, FAILED)], 1),
        (3, &[(2, FAILED), (1, PASSED)], 2),
        (3, &[(2, PASSED)], 3),
        (4, &[(2, FAILED), (1, FAILED)], 1),
        (4, &[(2, FAILED), (1, PASSED)], 2),
        (4, &[(2, PASSED), (3, FAILED)], 3),
        (4, &[(2, PASSED), (3, PASSED)], 4),
    ];

    for (size, search, first_bad) in CASES {
        let batch = batch_of(size);
        let mut runs = finished(&[(size, FAILED), (size, FAILED)]);
        for run in finished(search) {
            let expected = merge_queue::NextStep::Test { entries: run.entries };
            assert_eq!(batch.next_step(&runs, GREEN), expected, "{size} {search:?}");
            runs.push(run);
        }
        let merge_queue::NextStep::End(end) = batch.next_step(&runs, GREEN) else {
            panic!("the search of {size} ends after {search:?}");
        };
        let ids = batch.entries();
        let expected =
            (ids[..first_bad - 1].to_vec(), ids[first_bad - 1], ids[first_bad..].to_vec());
        assert_eq!(one_leaves(end), expected, "{size} {search:?}");
    }
}

#[test]
fn a_red_main_takes_the_blame_from_the_first_entry_only() {
    let main_is_red = merge_queue::NextStep::End(merge_queue::BatchEnd::MainIsRed);
    let alone = finished(&[(1, FAILED), (1, FAILED)]);
    assert_eq!(batch_of(1).next_step(&alone, RED), main_is_red);

    let first_bad = finished(&[(4, FAILED), (4, FAILED), (2, FAILED), (1, FAILED)]);
    assert_eq!(batch_of(4).next_step(&first_bad, RED), main_is_red);

    let second_bad = finished(&[(4, FAILED), (4, FAILED), (2, FAILED), (1, PASSED)]);
    let merge_queue::NextStep::End(end) = batch_of(4).next_step(&second_bad, RED) else {
        panic!("the search ends");
    };
    assert_eq!(one_leaves(end), (vec![1], 2, vec![3, 4]));
}

#[test]
#[should_panic(expected = "assertion")]
fn a_run_of_a_commit_that_the_search_did_not_ask_for_is_refused() {
    let runs = finished(&[(4, FAILED), (4, FAILED), (3, PASSED)]);
    drop(batch_of(4).next_step(&runs, GREEN));
}

#[test]
#[should_panic(expected = "assertion")]
fn a_run_after_the_batch_passed_is_refused() {
    let runs = finished(&[(2, PASSED), (2, FAILED)]);
    drop(batch_of(2).next_step(&runs, GREEN));
}

#[test]
fn the_line_pauses_when_main_moved_under_three_batches_in_a_row() {
    let moved = merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::MainMoved);
    let paused = merge_queue::LineState::Paused(merge_queue::PauseCause::MainKeptMoving);

    assert_eq!(after_all(&[moved, moved, moved]), paused);
    for (between, starts_again) in [
        (merge_queue::LineEvent::BatchLanded, true),
        (merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::EntryLeft), true),
        (merge_queue::LineEvent::BatchGivenUp(merge_queue::GiveUp::NothingLands), true),
        (merge_queue::LineEvent::WorkFailed { tries: 2 }, false),
        (merge_queue::LineEvent::RulesComplete, false),
        (merge_queue::LineEvent::MainPassed, false),
        (merge_queue::LineEvent::PersonResumed, false),
    ] {
        let line = after_all(&[moved, moved, between]);
        let count = if starts_again { 0 } else { 2 };
        let main_moves_in_a_row = merge_queue::MainMoves::new(count).unwrap();
        let running = merge_queue::LineState::Running { main_moves_in_a_row };
        assert_eq!(line, running, "{between:?}");
        assert_eq!(line.after(moved) == paused, !starts_again, "{between:?}");
    }

    let resumed = paused.after(merge_queue::LineEvent::PersonResumed);
    assert_eq!(resumed, merge_queue::LineState::STARTED);
}

#[test]
fn a_running_line_cannot_have_the_moves_that_pause_it() {
    for count in 0..3 {
        assert_eq!(merge_queue::MainMoves::new(count).unwrap().count(), count);
    }
    for count in [3, 4, u32::MAX] {
        assert_eq!(merge_queue::MainMoves::new(count), None);
    }
}

#[test]
#[should_panic(expected = "assertion")]
fn work_that_failed_without_a_try_is_refused() {
    after_all(&[merge_queue::LineEvent::WorkFailed { tries: 0 }]);
}

#[test]
fn each_other_cause_pauses_the_line_at_once() {
    for cause in PAUSE_CAUSES {
        if let Some(event) = pausing_event(cause) {
            assert_eq!(after_all(&[event]), merge_queue::LineState::Paused(cause));
        }
    }
    let tries = |tries| after_all(&[merge_queue::LineEvent::WorkFailed { tries }]);
    assert_eq!(tries(2), merge_queue::LineState::STARTED);
    assert_eq!(tries(4), merge_queue::LineState::Paused(merge_queue::PauseCause::WorkFailed));
}

#[test]
fn a_pause_ends_only_as_the_design_lists() {
    for cause in PAUSE_CAUSES {
        let paused = merge_queue::LineState::Paused(cause);
        for event in EVENTS_WITHOUT_A_PAUSE {
            let ends = match event {
                merge_queue::LineEvent::PersonResumed => {
                    cause != merge_queue::PauseCause::RuleMissing
                },
                merge_queue::LineEvent::RulesComplete => {
                    cause == merge_queue::PauseCause::RuleMissing
                },
                merge_queue::LineEvent::MainPassed => cause == merge_queue::PauseCause::MainIsRed,
                _ => false,
            };
            let expected = if ends { merge_queue::LineState::STARTED } else { paused };
            assert_eq!(paused.after(event), expected, "{cause:?} {event:?}");
        }
    }
}

#[test]
fn a_cause_that_needs_a_person_replaces_only_one_that_does_not() {
    let ends_alone = |cause| {
        matches!(cause, merge_queue::PauseCause::RuleMissing | merge_queue::PauseCause::MainIsRed)
    };
    for cause in PAUSE_CAUSES {
        for new in PAUSE_CAUSES {
            let Some(event) = pausing_event(new) else { continue };
            let expected = if ends_alone(cause) && !ends_alone(new) { new } else { cause };
            assert_eq!(
                merge_queue::LineState::Paused(cause).after(event),
                merge_queue::LineState::Paused(expected),
                "{cause:?} {new:?}"
            );
        }
    }
}
