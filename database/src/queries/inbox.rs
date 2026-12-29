use crate::Run as _;
use diesel::expression::IntoSql as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const ACTIVE_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(2_000).unwrap();
pub const FINISHED_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1_000).unwrap();
pub const REGRADES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5_000).unwrap();
pub const PROJECTS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1_024).unwrap();
pub const HISTORY_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(100).unwrap();
pub(crate) const TRACKED_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5_000).unwrap();
pub(crate) const ITEMS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(3_000).unwrap();

const _: () = assert!(ACTIVE_MAX.get() + FINISHED_MAX.get() == ITEMS_MAX.get());
const _: () = assert!(TRACKED_MAX.get() >= ITEMS_MAX.get());
const _: () = assert!(TRACKED_MAX.get() >= crate::queries::sentinel::TRACKED_FINDINGS_MAX);
const _: () = assert!(TRACKED_MAX.get() >= crate::queries::fixes::LATEST_MAX.get());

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

fn active_findings_filter() -> Box<
    dyn diesel::BoxableExpression<
            crate::schema::sentinel_findings::table,
            diesel::pg::Pg,
            SqlType = diesel::sql_types::Bool,
        >,
> {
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
    Box::new(
        crate::schema::sentinel_findings::state
            .eq_any(active)
            .or(crate::schema::sentinel_findings::hold_reason.is_not_null())
            .or(crate::schema::sentinel_findings::fingerprint.eq_any(waiting)),
    )
}

pub async fn findings(
    connection: &mut crate::ReadConnection<'_>,
    part: Part,
) -> Result<crate::Page<crate::queries::sentinel::SentinelFinding>, crate::Error> {
    let is_active = active_findings_filter();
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

pub async fn findings_for_act_now(
    connection: &mut crate::ReadConnection<'_>,
    watched: &[crate::types::sentinel::SentinelFingerprint],
    comebacks_min: std::num::NonZeroU16,
    comebacks_since: time::OffsetDateTime,
) -> Result<crate::Page<crate::queries::sentinel::SentinelFinding>, crate::Error> {
    assert!(watched.len() <= usize::from(TRACKED_MAX.get()));
    let is_active = active_findings_filter();
    let recent_comeback = comebacks_since.into_sql::<diesel::sql_types::Timestamptz>().lt(
        database_schema::sql_functions::any_timestamp(
            crate::schema::sentinel_findings::came_back_at,
        ),
    );
    let comeback = crate::schema::sentinel_findings::state
        .eq(crate::types::sentinel::SentinelFindingState::ClosedCompleted)
        .and(crate::schema::sentinel_findings::stopped.eq(true))
        .and(
            database_schema::sql_functions::timestamp_array_cardinality(
                crate::schema::sentinel_findings::came_back_at,
            )
            .ge(i32::from(comebacks_min.get())),
        )
        .and(recent_comeback);
    let query = crate::schema::sentinel_findings::table
        .select(crate::queries::sentinel::SentinelFinding::as_select())
        .order((
            crate::schema::sentinel_findings::last_seen.desc(),
            crate::schema::sentinel_findings::fingerprint.asc(),
        ));
    if watched.is_empty() {
        query.filter(is_active.or(comeback)).load_page(connection, ITEMS_MAX).await
    } else {
        query
            .filter(
                is_active
                    .or(comeback)
                    .or(crate::schema::sentinel_findings::fingerprint.eq_any(watched)),
            )
            .load_page(connection, ITEMS_MAX)
            .await
    }
}

pub async fn findings_by_fingerprints(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<crate::queries::sentinel::SentinelFinding>, crate::Error> {
    assert!(fingerprints.len() <= usize::from(ITEMS_MAX.get()));
    if fingerprints.is_empty() {
        return Ok(Vec::new());
    }
    crate::schema::sentinel_findings::table
        .filter(crate::schema::sentinel_findings::fingerprint.eq_any(fingerprints))
        .select(crate::queries::sentinel::SentinelFinding::as_select())
        .order(crate::schema::sentinel_findings::fingerprint.asc())
        .load_up_to(connection, ITEMS_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_actions)]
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
#[diesel(table_name = crate::schema::sentinel_outcomes)]
pub struct Completed {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub happened_at: time::OffsetDateTime,
}

pub async fn last_completed(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<Completed>, crate::Error> {
    assert!(fingerprints.len() <= usize::from(TRACKED_MAX.get()));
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
        .load_up_to(connection, TRACKED_MAX)
        .await
}

pub const FIXES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(512).unwrap();

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyses)]
pub struct Solved {
    #[diesel(select_expression = crate::schema::analyses::finding_fingerprint.assume_not_null())]
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub solutions_json: Option<serde_json::Value>,
    #[diesel(select_expression = crate::schema::analyses::finished_at.assume_not_null())]
    pub finished_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_explanations)]
pub struct Explained {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub explanation_json: serde_json::Value,
}

pub async fn last_explanations(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<Explained>, crate::Error> {
    assert!(fingerprints.len() <= usize::from(FIXES_MAX.get()));
    crate::schema::sentinel_explanations::table
        .filter(crate::schema::sentinel_explanations::fingerprint.eq_any(fingerprints))
        .select(Explained::as_select())
        .load_up_to(connection, FIXES_MAX)
        .await
}

pub async fn last_investigations(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<Solved>, crate::Error> {
    assert!(fingerprints.len() <= usize::from(FIXES_MAX.get()));
    crate::schema::analyses::table
        .filter(crate::schema::analyses::finding_fingerprint.eq_any(fingerprints))
        .filter(crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Completed))
        .distinct_on(crate::schema::analyses::finding_fingerprint)
        .order((
            crate::schema::analyses::finding_fingerprint.asc(),
            crate::schema::analyses::finished_at.desc(),
            crate::schema::analyses::id.desc(),
        ))
        .select(Solved::as_select())
        .load_up_to(connection, FIXES_MAX)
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
#[diesel(table_name = crate::schema::projects)]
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

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::issue_pull_requests)]
pub struct ClosingPullRequest {
    pub project_id: crate::types::ProjectId,
    pub issue_number: crate::types::PositiveInteger,
    pub number: crate::types::PositiveInteger,
}

pub async fn last_pull_requests(
    connection: &mut crate::ReadConnection<'_>,
    issue_numbers: &[crate::types::PositiveInteger],
) -> Result<Vec<ClosingPullRequest>, crate::Error> {
    assert!(issue_numbers.len() <= usize::from(ITEMS_MAX.get()));
    crate::schema::issue_pull_requests::table
        .filter(crate::schema::issue_pull_requests::issue_number.eq_any(issue_numbers))
        .filter(
            crate::schema::issue_pull_requests::state.ne(crate::types::PullRequestState::Closed),
        )
        .distinct_on((
            crate::schema::issue_pull_requests::project_id,
            crate::schema::issue_pull_requests::issue_number,
        ))
        .order((
            crate::schema::issue_pull_requests::project_id.asc(),
            crate::schema::issue_pull_requests::issue_number.asc(),
            crate::schema::issue_pull_requests::number.desc(),
        ))
        .select(ClosingPullRequest::as_select())
        .load_up_to(connection, TRACKED_MAX)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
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

    pub(crate) fn from_columns(
        fingerprint: Option<crate::types::sentinel::SentinelFingerprint>,
        insight: Option<crate::types::InsightId>,
        suggestion: Option<crate::types::SuggestionId>,
    ) -> Self {
        match (fingerprint, insight, suggestion) {
            (Some(fingerprint), None, None) => Self::Finding(fingerprint),
            (None, Some(id), None) => Self::Insight(id),
            (None, None, Some(id)) => Self::Suggestion(id),
            _ => unreachable!("a CHECK keeps exactly one item in each row"),
        }
    }

    pub(crate) const fn columns(
        &self,
    ) -> (
        Option<&crate::types::sentinel::SentinelFingerprint>,
        Option<crate::types::InsightId>,
        Option<crate::types::SuggestionId>,
    ) {
        match self {
            Self::Finding(fingerprint) => (Some(fingerprint), None, None),
            Self::Insight(id) => (None, Some(*id), None),
            Self::Suggestion(id) => (None, None, Some(*id)),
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
#[diesel(table_name = crate::schema::inbox_regrades)]
struct RegradeRow {
    finding_fingerprint: Option<crate::types::sentinel::SentinelFingerprint>,
    insight_id: Option<crate::types::InsightId>,
    suggestion_id: Option<crate::types::SuggestionId>,
    ruled: crate::types::inbox::InboxGrade,
    chosen: Option<crate::types::inbox::InboxGrade>,
    chosen_at: time::OffsetDateTime,
    admin_user_id: Option<crate::types::AdminUserId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regrade {
    pub item: Item,
    pub ruled: crate::types::inbox::InboxGrade,
    pub chosen: Option<crate::types::inbox::InboxGrade>,
    pub chosen_at: time::OffsetDateTime,
    pub admin: Option<crate::types::AdminUserId>,
}

impl Regrade {
    fn from_row(row: RegradeRow) -> Self {
        let item = Item::from_columns(row.finding_fingerprint, row.insight_id, row.suggestion_id);
        Self {
            item,
            ruled: row.ruled,
            chosen: row.chosen,
            chosen_at: row.chosen_at,
            admin: row.admin_user_id,
        }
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
    admin: Option<crate::types::AdminUserId>,
) -> Result<(), crate::Error> {
    let (fingerprint, insight, suggestion) = item.columns();
    let chosen_at = connection.now().get();
    diesel::insert_into(crate::schema::inbox_regrades::table)
        .values((
            crate::schema::inbox_regrades::finding_fingerprint.eq(fingerprint),
            crate::schema::inbox_regrades::insight_id.eq(insight),
            crate::schema::inbox_regrades::suggestion_id.eq(suggestion),
            crate::schema::inbox_regrades::ruled.eq(ruled),
            crate::schema::inbox_regrades::chosen.eq(chosen),
            crate::schema::inbox_regrades::chosen_at.eq(chosen_at),
            crate::schema::inbox_regrades::admin_user_id.eq(admin),
        ))
        .execute_one(connection)
        .await?;
    Ok(())
}

pub async fn regrades_of(
    connection: &mut crate::ReadConnection<'_>,
    item: &Item,
) -> Result<Vec<Regrade>, crate::Error> {
    let regrades = crate::schema::inbox_regrades::table
        .select(RegradeRow::as_select())
        .order(crate::schema::inbox_regrades::id.desc());
    let rows = match item {
        Item::Finding(fingerprint) => {
            regrades
                .filter(crate::schema::inbox_regrades::finding_fingerprint.eq(fingerprint))
                .load_up_to(connection, HISTORY_MAX)
                .await?
        },
        Item::Insight(id) => {
            regrades
                .filter(crate::schema::inbox_regrades::insight_id.eq(id))
                .load_up_to(connection, HISTORY_MAX)
                .await?
        },
        Item::Suggestion(id) => {
            regrades
                .filter(crate::schema::inbox_regrades::suggestion_id.eq(id))
                .load_up_to(connection, HISTORY_MAX)
                .await?
        },
    };
    Ok(rows.into_iter().map(Regrade::from_row).collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    Start,
    Archive(crate::types::inbox::ArchiveReason),
    Heart,
    Unheart,
    Snooze,
    Unmute,
}

impl Deed {
    const fn columns(
        &self,
    ) -> (crate::types::inbox::InboxDeed, Option<crate::types::inbox::ArchiveReason>) {
        match self {
            Self::Start => (crate::types::inbox::InboxDeed::Start, None),
            Self::Archive(reason) => (crate::types::inbox::InboxDeed::Archive, Some(*reason)),
            Self::Heart => (crate::types::inbox::InboxDeed::Heart, None),
            Self::Unheart => (crate::types::inbox::InboxDeed::Unheart, None),
            Self::Snooze => (crate::types::inbox::InboxDeed::Snooze, None),
            Self::Unmute => (crate::types::inbox::InboxDeed::Unmute, None),
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::inbox_deeds)]
struct DeedRow {
    finding_fingerprint: Option<crate::types::sentinel::SentinelFingerprint>,
    insight_id: Option<crate::types::InsightId>,
    suggestion_id: Option<crate::types::SuggestionId>,
    deed: crate::types::inbox::InboxDeed,
    archive_reason: Option<crate::types::inbox::ArchiveReason>,
    note: Option<crate::types::NonEmptyText>,
    admin_user_id: Option<crate::types::AdminUserId>,
    at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub item: Item,
    pub deed: Deed,
    pub note: Option<crate::types::NonEmptyText>,
    pub admin: Option<crate::types::AdminUserId>,
    pub at: time::OffsetDateTime,
}

impl Done {
    fn from_row(row: DeedRow) -> Self {
        let deed = match (row.deed, row.archive_reason) {
            (crate::types::inbox::InboxDeed::Archive, Some(reason)) => Deed::Archive(reason),
            (crate::types::inbox::InboxDeed::Start, None) => Deed::Start,
            (crate::types::inbox::InboxDeed::Heart, None) => Deed::Heart,
            (crate::types::inbox::InboxDeed::Unheart, None) => Deed::Unheart,
            (crate::types::inbox::InboxDeed::Snooze, None) => Deed::Snooze,
            (crate::types::inbox::InboxDeed::Unmute, None) => Deed::Unmute,
            _ => unreachable!("inbox_deeds_reason_of_archive"),
        };
        Self {
            item: Item::from_columns(row.finding_fingerprint, row.insight_id, row.suggestion_id),
            deed,
            note: row.note,
            admin: row.admin_user_id,
            at: row.at,
        }
    }
}

pub async fn insert_deed(
    connection: &mut crate::WriteConnection<'_>,
    item: &Item,
    deed: &Deed,
    note: Option<&crate::types::NonEmptyText>,
    admin: Option<crate::types::AdminUserId>,
) -> Result<(), crate::Error> {
    let (fingerprint, insight, suggestion) = item.columns();
    let (deed, reason) = deed.columns();
    let at = connection.now().get();
    diesel::insert_into(crate::schema::inbox_deeds::table)
        .values((
            crate::schema::inbox_deeds::finding_fingerprint.eq(fingerprint),
            crate::schema::inbox_deeds::insight_id.eq(insight),
            crate::schema::inbox_deeds::suggestion_id.eq(suggestion),
            crate::schema::inbox_deeds::deed.eq(deed),
            crate::schema::inbox_deeds::archive_reason.eq(reason),
            crate::schema::inbox_deeds::note.eq(note),
            crate::schema::inbox_deeds::admin_user_id.eq(admin),
            crate::schema::inbox_deeds::at.eq(at),
        ))
        .execute_one(connection)
        .await
}

pub async fn deeds_of(
    connection: &mut crate::ReadConnection<'_>,
    item: &Item,
) -> Result<Vec<Done>, crate::Error> {
    let deeds = crate::schema::inbox_deeds::table
        .select(DeedRow::as_select())
        .order(crate::schema::inbox_deeds::id.desc());
    let rows = match item {
        Item::Finding(fingerprint) => {
            deeds
                .filter(crate::schema::inbox_deeds::finding_fingerprint.eq(fingerprint))
                .load_up_to(connection, HISTORY_MAX)
                .await?
        },
        Item::Insight(id) => {
            deeds
                .filter(crate::schema::inbox_deeds::insight_id.eq(id))
                .load_up_to(connection, HISTORY_MAX)
                .await?
        },
        Item::Suggestion(id) => {
            deeds
                .filter(crate::schema::inbox_deeds::suggestion_id.eq(id))
                .load_up_to(connection, HISTORY_MAX)
                .await?
        },
    };
    Ok(rows.into_iter().map(Done::from_row).collect())
}

pub async fn archives(
    connection: &mut crate::ReadConnection<'_>,
    kind: Kind,
) -> Result<Vec<Done>, crate::Error> {
    let deeds = crate::schema::inbox_deeds::table
        .filter(crate::schema::inbox_deeds::deed.eq(crate::types::inbox::InboxDeed::Archive))
        .select(DeedRow::as_select())
        .order(crate::schema::inbox_deeds::id.desc());
    let rows = match kind {
        Kind::Finding => {
            deeds
                .filter(crate::schema::inbox_deeds::finding_fingerprint.is_not_null())
                .load_up_to(connection, REGRADES_MAX)
                .await?
        },
        Kind::Insight => {
            deeds
                .filter(crate::schema::inbox_deeds::insight_id.is_not_null())
                .load_up_to(connection, REGRADES_MAX)
                .await?
        },
        Kind::Suggestion => {
            deeds
                .filter(crate::schema::inbox_deeds::suggestion_id.is_not_null())
                .load_up_to(connection, REGRADES_MAX)
                .await?
        },
    };
    Ok(rows.into_iter().map(Done::from_row).collect())
}

pub async fn finding_opinions_since(
    connection: &mut crate::ReadConnection<'_>,
    since: time::OffsetDateTime,
) -> Result<Vec<Done>, crate::Error> {
    let opinions = [
        crate::types::inbox::InboxDeed::Archive,
        crate::types::inbox::InboxDeed::Heart,
        crate::types::inbox::InboxDeed::Unheart,
        crate::types::inbox::InboxDeed::Unmute,
    ];
    let rows = crate::schema::inbox_deeds::table
        .filter(crate::schema::inbox_deeds::finding_fingerprint.is_not_null())
        .filter(crate::schema::inbox_deeds::deed.eq_any(opinions))
        .filter(crate::schema::inbox_deeds::at.ge(since))
        .select(DeedRow::as_select())
        .order(crate::schema::inbox_deeds::id.desc())
        .load_up_to(connection, REGRADES_MAX)
        .await?;
    Ok(rows.into_iter().map(Done::from_row).collect())
}
