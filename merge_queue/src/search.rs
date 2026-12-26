pub const BATCH_RUNS_MAX: usize = 4;
const WHOLE_BATCH_RUNS_MAX: usize = 2;

const _: () = assert!(BATCH_RUNS_MAX > WHOLE_BATCH_RUNS_MAX);
const _: () = assert!(
    1 << (BATCH_RUNS_MAX - WHOLE_BATCH_RUNS_MAX)
        == crate::batch::BATCH_ENTRIES_MAX.next_power_of_two()
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunResult {
    Passed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FinishedRun {
    pub entries: usize,
    pub result: RunResult,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextStep<Id> {
    Test { entries: usize },
    RerunFailedJobs,
    End(BatchEnd<Id>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchEnd<Id> {
    AllLand,
    OneLeaves { landing: Option<crate::batch::Batch<Id>>, leaving: Id, staying: Vec<Id> },
    MainIsRed,
}

impl<Id: Copy + Eq> crate::batch::Batch<Id> {
    #[must_use]
    pub fn next_step(
        &self,
        finished: &[FinishedRun],
        main: crate::batch::MainHealth,
    ) -> NextStep<Id> {
        assert!(finished.len() <= BATCH_RUNS_MAX);
        let size = self.entries().len();

        for (index, run) in finished.iter().take(WHOLE_BATCH_RUNS_MAX).enumerate() {
            assert_eq!(run.entries, size);
            if run.result == RunResult::Passed {
                assert_eq!(finished.len(), index + 1);
                return NextStep::End(BatchEnd::AllLand);
            }
        }
        let searched = match finished {
            [] => return NextStep::Test { entries: size },
            [_] => return NextStep::RerunFailedJobs,
            [_, _, searched @ ..] => searched,
        };

        let mut passed = 0;
        let mut failed = size;
        for run in searched {
            assert_eq!(Some(run.entries), commit_to_search(passed, failed));
            match run.result {
                RunResult::Passed => passed = run.entries,
                RunResult::Failed => failed = run.entries,
            }
        }
        match commit_to_search(passed, failed) {
            Some(entries) => NextStep::Test { entries },
            None => NextStep::End(self.end_after(passed, main)),
        }
    }

    fn end_after(&self, passed: usize, main: crate::batch::MainHealth) -> BatchEnd<Id> {
        if passed == 0 && main == crate::batch::MainHealth::Red {
            return BatchEnd::MainIsRed;
        }
        let (landing, others) = self.entries().split_at(passed);
        let [leaving, staying @ ..] = others else {
            unreachable!("the search ends at a failed commit, which has one entry more");
        };
        BatchEnd::OneLeaves {
            landing: Self::new(landing.to_vec()),
            leaving: *leaving,
            staying: staying.to_vec(),
        }
    }
}

fn commit_to_search(passed: usize, failed: usize) -> Option<usize> {
    assert!(passed < failed);
    let middle = (passed + failed).div_ceil(2);
    assert!(passed < middle);
    (middle < failed).then_some(middle)
}
