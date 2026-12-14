use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_LIMIT_MAX: u16 = 256;
pub const REFLECT_BATCH_MAX: u16 = 128;

pub const LIST_LIMIT_MAX_NZ: std::num::NonZeroU16 = match std::num::NonZeroU16::new(LIST_LIMIT_MAX)
{
    Some(value) => value,
    None => unreachable!(),
};
pub const REFLECT_BATCH_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(REFLECT_BATCH_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

const _: () = assert!(LIST_LIMIT_MAX > 0);
const _: () = assert!(REFLECT_BATCH_MAX > 0);
const _: () = assert!(REFLECT_BATCH_MAX <= LIST_LIMIT_MAX);

#[derive(Debug, Clone, PartialEq)]
pub struct Insight {
    pub id: crate::types::InsightId,
    pub project_id: crate::types::ProjectId,
    pub target: crate::types::insights::InsightTarget,
    pub title: crate::types::insights::InsightTitle,
    pub action: crate::types::insights::InsightAction,
    pub baseline_value: crate::types::insights::MetricValue,
    pub baseline_window_start: time::OffsetDateTime,
    pub baseline_window_end: time::OffsetDateTime,
    pub baseline_sample_count: crate::types::NonNegativeInteger,
    pub threshold_ratio: crate::types::insights::ThresholdRatio,
    pub reflect_window_days: crate::types::insights::ReflectWindowDays,
    pub reflect_min_runs: crate::types::insights::ReflectMinRuns,
    pub lifecycle: crate::types::insights::InsightLifecycle,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenInsightWithProject {
    pub insight_id: crate::types::InsightId,
    pub github_issue_number: crate::types::PositiveInteger,
    pub github_owner: crate::types::ci::GithubLogin,
    pub github_repo: crate::types::ci::GithubRepoName,
    pub installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackingInsight {
    pub id: crate::types::InsightId,
    pub project_id: crate::types::ProjectId,
    pub target: crate::types::insights::InsightTarget,
    pub baseline_value: crate::types::insights::MetricValue,
    pub threshold_ratio: crate::types::insights::ThresholdRatio,
    pub reflect_window_days: crate::types::insights::ReflectWindowDays,
    pub reflect_min_runs: crate::types::insights::ReflectMinRuns,
    pub github_issue_number: crate::types::PositiveInteger,
    pub tracking_started_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedInsight {
    pub id: crate::types::InsightId,
    pub project_id: crate::types::ProjectId,
    pub target: crate::types::insights::InsightTarget,
    pub baseline_value: crate::types::insights::MetricValue,
    pub threshold_ratio: crate::types::insights::ThresholdRatio,
    pub reflect_window_days: crate::types::insights::ReflectWindowDays,
    pub github_issue_number: crate::types::PositiveInteger,
    pub tracking_started_at: time::OffsetDateTime,
    pub outcome: crate::types::insights::InsightOutcomeState,
    pub evaluation: crate::types::insights::InsightEvaluation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectedEvaluationState {
    Tracking,
    Evaluated {
        outcome: crate::types::insights::InsightOutcomeState,
        previous_evaluated_at: time::OffsetDateTime,
    },
}

impl ExpectedEvaluationState {
    #[must_use]
    pub const fn as_state(self) -> crate::types::insights::InsightState {
        match self {
            Self::Tracking => crate::types::insights::InsightState::Tracking,
            Self::Evaluated { outcome, .. } => outcome.as_state(),
        }
    }

    #[must_use]
    pub const fn allows_transition(
        self,
        next: crate::types::insights::InsightOutcomeState,
    ) -> bool {
        match self {
            Self::Tracking => true,
            Self::Evaluated { outcome, .. } => outcome.allows_recheck_transition(next),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewInsight {
    pub project_id: crate::types::ProjectId,
    pub target: crate::types::insights::InsightTarget,
    pub title: crate::types::insights::InsightTitle,
    pub action: crate::types::insights::InsightAction,
    pub baseline_value: crate::types::insights::MetricValue,
    pub baseline_window_start: time::OffsetDateTime,
    pub baseline_window_end: time::OffsetDateTime,
    pub baseline_sample_count: crate::types::NonNegativeInteger,
    pub threshold_ratio: crate::types::insights::ThresholdRatio,
    pub reflect_window_days: crate::types::insights::ReflectWindowDays,
    pub reflect_min_runs: crate::types::insights::ReflectMinRuns,
    pub github_issue_number: Option<crate::types::PositiveInteger>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StartTrackingOutcome {
    Started(Box<Insight>),
    NotOpenOrMissingIssue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecordEvaluationOutcome {
    Recorded(Box<Insight>),
    StateChanged,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::insights, check_for_backend(diesel::pg::Pg))]
struct InsightRow {
    id: crate::types::InsightId,
    project_id: crate::types::ProjectId,
    metric: crate::types::insights::InsightMetric,
    scope_kind: crate::types::insights::InsightScopeKind,
    scope_value: Option<crate::types::NonEmptyText>,
    title: crate::types::insights::InsightTitle,
    action: crate::types::insights::InsightAction,
    baseline_value: f64,
    baseline_window_start: time::OffsetDateTime,
    baseline_window_end: time::OffsetDateTime,
    baseline_sample_count: crate::types::NonNegativeInteger,
    threshold_ratio: f64,
    reflect_window_days: crate::types::PositiveSmallint,
    reflect_min_runs: crate::types::PositiveInteger,
    github_issue_number: Option<crate::types::PositiveInteger>,
    state: crate::types::insights::InsightState,
    tracking_started_at: Option<time::OffsetDateTime>,
    result_value: Option<f64>,
    result_window_start: Option<time::OffsetDateTime>,
    result_window_end: Option<time::OffsetDateTime>,
    result_sample_count: Option<crate::types::NonNegativeInteger>,
    evaluated_at: Option<time::OffsetDateTime>,
    created_at: time::OffsetDateTime,
    updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ProjectRepoRow {
    id: crate::types::ProjectId,
    github_owner: crate::types::ci::GithubLogin,
    github_repo: crate::types::ci::GithubRepoName,
    installation_id: Option<crate::types::PositiveBigint>,
}

fn corrupt_insight(id: crate::types::InsightId, message: &str) -> crate::Error {
    crate::Error::Query(diesel::result::Error::DeserializationError(
        format!("insight {}: {message}", *id).into(),
    ))
}

impl Insight {
    fn from_row(row: InsightRow) -> Result<Self, crate::Error> {
        let InsightRow {
            id,
            project_id,
            metric,
            scope_kind,
            scope_value,
            title,
            action,
            baseline_value,
            baseline_window_start,
            baseline_window_end,
            baseline_sample_count,
            threshold_ratio,
            reflect_window_days,
            reflect_min_runs,
            github_issue_number,
            state,
            tracking_started_at,
            result_value,
            result_window_start,
            result_window_end,
            result_sample_count,
            evaluated_at,
            created_at,
            updated_at,
        } = row;
        if updated_at < created_at {
            return Err(corrupt_insight(id, "updated_at precedes created_at"));
        }
        if baseline_window_end <= baseline_window_start {
            return Err(corrupt_insight(
                id,
                "baseline_window_end is not after baseline_window_start",
            ));
        }
        if baseline_window_end > created_at {
            return Err(corrupt_insight(id, "baseline_window_end follows created_at"));
        }
        let scope = crate::types::insights::InsightScope::from_stored(scope_kind, scope_value)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let target = crate::types::insights::InsightTarget::try_new(metric, scope)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let baseline_value = crate::types::insights::MetricValue::try_new(metric, baseline_value)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let threshold_ratio = crate::types::insights::ThresholdRatio::try_new(threshold_ratio)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let reflect_window_days =
            crate::types::insights::ReflectWindowDays::try_new(*reflect_window_days)
                .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let reflect_min_runs = crate::types::insights::ReflectMinRuns::try_new(*reflect_min_runs)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;

        let lifecycle = match state {
            crate::types::insights::InsightState::Open => {
                if tracking_started_at.is_some()
                    || result_value.is_some()
                    || result_window_start.is_some()
                    || result_window_end.is_some()
                    || result_sample_count.is_some()
                    || evaluated_at.is_some()
                {
                    return Err(corrupt_insight(
                        id,
                        "open insight holds tracking or result fields",
                    ));
                }
                crate::types::insights::InsightLifecycle::Open { github_issue_number }
            },
            crate::types::insights::InsightState::Tracking => {
                let Some(issue) = github_issue_number else {
                    return Err(corrupt_insight(
                        id,
                        "tracking insight missing github_issue_number",
                    ));
                };
                let Some(started_at) = tracking_started_at else {
                    return Err(corrupt_insight(
                        id,
                        "tracking insight missing tracking_started_at",
                    ));
                };
                if result_value.is_some()
                    || result_window_start.is_some()
                    || result_window_end.is_some()
                    || result_sample_count.is_some()
                    || evaluated_at.is_some()
                {
                    return Err(corrupt_insight(id, "tracking insight holds result fields"));
                }
                crate::types::insights::InsightLifecycle::Tracking {
                    github_issue_number: issue,
                    tracking_started_at: started_at,
                }
            },
            crate::types::insights::InsightState::Improved
            | crate::types::insights::InsightState::NoChange
            | crate::types::insights::InsightState::Worse => {
                let Some(issue) = github_issue_number else {
                    return Err(corrupt_insight(
                        id,
                        "resolved insight missing github_issue_number",
                    ));
                };
                let Some(started_at) = tracking_started_at else {
                    return Err(corrupt_insight(
                        id,
                        "resolved insight missing tracking_started_at",
                    ));
                };
                let (
                    Some(raw_result),
                    Some(window_start),
                    Some(window_end),
                    Some(sample_count),
                    Some(evaluated_at),
                ) = (
                    result_value,
                    result_window_start,
                    result_window_end,
                    result_sample_count,
                    evaluated_at,
                )
                else {
                    return Err(corrupt_insight(id, "resolved insight missing evaluation fields"));
                };
                if window_start < started_at {
                    return Err(corrupt_insight(
                        id,
                        "result_window_start precedes tracking_started_at",
                    ));
                }
                if evaluated_at < started_at {
                    return Err(corrupt_insight(id, "evaluated_at precedes tracking_started_at"));
                }
                let result_value = crate::types::insights::MetricValue::try_new(metric, raw_result)
                    .map_err(|error| corrupt_insight(id, &error.to_string()))?;
                let evaluation = crate::types::insights::InsightEvaluation::try_new(
                    result_value,
                    window_start,
                    window_end,
                    sample_count,
                    evaluated_at,
                )
                .map_err(|error| corrupt_insight(id, &error.to_string()))?;
                match state {
                    crate::types::insights::InsightState::Improved => {
                        crate::types::insights::InsightLifecycle::Improved {
                            github_issue_number: issue,
                            tracking_started_at: started_at,
                            evaluation,
                        }
                    },
                    crate::types::insights::InsightState::NoChange => {
                        crate::types::insights::InsightLifecycle::NoChange {
                            github_issue_number: issue,
                            tracking_started_at: started_at,
                            evaluation,
                        }
                    },
                    crate::types::insights::InsightState::Worse => {
                        crate::types::insights::InsightLifecycle::Worse {
                            github_issue_number: issue,
                            tracking_started_at: started_at,
                            evaluation,
                        }
                    },
                    crate::types::insights::InsightState::Open
                    | crate::types::insights::InsightState::Tracking => {
                        unreachable!("matched resolved insight states")
                    },
                }
            },
        };

        Ok(Self {
            id,
            project_id,
            target,
            title,
            action,
            baseline_value,
            baseline_window_start,
            baseline_window_end,
            baseline_sample_count,
            threshold_ratio,
            reflect_window_days,
            reflect_min_runs,
            lifecycle,
            created_at,
            updated_at,
        })
    }
}

pub async fn create_insight(
    connection: &mut crate::WriteConnection<'_>,
    input: &NewInsight,
) -> Result<Insight, crate::Error> {
    let now = connection.now();
    assert!(input.baseline_window_end > input.baseline_window_start);
    assert!(input.baseline_window_end <= now.get());
    assert_eq!(input.baseline_value.metric(), input.target.metric());
    let public_id = crate::types::Uuidv7::new(now);
    let scope_value = input.target.scope().scope_value();
    let row: InsightRow = diesel::insert_into(crate::schema::insights::table)
        .values((
            crate::schema::insights::public_id.eq(public_id),
            crate::schema::insights::project_id.eq(input.project_id),
            crate::schema::insights::metric.eq(input.target.metric()),
            crate::schema::insights::scope_kind.eq(input.target.scope().kind()),
            crate::schema::insights::scope_value.eq(scope_value),
            crate::schema::insights::title.eq(&input.title),
            crate::schema::insights::action.eq(&input.action),
            crate::schema::insights::baseline_value.eq(input.baseline_value.get()),
            crate::schema::insights::baseline_window_start.eq(input.baseline_window_start),
            crate::schema::insights::baseline_window_end.eq(input.baseline_window_end),
            crate::schema::insights::baseline_sample_count.eq(input.baseline_sample_count),
            crate::schema::insights::threshold_ratio.eq(input.threshold_ratio.get()),
            crate::schema::insights::reflect_window_days.eq(input.reflect_window_days.as_sql()),
            crate::schema::insights::reflect_min_runs.eq(input.reflect_min_runs.as_sql()),
            crate::schema::insights::github_issue_number.eq(input.github_issue_number),
            crate::schema::insights::state.eq(crate::types::insights::InsightState::Open),
            crate::schema::insights::tracking_started_at.eq(None::<time::OffsetDateTime>),
            crate::schema::insights::result_value.eq(None::<f64>),
            crate::schema::insights::result_window_start.eq(None::<time::OffsetDateTime>),
            crate::schema::insights::result_window_end.eq(None::<time::OffsetDateTime>),
            crate::schema::insights::result_sample_count
                .eq(None::<crate::types::NonNegativeInteger>),
            crate::schema::insights::evaluated_at.eq(None::<time::OffsetDateTime>),
            crate::schema::insights::created_at.eq(now),
            crate::schema::insights::updated_at.eq(now),
        ))
        .returning(InsightRow::as_select())
        .get_one(connection)
        .await?;
    let created = Insight::from_row(row)?;
    assert_eq!(created.lifecycle.state(), crate::types::insights::InsightState::Open);
    Ok(created)
}

pub async fn list_insights(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<Insight>, crate::Error> {
    assert!(limit.get() <= LIST_LIMIT_MAX);
    let rows: Vec<InsightRow> = match project_id {
        Some(project_id) => {
            crate::schema::insights::table
                .filter(crate::schema::insights::project_id.eq(project_id))
                .order((
                    crate::schema::insights::created_at.desc(),
                    crate::schema::insights::id.desc(),
                ))
                .select(InsightRow::as_select())
                .load_up_to(connection, limit)
                .await?
        },
        None => {
            crate::schema::insights::table
                .order((
                    crate::schema::insights::created_at.desc(),
                    crate::schema::insights::id.desc(),
                ))
                .select(InsightRow::as_select())
                .load_up_to(connection, limit)
                .await?
        },
    };
    rows.into_iter().map(Insight::from_row).collect()
}

pub async fn list_open_insights_with_issues(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<OpenInsightWithProject>, crate::Error> {
    assert!(limit.get() <= REFLECT_BATCH_MAX);
    let insight_rows: Vec<InsightRow> = crate::schema::insights::table
        .filter(
            crate::schema::insights::state
                .eq(crate::types::insights::InsightState::Open)
                .and(crate::schema::insights::github_issue_number.is_not_null()),
        )
        .order(crate::schema::insights::id.asc())
        .select(InsightRow::as_select())
        .load_up_to(connection, limit)
        .await?;
    if insight_rows.is_empty() {
        return Ok(Vec::new());
    }
    let project_ids: Vec<crate::types::ProjectId> = insight_rows
        .iter()
        .map(|row| row.project_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let project_limit = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("project_ids bounded by REFLECT_BATCH_MAX"));
    let project_rows: Vec<ProjectRepoRow> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq_any(&project_ids))
        .select(ProjectRepoRow::as_select())
        .load_exact(connection, project_limit)
        .await?;
    let mut projects_by_id: std::collections::BTreeMap<crate::types::ProjectId, ProjectRepoRow> =
        std::collections::BTreeMap::new();
    for project in project_rows {
        projects_by_id.insert(project.id, project);
    }
    let mut out = Vec::with_capacity(insight_rows.len());
    for insight_row in insight_rows {
        let project_id = insight_row.project_id;
        let insight = Insight::from_row(insight_row)?;
        let crate::types::insights::InsightLifecycle::Open {
            github_issue_number: Some(github_issue_number),
        } = insight.lifecycle
        else {
            return Err(corrupt_insight(
                insight.id,
                "open-with-issue query returned insight without open state and issue number",
            ));
        };
        let Some(project) = projects_by_id.get(&project_id) else {
            return Err(corrupt_insight(insight.id, "referenced project missing"));
        };
        out.push(OpenInsightWithProject {
            insight_id: insight.id,
            github_issue_number,
            github_owner: project.github_owner.clone(),
            github_repo: project.github_repo.clone(),
            installation_id: project.installation_id,
        });
    }
    Ok(out)
}

pub async fn list_tracking_insights(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<TrackingInsight>, crate::Error> {
    assert!(limit.get() <= REFLECT_BATCH_MAX);
    let rows: Vec<InsightRow> = crate::schema::insights::table
        .filter(crate::schema::insights::state.eq(crate::types::insights::InsightState::Tracking))
        .order((
            crate::schema::insights::tracking_started_at.asc(),
            crate::schema::insights::id.asc(),
        ))
        .select(InsightRow::as_select())
        .load_up_to(connection, limit)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let insight = Insight::from_row(row)?;
        let crate::types::insights::InsightLifecycle::Tracking {
            github_issue_number,
            tracking_started_at,
        } = insight.lifecycle
        else {
            return Err(corrupt_insight(
                insight.id,
                "tracking query returned non-tracking insight",
            ));
        };
        out.push(TrackingInsight {
            id: insight.id,
            project_id: insight.project_id,
            target: insight.target,
            baseline_value: insight.baseline_value,
            threshold_ratio: insight.threshold_ratio,
            reflect_window_days: insight.reflect_window_days,
            reflect_min_runs: insight.reflect_min_runs,
            github_issue_number,
            tracking_started_at,
        });
    }
    Ok(out)
}

pub async fn list_evaluated_insights_due_for_recheck(
    connection: &mut crate::ReadConnection<'_>,
    evaluated_before: time::OffsetDateTime,
    limit: std::num::NonZeroU16,
) -> Result<Vec<EvaluatedInsight>, crate::Error> {
    assert!(limit.get() <= REFLECT_BATCH_MAX);
    let resolved_states = [
        crate::types::insights::InsightState::Improved,
        crate::types::insights::InsightState::NoChange,
        crate::types::insights::InsightState::Worse,
    ];
    let rows: Vec<InsightRow> = crate::schema::insights::table
        .filter(
            crate::schema::insights::state
                .eq_any(resolved_states)
                .and(crate::schema::insights::evaluated_at.le(evaluated_before)),
        )
        .order((crate::schema::insights::evaluated_at.asc(), crate::schema::insights::id.asc()))
        .select(InsightRow::as_select())
        .load_up_to(connection, limit)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let insight = Insight::from_row(row)?;
        let (outcome, github_issue_number, tracking_started_at, evaluation) =
            match insight.lifecycle {
                crate::types::insights::InsightLifecycle::Improved {
                    github_issue_number,
                    tracking_started_at,
                    evaluation,
                } => (
                    crate::types::insights::InsightOutcomeState::Improved,
                    github_issue_number,
                    tracking_started_at,
                    evaluation,
                ),
                crate::types::insights::InsightLifecycle::NoChange {
                    github_issue_number,
                    tracking_started_at,
                    evaluation,
                } => (
                    crate::types::insights::InsightOutcomeState::NoChange,
                    github_issue_number,
                    tracking_started_at,
                    evaluation,
                ),
                crate::types::insights::InsightLifecycle::Worse {
                    github_issue_number,
                    tracking_started_at,
                    evaluation,
                } => (
                    crate::types::insights::InsightOutcomeState::Worse,
                    github_issue_number,
                    tracking_started_at,
                    evaluation,
                ),
                crate::types::insights::InsightLifecycle::Open { .. }
                | crate::types::insights::InsightLifecycle::Tracking { .. } => {
                    return Err(corrupt_insight(
                        insight.id,
                        "due-for-recheck query returned non-evaluated insight",
                    ));
                },
            };
        out.push(EvaluatedInsight {
            id: insight.id,
            project_id: insight.project_id,
            target: insight.target,
            baseline_value: insight.baseline_value,
            threshold_ratio: insight.threshold_ratio,
            reflect_window_days: insight.reflect_window_days,
            github_issue_number,
            tracking_started_at,
            outcome,
            evaluation,
        });
    }
    Ok(out)
}

pub async fn start_tracking_insight(
    connection: &mut crate::WriteConnection<'_>,
    insight_id: crate::types::InsightId,
    tracking_started_at: time::OffsetDateTime,
) -> Result<StartTrackingOutcome, crate::Error> {
    let now = connection.now();
    let updated: Option<InsightRow> = diesel::update(
        crate::schema::insights::table.filter(
            crate::schema::insights::id
                .eq(insight_id)
                .and(crate::schema::insights::state.eq(crate::types::insights::InsightState::Open))
                .and(crate::schema::insights::github_issue_number.is_not_null()),
        ),
    )
    .set((
        crate::schema::insights::state.eq(crate::types::insights::InsightState::Tracking),
        crate::schema::insights::tracking_started_at.eq(Some(tracking_started_at)),
        crate::schema::insights::updated_at.eq(now),
    ))
    .returning(InsightRow::as_select())
    .get_at_most_one(connection)
    .await?;
    match updated {
        Some(row) => {
            let started = Insight::from_row(row)?;
            assert_eq!(started.lifecycle.state(), crate::types::insights::InsightState::Tracking);
            Ok(StartTrackingOutcome::Started(Box::new(started)))
        },
        None => Ok(StartTrackingOutcome::NotOpenOrMissingIssue),
    }
}

pub async fn record_evaluation(
    connection: &mut crate::WriteConnection<'_>,
    insight_id: crate::types::InsightId,
    expected: ExpectedEvaluationState,
    outcome: crate::types::insights::InsightOutcomeState,
    evaluation: crate::types::insights::InsightEvaluation,
) -> Result<RecordEvaluationOutcome, crate::Error> {
    assert!(expected.allows_transition(outcome));
    assert!(evaluation.window_end() > evaluation.window_start());
    assert!(evaluation.evaluated_at() >= evaluation.window_end());
    let now = connection.now();
    let updated: Option<InsightRow> = match expected {
        ExpectedEvaluationState::Tracking => {
            diesel::update(
                crate::schema::insights::table.filter(
                    crate::schema::insights::id.eq(insight_id).and(
                        crate::schema::insights::state
                            .eq(crate::types::insights::InsightState::Tracking),
                    ),
                ),
            )
            .set((
                crate::schema::insights::state.eq(outcome.as_state()),
                crate::schema::insights::result_value.eq(Some(evaluation.result_value().get())),
                crate::schema::insights::result_window_start.eq(Some(evaluation.window_start())),
                crate::schema::insights::result_window_end.eq(Some(evaluation.window_end())),
                crate::schema::insights::result_sample_count.eq(Some(evaluation.sample_count())),
                crate::schema::insights::evaluated_at.eq(Some(evaluation.evaluated_at())),
                crate::schema::insights::updated_at.eq(now),
            ))
            .returning(InsightRow::as_select())
            .get_at_most_one(connection)
            .await?
        },
        ExpectedEvaluationState::Evaluated { outcome: previous_outcome, previous_evaluated_at } => {
            assert!(evaluation.evaluated_at() >= previous_evaluated_at);
            diesel::update(
                crate::schema::insights::table.filter(
                    crate::schema::insights::id
                        .eq(insight_id)
                        .and(crate::schema::insights::state.eq(previous_outcome.as_state()))
                        .and(crate::schema::insights::evaluated_at.eq(Some(previous_evaluated_at))),
                ),
            )
            .set((
                crate::schema::insights::state.eq(outcome.as_state()),
                crate::schema::insights::result_value.eq(Some(evaluation.result_value().get())),
                crate::schema::insights::result_window_start.eq(Some(evaluation.window_start())),
                crate::schema::insights::result_window_end.eq(Some(evaluation.window_end())),
                crate::schema::insights::result_sample_count.eq(Some(evaluation.sample_count())),
                crate::schema::insights::evaluated_at.eq(Some(evaluation.evaluated_at())),
                crate::schema::insights::updated_at.eq(now),
            ))
            .returning(InsightRow::as_select())
            .get_at_most_one(connection)
            .await?
        },
    };
    match updated {
        Some(row) => {
            let recorded = Insight::from_row(row)?;
            assert_eq!(recorded.lifecycle.state(), outcome.as_state());
            Ok(RecordEvaluationOutcome::Recorded(Box::new(recorded)))
        },
        None => Ok(RecordEvaluationOutcome::StateChanged),
    }
}
