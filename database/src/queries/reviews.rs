use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::analyst_insights::table, crate::schema::projects::table);
pair_not_equal!(
    crate::schema::analyst_insight_evidence::table,
    crate::schema::data_source_feeds::table
);

pub const PROPOSALS_LISTED_MAX: u16 = 64;
pub const REJECTIONS_TOLD_MAX: u16 = 40;
pub const INSIGHTS_LISTED_MAX: u16 = 128;
pub const FINISHED_LISTED_MAX: u16 = 20;
pub const PAST_TOLD_MAX: u16 = 40;
pub const CITATIONS_COMPARED_MAX: u16 = 500;
pub const FILED_AT_ONCE_MAX: u16 = 50;
pub const MEASURED_AT_ONCE_MAX: u16 = 20;
pub const HANDOFF_LASTS: time::Duration = crate::queries::suggestions::HANDOFF_LASTS;

const FEEDS_LINKED_MAX: u16 = 512;

const fn nonzero(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(value) => value,
        None => unreachable!(),
    }
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::probe_proposals, check_for_backend(diesel::pg::Pg))]
pub struct ChartedProposal {
    #[diesel(embed)]
    pub proposal: crate::queries::analyses::Proposal,
    pub points_json: Option<serde_json::Value>,
}

pub async fn open_proposals(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<ChartedProposal>, crate::Error> {
    crate::schema::probe_proposals::table
        .filter(crate::schema::probe_proposals::project_id.eq(project_id))
        .filter(crate::schema::probe_proposals::decided_at.is_null())
        .order(crate::schema::probe_proposals::id.desc())
        .select(ChartedProposal::as_select())
        .load_up_to(connection, const { nonzero(PROPOSALS_LISTED_MAX) })
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::probe_proposals, check_for_backend(diesel::pg::Pg))]
pub struct RejectedProposal {
    pub name: crate::types::sentinel::SentinelProbeName,
    pub kind: crate::types::observability::ProjectProbeKind,
    pub query: crate::types::observability::ObservabilityProbeQuery,
    pub reject_reason: Option<crate::types::analyses::AnalystProse>,
}

pub async fn rejected_proposals(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<RejectedProposal>, crate::Error> {
    crate::schema::probe_proposals::table
        .filter(crate::schema::probe_proposals::project_id.eq(project_id))
        .filter(crate::schema::probe_proposals::reject_reason.is_not_null())
        .order(crate::schema::probe_proposals::id.desc())
        .select(RejectedProposal::as_select())
        .load_up_to(connection, const { nonzero(REJECTIONS_TOLD_MAX) })
        .await
}

pub async fn get_proposal(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<crate::queries::analyses::Proposal>, crate::Error> {
    crate::schema::probe_proposals::table
        .filter(crate::schema::probe_proposals::public_id.eq(public_id))
        .select(crate::queries::analyses::Proposal::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn lock_proposal(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<crate::queries::analyses::Proposal>, crate::Error> {
    crate::schema::probe_proposals::table
        .filter(crate::schema::probe_proposals::public_id.eq(public_id))
        .select(crate::queries::analyses::Proposal::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision<'a> {
    Accepted(crate::types::ProjectProbeId),
    Rejected(&'a crate::types::analyses::AnalystProse),
}

pub async fn decide_proposal(
    connection: &mut crate::WriteConnection<'_>,
    locked: &crate::queries::analyses::Proposal,
    decision: Decision<'_>,
) -> Result<(), crate::Error> {
    assert_eq!(locked.state(), crate::queries::analyses::ProposalState::Open);
    let now = connection.now().get().max(locked.created_at);
    let (probe_id, reason) = match decision {
        Decision::Accepted(probe_id) => (Some(probe_id), None),
        Decision::Rejected(reason) => (None, Some(reason)),
    };
    diesel::update(
        crate::schema::probe_proposals::table
            .filter(crate::schema::probe_proposals::id.eq(locked.id)),
    )
    .set((
        crate::schema::probe_proposals::decided_at.eq(Some(now)),
        crate::schema::probe_proposals::probe_id.eq(probe_id),
        crate::schema::probe_proposals::reject_reason.eq(reason),
    ))
    .execute_one(connection)
    .await
}

pub async fn insights_of_project(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<crate::queries::analyses::CitedInsight>, crate::Error> {
    let is_finished = crate::schema::analyst_insights::dismissed_at
        .is_not_null()
        .or(crate::schema::analyst_insights::outcome.is_not_null())
        .or(crate::schema::analyst_insights::issue_closed_at
            .is_not_null()
            .and(crate::schema::analyst_insights::measure_after.is_null()));
    let mut insights: Vec<crate::queries::analyses::Insight> =
        crate::schema::analyst_insights::table
            .filter(crate::schema::analyst_insights::project_id.eq(project_id))
            .filter(diesel::dsl::not(is_finished))
            .order(crate::schema::analyst_insights::id.desc())
            .select(crate::queries::analyses::Insight::as_select())
            .load_up_to(connection, const { nonzero(INSIGHTS_LISTED_MAX) })
            .await?;
    let finished: Vec<crate::queries::analyses::Insight> = crate::schema::analyst_insights::table
        .filter(crate::schema::analyst_insights::project_id.eq(project_id))
        .filter(is_finished)
        .order(crate::schema::analyst_insights::id.desc())
        .select(crate::queries::analyses::Insight::as_select())
        .load_up_to(connection, const { nonzero(FINISHED_LISTED_MAX) })
        .await?;
    insights.extend(finished);
    crate::queries::analyses::with_citations(connection, insights).await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyst_insights, check_for_backend(diesel::pg::Pg))]
pub struct PastInsight {
    pub title: crate::types::insights::InsightTitle,
    pub dismissal: Option<crate::types::analyses::InsightDismissal>,
    pub dismiss_note: Option<crate::types::analyses::AnalystProse>,
    pub outcome: Option<crate::types::analyses::AnalystInsightOutcome>,
}

pub async fn past_insights(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<PastInsight>, crate::Error> {
    crate::schema::analyst_insights::table
        .filter(crate::schema::analyst_insights::project_id.eq(project_id))
        .filter(
            crate::schema::analyst_insights::dismissed_at
                .is_not_null()
                .or(crate::schema::analyst_insights::outcome.is_not_null()),
        )
        .order(crate::schema::analyst_insights::id.desc())
        .select(PastInsight::as_select())
        .load_up_to(connection, const { nonzero(PAST_TOLD_MAX) })
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyst_insight_evidence, check_for_backend(diesel::pg::Pg))]
pub struct Citation {
    pub insight_id: crate::types::AnalystInsightId,
    pub kind: crate::types::observability::ProjectProbeKind,
    pub query: crate::types::mcp::SignalQueryText,
}

pub async fn unwanted_citations(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<Citation>, crate::Error> {
    crate::schema::analyst_insight_evidence::table
        .inner_join(
            crate::schema::analyst_insights::table.on(crate::schema::analyst_insights::id
                .eq(crate::schema::analyst_insight_evidence::insight_id)),
        )
        .filter(crate::schema::analyst_insights::project_id.eq(project_id))
        .filter(crate::schema::analyst_insights::dismissal.eq_any([
            crate::types::analyses::InsightDismissal::Wrong,
            crate::types::analyses::InsightDismissal::NotWorthIt,
        ]))
        .order((
            crate::schema::analyst_insight_evidence::insight_id.desc(),
            crate::schema::analyst_insight_evidence::position.asc(),
        ))
        .select(Citation::as_select())
        .load_up_to(connection, const { nonzero(CITATIONS_COMPARED_MAX) })
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
pub struct Repository {
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub installation_id: Option<crate::types::PositiveBigint>,
    pub visibility: crate::types::ProjectVisibility,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyst_insight_evidence, check_for_backend(diesel::pg::Pg))]
struct EvidencePoints {
    position: crate::types::NonNegativeSmallint,
    points_json: Option<serde_json::Value>,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyst_insights, check_for_backend(diesel::pg::Pg))]
struct OutcomePoints {
    outcome_points_json: Option<serde_json::Value>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyses, check_for_backend(diesel::pg::Pg))]
pub struct Author {
    pub harness: Option<crate::types::analyses::AnalysisHarness>,
    pub model: Option<crate::types::analyses::AnalysisModel>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyst_insight_options, check_for_backend(diesel::pg::Pg))]
struct InsightOption {
    title: crate::types::insights::InsightTitle,
    summary: crate::types::analyses::AnalystProse,
    impact: crate::types::analyses::AnalystProse,
    scope: crate::types::analyses::AnalystProse,
    risk: crate::types::analyses::AnalystProse,
    risk_level: crate::types::loops::SuggestionLevel,
    brief: crate::types::loops::LoopText,
}

impl From<InsightOption> for crate::queries::suggestions::SuggestedOption {
    fn from(row: InsightOption) -> Self {
        let InsightOption { title, summary, impact, scope, risk, risk_level, brief } = row;
        Self {
            title,
            summary,
            impact,
            scope,
            risk,
            risk_level,
            impact_level: None,
            scope_level: None,
            brief,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
    pub cited: crate::queries::analyses::CitedInsight,
    pub evidence_points: Vec<Option<serde_json::Value>>,
    pub options: Vec<crate::queries::suggestions::SuggestedOption>,
    pub outcome_points_json: Option<serde_json::Value>,
    pub author: Author,
    pub repository: Repository,
}

impl Detail {
    #[must_use]
    pub const fn insight(&self) -> &crate::queries::analyses::Insight {
        &self.cited.insight
    }
}

async fn detail(
    connection: &mut crate::ReadConnection<'_>,
    insight: crate::queries::analyses::Insight,
) -> Result<Detail, crate::Error> {
    let id = insight.id;
    let (project_id, analysis_id) = (insight.project_id, insight.analysis_id);
    let options: Vec<InsightOption> = crate::schema::analyst_insight_options::table
        .filter(crate::schema::analyst_insight_options::insight_id.eq(id))
        .order(crate::schema::analyst_insight_options::position.asc())
        .select(InsightOption::as_select())
        .load_up_to(connection, const { nonzero(crate::queries::suggestions::OPTIONS_MAX) })
        .await?;
    let points: Vec<EvidencePoints> = crate::schema::analyst_insight_evidence::table
        .filter(crate::schema::analyst_insight_evidence::insight_id.eq(id))
        .order(crate::schema::analyst_insight_evidence::position.asc())
        .select(EvidencePoints::as_select())
        .load_up_to(
            connection,
            const { nonzero(crate::queries::analyses::EVIDENCE_PER_INSIGHT_MAX) },
        )
        .await?;
    let OutcomePoints { outcome_points_json } = crate::schema::analyst_insights::table
        .filter(crate::schema::analyst_insights::id.eq(id))
        .select(OutcomePoints::as_select())
        .load_one(connection)
        .await?;
    let author = crate::schema::analyses::table
        .filter(crate::schema::analyses::id.eq(analysis_id))
        .select(Author::as_select())
        .load_one(connection)
        .await?;
    let repository = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(project_id))
        .select(Repository::as_select())
        .load_one(connection)
        .await?;
    let cited = crate::queries::analyses::with_citations(connection, vec![insight]).await?;
    let Some(cited) = cited.into_iter().next() else {
        unreachable!("one insight has one list of citations");
    };
    assert_eq!(cited.evidence.len(), points.len());
    let in_order = cited.evidence.iter().zip(&points);
    assert!(in_order.into_iter().all(|(cited, points)| cited.position == points.position));
    Ok(Detail {
        cited,
        evidence_points: points.into_iter().map(|points| points.points_json).collect(),
        options: options.into_iter().map(Into::into).collect(),
        outcome_points_json,
        author,
        repository,
    })
}

pub async fn get_insight(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<Detail>, crate::Error> {
    let found: Option<crate::queries::analyses::Insight> = crate::schema::analyst_insights::table
        .filter(crate::schema::analyst_insights::public_id.eq(public_id))
        .select(crate::queries::analyses::Insight::as_select())
        .load_at_most_one(connection)
        .await?;
    match found {
        None => Ok(None),
        Some(insight) => Ok(Some(detail(connection, insight).await?)),
    }
}

async fn lock_insight(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<crate::queries::analyses::Insight>, crate::Error> {
    crate::schema::analyst_insights::table
        .filter(crate::schema::analyst_insights::public_id.eq(public_id))
        .select(crate::queries::analyses::Insight::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum ReserveOutcome {
    Reserved { detail: Box<Detail>, until: time::OffsetDateTime },
    NotFound,
    NoSuchOption,
    NotOpen(crate::queries::analyses::InsightState),
    BeingFiled { until: time::OffsetDateTime },
}

pub async fn reserve(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    option: Option<usize>,
) -> Result<ReserveOutcome, crate::Error> {
    let Some(found) = lock_insight(connection, public_id).await? else {
        return Ok(ReserveOutcome::NotFound);
    };
    if found.state() != crate::queries::analyses::InsightState::Open {
        return Ok(ReserveOutcome::NotOpen(found.state()));
    }
    let now = connection.now().get();
    if let Some(until) = found.handoff_until.filter(|until| *until > now) {
        return Ok(ReserveOutcome::BeingFiled { until });
    }
    let id = found.id;
    let detail = detail(connection, found).await?;
    let is_valid = match option {
        None => detail.options.is_empty(),
        Some(option) => option < detail.options.len(),
    };
    if !is_valid {
        return Ok(ReserveOutcome::NoSuchOption);
    }
    let until = now + HANDOFF_LASTS;
    diesel::update(
        crate::schema::analyst_insights::table.filter(crate::schema::analyst_insights::id.eq(id)),
    )
    .set(crate::schema::analyst_insights::handoff_until.eq(Some(until)))
    .execute_one(connection)
    .await?;
    Ok(ReserveOutcome::Reserved { detail: Box::new(detail), until })
}

pub async fn release(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::AnalystInsightId,
    until: time::OffsetDateTime,
    why: crate::queries::suggestions::Unfiled,
) -> Result<bool, crate::Error> {
    let left = match why {
        crate::queries::suggestions::Unfiled::Refused => None,
        crate::queries::suggestions::Unfiled::Unconfirmed => Some(connection.now().get()),
    };
    diesel::update(
        crate::schema::analyst_insights::table
            .filter(crate::schema::analyst_insights::id.eq(id))
            .filter(crate::schema::analyst_insights::handoff_until.eq(Some(until))),
    )
    .set(crate::schema::analyst_insights::handoff_until.eq(left))
    .execute_at_most_one(connection)
    .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filed {
    pub option: Option<usize>,
    pub issue_number: crate::types::PositiveInteger,
    pub issue_url: crate::types::loops::GithubIssueUrl,
}

pub async fn file(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::AnalystInsightId,
    until: time::OffsetDateTime,
    filed: &Filed,
) -> Result<bool, crate::Error> {
    let now = connection.now().get();
    diesel::update(
        crate::schema::analyst_insights::table
            .filter(crate::schema::analyst_insights::id.eq(id))
            .filter(crate::schema::analyst_insights::issue_number.is_null())
            .filter(crate::schema::analyst_insights::handoff_until.eq(Some(until))),
    )
    .set((
        crate::schema::analyst_insights::handoff_until.eq(None::<time::OffsetDateTime>),
        crate::schema::analyst_insights::chosen_position
            .eq(filed.option.map(crate::queries::suggestions::position)),
        crate::schema::analyst_insights::issue_number.eq(Some(filed.issue_number)),
        crate::schema::analyst_insights::issue_url.eq(Some(&filed.issue_url)),
        crate::schema::analyst_insights::filed_at.eq(Some(now)),
    ))
    .execute_at_most_one(connection)
    .await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DismissOutcome {
    Dismissed,
    NotFound,
    NotOpen(crate::queries::analyses::InsightState),
    BeingFiled,
}

pub async fn dismiss(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    dismissal: crate::types::analyses::InsightDismissal,
    note: Option<&crate::types::analyses::AnalystProse>,
) -> Result<DismissOutcome, crate::Error> {
    let Some(found) = lock_insight(connection, public_id).await? else {
        return Ok(DismissOutcome::NotFound);
    };
    if found.state() != crate::queries::analyses::InsightState::Open {
        return Ok(DismissOutcome::NotOpen(found.state()));
    }
    let now = connection.now().get();
    if found.handoff_until.is_some_and(|until| until > now) {
        return Ok(DismissOutcome::BeingFiled);
    }
    diesel::update(
        crate::schema::analyst_insights::table
            .filter(crate::schema::analyst_insights::id.eq(found.id)),
    )
    .set((
        crate::schema::analyst_insights::handoff_until.eq(None::<time::OffsetDateTime>),
        crate::schema::analyst_insights::dismissed_at.eq(Some(now.max(found.created_at))),
        crate::schema::analyst_insights::dismissal.eq(Some(dismissal)),
        crate::schema::analyst_insights::dismiss_note.eq(note),
    ))
    .execute_one(connection)
    .await?;
    Ok(DismissOutcome::Dismissed)
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct FollowedInsight {
    #[diesel(embed)]
    pub insight: crate::queries::analyses::Insight,
    #[diesel(embed)]
    pub repository: Repository,
}

pub async fn list_filed(
    connection: &mut crate::ReadConnection<'_>,
    after: Option<crate::types::AnalystInsightId>,
) -> Result<crate::Page<FollowedInsight>, crate::Error> {
    let mut query = crate::schema::analyst_insights::table
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::projects::id.eq(crate::schema::analyst_insights::project_id)),
        )
        .filter(crate::schema::analyst_insights::issue_number.is_not_null())
        .filter(crate::schema::analyst_insights::issue_closed_at.is_null())
        .order(crate::schema::analyst_insights::id.asc())
        .select(FollowedInsight::as_select())
        .into_boxed();
    if let Some(after) = after {
        query = query.filter(crate::schema::analyst_insights::id.gt(after));
    }
    query.load_page(connection, const { nonzero(FILED_AT_ONCE_MAX) }).await
}

pub async fn tracked_evidence(
    connection: &mut crate::ReadConnection<'_>,
    insight: &crate::queries::analyses::Insight,
) -> Result<Option<TrackedEvidence>, crate::Error> {
    let Some(position) = insight.tracked_position else {
        return Ok(None);
    };
    let evidence = crate::schema::analyst_insight_evidence::table
        .filter(crate::schema::analyst_insight_evidence::insight_id.eq(insight.id))
        .filter(crate::schema::analyst_insight_evidence::position.eq(position))
        .select(TrackedEvidence::as_select())
        .load_one(connection)
        .await?;
    Ok(Some(evidence))
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyst_insight_evidence, check_for_backend(diesel::pg::Pg))]
pub struct TrackedEvidence {
    #[diesel(embed)]
    pub evidence: crate::queries::analyses::Evidence,
    pub labels_json: Option<serde_json::Value>,
}

pub async fn record_closed(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::AnalystInsightId,
    closed_at: time::OffsetDateTime,
    measure_after: Option<time::OffsetDateTime>,
) -> Result<bool, crate::Error> {
    diesel::update(
        crate::schema::analyst_insights::table
            .filter(crate::schema::analyst_insights::id.eq(id))
            .filter(crate::schema::analyst_insights::issue_number.is_not_null())
            .filter(crate::schema::analyst_insights::issue_closed_at.is_null()),
    )
    .set((
        crate::schema::analyst_insights::issue_closed_at.eq(Some(closed_at)),
        crate::schema::analyst_insights::measure_after.eq(measure_after),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn list_to_measure(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<crate::queries::analyses::Insight>, crate::Error> {
    let now = connection.now();
    crate::schema::analyst_insights::table
        .filter(crate::schema::analyst_insights::measure_after.le(now))
        .order((
            crate::schema::analyst_insights::measure_after.asc(),
            crate::schema::analyst_insights::id.asc(),
        ))
        .select(crate::queries::analyses::Insight::as_select())
        .load_up_to(connection, const { nonzero(MEASURED_AT_ONCE_MAX) })
        .await
}

#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    pub outcome: crate::types::analyses::AnalystInsightOutcome,
    pub value: Option<f64>,
    pub window_start: time::OffsetDateTime,
    pub window_end: time::OffsetDateTime,
    pub points_json: serde_json::Value,
}

pub async fn record_measured(
    connection: &mut crate::WriteConnection<'_>,
    insight: &crate::queries::analyses::Insight,
    measured: &Measured,
    measure_after: Option<time::OffsetDateTime>,
) -> Result<bool, crate::Error> {
    assert!(measured.window_start < measured.window_end);
    assert!(
        measured.value.is_some()
            || measured.outcome == crate::types::analyses::AnalystInsightOutcome::Unclear
    );
    let now = connection.now().get().max(measured.window_end);
    diesel::update(
        crate::schema::analyst_insights::table
            .filter(crate::schema::analyst_insights::id.eq(insight.id))
            .filter(crate::schema::analyst_insights::measure_after.eq(insight.measure_after)),
    )
    .set((
        crate::schema::analyst_insights::measure_after.eq(measure_after),
        crate::schema::analyst_insights::measured_at.eq(Some(now)),
        crate::schema::analyst_insights::outcome.eq(Some(measured.outcome)),
        crate::schema::analyst_insights::outcome_value.eq(measured.value),
        crate::schema::analyst_insights::outcome_window_start.eq(Some(measured.window_start)),
        crate::schema::analyst_insights::outcome_window_end.eq(Some(measured.window_end)),
        crate::schema::analyst_insights::outcome_points_json.eq(Some(&measured.points_json)),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn postpone_measuring(
    connection: &mut crate::WriteConnection<'_>,
    insight: &crate::queries::analyses::Insight,
    measure_after: time::OffsetDateTime,
) -> Result<bool, crate::Error> {
    assert!(insight.measure_after.is_some_and(|due| due < measure_after));
    diesel::update(
        crate::schema::analyst_insights::table
            .filter(crate::schema::analyst_insights::id.eq(insight.id))
            .filter(crate::schema::analyst_insights::measure_after.eq(insight.measure_after)),
    )
    .set(crate::schema::analyst_insights::measure_after.eq(Some(measure_after)))
    .execute_at_most_one(connection)
    .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct FeedLink {
    #[diesel(embed)]
    pub feed: crate::queries::data_sources::DataSourceFeedRow,
    #[diesel(select_expression = crate::schema::data_sources::name)]
    pub source_name: crate::types::data_sources::DataSourceName,
    #[diesel(select_expression = crate::schema::data_sources::base_url)]
    pub base_url: crate::types::data_sources::DataSourceBaseUrl,
}

pub async fn feed_links(
    connection: &mut crate::ReadConnection<'_>,
    ids: &[crate::types::DataSourceFeedId],
) -> Result<Vec<FeedLink>, crate::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    crate::schema::data_source_feeds::table
        .inner_join(crate::schema::data_sources::table)
        .filter(crate::schema::data_source_feeds::id.eq_any(ids))
        .order(crate::schema::data_source_feeds::id.asc())
        .select(FeedLink::as_select())
        .load_up_to(connection, const { nonzero(FEEDS_LINKED_MAX) })
        .await
}
