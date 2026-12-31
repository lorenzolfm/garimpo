use crate::Run as _;
use diesel::expression::SelectableHelper as _;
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
    Insight(crate::types::InsightId),
}

impl Item {
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Insight(_) => Kind::Insight,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Insight,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::inbox_regrades)]
struct RegradeRow {
    #[diesel(
        select_expression = crate::schema::inbox_regrades::insight_id.assume_not_null(),
        select_expression_type =
            diesel::dsl::AssumeNotNull<crate::schema::inbox_regrades::insight_id>,
    )]
    insight_id: crate::types::InsightId,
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
    fn from_row(row: &RegradeRow) -> Self {
        let item = Item::Insight(row.insight_id);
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
        Kind::Insight => {
            regrades
                .filter(crate::schema::inbox_regrades::insight_id.is_not_null())
                .distinct_on(crate::schema::inbox_regrades::insight_id)
                .order((crate::schema::inbox_regrades::insight_id.asc(), newest))
                .load_up_to(connection, REGRADES_MAX)
                .await?
        },
    };
    let regrades: Vec<Regrade> = rows.iter().map(Regrade::from_row).collect();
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
    let Item::Insight(insight) = item;
    let chosen_at = connection.now().get();
    diesel::insert_into(crate::schema::inbox_regrades::table)
        .values((
            crate::schema::inbox_regrades::insight_id.eq(insight),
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
        Item::Insight(id) => {
            regrades
                .filter(crate::schema::inbox_regrades::insight_id.eq(id))
                .load_up_to(connection, HISTORY_MAX)
                .await?
        },
    };
    Ok(rows.iter().map(Regrade::from_row).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnoozeHours(u32);

impl SnoozeHours {
    pub fn new(hours: u32) -> Result<Self, &'static str> {
        if (1..=2160).contains(&hours) {
            Ok(Self(hours))
        } else {
            Err("must be between 1 and 2160")
        }
    }

    #[must_use]
    pub fn duration(self) -> time::Duration {
        time::Duration::hours(i64::from(self.0))
    }

    fn note(self) -> crate::types::NonEmptyText {
        crate::types::NonEmptyText::try_from(format!("{} hours", self.0))
            .unwrap_or_else(|_| unreachable!("a duration is nonempty"))
    }

    fn from_note(note: Option<&str>) -> Result<Self, crate::Error> {
        note.and_then(|text| text.strip_suffix(" hours"))
            .and_then(|hours| hours.parse().ok())
            .and_then(|hours| Self::new(hours).ok())
            .ok_or_else(|| {
                crate::Error::Query(diesel::result::Error::DeserializationError(
                    "invalid insight snooze duration".into(),
                ))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    Start,
    Archive(crate::types::inbox::ArchiveReason),
    Heart,
    Unheart,
    Snooze(SnoozeHours),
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
            Self::Snooze(_) => (crate::types::inbox::InboxDeed::Snooze, None),
            Self::Unmute => (crate::types::inbox::InboxDeed::Unmute, None),
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::inbox_deeds)]
struct DeedRow {
    #[diesel(
        select_expression = crate::schema::inbox_deeds::insight_id.assume_not_null(),
        select_expression_type =
            diesel::dsl::AssumeNotNull<crate::schema::inbox_deeds::insight_id>,
    )]
    insight_id: crate::types::InsightId,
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
    fn from_row(row: DeedRow) -> Result<Self, crate::Error> {
        let deed = match (row.deed, row.archive_reason) {
            (crate::types::inbox::InboxDeed::Archive, Some(reason)) => Deed::Archive(reason),
            (crate::types::inbox::InboxDeed::Start, None) => Deed::Start,
            (crate::types::inbox::InboxDeed::Heart, None) => Deed::Heart,
            (crate::types::inbox::InboxDeed::Unheart, None) => Deed::Unheart,
            (crate::types::inbox::InboxDeed::Snooze, None) => {
                Deed::Snooze(SnoozeHours::from_note(row.note.as_deref())?)
            },
            (crate::types::inbox::InboxDeed::Unmute, None) => Deed::Unmute,
            _ => unreachable!("inbox_deeds_reason_of_archive"),
        };
        Ok(Self {
            item: Item::Insight(row.insight_id),
            deed,
            note: row.note,
            admin: row.admin_user_id,
            at: row.at,
        })
    }
}

pub async fn insert_deed(
    connection: &mut crate::WriteConnection<'_>,
    item: &Item,
    deed: &Deed,
    note: Option<&crate::types::NonEmptyText>,
    admin: Option<crate::types::AdminUserId>,
) -> Result<(), crate::Error> {
    let Item::Insight(insight) = item;
    let duration;
    let note = if let Deed::Snooze(hours) = deed {
        duration = hours.note();
        Some(&duration)
    } else {
        note
    };
    let (deed, reason) = deed.columns();
    let at = connection.now().get();
    diesel::insert_into(crate::schema::inbox_deeds::table)
        .values((
            crate::schema::inbox_deeds::insight_id.eq(insight),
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
        Item::Insight(id) => {
            deeds
                .filter(crate::schema::inbox_deeds::insight_id.eq(id))
                .load_up_to(connection, HISTORY_MAX)
                .await?
        },
    };
    rows.into_iter().map(Done::from_row).collect()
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
        Kind::Insight => {
            deeds
                .filter(crate::schema::inbox_deeds::insight_id.is_not_null())
                .load_up_to(connection, REGRADES_MAX)
                .await?
        },
    };
    rows.into_iter().map(Done::from_row).collect()
}

pub async fn snoozes(
    connection: &mut crate::ReadConnection<'_>,
    ids: &[crate::types::InsightId],
) -> Result<Vec<Done>, crate::Error> {
    let rows = crate::schema::inbox_deeds::table
        .filter(crate::schema::inbox_deeds::deed.eq(crate::types::inbox::InboxDeed::Snooze))
        .filter(crate::schema::inbox_deeds::insight_id.eq_any(ids))
        .distinct_on(crate::schema::inbox_deeds::insight_id)
        .order((
            crate::schema::inbox_deeds::insight_id.asc(),
            crate::schema::inbox_deeds::id.desc(),
        ))
        .select(DeedRow::as_select())
        .load_up_to(connection, TRACKED_MAX)
        .await?;
    rows.into_iter().map(Done::from_row).collect()
}
