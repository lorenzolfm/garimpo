pub mod suggest;
pub(crate) mod wording;

pub const BASELINE_DAYS_DEFAULT: u16 = 30;
pub const BASELINE_DAYS_MAX: u16 = 365;
pub const WEEKLY_RECHECK_DAYS: i64 = 7;
pub const REFLECT_TRANSACTIONS_MAX: u16 = 4;
const PENDING_EVALUATIONS_MAX: u16 = 2 * database::queries::insights::REFLECT_BATCH_MAX;
const ISSUE_FETCH_CONCURRENCY_MAX: usize = 8;

const _: () = assert!(BASELINE_DAYS_DEFAULT >= 1);
const _: () = assert!(BASELINE_DAYS_DEFAULT <= BASELINE_DAYS_MAX);
const _: () = assert!(WEEKLY_RECHECK_DAYS == 7);
const _: () = assert!(REFLECT_TRANSACTIONS_MAX == 4);
const _: () = assert!(PENDING_EVALUATIONS_MAX == 256);
const _: () = assert!(ISSUE_FETCH_CONCURRENCY_MAX >= 1);
const _: () = assert!(
    database::types::insights::INSIGHT_PROJECTS_MAX
        <= database::queries::performance::BATCH_WINDOW_PROJECTS_MAX
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaselineDaysError;

impl std::fmt::Display for BaselineDaysError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "baseline_days must be in 1..={BASELINE_DAYS_MAX}")
    }
}

impl std::error::Error for BaselineDaysError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaselineDays(u16);

impl BaselineDays {
    pub const DEFAULT: Self = Self(BASELINE_DAYS_DEFAULT);

    pub fn try_new(days: u16) -> Result<Self, BaselineDaysError> {
        if !(1..=BASELINE_DAYS_MAX).contains(&days) {
            return Err(BaselineDaysError);
        }
        Ok(Self(days))
    }

    #[must_use]
    pub const fn days(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueState {
    Open,
    Closed { closed_at: time::OffsetDateTime },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueFetchError(String);

impl IssueFetchError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for IssueFetchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for IssueFetchError {}

pub trait IssueStatusFetcher: Send + Sync + 'static {
    fn fetch_issue_state<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<IssueState, IssueFetchError>> + Send + 'a>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedIssue {
    pub number: database::types::PositiveInteger,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueOpenError {
    Refused(String),
    Unconfirmed(String),
}

impl std::fmt::Display for IssueOpenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Refused(message) | Self::Unconfirmed(message)) = self;
        formatter.write_str(message)
    }
}

impl std::error::Error for IssueOpenError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueAnswer<'a> {
    Comment(&'a str),
    Reopen,
}

pub type Answering<'a> =
    std::pin::Pin<Box<dyn Future<Output = Result<(), IssueOpenError>> + Send + 'a>>;

pub trait IssueOpener: Send + Sync + 'static {
    fn details_base_url(&self) -> Option<&str> {
        None
    }

    fn open_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        title: &'a str,
        body: &'a str,
        labels: &'a [String],
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<OpenedIssue, IssueOpenError>> + Send + 'a>>;

    fn answer_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
        answer: IssueAnswer<'a>,
    ) -> Answering<'a>;
}

#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum HandoffInsightOutcome {
    Filed {
        insight: Box<database::queries::insights::Insight>,
        issue_number: database::types::PositiveInteger,
        issue_url: String,
    },
    NotFound,
    NotOpenOrAlreadyFiled,
    InvalidOptionIndex,
    GithubNotConfigured,
    GithubError(String),
}

#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum DismissInsightOutcome {
    Dismissed(Box<database::queries::insights::Insight>),
    NotOpen,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateInsightInput {
    pub project_slug: database::types::ProjectSlug,
    pub target: database::types::insights::InsightTarget,
    pub title: database::types::insights::InsightTitle,
    pub action: database::types::insights::InsightAction,
    pub github_issue_number: Option<database::types::PositiveInteger>,
    pub baseline_days: BaselineDays,
    pub threshold_ratio: database::types::insights::ThresholdRatio,
    pub reflect_window_days: database::types::insights::ReflectWindowDays,
    pub reflect_min_runs: database::types::insights::ReflectMinRuns,
}

#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum CreateInsightOutcome {
    Created(Box<database::queries::insights::Insight>),
    ProjectNotFound,
}

#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum ListProjectInsightsOutcome {
    Listed(Vec<database::queries::insights::Insight>),
    ProjectNotFound,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReflectSummary {
    pub started_tracking: u32,
    pub evaluated: u32,
    pub rechecked: u32,
    pub regressed: u32,
    pub fetch_errors: u32,
}

#[must_use]
pub fn evaluate_against_baseline(
    baseline: database::types::insights::MetricValue,
    result: database::types::insights::MetricValue,
    threshold: database::types::insights::ThresholdRatio,
) -> database::types::insights::InsightOutcomeState {
    assert_eq!(baseline.metric(), result.metric());
    let metric = baseline.metric();
    let b = baseline.get();
    let r = result.get();
    let t = threshold.get();
    assert!(t > 0.0);
    if b == 0.0 {
        let regressed = if metric.is_ratio() { r >= t } else { r > 0.0 };
        return if regressed {
            database::types::insights::InsightOutcomeState::Worse
        } else {
            database::types::insights::InsightOutcomeState::NoChange
        };
    }
    let delta = b * t;
    if b - r >= delta {
        database::types::insights::InsightOutcomeState::Improved
    } else if r - b >= delta {
        database::types::insights::InsightOutcomeState::Worse
    } else {
        database::types::insights::InsightOutcomeState::NoChange
    }
}

#[must_use]
pub fn evaluate_weekly_recheck(
    current: database::types::insights::InsightOutcomeState,
    baseline: database::types::insights::MetricValue,
    previous_result: database::types::insights::MetricValue,
    recent_result: database::types::insights::MetricValue,
    threshold: database::types::insights::ThresholdRatio,
) -> database::types::insights::InsightOutcomeState {
    assert_eq!(baseline.metric(), previous_result.metric());
    assert_eq!(baseline.metric(), recent_result.metric());
    if current == database::types::insights::InsightOutcomeState::Worse {
        return database::types::insights::InsightOutcomeState::Worse;
    }
    let vs_baseline = evaluate_against_baseline(baseline, recent_result, threshold);
    if vs_baseline == database::types::insights::InsightOutcomeState::Worse {
        return database::types::insights::InsightOutcomeState::Worse;
    }
    if current == database::types::insights::InsightOutcomeState::Improved
        && vs_baseline != database::types::insights::InsightOutcomeState::Improved
    {
        let vs_previous = evaluate_against_baseline(previous_result, recent_result, threshold);
        if vs_previous == database::types::insights::InsightOutcomeState::Worse {
            return database::types::insights::InsightOutcomeState::Worse;
        }
    }
    assert!(current.allows_recheck_transition(current));
    current
}

async fn measure_mutation_cluster_on_connection(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    fingerprint: Option<&database::types::insights::InsightFingerprint>,
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> Result<crate::performance::TargetMeasurement, database::Error> {
    assert!(window_end >= window_start);
    let jobs = database::queries::runs::completed_mutation_jobs_in_window(
        connection,
        project_id,
        window_start,
        window_end,
    )
    .await?;
    if jobs.is_empty() {
        return Ok(crate::performance::TargetMeasurement::NoSamples);
    }
    let priority_config = database::queries::projects::get_by_id(connection, project_id)
        .await?
        .as_ref()
        .map_or_default(crate::mutants::PriorityConfig::from_project_row);
    let required_target_ids: Vec<database::types::TargetId> =
        database::queries::projects::list_targets_for_project(connection, project_id)
            .await?
            .into_iter()
            .filter(|target| target.enabled && target.kind == database::types::JobKind::Mutation)
            .map(|target| target.id)
            .collect();
    let aggregated =
        crate::mutants::aggregate_mutation_jobs(connection, &jobs, &required_target_ids).await?;
    if aggregated.evaluated_reports == 0 {
        return Ok(crate::performance::TargetMeasurement::NoSamples);
    }

    let clustered = crate::mutants::cluster_survivors(
        &aggregated.missed_mutants,
        &std::collections::BTreeSet::new(),
        &priority_config,
    );
    let remaining_survivors = if let Some(fp) = fingerprint {
        if let Some(found) = clustered.actionable.iter().find(|cluster| cluster.fingerprint == *fp)
        {
            found.survivor_count
        } else {
            if !aggregated.complete_cycle {
                return Ok(crate::performance::TargetMeasurement::NoSamples);
            }
            0
        }
    } else {
        if !aggregated.complete_cycle {
            return Ok(crate::performance::TargetMeasurement::NoSamples);
        }
        clustered.actionable_survivor_count
    };
    let value = database::types::insights::MetricValue::try_new(
        database::types::insights::InsightMetric::MutationClusterSurvivors,
        f64::from(remaining_survivors),
    )
    .unwrap_or_else(|_| unreachable!("u32 fits non-negative finite MutationClusterSurvivors"));
    let sample_count = database::types::NonNegativeInteger::try_from(
        i32::try_from(aggregated.evaluated_reports).unwrap_or(i32::MAX),
    )
    .unwrap_or_else(|_| unreachable!("positive capped i32 fits NonNegativeInteger"));
    Ok(crate::performance::TargetMeasurement::Measured { value, sample_count })
}

#[derive(Default)]
struct MeasurementCache {
    insight_project_ids: Option<Vec<database::types::ProjectId>>,
    workers: Option<Vec<database::queries::performance::PerformanceWorker>>,
}

impl MeasurementCache {
    async fn insight_project_ids(
        &mut self,
        connection: &mut database::ReadConnection<'_>,
    ) -> Result<&[database::types::ProjectId], database::Error> {
        if self.insight_project_ids.is_none() {
            let projects =
                database::queries::ci_projects::list_insight_projects(connection).await?;
            self.insight_project_ids = Some(projects.into_iter().map(|p| p.id).collect());
        }
        Ok(self.insight_project_ids.as_deref().unwrap_or_else(|| unreachable!()))
    }

    async fn workers(
        &mut self,
        connection: &mut database::ReadConnection<'_>,
    ) -> Result<&[database::queries::performance::PerformanceWorker], database::Error> {
        if self.workers.is_none() {
            let workers =
                database::queries::performance::list_workers_for_performance(connection).await?;
            self.workers = Some(workers);
        }
        Ok(self.workers.as_deref().unwrap_or_else(|| unreachable!()))
    }
}

enum MeasurementProjects<'a> {
    Single([database::types::ProjectId; 1]),
    Fleet(&'a [database::types::ProjectId]),
}

impl MeasurementProjects<'_> {
    fn as_slice(&self) -> &[database::types::ProjectId] {
        match self {
            Self::Single(ids) => ids,
            Self::Fleet(ids) => ids,
        }
    }
}

async fn measurement_projects<'a>(
    connection: &mut database::ReadConnection<'_>,
    owner: database::types::ProjectId,
    fingerprint: Option<&database::types::insights::InsightFingerprint>,
    cache: &'a mut MeasurementCache,
) -> Result<MeasurementProjects<'a>, database::Error> {
    if fingerprint.is_some_and(|fp| fp.as_str() == database::queries::insights::FLEET_QUEUE) {
        Ok(MeasurementProjects::Fleet(cache.insight_project_ids(connection).await?))
    } else {
        Ok(MeasurementProjects::Single([owner]))
    }
}

async fn count_completed_runs(
    connection: &mut database::ReadConnection<'_>,
    owner: database::types::ProjectId,
    fingerprint: Option<&database::types::insights::InsightFingerprint>,
    since: time::OffsetDateTime,
    until: time::OffsetDateTime,
    cache: &mut MeasurementCache,
) -> Result<u64, database::Error> {
    let projects = measurement_projects(connection, owner, fingerprint, cache).await?;
    let counts = database::queries::performance::count_completed_projects_runs_in_window(
        connection,
        projects.as_slice(),
        since,
        until,
    )
    .await?;
    Ok(counts.into_values().sum())
}

pub(crate) async fn measure_until(
    connection: &mut database::ReadConnection<'_>,
    insight: &database::queries::insights::Insight,
    until: time::OffsetDateTime,
) -> Result<Option<database::types::insights::MetricValue>, database::Error> {
    let since = until - insight.reflect_window_days.duration();
    let (project_id, fingerprint) = (insight.project_id, insight.fingerprint.as_ref());
    let mut cache = MeasurementCache::default();
    let runs =
        count_completed_runs(connection, project_id, fingerprint, since, until, &mut cache).await?;
    if runs < u64::from(insight.reflect_min_runs.runs()) {
        return Ok(None);
    }
    let target = &insight.target;
    let measured = measure_target_on_connection(
        connection,
        project_id,
        fingerprint,
        target,
        since,
        until,
        &mut cache,
    );
    Ok(match measured.await? {
        crate::performance::TargetMeasurement::Measured { value, .. } => Some(value),
        crate::performance::TargetMeasurement::NoSamples => None,
    })
}

async fn measure_target_on_connection(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    fingerprint: Option<&database::types::insights::InsightFingerprint>,
    target: &database::types::insights::InsightTarget,
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
    cache: &mut MeasurementCache,
) -> Result<crate::performance::TargetMeasurement, database::Error> {
    assert!(window_end >= window_start);
    let metric = target.metric();
    if metric == database::types::insights::InsightMetric::MutationClusterSurvivors {
        return measure_mutation_cluster_on_connection(
            connection,
            project_id,
            fingerprint,
            window_start,
            window_end,
        )
        .await;
    }
    if fingerprint.is_some_and(|fp| fp.as_str() == database::queries::insights::FLEET_QUEUE) {
        let projects = measurement_projects(connection, project_id, fingerprint, cache).await?;
        let jobs_by_project = database::queries::performance::list_projects_jobs_in_window(
            connection,
            projects.as_slice(),
            database::types::JobKinds::from_const(database::types::JobKind::ALL),
            window_start,
            window_end,
        )
        .await?;
        let mut waits = Vec::new();
        let mut runs = std::collections::BTreeSet::new();
        for jobs in jobs_by_project.values() {
            for (_, job, seconds) in crate::performance::compute_queue_wait_samples(jobs) {
                waits.push(seconds);
                runs.insert(job.run_id);
            }
        }
        let Some(p95) = crate::performance::percentile(&waits, 0.95) else {
            return Ok(crate::performance::TargetMeasurement::NoSamples);
        };
        return Ok(crate::performance::TargetMeasurement::Measured {
            value: database::types::insights::MetricValue::try_new(metric, p95)
                .unwrap_or_else(|_| unreachable!("queue duration is finite and non-negative")),
            sample_count: database::types::NonNegativeInteger::try_from(
                i32::try_from(runs.len()).unwrap_or(i32::MAX),
            )
            .unwrap_or_else(|_| unreachable!("run count is non-negative")),
        });
    }
    if let Some(card) = fingerprint.and_then(suggest::fuzzing::FuzzCard::of) {
        return suggest::fuzzing::measure(
            connection,
            project_id,
            card,
            target,
            window_start,
            window_end,
        )
        .await;
    }
    if let Some(card) = fingerprint.and_then(suggest::fuzz_trends::TrendCard::of) {
        return suggest::fuzz_trends::measure(
            connection,
            project_id,
            card,
            metric,
            window_start,
            window_end,
        )
        .await;
    }
    let needs_runs = matches!(
        metric,
        database::types::insights::InsightMetric::RunDurationP50
            | database::types::insights::InsightMetric::RunDurationP95
    );
    let needs_worker_slices = metric == database::types::insights::InsightMetric::WorkerUtilisation;
    let needs_jobs = !needs_runs && !needs_worker_slices;
    let needs_workers = needs_worker_slices
        || matches!(target.scope(), database::types::insights::InsightScope::Machine(_));

    let runs = if needs_runs {
        database::queries::performance::list_project_runs_in_window(
            connection,
            project_id,
            window_start,
            window_end,
        )
        .await?
    } else {
        Vec::new()
    };
    let jobs = if needs_jobs {
        database::queries::performance::list_project_jobs_in_window(
            connection,
            project_id,
            window_start,
            window_end,
        )
        .await?
    } else {
        Vec::new()
    };
    let workers: &[database::queries::performance::PerformanceWorker] =
        if needs_workers { cache.workers(connection).await? } else { &[] };
    let worker_slices = if needs_worker_slices {
        let database::types::insights::InsightScope::Machine(machine_name) = target.scope() else {
            unreachable!("InsightTarget ensures WorkerUtilisation has Machine scope");
        };
        let matching_ids: Vec<database::types::WorkerId> = workers
            .iter()
            .filter(|worker| worker.name.as_str() == machine_name.as_str())
            .map(|worker| worker.id)
            .collect();
        database::queries::performance::list_worker_jobs_in_window(
            connection,
            &matching_ids,
            window_start,
            window_end,
        )
        .await?
    } else {
        Vec::new()
    };
    Ok(crate::performance::compute_target_metric(
        target,
        &runs,
        &jobs,
        workers,
        &worker_slices,
        window_start,
        window_end,
    ))
}

pub async fn create_insight_for_project(
    pool: &database::Pool,
    input: &CreateInsightInput,
) -> Result<CreateInsightOutcome, database::Error> {
    let cloned = input.clone();
    pool.write(async move |connection| {
        let Some(project) =
            database::queries::ci_projects::find_project_by_slug(connection, &cloned.project_slug)
                .await?
        else {
            return Ok(CreateInsightOutcome::ProjectNotFound);
        };
        let window_end = connection.now().get();
        let window_start =
            window_end - time::Duration::days(i64::from(cloned.baseline_days.days()));
        let mut cache = MeasurementCache::default();
        let (baseline_value, baseline_sample_count) = match measure_target_on_connection(
            connection,
            project.id,
            None,
            &cloned.target,
            window_start,
            window_end,
            &mut cache,
        )
        .await?
        {
            crate::performance::TargetMeasurement::Measured { value, sample_count } => {
                (value, sample_count)
            },
            crate::performance::TargetMeasurement::NoSamples => {
                let zero =
                    database::types::insights::MetricValue::try_new(cloned.target.metric(), 0.0)
                        .unwrap_or_else(|_| unreachable!("0.0 is valid for every InsightMetric"));
                let zero_samples = database::types::NonNegativeInteger::try_from(0)
                    .unwrap_or_else(|_| unreachable!("0 fits NonNegativeInteger"));
                (zero, zero_samples)
            },
        };
        let new_insight = database::queries::insights::NewInsight {
            project_id: project.id,
            signal_kind: cloned.target.metric().default_signal_kind(),
            fingerprint: None,
            target: cloned.target.clone(),
            title: cloned.title.clone(),
            summary: None,
            action: cloned.action.clone(),
            evidence: database::types::insights::InsightEvidence::default(),
            options: database::types::insights::InsightOptions::empty(),
            expected_impact: None,
            confidence: database::types::insights::InsightConfidence::DEFAULT,
            rank_score: database::types::insights::InsightRankScore::ZERO,
            baseline_value,
            baseline_window_start: window_start,
            baseline_window_end: window_end,
            baseline_sample_count,
            threshold_ratio: cloned.threshold_ratio,
            reflect_window_days: cloned.reflect_window_days,
            reflect_min_runs: cloned.reflect_min_runs,
            github_issue_number: cloned.github_issue_number,
        };
        let created = database::queries::insights::create_insight(connection, &new_insight).await?;
        Ok(CreateInsightOutcome::Created(Box::new(created)))
    })
    .await
}

pub async fn list_insights(
    pool: &database::Pool,
    project_id: Option<database::types::ProjectId>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::insights::Insight>, database::Error> {
    pool.read(async move |connection| {
        database::queries::insights::list_insights(connection, project_id, limit).await
    })
    .await
}

pub async fn list_insights_filtered(
    pool: &database::Pool,
    project_id: Option<database::types::ProjectId>,
    signal_kind: Option<database::types::insights::InsightSignalKind>,
    include_history: bool,
    focus_id: Option<database::types::InsightId>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::insights::Insight>, database::Error> {
    let listing = if include_history {
        database::queries::insights::InsightListing::History
    } else {
        database::queries::insights::InsightListing::Current
    };
    pool.read(async move |connection| {
        database::queries::insights::list_insights_filtered(
            connection,
            project_id,
            signal_kind,
            listing,
            focus_id,
            limit,
        )
        .await
    })
    .await
}

fn escape_markdown_link_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for ch in label.chars() {
        if matches!(ch, '[' | ']' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn format_evidence_reference(link: &str, label: &str, details_base_url: Option<&str>) -> String {
    let resolved = if link.starts_with('/') {
        let Some(console) =
            details_base_url.and_then(|raw| crate::console::ConsoleUrl::parse(raw).ok())
        else {
            return format!("- Reference: `{link}`");
        };
        console.join(link)
    } else {
        link.to_owned()
    };
    let safe_label = escape_markdown_link_label(label);
    let safe_url = resolved.replace('(', "%28").replace(')', "%29");
    format!("- Reference: [{safe_label}]({safe_url})")
}

pub(crate) fn is_about_the_fleet(insight: &database::queries::insights::Insight) -> bool {
    insight
        .fingerprint
        .as_ref()
        .is_some_and(|fp| fp.as_str() == database::queries::insights::FLEET_QUEUE)
}

pub(crate) fn public_action(insight: &database::queries::insights::Insight) -> &str {
    if is_about_the_fleet(insight) {
        "Review job overlap and worker capacity in the internal fleet insight."
    } else {
        insight.action.as_str()
    }
}

pub(crate) fn useful_options(
    insight: &database::queries::insights::Insight,
) -> Vec<(usize, &database::types::insights::InsightOption)> {
    let chosen =
        insight.chosen_option.as_ref().map(database::types::insights::InsightTitle::as_str);
    let is_useful = |option: &database::types::insights::InsightOption| {
        chosen == Some(option.title()) || !crate::vague::says_nothing(option.title())
    };
    let options = insight.options.as_slice().iter().enumerate();
    options.filter(|(_, option)| is_useful(option)).collect()
}

pub(crate) fn recommended_option(
    insight: &database::queries::insights::Insight,
) -> Option<(usize, &database::types::insights::InsightOption)> {
    let useful = useful_options(insight);
    let recommended = useful.iter().find(|(_, option)| option.recommended());
    recommended.or_else(|| useful.first()).copied()
}

pub(crate) fn issue_labels(insight: &database::queries::insights::Insight) -> Vec<String> {
    vec!["garimpo-insight".to_owned(), format!("signal:{}", insight.signal_kind.as_str())]
}

#[must_use]
pub fn shown_title(project: &database::types::ProjectSlug, stored: &str) -> String {
    wording::shown_title(project.as_str(), stored)
}

#[must_use]
pub fn render_handoff_issue(
    insight: &database::queries::insights::Insight,
    project_slug: &database::types::ProjectSlug,
    chosen_option: Option<&database::types::insights::InsightOption>,
    details_base_url: Option<&str>,
) -> (String, String, Vec<String>) {
    let fleet = is_about_the_fleet(insight);
    let action = public_action(insight);
    let scope = if fleet { "fleet".to_owned() } else { insight.target.scope().to_string() };
    let title = wording::title(project_slug.as_str(), insight);
    assert_ne!(title, "");
    let mut lines: Vec<String> = Vec::new();
    lines.push("## Why".to_owned());
    lines.push(String::new());
    if let Some(summary) = insight.summary.as_ref() {
        lines.push(summary.as_str().to_owned());
    } else {
        lines.push(action.to_owned());
    }
    lines.push(String::new());
    lines.push(format!("- Signal source: `{}`", insight.signal_kind.as_str()));
    if let Some(impact) = insight.expected_impact.as_ref() {
        lines.push(format!("- Expected impact: {}", impact.as_str()));
    }
    lines.push(format!("- Confidence: {:.0}%", insight.confidence.get() * 100.0));

    lines.push(String::new());
    lines.push("## Scope".to_owned());
    lines.push(String::new());
    lines.push(format!("- Project: `{}`", project_slug.as_str()));
    lines.push(format!("- Action: {action}"));
    lines.push(format!(
        "- Target metric: `{}` on `{}` (baseline `{:.4}`, {} samples)",
        insight.target.metric(),
        scope,
        insight.baseline_value.get(),
        *insight.baseline_sample_count,
    ));

    lines.push(String::new());
    lines.push("## Evidence".to_owned());
    lines.push(String::new());
    if !insight.evidence.summary().is_empty() {
        lines.push(insight.evidence.summary().to_owned());
    }
    if let Some(metric_name) = insight.evidence.metric_name() {
        lines.push(format!("- Metric: `{metric_name}`"));
    }
    if let Some(query) = insight.evidence.query() {
        lines.push(format!("- Query: `{query}`"));
    }
    if let Some(link) = insight.evidence.link() {
        let label = insight.evidence.link_label().unwrap_or("Evidence link");
        lines.push(format_evidence_reference(link, label, details_base_url));
    }
    if let Some(note) = insight.recheck_note.as_deref() {
        lines.push(format!("- {note}"));
    }
    if insight.evidence.sample_count() > 0 {
        lines.push(format!("- Sample count: {}", insight.evidence.sample_count()));
    }
    if !fleet {
        for detail in insight.evidence.details() {
            lines.push(format!("- {detail}"));
        }
    }

    lines.push(String::new());
    lines.push("## Chosen Option".to_owned());
    lines.push(String::new());
    if let Some(option) = chosen_option {
        let rec_tag = if option.recommended() { " (recommended)" } else { "" };
        lines.push(format!(
            "**{}**{rec_tag} — effort: `{}`",
            option.title(),
            option.effort().as_str()
        ));
        lines.push(String::new());
        lines.push(format!("Tradeoffs: {}", option.tradeoffs()));
    } else {
        lines.push(action.to_owned());
    }

    let alternatives: Vec<&database::types::insights::InsightOption> = insight
        .options
        .as_slice()
        .iter()
        .filter(|opt| chosen_option.is_none_or(|chosen| !std::ptr::eq(chosen, *opt)))
        .collect();
    if !alternatives.is_empty() {
        lines.push(String::new());
        lines.push("Alternatives considered:".to_owned());
        for alt in alternatives {
            lines.push(format!(
                "- {} (effort: `{}`): {}",
                alt.title(),
                alt.effort().as_str(),
                alt.tradeoffs(),
            ));
        }
    }

    lines.push(String::new());
    lines.push("## Acceptance".to_owned());
    lines.push(String::new());
    lines.push("- [ ] Implement the chosen option without regressions.".to_owned());
    lines.push(format!(
        "- [ ] After this issue closes, garimpo Reflect tracks `{}` on `{}` for at least {} day(s) \
         and {} completed run(s), expecting at least {:.0}% improvement from baseline `{:.4}`.",
        insight.target.metric(),
        scope,
        insight.reflect_window_days.days(),
        insight.reflect_min_runs.runs(),
        insight.threshold_ratio.get() * 100.0,
        insight.baseline_value.get(),
    ));

    let body = format!("{}\n", lines.join("\n"));
    let labels = issue_labels(insight);
    assert_ne!(body, "");
    assert_eq!(labels.len(), 2);
    (title, body, labels)
}

pub async fn handoff_insight_to_github(
    pool: &database::Pool,
    issue_opener: Option<&dyn IssueOpener>,
    insight_id: database::types::InsightId,
    option_index: Option<usize>,
) -> Result<HandoffInsightOutcome, database::Error> {
    handoff(pool, issue_opener, insight_id, option_index, None, None).await
}

pub async fn handoff(
    pool: &database::Pool,
    issue_opener: Option<&dyn IssueOpener>,
    insight_id: database::types::InsightId,
    option_index: Option<usize>,
    written: Option<&crate::brief::Draft>,
    by: crate::inbox::deeds::By,
) -> Result<HandoffInsightOutcome, database::Error> {
    let Some(opener) = issue_opener else {
        return Ok(HandoffInsightOutcome::GithubNotConfigured);
    };
    let is_written = written.is_some();
    let reservation = pool
        .write(async move |connection| {
            let Some(loaded) =
                database::queries::insights::get_insight_with_project(connection, insight_id)
                    .await?
            else {
                return Ok(Err(HandoffInsightOutcome::NotFound));
            };
            if !matches!(
                loaded.insight.lifecycle,
                database::types::insights::InsightLifecycle::Open { github_issue_number: None }
            ) {
                return Ok(Err(HandoffInsightOutcome::NotOpenOrAlreadyFiled));
            }
            let has_offers = !useful_options(&loaded.insight).is_empty();
            let option_index = option_index.filter(|idx| *idx > 0 || !is_written || has_offers);
            if option_index.is_some_and(|idx| idx >= loaded.insight.options.as_slice().len()) {
                return Ok(Err(HandoffInsightOutcome::InvalidOptionIndex));
            }
            let Some(until) =
                database::queries::insights::reserve_handoff(connection, insight_id).await?
            else {
                return Ok(Err(HandoffInsightOutcome::NotOpenOrAlreadyFiled));
            };
            Ok(Ok((loaded, option_index, until)))
        })
        .await?;
    let (loaded, option_index, until) = match reservation {
        Ok(reserved) => reserved,
        Err(outcome) => return Ok(outcome),
    };
    let chosen = option_index
        .and_then(|idx| loaded.insight.options.as_slice().get(idx))
        .or_else(|| recommended_option(&loaded.insight).map(|(_, option)| option));

    let (title, body, labels) = match written {
        Some(draft) => (draft.title.clone(), draft.body.clone(), issue_labels(&loaded.insight)),
        None => render_handoff_issue(
            &loaded.insight,
            &loaded.project_slug,
            chosen,
            opener.details_base_url(),
        ),
    };

    let created = match opener
        .open_issue(
            &loaded.github_owner,
            &loaded.github_repo,
            loaded.installation_id,
            &title,
            &body,
            &labels,
        )
        .await
    {
        Ok(issue) => issue,
        Err(error) => {
            pool.write(async move |connection| {
                database::queries::insights::release_handoff(connection, insight_id, until).await
            })
            .await?;
            return Ok(HandoffInsightOutcome::GithubError(error.to_string()));
        },
    };

    let chosen_title = chosen.map(database::types::insights::InsightOption::as_insight_title);
    let issue_number = created.number;
    let linked = pool
        .write(async move |connection| {
            let linked = database::queries::insights::link_insight_issue(
                connection,
                insight_id,
                until,
                issue_number,
                chosen_title.as_ref(),
            )
            .await?;
            if matches!(linked, database::queries::insights::LinkIssueOutcome::Linked(_)) {
                let item = database::queries::inbox::Item::Insight(insight_id);
                let deed = database::queries::inbox::Deed::Start;
                let note =
                    chosen_title.as_ref().and_then(|title| crate::text::non_empty(title.as_str()));
                crate::inbox::deeds::record(connection, &item, &deed, note.as_ref(), by).await?;
            }
            Ok(linked)
        })
        .await?;
    match linked {
        database::queries::insights::LinkIssueOutcome::Linked(insight) => {
            assert_eq!(insight.lifecycle.github_issue_number(), Some(issue_number));
            Ok(HandoffInsightOutcome::Filed { insight, issue_number, issue_url: created.url })
        },
        database::queries::insights::LinkIssueOutcome::NotOpenOrAlreadyLinked => {
            Ok(HandoffInsightOutcome::NotOpenOrAlreadyFiled)
        },
    }
}

pub async fn dismiss_insight(
    pool: &database::Pool,
    insight_id: database::types::InsightId,
) -> Result<DismissInsightOutcome, database::Error> {
    let outcome = pool
        .write(async move |connection| {
            database::queries::insights::dismiss_insight(connection, insight_id).await
        })
        .await?;
    match outcome {
        database::queries::insights::DismissInsightOutcome::Dismissed(insight) => {
            Ok(DismissInsightOutcome::Dismissed(insight))
        },
        database::queries::insights::DismissInsightOutcome::NotOpen => {
            Ok(DismissInsightOutcome::NotOpen)
        },
    }
}

pub async fn list_insights_for_project_slug(
    pool: &database::Pool,
    slug: &database::types::ProjectSlug,
    limit: std::num::NonZeroU16,
) -> Result<ListProjectInsightsOutcome, database::Error> {
    let slug = slug.clone();
    pool.read(async move |connection| {
        let Some(project) =
            database::queries::ci_projects::find_project_by_slug(connection, &slug).await?
        else {
            return Ok(ListProjectInsightsOutcome::ProjectNotFound);
        };
        let items =
            database::queries::insights::list_insights(connection, Some(project.id), limit).await?;
        Ok(ListProjectInsightsOutcome::Listed(items))
    })
    .await
}

pub async fn reflect_once(
    pool: &database::Pool,
    issue_fetcher: Option<&dyn IssueStatusFetcher>,
) -> Result<ReflectSummary, database::Error> {
    let mut summary = ReflectSummary::default();

    if let Some(fetcher) = issue_fetcher {
        let open_with_issues = pool
            .read(async move |connection| {
                database::queries::insights::list_open_insights_with_issues(
                    connection,
                    database::queries::insights::REFLECT_BATCH_MAX_NZ,
                )
                .await
            })
            .await?;
        let mut closed_to_track: Vec<database::queries::insights::StartTrackingUpdate> = Vec::new();
        let mut pending = open_with_issues.iter();
        let mut in_flight =
            Vec::with_capacity(ISSUE_FETCH_CONCURRENCY_MAX.min(open_with_issues.len()));
        loop {
            while in_flight.len() < ISSUE_FETCH_CONCURRENCY_MAX {
                let Some(entry) = pending.next() else {
                    break;
                };
                let future = fetcher.fetch_issue_state(
                    &entry.github_owner,
                    &entry.github_repo,
                    entry.installation_id,
                    entry.github_issue_number,
                );
                in_flight.push((entry, future));
            }
            assert!(in_flight.len() <= ISSUE_FETCH_CONCURRENCY_MAX);
            if in_flight.is_empty() {
                break;
            }
            let (entry, result) = std::future::poll_fn(|cx| {
                for index in 0..in_flight.len() {
                    if let std::task::Poll::Ready(outcome) = in_flight[index].1.as_mut().poll(cx) {
                        let (completed_entry, _) = in_flight.swap_remove(index);
                        return std::task::Poll::Ready((completed_entry, outcome));
                    }
                }
                std::task::Poll::Pending
            })
            .await;
            match result {
                Ok(IssueState::Closed { closed_at }) => {
                    closed_to_track.push(database::queries::insights::StartTrackingUpdate {
                        insight_id: entry.insight_id,
                        tracking_started_at: closed_at,
                    });
                },
                Ok(IssueState::Open) => {},
                Err(error) => {
                    summary.fetch_errors = summary.fetch_errors.saturating_add(1);
                    tracing::warn!(
                        insight_id = *entry.insight_id,
                        owner = entry.github_owner.as_str(),
                        repo = entry.github_repo.as_str(),
                        issue_number = *entry.github_issue_number,
                        %error,
                        "reflect could not read GitHub issue state"
                    );
                },
            }
        }
        closed_to_track.sort_unstable_by_key(|update| *update.insight_id);
        assert!(closed_to_track.windows(2).all(|pair| *pair[0].insight_id < *pair[1].insight_id));
        if !closed_to_track.is_empty() {
            let started = pool
                .write(async move |connection| {
                    let started = database::queries::insights::start_tracking_insights_batch(
                        connection,
                        &closed_to_track,
                    )
                    .await?;
                    Ok(u32::try_from(started.len())
                        .unwrap_or_else(|_| unreachable!("bounded by REFLECT_BATCH_MAX")))
                })
                .await?;
            summary.started_tracking = started;
        }
    }

    let mut pending_evaluations: Vec<database::queries::insights::RecordEvaluationUpdate> = pool
        .read(async move |connection| {
            let now = connection.now().get();
            let mut pending = Vec::new();
            let mut cache = MeasurementCache::default();

            let tracking = database::queries::insights::list_tracking_insights(
                connection,
                database::queries::insights::REFLECT_BATCH_MAX_NZ,
            )
            .await?;
            for insight in tracking {
                let min_end = insight.tracking_started_at + insight.reflect_window_days.duration();
                if now < min_end {
                    continue;
                }
                let completed_runs = count_completed_runs(
                    connection,
                    insight.project_id,
                    insight.fingerprint.as_ref(),
                    insight.tracking_started_at,
                    now,
                    &mut cache,
                )
                .await?;
                if completed_runs < u64::from(insight.reflect_min_runs.runs()) {
                    continue;
                }
                let crate::performance::TargetMeasurement::Measured {
                    value: result_value,
                    sample_count,
                } = measure_target_on_connection(
                    connection,
                    insight.project_id,
                    insight.fingerprint.as_ref(),
                    &insight.target,
                    insight.tracking_started_at,
                    now,
                    &mut cache,
                )
                .await?
                else {
                    continue;
                };
                let outcome = evaluate_against_baseline(
                    insight.baseline_value,
                    result_value,
                    insight.threshold_ratio,
                );
                let evaluation = database::types::insights::InsightEvaluation::try_new(
                    result_value,
                    insight.tracking_started_at,
                    now,
                    sample_count,
                    now,
                )
                .unwrap_or_else(|error| {
                    unreachable!("now >= min_end > tracking_started_at: {error}")
                });
                pending.push(initial_evaluation_update(insight.id, outcome, evaluation));
            }

            let recheck_cutoff = now - time::Duration::days(WEEKLY_RECHECK_DAYS);
            let due = database::queries::insights::list_evaluated_insights_due_for_recheck(
                connection,
                recheck_cutoff,
                database::queries::insights::REFLECT_BATCH_MAX_NZ,
            )
            .await?;
            for insight in due {
                let lookback = if insight.target.metric()
                    == database::types::insights::InsightMetric::MutationClusterSurvivors
                {
                    insight
                        .reflect_window_days
                        .duration()
                        .max(time::Duration::days(WEEKLY_RECHECK_DAYS))
                } else {
                    insight.reflect_window_days.duration()
                };
                let recent_start = (now - lookback).max(insight.tracking_started_at);
                if now <= recent_start {
                    continue;
                }
                let crate::performance::TargetMeasurement::Measured {
                    value: recent_value,
                    sample_count,
                } = measure_target_on_connection(
                    connection,
                    insight.project_id,
                    insight.fingerprint.as_ref(),
                    &insight.target,
                    recent_start,
                    now,
                    &mut cache,
                )
                .await?
                else {
                    continue;
                };
                let next_outcome = evaluate_weekly_recheck(
                    insight.outcome,
                    insight.baseline_value,
                    insight.evaluation.result_value(),
                    recent_value,
                    insight.threshold_ratio,
                );
                let evaluation = database::types::insights::InsightEvaluation::try_new(
                    recent_value,
                    recent_start,
                    now,
                    sample_count,
                    now,
                )
                .unwrap_or_else(|error| unreachable!("now > recent_start: {error}"));
                pending.push(recheck_evaluation_update(
                    insight.id,
                    insight.outcome,
                    insight.evaluation.evaluated_at(),
                    next_outcome,
                    evaluation,
                ));
            }

            Ok(pending)
        })
        .await?;

    assert!(pending_evaluations.len() <= usize::from(PENDING_EVALUATIONS_MAX));
    if !pending_evaluations.is_empty() {
        pending_evaluations.sort_unstable_by_key(|entry| *entry.insight_id);
        assert!(
            pending_evaluations.windows(2).all(|pair| *pair[0].insight_id < *pair[1].insight_id)
        );
        let (evaluated, rechecked, regressed) = pool
            .write(async move |connection| {
                let recorded = database::queries::insights::record_evaluations_batch(
                    connection,
                    &pending_evaluations,
                )
                .await?;
                let mut evaluated_count: u32 = 0;
                let mut rechecked_count: u32 = 0;
                let mut regressed_count: u32 = 0;
                for insight in &recorded {
                    let index = pending_evaluations
                        .binary_search_by_key(&*insight.id, |entry| *entry.insight_id)
                        .unwrap_or_else(|_| {
                            unreachable!("batch update only returns requested insight IDs")
                        });
                    let entry = &pending_evaluations[index];
                    match entry.expected {
                        database::queries::insights::ExpectedEvaluationState::Tracking => {
                            evaluated_count = evaluated_count.saturating_add(1);
                        },
                        database::queries::insights::ExpectedEvaluationState::Evaluated {
                            outcome: previous_outcome,
                            ..
                        } => {
                            rechecked_count = rechecked_count.saturating_add(1);
                            if previous_outcome
                                != database::types::insights::InsightOutcomeState::Worse
                                && entry.outcome
                                    == database::types::insights::InsightOutcomeState::Worse
                            {
                                regressed_count = regressed_count.saturating_add(1);
                            }
                        },
                    }
                }
                let batch_max = u32::from(database::queries::insights::REFLECT_BATCH_MAX);
                assert!(evaluated_count <= batch_max);
                assert!(rechecked_count <= batch_max);
                assert!(regressed_count <= rechecked_count);
                let total_recorded = usize::try_from(evaluated_count + rechecked_count)
                    .unwrap_or_else(|_| unreachable!("bounded by PENDING_EVALUATIONS_MAX"));
                assert_eq!(total_recorded, recorded.len());
                assert!(total_recorded <= pending_evaluations.len());
                Ok((evaluated_count, rechecked_count, regressed_count))
            })
            .await?;

        summary.evaluated = evaluated;
        summary.rechecked = rechecked;
        summary.regressed = regressed;
    }

    Ok(summary)
}

fn initial_evaluation_update(
    insight_id: database::types::InsightId,
    outcome: database::types::insights::InsightOutcomeState,
    evaluation: database::types::insights::InsightEvaluation,
) -> database::queries::insights::RecordEvaluationUpdate {
    let expected = database::queries::insights::ExpectedEvaluationState::Tracking;
    assert!(expected.allows_transition(outcome));
    database::queries::insights::RecordEvaluationUpdate {
        insight_id,
        expected,
        outcome,
        evaluation,
    }
}

fn recheck_evaluation_update(
    insight_id: database::types::InsightId,
    previous_outcome: database::types::insights::InsightOutcomeState,
    previous_evaluated_at: time::OffsetDateTime,
    outcome: database::types::insights::InsightOutcomeState,
    evaluation: database::types::insights::InsightEvaluation,
) -> database::queries::insights::RecordEvaluationUpdate {
    let expected = database::queries::insights::ExpectedEvaluationState::Evaluated {
        outcome: previous_outcome,
        previous_evaluated_at,
    };
    assert!(expected.allows_transition(outcome));
    assert!(evaluation.evaluated_at() > previous_evaluated_at);
    database::queries::insights::RecordEvaluationUpdate {
        insight_id,
        expected,
        outcome,
        evaluation,
    }
}

pub(crate) async fn audience(
    connection: &mut database::ReadConnection<'_>,
    repository: Option<&str>,
) -> Result<crate::solution::Audience, database::Error> {
    if let Some(repository) = repository
        && database::queries::projects::repository_is_private(connection, repository).await?
    {
        return Ok(crate::solution::Audience::Private);
    }
    Ok(crate::solution::Audience::Public)
}

#[cfg(test)]
mod tests {
    #[test]
    fn baseline_comparison_produces_improved_no_change_and_worse() {
        let metric = database::types::insights::InsightMetric::JobDurationP95;
        let baseline = database::types::insights::MetricValue::try_new(metric, 100.0).unwrap();
        let threshold = database::types::insights::ThresholdRatio::try_new(0.10).unwrap();

        let faster = database::types::insights::MetricValue::try_new(metric, 85.0).unwrap();
        assert_eq!(
            crate::insights::evaluate_against_baseline(baseline, faster, threshold),
            database::types::insights::InsightOutcomeState::Improved
        );

        let flat = database::types::insights::MetricValue::try_new(metric, 95.0).unwrap();
        assert_eq!(
            crate::insights::evaluate_against_baseline(baseline, flat, threshold),
            database::types::insights::InsightOutcomeState::NoChange
        );

        let slower = database::types::insights::MetricValue::try_new(metric, 115.0).unwrap();
        assert_eq!(
            crate::insights::evaluate_against_baseline(baseline, slower, threshold),
            database::types::insights::InsightOutcomeState::Worse
        );
    }

    #[test]
    fn weekly_recheck_moves_improved_to_worse_on_regression() {
        let metric = database::types::insights::InsightMetric::JobDurationP95;
        let baseline = database::types::insights::MetricValue::try_new(metric, 100.0).unwrap();
        let prev = database::types::insights::MetricValue::try_new(metric, 60.0).unwrap();
        let threshold = database::types::insights::ThresholdRatio::try_new(0.10).unwrap();

        let still_good = database::types::insights::MetricValue::try_new(metric, 65.0).unwrap();
        assert_eq!(
            crate::insights::evaluate_weekly_recheck(
                database::types::insights::InsightOutcomeState::Improved,
                baseline,
                prev,
                still_good,
                threshold,
            ),
            database::types::insights::InsightOutcomeState::Improved
        );

        let regressed = database::types::insights::MetricValue::try_new(metric, 95.0).unwrap();
        assert_eq!(
            crate::insights::evaluate_weekly_recheck(
                database::types::insights::InsightOutcomeState::Improved,
                baseline,
                prev,
                regressed,
                threshold,
            ),
            database::types::insights::InsightOutcomeState::Worse
        );
    }

    #[test]
    fn weekly_recheck_from_zero_previous_ratio_respects_ratio_threshold() {
        let metric = database::types::insights::InsightMetric::FlakyRate;
        let baseline = database::types::insights::MetricValue::try_new(metric, 0.05).unwrap();
        let prev = database::types::insights::MetricValue::try_new(metric, 0.0).unwrap();
        let threshold = database::types::insights::ThresholdRatio::try_new(0.10).unwrap();

        let tiny_noise = database::types::insights::MetricValue::try_new(metric, 0.048).unwrap();
        assert_eq!(
            crate::insights::evaluate_weekly_recheck(
                database::types::insights::InsightOutcomeState::Improved,
                baseline,
                prev,
                tiny_noise,
                threshold,
            ),
            database::types::insights::InsightOutcomeState::Improved
        );

        let real_regression =
            database::types::insights::MetricValue::try_new(metric, 0.12).unwrap();
        assert_eq!(
            crate::insights::evaluate_weekly_recheck(
                database::types::insights::InsightOutcomeState::Improved,
                baseline,
                prev,
                real_regression,
                threshold,
            ),
            database::types::insights::InsightOutcomeState::Worse
        );
    }

    #[test]
    fn zero_baseline_comparison_handles_ratio_and_duration() {
        let ratio_metric = database::types::insights::InsightMetric::FlakyRate;
        let zero_ratio =
            database::types::insights::MetricValue::try_new(ratio_metric, 0.0).unwrap();
        let threshold = database::types::insights::ThresholdRatio::try_new(0.10).unwrap();
        let small = database::types::insights::MetricValue::try_new(ratio_metric, 0.05).unwrap();
        let big = database::types::insights::MetricValue::try_new(ratio_metric, 0.15).unwrap();
        assert_eq!(
            crate::insights::evaluate_against_baseline(zero_ratio, small, threshold),
            database::types::insights::InsightOutcomeState::NoChange
        );
        assert_eq!(
            crate::insights::evaluate_against_baseline(zero_ratio, big, threshold),
            database::types::insights::InsightOutcomeState::Worse
        );
    }
}
