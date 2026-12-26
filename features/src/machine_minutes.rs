pub const CHECK_NAME: &str = "garimpo / machine minutes";
pub const REFERENCE_PULL_REQUESTS_MAX: usize = 10;
pub const REFERENCE_PULL_REQUESTS_MIN: usize = 3;

const RUNS_PER_PULL_REQUEST_MAX: usize = 5;
const OWN_RUNS_MAX: usize = 20;
const SAMPLES_MIN: usize = 3;
const TABLE_ROWS_MAX: usize = 50;
const NAMED_JOBS_MAX: usize = 10;
const TENTH_OF_A_MINUTE_MS: i64 = 6_000;
const LABEL_ACTIONS: [&str; 2] = ["labeled", "unlabeled"];

const _: () = assert!(REFERENCE_PULL_REQUESTS_MIN > 0);
const _: () = assert!(REFERENCE_PULL_REQUESTS_MIN <= REFERENCE_PULL_REQUESTS_MAX);
const _: () = assert!(SAMPLES_MIN <= REFERENCE_PULL_REQUESTS_MIN);
const _: () = assert!(NAMED_JOBS_MAX <= TABLE_ROWS_MAX);
const _: () = assert!(TENTH_OF_A_MINUTE_MS > 0);
#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const assert against usize where From is not const"
)]
const _: () = assert!(
    REFERENCE_PULL_REQUESTS_MAX * RUNS_PER_PULL_REQUEST_MAX + OWN_RUNS_MAX
        <= database::queries::machine_minutes::RECENT_PULL_REQUEST_RUNS_MAX.get() as usize
);
#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const assert against usize where From is not const"
)]
const _: () = assert!(
    (1 + RUNS_PER_PULL_REQUEST_MAX) * database::queries::ci_runs::RUN_JOBS_MAX as usize
        <= database::queries::machine_minutes::COMPARED_NAMES_MAX as usize
);

pub static METRIC_CHECK_NAME: std::sync::LazyLock<database::types::JobName> =
    std::sync::LazyLock::new(|| {
        database::types::JobName::try_from("machine-minutes")
            .unwrap_or_else(|_| unreachable!("machine-minutes is a valid job name"))
    });

pub async fn enqueue_report(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
) -> Result<(), database::Error> {
    let waiting = database::queries::outbox::has_waiting_with_field(
        connection,
        <crate::github::ReportCheckRun as crate::outbox::Message>::ADDRESS,
        crate::github::MACHINE_MINUTES_RUN_FIELD,
        &(*run_id).to_string(),
    )
    .await?;
    if waiting {
        return Ok(());
    }
    let message = crate::github::ReportCheckRun::machine_minutes(run_id);
    let outgoing = crate::outbox::Outgoing::new(&message)
        .unwrap_or_else(|error| unreachable!("ReportCheckRun is a tiny JSON payload: {error}"));
    let message_id = crate::outbox::send(connection, &outgoing).await?;
    tracing::debug!(run_id = *run_id, outbox_id = *message_id, "enqueued machine minutes report");
    Ok(())
}

pub(crate) async fn enqueue_for_finished_run(
    connection: &mut database::WriteConnection<'_>,
    run: &database::queries::ci_runs::RunRecord,
) -> Result<(), database::Error> {
    assert!(run.lifecycle.is_terminal());
    let is_pull_request = run.trigger.event() == database::types::RunTriggerEvent::PullRequest;
    if !is_pull_request || run.lifecycle.state() != database::types::RunState::Succeeded {
        return Ok(());
    }
    enqueue_report(connection, run.id).await
}

#[must_use]
pub(crate) fn is_label_change(event_name: &str, action: Option<&str>) -> bool {
    event_name == "pull_request" && action.is_some_and(|action| LABEL_ACTIONS.contains(&action))
}

pub(crate) async fn enqueue_for_label_change(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    number: database::types::PositiveBigint,
) -> Result<(), database::Error> {
    let number = i32::try_from(*number)
        .ok()
        .and_then(|n| database::types::PositiveInteger::try_from(n).ok());
    let Some(number) = number else {
        return Ok(());
    };
    let latest = database::queries::machine_minutes::get_latest_pull_request_run(
        connection, project_id, number,
    )
    .await?;
    match latest {
        Some(run) if run.state == database::types::RunState::Succeeded => {
            enqueue_report(connection, run.id).await
        },
        Some(_) | None => Ok(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Usage {
    wall_ms: i64,
    cpu_ms: Option<i64>,
}

impl Usage {
    fn new(
        wall_time_ms: Option<database::types::PositiveBigint>,
        cpu_time_ms: Option<database::types::PositiveBigint>,
    ) -> Option<Self> {
        wall_time_ms.map(|wall| Self { wall_ms: *wall, cpu_ms: cpu_time_ms.map(|cpu| *cpu) })
    }

    fn of_build(build: &database::queries::machine_minutes::JobBuild) -> Option<Self> {
        if build.from_cache { None } else { Self::new(build.wall_time_ms, build.cpu_time_ms) }
    }

    fn longest(self, other: Self) -> Self {
        Self { wall_ms: self.wall_ms.max(other.wall_ms), cpu_ms: self.cpu_ms.max(other.cpu_ms) }
    }
}

type JobUsages = std::collections::BTreeMap<database::types::JobName, Option<Usage>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Evidence {
    present: std::collections::BTreeSet<database::types::JobName>,
    own: JobUsages,
    merged: Vec<JobUsages>,
    planned_in_merged: std::collections::BTreeSet<database::types::JobName>,
    default_branch: std::collections::BTreeMap<database::types::JobName, Vec<Usage>>,
}

fn usages_of_run(
    run_id: database::types::RunId,
    names: impl Iterator<Item = database::types::JobName>,
    own: &[database::queries::machine_minutes::JobBuild],
) -> JobUsages {
    names
        .map(|name| {
            let mut in_run =
                own.iter().filter(|build| build.run_id == run_id && build.job_name == name);
            let derivation = in_run.find_map(|build| build.drv_path.as_deref());
            let usage = own
                .iter()
                .filter(|build| build.job_name == name)
                .filter(|build| {
                    build.run_id == run_id
                        || (derivation.is_some() && build.drv_path.as_deref() == derivation)
                })
                .filter_map(Usage::of_build)
                .reduce(Usage::longest);
            (name, usage)
        })
        .collect()
}

fn usages_of_merged<'build>(
    builds: impl Iterator<Item = &'build database::queries::machine_minutes::JobBuild>,
) -> JobUsages {
    let mut usages = JobUsages::new();
    for build in builds {
        let usage = usages.entry(build.job_name.clone()).or_default();
        *usage = match (*usage, Usage::of_build(build)) {
            (Some(known), Some(built)) => Some(known.longest(built)),
            (known, built) => known.or(built),
        };
    }
    usages
}

impl Evidence {
    fn merged_samples(&self, name: &database::types::JobName) -> Vec<Usage> {
        self.merged.iter().filter_map(|usages| usages.get(name).copied().flatten()).collect()
    }

    fn removed(&self) -> Vec<&database::types::JobName> {
        let Some((first, others)) = self.merged.split_first() else {
            return Vec::new();
        };
        first
            .keys()
            .filter(|name| !self.present.contains(*name))
            .filter(|name| others.iter().all(|usages| usages.contains_key(*name)))
            .collect()
    }

    fn names_with_few_samples(&self) -> Vec<&database::types::JobName> {
        let names: std::collections::BTreeSet<_> = self.own.keys().chain(self.removed()).collect();
        names.into_iter().filter(|name| self.merged_samples(name).len() < SAMPLES_MIN).collect()
    }

    fn samples(&self, name: &database::types::JobName) -> Vec<Usage> {
        let mut samples = self.merged_samples(name);
        if samples.len() < SAMPLES_MIN
            && let Some(built) = self.default_branch.get(name)
        {
            samples.extend_from_slice(built);
        }
        samples
    }

    fn is_known(&self, name: &database::types::JobName) -> bool {
        self.planned_in_merged.contains(name) || self.default_branch.contains_key(name)
    }

    fn compare(&self) -> Comparison {
        let own = self.own.iter().map(|(name, &usage)| self.compare_own(name, usage));
        let removed = self.removed().into_iter().map(|name| self.compare_removed(name));
        let mut jobs: Vec<JobComparison> = own.chain(removed).collect();
        jobs.sort_by_key(|job| {
            (
                std::cmp::Reverse(job.change.counted_ms().abs()),
                job.change != Change::NewWithoutTime,
                std::cmp::Reverse(job.change.uncounted_ms()),
                job.name.clone(),
            )
        });
        Comparison { jobs, pull_requests: self.merged.len() }
    }

    fn compare_own(&self, name: &database::types::JobName, usage: Option<Usage>) -> JobComparison {
        let samples = self.samples(name);
        let before = Before::of(&samples);
        let is_new = !self.is_known(name);
        let change = match (usage, before) {
            (Some(usage), _) if is_new => Change::New { own_ms: usage.wall_ms },
            (None, _) if is_new => Change::NewWithoutTime,
            (Some(usage), Some(before)) if has_grown(usage, &samples) => Change::Grown {
                own_ms: usage.wall_ms,
                increase_ms: usage.wall_ms - before.median_ms,
            },
            (usage, _) => Change::None { own_ms: usage.map(|usage| usage.wall_ms) },
        };
        JobComparison { name: name.clone(), before, change }
    }

    fn compare_removed(&self, name: &database::types::JobName) -> JobComparison {
        let before = Before::of(&self.samples(name));
        let saved_ms = before.map_or(0, |before| before.median_ms);
        JobComparison { name: name.clone(), before, change: Change::Removed { saved_ms } }
    }
}

fn has_grown(usage: Usage, samples: &[Usage]) -> bool {
    let used_more_cpu = usage.cpu_ms.is_none_or(|cpu| {
        samples.iter().filter_map(|sample| sample.cpu_ms).all(|sample| cpu > sample)
    });
    samples.len() >= SAMPLES_MIN
        && used_more_cpu
        && samples.iter().all(|sample| usage.wall_ms > sample.wall_ms)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Before {
    median_ms: i64,
    longest_ms: i64,
}

impl Before {
    fn of(samples: &[Usage]) -> Option<Self> {
        let mut walls: Vec<i64> = samples.iter().map(|sample| sample.wall_ms).collect();
        walls.sort_unstable();
        let longest_ms = *walls.last()?;
        let upper = walls[walls.len() / 2];
        let median_ms =
            if walls.len() % 2 == 1 { upper } else { walls[walls.len() / 2 - 1].midpoint(upper) };
        assert!(median_ms <= longest_ms);
        Some(Self { median_ms, longest_ms })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    None { own_ms: Option<i64> },
    New { own_ms: i64 },
    NewWithoutTime,
    Grown { own_ms: i64, increase_ms: i64 },
    Removed { saved_ms: i64 },
}

impl Change {
    const fn counted_ms(self) -> i64 {
        match self {
            Self::None { .. } | Self::NewWithoutTime => 0,
            Self::New { own_ms } => own_ms,
            Self::Grown { increase_ms, .. } => increase_ms,
            Self::Removed { saved_ms } => -saved_ms,
        }
    }

    const fn uncounted_ms(self) -> Option<i64> {
        match self {
            Self::None { own_ms } => own_ms,
            Self::New { .. } | Self::NewWithoutTime | Self::Grown { .. } | Self::Removed { .. } => {
                None
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct JobComparison {
    name: database::types::JobName,
    before: Option<Before>,
    change: Change,
}

impl JobComparison {
    fn row(&self) -> String {
        let (own, counts) = match self.change {
            Change::None { own_ms: None } => ("cached".to_owned(), "0".to_owned()),
            Change::None { own_ms: Some(own_ms) } => (minutes(own_ms), "0".to_owned()),
            Change::New { own_ms } => (minutes(own_ms), format!("**+{}** (new)", minutes(own_ms))),
            Change::NewWithoutTime => ("unknown".to_owned(), "unknown (new)".to_owned()),
            Change::Grown { own_ms, increase_ms } => {
                (minutes(own_ms), format!("**+{}**", minutes(increase_ms)))
            },
            Change::Removed { saved_ms } => {
                ("–".to_owned(), format!("−{} (removed)", minutes(saved_ms)))
            },
        };
        let (median, longest) = self.before.map_or_else(
            || ("–".to_owned(), "–".to_owned()),
            |before| (minutes(before.median_ms), minutes(before.longest_ms)),
        );
        format!("| `{}` | {own} | {median} | {longest} | {counts} |\n", self.name.as_str())
    }
}

const fn tenths_of_a_minute(ms: i64) -> i64 {
    assert!(ms >= 0);
    (ms + TENTH_OF_A_MINUTE_MS / 2) / TENTH_OF_A_MINUTE_MS
}

fn minutes(ms: i64) -> String {
    let tenths = tenths_of_a_minute(ms);
    format!("{}.{}", tenths / 10, tenths % 10)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Comparison {
    jobs: Vec<JobComparison>,
    pull_requests: usize,
}

impl Comparison {
    fn increase_ms(&self) -> i64 {
        self.jobs.iter().map(|job| job.change.counted_ms()).sum::<i64>().max(0)
    }

    fn jobs_without_time(&self) -> Vec<&str> {
        self.jobs
            .iter()
            .filter(|job| job.change == Change::NewWithoutTime)
            .map(|job| job.name.as_str())
            .collect()
    }

    const fn has_history(&self) -> bool {
        self.pull_requests >= REFERENCE_PULL_REQUESTS_MIN
    }

    fn exceeds(&self, max_increase: u32) -> bool {
        self.has_history() && tenths_of_a_minute(self.increase_ms()) > i64::from(max_increase) * 10
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    TooLittleHistory,
    WithinLimit,
    TimesUnknown,
    OverLimit,
    Accepted,
}

impl Verdict {
    const fn conclusion(self) -> crate::github::CheckRunConclusion {
        match self {
            Self::WithinLimit | Self::Accepted => crate::github::CheckRunConclusion::Success,
            Self::OverLimit => crate::github::CheckRunConclusion::Failure,
            Self::TooLittleHistory | Self::TimesUnknown => {
                crate::github::CheckRunConclusion::Neutral
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedReport {
    pub conclusion: crate::github::CheckRunConclusion,
    pub title: String,
    pub summary: String,
    pub text: Option<String>,
}

fn verdict(
    comparison: &Comparison,
    config: &project_config::MachineMinutesConfig,
    labels: &[String],
) -> Verdict {
    if !comparison.has_history() {
        Verdict::TooLittleHistory
    } else if comparison.exceeds(config.max_increase()) {
        if config.accepts(labels.iter().map(String::as_str)) {
            Verdict::Accepted
        } else {
            Verdict::OverLimit
        }
    } else if comparison.jobs_without_time().is_empty() {
        Verdict::WithinLimit
    } else {
        Verdict::TimesUnknown
    }
}

fn name_jobs(names: &[&str]) -> String {
    let quoted: Vec<String> =
        names.iter().take(NAMED_JOBS_MAX).map(|name| format!("`{name}`")).collect();
    let more = names.len().saturating_sub(NAMED_JOBS_MAX);
    if more == 0 { quoted.join(", ") } else { format!("{} and {more} more", quoted.join(", ")) }
}

fn render(
    comparison: &Comparison,
    config: &project_config::MachineMinutesConfig,
    labels: &[String],
) -> RenderedReport {
    let verdict = verdict(comparison, config, labels);
    let increase = minutes(comparison.increase_ms());
    let limit = config.max_increase();
    let label = config.accept_label();
    let pull_requests = comparison.pull_requests;
    let without_time = comparison.jobs_without_time();
    let (title, outcome) = match verdict {
        Verdict::TooLittleHistory => (
            "Too few merged pull requests to compare with".to_owned(),
            format!(
                "garimpo compares with the last merged pull requests that it ran. It found \
                 {pull_requests}, and needs {REFERENCE_PULL_REQUESTS_MIN}."
            ),
        ),
        Verdict::WithinLimit => (
            format!("+{increase} machine minutes, within the limit of {limit}"),
            format!(
                "This pull request adds about {increase} machine minutes to a run. The limit is \
                 {limit}."
            ),
        ),
        Verdict::TimesUnknown => (
            format!("+{increase} machine minutes, and new jobs with an unknown time"),
            format!(
                "This pull request adds about {increase} machine minutes to a run, and the limit \
                 is {limit}. It also adds {}, whose time garimpo doesn't know, because every \
                 result was already in a cache. Look at their cost before you merge.",
                name_jobs(&without_time),
            ),
        ),
        Verdict::OverLimit => (
            format!("+{increase} machine minutes, over the limit of {limit}"),
            format!(
                "This pull request adds about **{increase} machine minutes** to a run. The limit \
                 is {limit}. To accept the increase, add the label `{label}` to the pull request. \
                 This check then passes without a new run."
            ),
        ),
        Verdict::Accepted => (
            format!("+{increase} machine minutes, accepted by a label"),
            format!(
                "This pull request adds about {increase} machine minutes to a run. That is over \
                 the limit of {limit}, and the label `{label}` accepts it."
            ),
        ),
    };
    if verdict == Verdict::TooLittleHistory {
        return RenderedReport {
            conclusion: verdict.conclusion(),
            title,
            summary: outcome,
            text: None,
        };
    }
    let summary = format!(
        "{outcome}\n\n\
         A new job counts with its whole time. Another job counts only if it took longer, and used \
         more CPU, than in each of the last {pull_requests} merged pull requests. It then counts \
         with the difference from their median. A job that every one of them had, and this one \
         doesn't, counts as saved time. Cache hits, fuzzing and mutation testing don't count.\n\n\
         If fewer than {SAMPLES_MIN} of them built a job, garimpo also compares it with the \
         default branch's builds of the last {} days.",
        database::queries::machine_minutes::DEFAULT_BRANCH_LOOKBACK_DAYS,
    );
    let text = table(&comparison.jobs);
    assert!(summary.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
    assert!(text.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
    RenderedReport { conclusion: verdict.conclusion(), title, summary, text: Some(text) }
}

fn table(jobs: &[JobComparison]) -> String {
    let mut table = String::from(
        "Minutes per job:\n\n\
         | Job | This pull request | Median before | Longest before | Counts |\n\
         | --- | ---: | ---: | ---: | ---: |\n",
    );
    table.extend(jobs.iter().take(TABLE_ROWS_MAX).map(JobComparison::row));
    let more = jobs.len().saturating_sub(TABLE_ROWS_MAX);
    if more > 0 {
        use std::fmt::Write as _;
        write!(table, "\n{more} more jobs aren't shown.\n")
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
    }
    table
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub project: database::queries::ci_projects::Project,
    pub run: database::queries::ci_runs::RunRecord,
    pub pr_number: database::types::PositiveInteger,
    pub started_at: time::OffsetDateTime,
    pub finished_at: time::OffsetDateTime,
    pub existing_check_run_id: Option<database::types::PositiveBigint>,
    config: project_config::MachineMinutesConfig,
    comparison: Comparison,
}

impl Report {
    #[must_use]
    pub fn depends_on_labels(&self) -> bool {
        self.comparison.exceeds(self.config.max_increase())
    }

    #[must_use]
    pub fn render(&self, labels: &[String]) -> RenderedReport {
        assert!(labels.is_empty() || self.depends_on_labels());
        render(&self.comparison, &self.config, labels)
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadReportOutcome {
    Ready(Box<Report>),
    NothingToReport,
}

pub async fn load_report(
    connection: &mut database::ReadConnection<'_>,
    run_id: database::types::RunId,
) -> Result<LoadReportOutcome, database::Error> {
    let Some(context) =
        database::queries::ci_runs::get_run_check_context(connection, run_id).await?
    else {
        return Ok(LoadReportOutcome::NothingToReport);
    };
    let database::queries::ci_runs::RunCheckContext { project, run, jobs, .. } = context;
    let database::queries::ci_runs::RunLifecycle::Succeeded { started_at, finished_at } =
        run.lifecycle
    else {
        return Ok(LoadReportOutcome::NothingToReport);
    };
    let Some(pr_number) = run.trigger.pr_number() else {
        return Ok(LoadReportOutcome::NothingToReport);
    };
    let config = crate::github::load_project_config(connection, &project).await?;
    let Some(config) = config.and_then(|config| config.machine_minutes().cloned()) else {
        return Ok(LoadReportOutcome::NothingToReport);
    };
    let existing_check_run_id =
        database::queries::machine_minutes::get_check_run_id(connection, run_id).await?;
    let evidence = load_evidence(connection, &run, pr_number, &jobs).await?;
    Ok(LoadReportOutcome::Ready(Box::new(Report {
        project,
        run,
        pr_number,
        started_at,
        finished_at,
        existing_check_run_id,
        config,
        comparison: evidence.compare(),
    })))
}

async fn load_evidence(
    connection: &mut database::ReadConnection<'_>,
    run: &database::queries::ci_runs::RunRecord,
    pr_number: database::types::PositiveInteger,
    jobs: &[database::queries::ci_runs::JobRecord],
) -> Result<Evidence, database::Error> {
    let runs = database::queries::machine_minutes::list_finished_pull_request_runs(
        connection,
        run.project_id,
        run.id,
    )
    .await?;
    let own_runs: Vec<database::types::RunId> = runs
        .iter()
        .filter(|other| other.pr_number == pr_number)
        .map(|own| own.id)
        .take(OWN_RUNS_MAX)
        .collect();
    assert_eq!(own_runs.first(), Some(&run.id));
    let merged_runs = load_merged_runs(connection, run.project_id, pr_number, &runs).await?;
    let run_ids: Vec<database::types::RunId> =
        merged_runs.iter().flatten().chain(&own_runs).copied().collect();
    let builds = database::queries::machine_minutes::list_run_builds(connection, &run_ids).await?;
    let (own_builds, merged_builds): (Vec<_>, Vec<_>) =
        builds.into_iter().partition(|build| own_runs.contains(&build.run_id));

    let ci_jobs = || jobs.iter().filter(|job| database::types::JobKind::CI.contains(&job.kind));
    let ran = ci_jobs()
        .filter(|job| {
            !matches!(job.lifecycle, database::queries::ci_runs::JobLifecycle::Skipped { .. })
        })
        .map(|job| job.name.clone());
    let mut evidence = Evidence {
        present: ci_jobs().map(|job| job.name.clone()).collect(),
        own: usages_of_run(run.id, ran, &own_builds),
        merged: merged_runs
            .iter()
            .map(|runs| {
                usages_of_merged(merged_builds.iter().filter(|build| runs.contains(&build.run_id)))
            })
            .collect(),
        planned_in_merged: std::collections::BTreeSet::new(),
        default_branch: std::collections::BTreeMap::new(),
    };
    assert!(evidence.merged.len() <= REFERENCE_PULL_REQUESTS_MAX);
    if evidence.merged.len() < REFERENCE_PULL_REQUESTS_MIN {
        return Ok(evidence);
    }
    let merged_run_ids: Vec<database::types::RunId> =
        merged_runs.iter().flatten().copied().collect();
    let own_names: Vec<&database::types::JobName> = evidence.own.keys().collect();
    evidence.planned_in_merged = database::queries::machine_minutes::list_planned_names(
        connection,
        &merged_run_ids,
        &own_names,
    )
    .await?;
    let few_samples = evidence.names_with_few_samples();
    if few_samples.is_empty() {
        return Ok(evidence);
    }
    let built = database::queries::machine_minutes::list_default_branch_builds(
        connection,
        run.project_id,
        &few_samples,
    )
    .await?;
    let mut default_branch: std::collections::BTreeMap<_, Vec<Usage>> =
        std::collections::BTreeMap::new();
    for build in built {
        let usages = default_branch.entry(build.job_name).or_default();
        usages.extend(Usage::new(build.wall_time_ms, build.cpu_time_ms));
    }
    evidence.default_branch = default_branch;
    Ok(evidence)
}

async fn load_merged_runs(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    own_number: database::types::PositiveInteger,
    runs: &[database::queries::machine_minutes::PullRequestRun],
) -> Result<Vec<Vec<database::types::RunId>>, database::Error> {
    let numbers: std::collections::BTreeSet<database::types::PositiveInteger> =
        runs.iter().map(|run| run.pr_number).filter(|&number| number != own_number).collect();
    let merged =
        database::queries::machine_minutes::list_merged(connection, project_id, &numbers).await?;
    let mut seen = std::collections::BTreeSet::new();
    let newest_first = runs
        .iter()
        .map(|run| run.pr_number)
        .filter(|&number| merged.contains(&number) && seen.insert(number));
    Ok(newest_first
        .filter_map(|number| {
            let newest: Vec<_> = runs
                .iter()
                .filter(|run| run.pr_number == number)
                .take(RUNS_PER_PULL_REQUEST_MAX)
                .collect();
            newest
                .iter()
                .any(|run| run.state == database::types::RunState::Succeeded)
                .then(|| newest.iter().map(|run| run.id).collect())
        })
        .take(REFERENCE_PULL_REQUESTS_MAX)
        .collect())
}

#[cfg(test)]
mod tests {
    const MINUTE_MS: i64 = 60_000;

    fn name(raw: &str) -> database::types::JobName {
        database::types::JobName::try_from(raw).unwrap()
    }

    fn usage(wall_minutes: i64, cpu_minutes: i64) -> crate::machine_minutes::Usage {
        crate::machine_minutes::Usage {
            wall_ms: wall_minutes * MINUTE_MS,
            cpu_ms: Some(cpu_minutes * MINUTE_MS),
        }
    }

    fn jobs(
        jobs: &[(&str, Option<crate::machine_minutes::Usage>)],
    ) -> crate::machine_minutes::JobUsages {
        jobs.iter().map(|&(job, usage)| (name(job), usage)).collect()
    }

    fn evidence(
        own: &[(&str, Option<crate::machine_minutes::Usage>)],
        merged: &[&[(&str, Option<crate::machine_minutes::Usage>)]],
    ) -> crate::machine_minutes::Evidence {
        crate::machine_minutes::Evidence {
            present: own.iter().map(|&(job, _)| name(job)).collect(),
            own: jobs(own),
            merged: merged.iter().map(|usages| jobs(usages)).collect(),
            planned_in_merged: merged
                .iter()
                .flat_map(|usages| usages.iter().map(|&(job, _)| name(job)))
                .collect(),
            default_branch: std::collections::BTreeMap::new(),
        }
    }

    fn change_of(
        comparison: &crate::machine_minutes::Comparison,
        job: &str,
    ) -> crate::machine_minutes::Change {
        comparison.jobs.iter().find(|found| found.name.as_str() == job).unwrap().change
    }

    fn unchanged(own_minutes: Option<i64>) -> crate::machine_minutes::Change {
        crate::machine_minutes::Change::None { own_ms: own_minutes.map(|own| own * MINUTE_MS) }
    }

    fn grown(own_minutes: i64, increase_minutes: i64) -> crate::machine_minutes::Change {
        crate::machine_minutes::Change::Grown {
            own_ms: own_minutes * MINUTE_MS,
            increase_ms: increase_minutes * MINUTE_MS,
        }
    }

    fn config(keys: &str) -> project_config::MachineMinutesConfig {
        let raw = format!(
            "[project]\nslug = \"garimpo\"\nrepo_url = \"https://github.com/lorenzolfm/garimpo\"\n\
             default_branch = \"main\"\n[[fuzz_targets]]\nname = \"t\"\n\
             image = \"ghcr.io/org/a:main\"\nbinary = \"/targets/t\"\n\
             default_duration_seconds = 60\ncpu_millicores = 500\nmemory_mib = 256\n\
             [machine_minutes]\n{keys}\n"
        );
        project_config::parse(&raw).unwrap().machine_minutes().unwrap().clone()
    }

    #[test]
    fn new_vm_checks_on_a_mostly_cached_pull_request_go_over_the_limit() {
        let before = [
            ("test", Some(usage(12, 90))),
            ("clippy", Some(usage(6, 40))),
            ("fmtNix", Some(usage(1, 1))),
        ];
        let comparison = evidence(
            &[
                ("test", None),
                ("clippy", None),
                ("fmtNix", None),
                ("quickstart", Some(usage(8, 20))),
                ("quickstartFlags", Some(usage(5, 9))),
            ],
            &[&before, &before, &before],
        )
        .compare();
        assert_eq!(
            change_of(&comparison, "quickstart"),
            crate::machine_minutes::Change::New { own_ms: 8 * MINUTE_MS }
        );
        assert_eq!(change_of(&comparison, "test"), unchanged(None));
        assert_eq!(comparison.increase_ms(), 13 * MINUTE_MS);

        let config = config("");
        let report = crate::machine_minutes::render(&comparison, &config, &[]);
        assert_eq!(report.conclusion, crate::github::CheckRunConclusion::Failure);
        assert_eq!(report.title, "+13.0 machine minutes, over the limit of 10");
        assert!(report.summary.contains("add the label `ci-cost-increase`"), "{}", report.summary);
        let text = report.text.unwrap();
        let rows: Vec<&str> = text.lines().skip(4).collect();
        assert_eq!(
            rows,
            [
                "| `quickstart` | 8.0 | – | – | **+8.0** (new) |",
                "| `quickstartFlags` | 5.0 | – | – | **+5.0** (new) |",
                "| `clippy` | cached | 6.0 | 6.0 | 0 |",
                "| `fmtNix` | cached | 1.0 | 1.0 | 0 |",
                "| `test` | cached | 12.0 | 12.0 | 0 |",
            ]
        );

        let accepted = crate::machine_minutes::render(
            &comparison,
            &config,
            &["bug".to_owned(), "CI-cost-increase".to_owned()],
        );
        assert_eq!(accepted.conclusion, crate::github::CheckRunConclusion::Success);
        assert_eq!(accepted.title, "+13.0 machine minutes, accepted by a label");
    }

    #[test]
    fn a_known_job_counts_only_when_its_wall_and_cpu_time_pass_every_sample() {
        let before = [
            &[("test", Some(usage(4, 30)))][..],
            &[("test", Some(usage(6, 40)))],
            &[("test", Some(usage(11, 35)))],
        ];
        let counted = |own| {
            let comparison = evidence(&[("test", own)], &before).compare();
            change_of(&comparison, "test")
        };
        assert_eq!(counted(Some(usage(30, 41))), grown(30, 24));
        assert_eq!(counted(Some(usage(30, 40))), unchanged(Some(30)));
        assert_eq!(counted(Some(usage(11, 90))), unchanged(Some(11)));
        assert_eq!(counted(None), unchanged(None));
        let without_cpu =
            Some(crate::machine_minutes::Usage { wall_ms: 30 * MINUTE_MS, cpu_ms: None });
        assert_eq!(counted(without_cpu), grown(30, 24));

        let two =
            evidence(&[("test", Some(usage(30, 90)))], &[before[0], before[1], &[]]).compare();
        assert_eq!(change_of(&two, "test"), unchanged(Some(30)));
    }

    #[test]
    fn a_job_that_every_merged_pull_request_had_is_credited_when_it_goes_away() {
        let before = [("unit", Some(usage(5, 9))), ("integration", Some(usage(9, 20)))];
        let rare = [
            ("unit", Some(usage(5, 9))),
            ("integration", Some(usage(9, 20))),
            ("rare", Some(usage(7, 7))),
        ];
        let merged_checks =
            evidence(&[("test", Some(usage(20, 40)))], &[&before, &before, &rare]).compare();
        assert_eq!(
            change_of(&merged_checks, "integration"),
            crate::machine_minutes::Change::Removed { saved_ms: 9 * MINUTE_MS }
        );
        assert!(merged_checks.jobs.iter().all(|job| job.name.as_str() != "rare"));
        assert_eq!(merged_checks.increase_ms(), 6 * MINUTE_MS);

        let mut skipped = evidence(&[("unit", Some(usage(1, 1)))], &[&before, &before, &before]);
        skipped.present.insert(name("integration"));
        assert_eq!(skipped.compare().jobs.len(), 1);

        let fewer = evidence(&[], &[&before, &before, &before]).compare();
        assert_eq!(fewer.increase_ms(), 0);
    }

    #[test]
    fn a_new_job_without_a_time_and_too_little_history_are_neutral() {
        let before = [("test", Some(usage(4, 30)))];
        let own = [("test", None), ("quickstart", None)];
        let unknown = evidence(&own, &[&before, &before, &before]).compare();
        let report = crate::machine_minutes::render(&unknown, &config(""), &[]);
        assert_eq!(report.conclusion, crate::github::CheckRunConclusion::Neutral);
        assert_eq!(report.title, "+0.0 machine minutes, and new jobs with an unknown time");
        assert!(report.summary.contains("It also adds `quickstart`"), "{}", report.summary);
        assert!(
            report.text.unwrap().contains("| `quickstart` | unknown | – | – | unknown (new) |")
        );

        let own = [("quickstart", Some(usage(90, 90)))];
        let short = evidence(&own, &[&before, &before]).compare();
        assert!(!short.exceeds(1));
        let report = crate::machine_minutes::render(&short, &config(""), &[]);
        assert_eq!(report.conclusion, crate::github::CheckRunConclusion::Neutral);
        assert_eq!(report.title, "Too few merged pull requests to compare with");
        assert_eq!(report.text, None);
    }

    #[test]
    fn default_branch_builds_fill_in_for_jobs_that_few_merged_pull_requests_built() {
        let before = [("test", None)];
        let mut evidence = evidence(
            &[("test", Some(usage(30, 90))), ("old", Some(usage(9, 9)))],
            &[&before, &before, &before],
        );
        assert_eq!(evidence.names_with_few_samples(), [&name("old"), &name("test")]);
        evidence
            .default_branch
            .insert(name("test"), vec![usage(4, 30), usage(6, 40), usage(5, 35)]);
        evidence.default_branch.insert(name("old"), vec![usage(8, 9)]);
        let comparison = evidence.compare();
        assert_eq!(change_of(&comparison, "test"), grown(30, 25));
        assert_eq!(change_of(&comparison, "old"), unchanged(Some(9)));
    }

    #[test]
    fn the_limit_compares_what_the_check_shows() {
        let before = [("test", Some(usage(4, 30)))];
        let with_new = |wall_ms| {
            let new = Some(crate::machine_minutes::Usage { wall_ms, cpu_ms: None });
            evidence(&[("new", new)], &[&before, &before, &before]).compare()
        };
        let removed = 4 * MINUTE_MS;
        assert!(!with_new(removed + 10 * MINUTE_MS + 2_999).exceeds(10));
        assert!(with_new(removed + 10 * MINUTE_MS + 3_000).exceeds(10));
        assert_eq!(crate::machine_minutes::minutes(10 * MINUTE_MS + 3_000), "10.1");
        assert_eq!(crate::machine_minutes::minutes(0), "0.0");
    }

    fn build(
        run_id: i64,
        job: &str,
        derivation: Option<&str>,
        wall_minutes: Option<i64>,
    ) -> database::queries::machine_minutes::JobBuild {
        database::queries::machine_minutes::JobBuild {
            run_id: database::types::RunId::try_from(run_id).unwrap(),
            job_name: name(job),
            drv_path: derivation.map(str::to_owned),
            from_cache: wall_minutes.is_none(),
            wall_time_ms: Some(
                database::types::PositiveBigint::try_from(
                    wall_minutes.map_or(500, |m| m * MINUTE_MS),
                )
                .unwrap(),
            ),
            cpu_time_ms: None,
        }
    }

    #[test]
    fn a_cache_hit_takes_the_time_of_the_same_derivation_in_an_earlier_run() {
        let builds = [
            build(3, "same", Some("a.drv"), None),
            build(3, "reverted", Some("main.drv"), None),
            build(3, "rebuilt", Some("new.drv"), Some(2)),
            build(3, "step", None, Some(4)),
            build(1, "same", Some("a.drv"), Some(7)),
            build(1, "reverted", Some("slow.drv"), Some(20)),
            build(1, "rebuilt", Some("slow.drv"), Some(20)),
            build(1, "step", None, Some(20)),
            build(1, "gone", Some("gone.drv"), Some(20)),
        ];
        let run_id = database::types::RunId::try_from(3).unwrap();
        let names = ["same", "reverted", "rebuilt", "step", "refused"].map(name);
        let usages = crate::machine_minutes::usages_of_run(run_id, names.into_iter(), &builds);
        let walls: Vec<(&str, Option<i64>)> = usages
            .iter()
            .map(|(job, usage)| (job.as_str(), usage.map(|usage| usage.wall_ms / MINUTE_MS)))
            .collect();
        assert_eq!(
            walls,
            [
                ("rebuilt", Some(2)),
                ("refused", None),
                ("reverted", None),
                ("same", Some(7)),
                ("step", Some(4)),
            ]
        );
    }

    #[test]
    fn a_merged_pull_request_gives_its_longest_build_of_each_job() {
        let builds = [
            build(3, "test", Some("a.drv"), None),
            build(2, "test", Some("a.drv"), Some(5)),
            build(1, "test", Some("b.drv"), Some(3)),
            build(3, "cached", Some("c.drv"), None),
        ];
        let usages = crate::machine_minutes::usages_of_merged(builds.iter());
        assert_eq!(usages[&name("test")].unwrap().wall_ms, 5 * MINUTE_MS);
        assert_eq!(usages[&name("cached")], None);
    }

    #[test]
    fn long_reports_stay_inside_the_check_run_limits() {
        let long = |index: usize| format!("{index:03}-{}", "x".repeat(124));
        let own: Vec<_> = (0..512).map(|index| (long(index), None)).collect();
        let own: Vec<_> = own.iter().map(|(job, usage)| (job.as_str(), *usage)).collect();
        let before = [("test", Some(usage(4, 30)))];
        let comparison = evidence(&own, &[&before, &before, &before]).compare();
        let report = crate::machine_minutes::render(&comparison, &config(""), &[]);
        assert!(report.summary.contains(" and 502 more"), "{}", report.summary);
        let text = report.text.unwrap();
        assert!(text.ends_with("\n463 more jobs aren't shown.\n"), "{text}");
        assert!(text.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
    }

    #[test]
    fn only_label_changes_of_pull_requests_are_label_changes() {
        for action in ["labeled", "unlabeled"] {
            assert!(crate::machine_minutes::is_label_change("pull_request", Some(action)));
            assert!(!crate::machine_minutes::is_label_change("issues", Some(action)));
        }
        assert!(!crate::machine_minutes::is_label_change("pull_request", Some("closed")));
        assert!(!crate::machine_minutes::is_label_change("pull_request", None));
    }

    #[test]
    fn the_message_keeps_its_run() {
        let run_id = database::types::RunId::try_from(42).unwrap();
        let message = crate::github::ReportCheckRun::machine_minutes(run_id);
        let wire = serde_json::to_value(message).unwrap();
        let field = crate::github::MACHINE_MINUTES_RUN_FIELD;
        assert_eq!(wire, serde_json::json!({ field: 42, "stage": "completed" }));
        let read = serde_json::from_value::<crate::github::ReportCheckRun>;
        assert_eq!(read(wire).unwrap(), message);
        for bad in [
            serde_json::json!({ field: 0, "stage": "completed" }),
            serde_json::json!({ field: 42, "stage": "queued" }),
            serde_json::json!({ field: 42, "run_id": 42, "stage": "completed" }),
        ] {
            read(bad).unwrap_err();
        }
    }
}
