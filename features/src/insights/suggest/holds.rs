#[derive(Debug, Clone, PartialEq)]
pub struct FinishedJob {
    pub check_name: String,
    pub started_at: time::OffsetDateTime,
    pub finished_at: time::OffsetDateTime,
    pub cached: bool,
    pub passed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompletedRun {
    pub run_id: database::types::RunId,
    pub jobs: Vec<FinishedJob>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct HoldSummary {
    all_runs: u32,
    pub(super) runs: u32,
    pub(super) finished_last: u32,
    total_seconds: f64,
    pub(super) median_seconds: f64,
}

pub(super) type Checks<'a> = std::collections::BTreeSet<&'a str>;

impl FinishedJob {
    pub(super) fn seconds(&self) -> f64 {
        let seconds = (self.finished_at - self.started_at).as_seconds_f64().max(0.0);
        assert!(seconds.is_finite());
        seconds
    }
}

impl CompletedRun {
    pub(super) fn is_since(
        &self,
        checks: &Checks<'_>,
        since: Option<time::OffsetDateTime>,
    ) -> bool {
        since.is_none_or(|since| {
            self.jobs
                .iter()
                .any(|job| checks.contains(job.check_name.as_str()) && job.started_at >= since)
        })
    }

    pub(super) fn includes(&self, checks: &Checks<'_>) -> bool {
        self.jobs.iter().any(|job| checks.contains(job.check_name.as_str()))
    }

    pub(super) fn held_by(&self, checks: &Checks<'_>) -> f64 {
        let (own, others): (Vec<_>, Vec<_>) =
            self.jobs.iter().partition(|job| checks.contains(job.check_name.as_str()));
        let Some(last) = own.into_iter().max_by_key(|job| job.finished_at) else {
            return 0.0;
        };
        let released_at = others
            .into_iter()
            .map(|job| job.finished_at)
            .max()
            .map_or(last.started_at, |next| next.max(last.started_at));
        let seconds = (last.finished_at - released_at).as_seconds_f64().max(0.0);
        assert!(seconds.is_finite());
        seconds
    }
}

impl HoldSummary {
    pub(super) fn of(
        runs: &[CompletedRun],
        checks: &Checks<'_>,
        since: Option<time::OffsetDateTime>,
    ) -> Option<Self> {
        let all_runs = runs.iter().filter(|run| run.includes(checks)).count();
        let held: Vec<f64> = runs
            .iter()
            .filter(|run| run.includes(checks) && run.is_since(checks, since))
            .map(|run| run.held_by(checks))
            .collect();
        assert!(held.len() <= all_runs);
        if held.is_empty() {
            return None;
        }
        let last: Vec<f64> = held.iter().copied().filter(|seconds| *seconds > 0.0).collect();
        assert!(last.len() <= held.len());
        Some(Self {
            all_runs: u32::try_from(all_runs).unwrap_or(u32::MAX),
            runs: u32::try_from(held.len()).unwrap_or(u32::MAX),
            finished_last: u32::try_from(last.len()).unwrap_or(u32::MAX),
            total_seconds: last.iter().sum(),
            median_seconds: crate::performance::percentile(&last, 0.5).unwrap_or(0.0),
        })
    }

    pub(super) fn weekly_seconds(&self) -> f64 {
        assert!(self.runs > 0);
        self.total_seconds * f64::from(self.all_runs) / f64::from(self.runs)
    }

    pub(super) fn describe_estimate(&self, days: crate::insights::BaselineDays) -> String {
        let delay = crate::insights::wording::duration(self.total_seconds);
        let days = days.days();
        if self.runs == self.all_runs {
            return format!(
                "The estimate adds up the {delay} by which this check alone delayed the runs of \
                 the last {days} days."
            );
        }
        format!(
            "This check alone delayed the {} most recent runs by {delay}. The estimate projects \
             that to all {} runs of the last {days} days.",
            self.runs, self.all_runs
        )
    }

    pub(super) fn describe(&self, subject: &str) -> String {
        format!(
            "{subject} finished last in {} of {} runs, and kept a typical one open {} longer.",
            self.finished_last,
            self.runs,
            crate::insights::wording::duration(self.median_seconds)
        )
    }
}

fn finished_runs(
    jobs: &[database::queries::performance::PerformanceJob],
    since: time::OffsetDateTime,
) -> std::collections::BTreeMap<
    database::types::RunId,
    Vec<&database::queries::performance::PerformanceJob>,
> {
    let mut runs = std::collections::BTreeMap::<_, Vec<_>>::new();
    for job in jobs {
        if matches!(
            job.run_state,
            database::types::RunState::Succeeded | database::types::RunState::Failed
        ) {
            runs.entry(job.run_id).or_default().push(job);
        }
    }
    runs.retain(|_, jobs| jobs.iter().all(|job| job.created_at >= since));
    runs
}

fn ran_between(
    job: &database::queries::performance::PerformanceJob,
) -> Option<(time::OffsetDateTime, time::OffsetDateTime)> {
    if job.state == database::types::JobState::Cancelled {
        return None;
    }
    let (started_at, finished_at) = (job.started_at?, job.finished_at?);
    Some((started_at, finished_at.max(started_at)))
}

pub(super) fn completed_runs(
    jobs: &[database::queries::performance::PerformanceJob],
    since: time::OffsetDateTime,
) -> Vec<CompletedRun> {
    finished_runs(jobs, since)
        .into_iter()
        .map(|(run_id, jobs)| CompletedRun {
            run_id,
            jobs: jobs
                .into_iter()
                .filter_map(|job| {
                    let (started_at, finished_at) = ran_between(job)?;
                    Some(FinishedJob {
                        check_name: job.name.as_str().to_owned(),
                        started_at,
                        finished_at,
                        cached: crate::performance::is_cached(job),
                        passed: job.state == database::types::JobState::Succeeded,
                    })
                })
                .collect(),
        })
        .filter(|run| !run.jobs.is_empty())
        .collect()
}

pub(super) fn queue_delays(
    jobs: &[database::queries::performance::PerformanceJob],
    since: time::OffsetDateTime,
) -> Vec<crate::insights::suggest::shifts::Sample> {
    finished_runs(jobs, since)
        .values()
        .filter_map(|jobs| {
            let created_at = jobs.iter().map(|job| job.created_at).min()?;
            Some((created_at, queue_delay_seconds(jobs)?))
        })
        .collect()
}

struct ReplayedJob<'a> {
    job: &'a database::queries::performance::PerformanceJob,
    started_at: time::OffsetDateTime,
    finished_at: time::OffsetDateTime,
    delay: time::Duration,
}

fn queue_delay_seconds(jobs: &[&database::queries::performance::PerformanceJob]) -> Option<f64> {
    let mut ran: Vec<_> = jobs
        .iter()
        .filter_map(|job| ran_between(job).map(|(started, finished)| (started, finished, *job)))
        .collect();
    ran.sort_by_key(|(started, finished, job)| (*started, *finished, job.id));
    let mut replayed: Vec<ReplayedJob<'_>> = Vec::with_capacity(ran.len());
    for (started_at, finished_at, job) in ran {
        let mut ready_at = job.created_at;
        let mut ready_without_waits = job.created_at - creation_delay(&replayed, job);
        let mut knows_ready_time = *job.attempt == 1;
        for dependency in job.depends_on.as_slice() {
            let Some(done) = replayed.iter().find(|done| done.job.name == *dependency) else {
                knows_ready_time = false;
                continue;
            };
            ready_at = ready_at.max(done.finished_at);
            ready_without_waits = ready_without_waits.max(done.finished_at - done.delay);
        }
        let mut start_without_waits = ready_without_waits;
        if !knows_ready_time {
            start_without_waits += (started_at - ready_at).max(time::Duration::ZERO);
        }
        let delay = (started_at - start_without_waits).max(time::Duration::ZERO);
        replayed.push(ReplayedJob { job, started_at, finished_at, delay });
    }
    let finished_at = replayed.iter().map(|done| done.finished_at).max()?;
    let without_waits = replayed.iter().map(|done| done.finished_at - done.delay).max()?;
    assert!(without_waits <= finished_at);
    Some((finished_at - without_waits).as_seconds_f64())
}

fn creation_delay(
    replayed: &[ReplayedJob<'_>],
    job: &database::queries::performance::PerformanceJob,
) -> time::Duration {
    replayed
        .iter()
        .find(|done| {
            done.job.kind == database::types::JobKind::NixEval
                && done.started_at <= job.created_at
                && job.created_at <= done.finished_at
        })
        .map_or(time::Duration::ZERO, |eval| eval.delay)
}

#[cfg(test)]
mod tests {
    const SHA: &str = "1111111111111111111111111111111111111111";

    fn at(seconds: i64) -> time::OffsetDateTime {
        time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(seconds)
    }

    fn job(
        id: i64,
        name: &str,
        depends_on: &[&str],
        (created, started, finished): (i64, i64, i64),
    ) -> database::queries::performance::PerformanceJob {
        let name = database::types::JobName::try_from(name).unwrap();
        database::queries::performance::PerformanceJob {
            id: database::types::JobId::try_from(id).unwrap(),
            run_id: database::types::RunId::try_from(1).unwrap(),
            head_sha: SHA.parse().unwrap(),
            trigger_event: database::types::RunTriggerEvent::Push,
            base_sha: None,
            earlier_attempts: Vec::new(),
            run_state: database::types::RunState::Succeeded,
            kind: if name.as_str() == "nix-eval" {
                database::types::JobKind::NixEval
            } else {
                database::types::JobKind::NixBuild
            },
            output_existed: false,
            depends_on: database::types::ci::JobDependencies::parse(
                depends_on.iter().map(|dep| (*dep).to_owned()).collect(),
                &name,
            )
            .unwrap(),
            name,
            state: database::types::JobState::Succeeded,
            attempt: database::types::NonNegativeSmallint::try_from(1).unwrap(),
            worker_id: None,
            summary_markdown: None,
            failure_cause: None,
            created_at: at(created),
            started_at: Some(at(started)),
            finished_at: Some(at(finished)),
        }
    }

    fn delays(jobs: &[database::queries::performance::PerformanceJob]) -> Vec<f64> {
        super::queue_delays(jobs, at(0)).into_iter().map(|(_, seconds)| seconds).collect()
    }

    fn held(jobs: &[database::queries::performance::PerformanceJob], checks: &[&str]) -> f64 {
        let runs = super::completed_runs(jobs, at(0));
        assert_eq!(runs.len(), 1);
        runs[0].held_by(&checks.iter().copied().collect())
    }

    #[test]
    fn a_check_holds_the_run_only_past_the_next_finish_and_its_own_start() {
        let jobs = [
            job(1, "image", &[], (0, 10, 640)),
            job(2, "tests", &[], (0, 10, 600)),
            job(3, "lint", &[], (0, 10, 590)),
        ];
        assert_eq!(held(&jobs, &["image"]), 40.0);
        assert_eq!(held(&jobs, &["tests"]), 0.0);
        assert_eq!(held(&jobs, &["lint"]), 0.0);
        assert_eq!(held(&jobs, &["image", "tests"]), 50.0);
        assert_eq!(held(&jobs, &["image", "tests", "lint"]), 630.0);
        assert_eq!(held(&jobs, &["absent"]), 0.0);

        let queued_after_the_rest =
            [job(1, "image", &[], (0, 900, 930)), job(2, "tests", &[], (0, 10, 600))];
        assert_eq!(held(&queued_after_the_rest, &["image"]), 30.0);
        let tied = [job(1, "image", &[], (0, 0, 60)), job(2, "tests", &[], (0, 0, 60))];
        assert_eq!(held(&tied, &["image"]), 0.0);
    }

    #[test]
    fn unfinished_cancelled_and_older_runs_are_not_measured() {
        let mut running = job(1, "image", &[], (0, 10, 640));
        running.run_state = database::types::RunState::Running;
        let mut cancelled = running.clone();
        cancelled.run_state = database::types::RunState::Cancelled;
        for jobs in [[running], [cancelled], [job(1, "image", &[], (-5, 10, 640))]] {
            assert_eq!(super::completed_runs(&jobs, at(0)), Vec::new());
            assert_eq!(delays(&jobs), Vec::<f64>::new());
        }
    }

    #[test]
    fn simultaneous_waits_delay_the_run_once() {
        let jobs: Vec<_> = (1..=14)
            .map(|id| job(id, &format!("check-{id}"), &[], (0, 600, 600 + 10 * id)))
            .collect();
        assert_eq!(delays(&jobs), [600.0]);
    }

    #[test]
    fn a_wait_that_another_job_hides_does_not_delay_the_run() {
        let hidden = [job(1, "lint", &[], (0, 100, 110)), job(2, "tests", &[], (0, 0, 600))];
        assert_eq!(delays(&hidden), [0.0]);
        let partly = [job(1, "lint", &[], (0, 580, 620)), job(2, "tests", &[], (0, 0, 600))];
        assert_eq!(delays(&partly), [20.0]);
    }

    #[test]
    fn waits_add_up_along_the_path_that_finishes_last() {
        let chain = [
            job(1, "nix-eval", &[], (0, 60, 100)),
            job(2, "build", &[], (99, 219, 319)),
            job(3, "deploy", &["build"], (99, 349, 359)),
            job(4, "lint", &[], (99, 99, 109)),
        ];
        assert_eq!(delays(&chain), [60.0 + 120.0 + 30.0]);
    }

    #[test]
    fn retries_and_unknown_dependencies_add_no_queue_delay() {
        let mut retried = job(1, "build", &[], (0, 500, 600));
        retried.attempt = database::types::NonNegativeSmallint::try_from(2).unwrap();
        assert_eq!(delays(&[retried]), [0.0]);
        let orphan = job(1, "deploy", &["build"], (0, 500, 600));
        assert_eq!(delays(&[orphan]), [0.0]);
    }
}
