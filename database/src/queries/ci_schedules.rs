use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::ci_schedules::table, crate::schema::projects::table);

pub const CI_SCHEDULES_PER_PROJECT_MAX: u16 = 16;
pub const CI_SCHEDULES_SCAN_MAX: u16 =
    crate::queries::ci_projects::DECLARED_PROJECTS_MAX * CI_SCHEDULES_PER_PROJECT_MAX;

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
