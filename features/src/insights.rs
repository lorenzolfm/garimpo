pub const BASELINE_DAYS_DEFAULT: u16 = 30;
pub const BASELINE_DAYS_MAX: u16 = 365;
pub const WEEKLY_RECHECK_DAYS: i64 = 7;

const _: () = assert!(BASELINE_DAYS_DEFAULT >= 1);
const _: () = assert!(BASELINE_DAYS_DEFAULT <= BASELINE_DAYS_MAX);
const _: () = assert!(WEEKLY_RECHECK_DAYS == 7);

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
        owner: &'a database::types::ci::GithubLogin,
        repo: &'a database::types::ci::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<IssueState, IssueFetchError>> + Send + 'a>>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateInsightInput {
    pub project_slug: database::types::ci::CiSlug,
    pub target: database::types::insights::InsightTarget,
    pub title: database::types::insights::InsightTitle,
    pub action: database::types::insights::InsightAction,
    pub github_issue_number: Option<database::types::PositiveInteger>,
    pub baseline_days: u16,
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
    metric: database::types::insights::InsightMetric,
    baseline: database::types::insights::MetricValue,
    result: database::types::insights::MetricValue,
    threshold: database::types::insights::ThresholdRatio,
) -> database::types::insights::InsightOutcomeState {
    let b = baseline.get();
    let r = result.get();
    let t = threshold.get();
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
    metric: database::types::insights::InsightMetric,
    current: database::types::insights::InsightOutcomeState,
    baseline: database::types::insights::MetricValue,
    previous_result: database::types::insights::MetricValue,
    recent_result: database::types::insights::MetricValue,
    threshold: database::types::insights::ThresholdRatio,
) -> database::types::insights::InsightOutcomeState {
    if current == database::types::insights::InsightOutcomeState::Worse {
        return database::types::insights::InsightOutcomeState::Worse;
    }
    let vs_baseline = evaluate_against_baseline(metric, baseline, recent_result, threshold);
    if vs_baseline == database::types::insights::InsightOutcomeState::Worse {
        return database::types::insights::InsightOutcomeState::Worse;
    }
    if current == database::types::insights::InsightOutcomeState::Improved
        && vs_baseline != database::types::insights::InsightOutcomeState::Improved
    {
        let prev = previous_result.get();
        let recent = recent_result.get();
        let regressed_from_prev =
            if prev == 0.0 { recent > 0.0 } else { recent - prev >= prev * threshold.get() };
        if regressed_from_prev {
            return database::types::insights::InsightOutcomeState::Worse;
        }
    }
    current
}

async fn measure_target_on_connection(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    target: &database::types::insights::InsightTarget,
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> Result<
    (database::types::insights::MetricValue, database::types::NonNegativeInteger),
    database::Error,
> {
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
    let workers = database::queries::performance::list_workers_for_performance(connection).await?;
    let worker_ids: Vec<database::types::WorkerId> =
        workers.iter().map(|worker| worker.id).collect();
    let worker_slices = database::queries::performance::list_worker_jobs_in_window(
        connection,
        &worker_ids,
        window_start,
        window_end,
    )
    .await?;
    let (value, raw_count) = crate::performance::compute_target_metric(
        target,
        &runs,
        &jobs,
        &workers,
        &worker_slices,
        window_start,
        window_end,
    );
    let clamped = i32::try_from(raw_count).unwrap_or(i32::MAX);
    let sample_count = database::types::NonNegativeInteger::try_from(clamped)
        .unwrap_or_else(|_| unreachable!("clamped non-negative count fits NonNegativeInteger"));
    Ok((value, sample_count))
}

pub async fn create_insight_for_project(
    pool: &database::Pool,
    input: &CreateInsightInput,
) -> Result<CreateInsightOutcome, database::Error> {
    assert!((1..=BASELINE_DAYS_MAX).contains(&input.baseline_days));
    let cloned = input.clone();
    pool.write(async move |connection| {
        let Some(project) =
            database::queries::ci_projects::find_project_by_slug(connection, &cloned.project_slug)
                .await?
        else {
            return Ok(CreateInsightOutcome::ProjectNotFound);
        };
        let window_end = connection.now().get();
        let window_start = window_end - time::Duration::days(i64::from(cloned.baseline_days));
        let (baseline_value, baseline_sample_count) = measure_target_on_connection(
            connection,
            project.id,
            &cloned.target,
            window_start,
            window_end,
        )
        .await?;
        let new_insight = database::queries::insights::NewInsight {
            project_id: project.id,
            target: cloned.target.clone(),
            title: cloned.title.clone(),
            action: cloned.action.clone(),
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

pub async fn list_insights_for_project_slug(
    pool: &database::Pool,
    slug: &database::types::ci::CiSlug,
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
                    database::queries::insights::REFLECT_BATCH_MAX,
                )
                .await
            })
            .await?;
        let mut closed_to_track: Vec<(database::types::InsightId, time::OffsetDateTime)> =
            Vec::new();
        for entry in &open_with_issues {
            let Some(issue_number) = entry.insight.lifecycle.github_issue_number() else {
                continue;
            };
            match fetcher
                .fetch_issue_state(
                    &entry.github_owner,
                    &entry.github_repo,
                    entry.installation_id,
                    issue_number,
                )
                .await
            {
                Ok(IssueState::Closed { closed_at }) => {
                    closed_to_track.push((entry.insight.id, closed_at));
                },
                Ok(IssueState::Open) => {},
                Err(error) => {
                    summary.fetch_errors = summary.fetch_errors.saturating_add(1);
                    tracing::warn!(
                        insight_id = *entry.insight.id,
                        owner = entry.github_owner.as_str(),
                        repo = entry.github_repo.as_str(),
                        issue_number = *issue_number,
                        %error,
                        "reflect could not read GitHub issue state"
                    );
                },
            }
        }
        if !closed_to_track.is_empty() {
            let started = pool
                .write(async move |connection| {
                    let mut count: u32 = 0;
                    for &(insight_id, closed_at) in &closed_to_track {
                        if matches!(
                            database::queries::insights::start_tracking_insight(
                                connection, insight_id, closed_at,
                            )
                            .await?,
                            database::queries::insights::StartTrackingOutcome::Started(_)
                        ) {
                            count = count.saturating_add(1);
                        }
                    }
                    Ok(count)
                })
                .await?;
            summary.started_tracking = started;
        }
    }

    let (evaluated, rechecked, regressed) = pool
        .write(async move |connection| {
            let now = connection.now().get();
            let mut evaluated_count: u32 = 0;
            let mut rechecked_count: u32 = 0;
            let mut regressed_count: u32 = 0;

            let tracking = database::queries::insights::list_tracking_insights(
                connection,
                database::queries::insights::REFLECT_BATCH_MAX,
            )
            .await?;
            for insight in tracking {
                let database::types::insights::InsightLifecycle::Tracking {
                    tracking_started_at,
                    ..
                } = insight.lifecycle
                else {
                    unreachable!("list_tracking_insights only returns Tracking insights");
                };
                let min_end = tracking_started_at + insight.reflect_window_days.duration();
                if now < min_end {
                    continue;
                }
                let completed_runs =
                    database::queries::performance::count_completed_project_runs_since(
                        connection,
                        insight.project_id,
                        tracking_started_at,
                    )
                    .await?;
                if completed_runs < u64::from(insight.reflect_min_runs.runs()) {
                    continue;
                }
                let (result_value, sample_count) = measure_target_on_connection(
                    connection,
                    insight.project_id,
                    &insight.target,
                    tracking_started_at,
                    now,
                )
                .await?;
                let outcome = evaluate_against_baseline(
                    insight.target.metric(),
                    insight.baseline_value,
                    result_value,
                    insight.threshold_ratio,
                );
                let evaluation = database::types::insights::InsightEvaluation {
                    result_value,
                    window_start: tracking_started_at,
                    window_end: now,
                    sample_count,
                    evaluated_at: now,
                };
                if matches!(
                    database::queries::insights::record_evaluation(
                        connection,
                        insight.id,
                        database::types::insights::InsightState::Tracking,
                        outcome,
                        evaluation,
                    )
                    .await?,
                    database::queries::insights::RecordEvaluationOutcome::Recorded(_)
                ) {
                    evaluated_count = evaluated_count.saturating_add(1);
                }
            }

            let recheck_cutoff = now - time::Duration::days(WEEKLY_RECHECK_DAYS);
            let due = database::queries::insights::list_evaluated_insights_due_for_recheck(
                connection,
                recheck_cutoff,
                database::queries::insights::REFLECT_BATCH_MAX,
            )
            .await?;
            for insight in due {
                let (current_outcome, tracking_started_at, previous_eval) = match insight.lifecycle
                {
                    database::types::insights::InsightLifecycle::Improved {
                        tracking_started_at,
                        evaluation,
                        ..
                    } => (
                        database::types::insights::InsightOutcomeState::Improved,
                        tracking_started_at,
                        evaluation,
                    ),
                    database::types::insights::InsightLifecycle::NoChange {
                        tracking_started_at,
                        evaluation,
                        ..
                    } => (
                        database::types::insights::InsightOutcomeState::NoChange,
                        tracking_started_at,
                        evaluation,
                    ),
                    database::types::insights::InsightLifecycle::Worse {
                        tracking_started_at,
                        evaluation,
                        ..
                    } => (
                        database::types::insights::InsightOutcomeState::Worse,
                        tracking_started_at,
                        evaluation,
                    ),
                    database::types::insights::InsightLifecycle::Open { .. }
                    | database::types::insights::InsightLifecycle::Tracking { .. } => {
                        unreachable!("due query only returns resolved states")
                    },
                };
                let recent_start =
                    (now - insight.reflect_window_days.duration()).max(tracking_started_at);
                if now <= recent_start {
                    continue;
                }
                let (recent_value, sample_count) = measure_target_on_connection(
                    connection,
                    insight.project_id,
                    &insight.target,
                    recent_start,
                    now,
                )
                .await?;
                if *sample_count == 0 {
                    continue;
                }
                let next_outcome = evaluate_weekly_recheck(
                    insight.target.metric(),
                    current_outcome,
                    insight.baseline_value,
                    previous_eval.result_value,
                    recent_value,
                    insight.threshold_ratio,
                );
                let evaluation = database::types::insights::InsightEvaluation {
                    result_value: recent_value,
                    window_start: recent_start,
                    window_end: now,
                    sample_count,
                    evaluated_at: now,
                };
                if matches!(
                    database::queries::insights::record_evaluation(
                        connection,
                        insight.id,
                        current_outcome.as_state(),
                        next_outcome,
                        evaluation,
                    )
                    .await?,
                    database::queries::insights::RecordEvaluationOutcome::Recorded(_)
                ) {
                    rechecked_count = rechecked_count.saturating_add(1);
                    if current_outcome != database::types::insights::InsightOutcomeState::Worse
                        && next_outcome == database::types::insights::InsightOutcomeState::Worse
                    {
                        regressed_count = regressed_count.saturating_add(1);
                    }
                }
            }

            Ok((evaluated_count, rechecked_count, regressed_count))
        })
        .await?;

    summary.evaluated = evaluated;
    summary.rechecked = rechecked;
    summary.regressed = regressed;
    Ok(summary)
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
            crate::insights::evaluate_against_baseline(metric, baseline, faster, threshold),
            database::types::insights::InsightOutcomeState::Improved
        );

        let flat = database::types::insights::MetricValue::try_new(metric, 95.0).unwrap();
        assert_eq!(
            crate::insights::evaluate_against_baseline(metric, baseline, flat, threshold),
            database::types::insights::InsightOutcomeState::NoChange
        );

        let slower = database::types::insights::MetricValue::try_new(metric, 115.0).unwrap();
        assert_eq!(
            crate::insights::evaluate_against_baseline(metric, baseline, slower, threshold),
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
                metric,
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
                metric,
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
    fn zero_baseline_comparison_handles_ratio_and_duration() {
        let ratio_metric = database::types::insights::InsightMetric::FlakyRate;
        let zero_ratio =
            database::types::insights::MetricValue::try_new(ratio_metric, 0.0).unwrap();
        let threshold = database::types::insights::ThresholdRatio::try_new(0.10).unwrap();
        let small = database::types::insights::MetricValue::try_new(ratio_metric, 0.05).unwrap();
        let big = database::types::insights::MetricValue::try_new(ratio_metric, 0.15).unwrap();
        assert_eq!(
            crate::insights::evaluate_against_baseline(ratio_metric, zero_ratio, small, threshold),
            database::types::insights::InsightOutcomeState::NoChange
        );
        assert_eq!(
            crate::insights::evaluate_against_baseline(ratio_metric, zero_ratio, big, threshold),
            database::types::insights::InsightOutcomeState::Worse
        );
    }
}
