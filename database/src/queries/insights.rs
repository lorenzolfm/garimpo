use crate::Run as _;
use diesel::PgJsonbExpressionMethods as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

const LEGACY_QUEUE: &str = "metrics:queue-wait:project";
pub const FLEET_QUEUE: &str = "metrics:queue-wait:fleet";
pub const LIST_LIMIT_MAX: u16 = 256;
pub const REFLECT_BATCH_MAX: u16 = 128;
pub const CARGO_LOG_CHUNKS_MAX: u16 = 64;
pub const CARGO_LOG_SCAN_JOBS_MAX: u16 = 128;
pub const CARGO_LOG_SCAN_BYTES_MAX: i32 = 512 * 1024;
const CARGO_LOG_SCAN_CHUNK_JOBS: usize = 32;
const CARGO_LOG_CHUNKS_PER_CHUNK_MAX: u16 = 2048;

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
const CARGO_LOG_SCAN_JOBS_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(CARGO_LOG_SCAN_JOBS_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };
const CARGO_LOG_CHUNKS_PER_CHUNK_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(CARGO_LOG_CHUNKS_PER_CHUNK_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

const IMPROVED: &str = "The issue was closed, and follow-up found that the metric improved.";

const _: () = assert!(LIST_LIMIT_MAX > 0);
const _: () = assert!(REFLECT_BATCH_MAX > 0);
const _: () = assert!(REFLECT_BATCH_MAX <= LIST_LIMIT_MAX);
const _: () = assert!(CARGO_LOG_CHUNKS_MAX > 0);
const _: () = assert!(CARGO_LOG_SCAN_JOBS_MAX > 0);
const _: () = assert!(CARGO_LOG_SCAN_BYTES_MAX > 0);
const _: () = assert!(CARGO_LOG_SCAN_CHUNK_JOBS > 0);
const _: () = assert!(CARGO_LOG_CHUNKS_MAX == 64);
const _: () = assert!(CARGO_LOG_SCAN_CHUNK_JOBS * 64 <= 2048);
const _: () = assert!(CARGO_LOG_CHUNKS_PER_CHUNK_MAX == 2048);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsightResolution {
    pub at: time::OffsetDateTime,
    pub reason: crate::types::NonEmptyText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsightListing {
    Current,
    CurrentAndResolved,
    History,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Insight {
    pub id: crate::types::InsightId,
    pub project_id: crate::types::ProjectId,
    pub signal_kind: crate::types::insights::InsightSignalKind,
    pub fingerprint: Option<crate::types::insights::InsightFingerprint>,
    pub target: crate::types::insights::InsightTarget,
    pub title: crate::types::insights::InsightTitle,
    pub summary: Option<crate::types::insights::InsightSummary>,
    pub action: crate::types::insights::InsightAction,
    pub evidence: crate::types::insights::InsightEvidence,
    pub options: crate::types::insights::InsightOptions,
    pub expected_impact: Option<crate::types::insights::InsightExpectedImpact>,
    pub confidence: crate::types::insights::InsightConfidence,
    pub rank_score: crate::types::insights::InsightRankScore,
    pub chosen_option: Option<crate::types::insights::InsightTitle>,
    pub expiry_reason: Option<crate::types::NonEmptyText>,
    pub previous_insight_id: Option<crate::types::InsightId>,
    pub recheck_note: Option<crate::types::NonEmptyText>,
    pub baseline_value: crate::types::insights::MetricValue,
    pub baseline_window_start: time::OffsetDateTime,
    pub baseline_window_end: time::OffsetDateTime,
    pub baseline_sample_count: crate::types::NonNegativeInteger,
    pub threshold_ratio: crate::types::insights::ThresholdRatio,
    pub reflect_window_days: crate::types::insights::ReflectWindowDays,
    pub reflect_min_runs: crate::types::insights::ReflectMinRuns,
    pub lifecycle: crate::types::insights::InsightLifecycle,
    pub resolution: Option<InsightResolution>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InsightWithProject {
    pub insight: Box<Insight>,
    pub project_slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SignalOutcomeCounts {
    pub improved: u32,
    pub no_change: u32,
    pub worse: u32,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_log_chunks)]
pub struct JobLogChunkForScan {
    pub stream: crate::types::JobLogStream,
    pub data: crate::types::ci::JobLogChunkData,
    pub created_at: time::OffsetDateTime,
}

#[derive(Debug, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks)]
struct JobLogScanWindowRow {
    job_id: crate::types::JobId,
    #[diesel(select_expression = database_schema::sql_functions::min_non_negative_bigint(
        crate::schema::job_log_chunks::seq
    ))]
    #[diesel(select_expression_type = database_schema::sql_functions::min_non_negative_bigint<
        crate::schema::job_log_chunks::seq
    >)]
    first_seq: Option<crate::types::NonNegativeBigint>,
    #[diesel(select_expression = database_schema::sql_functions::min_non_negative_integer(
        crate::schema::job_log_chunks::byte_offset
    ))]
    #[diesel(select_expression_type = database_schema::sql_functions::min_non_negative_integer<
        crate::schema::job_log_chunks::byte_offset
    >)]
    first_byte_offset: Option<crate::types::NonNegativeInteger>,
}

#[derive(Debug, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks)]
struct JobLogChunkForScanBatchRow {
    job_id: crate::types::JobId,
    stream: crate::types::JobLogStream,
    data: crate::types::ci::JobLogChunkData,
    created_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenInsightWithProject {
    pub insight_id: crate::types::InsightId,
    pub github_issue_number: crate::types::PositiveInteger,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackingInsight {
    pub id: crate::types::InsightId,
    pub project_id: crate::types::ProjectId,
    pub fingerprint: Option<crate::types::insights::InsightFingerprint>,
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
    pub fingerprint: Option<crate::types::insights::InsightFingerprint>,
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
    pub signal_kind: crate::types::insights::InsightSignalKind,
    pub fingerprint: Option<crate::types::insights::InsightFingerprint>,
    pub target: crate::types::insights::InsightTarget,
    pub title: crate::types::insights::InsightTitle,
    pub summary: Option<crate::types::insights::InsightSummary>,
    pub action: crate::types::insights::InsightAction,
    pub evidence: crate::types::insights::InsightEvidence,
    pub options: crate::types::insights::InsightOptions,
    pub expected_impact: Option<crate::types::insights::InsightExpectedImpact>,
    pub confidence: crate::types::insights::InsightConfidence,
    pub rank_score: crate::types::insights::InsightRankScore,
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
pub enum UpsertSuggestedOutcome {
    Created(Box<Insight>),
    Updated(Box<Insight>),
    AlreadyTrackedOrDismissed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LinkIssueOutcome {
    Linked(Box<Insight>),
    NotOpenOrAlreadyLinked,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DismissInsightOutcome {
    Dismissed(Box<Insight>),
    NotOpen,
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
#[diesel(table_name = crate::schema::insights)]
struct InsightRow {
    id: crate::types::InsightId,
    project_id: crate::types::ProjectId,
    signal_kind: crate::types::insights::InsightSignalKind,
    fingerprint: Option<crate::types::insights::InsightFingerprint>,
    metric: crate::types::insights::InsightMetric,
    scope_kind: crate::types::insights::InsightScopeKind,
    scope_value: Option<crate::types::NonEmptyText>,
    title: crate::types::insights::InsightTitle,
    summary: Option<crate::types::insights::InsightSummary>,
    action: crate::types::insights::InsightAction,
    evidence_json: serde_json::Value,
    options_json: serde_json::Value,
    expected_impact: Option<crate::types::insights::InsightExpectedImpact>,
    confidence: f64,
    rank_score: f64,
    chosen_option: Option<crate::types::insights::InsightTitle>,
    expiry_reason: Option<crate::types::NonEmptyText>,
    previous_insight_id: Option<crate::types::InsightId>,
    recheck_note: Option<crate::types::NonEmptyText>,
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
    resolved_at: Option<time::OffsetDateTime>,
    resolved_reason: Option<crate::types::NonEmptyText>,
    created_at: time::OffsetDateTime,
    updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct ProjectRepoRow {
    id: crate::types::ProjectId,
    slug: crate::types::ProjectSlug,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
    installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::insights)]
struct SignalOutcomeRow {
    signal_kind: crate::types::insights::InsightSignalKind,
    state: crate::types::insights::InsightState,
}

fn has_any_result_field(
    result_value: Option<f64>,
    result_window_start: Option<time::OffsetDateTime>,
    result_window_end: Option<time::OffsetDateTime>,
    result_sample_count: Option<crate::types::NonNegativeInteger>,
    evaluated_at: Option<time::OffsetDateTime>,
) -> bool {
    result_value.is_some()
        || result_window_start.is_some()
        || result_window_end.is_some()
        || result_sample_count.is_some()
        || evaluated_at.is_some()
}

fn ensure_no_tracking_or_result_fields(
    id: crate::types::InsightId,
    state_label: &str,
    tracking_started_at: Option<time::OffsetDateTime>,
    has_result: bool,
) -> Result<(), crate::Error> {
    if tracking_started_at.is_some() || has_result {
        return Err(corrupt_insight(
            id,
            &format!("{state_label} insight holds tracking or result fields"),
        ));
    }
    Ok(())
}

fn require_tracking_fields(
    id: crate::types::InsightId,
    state_label: &str,
    github_issue_number: Option<crate::types::PositiveInteger>,
    tracking_started_at: Option<time::OffsetDateTime>,
) -> Result<(crate::types::PositiveInteger, time::OffsetDateTime), crate::Error> {
    let Some(issue) = github_issue_number else {
        return Err(corrupt_insight(
            id,
            &format!("{state_label} insight missing github_issue_number"),
        ));
    };
    let Some(started_at) = tracking_started_at else {
        return Err(corrupt_insight(
            id,
            &format!("{state_label} insight missing tracking_started_at"),
        ));
    };
    Ok((issue, started_at))
}

fn assert_new_insight(input: &NewInsight, now: crate::TransactionAt) {
    assert!(input.baseline_window_end > input.baseline_window_start);
    assert!(input.baseline_window_end <= now.get());
    assert_eq!(input.baseline_value.metric(), input.target.metric());
    assert!(input.evidence.validate().is_ok());
}

fn parse_open_insight(row: InsightRow) -> Result<Insight, crate::Error> {
    let insight = Insight::from_row(row)?;
    assert_eq!(insight.lifecycle.state(), crate::types::insights::InsightState::Open);
    Ok(insight)
}

#[derive(Clone, Copy)]
enum InsertConflict {
    Error,
    DoNothing,
}

async fn insert_open_insight(
    connection: &mut crate::WriteConnection<'_>,
    input: &NewInsight,
    now: crate::TransactionAt,
    previous_insight_id: Option<crate::types::InsightId>,
    on_conflict: InsertConflict,
) -> Result<Option<Insight>, crate::Error> {
    let public_id = crate::types::Uuidv7::new(now);
    let scope_value = input.target.scope().scope_value();
    let evidence_json = input.evidence.to_json();
    let options_json = input.options.to_json();
    let insert = diesel::insert_into(crate::schema::insights::table).values((
        (
            crate::schema::insights::previous_insight_id.eq(previous_insight_id),
            crate::schema::insights::public_id.eq(public_id),
            crate::schema::insights::project_id.eq(input.project_id),
            crate::schema::insights::signal_kind.eq(input.signal_kind),
            crate::schema::insights::fingerprint.eq(&input.fingerprint),
            crate::schema::insights::metric.eq(input.target.metric()),
            crate::schema::insights::scope_kind.eq(input.target.scope().kind()),
            crate::schema::insights::scope_value.eq(scope_value),
            crate::schema::insights::title.eq(&input.title),
            crate::schema::insights::summary.eq(&input.summary),
            crate::schema::insights::action.eq(&input.action),
            crate::schema::insights::evidence_json.eq(evidence_json),
            crate::schema::insights::options_json.eq(options_json),
            crate::schema::insights::expected_impact.eq(&input.expected_impact),
            crate::schema::insights::confidence.eq(input.confidence.get()),
            crate::schema::insights::rank_score.eq(input.rank_score.get()),
            crate::schema::insights::chosen_option.eq(None::<crate::types::insights::InsightTitle>),
        ),
        (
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
        ),
    ));
    let row: Option<InsightRow> = match on_conflict {
        InsertConflict::Error => {
            Some(insert.returning(InsightRow::as_select()).get_one(connection).await?)
        },
        InsertConflict::DoNothing => {
            insert
                .on_conflict_do_nothing()
                .returning(InsightRow::as_select())
                .get_at_most_one(connection)
                .await?
        },
    };
    row.map(parse_open_insight).transpose()
}

type UnclaimedHandoff = diesel::dsl::Or<
    diesel::dsl::IsNull<crate::schema::insights::handoff_until>,
    diesel::dsl::Le<crate::schema::insights::handoff_until, time::OffsetDateTime>,
    diesel::sql_types::Nullable<diesel::sql_types::Bool>,
>;

fn unclaimed_handoff(at: time::OffsetDateTime) -> UnclaimedHandoff {
    crate::schema::insights::handoff_until
        .is_null()
        .or(crate::schema::insights::handoff_until.le(at))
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
            signal_kind,
            fingerprint,
            metric,
            scope_kind,
            scope_value,
            title,
            summary,
            action,
            evidence_json,
            options_json,
            expected_impact,
            confidence,
            rank_score,
            chosen_option,
            expiry_reason,
            previous_insight_id,
            recheck_note,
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
            resolved_at,
            resolved_reason,
            created_at,
            updated_at,
        } = row;
        let resolution = match (resolved_at, resolved_reason) {
            (None, None) => None,
            (Some(at), Some(reason)) if github_issue_number.is_some() => (state
                != crate::types::insights::InsightState::Dismissed)
                .then_some(InsightResolution { at, reason }),
            _ => return Err(corrupt_insight(id, "resolution is incomplete or on an unfiled card")),
        };
        let unfiled =
            state == crate::types::insights::InsightState::Open && github_issue_number.is_none();
        let recheck_note = recheck_note.filter(|_| unfiled);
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
        let evidence = crate::types::insights::InsightEvidence::from_json(&evidence_json)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let options = crate::types::insights::InsightOptions::from_json(&options_json)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let confidence = crate::types::insights::InsightConfidence::try_new(confidence)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let rank_score = crate::types::insights::InsightRankScore::try_new(rank_score)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        if chosen_option.is_some() && github_issue_number.is_none() {
            return Err(corrupt_insight(id, "chosen_option set without github_issue_number"));
        }
        let baseline_value = crate::types::insights::MetricValue::try_new(metric, baseline_value)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let threshold_ratio = crate::types::insights::ThresholdRatio::try_new(threshold_ratio)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let reflect_window_days =
            crate::types::insights::ReflectWindowDays::try_new(*reflect_window_days)
                .map_err(|error| corrupt_insight(id, &error.to_string()))?;
        let reflect_min_runs = crate::types::insights::ReflectMinRuns::try_new(*reflect_min_runs)
            .map_err(|error| corrupt_insight(id, &error.to_string()))?;

        let has_result = has_any_result_field(
            result_value,
            result_window_start,
            result_window_end,
            result_sample_count,
            evaluated_at,
        );
        let lifecycle = match state {
            crate::types::insights::InsightState::Open => {
                ensure_no_tracking_or_result_fields(id, "open", tracking_started_at, has_result)?;
                crate::types::insights::InsightLifecycle::Open { github_issue_number }
            },
            crate::types::insights::InsightState::Dismissed => {
                ensure_no_tracking_or_result_fields(
                    id,
                    "dismissed",
                    tracking_started_at,
                    has_result,
                )?;
                crate::types::insights::InsightLifecycle::Dismissed { github_issue_number }
            },
            crate::types::insights::InsightState::Tracking => {
                let (issue, started_at) = require_tracking_fields(
                    id,
                    "tracking",
                    github_issue_number,
                    tracking_started_at,
                )?;
                if has_result {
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
                let (issue, started_at) = require_tracking_fields(
                    id,
                    "resolved",
                    github_issue_number,
                    tracking_started_at,
                )?;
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
                    | crate::types::insights::InsightState::Dismissed
                    | crate::types::insights::InsightState::Tracking => {
                        unreachable!("matched resolved insight states")
                    },
                }
            },
        };

        Ok(Self {
            id,
            project_id,
            signal_kind,
            fingerprint,
            target,
            title,
            summary,
            action,
            evidence,
            options,
            expected_impact,
            confidence,
            rank_score,
            chosen_option,
            expiry_reason,
            previous_insight_id,
            recheck_note,
            baseline_value,
            baseline_window_start,
            baseline_window_end,
            baseline_sample_count,
            threshold_ratio,
            reflect_window_days,
            reflect_min_runs,
            lifecycle,
            resolution,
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
    assert_new_insight(input, now);
    Ok(insert_open_insight(connection, input, now, None, InsertConflict::Error)
        .await?
        .unwrap_or_else(|| unreachable!("insert without conflict ignore returns a row")))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::insights)]
struct PreviousSuggestion {
    id: crate::types::InsightId,
    updated_at: time::OffsetDateTime,
}

pub async fn upsert_suggested_insight(
    connection: &mut crate::WriteConnection<'_>,
    input: &NewInsight,
) -> Result<UpsertSuggestedOutcome, crate::Error> {
    let now = connection.now();
    assert_new_insight(input, now);
    let Some(fingerprint) = input.fingerprint.as_ref() else {
        let created = create_insight(connection, input).await?;
        return Ok(UpsertSuggestedOutcome::Created(Box::new(created)));
    };
    let active_states = [
        crate::types::insights::InsightState::Open,
        crate::types::insights::InsightState::Tracking,
        crate::types::insights::InsightState::Dismissed,
    ];
    let fleet = fingerprint.as_str() == FLEET_QUEUE;
    let matching = || {
        let mut query = crate::schema::insights::table
            .filter(crate::schema::insights::fingerprint.eq(Some(fingerprint)))
            .order(crate::schema::insights::id.desc())
            .into_boxed();
        if !fleet {
            query = query.filter(crate::schema::insights::project_id.eq(input.project_id));
        }
        query
    };
    let existing: Option<InsightRow> = matching()
        .filter(crate::schema::insights::state.eq_any(active_states))
        .filter(crate::schema::insights::expiry_reason.is_null())
        .select(InsightRow::as_select())
        .load_at_most_one(connection)
        .await?;
    if let Some(row) = existing {
        if row.state == crate::types::insights::InsightState::Open
            && row.updated_at <= input.baseline_window_end
            && row.github_issue_number.is_none()
        {
            let updated: Option<InsightRow> = diesel::update(
                crate::schema::insights::table.filter(unclaimed_handoff(now.get())).filter(
                    crate::schema::insights::id
                        .eq(row.id)
                        .and(
                            crate::schema::insights::state
                                .eq(crate::types::insights::InsightState::Open),
                        )
                        .and(crate::schema::insights::github_issue_number.is_null()),
                ),
            )
            .set((
                crate::schema::insights::title.eq(&input.title),
                crate::schema::insights::summary.eq(&input.summary),
                crate::schema::insights::action.eq(&input.action),
                crate::schema::insights::evidence_json.eq(input.evidence.to_json()),
                crate::schema::insights::options_json.eq(input.options.to_json()),
                crate::schema::insights::expected_impact.eq(&input.expected_impact),
                crate::schema::insights::confidence.eq(input.confidence.get()),
                crate::schema::insights::rank_score.eq(input.rank_score.get()),
                crate::schema::insights::recheck_note.eq(None::<crate::types::NonEmptyText>),
                crate::schema::insights::updated_at.eq(now),
            ))
            .returning(InsightRow::as_select())
            .get_at_most_one(connection)
            .await?;
            return match updated {
                Some(updated_row) => {
                    let parsed = parse_open_insight(updated_row)?;
                    Ok(UpsertSuggestedOutcome::Updated(Box::new(parsed)))
                },
                None => Ok(UpsertSuggestedOutcome::AlreadyTrackedOrDismissed),
            };
        }
        return Ok(UpsertSuggestedOutcome::AlreadyTrackedOrDismissed);
    }
    let previous: Option<PreviousSuggestion> = matching()
        .select(PreviousSuggestion::as_select())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next();
    if previous.as_ref().is_some_and(|row| row.updated_at > input.baseline_window_end) {
        return Ok(UpsertSuggestedOutcome::AlreadyTrackedOrDismissed);
    }
    let mut previous_id = previous.map(|row| row.id);
    if fleet && previous_id.is_none() {
        let legacy = crate::types::insights::InsightFingerprint::parse(LEGACY_QUEUE.to_owned())
            .unwrap_or_else(|_| unreachable!("valid legacy queue fingerprint"));
        previous_id = crate::schema::insights::table
            .filter(crate::schema::insights::project_id.eq(input.project_id))
            .filter(crate::schema::insights::fingerprint.eq(Some(legacy)))
            .order(crate::schema::insights::id.desc())
            .select(crate::schema::insights::id)
            .load_up_to(connection, std::num::NonZeroU16::MIN)
            .await?
            .into_iter()
            .next();
    }
    match insert_open_insight(connection, input, now, previous_id, InsertConflict::DoNothing)
        .await?
    {
        Some(created) => Ok(UpsertSuggestedOutcome::Created(Box::new(created))),
        None => Ok(UpsertSuggestedOutcome::AlreadyTrackedOrDismissed),
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::insights)]
pub struct OpenSuggestion {
    pub id: crate::types::InsightId,
    #[diesel(
        select_expression = crate::schema::insights::fingerprint.assume_not_null(),
        select_expression_type = diesel::dsl::AssumeNotNull<crate::schema::insights::fingerprint>,
    )]
    pub fingerprint: crate::types::insights::InsightFingerprint,
    pub scope_value: Option<crate::types::NonEmptyText>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecheckVerdict {
    Keep,
    Confirmed,
    Expire(std::borrow::Cow<'static, str>),
    Unverified(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecheckScope {
    Project(crate::types::ProjectId),
    FleetQueue,
}

type ScopedInsights<'query> = crate::schema::insights::BoxedQuery<'query, diesel::pg::Pg>;

impl RecheckScope {
    fn narrow(self, query: ScopedInsights<'_>) -> ScopedInsights<'_> {
        match self {
            Self::Project(project_id) => {
                query.filter(crate::schema::insights::project_id.eq(project_id))
            },
            Self::FleetQueue => {
                let queues = [FLEET_QUEUE, LEGACY_QUEUE].map(|key| {
                    crate::types::insights::InsightFingerprint::parse(key.to_owned())
                        .unwrap_or_else(|_| unreachable!("valid queue fingerprint"))
                });
                query.filter(crate::schema::insights::fingerprint.eq_any(queues))
            },
        }
    }
}

#[track_caller]
fn load_recheck_page(
    connection: &mut crate::WriteConnection<'_>,
    query: ScopedInsights<'_>,
    scope: RecheckScope,
    observed_at: time::OffsetDateTime,
    after: Option<crate::types::InsightId>,
) -> impl Future<Output = Result<Vec<OpenSuggestion>, crate::Error>> + Send {
    let mut query = scope.narrow(
        query
            .filter(crate::schema::insights::fingerprint.is_not_null())
            .filter(crate::schema::insights::updated_at.le(observed_at)),
    );
    if let Some(last) = after {
        query = query.filter(crate::schema::insights::id.gt(last));
    }
    query
        .order(crate::schema::insights::id.asc())
        .select(OpenSuggestion::as_select())
        .load_up_to(connection, LIST_LIMIT_MAX_NZ)
}

pub async fn recheck_open_suggestions(
    connection: &mut crate::WriteConnection<'_>,
    scope: RecheckScope,
    observed_at: time::OffsetDateTime,
    judge: &(dyn Fn(&OpenSuggestion) -> RecheckVerdict + Sync),
) -> Result<(), crate::Error> {
    assert!(observed_at <= connection.now().get());
    let mut after = None;
    loop {
        let query = crate::schema::insights::table
            .filter(crate::schema::insights::state.eq(crate::types::insights::InsightState::Open))
            .filter(crate::schema::insights::github_issue_number.is_null())
            .filter(unclaimed_handoff(observed_at))
            .into_boxed();
        let rows = load_recheck_page(connection, query, scope, observed_at, after).await?;
        let mut by_verdict: std::collections::BTreeMap<
            RecheckVerdict,
            Vec<crate::types::InsightId>,
        > = std::collections::BTreeMap::new();
        for row in &rows {
            by_verdict.entry(judge(row)).or_default().push(row.id);
        }
        for (verdict, ids) in by_verdict {
            settle_suggestions(connection, &verdict, &ids).await?;
        }
        if rows.len() < usize::from(LIST_LIMIT_MAX) {
            break;
        }
        after = rows.last().map(|row| row.id);
    }
    Ok(())
}

pub async fn recheck_filed_suggestions(
    connection: &mut crate::WriteConnection<'_>,
    scope: RecheckScope,
    observed_at: time::OffsetDateTime,
    judge: &(dyn Fn(&OpenSuggestion) -> RecheckVerdict + Sync),
) -> Result<(), crate::Error> {
    assert!(observed_at <= connection.now().get());
    let mut after = None;
    loop {
        let query = crate::schema::insights::table
            .filter(
                crate::schema::insights::state.ne(crate::types::insights::InsightState::Dismissed),
            )
            .filter(crate::schema::insights::github_issue_number.is_not_null())
            .into_boxed();
        let rows = load_recheck_page(connection, query, scope, observed_at, after).await?;
        let mut returning = Vec::new();
        let mut gone: std::collections::BTreeMap<_, Vec<crate::types::InsightId>> =
            std::collections::BTreeMap::new();
        for row in &rows {
            match judge(row) {
                RecheckVerdict::Keep | RecheckVerdict::Unverified(_) => {},
                RecheckVerdict::Confirmed => returning.push(row.id),
                RecheckVerdict::Expire(reason) => gone.entry(reason).or_default().push(row.id),
            }
        }
        for (reason, ids) in gone {
            resolve_insights(connection, &ids, &reason).await?;
        }
        return_insights(connection, &returning).await?;
        if rows.len() < usize::from(LIST_LIMIT_MAX) {
            break;
        }
        after = rows.last().map(|row| row.id);
    }
    Ok(())
}

async fn resolve_insights(
    connection: &mut crate::WriteConnection<'_>,
    ids: &[crate::types::InsightId],
    reason: &str,
) -> Result<(), crate::Error> {
    assert!(ids.len() <= usize::from(LIST_LIMIT_MAX));
    let reason = crate::types::NonEmptyText::try_from(reason.to_owned())
        .unwrap_or_else(|_| unreachable!("resolutions explain themselves"));
    let now = connection.now();
    diesel::update(
        crate::schema::insights::table
            .filter(crate::schema::insights::id.eq_any(ids))
            .filter(crate::schema::insights::github_issue_number.is_not_null())
            .filter(
                crate::schema::insights::state.ne(crate::types::insights::InsightState::Dismissed),
            )
            .filter(crate::schema::insights::resolved_at.is_null()),
    )
    .set((
        crate::schema::insights::resolved_at.eq(Some(now.get())),
        crate::schema::insights::resolved_reason.eq(Some(reason)),
        crate::schema::insights::updated_at.eq(now),
    ))
    .execute_at_most(connection, ids.len())
    .await?;
    Ok(())
}

async fn return_insights(
    connection: &mut crate::WriteConnection<'_>,
    ids: &[crate::types::InsightId],
) -> Result<(), crate::Error> {
    assert!(ids.len() <= usize::from(LIST_LIMIT_MAX));
    let unfinished = [
        crate::types::insights::InsightState::Open,
        crate::types::insights::InsightState::Tracking,
    ];
    let now = connection.now();
    diesel::update(
        crate::schema::insights::table
            .filter(crate::schema::insights::id.eq_any(ids))
            .filter(crate::schema::insights::state.eq_any(unfinished))
            .filter(crate::schema::insights::resolved_at.is_not_null()),
    )
    .set((
        crate::schema::insights::resolved_at.eq(None::<time::OffsetDateTime>),
        crate::schema::insights::resolved_reason.eq(None::<crate::types::NonEmptyText>),
        crate::schema::insights::updated_at.eq(now),
    ))
    .execute_at_most(connection, ids.len())
    .await?;
    Ok(())
}

async fn settle_suggestions(
    connection: &mut crate::WriteConnection<'_>,
    verdict: &RecheckVerdict,
    ids: &[crate::types::InsightId],
) -> Result<(), crate::Error> {
    assert!(ids.len() <= usize::from(LIST_LIMIT_MAX));
    let (state, expiry_reason, recheck_note) = match verdict {
        RecheckVerdict::Keep => return Ok(()),
        RecheckVerdict::Confirmed => (crate::types::insights::InsightState::Open, None, None),
        RecheckVerdict::Expire(reason) => (
            crate::types::insights::InsightState::Dismissed,
            Some(reason.clone().into_owned()),
            None,
        ),
        RecheckVerdict::Unverified(note) => {
            (crate::types::insights::InsightState::Open, None, Some(note.clone()))
        },
    };
    let [expiry_reason, recheck_note] = [expiry_reason, recheck_note].map(|text| {
        text.map(|raw| {
            crate::types::NonEmptyText::try_from(raw)
                .unwrap_or_else(|_| unreachable!("recheck verdicts explain themselves"))
        })
    });
    let now = connection.now();
    diesel::update(
        crate::schema::insights::table
            .filter(crate::schema::insights::id.eq_any(ids))
            .filter(crate::schema::insights::state.eq(crate::types::insights::InsightState::Open))
            .filter(crate::schema::insights::github_issue_number.is_null())
            .filter(unclaimed_handoff(now.get()))
            .filter(crate::schema::insights::updated_at.le(now)),
    )
    .set((
        crate::schema::insights::state.eq(state),
        crate::schema::insights::handoff_until.eq(None::<time::OffsetDateTime>),
        crate::schema::insights::expiry_reason.eq(expiry_reason),
        crate::schema::insights::recheck_note.eq(recheck_note),
        crate::schema::insights::updated_at.eq(now),
    ))
    .execute_at_most(connection, ids.len())
    .await?;
    Ok(())
}

pub async fn get_insight_with_project(
    connection: &mut crate::ReadConnection<'_>,
    insight_id: crate::types::InsightId,
) -> Result<Option<InsightWithProject>, crate::Error> {
    let Some(row) = crate::schema::insights::table
        .find(insight_id)
        .select(InsightRow::as_select())
        .load_at_most_one(connection)
        .await?
    else {
        return Ok(None);
    };
    let insight = Insight::from_row(row)?;
    let project: ProjectRepoRow = crate::schema::projects::table
        .find(insight.project_id)
        .select(ProjectRepoRow::as_select())
        .load_one(connection)
        .await?;
    Ok(Some(InsightWithProject {
        insight: Box::new(insight),
        project_slug: project.slug,
        github_owner: project.github_owner,
        github_repo: project.github_repo,
        installation_id: project.installation_id,
    }))
}

pub async fn reserve_handoff(
    connection: &mut crate::WriteConnection<'_>,
    insight_id: crate::types::InsightId,
) -> Result<Option<time::OffsetDateTime>, crate::Error> {
    let now = connection.now();
    let until = now.get() + time::Duration::minutes(5);
    diesel::update(
        crate::schema::insights::table
            .filter(crate::schema::insights::id.eq(insight_id))
            .filter(crate::schema::insights::state.eq(crate::types::insights::InsightState::Open))
            .filter(crate::schema::insights::github_issue_number.is_null())
            .filter(unclaimed_handoff(now.get())),
    )
    .set(crate::schema::insights::handoff_until.eq(Some(until)))
    .returning(crate::schema::insights::id)
    .get_at_most_one::<crate::types::InsightId>(connection)
    .await
    .map(|id| id.map(|_| until))
}

pub async fn release_handoff(
    connection: &mut crate::WriteConnection<'_>,
    insight_id: crate::types::InsightId,
    until: time::OffsetDateTime,
) -> Result<(), crate::Error> {
    diesel::update(
        crate::schema::insights::table
            .filter(crate::schema::insights::id.eq(insight_id))
            .filter(crate::schema::insights::handoff_until.eq(Some(until))),
    )
    .set(crate::schema::insights::handoff_until.eq(None::<time::OffsetDateTime>))
    .execute_at_most(connection, 1)
    .await?;
    Ok(())
}

pub async fn link_insight_issue(
    connection: &mut crate::WriteConnection<'_>,
    insight_id: crate::types::InsightId,
    until: time::OffsetDateTime,
    github_issue_number: crate::types::PositiveInteger,
    chosen_option: Option<&crate::types::insights::InsightTitle>,
) -> Result<LinkIssueOutcome, crate::Error> {
    let now = connection.now();
    let updated: Option<InsightRow> = diesel::update(
        crate::schema::insights::table
            .filter(crate::schema::insights::handoff_until.eq(Some(until)))
            .filter(
                crate::schema::insights::id
                    .eq(insight_id)
                    .and(
                        crate::schema::insights::state
                            .eq(crate::types::insights::InsightState::Open),
                    )
                    .and(crate::schema::insights::github_issue_number.is_null()),
            ),
    )
    .set((
        crate::schema::insights::handoff_until.eq(None::<time::OffsetDateTime>),
        crate::schema::insights::github_issue_number.eq(Some(github_issue_number)),
        crate::schema::insights::chosen_option.eq(chosen_option),
        crate::schema::insights::recheck_note.eq(None::<crate::types::NonEmptyText>),
        crate::schema::insights::updated_at.eq(now),
    ))
    .returning(InsightRow::as_select())
    .get_at_most_one(connection)
    .await?;
    match updated {
        Some(row) => {
            let linked = Insight::from_row(row)?;
            assert_eq!(linked.lifecycle.github_issue_number(), Some(github_issue_number));
            assert_eq!(linked.chosen_option.as_ref(), chosen_option);
            Ok(LinkIssueOutcome::Linked(Box::new(linked)))
        },
        None => Ok(LinkIssueOutcome::NotOpenOrAlreadyLinked),
    }
}

pub async fn dismiss_insight(
    connection: &mut crate::WriteConnection<'_>,
    insight_id: crate::types::InsightId,
) -> Result<DismissInsightOutcome, crate::Error> {
    let now = connection.now();
    let updated: Option<InsightRow> = diesel::update(
        crate::schema::insights::table.filter(unclaimed_handoff(now.get())).filter(
            crate::schema::insights::id
                .eq(insight_id)
                .and(crate::schema::insights::state.eq(crate::types::insights::InsightState::Open)),
        ),
    )
    .set((
        crate::schema::insights::state.eq(crate::types::insights::InsightState::Dismissed),
        crate::schema::insights::resolved_at.eq(None::<time::OffsetDateTime>),
        crate::schema::insights::resolved_reason.eq(None::<crate::types::NonEmptyText>),
        crate::schema::insights::handoff_until.eq(None::<time::OffsetDateTime>),
        crate::schema::insights::recheck_note.eq(None::<crate::types::NonEmptyText>),
        crate::schema::insights::updated_at.eq(now),
    ))
    .returning(InsightRow::as_select())
    .get_at_most_one(connection)
    .await?;
    match updated {
        Some(row) => {
            let dismissed = Insight::from_row(row)?;
            assert_eq!(
                dismissed.lifecycle.state(),
                crate::types::insights::InsightState::Dismissed
            );
            Ok(DismissInsightOutcome::Dismissed(Box::new(dismissed)))
        },
        None => Ok(DismissInsightOutcome::NotOpen),
    }
}

pub async fn list_insights(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<Insight>, crate::Error> {
    list_insights_filtered(connection, project_id, None, InsightListing::Current, None, limit).await
}

pub async fn list_insights_filtered(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    signal_kind: Option<crate::types::insights::InsightSignalKind>,
    listing: InsightListing,
    focus_id: Option<crate::types::InsightId>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<Insight>, crate::Error> {
    assert!(limit.get() <= LIST_LIMIT_MAX);
    let mut query = crate::schema::insights::table.into_boxed();
    if let Some(project_id) = project_id {
        let affected = serde_json::json!({"affected_projects": [{"id": *project_id}]});
        query = query.filter(
            crate::schema::insights::project_id
                .eq(project_id)
                .or(crate::schema::insights::evidence_json.contains(affected)),
        );
    }
    if let Some(signal_kind) = signal_kind {
        query = query.filter(crate::schema::insights::signal_kind.eq(signal_kind));
    }
    if listing != InsightListing::History {
        query = query.filter(
            crate::schema::insights::state.ne(crate::types::insights::InsightState::Dismissed),
        );
    }
    if listing == InsightListing::Current {
        query = match focus_id {
            Some(id) => query.filter(
                crate::schema::insights::resolved_at
                    .is_null()
                    .or(crate::schema::insights::id.eq(id)),
            ),
            None => query.filter(crate::schema::insights::resolved_at.is_null()),
        };
    }
    if let Some(id) = focus_id {
        query = query.order(crate::schema::insights::id.eq(id).desc());
    }
    let rows: Vec<InsightRow> = query
        .then_order_by((
            crate::schema::insights::rank_score.desc(),
            crate::schema::insights::confidence.desc(),
            crate::schema::insights::created_at.desc(),
            crate::schema::insights::id.desc(),
        ))
        .select(InsightRow::as_select())
        .load_up_to(connection, limit)
        .await?;
    let insights: Vec<Insight> =
        rows.into_iter().map(Insight::from_row).collect::<Result<Vec<_>, _>>()?;
    assert!(insights.len() <= usize::from(limit.get()));
    Ok(insights)
}

fn active_insights_filter() -> Box<
    dyn diesel::BoxableExpression<
            crate::schema::insights::table,
            diesel::pg::Pg,
            SqlType = diesel::sql_types::Bool,
        >,
> {
    let active = [
        crate::types::insights::InsightState::Open,
        crate::types::insights::InsightState::Tracking,
    ];
    Box::new(
        crate::schema::insights::state
            .eq_any(active)
            .and(crate::schema::insights::resolved_at.is_null()),
    )
}

pub async fn list_for_inbox(
    connection: &mut crate::ReadConnection<'_>,
    part: crate::queries::inbox::Part,
) -> Result<crate::Page<Insight>, crate::Error> {
    let is_active = active_insights_filter();
    let query = crate::schema::insights::table
        .select(InsightRow::as_select())
        .order((crate::schema::insights::updated_at.desc(), crate::schema::insights::id.desc()));
    let rows = match part {
        crate::queries::inbox::Part::Active => {
            query.filter(is_active).load_page(connection, part.rows_max()).await?
        },
        crate::queries::inbox::Part::Finished => {
            query.filter(diesel::dsl::not(is_active)).load_page(connection, part.rows_max()).await?
        },
    };
    rows.try_map(Insight::from_row)
}

pub async fn list_for_act_now(
    connection: &mut crate::ReadConnection<'_>,
    watched: &[crate::types::InsightId],
) -> Result<crate::Page<Insight>, crate::Error> {
    assert!(watched.len() <= usize::from(crate::queries::inbox::TRACKED_MAX.get()));
    let is_active = active_insights_filter();
    let query = crate::schema::insights::table
        .select(InsightRow::as_select())
        .order((crate::schema::insights::updated_at.desc(), crate::schema::insights::id.desc()));
    let rows = if watched.is_empty() {
        query.filter(is_active).load_page(connection, crate::queries::inbox::ACTIVE_MAX).await?
    } else {
        query
            .filter(is_active.or(crate::schema::insights::id.eq_any(watched)))
            .load_page(connection, crate::queries::inbox::ITEMS_MAX)
            .await?
    };
    rows.try_map(Insight::from_row)
}

pub async fn list_signal_outcome_counts(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<
    std::collections::BTreeMap<crate::types::insights::InsightSignalKind, SignalOutcomeCounts>,
    crate::Error,
> {
    let resolved = [
        crate::types::insights::InsightState::Improved,
        crate::types::insights::InsightState::NoChange,
        crate::types::insights::InsightState::Worse,
    ];
    let rows: Vec<SignalOutcomeRow> = crate::schema::insights::table
        .filter(
            crate::schema::insights::project_id
                .eq(project_id)
                .and(crate::schema::insights::state.eq_any(resolved)),
        )
        .order(crate::schema::insights::id.desc())
        .select(SignalOutcomeRow::as_select())
        .load_up_to(connection, LIST_LIMIT_MAX_NZ)
        .await?;
    let mut out: std::collections::BTreeMap<
        crate::types::insights::InsightSignalKind,
        SignalOutcomeCounts,
    > = std::collections::BTreeMap::new();
    for row in rows {
        let entry = out.entry(row.signal_kind).or_default();
        match row.state {
            crate::types::insights::InsightState::Improved => {
                entry.improved = entry.improved.saturating_add(1);
            },
            crate::types::insights::InsightState::NoChange => {
                entry.no_change = entry.no_change.saturating_add(1);
            },
            crate::types::insights::InsightState::Worse => {
                entry.worse = entry.worse.saturating_add(1);
            },
            crate::types::insights::InsightState::Open
            | crate::types::insights::InsightState::Dismissed
            | crate::types::insights::InsightState::Tracking => {},
        }
    }
    Ok(out)
}

fn append_batch_chunks(
    out: &mut std::collections::BTreeMap<crate::types::JobId, Vec<JobLogChunkForScan>>,
    rows: Vec<JobLogChunkForScanBatchRow>,
) {
    for row in rows {
        out.entry(row.job_id).or_default().push(JobLogChunkForScan {
            stream: row.stream,
            data: row.data,
            created_at: row.created_at,
        });
    }
}

type LogChunkInCurrentAttempt = diesel::dsl::Or<
    diesel::dsl::Ge<
        diesel::dsl::Nullable<crate::schema::job_log_chunks::seq>,
        crate::schema::jobs::first_log_seq,
    >,
    diesel::dsl::And<
        diesel::dsl::IsNull<crate::schema::jobs::first_log_seq>,
        diesel::dsl::Or<
            diesel::dsl::Le<crate::schema::jobs::attempt, crate::types::NonNegativeSmallint>,
            diesel::dsl::Between<
                diesel::dsl::Nullable<crate::schema::job_log_chunks::created_at>,
                crate::schema::jobs::started_at,
                crate::schema::jobs::finished_at,
            >,
            diesel::sql_types::Nullable<diesel::sql_types::Bool>,
        >,
        diesel::sql_types::Nullable<diesel::sql_types::Bool>,
    >,
    diesel::sql_types::Nullable<diesel::sql_types::Bool>,
>;

fn log_chunk_in_current_attempt() -> LogChunkInCurrentAttempt {
    let attempt_one =
        crate::types::NonNegativeSmallint::try_from(1).unwrap_or_else(|_| unreachable!());
    crate::schema::job_log_chunks::seq.nullable().ge(crate::schema::jobs::first_log_seq).or(
        crate::schema::jobs::first_log_seq.is_null().and(
            crate::schema::jobs::attempt.le(attempt_one).or(
                crate::schema::job_log_chunks::created_at
                    .nullable()
                    .between(crate::schema::jobs::started_at, crate::schema::jobs::finished_at),
            ),
        ),
    )
}

type ScanChunksQuery<'query> = diesel::helper_types::IntoBoxed<
    'query,
    diesel::dsl::InnerJoin<crate::schema::job_log_chunks::table, crate::schema::jobs::table>,
    diesel::pg::Pg,
>;

#[track_caller]
fn load_scan_batch_chunks<'query, 'conn>(
    connection: &'query mut crate::ReadConnection<'conn>,
    query: ScanChunksQuery<'query>,
    out: &'query mut std::collections::BTreeMap<crate::types::JobId, Vec<JobLogChunkForScan>>,
) -> impl Future<Output = Result<(), crate::Error>> + 'query
where
    'conn: 'query,
{
    let rows = query
        .filter(log_chunk_in_current_attempt())
        .order((
            crate::schema::job_log_chunks::job_id.asc(),
            crate::schema::job_log_chunks::seq.asc(),
        ))
        .select(JobLogChunkForScanBatchRow::as_select())
        .load_up_to(connection, CARGO_LOG_CHUNKS_PER_CHUNK_MAX_NZ);
    async move {
        append_batch_chunks(out, rows.await?);
        Ok(())
    }
}

pub async fn list_job_log_chunks_for_scan_batch(
    connection: &mut crate::ReadConnection<'_>,
    job_ids: &[crate::types::JobId],
) -> Result<std::collections::BTreeMap<crate::types::JobId, Vec<JobLogChunkForScan>>, crate::Error>
{
    if job_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    assert!(job_ids.len() <= usize::from(CARGO_LOG_SCAN_JOBS_MAX));
    let windows: Vec<JobLogScanWindowRow> = crate::schema::job_log_chunks::table
        .inner_join(crate::schema::jobs::table)
        .filter(crate::schema::job_log_chunks::job_id.eq_any(job_ids))
        .filter(log_chunk_in_current_attempt())
        .group_by(crate::schema::job_log_chunks::job_id)
        .select(JobLogScanWindowRow::as_select())
        .load_up_to(connection, CARGO_LOG_SCAN_JOBS_MAX_NZ)
        .await?;
    if windows.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let mut standard_jobs = Vec::new();
    let mut offset_jobs = Vec::new();
    for window in windows {
        let (Some(first_seq), Some(first_byte_offset)) =
            (window.first_seq, window.first_byte_offset)
        else {
            continue;
        };
        if *first_seq == 0 && *first_byte_offset == 0 {
            standard_jobs.push(window.job_id);
        } else {
            offset_jobs.push((window.job_id, first_seq, first_byte_offset));
        }
    }
    let mut out = std::collections::BTreeMap::new();
    let seq_cap = crate::types::NonNegativeBigint::try_from(i64::from(CARGO_LOG_CHUNKS_MAX))
        .unwrap_or_else(|_| unreachable!());
    let byte_cap = crate::types::NonNegativeInteger::try_from(CARGO_LOG_SCAN_BYTES_MAX)
        .unwrap_or_else(|_| unreachable!());
    for chunk in standard_jobs.chunks(CARGO_LOG_SCAN_CHUNK_JOBS) {
        let query = crate::schema::job_log_chunks::table
            .inner_join(crate::schema::jobs::table)
            .filter(crate::schema::job_log_chunks::job_id.eq_any(chunk))
            .filter(crate::schema::job_log_chunks::seq.lt(seq_cap))
            .filter(crate::schema::job_log_chunks::byte_offset.lt(byte_cap))
            .into_boxed();
        load_scan_batch_chunks(connection, query, &mut out).await?;
    }
    for chunk in offset_jobs.chunks(CARGO_LOG_SCAN_CHUNK_JOBS) {
        let mut query = crate::schema::job_log_chunks::table
            .inner_join(crate::schema::jobs::table)
            .into_boxed();
        for &(job_id, first_seq, first_byte_offset) in chunk {
            let max_seq = crate::types::NonNegativeBigint::try_from(
                (*first_seq).saturating_add(i64::from(CARGO_LOG_CHUNKS_MAX)),
            )
            .unwrap_or_else(|_| unreachable!());
            let max_byte = crate::types::NonNegativeInteger::try_from(
                (*first_byte_offset).saturating_add(CARGO_LOG_SCAN_BYTES_MAX),
            )
            .unwrap_or_else(|_| unreachable!());
            query = query.or_filter(
                crate::schema::job_log_chunks::job_id
                    .eq(job_id)
                    .and(crate::schema::job_log_chunks::seq.ge(first_seq))
                    .and(crate::schema::job_log_chunks::seq.lt(max_seq))
                    .and(crate::schema::job_log_chunks::byte_offset.lt(max_byte)),
            );
        }
        load_scan_batch_chunks(connection, query, &mut out).await?;
    }
    Ok(out)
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
            fingerprint: insight.fingerprint,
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
                | crate::types::insights::InsightLifecycle::Dismissed { .. }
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
            fingerprint: insight.fingerprint,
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
    let filter: Box<
        dyn diesel::BoxableExpression<
                crate::schema::insights::table,
                diesel::pg::Pg,
                SqlType = diesel::sql_types::Nullable<diesel::sql_types::Bool>,
            >,
    > = match expected {
        ExpectedEvaluationState::Tracking => Box::new(
            crate::schema::insights::id
                .eq(insight_id)
                .and(
                    crate::schema::insights::state
                        .eq(crate::types::insights::InsightState::Tracking),
                )
                .nullable(),
        ),
        ExpectedEvaluationState::Evaluated { outcome: previous_outcome, previous_evaluated_at } => {
            assert!(evaluation.evaluated_at() >= previous_evaluated_at);
            Box::new(
                crate::schema::insights::id
                    .eq(insight_id)
                    .and(crate::schema::insights::state.eq(previous_outcome.as_state()))
                    .and(crate::schema::insights::evaluated_at.eq(Some(previous_evaluated_at))),
            )
        },
    };
    let updated: Option<InsightRow> = diesel::update(crate::schema::insights::table.filter(filter))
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
        .await?;
    let Some(row) = updated else {
        return Ok(RecordEvaluationOutcome::StateChanged);
    };
    let recorded = Insight::from_row(row)?;
    assert_eq!(recorded.lifecycle.state(), outcome.as_state());
    Ok(RecordEvaluationOutcome::Recorded(Box::new(settle_outcome(connection, recorded).await?)))
}

async fn settle_outcome(
    connection: &mut crate::WriteConnection<'_>,
    recorded: Insight,
) -> Result<Insight, crate::Error> {
    let now = connection.now();
    let resolution = match recorded.lifecycle.state() {
        crate::types::insights::InsightState::Improved if recorded.resolution.is_none() => {
            let reason = crate::types::NonEmptyText::try_from(IMPROVED.to_owned())
                .unwrap_or_else(|_| unreachable!("resolutions explain themselves"));
            Some((now.get(), reason))
        },
        crate::types::insights::InsightState::Worse if recorded.resolution.is_some() => None,
        _ => return Ok(recorded),
    };
    let (resolved_at, resolved_reason) = resolution.unzip();
    let row: InsightRow = diesel::update(crate::schema::insights::table.find(recorded.id))
        .set((
            crate::schema::insights::resolved_at.eq(resolved_at),
            crate::schema::insights::resolved_reason.eq(resolved_reason),
            crate::schema::insights::updated_at.eq(now),
        ))
        .returning(InsightRow::as_select())
        .get_one(connection)
        .await?;
    Insight::from_row(row)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartTrackingUpdate {
    pub insight_id: crate::types::InsightId,
    pub tracking_started_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordEvaluationUpdate {
    pub insight_id: crate::types::InsightId,
    pub expected: ExpectedEvaluationState,
    pub outcome: crate::types::insights::InsightOutcomeState,
    pub evaluation: crate::types::insights::InsightEvaluation,
}

struct StartTrackingInsightsBatch<'a> {
    ids: &'a [crate::types::InsightId],
    tracking_started_ats: &'a [time::OffsetDateTime],
    now: crate::TransactionAt,
    returning: diesel::dsl::AsSelect<InsightRow, diesel::pg::Pg>,
}

impl database_runtime::WritableCte for StartTrackingInsightsBatch<'_> {
    const WRITE: database_runtime::CteWrite = database_runtime::CteWrite::Update;
}

impl diesel::query_builder::QueryId for StartTrackingInsightsBatch<'_> {
    type QueryId = StartTrackingInsightsBatch<'static>;

    const HAS_STATIC_QUERY_ID: bool = true;
}

impl diesel::query_builder::Query for StartTrackingInsightsBatch<'_> {
    type SqlType = diesel::dsl::AsSelect<InsightRow, diesel::pg::Pg>;
}

impl diesel::query_builder::QueryFragment<diesel::pg::Pg> for StartTrackingInsightsBatch<'_> {
    fn walk_ast<'b>(
        &'b self,
        mut out: diesel::query_builder::AstPass<'_, 'b, diesel::pg::Pg>,
    ) -> diesel::QueryResult<()> {
        assert_ne!(self.ids.len(), 0);
        assert_eq!(self.tracking_started_ats.len(), self.ids.len());
        out.push_sql(
            "UPDATE \"insights\" \
             SET state = 'tracking', \
             tracking_started_at = u.tracking_started_at, \
             updated_at = ",
        );
        out.push_bind_param::<diesel::sql_types::Timestamptz, crate::TransactionAt>(&self.now)?;
        out.push_sql(" FROM unnest(");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::BigInt>,
            [crate::types::InsightId],
        >(self.ids)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Timestamptz>,
            [time::OffsetDateTime],
        >(self.tracking_started_ats)?;
        out.push_sql(
            ") AS u(id, tracking_started_at) \
             WHERE \"insights\".id = u.id \
             AND \"insights\".state = 'open' \
             AND \"insights\".github_issue_number IS NOT NULL \
             RETURNING ",
        );
        self.returning.walk_ast(out)
    }
}

pub async fn start_tracking_insights_batch(
    connection: &mut crate::WriteConnection<'_>,
    updates: &[StartTrackingUpdate],
) -> Result<Vec<Insight>, crate::Error> {
    assert!(updates.len() <= usize::from(LIST_LIMIT_MAX));
    assert!(updates.windows(2).all(|pair| *pair[0].insight_id < *pair[1].insight_id));
    if updates.is_empty() {
        return Ok(Vec::new());
    }
    let limit =
        u16::try_from(updates.len()).unwrap_or_else(|_| unreachable!("bounded by LIST_LIMIT_MAX"));
    let now = connection.now();
    let mut ids = Vec::with_capacity(updates.len());
    let mut tracking_started_ats = Vec::with_capacity(updates.len());
    for update in updates {
        ids.push(update.insight_id);
        tracking_started_ats.push(update.tracking_started_at);
    }
    let query = StartTrackingInsightsBatch {
        ids: &ids,
        tracking_started_ats: &tracking_started_ats,
        now,
        returning: InsightRow::as_select(),
    };
    let rows: Vec<InsightRow> = query.get_at_most(connection, limit).await?;
    let mut started = Vec::with_capacity(rows.len());
    for row in rows {
        let insight = Insight::from_row(row)?;
        assert_eq!(insight.lifecycle.state(), crate::types::insights::InsightState::Tracking);
        started.push(insight);
    }
    assert!(started.len() <= updates.len());
    Ok(started)
}

struct RecordEvaluationsBatch<'a> {
    ids: &'a [crate::types::InsightId],
    expected_states: &'a [crate::types::insights::InsightState],
    expected_evaluated_ats: &'a [Option<time::OffsetDateTime>],
    next_states: &'a [crate::types::insights::InsightState],
    result_values: &'a [f64],
    result_window_starts: &'a [time::OffsetDateTime],
    result_window_ends: &'a [time::OffsetDateTime],
    result_sample_counts: &'a [crate::types::NonNegativeInteger],
    evaluated_ats: &'a [time::OffsetDateTime],
    now: crate::TransactionAt,
    improved_reason: crate::types::NonEmptyText,
    returning: diesel::dsl::AsSelect<InsightRow, diesel::pg::Pg>,
}

impl database_runtime::WritableCte for RecordEvaluationsBatch<'_> {
    const WRITE: database_runtime::CteWrite = database_runtime::CteWrite::Update;
}

impl diesel::query_builder::QueryId for RecordEvaluationsBatch<'_> {
    type QueryId = RecordEvaluationsBatch<'static>;

    const HAS_STATIC_QUERY_ID: bool = true;
}

impl diesel::query_builder::Query for RecordEvaluationsBatch<'_> {
    type SqlType = diesel::dsl::AsSelect<InsightRow, diesel::pg::Pg>;
}

impl diesel::query_builder::QueryFragment<diesel::pg::Pg> for RecordEvaluationsBatch<'_> {
    fn walk_ast<'b>(
        &'b self,
        mut out: diesel::query_builder::AstPass<'_, 'b, diesel::pg::Pg>,
    ) -> diesel::QueryResult<()> {
        let len = self.ids.len();
        assert_ne!(len, 0);
        assert_eq!(self.expected_states.len(), len);
        assert_eq!(self.expected_evaluated_ats.len(), len);
        assert_eq!(self.next_states.len(), len);
        assert_eq!(self.result_values.len(), len);
        assert_eq!(self.result_window_starts.len(), len);
        assert_eq!(self.result_window_ends.len(), len);
        assert_eq!(self.result_sample_counts.len(), len);
        assert_eq!(self.evaluated_ats.len(), len);
        out.push_sql(
            "UPDATE \"insights\" \
             SET state = u.next_state, \
             result_value = u.result_value, \
             result_window_start = u.result_window_start, \
             result_window_end = u.result_window_end, \
             result_sample_count = u.result_sample_count, \
             evaluated_at = u.evaluated_at, \
             resolved_at = CASE \
             WHEN u.next_state = 'improved' AND \"insights\".resolved_at IS NULL THEN ",
        );
        out.push_bind_param::<diesel::sql_types::Timestamptz, crate::TransactionAt>(&self.now)?;
        out.push_sql(
            " WHEN u.next_state = 'worse' THEN NULL \
             ELSE \"insights\".resolved_at END, \
             resolved_reason = CASE \
             WHEN u.next_state = 'improved' AND \"insights\".resolved_at IS NULL THEN ",
        );
        out.push_bind_param::<crate::schema::sql_types::NonEmptyText, crate::types::NonEmptyText>(
            &self.improved_reason,
        )?;
        out.push_sql(
            " WHEN u.next_state = 'worse' THEN NULL \
             ELSE \"insights\".resolved_reason END, \
             updated_at = ",
        );
        out.push_bind_param::<diesel::sql_types::Timestamptz, crate::TransactionAt>(&self.now)?;
        out.push_sql(" FROM unnest(");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::BigInt>,
            [crate::types::InsightId],
        >(self.ids)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::InsightState>,
            [crate::types::insights::InsightState],
        >(self.expected_states)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>>,
            [Option<time::OffsetDateTime>],
        >(self.expected_evaluated_ats)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::InsightState>,
            [crate::types::insights::InsightState],
        >(self.next_states)?;
        out.push_sql(", ");
        out.push_bind_param::<diesel::sql_types::Array<diesel::sql_types::Double>, [f64]>(
            self.result_values,
        )?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Timestamptz>,
            [time::OffsetDateTime],
        >(self.result_window_starts)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Timestamptz>,
            [time::OffsetDateTime],
        >(self.result_window_ends)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::NonNegativeInteger>,
            [crate::types::NonNegativeInteger],
        >(self.result_sample_counts)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Timestamptz>,
            [time::OffsetDateTime],
        >(self.evaluated_ats)?;
        out.push_sql(
            ") AS u(\
             id, expected_state, expected_evaluated_at, next_state, result_value, \
             result_window_start, result_window_end, result_sample_count, evaluated_at) \
             WHERE \"insights\".id = u.id \
             AND \"insights\".state = u.expected_state \
             AND (u.expected_state = 'tracking' \
             OR \"insights\".evaluated_at = u.expected_evaluated_at) \
             RETURNING ",
        );
        self.returning.walk_ast(out)
    }
}

pub async fn record_evaluations_batch(
    connection: &mut crate::WriteConnection<'_>,
    updates: &[RecordEvaluationUpdate],
) -> Result<Vec<Insight>, crate::Error> {
    assert!(updates.len() <= usize::from(LIST_LIMIT_MAX));
    assert!(updates.windows(2).all(|pair| *pair[0].insight_id < *pair[1].insight_id));
    if updates.is_empty() {
        return Ok(Vec::new());
    }
    let limit =
        u16::try_from(updates.len()).unwrap_or_else(|_| unreachable!("bounded by LIST_LIMIT_MAX"));
    let now = connection.now();
    let improved_reason = crate::types::NonEmptyText::try_from(IMPROVED.to_owned())
        .unwrap_or_else(|_| unreachable!("resolutions explain themselves"));

    let mut ids = Vec::with_capacity(updates.len());
    let mut expected_states = Vec::with_capacity(updates.len());
    let mut expected_evaluated_ats = Vec::with_capacity(updates.len());
    let mut next_states = Vec::with_capacity(updates.len());
    let mut result_values = Vec::with_capacity(updates.len());
    let mut result_window_starts = Vec::with_capacity(updates.len());
    let mut result_window_ends = Vec::with_capacity(updates.len());
    let mut result_sample_counts = Vec::with_capacity(updates.len());
    let mut evaluated_ats = Vec::with_capacity(updates.len());

    for update in updates {
        assert!(update.expected.allows_transition(update.outcome));
        assert!(update.evaluation.window_end() > update.evaluation.window_start());
        assert!(update.evaluation.evaluated_at() >= update.evaluation.window_end());
        let expected_evaluated_at = match update.expected {
            ExpectedEvaluationState::Tracking => None,
            ExpectedEvaluationState::Evaluated { previous_evaluated_at, .. } => {
                assert!(update.evaluation.evaluated_at() >= previous_evaluated_at);
                Some(previous_evaluated_at)
            },
        };
        ids.push(update.insight_id);
        expected_states.push(update.expected.as_state());
        expected_evaluated_ats.push(expected_evaluated_at);
        next_states.push(update.outcome.as_state());
        result_values.push(update.evaluation.result_value().get());
        result_window_starts.push(update.evaluation.window_start());
        result_window_ends.push(update.evaluation.window_end());
        result_sample_counts.push(update.evaluation.sample_count());
        evaluated_ats.push(update.evaluation.evaluated_at());
    }

    let query = RecordEvaluationsBatch {
        ids: &ids,
        expected_states: &expected_states,
        expected_evaluated_ats: &expected_evaluated_ats,
        next_states: &next_states,
        result_values: &result_values,
        result_window_starts: &result_window_starts,
        result_window_ends: &result_window_ends,
        result_sample_counts: &result_sample_counts,
        evaluated_ats: &evaluated_ats,
        now,
        improved_reason,
        returning: InsightRow::as_select(),
    };
    let rows: Vec<InsightRow> = query.get_at_most(connection, limit).await?;
    let mut recorded = Vec::with_capacity(rows.len());
    for row in rows {
        let insight = Insight::from_row(row)?;
        let index = updates
            .binary_search_by_key(&*insight.id, |update| *update.insight_id)
            .unwrap_or_else(|_| unreachable!("batch update only returns requested insight IDs"));
        assert_eq!(insight.lifecycle.state(), updates[index].outcome.as_state());
        recorded.push(insight);
    }
    assert!(recorded.len() <= updates.len());
    Ok(recorded)
}

#[cfg(test)]
mod tests {
    fn base_open_row() -> super::InsightRow {
        let base = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
        let evidence = crate::types::insights::InsightEvidence::try_new(
            crate::types::insights::InsightEvidenceInput {
                summary: "p95 duration regressed".to_owned(),
                metric_name: Some("run_duration_p95".to_owned()),
                query: None,
                link: None,
                link_label: None,
                sample_count: 10,
                details: Vec::new(),
            },
        )
        .unwrap();
        super::InsightRow {
            id: crate::types::InsightId::try_from(42).unwrap(),
            project_id: crate::types::ProjectId::try_from(7).unwrap(),
            signal_kind: crate::types::insights::InsightSignalKind::Ci,
            fingerprint: None,
            metric: crate::types::insights::InsightMetric::RunDurationP95,
            scope_kind: crate::types::insights::InsightScopeKind::Project,
            scope_value: None,
            title: crate::types::insights::InsightTitle::parse("Slow CI runs".to_owned()).unwrap(),
            summary: None,
            action: crate::types::insights::InsightAction::parse(
                "Inspect build bottlenecks".to_owned(),
            )
            .unwrap(),
            evidence_json: evidence.to_json(),
            options_json: crate::types::insights::InsightOptions::empty().to_json(),
            expected_impact: None,
            confidence: 0.8,
            rank_score: 50.0,
            chosen_option: None,
            expiry_reason: None,
            previous_insight_id: None,
            recheck_note: None,
            baseline_value: 120.0,
            baseline_window_start: base - time::Duration::days(7),
            baseline_window_end: base - time::Duration::days(1),
            baseline_sample_count: crate::types::NonNegativeInteger::try_from(10).unwrap(),
            threshold_ratio: 0.15,
            reflect_window_days: crate::types::PositiveSmallint::try_from(7).unwrap(),
            reflect_min_runs: crate::types::PositiveInteger::try_from(5).unwrap(),
            github_issue_number: None,
            state: crate::types::insights::InsightState::Open,
            tracking_started_at: None,
            result_value: None,
            result_window_start: None,
            result_window_end: None,
            result_sample_count: None,
            evaluated_at: None,
            resolved_at: None,
            resolved_reason: None,
            created_at: base,
            updated_at: base,
        }
    }

    fn assert_corrupt_message(row: super::InsightRow, expected: &str) {
        let error = super::Insight::from_row(row).unwrap_err();
        let text = error.to_string();
        assert!(text.contains(expected), "expected `{expected}` in `{text}`");
    }

    #[test]
    fn from_row_rejects_tracking_or_result_fields_on_open_and_dismissed() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_100).unwrap();
        for (state, expected) in [
            (
                crate::types::insights::InsightState::Open,
                "open insight holds tracking or result fields",
            ),
            (
                crate::types::insights::InsightState::Dismissed,
                "dismissed insight holds tracking or result fields",
            ),
        ] {
            let mut with_tracking = base_open_row();
            with_tracking.state = state;
            with_tracking.tracking_started_at = Some(now);
            assert_corrupt_message(with_tracking, expected);

            let mut with_result = base_open_row();
            with_result.state = state;
            with_result.result_value = Some(90.0);
            assert_corrupt_message(with_result, expected);
        }
    }

    #[test]
    fn from_row_validates_tracking_and_resolved_lifecycle_fields() {
        let base = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
        let issue = crate::types::PositiveInteger::try_from(99).unwrap();

        let mut tracking_no_issue = base_open_row();
        tracking_no_issue.state = crate::types::insights::InsightState::Tracking;
        tracking_no_issue.tracking_started_at = Some(base);
        assert_corrupt_message(tracking_no_issue, "tracking insight missing github_issue_number");

        let mut tracking_no_start = base_open_row();
        tracking_no_start.state = crate::types::insights::InsightState::Tracking;
        tracking_no_start.github_issue_number = Some(issue);
        assert_corrupt_message(tracking_no_start, "tracking insight missing tracking_started_at");

        let mut tracking_with_result = base_open_row();
        tracking_with_result.state = crate::types::insights::InsightState::Tracking;
        tracking_with_result.github_issue_number = Some(issue);
        tracking_with_result.tracking_started_at = Some(base);
        tracking_with_result.evaluated_at = Some(base + time::Duration::hours(1));
        assert_corrupt_message(tracking_with_result, "tracking insight holds result fields");

        for state in [
            crate::types::insights::InsightState::Improved,
            crate::types::insights::InsightState::NoChange,
            crate::types::insights::InsightState::Worse,
        ] {
            let mut resolved_no_issue = base_open_row();
            resolved_no_issue.state = state;
            resolved_no_issue.tracking_started_at = Some(base);
            assert_corrupt_message(
                resolved_no_issue,
                "resolved insight missing github_issue_number",
            );

            let mut resolved_no_start = base_open_row();
            resolved_no_start.state = state;
            resolved_no_start.github_issue_number = Some(issue);
            assert_corrupt_message(
                resolved_no_start,
                "resolved insight missing tracking_started_at",
            );

            let mut resolved_no_eval = base_open_row();
            resolved_no_eval.state = state;
            resolved_no_eval.github_issue_number = Some(issue);
            resolved_no_eval.tracking_started_at = Some(base);
            assert_corrupt_message(resolved_no_eval, "resolved insight missing evaluation fields");
        }
    }
}
