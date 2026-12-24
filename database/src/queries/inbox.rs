use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const ACTIVE_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(2_000).unwrap();
pub const FINISHED_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1_000).unwrap();
pub const REGRADES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5_000).unwrap();
pub const PROJECTS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1_024).unwrap();
const TRACKED_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5_000).unwrap();
const ITEMS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(3_000).unwrap();

const _: () = assert!(ACTIVE_MAX.get() + FINISHED_MAX.get() == ITEMS_MAX.get());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Active,
    Finished,
}

impl Part {
    pub const ALL: [Self; 2] = [Self::Active, Self::Finished];

    #[must_use]
    pub const fn rows_max(self) -> std::num::NonZeroU16 {
        match self {
            Self::Active => ACTIVE_MAX,
            Self::Finished => FINISHED_MAX,
        }
    }
}

pub async fn findings(
    connection: &mut crate::ReadConnection<'_>,
    part: Part,
) -> Result<crate::Page<crate::queries::sentinel::SentinelFinding>, crate::Error> {
    let waiting = crate::schema::sentinel_actions::table
        .filter(
            crate::schema::sentinel_actions::status
                .eq(crate::types::sentinel::SentinelActionStatus::Suggested),
        )
        .filter(crate::schema::sentinel_actions::completed_at.is_null())
        .select(crate::schema::sentinel_actions::fingerprint);
    let active = [
        crate::types::sentinel::SentinelFindingState::Held,
        crate::types::sentinel::SentinelFindingState::Open,
        crate::types::sentinel::SentinelFindingState::Quiet,
    ];
    let is_active = crate::schema::sentinel_findings::state
        .eq_any(active)
        .or(crate::schema::sentinel_findings::hold_reason.is_not_null())
        .or(crate::schema::sentinel_findings::fingerprint.eq_any(waiting));
    let query = crate::schema::sentinel_findings::table
        .select(crate::queries::sentinel::SentinelFinding::as_select())
        .order((
            crate::schema::sentinel_findings::last_seen.desc(),
            crate::schema::sentinel_findings::fingerprint.asc(),
        ));
    match part {
        Part::Active => query.filter(is_active).load_page(connection, part.rows_max()).await,
        Part::Finished => {
            query.filter(diesel::dsl::not(is_active)).load_page(connection, part.rows_max()).await
        },
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_actions, check_for_backend(diesel::pg::Pg))]
pub struct Waiting {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub target_repo: Option<crate::types::sentinel::SentinelRepo>,
}

pub async fn waiting(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<Waiting>, crate::Error> {
    crate::schema::sentinel_actions::table
        .filter(
            crate::schema::sentinel_actions::status
                .eq(crate::types::sentinel::SentinelActionStatus::Suggested),
        )
        .filter(crate::schema::sentinel_actions::completed_at.is_null())
        .order(crate::schema::sentinel_actions::id.desc())
        .select(Waiting::as_select())
        .load_up_to(connection, TRACKED_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_outcomes, check_for_backend(diesel::pg::Pg))]
pub struct Completed {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub happened_at: time::OffsetDateTime,
}

pub async fn last_completed(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<Completed>, crate::Error> {
    assert!(fingerprints.len() <= usize::from(ITEMS_MAX.get()));
    crate::schema::sentinel_outcomes::table
        .filter(crate::schema::sentinel_outcomes::fingerprint.eq_any(fingerprints))
        .filter(
            crate::schema::sentinel_outcomes::outcome
                .eq(crate::types::sentinel::SentinelOutcome::Completed),
        )
        .distinct_on(crate::schema::sentinel_outcomes::fingerprint)
        .order((
            crate::schema::sentinel_outcomes::fingerprint.asc(),
            crate::schema::sentinel_outcomes::happened_at.desc(),
            crate::schema::sentinel_outcomes::id.desc(),
        ))
        .select(Completed::as_select())
        .load_up_to(connection, ITEMS_MAX)
        .await
}

pub async fn measured_suggestions(
    connection: &mut crate::ReadConnection<'_>,
    ids: &[crate::types::SuggestionId],
) -> Result<Vec<crate::types::SuggestionId>, crate::Error> {
    assert!(ids.len() <= usize::from(ITEMS_MAX.get()));
    let mut measured = crate::schema::suggestion_signals::table
        .filter(crate::schema::suggestion_signals::suggestion_id.eq_any(ids))
        .select(crate::schema::suggestion_signals::suggestion_id)
        .distinct()
        .order(crate::schema::suggestion_signals::suggestion_id.asc())
        .load_up_to(connection, ITEMS_MAX)
        .await?;
    let with_runs: Vec<crate::types::SuggestionId> = crate::schema::suggestion_runs::table
        .filter(crate::schema::suggestion_runs::suggestion_id.eq_any(ids))
        .select(crate::schema::suggestion_runs::suggestion_id)
        .distinct()
        .order(crate::schema::suggestion_runs::suggestion_id.asc())
        .load_up_to(connection, ITEMS_MAX)
        .await?;
    measured.extend(with_runs);
    Ok(measured)
}

pub async fn improved_insights(
    connection: &mut crate::ReadConnection<'_>,
    ids: &[crate::types::InsightId],
) -> Result<Vec<crate::types::InsightId>, crate::Error> {
    assert!(ids.len() <= usize::from(ITEMS_MAX.get()));
    crate::schema::insights::table
        .filter(crate::schema::insights::id.eq_any(ids))
        .filter(crate::schema::insights::state.eq(crate::types::insights::InsightState::Improved))
        .order(crate::schema::insights::id.asc())
        .select(crate::schema::insights::id)
        .load_up_to(connection, ITEMS_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
pub struct ProjectName {
    pub id: crate::types::ProjectId,
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
}

pub async fn projects(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<ProjectName>, crate::Error> {
    crate::schema::projects::table
        .order(crate::schema::projects::id.asc())
        .select(ProjectName::as_select())
        .load_up_to(connection, PROJECTS_MAX)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Finding(crate::types::sentinel::SentinelFingerprint),
    Insight(crate::types::InsightId),
    Suggestion(crate::types::SuggestionId),
}

impl Item {
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Finding(_) => Kind::Finding,
            Self::Insight(_) => Kind::Insight,
            Self::Suggestion(_) => Kind::Suggestion,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Finding,
    Insight,
    Suggestion,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::inbox_regrades, check_for_backend(diesel::pg::Pg))]
struct RegradeRow {
    finding_fingerprint: Option<crate::types::sentinel::SentinelFingerprint>,
    insight_id: Option<crate::types::InsightId>,
    suggestion_id: Option<crate::types::SuggestionId>,
    ruled: crate::types::inbox::InboxGrade,
    chosen: Option<crate::types::inbox::InboxGrade>,
    chosen_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regrade {
    pub item: Item,
    pub ruled: crate::types::inbox::InboxGrade,
    pub chosen: Option<crate::types::inbox::InboxGrade>,
    pub chosen_at: time::OffsetDateTime,
}

impl Regrade {
    fn from_row(row: RegradeRow) -> Self {
        let item = match (row.finding_fingerprint, row.insight_id, row.suggestion_id) {
            (Some(fingerprint), None, None) => Item::Finding(fingerprint),
            (None, Some(id), None) => Item::Insight(id),
            (None, None, Some(id)) => Item::Suggestion(id),
            _ => unreachable!("inbox_regrades_one_item"),
        };
        Self { item, ruled: row.ruled, chosen: row.chosen, chosen_at: row.chosen_at }
    }
}

pub async fn last_regrades(
    connection: &mut crate::ReadConnection<'_>,
    kind: Kind,
) -> Result<Vec<Regrade>, crate::Error> {
    let regrades = crate::schema::inbox_regrades::table.select(RegradeRow::as_select());
    let newest = crate::schema::inbox_regrades::id.desc();
    let rows = match kind {
        Kind::Finding => {
            regrades
                .filter(crate::schema::inbox_regrades::finding_fingerprint.is_not_null())
                .distinct_on(crate::schema::inbox_regrades::finding_fingerprint)
                .order((crate::schema::inbox_regrades::finding_fingerprint.asc(), newest))
                .load_up_to(connection, REGRADES_MAX)
                .await?
        },
        Kind::Insight => {
            regrades
                .filter(crate::schema::inbox_regrades::insight_id.is_not_null())
                .distinct_on(crate::schema::inbox_regrades::insight_id)
                .order((crate::schema::inbox_regrades::insight_id.asc(), newest))
                .load_up_to(connection, REGRADES_MAX)
                .await?
        },
        Kind::Suggestion => {
            regrades
                .filter(crate::schema::inbox_regrades::suggestion_id.is_not_null())
                .distinct_on(crate::schema::inbox_regrades::suggestion_id)
                .order((crate::schema::inbox_regrades::suggestion_id.asc(), newest))
                .load_up_to(connection, REGRADES_MAX)
                .await?
        },
    };
    let regrades: Vec<Regrade> = rows.into_iter().map(Regrade::from_row).collect();
    assert!(regrades.iter().all(|regrade| regrade.item.kind() == kind));
    Ok(regrades)
}

pub async fn insert_regrade(
    connection: &mut crate::WriteConnection<'_>,
    item: &Item,
    ruled: crate::types::inbox::InboxGrade,
    chosen: Option<crate::types::inbox::InboxGrade>,
) -> Result<(), crate::Error> {
    let (fingerprint, insight, suggestion) = match item {
        Item::Finding(fingerprint) => (Some(fingerprint), None, None),
        Item::Insight(id) => (None, Some(*id), None),
        Item::Suggestion(id) => (None, None, Some(*id)),
    };
    let chosen_at = connection.now().get();
    diesel::insert_into(crate::schema::inbox_regrades::table)
        .values((
            crate::schema::inbox_regrades::finding_fingerprint.eq(fingerprint),
            crate::schema::inbox_regrades::insight_id.eq(insight),
            crate::schema::inbox_regrades::suggestion_id.eq(suggestion),
            crate::schema::inbox_regrades::ruled.eq(ruled),
            crate::schema::inbox_regrades::chosen.eq(chosen),
            crate::schema::inbox_regrades::chosen_at.eq(chosen_at),
        ))
        .execute_one(connection)
        .await?;
    Ok(())
}
