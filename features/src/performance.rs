pub const WINDOW_DAYS_DEFAULT: u16 = 30;
pub const WINDOW_DAYS_MAX: u16 = 90;
const DAY_KEYS_MAX: u16 = WINDOW_DAYS_MAX + 2;

const _: () = assert!(WINDOW_DAYS_DEFAULT >= 1);
const _: () = assert!(WINDOW_DAYS_DEFAULT <= WINDOW_DAYS_MAX);
const _: () = assert!(DAY_KEYS_MAX > WINDOW_DAYS_MAX);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowDaysError;

impl std::fmt::Display for WindowDaysError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "window_days must be in 1..={WINDOW_DAYS_MAX}")
    }
}

impl std::error::Error for WindowDaysError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerformanceWindowDays(u16);

impl PerformanceWindowDays {
    pub const DEFAULT: Self = Self(WINDOW_DAYS_DEFAULT);

    pub fn try_new(days: u16) -> Result<Self, WindowDaysError> {
        if !(1..=WINDOW_DAYS_MAX).contains(&days) {
            return Err(WindowDaysError);
        }
        Ok(Self(days))
    }

    #[must_use]
    pub const fn days(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetMeasurement {
    Measured {
        value: database::types::insights::MetricValue,
        sample_count: database::types::NonNegativeInteger,
    },
    NoSamples,
}

const NO_WORK_SECONDS_MAX: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobOutcomeClass {
    Succeeded,
    Cancelled,
    Pending,
    InfrastructureFailure(database::types::FailureCause),
    CodeFailure,
}

fn class_of(job: &database::queries::performance::PerformanceJob) -> JobOutcomeClass {
    classify_job_outcome(job.state, job.failure_cause, job.summary_markdown.as_deref())
}

#[must_use]
pub fn classify_job_outcome(
    state: database::types::JobState,
    cause: Option<database::types::FailureCause>,
    summary_markdown: Option<&str>,
) -> JobOutcomeClass {
    match state {
        database::types::JobState::Succeeded => JobOutcomeClass::Succeeded,
        database::types::JobState::Cancelled => JobOutcomeClass::Cancelled,
        database::types::JobState::Queued
        | database::types::JobState::Leased
        | database::types::JobState::Running
        | database::types::JobState::Stopping => JobOutcomeClass::Pending,
        database::types::JobState::WorkerLost | database::types::JobState::Preempted => {
            JobOutcomeClass::InfrastructureFailure(
                cause.unwrap_or(database::types::FailureCause::Infrastructure),
            )
        },
        database::types::JobState::TimedOut => {
            JobOutcomeClass::InfrastructureFailure(database::types::FailureCause::Timeout)
        },
        database::types::JobState::Crashed | database::types::JobState::Incomplete => {
            JobOutcomeClass::CodeFailure
        },
        database::types::JobState::Failed => {
            match cause.unwrap_or_else(|| crate::failures::read(summary_markdown, b"").cause) {
                cause @ (database::types::FailureCause::Infrastructure
                | database::types::FailureCause::Network
                | database::types::FailureCause::Deploy
                | database::types::FailureCause::Timeout) => {
                    JobOutcomeClass::InfrastructureFailure(cause)
                },
                database::types::FailureCause::Code
                | database::types::FailureCause::Dependency
                | database::types::FailureCause::Unknown => JobOutcomeClass::CodeFailure,
            }
        },
    }
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "bounded non-negative floor index verified against slice length"
)]
fn bounded_floor_index(value: f64, max_index: usize) -> usize {
    assert!(value.is_finite());
    assert!(value >= 0.0);
    let floored = value.floor() as usize;
    let index = floored.min(max_index);
    assert!(index <= max_index);
    index
}

#[must_use]
pub fn percentile(samples: &[f64], p: f64) -> Option<f64> {
    assert!(p.is_finite());
    assert!(p >= 0.0);
    assert!(p <= 1.0);
    let mut finite: Vec<f64> = samples.iter().copied().filter(|val| val.is_finite()).collect();
    if finite.is_empty() {
        return None;
    }
    finite.sort_by(f64::total_cmp);
    if finite.len() == 1 {
        return Some(finite[0]);
    }
    let last_idx = finite.len() - 1;
    let last_u32 = u32::try_from(last_idx)
        .unwrap_or_else(|_| unreachable!("sample count bounded below u32::MAX"));
    let pos = p * f64::from(last_u32);
    let lo = bounded_floor_index(pos, last_idx);
    let hi = (lo + 1).min(last_idx);
    let lo_u32 =
        u32::try_from(lo).unwrap_or_else(|_| unreachable!("lo bounded by last_idx <= u32::MAX"));
    let frac = (pos - f64::from(lo_u32)).clamp(0.0, 1.0);
    let result = finite[lo] * (1.0 - frac) + finite[hi] * frac;
    assert!(result.is_finite());
    assert!(result >= finite[0]);
    assert!(result <= finite[last_idx]);
    Some(result)
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyDurationPoint {
    pub date: time::Date,
    pub sample_count: u32,
    pub p50_seconds: Option<f64>,
    pub p95_seconds: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CheckDurationSeries {
    pub check_name: String,
    pub kind: database::types::JobKind,
    pub sample_count: u32,
    pub p50_seconds: Option<f64>,
    pub p95_seconds: Option<f64>,
    pub cached_count: u32,
    pub uncached_p50_seconds: Option<f64>,
    pub infra_failures: u32,
    pub code_failures: u32,
    pub evaluated_commits: u32,
    pub flaky_commits: u32,
    pub daily: Vec<DailyDurationPoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunSender {
    Person,
    Bot,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyRunTimePoint {
    pub date: time::Date,
    pub sample_count: u32,
    pub result_p50_seconds: Option<f64>,
    pub result_p95_seconds: Option<f64>,
    pub waiting_p50_seconds: Option<f64>,
    pub running_p50_seconds: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunTimeSeries {
    pub sender: RunSender,
    pub daily: Vec<DailyRunTimePoint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyFailurePoint {
    pub date: time::Date,
    pub total_jobs: u32,
    pub succeeded_jobs: u32,
    pub infra_failures: u32,
    pub code_failures: u32,
    pub infra_failure_rate: f64,
    pub code_failure_rate: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyFlakyPoint {
    pub date: time::Date,
    pub evaluated_pairs: u32,
    pub flaky_pairs: u32,
    pub flaky_rate: f64,
}

const SETTLED_LUCK_MAX: f64 = 0.05;

#[derive(Debug, Clone, PartialEq)]
pub struct FlakyCheckSummary {
    pub check_name: String,
    pub evaluated_commits: u32,
    pub flaky_commits: u32,
    pub flaky_rate: f64,
    pub commits_until_flake: u32,
    pub passes_since_flake: u32,
}

impl FlakyCheckSummary {
    #[must_use]
    pub fn has_settled(&self) -> bool {
        if self.flaky_commits == 0 || self.passes_since_flake == 0 {
            return false;
        }
        assert!(self.flaky_commits <= self.commits_until_flake);
        let stable = f64::from(self.commits_until_flake - self.flaky_commits) + 1.0;
        let flaky = f64::from(self.flaky_commits) + 1.0;
        let streak_by_luck: f64 = (0..self.passes_since_flake)
            .map(|pass| stable + f64::from(pass))
            .map(|passes| passes / (passes + flaky))
            .product();
        assert!((0.0..=1.0).contains(&streak_by_luck));
        streak_by_luck < SETTLED_LUCK_MAX
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlakyAnalysis {
    pub by_check: Vec<FlakyCheckSummary>,
    pub daily: Vec<DailyFlakyPoint>,
    pub total_evaluated_pairs: u32,
    pub total_flaky_pairs: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DailyWorkerUtilisation {
    pub date: time::Date,
    pub busy_seconds: f64,
    pub capacity_seconds: f64,
    pub utilisation: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkerUtilisationSeries {
    pub worker_id: database::types::WorkerId,
    pub worker_name: String,
    pub status: database::types::WorkerStatus,
    pub max_concurrency: u32,
    pub total_busy_seconds: f64,
    pub overall_utilisation: f64,
    pub daily: Vec<DailyWorkerUtilisation>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PerformanceSummary {
    pub total_runs: u32,
    pub run_p50_seconds: Option<f64>,
    pub run_p95_seconds: Option<f64>,
    pub queue_wait_p50_seconds: Option<f64>,
    pub queue_wait_p95_seconds: Option<f64>,
    pub total_terminal_jobs: u32,
    pub infra_failures: u32,
    pub code_failures: u32,
    pub infra_failure_rate: f64,
    pub code_failure_rate: f64,
    pub flaky_pairs: u32,
    pub evaluated_pairs: u32,
    pub flaky_rate: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectPerformance {
    pub project: database::queries::ci_projects::Project,
    pub window_start: time::OffsetDateTime,
    pub window_end: time::OffsetDateTime,
    pub summary: PerformanceSummary,
    pub run_duration_daily: Vec<DailyDurationPoint>,
    pub push_to_result: Vec<RunTimeSeries>,
    pub check_duration_series: Vec<CheckDurationSeries>,
    pub queue_wait_daily: Vec<DailyDurationPoint>,
    pub worker_utilisation: Vec<WorkerUtilisationSeries>,
    pub failure_rate_daily: Vec<DailyFailurePoint>,
    pub flaky_rate_daily: Vec<DailyFlakyPoint>,
    pub flaky_checks: Vec<FlakyCheckSummary>,
    pub insights: Vec<database::queries::insights::Insight>,
}

#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum GetProjectPerformanceOutcome {
    Found(Box<ProjectPerformance>),
    ProjectNotFound,
}

fn u32_count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

fn ratio(numerator: u32, denominator: u32) -> f64 {
    if denominator == 0 {
        return 0.0;
    }
    assert!(numerator <= denominator);
    let value = (f64::from(numerator) / f64::from(denominator)).clamp(0.0, 1.0);
    assert!(value.is_finite());
    assert!(value >= 0.0);
    assert!(value <= 1.0);
    value
}

fn non_negative_seconds(start: time::OffsetDateTime, end: time::OffsetDateTime) -> f64 {
    let raw = (end - start).as_seconds_f64();
    if raw.is_finite() && raw > 0.0 { raw } else { 0.0 }
}

pub(crate) fn is_cached(job: &database::queries::performance::PerformanceJob) -> bool {
    if job.state == database::types::JobState::Succeeded && job.worker_id.is_none() {
        return true;
    }
    let (Some(started_at), Some(finished_at)) = (job.started_at, job.finished_at) else {
        return false;
    };
    job.kind == database::types::JobKind::NixBuild
        && job.state == database::types::JobState::Succeeded
        && (job.output_existed
            || non_negative_seconds(started_at, finished_at) < NO_WORK_SECONDS_MAX)
}

fn build_day_keys(start: time::OffsetDateTime, end: time::OffsetDateTime) -> Vec<time::Date> {
    assert!(end >= start);
    let first = start.date();
    let last = end.date();
    let mut days = Vec::new();
    let mut current = first;
    for _ in 0..DAY_KEYS_MAX {
        days.push(current);
        if current == last {
            break;
        }
        let Some(next) = current.next_day() else {
            break;
        };
        current = next;
    }
    assert_eq!(days.first().copied(), Some(first));
    assert!(days.len() <= usize::from(DAY_KEYS_MAX));
    assert_eq!(days.last().copied(), Some(last));
    days
}

fn day_bounds_utc(date: time::Date) -> (time::OffsetDateTime, time::OffsetDateTime) {
    let start = date.with_hms(0, 0, 0).unwrap_or_else(|_| unreachable!("00:00:00 is valid"));
    let start_utc = start.assume_utc();
    let end_utc = start_utc + time::Duration::days(1);
    (start_utc, end_utc)
}

fn interval_overlap_seconds(
    a_start: time::OffsetDateTime,
    a_end: time::OffsetDateTime,
    b_start: time::OffsetDateTime,
    b_end: time::OffsetDateTime,
) -> f64 {
    let start = a_start.max(b_start);
    let end = a_end.min(b_end);
    if end <= start {
        return 0.0;
    }
    non_negative_seconds(start, end)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct ComparableJobs<'a> {
    check_name: &'a str,
    head_sha: &'a str,
    trigger_event: database::types::RunTriggerEvent,
    base_sha: Option<&'a str>,
}

struct DatedOutcome {
    class: JobOutcomeClass,
    at: time::OffsetDateTime,
    job_id: database::types::JobId,
}

fn attempt_outcomes(
    job: &database::queries::performance::PerformanceJob,
) -> impl Iterator<Item = DatedOutcome> {
    let latest = DatedOutcome {
        class: class_of(job),
        at: job.finished_at.unwrap_or(job.created_at),
        job_id: job.id,
    };
    job.earlier_attempts
        .iter()
        .map(|attempt| DatedOutcome {
            class: classify_job_outcome(attempt.state, None, attempt.summary_markdown.as_deref()),
            at: attempt.finished_at,
            job_id: job.id,
        })
        .chain(std::iter::once(latest))
}

fn first_pass_after_code_failure(mut outcomes: Vec<DatedOutcome>) -> Option<time::OffsetDateTime> {
    outcomes.sort_by_key(|outcome| (outcome.at, outcome.job_id));
    outcomes
        .iter()
        .skip_while(|outcome| outcome.class != JobOutcomeClass::CodeFailure)
        .find(|outcome| outcome.class == JobOutcomeClass::Succeeded)
        .map(|outcome| outcome.at)
}

#[must_use]
pub fn analyze_flaky_checks(
    jobs: &[database::queries::performance::PerformanceJob],
    day_keys: &[time::Date],
) -> FlakyAnalysis {
    let mut comparable: std::collections::BTreeMap<ComparableJobs<'_>, Vec<DatedOutcome>> =
        std::collections::BTreeMap::new();
    let mut evaluated_on_day: std::collections::BTreeMap<
        time::Date,
        std::collections::BTreeSet<(&str, &str)>,
    > = std::collections::BTreeMap::new();

    let mut ran_since: std::collections::BTreeMap<(&str, &str), time::OffsetDateTime> =
        std::collections::BTreeMap::new();
    let mut passed_commits: std::collections::BTreeSet<(&str, &str)> =
        std::collections::BTreeSet::new();

    for job in jobs {
        let cached = is_cached(job);
        for outcome in attempt_outcomes(job) {
            if matches!(outcome.class, JobOutcomeClass::Pending | JobOutcomeClass::Cancelled) {
                continue;
            }
            let passed = outcome.class == JobOutcomeClass::Succeeded;
            if passed && !cached {
                passed_commits.insert((job.name.as_str(), job.head_sha.as_str()));
            }
            if outcome.class == JobOutcomeClass::CodeFailure || (passed && !cached) {
                ran_since
                    .entry((job.name.as_str(), job.head_sha.as_str()))
                    .and_modify(|since| *since = outcome.at.min(*since))
                    .or_insert(outcome.at);
            }
            evaluated_on_day
                .entry(outcome.at.date())
                .or_default()
                .insert((job.name.as_str(), job.head_sha.as_str()));
            comparable
                .entry(ComparableJobs {
                    check_name: job.name.as_str(),
                    head_sha: job.head_sha.as_str(),
                    trigger_event: job.trigger_event,
                    base_sha: job.base_sha.as_ref().map(database::types::Commit::as_str),
                })
                .or_default()
                .push(outcome);
        }
    }

    let mut flaky_since: std::collections::BTreeMap<(&str, &str), Option<time::OffsetDateTime>> =
        std::collections::BTreeMap::new();
    for (key, outcomes) in comparable {
        let passed_at = first_pass_after_code_failure(outcomes);
        flaky_since
            .entry((key.check_name, key.head_sha))
            .and_modify(|since| *since = since.iter().copied().chain(passed_at).min())
            .or_insert(passed_at);
    }

    let mut last_flake: std::collections::BTreeMap<&str, time::OffsetDateTime> =
        std::collections::BTreeMap::new();
    for ((check_name, _), since) in &flaky_since {
        if let Some(since) = since {
            last_flake
                .entry(check_name)
                .and_modify(|last| *last = (*last).max(*since))
                .or_insert(*since);
        }
    }
    let mut until_and_since_flake: std::collections::BTreeMap<&str, (u32, u32)> =
        std::collections::BTreeMap::new();
    for ((check_name, head_sha), ran_at) in &ran_since {
        let Some(last) = last_flake.get(check_name) else {
            continue;
        };
        let (until, since) = until_and_since_flake.entry(check_name).or_insert((0, 0));
        if ran_at <= last {
            *until = until.saturating_add(1);
        } else if passed_commits.contains(&(*check_name, *head_sha)) {
            *since = since.saturating_add(1);
        }
    }

    let mut flaky_on_day: std::collections::BTreeMap<time::Date, u32> =
        std::collections::BTreeMap::new();
    let mut per_check_evaluated: std::collections::BTreeMap<&str, u32> =
        std::collections::BTreeMap::new();
    let mut per_check_flaky: std::collections::BTreeMap<&str, u32> =
        std::collections::BTreeMap::new();
    let total_evaluated_pairs = u32_count(flaky_since.len());
    let mut total_flaky_pairs: u32 = 0;
    for ((check_name, _), since) in flaky_since {
        let evaluated_entry = per_check_evaluated.entry(check_name).or_insert(0);
        *evaluated_entry = evaluated_entry.saturating_add(1);
        if let Some(since) = since {
            total_flaky_pairs = total_flaky_pairs.saturating_add(1);
            let flaky_entry = per_check_flaky.entry(check_name).or_insert(0);
            *flaky_entry = flaky_entry.saturating_add(1);
            let day_entry = flaky_on_day.entry(since.date()).or_insert(0);
            *day_entry = day_entry.saturating_add(1);
        }
    }

    let mut by_check: Vec<FlakyCheckSummary> = per_check_evaluated
        .into_iter()
        .map(|(check_name, evaluated_commits)| {
            let flaky_commits = per_check_flaky.get(check_name).copied().unwrap_or(0);
            let (commits_until_flake, passes_since_flake) =
                until_and_since_flake.get(check_name).copied().unwrap_or((0, 0));
            assert!(flaky_commits <= commits_until_flake);
            FlakyCheckSummary {
                check_name: check_name.to_owned(),
                evaluated_commits,
                flaky_commits,
                flaky_rate: ratio(flaky_commits, evaluated_commits),
                commits_until_flake,
                passes_since_flake,
            }
        })
        .collect();
    by_check.sort_by(|left, right| {
        right
            .flaky_commits
            .cmp(&left.flaky_commits)
            .then_with(|| right.flaky_rate.total_cmp(&left.flaky_rate))
            .then_with(|| left.check_name.cmp(&right.check_name))
    });

    let daily: Vec<DailyFlakyPoint> = day_keys
        .iter()
        .map(|&date| {
            let evaluated = evaluated_on_day.get(&date).map_or(0, |set| u32_count(set.len()));
            let flaky = flaky_on_day.get(&date).copied().unwrap_or(0);
            DailyFlakyPoint {
                date,
                evaluated_pairs: evaluated,
                flaky_pairs: flaky,
                flaky_rate: ratio(flaky, evaluated),
            }
        })
        .collect();

    assert!(total_flaky_pairs <= total_evaluated_pairs);
    FlakyAnalysis { by_check, daily, total_evaluated_pairs, total_flaky_pairs }
}

pub(crate) fn compute_queue_wait_samples(
    jobs: &[database::queries::performance::PerformanceJob],
) -> Vec<(time::Date, &database::queries::performance::PerformanceJob, f64)> {
    queue_wait_samples(jobs, |job| QueueTiming {
        run_id: job.run_id,
        name: job.name.as_str(),
        depends_on: &job.depends_on,
        attempt: job.attempt,
        created_at: job.created_at,
        started_at: job.started_at,
        finished_at: job.finished_at,
    })
}

pub(crate) fn fleet_queue_wait_samples(
    jobs: &[database::queries::performance::QueueJob],
) -> Vec<(time::Date, &database::queries::performance::QueueJob, f64)> {
    queue_wait_samples(jobs, |job| QueueTiming {
        run_id: job.run_id,
        name: job.name.as_str(),
        depends_on: &job.depends_on,
        attempt: job.attempt,
        created_at: job.created_at,
        started_at: job.started_at,
        finished_at: job.finished_at,
    })
}

struct QueueTiming<'a> {
    run_id: database::types::RunId,
    name: &'a str,
    depends_on: &'a database::types::ci::JobDependencies,
    attempt: database::types::NonNegativeSmallint,
    created_at: time::OffsetDateTime,
    started_at: Option<time::OffsetDateTime>,
    finished_at: Option<time::OffsetDateTime>,
}

fn queue_wait_samples<'a, Job>(
    jobs: &'a [Job],
    timing: impl Fn(&'a Job) -> QueueTiming<'a>,
) -> Vec<(time::Date, &'a Job, f64)> {
    let mut finished_by_run_and_name: std::collections::BTreeMap<
        (database::types::RunId, &str),
        time::OffsetDateTime,
    > = std::collections::BTreeMap::new();
    for row in jobs {
        let job = timing(row);
        if let Some(finished_at) = job.finished_at {
            finished_by_run_and_name.insert((job.run_id, job.name), finished_at);
        }
    }

    let mut out = Vec::new();
    for row in jobs {
        let job = timing(row);
        if *job.attempt != 1 {
            continue;
        }
        let Some(started_at) = job.started_at else {
            continue;
        };
        let Some(ready_at) =
            job.depends_on.as_slice().iter().try_fold(job.created_at, |ready, dep| {
                let finished = finished_by_run_and_name.get(&(job.run_id, dep.as_str()))?;
                Some(ready.max(*finished))
            })
        else {
            continue;
        };
        let wait_secs = non_negative_seconds(ready_at, started_at);
        out.push((job.created_at.date(), row, wait_secs));
    }
    out
}

fn compute_worker_utilisation_series(
    workers: &[database::queries::performance::PerformanceWorker],
    worker_slices: &[database::queries::performance::WorkerRunSlice],
    day_keys: &[time::Date],
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> Vec<WorkerUtilisationSeries> {
    assert!(window_end >= window_start);
    assert!(day_keys.windows(2).all(|pair| pair[0] < pair[1]));
    let mut slices_by_worker: std::collections::BTreeMap<
        database::types::WorkerId,
        Vec<&database::queries::performance::WorkerRunSlice>,
    > = std::collections::BTreeMap::new();
    for slice in worker_slices {
        slices_by_worker.entry(slice.worker_id).or_default().push(slice);
    }

    let day_bounds: Vec<(time::OffsetDateTime, time::OffsetDateTime)> =
        day_keys.iter().copied().map(day_bounds_utc).collect();

    let mut out = Vec::with_capacity(workers.len());
    for worker in workers {
        let slots = u32::try_from(worker.max_concurrency.get())
            .unwrap_or_else(|_| unreachable!("WorkerMaxConcurrency is positive"));
        let slices = slices_by_worker.get(&worker.id).map_or(&[][..], Vec::as_slice);
        let available_start = window_start.max(worker.created_at);
        let available_end = worker.revoked_at.unwrap_or(window_end).min(window_end);
        let mut busy_by_day = vec![0.0; day_bounds.len()];
        for slice in slices {
            let start = slice.started_at.max(available_start);
            let end = slice.finished_at.unwrap_or(available_end).min(available_end);
            if start >= end {
                continue;
            }
            let first = day_bounds.partition_point(|&(_, day_end)| day_end <= start);
            for (&(day_start, day_end), busy) in
                day_bounds[first..].iter().zip(&mut busy_by_day[first..])
            {
                if day_start >= end {
                    break;
                }
                *busy += interval_overlap_seconds(start, end, day_start, day_end);
            }
        }

        let mut daily = Vec::with_capacity(day_bounds.len());
        let mut total_busy = 0.0;
        let mut total_capacity = 0.0;
        for (&(day_start, day_end), busy) in day_bounds.iter().zip(busy_by_day) {
            let elapsed =
                interval_overlap_seconds(available_start, available_end, day_start, day_end);
            let capacity = elapsed * f64::from(slots);
            let utilisation = if capacity > 0.0 { (busy / capacity).clamp(0.0, 1.0) } else { 0.0 };
            total_busy += busy;
            total_capacity += capacity;
            daily.push(DailyWorkerUtilisation {
                date: day_start.date(),
                busy_seconds: busy,
                capacity_seconds: capacity,
                utilisation,
            });
        }
        let overall_utilisation =
            if total_capacity > 0.0 { (total_busy / total_capacity).clamp(0.0, 1.0) } else { 0.0 };
        assert!(overall_utilisation.is_finite());
        assert!(overall_utilisation >= 0.0);
        assert!(overall_utilisation <= 1.0);
        out.push(WorkerUtilisationSeries {
            worker_id: worker.id,
            worker_name: worker.name.as_str().to_owned(),
            status: worker.status,
            max_concurrency: slots,
            total_busy_seconds: total_busy,
            overall_utilisation,
            daily,
        });
    }
    assert_eq!(out.len(), workers.len());
    out
}

fn compute_machine_overall_utilisation(
    matching_workers: &[&database::queries::performance::PerformanceWorker],
    worker_slices: &[database::queries::performance::WorkerRunSlice],
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> Option<(f64, u32)> {
    assert!(window_end >= window_start);
    if matching_workers.is_empty() {
        return None;
    }
    let mut slices_by_worker: std::collections::BTreeMap<
        database::types::WorkerId,
        Vec<&database::queries::performance::WorkerRunSlice>,
    > = std::collections::BTreeMap::new();
    for slice in worker_slices {
        slices_by_worker.entry(slice.worker_id).or_default().push(slice);
    }

    let mut total_busy = 0.0;
    let mut total_capacity = 0.0;
    let mut slice_count: u32 = 0;
    for worker in matching_workers {
        let slots = u32::try_from(worker.max_concurrency.get())
            .unwrap_or_else(|_| unreachable!("WorkerMaxConcurrency is positive"));
        let eff_start = window_start.max(worker.created_at);
        let eff_end = match worker.revoked_at {
            Some(revoked_at) => window_end.min(revoked_at),
            None => window_end,
        };
        if eff_end <= eff_start {
            continue;
        }
        let elapsed = non_negative_seconds(eff_start, eff_end);
        let capacity = elapsed * f64::from(slots);
        if capacity <= 0.0 {
            continue;
        }
        total_capacity += capacity;
        let slices = slices_by_worker.get(&worker.id).map_or(&[][..], Vec::as_slice);
        for slice in slices {
            let slice_end = slice.finished_at.unwrap_or(window_end);
            let overlap = interval_overlap_seconds(slice.started_at, slice_end, eff_start, eff_end);
            if overlap > 0.0 {
                total_busy += overlap;
                slice_count = slice_count.saturating_add(1);
            }
        }
    }
    if total_capacity <= 0.0 {
        return None;
    }
    let util = (total_busy / total_capacity).clamp(0.0, 1.0);
    assert!(util.is_finite());
    assert!(util >= 0.0);
    assert!(util <= 1.0);
    Some((util, slice_count))
}

fn build_daily_duration_points(
    day_keys: &[time::Date],
    samples_by_day: &std::collections::BTreeMap<time::Date, Vec<f64>>,
) -> Vec<DailyDurationPoint> {
    assert!(day_keys.len() <= usize::from(DAY_KEYS_MAX));
    assert!(day_keys.windows(2).all(|pair| pair[0] < pair[1]));
    let points: Vec<DailyDurationPoint> = day_keys
        .iter()
        .map(|&date| {
            let samples = samples_by_day.get(&date).map_or(&[][..], Vec::as_slice);
            for &sample in samples {
                assert!(sample.is_finite());
                assert!(sample >= 0.0);
            }
            let sample_count = u32_count(samples.len());
            let p50_seconds = percentile(samples, 0.50);
            let p95_seconds = percentile(samples, 0.95);
            if sample_count > 0 {
                assert!(p50_seconds.is_some());
                assert!(p95_seconds.is_some());
            } else {
                assert!(p50_seconds.is_none());
                assert!(p95_seconds.is_none());
            }
            DailyDurationPoint { date, sample_count, p50_seconds, p95_seconds }
        })
        .collect();
    assert_eq!(points.len(), day_keys.len());
    points
}

#[must_use]
pub(crate) fn compute_daily_check_durations(
    jobs: &[database::queries::performance::PerformanceJob],
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> std::collections::BTreeMap<String, Vec<DailyDurationPoint>> {
    assert!(window_end >= window_start);
    let day_keys = build_day_keys(window_start, window_end);
    let mut check_names: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let mut check_durations_by_day: std::collections::BTreeMap<
        &str,
        std::collections::BTreeMap<time::Date, Vec<f64>>,
    > = std::collections::BTreeMap::new();

    for job in jobs {
        let name = job.name.as_str();
        let day = job.created_at.date();
        let class = class_of(job);
        if !matches!(class, JobOutcomeClass::Pending | JobOutcomeClass::Cancelled)
            && let (Some(started_at), Some(finished_at)) = (job.started_at, job.finished_at)
        {
            let secs = non_negative_seconds(started_at, finished_at);
            check_names.insert(name);
            check_durations_by_day.entry(name).or_default().entry(day).or_default().push(secs);
        }
        if matches!(
            class,
            JobOutcomeClass::Succeeded
                | JobOutcomeClass::InfrastructureFailure(_)
                | JobOutcomeClass::CodeFailure
        ) {
            check_names.insert(name);
        }
    }

    let empty_samples = std::collections::BTreeMap::new();
    check_names
        .into_iter()
        .map(|check_name| {
            let per_day = check_durations_by_day.get(check_name).unwrap_or(&empty_samples);
            let daily = build_daily_duration_points(&day_keys, per_day);
            (check_name.to_owned(), daily)
        })
        .collect()
}

fn push_to_result_series(
    runs: &[database::queries::performance::PerformanceRun],
    sender: RunSender,
    day_keys: &[time::Date],
) -> RunTimeSeries {
    let mut by_day: std::collections::BTreeMap<
        time::Date,
        Vec<&database::queries::ci_runs::RunActivity>,
    > = std::collections::BTreeMap::new();
    for run in runs {
        let has_result = matches!(
            run.state,
            database::types::RunState::Succeeded | database::types::RunState::Failed
        );
        if has_result
            && run.trigger_event.is_github_webhook()
            && run.asked_by_bot == (sender == RunSender::Bot)
        {
            by_day.entry(run.created_at.date()).or_default().push(&run.activity);
        }
    }
    let daily = day_keys
        .iter()
        .map(|&date| {
            let day = by_day.get(&date).map_or(&[][..], Vec::as_slice);
            let waiting: Vec<f64> = day.iter().map(|run| run.waiting.as_secs_f64()).collect();
            let running: Vec<f64> = day.iter().map(|run| run.running.as_secs_f64()).collect();
            let result: Vec<f64> =
                day.iter().map(|run| (run.waiting + run.running).as_secs_f64()).collect();
            DailyRunTimePoint {
                date,
                sample_count: u32_count(day.len()),
                result_p50_seconds: percentile(&result, 0.50),
                result_p95_seconds: percentile(&result, 0.95),
                waiting_p50_seconds: percentile(&waiting, 0.50),
                running_p50_seconds: percentile(&running, 0.50),
            }
        })
        .collect();
    RunTimeSeries { sender, daily }
}

#[must_use]
pub fn compute_project_performance(
    project: database::queries::ci_projects::Project,
    runs: &[database::queries::performance::PerformanceRun],
    jobs: &[database::queries::performance::PerformanceJob],
    workers: &[database::queries::performance::PerformanceWorker],
    worker_slices: &[database::queries::performance::WorkerRunSlice],
    insights: Vec<database::queries::insights::Insight>,
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> ProjectPerformance {
    assert!(window_end >= window_start);
    let day_keys = build_day_keys(window_start, window_end);

    let mut run_durations_all: Vec<f64> = Vec::new();
    let mut run_durations_by_day: std::collections::BTreeMap<time::Date, Vec<f64>> =
        std::collections::BTreeMap::new();
    for run in runs {
        if matches!(
            run.state,
            database::types::RunState::Succeeded | database::types::RunState::Failed
        ) && let (Some(started_at), Some(finished_at)) = (run.started_at, run.finished_at)
        {
            let secs = non_negative_seconds(started_at, finished_at);
            run_durations_all.push(secs);
            run_durations_by_day.entry(run.created_at.date()).or_default().push(secs);
        }
    }
    let run_duration_daily = build_daily_duration_points(&day_keys, &run_durations_by_day);

    let queue_waits = compute_queue_wait_samples(jobs);
    let mut queue_wait_all: Vec<f64> = Vec::with_capacity(queue_waits.len());
    let mut queue_wait_by_day: std::collections::BTreeMap<time::Date, Vec<f64>> =
        std::collections::BTreeMap::new();
    for (day, _, secs) in &queue_waits {
        queue_wait_all.push(*secs);
        queue_wait_by_day.entry(*day).or_default().push(*secs);
    }
    let queue_wait_daily = build_daily_duration_points(&day_keys, &queue_wait_by_day);

    let flaky = analyze_flaky_checks(jobs, &day_keys);
    let flaky_by_check: std::collections::BTreeMap<&str, (u32, u32)> = flaky
        .by_check
        .iter()
        .map(|entry| (entry.check_name.as_str(), (entry.evaluated_commits, entry.flaky_commits)))
        .collect();

    let mut checks: std::collections::BTreeMap<&str, (database::types::JobKind, Vec<f64>)> =
        std::collections::BTreeMap::new();
    let mut uncached_durations: std::collections::BTreeMap<&str, Vec<f64>> =
        std::collections::BTreeMap::new();
    let mut check_durations_by_day: std::collections::BTreeMap<
        &str,
        std::collections::BTreeMap<time::Date, Vec<f64>>,
    > = std::collections::BTreeMap::new();
    let mut check_infra_failures: std::collections::BTreeMap<&str, u32> =
        std::collections::BTreeMap::new();
    let mut check_code_failures: std::collections::BTreeMap<&str, u32> =
        std::collections::BTreeMap::new();
    let mut daily_succeeded: std::collections::BTreeMap<time::Date, u32> =
        std::collections::BTreeMap::new();
    let mut daily_infra: std::collections::BTreeMap<time::Date, u32> =
        std::collections::BTreeMap::new();
    let mut daily_code: std::collections::BTreeMap<time::Date, u32> =
        std::collections::BTreeMap::new();
    let mut total_succeeded: u32 = 0;
    let mut total_infra: u32 = 0;
    let mut total_code: u32 = 0;

    for job in jobs {
        let name = job.name.as_str();
        let day = job.created_at.date();
        let class = class_of(job);
        match class {
            JobOutcomeClass::Succeeded => {
                total_succeeded = total_succeeded.saturating_add(1);
                let entry = daily_succeeded.entry(day).or_insert(0);
                *entry = entry.saturating_add(1);
            },
            JobOutcomeClass::InfrastructureFailure(_) => {
                total_infra = total_infra.saturating_add(1);
                let entry = daily_infra.entry(day).or_insert(0);
                *entry = entry.saturating_add(1);
                let check_entry = check_infra_failures.entry(name).or_insert(0);
                *check_entry = check_entry.saturating_add(1);
            },
            JobOutcomeClass::CodeFailure => {
                total_code = total_code.saturating_add(1);
                let entry = daily_code.entry(day).or_insert(0);
                *entry = entry.saturating_add(1);
                let check_entry = check_code_failures.entry(name).or_insert(0);
                *check_entry = check_entry.saturating_add(1);
            },
            JobOutcomeClass::Cancelled | JobOutcomeClass::Pending => continue,
        }
        let (_, samples) = checks.entry(name).or_insert_with(|| (job.kind, Vec::new()));
        if let (Some(started_at), Some(finished_at)) = (job.started_at, job.finished_at) {
            let secs = non_negative_seconds(started_at, finished_at);
            samples.push(secs);
            if !is_cached(job) {
                uncached_durations.entry(name).or_default().push(secs);
            }
            check_durations_by_day.entry(name).or_default().entry(day).or_default().push(secs);
        }
    }

    let empty_samples = std::collections::BTreeMap::new();
    let mut check_duration_series: Vec<CheckDurationSeries> = checks
        .into_iter()
        .map(|(check_name, (kind, samples))| {
            let per_day = check_durations_by_day.get(check_name).unwrap_or(&empty_samples);
            let daily = build_daily_duration_points(&day_keys, per_day);
            let (evaluated_commits, flaky_commits) =
                flaky_by_check.get(check_name).copied().unwrap_or((0, 0));
            let uncached = uncached_durations.get(check_name).map_or(&[][..], Vec::as_slice);
            assert!(uncached.len() <= samples.len());
            CheckDurationSeries {
                check_name: check_name.to_owned(),
                kind,
                sample_count: u32_count(samples.len()),
                p50_seconds: percentile(&samples, 0.50),
                p95_seconds: percentile(&samples, 0.95),
                cached_count: u32_count(samples.len() - uncached.len()),
                uncached_p50_seconds: percentile(uncached, 0.50),
                infra_failures: check_infra_failures.get(check_name).copied().unwrap_or(0),
                code_failures: check_code_failures.get(check_name).copied().unwrap_or(0),
                evaluated_commits,
                flaky_commits,
                daily,
            }
        })
        .collect();
    check_duration_series.sort_by(|left, right| {
        right
            .p95_seconds
            .unwrap_or(-1.0)
            .total_cmp(&left.p95_seconds.unwrap_or(-1.0))
            .then_with(|| left.check_name.cmp(&right.check_name))
    });

    let failure_rate_daily: Vec<DailyFailurePoint> = day_keys
        .iter()
        .map(|&date| {
            let succeeded = daily_succeeded.get(&date).copied().unwrap_or(0);
            let infra = daily_infra.get(&date).copied().unwrap_or(0);
            let code = daily_code.get(&date).copied().unwrap_or(0);
            let total = succeeded.saturating_add(infra).saturating_add(code);
            DailyFailurePoint {
                date,
                total_jobs: total,
                succeeded_jobs: succeeded,
                infra_failures: infra,
                code_failures: code,
                infra_failure_rate: ratio(infra, total),
                code_failure_rate: ratio(code, total),
            }
        })
        .collect();

    let worker_utilisation = compute_worker_utilisation_series(
        workers,
        worker_slices,
        &day_keys,
        window_start,
        window_end,
    );

    let total_terminal_jobs =
        total_succeeded.saturating_add(total_infra).saturating_add(total_code);
    assert!(total_infra.saturating_add(total_code) <= total_terminal_jobs);
    assert!(flaky.total_flaky_pairs <= flaky.total_evaluated_pairs);
    let summary = PerformanceSummary {
        total_runs: u32_count(run_durations_all.len()),
        run_p50_seconds: percentile(&run_durations_all, 0.50),
        run_p95_seconds: percentile(&run_durations_all, 0.95),
        queue_wait_p50_seconds: percentile(&queue_wait_all, 0.50),
        queue_wait_p95_seconds: percentile(&queue_wait_all, 0.95),
        total_terminal_jobs,
        infra_failures: total_infra,
        code_failures: total_code,
        infra_failure_rate: ratio(total_infra, total_terminal_jobs),
        code_failure_rate: ratio(total_code, total_terminal_jobs),
        flaky_pairs: flaky.total_flaky_pairs,
        evaluated_pairs: flaky.total_evaluated_pairs,
        flaky_rate: ratio(flaky.total_flaky_pairs, flaky.total_evaluated_pairs),
    };

    ProjectPerformance {
        project,
        window_start,
        window_end,
        summary,
        run_duration_daily,
        push_to_result: [RunSender::Person, RunSender::Bot]
            .into_iter()
            .map(|sender| push_to_result_series(runs, sender, &day_keys))
            .collect(),
        check_duration_series,
        queue_wait_daily,
        worker_utilisation,
        failure_rate_daily,
        flaky_rate_daily: flaky.daily,
        flaky_checks: flaky.by_check,
        insights,
    }
}

fn non_negative_sample_count(raw_count: u32) -> database::types::NonNegativeInteger {
    let clamped = i32::try_from(raw_count).unwrap_or(i32::MAX);
    database::types::NonNegativeInteger::try_from(clamped)
        .unwrap_or_else(|_| unreachable!("clamped non-negative count fits NonNegativeInteger"))
}

fn measure_failure_rate(
    scoped_jobs: &[database::queries::performance::PerformanceJob],
    kind: FailureRateKind,
) -> Option<(f64, u32)> {
    let mut succeeded: u32 = 0;
    let mut infra: u32 = 0;
    let mut code: u32 = 0;
    for job in scoped_jobs {
        match class_of(job) {
            JobOutcomeClass::Succeeded => succeeded = succeeded.saturating_add(1),
            JobOutcomeClass::InfrastructureFailure(_) => infra = infra.saturating_add(1),
            JobOutcomeClass::CodeFailure => code = code.saturating_add(1),
            JobOutcomeClass::Cancelled | JobOutcomeClass::Pending => {},
        }
    }
    let total = succeeded.saturating_add(infra).saturating_add(code);
    if total == 0 {
        return None;
    }
    let numerator = match kind {
        FailureRateKind::All => infra.saturating_add(code),
        FailureRateKind::Infra => infra,
        FailureRateKind::Code => code,
    };
    Some((ratio(numerator, total), total))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailureRateKind {
    All,
    Infra,
    Code,
}

#[must_use]
pub fn compute_target_metric(
    target: &database::types::insights::InsightTarget,
    runs: &[database::queries::performance::PerformanceRun],
    jobs: &[database::queries::performance::PerformanceJob],
    workers: &[database::queries::performance::PerformanceWorker],
    worker_slices: &[database::queries::performance::WorkerRunSlice],
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> TargetMeasurement {
    assert!(window_end >= window_start);
    let metric = target.metric();
    let mut worker_ids_by_name: std::collections::BTreeMap<
        &str,
        std::collections::BTreeSet<database::types::WorkerId>,
    > = std::collections::BTreeMap::new();
    for worker in workers {
        worker_ids_by_name.entry(worker.name.as_str()).or_default().insert(worker.id);
    }
    let job_matches_scope = |job: &database::queries::performance::PerformanceJob| match target
        .scope()
    {
        database::types::insights::InsightScope::Project => true,
        database::types::insights::InsightScope::Check(check_name) => {
            job.name.as_str() == check_name.as_str()
        },
        database::types::insights::InsightScope::Machine(machine_name) => {
            job.worker_id.is_some_and(|wid| {
                worker_ids_by_name.get(machine_name.as_str()).is_some_and(|ids| ids.contains(&wid))
            })
        },
    };
    let scoped_jobs: Vec<database::queries::performance::PerformanceJob> =
        jobs.iter().filter(|job| job_matches_scope(job)).cloned().collect();

    let measured: Option<(f64, u32)> = match metric {
        database::types::insights::InsightMetric::RunDurationP50
        | database::types::insights::InsightMetric::RunDurationP95 => {
            let samples: Vec<f64> = runs
                .iter()
                .filter_map(|run| {
                    if matches!(
                        run.state,
                        database::types::RunState::Succeeded | database::types::RunState::Failed
                    ) && let (Some(started), Some(finished)) = (run.started_at, run.finished_at)
                    {
                        Some(non_negative_seconds(started, finished))
                    } else {
                        None
                    }
                })
                .collect();
            let p = if metric == database::types::insights::InsightMetric::RunDurationP50 {
                0.50
            } else {
                0.95
            };
            percentile(&samples, p).map(|value| (value, u32_count(samples.len())))
        },
        database::types::insights::InsightMetric::JobDurationP50
        | database::types::insights::InsightMetric::JobDurationP95 => {
            let samples: Vec<f64> = scoped_jobs
                .iter()
                .filter_map(|job| {
                    let class = class_of(job);
                    if !matches!(class, JobOutcomeClass::Pending | JobOutcomeClass::Cancelled)
                        && let (Some(started), Some(finished)) = (job.started_at, job.finished_at)
                    {
                        Some(non_negative_seconds(started, finished))
                    } else {
                        None
                    }
                })
                .collect();
            let p = if metric == database::types::insights::InsightMetric::JobDurationP50 {
                0.50
            } else {
                0.95
            };
            percentile(&samples, p).map(|value| (value, u32_count(samples.len())))
        },
        database::types::insights::InsightMetric::QueueWaitP50
        | database::types::insights::InsightMetric::QueueWaitP95 => {
            let all_waits = compute_queue_wait_samples(jobs);
            let samples: Vec<f64> = all_waits
                .into_iter()
                .filter_map(|(_, job, wait)| job_matches_scope(job).then_some(wait))
                .collect();
            let p = if metric == database::types::insights::InsightMetric::QueueWaitP50 {
                0.50
            } else {
                0.95
            };
            percentile(&samples, p).map(|value| (value, u32_count(samples.len())))
        },
        database::types::insights::InsightMetric::WorkerUtilisation => {
            let database::types::insights::InsightScope::Machine(machine_name) = target.scope()
            else {
                unreachable!("InsightTarget ensures WorkerUtilisation has Machine scope");
            };
            let matching_workers: Vec<&database::queries::performance::PerformanceWorker> = workers
                .iter()
                .filter(|worker| worker.name.as_str() == machine_name.as_str())
                .collect();
            compute_machine_overall_utilisation(
                &matching_workers,
                worker_slices,
                window_start,
                window_end,
            )
        },
        database::types::insights::InsightMetric::FailureRate => {
            measure_failure_rate(&scoped_jobs, FailureRateKind::All)
        },
        database::types::insights::InsightMetric::InfraFailureRate => {
            measure_failure_rate(&scoped_jobs, FailureRateKind::Infra)
        },
        database::types::insights::InsightMetric::CodeFailureRate => {
            measure_failure_rate(&scoped_jobs, FailureRateKind::Code)
        },
        database::types::insights::InsightMetric::FlakyRate => {
            let flaky = analyze_flaky_checks(&scoped_jobs, &[]);
            if flaky.total_evaluated_pairs == 0 {
                None
            } else {
                Some((
                    ratio(flaky.total_flaky_pairs, flaky.total_evaluated_pairs),
                    flaky.total_evaluated_pairs,
                ))
            }
        },
        database::types::insights::InsightMetric::MutationClusterSurvivors => None,
    };
    match measured {
        Some((raw_value, sample_count)) => {
            let value = database::types::insights::MetricValue::try_new(metric, raw_value)
                .unwrap_or_else(|error| {
                    unreachable!("computed metric value must be valid: {error}")
                });
            assert_eq!(value.metric(), metric);
            TargetMeasurement::Measured {
                value,
                sample_count: non_negative_sample_count(sample_count),
            }
        },
        None => TargetMeasurement::NoSamples,
    }
}

pub async fn get_project_performance(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    window_days: PerformanceWindowDays,
) -> Result<GetProjectPerformanceOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(project) =
            database::queries::ci_projects::find_project_by_id(connection, project_id).await?
        else {
            return Ok(GetProjectPerformanceOutcome::ProjectNotFound);
        };
        let window_end = connection.now().get();
        let window_start = window_end - time::Duration::days(i64::from(window_days.days()));
        let runs = database::queries::performance::list_project_runs_in_window(
            connection,
            project_id,
            window_start,
            window_end,
        )
        .await?;
        let jobs = database::queries::performance::list_project_jobs_in_window(
            connection,
            project_id,
            window_start,
            window_end,
        )
        .await?;
        let all_workers =
            database::queries::performance::list_workers_for_performance(connection).await?;
        let project_worker_ids: std::collections::BTreeSet<database::types::WorkerId> =
            jobs.iter().filter_map(|job| job.worker_id).collect();
        let relevant_workers: Vec<database::queries::performance::PerformanceWorker> = all_workers
            .into_iter()
            .filter(|worker| {
                worker.status != database::types::WorkerStatus::Revoked
                    || project_worker_ids.contains(&worker.id)
            })
            .collect();
        let worker_ids: Vec<database::types::WorkerId> =
            relevant_workers.iter().map(|worker| worker.id).collect();
        let worker_slices = database::queries::performance::list_worker_jobs_in_window(
            connection,
            &worker_ids,
            window_start,
            window_end,
        )
        .await?;
        let insights = database::queries::insights::list_insights_filtered(
            connection,
            Some(project_id),
            None,
            database::queries::insights::InsightListing::CurrentAndResolved,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        )
        .await?;
        Ok(GetProjectPerformanceOutcome::Found(Box::new(compute_project_performance(
            project,
            &runs,
            &jobs,
            &relevant_workers,
            &worker_slices,
            insights,
            window_start,
            window_end,
        ))))
    })
    .await
}

#[cfg(test)]
mod tests {
    fn finished_run(
        id: i64,
        trigger_event: database::types::RunTriggerEvent,
        asked_by_bot: bool,
        [held, waiting, running]: [u64; 3],
        created_at: time::OffsetDateTime,
    ) -> database::queries::performance::PerformanceRun {
        let seconds = std::time::Duration::from_secs;
        let finished_at = created_at + seconds(held + waiting + running);
        database::queries::performance::PerformanceRun {
            id: database::types::RunId::try_from(id).unwrap(),
            head_sha: "a".repeat(40).parse().unwrap(),
            state: database::types::RunState::Succeeded,
            trigger_event,
            asked_by_bot,
            activity: database::queries::ci_runs::RunActivity {
                held: seconds(held),
                waiting: seconds(waiting),
                running: seconds(running),
                since: finished_at,
                released_at: None,
            },
            created_at,
            started_at: Some(created_at + seconds(held)),
            finished_at: Some(finished_at),
        }
    }

    #[test]
    fn push_to_result_splits_people_from_bots_and_waiting_from_running() {
        let day = time::macros::datetime!(2026-12-21 10:00 UTC);
        let push = database::types::RunTriggerEvent::Push;
        let pull_request = database::types::RunTriggerEvent::PullRequest;
        let manual = database::types::RunTriggerEvent::Manual;
        let mut unfinished = finished_run(5, push, false, [0, 900, 900], day);
        unfinished.state = database::types::RunState::Waiting;
        let runs = [
            finished_run(1, push, false, [0, 10, 100], day),
            finished_run(2, pull_request, false, [3_600, 10, 100], day),
            finished_run(3, pull_request, true, [0, 500, 60], day),
            finished_run(4, manual, false, [0, 900, 900], day),
            unfinished,
        ];
        let series =
            |sender| crate::performance::push_to_result_series(&runs, sender, &[day.date()]);

        let people = series(crate::performance::RunSender::Person).daily;
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].sample_count, 2);
        assert_eq!(people[0].waiting_p50_seconds, Some(10.0));
        assert_eq!(people[0].running_p50_seconds, Some(100.0));
        assert_eq!(people[0].result_p95_seconds, Some(110.0));

        let bots = series(crate::performance::RunSender::Bot).daily;
        assert_eq!(bots[0].sample_count, 1);
        assert_eq!(bots[0].waiting_p50_seconds, Some(500.0));
        assert_eq!(bots[0].running_p50_seconds, Some(60.0));
        assert_eq!(bots[0].result_p50_seconds, Some(560.0));
    }

    fn sample_job(
        id: i64,
        run_id: i64,
        head_sha: &str,
        name: &str,
        state: database::types::JobState,
        summary: Option<&str>,
        created_at: time::OffsetDateTime,
        started_at: Option<time::OffsetDateTime>,
        finished_at: Option<time::OffsetDateTime>,
    ) -> database::queries::performance::PerformanceJob {
        database::queries::performance::PerformanceJob {
            id: database::types::JobId::try_from(id).unwrap(),
            run_id: database::types::RunId::try_from(run_id).unwrap(),
            head_sha: head_sha.parse().unwrap(),
            trigger_event: database::types::RunTriggerEvent::Push,
            base_sha: None,
            earlier_attempts: Vec::new(),
            run_state: database::types::RunState::Succeeded,
            name: database::types::JobName::try_from(name).unwrap(),
            kind: database::types::JobKind::NixBuild,
            output_existed: false,
            depends_on: database::types::ci::JobDependencies::empty(),
            state,
            attempt: database::types::NonNegativeSmallint::try_from(1).unwrap(),
            worker_id: Some(database::types::WorkerId::try_from(1).unwrap()),
            failure_cause: None,
            summary_markdown: summary
                .map(|text| database::types::SummaryMarkdown::try_from(text).unwrap()),
            created_at,
            started_at,
            finished_at,
        }
    }

    #[test]
    fn only_successful_nix_builds_without_work_and_reused_jobs_count_as_cached() {
        let build = |output_existed, seconds| {
            let at = time::OffsetDateTime::UNIX_EPOCH;
            let mut job = sample_job(
                1,
                1,
                "1111111111111111111111111111111111111111",
                "package",
                database::types::JobState::Succeeded,
                None,
                at,
                Some(at),
                Some(at + time::Duration::seconds(seconds)),
            );
            job.output_existed = output_existed;
            job
        };
        assert!(super::is_cached(&build(true, 30)));
        assert!(super::is_cached(&build(false, 0)));
        assert!(!super::is_cached(&build(false, 1)));
        let mut failed = build(true, 0);
        failed.state = database::types::JobState::Failed;
        assert!(!super::is_cached(&failed));
        let mut step = build(false, 0);
        step.kind = database::types::JobKind::Step;
        assert!(!super::is_cached(&step));
        (step.worker_id, step.started_at) = (None, None);
        assert!(super::is_cached(&step), "a reused step did no work");
        step.state = database::types::JobState::Cancelled;
        assert!(!super::is_cached(&step));
    }

    #[test]
    fn a_check_whose_jobs_never_started_has_a_series_without_samples() {
        let at = time::macros::datetime!(2026-12-21 10:00 UTC);
        let project = database::queries::ci_projects::Project {
            id: database::types::ProjectId::try_from(1).unwrap(),
            slug: "garimpo".parse().unwrap(),
            github_owner: "lorenzolfm".parse().unwrap(),
            github_repo: "garimpo".parse().unwrap(),
            github_repo_id: None,
            installation_id: None,
            default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
            visibility: database::types::ProjectVisibility::Public,
            mode: database::types::ProjectMode::Gate,
            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
            default_labels: database::types::ci::Labels::empty(),
            config_override_toml: None,
            cache_name: None,
            cache_push_branches: database::types::ci::CachePushBranches::default(),
            enabled: true,
            managed_in_git: false,
            hold_bot_pull_requests: false,
            before_merge_check: false,
            created_at: at,
            updated_at: at,
        };
        let mut refused = sample_job(
            1,
            1,
            "1111111111111111111111111111111111111111",
            "deploy",
            database::types::JobState::Failed,
            Some("The step needs a secret that the project does not have."),
            at,
            None,
            Some(at),
        );
        refused.kind = database::types::JobKind::Step;
        refused.worker_id = None;
        let mut lost = sample_job(
            2,
            1,
            "1111111111111111111111111111111111111111",
            "fuzz:forwarded",
            database::types::JobState::WorkerLost,
            None,
            at,
            None,
            Some(at),
        );
        lost.kind = database::types::JobKind::Fuzz;

        let performance = crate::performance::compute_project_performance(
            project,
            &[],
            &[refused, lost],
            &[],
            &[],
            Vec::new(),
            at,
            at,
        );
        let series: Vec<_> = performance
            .check_duration_series
            .iter()
            .map(|series| {
                let failures = (series.code_failures, series.infra_failures);
                (series.check_name.as_str(), series.kind, series.sample_count, failures)
            })
            .collect();
        assert_eq!(
            series,
            [
                ("deploy", database::types::JobKind::Step, 0, (1, 0)),
                ("fuzz:forwarded", database::types::JobKind::Fuzz, 0, (0, 1)),
            ]
        );
    }

    #[test]
    fn queue_wait_excludes_jobs_missing_dependency_timings() {
        let at = time::OffsetDateTime::UNIX_EPOCH;
        let mut job = sample_job(
            1,
            1,
            "1111111111111111111111111111111111111111",
            "test",
            database::types::JobState::Succeeded,
            None,
            at,
            Some(at + time::Duration::minutes(10)),
            Some(at + time::Duration::minutes(11)),
        );
        job.depends_on =
            database::types::ci::JobDependencies::parse(vec!["build".to_owned()], &job.name)
                .unwrap();
        assert_eq!(super::compute_queue_wait_samples(&[job]), Vec::new());
    }

    #[test]
    fn infrastructure_vs_code_failure_classification() {
        fn class(
            state: database::types::JobState,
            cause: Option<database::types::FailureCause>,
            summary: Option<&str>,
        ) -> crate::performance::JobOutcomeClass {
            crate::performance::classify_job_outcome(state, cause, summary)
        }
        let infrastructure = crate::performance::JobOutcomeClass::InfrastructureFailure;
        let code = crate::performance::JobOutcomeClass::CodeFailure;
        for (state, expected) in [
            (database::types::JobState::Succeeded, crate::performance::JobOutcomeClass::Succeeded),
            (database::types::JobState::Cancelled, crate::performance::JobOutcomeClass::Cancelled),
            (
                database::types::JobState::WorkerLost,
                infrastructure(database::types::FailureCause::Infrastructure),
            ),
            (
                database::types::JobState::Preempted,
                infrastructure(database::types::FailureCause::Infrastructure),
            ),
            (
                database::types::JobState::TimedOut,
                infrastructure(database::types::FailureCause::Timeout),
            ),
            (database::types::JobState::Crashed, code),
            (database::types::JobState::Failed, code),
        ] {
            assert_eq!(class(state, None, None), expected, "{state}");
        }
        for &cause in database::types::FailureCause::ALL {
            let expected = match cause {
                database::types::FailureCause::Code
                | database::types::FailureCause::Dependency
                | database::types::FailureCause::Unknown => code,
                database::types::FailureCause::Deploy
                | database::types::FailureCause::Infrastructure
                | database::types::FailureCause::Network
                | database::types::FailureCause::Timeout => infrastructure(cause),
            };
            assert_eq!(class(database::types::JobState::Failed, Some(cause), None), expected);
        }
        assert_eq!(
            class(
                database::types::JobState::WorkerLost,
                Some(database::types::FailureCause::Network),
                None
            ),
            infrastructure(database::types::FailureCause::Network)
        );
        assert_eq!(
            class(
                database::types::JobState::Failed,
                None,
                Some("error: unable to download 'https://github.com/a.tar.gz': HTTP error 502"),
            ),
            infrastructure(database::types::FailureCause::Network)
        );
        assert_eq!(
            class(
                database::types::JobState::Failed,
                None,
                Some("test http_cache_test ... FAILED\nassertion left == right failed"),
            ),
            code
        );
    }

    #[test]
    fn flaky_check_detects_fail_then_pass_on_same_commit_and_ignores_infra_or_pass_then_fail() {
        let base = time::OffsetDateTime::from_unix_timestamp(1_797_200_000).unwrap();
        let sha_flaky = "1111111111111111111111111111111111111111";
        let sha_infra = "2222222222222222222222222222222222222222";
        let sha_pass_then_fail = "3333333333333333333333333333333333333333";
        let sha_clean = "4444444444444444444444444444444444444444";

        let jobs = vec![
            sample_job(
                1,
                1,
                sha_flaky,
                "nix-flake-check",
                database::types::JobState::Failed,
                Some("test flaky_timer ... FAILED"),
                base,
                Some(base + time::Duration::seconds(5)),
                Some(base + time::Duration::seconds(60)),
            ),
            sample_job(
                2,
                2,
                sha_flaky,
                "nix-flake-check",
                database::types::JobState::Succeeded,
                None,
                base + time::Duration::minutes(10),
                Some(base + time::Duration::minutes(10) + time::Duration::seconds(2)),
                Some(base + time::Duration::minutes(11)),
            ),
            sample_job(
                3,
                3,
                sha_infra,
                "nix-flake-check",
                database::types::JobState::WorkerLost,
                None,
                base + time::Duration::minutes(20),
                Some(base + time::Duration::minutes(20) + time::Duration::seconds(2)),
                Some(base + time::Duration::minutes(21)),
            ),
            sample_job(
                4,
                4,
                sha_infra,
                "nix-flake-check",
                database::types::JobState::Succeeded,
                None,
                base + time::Duration::minutes(30),
                Some(base + time::Duration::minutes(30) + time::Duration::seconds(2)),
                Some(base + time::Duration::minutes(31)),
            ),
            sample_job(
                5,
                5,
                sha_pass_then_fail,
                "nix-flake-check",
                database::types::JobState::Succeeded,
                None,
                base + time::Duration::minutes(40),
                Some(base + time::Duration::minutes(40) + time::Duration::seconds(2)),
                Some(base + time::Duration::minutes(41)),
            ),
            sample_job(
                6,
                6,
                sha_pass_then_fail,
                "nix-flake-check",
                database::types::JobState::Failed,
                Some("assertion failed"),
                base + time::Duration::minutes(50),
                Some(base + time::Duration::minutes(50) + time::Duration::seconds(2)),
                Some(base + time::Duration::minutes(51)),
            ),
            sample_job(
                7,
                7,
                sha_clean,
                "clippy",
                database::types::JobState::Succeeded,
                None,
                base + time::Duration::minutes(60),
                Some(base + time::Duration::minutes(60) + time::Duration::seconds(2)),
                Some(base + time::Duration::minutes(61)),
            ),
        ];

        let analysis = crate::performance::analyze_flaky_checks(&jobs, &[base.date()]);
        assert_eq!(analysis.total_evaluated_pairs, 4);
        assert_eq!(analysis.total_flaky_pairs, 1);
        assert_eq!(analysis.by_check.len(), 2);
        let flake = analysis.by_check.iter().find(|c| c.check_name == "nix-flake-check").unwrap();
        assert_eq!(flake.evaluated_commits, 3);
        assert_eq!(flake.flaky_commits, 1);
        assert!((flake.flaky_rate - (1.0 / 3.0)).abs() < 1e-9);
        let clippy = analysis.by_check.iter().find(|c| c.check_name == "clippy").unwrap();
        assert_eq!(clippy.evaluated_commits, 1);
        assert_eq!(clippy.flaky_commits, 0);
        assert_eq!(analysis.daily.len(), 1);
        assert_eq!(analysis.daily[0].flaky_pairs, 1);
        assert_eq!(analysis.daily[0].evaluated_pairs, 4);
    }

    #[test]
    fn flaky_check_compares_only_the_same_commit_event_and_base() {
        let failed = database::types::JobState::Failed;
        let passed = database::types::JobState::Succeeded;
        let lost = database::types::JobState::WorkerLost;
        let push = database::types::RunTriggerEvent::Push;
        let pull = database::types::RunTriggerEvent::PullRequest;

        let at = time::OffsetDateTime::from_unix_timestamp(1_797_200_000).unwrap();
        let day = [at.date()];
        let job = |minutes: i64, state, trigger_event, base: Option<char>| {
            let finished_at = at + time::Duration::minutes(minutes);
            let mut job = sample_job(
                minutes,
                minutes,
                "1111111111111111111111111111111111111111",
                "lint",
                state,
                None,
                finished_at,
                Some(finished_at),
                Some(finished_at),
            );
            job.trigger_event = trigger_event;
            job.base_sha = base.map(|digit| digit.to_string().repeat(40).parse().unwrap());
            job
        };
        let attempt = |minutes: i64, state| database::queries::performance::AttemptOutcome {
            attempt: 1.try_into().unwrap(),
            state,
            summary_markdown: None,
            finished_at: at + time::Duration::minutes(minutes),
        };
        let retried = |earlier: Vec<_>, latest| {
            let mut job = job(9, latest, push, None);
            job.earlier_attempts = earlier;
            vec![job]
        };
        let cases = [
            (
                "push without a base, then pull request",
                vec![job(1, failed, push, None), job(2, passed, pull, Some('a'))],
                0,
            ),
            (
                "push and pull request with one base",
                vec![job(1, failed, push, Some('a')), job(2, passed, pull, Some('a'))],
                0,
            ),
            (
                "same event, different bases",
                vec![job(1, failed, pull, Some('a')), job(2, passed, pull, Some('b'))],
                0,
            ),
            (
                "same event, base appears later",
                vec![job(1, failed, push, None), job(2, passed, push, Some('a'))],
                0,
            ),
            (
                "same event and base",
                vec![job(1, failed, pull, Some('a')), job(2, passed, pull, Some('a'))],
                1,
            ),
            (
                "same event without bases",
                vec![job(1, failed, push, None), job(2, passed, push, None)],
                1,
            ),
            (
                "flaky for both events counts its commit once",
                vec![
                    job(1, failed, push, None),
                    job(2, passed, push, None),
                    job(3, failed, pull, Some('a')),
                    job(4, passed, pull, Some('a')),
                ],
                1,
            ),
            ("failed attempt, then pass", retried(vec![attempt(1, failed)], passed), 1),
            ("passed attempt, then failure", retried(vec![attempt(1, passed)], failed), 0),
            ("lost worker, then pass", retried(vec![attempt(1, lost)], passed), 0),
            (
                "failed and passed attempts, then failure",
                retried(vec![attempt(1, failed), attempt(2, passed)], failed),
                1,
            ),
        ];
        for (name, jobs, flaky) in cases {
            let analysis = crate::performance::analyze_flaky_checks(&jobs, &day);
            assert_eq!(analysis.total_evaluated_pairs, 1, "{name}");
            assert_eq!(analysis.total_flaky_pairs, flaky, "{name}");
            assert_eq!(analysis.by_check[0].evaluated_commits, 1, "{name}");
            assert_eq!(analysis.by_check[0].flaky_commits, flaky, "{name}");
            assert_eq!(analysis.daily[0].evaluated_pairs, 1, "{name}");
            assert_eq!(analysis.daily[0].flaky_pairs, flaky, "{name}");
        }
    }

    #[test]
    fn a_check_settles_only_after_more_passes_than_luck_explains() {
        for (flaky_commits, commits_until_flake, needed) in
            [(4, 20, 16), (10, 200, 62), (1, 20, 72), (1, 1, 5)]
        {
            let settled = |passes_since_flake| {
                crate::performance::FlakyCheckSummary {
                    check_name: "lint".to_owned(),
                    evaluated_commits: commits_until_flake + passes_since_flake,
                    flaky_commits,
                    flaky_rate: 0.1,
                    commits_until_flake,
                    passes_since_flake,
                }
                .has_settled()
            };
            assert!(!settled(0));
            assert!(!settled(needed - 1), "{flaky_commits} of {commits_until_flake}");
            assert!(settled(needed), "{flaky_commits} of {commits_until_flake}");
        }
    }

    #[test]
    fn only_commits_that_ran_and_passed_after_the_last_flake_count_towards_settling() {
        let failed = database::types::JobState::Failed;
        let passed = database::types::JobState::Succeeded;
        let lost = database::types::JobState::WorkerLost;
        let at = time::OffsetDateTime::from_unix_timestamp(1_797_200_000).unwrap();
        let job = |minutes: i64, commit: char, state, seconds: i64| {
            let started_at = at + time::Duration::minutes(minutes);
            sample_job(
                minutes,
                minutes,
                &commit.to_string().repeat(40),
                "lint",
                state,
                None,
                started_at,
                Some(started_at),
                Some(started_at + time::Duration::seconds(seconds)),
            )
        };
        let mut jobs = vec![
            job(1, 'a', passed, 30),
            job(2, 'b', failed, 30),
            job(3, 'b', passed, 30),
            job(4, 'a', passed, 30),
            job(5, 'c', passed, 30),
            job(6, 'd', passed, 0),
            job(7, 'e', failed, 30),
            job(8, 'f', lost, 30),
            job(9, '1', passed, 30),
        ];
        let summary = |jobs: &[_]| {
            let mut analysis = crate::performance::analyze_flaky_checks(jobs, &[at.date()]);
            assert_eq!(analysis.by_check.len(), 1);
            let check = analysis.by_check.remove(0);
            (check.flaky_commits, check.commits_until_flake, check.passes_since_flake)
        };
        assert_eq!(summary(&jobs), (1, 2, 2));
        jobs.push(job(10, 'e', passed, 30));
        assert_eq!(summary(&jobs), (2, 5, 0));
    }

    #[test]
    fn percentile_interpolates_accurately() {
        assert_eq!(crate::performance::percentile(&[], 0.50), None);
        assert_eq!(crate::performance::percentile(&[42.0], 0.95), Some(42.0));
        let p50 = crate::performance::percentile(&[10.0, 20.0, 30.0, 40.0], 0.50).unwrap();
        assert!((p50 - 25.0).abs() < 1e-9);
        let p95 = crate::performance::percentile(&[10.0, 20.0, 30.0, 40.0, 100.0], 0.95).unwrap();
        assert!((p95 - 88.0).abs() < 1e-9);
    }

    #[test]
    fn target_metric_aggregates_revoked_and_repaired_workers_with_same_name() {
        let t0 = time::OffsetDateTime::from_unix_timestamp(1_797_000_000).unwrap();
        let t_revoke = t0 + time::Duration::hours(1);
        let t_repair = t0 + time::Duration::hours(2);
        let t_end = t0 + time::Duration::hours(4);

        let machine_name = database::types::WorkerName::try_from("ci-server").unwrap();
        let old_id = database::types::WorkerId::try_from(1).unwrap();
        let new_id = database::types::WorkerId::try_from(5).unwrap();
        let workers = vec![
            database::queries::performance::PerformanceWorker {
                id: old_id,
                name: machine_name.clone(),
                status: database::types::WorkerStatus::Revoked,
                max_concurrency: database::types::ci::MaxConcurrency::try_new(1).unwrap(),
                created_at: t0 - time::Duration::days(1),
                revoked_at: Some(t_revoke),
            },
            database::queries::performance::PerformanceWorker {
                id: new_id,
                name: machine_name.clone(),
                status: database::types::WorkerStatus::Online,
                max_concurrency: database::types::ci::MaxConcurrency::try_new(1).unwrap(),
                created_at: t_repair,
                revoked_at: None,
            },
        ];
        let slices = vec![
            database::queries::performance::WorkerRunSlice {
                worker_id: old_id,
                started_at: t0,
                finished_at: Some(t0 + time::Duration::minutes(30)),
            },
            database::queries::performance::WorkerRunSlice {
                worker_id: new_id,
                started_at: t_repair,
                finished_at: Some(t_repair + time::Duration::hours(1)),
            },
        ];
        let target_util = database::types::insights::InsightTarget::try_new(
            database::types::insights::InsightMetric::WorkerUtilisation,
            database::types::insights::InsightScope::Machine(machine_name.clone()),
        )
        .unwrap();
        let measured = crate::performance::compute_target_metric(
            &target_util,
            &[],
            &[],
            &workers,
            &slices,
            t0,
            t_end,
        );
        let crate::performance::TargetMeasurement::Measured { value, sample_count } = measured
        else {
            panic!("expected measured worker utilisation");
        };
        assert_eq!(*sample_count, 2);
        assert!((value.get() - 0.5).abs() < 1e-9, "got {}", value.get());

        let mut old_job = sample_job(
            1,
            1,
            "1111111111111111111111111111111111111111",
            "clippy",
            database::types::JobState::Succeeded,
            None,
            t0,
            Some(t0),
            Some(t0 + time::Duration::seconds(100)),
        );
        old_job.worker_id = Some(old_id);
        let mut new_job = sample_job(
            2,
            2,
            "2222222222222222222222222222222222222222",
            "clippy",
            database::types::JobState::Succeeded,
            None,
            t_repair,
            Some(t_repair),
            Some(t_repair + time::Duration::seconds(200)),
        );
        new_job.worker_id = Some(new_id);
        let target_dur = database::types::insights::InsightTarget::try_new(
            database::types::insights::InsightMetric::JobDurationP50,
            database::types::insights::InsightScope::Machine(machine_name),
        )
        .unwrap();
        let dur_measured = crate::performance::compute_target_metric(
            &target_dur,
            &[],
            &[old_job, new_job],
            &workers,
            &[],
            t0,
            t_end,
        );
        let crate::performance::TargetMeasurement::Measured { value: p50, sample_count } =
            dur_measured
        else {
            panic!("expected measured job duration");
        };
        assert_eq!(*sample_count, 2);
        assert!((p50.get() - 150.0).abs() < 1e-9, "got {}", p50.get());
    }

    #[test]
    fn worker_utilisation_series_handles_window_edges_inflight_multiday_and_revoked() {
        let day0 = time::Date::from_calendar_date(2026, time::Month::December, 10).unwrap();
        let window_start = day0.with_hms(6, 0, 0).unwrap().assume_utc();
        let window_end = window_start + time::Duration::days(3);
        let day_keys = crate::performance::build_day_keys(window_start, window_end);
        assert_eq!(day_keys.len(), 4);

        let active_id = database::types::WorkerId::try_from(10).unwrap();
        let revoked_id = database::types::WorkerId::try_from(11).unwrap();
        let revoked_at = day0.next_day().unwrap().with_hms(12, 0, 0).unwrap().assume_utc();
        let workers = vec![
            database::queries::performance::PerformanceWorker {
                id: active_id,
                name: database::types::WorkerName::try_from("builder-1").unwrap(),
                status: database::types::WorkerStatus::Online,
                max_concurrency: database::types::ci::MaxConcurrency::try_new(2).unwrap(),
                created_at: window_start - time::Duration::days(10),
                revoked_at: None,
            },
            database::queries::performance::PerformanceWorker {
                id: revoked_id,
                name: database::types::WorkerName::try_from("builder-old").unwrap(),
                status: database::types::WorkerStatus::Revoked,
                max_concurrency: database::types::ci::MaxConcurrency::try_new(1).unwrap(),
                created_at: window_start - time::Duration::days(10),
                revoked_at: Some(revoked_at),
            },
        ];

        let slices = vec![
            database::queries::performance::WorkerRunSlice {
                worker_id: active_id,
                started_at: window_start - time::Duration::hours(4),
                finished_at: Some(window_start - time::Duration::hours(1)),
            },
            database::queries::performance::WorkerRunSlice {
                worker_id: active_id,
                started_at: window_start - time::Duration::hours(2),
                finished_at: Some(window_start + time::Duration::hours(3)),
            },
            database::queries::performance::WorkerRunSlice {
                worker_id: active_id,
                started_at: day0
                    .with_hms(22, 0, 0)
                    .unwrap()
                    .assume_utc()
                    .to_offset(time::UtcOffset::from_hms(3, 0, 0).unwrap()),
                finished_at: Some(
                    day0.next_day()
                        .unwrap()
                        .next_day()
                        .unwrap()
                        .with_hms(4, 0, 0)
                        .unwrap()
                        .assume_utc(),
                ),
            },
            database::queries::performance::WorkerRunSlice {
                worker_id: active_id,
                started_at: day0
                    .next_day()
                    .unwrap()
                    .next_day()
                    .unwrap()
                    .with_hms(20, 0, 0)
                    .unwrap()
                    .assume_utc(),
                finished_at: None,
            },
            database::queries::performance::WorkerRunSlice {
                worker_id: revoked_id,
                started_at: day0.with_hms(18, 0, 0).unwrap().assume_utc(),
                finished_at: None,
            },
        ];

        let series = crate::performance::compute_worker_utilisation_series(
            &workers,
            &slices,
            &day_keys,
            window_start,
            window_end,
        );
        assert_eq!(series.len(), 2);

        let active = &series[0];
        assert_eq!(active.daily.len(), 4);
        assert!((active.daily[0].busy_seconds - 5.0 * 3600.0).abs() < 1e-6);
        assert!((active.daily[1].busy_seconds - 24.0 * 3600.0).abs() < 1e-6);
        assert!((active.daily[2].busy_seconds - 8.0 * 3600.0).abs() < 1e-6);
        assert!((active.daily[3].busy_seconds - 6.0 * 3600.0).abs() < 1e-6);
        let expected_active_total = 43.0 * 3600.0;
        assert!((active.total_busy_seconds - expected_active_total).abs() < 1e-6);
        let expected_active_util = expected_active_total / (72.0 * 3600.0 * 2.0);
        assert!((active.overall_utilisation - expected_active_util).abs() < 1e-9);

        let revoked = &series[1];
        assert_eq!(revoked.daily.len(), 4);
        assert!((revoked.daily[0].busy_seconds - 6.0 * 3600.0).abs() < 1e-6);
        assert!((revoked.daily[1].busy_seconds - 12.0 * 3600.0).abs() < 1e-6);
        assert!((revoked.daily[2].busy_seconds - 0.0).abs() < 1e-6);
        assert!((revoked.daily[3].busy_seconds - 0.0).abs() < 1e-6);
        assert!((revoked.daily[2].capacity_seconds - 0.0).abs() < 1e-6);
        assert!((revoked.daily[3].capacity_seconds - 0.0).abs() < 1e-6);
        let expected_revoked_total = 18.0 * 3600.0;
        assert!((revoked.total_busy_seconds - expected_revoked_total).abs() < 1e-6);
        let expected_revoked_util = expected_revoked_total / (30.0 * 3600.0);
        assert!((revoked.overall_utilisation - expected_revoked_util).abs() < 1e-9);
    }

    #[test]
    fn build_daily_duration_points_handles_populated_missing_and_empty_maps() {
        let day0 = time::macros::date!(2026 - 12 - 20);
        let day1 = time::macros::date!(2026 - 12 - 21);
        let day2 = time::macros::date!(2026 - 12 - 22);
        let outside_day = time::macros::date!(2026 - 12 - 25);
        let day_keys = [day0, day1, day2];

        let mut samples_by_day = std::collections::BTreeMap::new();
        samples_by_day.insert(day0, vec![10.0, 20.0, 30.0, 40.0, 50.0]);
        samples_by_day.insert(day2, vec![12.5]);
        samples_by_day.insert(outside_day, vec![99.0]);

        let populated = super::build_daily_duration_points(&day_keys, &samples_by_day);
        assert_eq!(
            populated,
            vec![
                crate::performance::DailyDurationPoint {
                    date: day0,
                    sample_count: 5,
                    p50_seconds: Some(30.0),
                    p95_seconds: Some(48.0),
                },
                crate::performance::DailyDurationPoint {
                    date: day1,
                    sample_count: 0,
                    p50_seconds: None,
                    p95_seconds: None,
                },
                crate::performance::DailyDurationPoint {
                    date: day2,
                    sample_count: 1,
                    p50_seconds: Some(12.5),
                    p95_seconds: Some(12.5),
                },
            ]
        );

        let empty_samples = std::collections::BTreeMap::new();
        let empty = super::build_daily_duration_points(&day_keys, &empty_samples);
        assert_eq!(
            empty,
            vec![
                crate::performance::DailyDurationPoint {
                    date: day0,
                    sample_count: 0,
                    p50_seconds: None,
                    p95_seconds: None,
                },
                crate::performance::DailyDurationPoint {
                    date: day1,
                    sample_count: 0,
                    p50_seconds: None,
                    p95_seconds: None,
                },
                crate::performance::DailyDurationPoint {
                    date: day2,
                    sample_count: 0,
                    p50_seconds: None,
                    p95_seconds: None,
                },
            ]
        );

        assert_eq!(super::build_daily_duration_points(&[], &samples_by_day), Vec::new());
        assert_eq!(super::build_daily_duration_points(&[], &empty_samples), Vec::new());
    }

    #[test]
    #[should_panic = "sample.is_finite()"]
    fn build_daily_duration_points_rejects_non_finite_sample() {
        let day = time::macros::date!(2026 - 12 - 20);
        let samples_by_day = std::collections::BTreeMap::from([(day, vec![f64::NAN])]);
        let _ = super::build_daily_duration_points(&[day], &samples_by_day);
    }

    #[test]
    #[should_panic = "sample >= 0.0"]
    fn build_daily_duration_points_rejects_negative_sample() {
        let day = time::macros::date!(2026 - 12 - 20);
        let samples_by_day = std::collections::BTreeMap::from([(day, vec![-0.5])]);
        let _ = super::build_daily_duration_points(&[day], &samples_by_day);
    }

    #[test]
    #[should_panic = "pair[0] < pair[1]"]
    fn build_daily_duration_points_rejects_non_ascending_day_keys() {
        let day = time::macros::date!(2026 - 12 - 20);
        let empty = std::collections::BTreeMap::new();
        let _ = super::build_daily_duration_points(&[day, day], &empty);
    }

    #[test]
    #[should_panic = "DAY_KEYS_MAX"]
    fn build_daily_duration_points_rejects_day_keys_above_bound() {
        let start = time::macros::date!(2026 - 01 - 01);
        let too_many_days: Vec<time::Date> = (0..=usize::from(super::DAY_KEYS_MAX))
            .map(|offset| {
                let days = i64::try_from(offset).unwrap();
                start + time::Duration::days(days)
            })
            .collect();
        let empty = std::collections::BTreeMap::new();
        let _ = super::build_daily_duration_points(&too_many_days, &empty);
    }
}
