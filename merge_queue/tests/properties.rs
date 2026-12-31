const EXTRA_RUNS_MAX: [usize; merge_queue::BATCH_ENTRIES_MAX] = [0, 1, 2, 2];
const RUNS_PER_LEAVER_MAX: usize = 3;

type Checked<T> = Result<T, proptest::test_runner::TestCaseError>;

fn runner() -> proptest::test_runner::TestRunner {
    proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    })
}

const fn result_of(passed: bool) -> merge_queue::RunResult {
    if passed { merge_queue::RunResult::Passed } else { merge_queue::RunResult::Failed }
}

fn readiness_strategy() -> impl proptest::strategy::Strategy<Value = merge_queue::Readiness> {
    proptest::sample::select(vec![
        merge_queue::Readiness::NotReady,
        merge_queue::Readiness::Ready,
        merge_queue::Readiness::Ready,
        merge_queue::Readiness::ReadyOnTipOfMain,
    ])
}

fn health_strategy() -> impl proptest::strategy::Strategy<Value = merge_queue::MainHealth> {
    proptest::sample::select(vec![merge_queue::MainHealth::Green, merge_queue::MainHealth::Red])
}

fn line_strategy() -> impl proptest::strategy::Strategy<Value = Vec<merge_queue::Entry<usize>>> {
    use proptest::strategy::Strategy as _;
    proptest::collection::vec(readiness_strategy(), 0..=merge_queue::LINE_ENTRIES_MAX).prop_map(
        |line| {
            line.into_iter()
                .enumerate()
                .map(|(id, readiness)| merge_queue::Entry { id, readiness })
                .collect()
        },
    )
}

fn results_strategy() -> impl proptest::strategy::Strategy<Value = Vec<bool>> {
    use proptest::strategy::Strategy as _;
    let runs_max = merge_queue::LINE_ENTRIES_MAX * merge_queue::BATCH_RUNS_MAX;
    (0_u32..=100).prop_flat_map(move |percent| {
        proptest::collection::vec(
            (0_u32..100).prop_map(move |roll| roll < percent),
            runs_max..=runs_max,
        )
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attempt {
    First,
    Rerun,
    Search,
}

#[derive(Debug, Default)]
struct Drained {
    landed: Vec<usize>,
    left: Vec<usize>,
    runs: usize,
    reruns: usize,
    batches: usize,
}

fn drain_line(
    line: &mut Vec<merge_queue::Entry<usize>>,
    mut passes: impl FnMut(&[usize], Attempt) -> bool,
) -> Checked<Drained> {
    let mut drained = Drained::default();
    while let Some(next) = merge_queue::form_batch(
        merge_queue::LineState::STARTED,
        merge_queue::MainHealth::Green,
        line,
    ) {
        drained.batches += 1;
        let (landing, leaving) = match next {
            merge_queue::NextBatch::LandWithoutRun(id) => (vec![id], None),
            merge_queue::NextBatch::Test(batch) => test_batch(&batch, &mut drained, &mut passes)?,
        };
        proptest::prop_assert!(!landing.is_empty() || leaving.is_some());
        line.retain(|entry| !landing.contains(&entry.id) && leaving != Some(entry.id));
        if !landing.is_empty() {
            for entry in line.iter_mut() {
                if entry.readiness == merge_queue::Readiness::ReadyOnTipOfMain {
                    entry.readiness = merge_queue::Readiness::Ready;
                }
            }
        }
        drained.landed.extend(landing);
        drained.left.extend(leaving);
    }
    Ok(drained)
}

fn test_batch(
    batch: &merge_queue::Batch<usize>,
    drained: &mut Drained,
    passes: &mut impl FnMut(&[usize], Attempt) -> bool,
) -> Checked<(Vec<usize>, Option<usize>)> {
    let ids = batch.entries();
    let mut finished = Vec::new();
    let mut attempts = Vec::new();
    let end = loop {
        let (entries, attempt) = match batch.next_step(&finished, merge_queue::MainHealth::Green) {
            merge_queue::NextStep::Test { entries } if finished.is_empty() => {
                (entries, Attempt::First)
            },
            merge_queue::NextStep::Test { entries } => (entries, Attempt::Search),
            merge_queue::NextStep::RerunFailedJobs => (ids.len(), Attempt::Rerun),
            merge_queue::NextStep::End(end) => break end,
        };
        let commit = [&drained.landed, &ids[..entries]].concat();
        let result = result_of(passes(&commit, attempt));
        finished.push(merge_queue::FinishedRun { entries, result });
        attempts.push(attempt);
    };
    let count = |attempt| attempts.iter().filter(|ran| **ran == attempt).count();
    proptest::prop_assert_eq!(count(Attempt::First), 1);
    proptest::prop_assert!(count(Attempt::Rerun) <= 1);
    proptest::prop_assert!(count(Attempt::Search) <= EXTRA_RUNS_MAX[ids.len() - 1]);
    drained.runs += count(Attempt::First) + count(Attempt::Search);
    drained.reruns += count(Attempt::Rerun);
    match end {
        merge_queue::BatchEnd::AllLand => Ok((ids.to_vec(), None)),
        merge_queue::BatchEnd::OneLeaves { landing, leaving, staying } => {
            let landing = entries_of(landing);
            let parts = [landing.as_slice(), &[leaving], &staying].concat();
            proptest::prop_assert_eq!(parts, ids);
            Ok((landing, Some(leaving)))
        },
        merge_queue::BatchEnd::MainIsRed => {
            Err(proptest::test_runner::TestCaseError::fail("main is green"))
        },
    }
}

fn entries_of(batch: Option<merge_queue::Batch<usize>>) -> Vec<usize> {
    batch.map_or_default(|batch| batch.entries().to_vec())
}

#[test]
fn a_batch_is_the_first_ready_entries_in_the_order_of_the_line() {
    runner()
        .run(&(line_strategy(), health_strategy()), |(line, main)| {
            let ready: Vec<merge_queue::Entry<usize>> = line
                .iter()
                .copied()
                .filter(|entry| entry.readiness != merge_queue::Readiness::NotReady)
                .collect();
            match merge_queue::form_batch(merge_queue::LineState::STARTED, main, &line) {
                None => proptest::prop_assert!(ready.is_empty()),
                Some(merge_queue::NextBatch::LandWithoutRun(id)) => {
                    let readiness = merge_queue::Readiness::ReadyOnTipOfMain;
                    let first = merge_queue::Entry { id, readiness };
                    proptest::prop_assert_eq!(ready.first(), Some(&first));
                },
                Some(merge_queue::NextBatch::Test(batch)) => {
                    let entries_max = match main {
                        merge_queue::MainHealth::Green => 4,
                        merge_queue::MainHealth::Red => 1,
                    };
                    let size = batch.entries().len();
                    proptest::prop_assert_eq!(size, ready.len().min(entries_max));
                    proptest::prop_assert!((1..=4).contains(&size));
                    let first: Vec<usize> = ready.iter().take(size).map(|entry| entry.id).collect();
                    proptest::prop_assert_eq!(batch.entries(), first);
                    proptest::prop_assert_eq!(ready[0].readiness, merge_queue::Readiness::Ready);
                },
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn combining_keeps_the_order_and_puts_each_entry_in_one_place() {
    let merge = proptest::sample::select(vec![
        merge_queue::Merge::Clean,
        merge_queue::Merge::ConflictsWithMain,
        merge_queue::Merge::ConflictsWithEarlierEntry,
    ]);
    runner()
        .run(&proptest::collection::vec(merge, 1..=merge_queue::BATCH_ENTRIES_MAX), |merges| {
            let line: Vec<merge_queue::Entry<usize>> = (0..merges.len())
                .map(|id| merge_queue::Entry { id, readiness: merge_queue::Readiness::Ready })
                .collect();
            let Some(merge_queue::NextBatch::Test(batch)) = merge_queue::form_batch(
                merge_queue::LineState::STARTED,
                merge_queue::MainHealth::Green,
                &line,
            ) else {
                return Err(proptest::test_runner::TestCaseError::fail("no batch"));
            };
            let with = |kind| -> Vec<usize> {
                (0..merges.len()).filter(|&place| merges[place] == kind).collect()
            };
            let clean = with(merge_queue::Merge::Clean);
            let with_earlier = with(merge_queue::Merge::ConflictsWithEarlierEntry);
            let possible = with_earlier
                .first()
                .is_none_or(|place| clean.first().is_some_and(|earlier| earlier < place));
            match batch.combine(&merges) {
                Ok(combined) => {
                    proptest::prop_assert!(possible);
                    proptest::prop_assert_eq!(entries_of(combined.batch), clean);
                    proptest::prop_assert_eq!(
                        combined.leaving,
                        with(merge_queue::Merge::ConflictsWithMain)
                    );
                    proptest::prop_assert_eq!(combined.staying, with_earlier);
                },
                Err(error) => {
                    proptest::prop_assert!(!possible);
                    proptest::prop_assert_eq!(error, merge_queue::CombineError::NoEarlierEntry);
                },
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn a_whole_line_stays_under_the_limit_on_runs_whatever_the_runs_say() {
    runner()
        .run(&(line_strategy(), results_strategy()), |(mut line, results)| {
            let not_ready: Vec<merge_queue::Entry<usize>> = line
                .iter()
                .copied()
                .filter(|entry| entry.readiness == merge_queue::Readiness::NotReady)
                .collect();
            let ready = line.len() - not_ready.len();
            let mut results = results.into_iter();
            let drained = drain_line(&mut line, |_, _| results.next().unwrap())?;

            let landed = drained.landed.len();
            let left = drained.left.len();
            proptest::prop_assert_eq!(&line, &not_ready);
            proptest::prop_assert_eq!(landed + left, ready);
            proptest::prop_assert!(
                drained.runs <= RUNS_PER_LEAVER_MAX * left + landed.div_ceil(4),
                "{:?}",
                drained
            );
            proptest::prop_assert!(drained.reruns <= drained.batches);
            Ok(())
        })
        .unwrap();
}

#[test]
fn batches_land_what_one_at_a_time_would_land_although_first_runs_are_flaky() {
    let entry = (0_u8..10, 0_usize..=merge_queue::LINE_ENTRIES_MAX);
    let strategy =
        (proptest::collection::vec(entry, 0..=merge_queue::LINE_ENTRIES_MAX), results_strategy());

    runner()
        .run(&strategy, |(entries, steady)| {
            let passes = |commit: &[usize]| {
                commit.iter().all(|&id| {
                    let (broken, clashes_with) = entries[id];
                    broken != 0 && !commit.contains(&clashes_with)
                })
            };
            let mut landed = Vec::new();
            let mut left = Vec::new();
            for id in 0..entries.len() {
                landed.push(id);
                if !passes(&landed) {
                    left.extend(landed.pop());
                }
            }

            let mut line = (0..entries.len())
                .map(|id| merge_queue::Entry { id, readiness: merge_queue::Readiness::Ready })
                .collect();
            let mut steady = steady.into_iter();
            let drained = drain_line(&mut line, |commit, attempt| {
                passes(commit) && (attempt != Attempt::First || steady.next().unwrap())
            })?;
            proptest::prop_assert_eq!(drained.landed, landed);
            proptest::prop_assert_eq!(drained.left, left);
            Ok(())
        })
        .unwrap();
}

#[derive(Clone, Copy, Debug)]
enum Act {
    RunFinishes(bool),
    BatchMerges,
    MainMoves,
    MainTurns(merge_queue::MainHealth),
    EntryJoins,
    EntryChanges(usize),
    OwnRunPasses { place: usize, on_tip: bool },
    EntryGoesFirst(usize),
    ClientTreeDiffers,
    Line(merge_queue::LineEvent),
}

fn act_strategy() -> impl proptest::strategy::Strategy<Value = Act> {
    use proptest::strategy::Strategy as _;
    let place = || 0_usize..8;
    proptest::prop_oneof![
        24 => proptest::bool::weighted(0.6).prop_map(Act::RunFinishes),
        12 => proptest::strategy::Just(Act::BatchMerges),
        12 => (place(), proptest::bool::weighted(0.2))
            .prop_map(|(place, on_tip)| Act::OwnRunPasses { place, on_tip }),
        8 => proptest::strategy::Just(Act::EntryJoins),
        3 => proptest::strategy::Just(Act::MainMoves),
        3 => health_strategy().prop_map(Act::MainTurns),
        1 => place().prop_map(Act::EntryChanges),
        2 => place().prop_map(Act::EntryGoesFirst),
        1 => proptest::strategy::Just(Act::ClientTreeDiffers),
        4 => proptest::sample::select(vec![
            merge_queue::LineEvent::PersonResumed,
            merge_queue::LineEvent::PersonResumed,
            merge_queue::LineEvent::RulesComplete,
            merge_queue::LineEvent::RulesComplete,
            merge_queue::LineEvent::RuleMissing,
            merge_queue::LineEvent::LandedTreeDiffers,
            merge_queue::LineEvent::WorkFailed { tries: 3 },
        ])
        .prop_map(Act::Line),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Commit {
    OfEntry { id: usize, main: usize },
    OfBatch { ids: Vec<usize>, main: usize },
}

#[derive(Clone, Copy, Debug)]
struct Waiting {
    id: usize,
    own_run_on: Option<usize>,
}

#[derive(Debug)]
struct OpenBatch {
    batch: merge_queue::NextBatch<usize>,
    main: usize,
    finished: Vec<merge_queue::FinishedRun>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Landings {
    without_run: usize,
    whole: usize,
    part: usize,
}

#[derive(Debug)]
struct Project {
    line: Vec<Waiting>,
    joined: usize,
    main: usize,
    health: merge_queue::MainHealth,
    state: merge_queue::LineState,
    open: Option<OpenBatch>,
    passed: std::collections::BTreeSet<Commit>,
    landed: std::collections::BTreeSet<usize>,
    landings: Landings,
}

impl Project {
    fn new() -> Self {
        Self {
            line: Vec::new(),
            joined: 0,
            main: 1,
            health: merge_queue::MainHealth::Green,
            state: merge_queue::LineState::STARTED,
            open: None,
            passed: std::collections::BTreeSet::new(),
            landed: std::collections::BTreeSet::new(),
            landings: Landings::default(),
        }
    }

    fn join(&mut self) {
        if self.line.len() < merge_queue::LINE_ENTRIES_MAX {
            self.line.push(Waiting { id: self.joined, own_run_on: None });
            self.joined += 1;
        }
    }

    fn give_up(&mut self, reason: merge_queue::GiveUp) {
        if self.open.take().is_some() {
            self.state = self.state.after(merge_queue::LineEvent::BatchGivenUp(reason));
        }
    }

    fn act(&mut self, act: Act) -> Checked<()> {
        match act {
            Act::RunFinishes(passed) => self.finish_run(passed),
            Act::BatchMerges => self.merge()?,
            Act::MainMoves => {
                self.main += 1;
                self.give_up(merge_queue::GiveUp::MainMoved);
            },
            Act::MainTurns(health) => {
                self.health = health;
                if health == merge_queue::MainHealth::Green {
                    self.state = self.state.after(merge_queue::LineEvent::MainPassed);
                }
            },
            Act::EntryJoins => self.join(),
            Act::EntryChanges(place) => {
                if place < self.line.len() {
                    let id = self.line.remove(place).id;
                    self.join();
                    if self.open.as_ref().is_some_and(|open| ids_of(&open.batch).contains(&id)) {
                        self.give_up(merge_queue::GiveUp::EntryLeft);
                    }
                }
            },
            Act::OwnRunPasses { place, on_tip } => {
                if let Some(entry) = self.line.get_mut(place)
                    && entry.own_run_on.is_none()
                {
                    let main = if on_tip { self.main } else { self.main - 1 };
                    entry.own_run_on = Some(main);
                    self.passed.insert(Commit::OfEntry { id: entry.id, main });
                }
            },
            Act::EntryGoesFirst(place) => {
                if place < self.line.len() {
                    let entry = self.line.remove(place);
                    self.line.insert(0, entry);
                }
            },
            Act::ClientTreeDiffers => self.give_up(merge_queue::GiveUp::ClientTreeDiffers),
            Act::Line(event) => self.state = self.state.after(event),
        }
        self.form();
        Ok(())
    }

    fn form(&mut self) {
        if self.open.is_some() {
            return;
        }
        let entries: Vec<merge_queue::Entry<usize>> = self
            .line
            .iter()
            .map(|entry| merge_queue::Entry {
                id: entry.id,
                readiness: match entry.own_run_on {
                    None => merge_queue::Readiness::NotReady,
                    Some(main) if main == self.main => merge_queue::Readiness::ReadyOnTipOfMain,
                    Some(_) => merge_queue::Readiness::Ready,
                },
            })
            .collect();
        self.open = merge_queue::form_batch(self.state, self.health, &entries)
            .map(|batch| OpenBatch { batch, main: self.main, finished: Vec::new() });
    }

    fn finish_run(&mut self, passed: bool) {
        let Some(open) = &mut self.open else { return };
        let merge_queue::NextBatch::Test(batch) = &open.batch else { return };
        let entries = match batch.next_step(&open.finished, self.health) {
            merge_queue::NextStep::Test { entries } => entries,
            merge_queue::NextStep::RerunFailedJobs => batch.entries().len(),
            merge_queue::NextStep::End(_) => return,
        };
        open.finished.push(merge_queue::FinishedRun { entries, result: result_of(passed) });
        if passed {
            let ids = batch.entries()[..entries].to_vec();
            self.passed.insert(Commit::OfBatch { ids, main: open.main });
        }
    }

    fn merge(&mut self) -> Checked<()> {
        if let merge_queue::LineState::Paused(_) = self.state {
            return Ok(());
        }
        let Some(open) = &self.open else { return Ok(()) };
        let main = open.main;
        let (commit, landing, leaving) = match &open.batch {
            merge_queue::NextBatch::LandWithoutRun(id) => {
                self.landings.without_run += 1;
                (Commit::OfEntry { id: *id, main }, vec![*id], None)
            },
            merge_queue::NextBatch::Test(batch) => {
                match batch.next_step(&open.finished, self.health) {
                    merge_queue::NextStep::Test { .. } | merge_queue::NextStep::RerunFailedJobs => {
                        return Ok(());
                    },
                    merge_queue::NextStep::End(merge_queue::BatchEnd::MainIsRed) => {
                        self.give_up(merge_queue::GiveUp::MainIsRed);
                        return Ok(());
                    },
                    merge_queue::NextStep::End(merge_queue::BatchEnd::AllLand) => {
                        self.landings.whole += 1;
                        let ids = batch.entries().to_vec();
                        (Commit::OfBatch { ids: ids.clone(), main }, ids, None)
                    },
                    merge_queue::NextStep::End(merge_queue::BatchEnd::OneLeaves {
                        landing,
                        leaving,
                        ..
                    }) => {
                        let ids = entries_of(landing);
                        self.landings.part += usize::from(!ids.is_empty());
                        (Commit::OfBatch { ids: ids.clone(), main }, ids, Some(leaving))
                    },
                }
            },
        };
        self.line.retain(|entry| !landing.contains(&entry.id) && leaving != Some(entry.id));
        if landing.is_empty() {
            self.give_up(merge_queue::GiveUp::NothingLands);
            return Ok(());
        }
        proptest::prop_assert_eq!(main, self.main);
        proptest::prop_assert!(self.passed.contains(&commit), "{:?} {:?}", commit, self);
        for id in landing {
            proptest::prop_assert!(self.landed.insert(id));
        }
        self.main += 1;
        self.open = None;
        self.state = self.state.after(merge_queue::LineEvent::BatchLanded);
        Ok(())
    }
}

fn ids_of(batch: &merge_queue::NextBatch<usize>) -> &[usize] {
    match batch {
        merge_queue::NextBatch::LandWithoutRun(id) => std::slice::from_ref(id),
        merge_queue::NextBatch::Test(batch) => batch.entries(),
    }
}

#[test]
fn nothing_lands_without_a_passed_run_of_its_own_commit_on_this_main() {
    let landings = std::cell::Cell::new(Landings::default());
    runner()
        .run(&proptest::collection::vec(act_strategy(), 0..=400), |acts| {
            let mut project = Project::new();
            for act in acts {
                project.act(act)?;
            }
            let total = landings.get();
            landings.set(Landings {
                without_run: total.without_run + project.landings.without_run,
                whole: total.whole + project.landings.whole,
                part: total.part + project.landings.part,
            });
            Ok(())
        })
        .unwrap();
    let Landings { without_run, whole, part } = landings.get();
    assert!(without_run > 0 && whole > 0 && part > 0, "{:?}", landings.get());
}
