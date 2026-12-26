use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::ci_schedules::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::ci_schedule_firings::table, crate::schema::ci_schedules::table);
pair_not_equal!(crate::schema::ci_schedule_firings::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::ci_schedule_firings::table, crate::schema::runs::table);

pub const CI_SCHEDULES_PER_PROJECT_MAX: u16 = 16;
pub const CI_SCHEDULES_SCAN_MAX: u16 =
    crate::queries::ci_projects::DECLARED_PROJECTS_MAX * CI_SCHEDULES_PER_PROJECT_MAX;

pub const FIRINGS_PER_DAY_MAX: u16 = 24 * 60 / 5;
pub const FIRINGS_RANGE_DAYS_MAX: u16 = 14;
pub const FIRINGS_PER_RANGE_MAX: u16 = (FIRINGS_RANGE_DAYS_MAX + 1) * FIRINGS_PER_DAY_MAX;
pub const REMOVED_SCHEDULES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(64).unwrap();

const _: () = assert!(CI_SCHEDULES_PER_PROJECT_MAX > 0);
const _: () = assert!(CI_SCHEDULES_SCAN_MAX >= CI_SCHEDULES_PER_PROJECT_MAX);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::ci_schedules)]
pub struct CiScheduleRow {
    pub id: crate::types::CiScheduleId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub name: Option<crate::types::NonEmptyText>,
    pub cron_expression: crate::types::NonEmptyText,
    pub ref_name: crate::types::GitRefName,
    pub time_zone: crate::types::IanaTimeZone,
    pub last_fired_minute: Option<time::OffsetDateTime>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
    pub firings_unknown_before: Option<time::OffsetDateTime>,
}

impl CiScheduleRow {
    #[must_use]
    pub fn spec(&self) -> CiScheduleSpec {
        CiScheduleSpec {
            project_id: self.project_id,
            cron_expression: self.cron_expression.clone(),
            ref_name: self.ref_name.clone(),
            time_zone: self.time_zone.clone(),
        }
    }

    #[must_use]
    pub fn firings_known_from(&self) -> time::OffsetDateTime {
        self.firings_unknown_before.map_or(self.created_at, |at| at.max(self.created_at))
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::ci_schedule_firings)]
pub struct CiScheduleSpec {
    pub project_id: crate::types::ProjectId,
    pub cron_expression: crate::types::NonEmptyText,
    pub ref_name: crate::types::GitRefName,
    pub time_zone: crate::types::IanaTimeZone,
}

#[derive(Debug, Clone)]
pub struct UpsertCiSchedule {
    pub project_id: crate::types::ProjectId,
    pub name: Option<crate::types::NonEmptyText>,
    pub cron_expression: crate::types::NonEmptyText,
    pub ref_name: crate::types::GitRefName,
    pub time_zone: crate::types::IanaTimeZone,
}

pub async fn upsert_ci_schedule(
    connection: &mut crate::WriteConnection<'_>,
    input: &UpsertCiSchedule,
) -> Result<CiScheduleRow, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    diesel::insert_into(crate::schema::ci_schedules::table)
        .values((
            crate::schema::ci_schedules::public_id.eq(public_id),
            crate::schema::ci_schedules::project_id.eq(input.project_id),
            crate::schema::ci_schedules::name.eq(&input.name),
            crate::schema::ci_schedules::cron_expression.eq(&input.cron_expression),
            crate::schema::ci_schedules::ref_name.eq(&input.ref_name),
            crate::schema::ci_schedules::time_zone.eq(&input.time_zone),
            crate::schema::ci_schedules::last_fired_minute.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::ci_schedules::created_at.eq(now),
            crate::schema::ci_schedules::updated_at.eq(now),
        ))
        .on_conflict((
            crate::schema::ci_schedules::project_id,
            crate::schema::ci_schedules::cron_expression,
            crate::schema::ci_schedules::ref_name,
            crate::schema::ci_schedules::time_zone,
        ))
        .do_update()
        .set((
            crate::schema::ci_schedules::name.eq(&input.name),
            crate::schema::ci_schedules::updated_at.eq(now),
        ))
        .returning(CiScheduleRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn delete_removed_ci_schedules(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    kept_ids: &[crate::types::CiScheduleId],
) -> Result<usize, crate::Error> {
    assert!(kept_ids.len() <= usize::from(CI_SCHEDULES_PER_PROJECT_MAX));
    if kept_ids.is_empty() {
        return diesel::delete(
            crate::schema::ci_schedules::table
                .filter(crate::schema::ci_schedules::project_id.eq(project_id)),
        )
        .execute_at_most(connection, usize::from(CI_SCHEDULES_PER_PROJECT_MAX))
        .await;
    }
    diesel::delete(
        crate::schema::ci_schedules::table.filter(
            crate::schema::ci_schedules::project_id
                .eq(project_id)
                .and(diesel::dsl::not(crate::schema::ci_schedules::id.eq_any(kept_ids))),
        ),
    )
    .execute_at_most(connection, usize::from(CI_SCHEDULES_PER_PROJECT_MAX))
    .await
}

#[cfg(feature = "testing")]
pub async fn list_for_project(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<CiScheduleRow>, crate::Error> {
    crate::schema::ci_schedules::table
        .filter(crate::schema::ci_schedules::project_id.eq(project_id))
        .order(crate::schema::ci_schedules::id.asc())
        .select(CiScheduleRow::as_select())
        .load_at_most(connection, CI_SCHEDULES_PER_PROJECT_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
pub struct CiScheduleProjectRow {
    pub public_id: crate::types::Uuidv7,
    pub slug: crate::types::ProjectSlug,
    pub enabled: bool,
    pub github_repo_id: Option<crate::types::PositiveBigint>,
    pub installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::ci_schedules)]
pub struct CiScheduleWithProjectRow {
    #[diesel(embed)]
    pub schedule: CiScheduleRow,
    #[diesel(embed)]
    pub project: CiScheduleProjectRow,
}

pub async fn list_with_projects(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
) -> Result<Vec<CiScheduleWithProjectRow>, crate::Error> {
    let mut query = crate::schema::ci_schedules::table
        .inner_join(crate::schema::projects::table)
        .select(CiScheduleWithProjectRow::as_select())
        .order(crate::schema::ci_schedules::id.asc())
        .into_boxed();
    if let Some(id) = project_id {
        query = query.filter(crate::schema::ci_schedules::project_id.eq(id));
    }
    query.load_at_most(connection, CI_SCHEDULES_SCAN_MAX).await
}

pub async fn find_branch_head(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    ref_name: &crate::types::GitRefName,
) -> Result<Option<crate::types::Commit>, crate::Error> {
    assert!(ref_name.as_str().starts_with("refs/heads/"));
    let head: Option<Option<crate::types::Commit>> = crate::schema::github_ref_heads::table
        .find((project_id, ref_name.as_str()))
        .select(crate::schema::github_ref_heads::head_sha)
        .load_at_most_one(connection)
        .await?;
    Ok(head.flatten())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueCiScheduleCandidate {
    pub schedule: CiScheduleRow,
    pub local_now: time::PrimitiveDateTime,
}

pub async fn local_timestamp_in_time_zone(
    connection: &mut crate::ReadConnection<'_>,
    at: time::OffsetDateTime,
    time_zone: &crate::types::IanaTimeZone,
) -> Result<time::PrimitiveDateTime, crate::Error> {
    diesel::select(crate::queries::sql_functions::local_timestamp_in_time_zone(at, time_zone))
        .load_one(connection)
        .await
}

pub async fn list_due_candidates(
    connection: &mut crate::ReadConnection<'_>,
    current_minute: time::OffsetDateTime,
) -> Result<Vec<DueCiScheduleCandidate>, crate::Error> {
    let rows: Vec<(CiScheduleRow, time::PrimitiveDateTime)> = crate::schema::ci_schedules::table
        .filter(
            crate::schema::ci_schedules::last_fired_minute
                .is_null()
                .or(crate::schema::ci_schedules::last_fired_minute.lt(current_minute)),
        )
        .order(crate::schema::ci_schedules::id.asc())
        .select((
            CiScheduleRow::as_select(),
            crate::queries::sql_functions::local_timestamp_in_time_zone(
                current_minute,
                crate::schema::ci_schedules::time_zone,
            ),
        ))
        .load_at_most(connection, CI_SCHEDULES_SCAN_MAX)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(schedule, local_now)| DueCiScheduleCandidate { schedule, local_now })
        .collect())
}

pub async fn mark_fired(
    connection: &mut crate::WriteConnection<'_>,
    schedule_id: crate::types::CiScheduleId,
    current_minute: time::OffsetDateTime,
) -> Result<bool, crate::Error> {
    let now = connection.now();
    let updated = diesel::update(
        crate::schema::ci_schedules::table.filter(
            crate::schema::ci_schedules::id.eq(schedule_id).and(
                crate::schema::ci_schedules::last_fired_minute
                    .is_null()
                    .or(crate::schema::ci_schedules::last_fired_minute.lt(current_minute)),
            ),
        ),
    )
    .set((
        crate::schema::ci_schedules::last_fired_minute.eq(Some(current_minute)),
        crate::schema::ci_schedules::updated_at.eq(now),
    ))
    .execute_at_most(connection, 1)
    .await?;
    assert!(updated <= 1);
    Ok(updated == 1)
}

pub async fn record_started(
    connection: &mut crate::WriteConnection<'_>,
    spec: &CiScheduleSpec,
    scheduled_at: time::OffsetDateTime,
    run_id: crate::types::RunId,
) -> Result<(), crate::Error> {
    let recorded = diesel::insert_into(crate::schema::ci_schedule_firings::table)
        .values((
            crate::schema::ci_schedule_firings::project_id.eq(spec.project_id),
            crate::schema::ci_schedule_firings::cron_expression.eq(&spec.cron_expression),
            crate::schema::ci_schedule_firings::ref_name.eq(&spec.ref_name),
            crate::schema::ci_schedule_firings::time_zone.eq(&spec.time_zone),
            crate::schema::ci_schedule_firings::scheduled_at.eq(scheduled_at),
            crate::schema::ci_schedule_firings::run_id.eq(Some(run_id)),
        ))
        .on_conflict((
            crate::schema::ci_schedule_firings::project_id,
            crate::schema::ci_schedule_firings::cron_expression,
            crate::schema::ci_schedule_firings::ref_name,
            crate::schema::ci_schedule_firings::time_zone,
            crate::schema::ci_schedule_firings::scheduled_at,
        ))
        .do_update()
        .set((
            crate::schema::ci_schedule_firings::run_id.eq(Some(run_id)),
            crate::schema::ci_schedule_firings::skip_reason
                .eq(None::<crate::types::CiScheduleSkipReason>),
        ))
        .execute_at_most(connection, 1)
        .await?;
    assert_eq!(recorded, 1);
    Ok(())
}

pub async fn record_skipped(
    connection: &mut crate::WriteConnection<'_>,
    spec: &CiScheduleSpec,
    scheduled_at: time::OffsetDateTime,
    reason: crate::types::CiScheduleSkipReason,
) -> Result<(), crate::Error> {
    let recorded = diesel::insert_into(crate::schema::ci_schedule_firings::table)
        .values((
            crate::schema::ci_schedule_firings::project_id.eq(spec.project_id),
            crate::schema::ci_schedule_firings::cron_expression.eq(&spec.cron_expression),
            crate::schema::ci_schedule_firings::ref_name.eq(&spec.ref_name),
            crate::schema::ci_schedule_firings::time_zone.eq(&spec.time_zone),
            crate::schema::ci_schedule_firings::scheduled_at.eq(scheduled_at),
            crate::schema::ci_schedule_firings::skip_reason.eq(Some(reason)),
        ))
        .on_conflict_do_nothing()
        .execute_at_most(connection, 1)
        .await?;
    assert!(recorded <= 1);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiScheduleRun {
    pub scheduled_at: time::OffsetDateTime,
    pub run_id: crate::types::RunId,
    pub run_public_id: crate::types::Uuidv7,
    pub state: crate::types::RunState,
    pub schedule_name: Option<crate::types::NonEmptyText>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CiScheduleFiring {
    Started(CiScheduleRun),
    Skipped { scheduled_at: time::OffsetDateTime, reason: crate::types::CiScheduleSkipReason },
}

impl CiScheduleFiring {
    #[must_use]
    pub const fn scheduled_at(&self) -> time::OffsetDateTime {
        match self {
            Self::Started(run) => run.scheduled_at,
            Self::Skipped { scheduled_at, .. } => *scheduled_at,
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct FiredRunRow {
    id: crate::types::RunId,
    public_id: crate::types::Uuidv7,
    state: crate::types::RunState,
    ci_schedule_name: Option<crate::types::NonEmptyText>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::ci_schedule_firings)]
struct FiringRow {
    scheduled_at: time::OffsetDateTime,
    skip_reason: Option<crate::types::CiScheduleSkipReason>,
    #[diesel(embed)]
    run: Option<FiredRunRow>,
}

impl TryFrom<FiringRow> for CiScheduleFiring {
    type Error = crate::Error;

    fn try_from(row: FiringRow) -> Result<Self, Self::Error> {
        let FiringRow { scheduled_at, skip_reason, run } = row;
        match (skip_reason, run) {
            (None, Some(run)) => Ok(Self::Started(CiScheduleRun {
                scheduled_at,
                run_id: run.id,
                run_public_id: run.public_id,
                state: run.state,
                schedule_name: run.ci_schedule_name,
            })),
            (Some(reason), None) => Ok(Self::Skipped { scheduled_at, reason }),
            (None, None) | (Some(_), Some(_)) => {
                Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!("the firing at {scheduled_at} needs a run or a skip reason").into(),
                )))
            },
        }
    }
}

pub async fn list_firings(
    connection: &mut crate::ReadConnection<'_>,
    spec: &CiScheduleSpec,
    from: time::OffsetDateTime,
    before: time::OffsetDateTime,
) -> Result<Vec<CiScheduleFiring>, crate::Error> {
    assert!(from < before);
    assert!(before - from <= time::Duration::days(i64::from(FIRINGS_RANGE_DAYS_MAX)));
    let rows: Vec<FiringRow> = crate::schema::ci_schedule_firings::table
        .left_join(crate::schema::runs::table)
        .filter(
            crate::schema::ci_schedule_firings::project_id
                .eq(spec.project_id)
                .and(crate::schema::ci_schedule_firings::cron_expression.eq(&spec.cron_expression))
                .and(crate::schema::ci_schedule_firings::ref_name.eq(&spec.ref_name))
                .and(crate::schema::ci_schedule_firings::time_zone.eq(&spec.time_zone))
                .and(crate::schema::ci_schedule_firings::scheduled_at.ge(from))
                .and(crate::schema::ci_schedule_firings::scheduled_at.lt(before)),
        )
        .order(crate::schema::ci_schedule_firings::scheduled_at.asc())
        .select(FiringRow::as_select())
        .load_at_most(connection, FIRINGS_PER_RANGE_MAX)
        .await?;
    rows.into_iter().map(CiScheduleFiring::try_from).collect()
}

pub async fn find_last_run(
    connection: &mut crate::ReadConnection<'_>,
    spec: &CiScheduleSpec,
) -> Result<Option<CiScheduleRun>, crate::Error> {
    let newest: Vec<FiringRow> = crate::schema::ci_schedule_firings::table
        .left_join(crate::schema::runs::table)
        .filter(
            crate::schema::ci_schedule_firings::project_id
                .eq(spec.project_id)
                .and(crate::schema::ci_schedule_firings::cron_expression.eq(&spec.cron_expression))
                .and(crate::schema::ci_schedule_firings::ref_name.eq(&spec.ref_name))
                .and(crate::schema::ci_schedule_firings::time_zone.eq(&spec.time_zone))
                .and(crate::schema::ci_schedule_firings::run_id.is_not_null()),
        )
        .order(crate::schema::ci_schedule_firings::scheduled_at.desc())
        .select(FiringRow::as_select())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    match newest.into_iter().next().map(CiScheduleFiring::try_from).transpose()? {
        Some(CiScheduleFiring::Started(run)) => Ok(Some(run)),
        Some(CiScheduleFiring::Skipped { .. }) => unreachable!("filtered run_id IS NOT NULL"),
        None => Ok(None),
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::ci_schedule_firings)]
pub struct RemovedCiScheduleRow {
    #[diesel(embed)]
    pub spec: CiScheduleSpec,
    #[diesel(embed)]
    pub project: CiScheduleProjectRow,
}

pub async fn list_removed_with_firings(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    from: time::OffsetDateTime,
    before: time::OffsetDateTime,
) -> Result<Vec<RemovedCiScheduleRow>, crate::Error> {
    assert!(from < before);
    assert!(before - from <= time::Duration::days(i64::from(FIRINGS_RANGE_DAYS_MAX)));
    let current = crate::schema::ci_schedules::table.filter(
        crate::schema::ci_schedules::project_id
            .eq(crate::schema::ci_schedule_firings::project_id)
            .and(
                crate::schema::ci_schedules::cron_expression
                    .eq(crate::schema::ci_schedule_firings::cron_expression),
            )
            .and(
                crate::schema::ci_schedules::ref_name
                    .eq(crate::schema::ci_schedule_firings::ref_name),
            )
            .and(
                crate::schema::ci_schedules::time_zone
                    .eq(crate::schema::ci_schedule_firings::time_zone),
            ),
    );
    let mut query = crate::schema::ci_schedule_firings::table
        .inner_join(crate::schema::projects::table)
        .filter(
            crate::schema::ci_schedule_firings::scheduled_at
                .ge(from)
                .and(crate::schema::ci_schedule_firings::scheduled_at.lt(before))
                .and(diesel::dsl::not(diesel::dsl::exists(current))),
        )
        .select(RemovedCiScheduleRow::as_select())
        .distinct()
        .order((
            crate::schema::ci_schedule_firings::project_id.asc(),
            crate::schema::ci_schedule_firings::cron_expression.asc(),
            crate::schema::ci_schedule_firings::ref_name.asc(),
            crate::schema::ci_schedule_firings::time_zone.asc(),
        ))
        .into_boxed();
    if let Some(id) = project_id {
        query = query.filter(crate::schema::ci_schedule_firings::project_id.eq(id));
    }
    query.load_up_to(connection, REMOVED_SCHEDULES_MAX).await
}
