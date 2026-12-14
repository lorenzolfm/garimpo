use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

diesel::allow_columns_to_appear_in_same_group_by_clause!(
    crate::schema::projects::slug,
    crate::schema::jobs::name,
    crate::schema::jobs::state,
);

const COUNTED_JOB_GROUPS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1024).unwrap();
const WORKER_STATUS_COUNT_MAX: u16 = 4;
const LOOKUP_IDS_MAX: u16 = 512;

#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const assert against slice len where From is not const"
)]
const _: () = assert!((WORKER_STATUS_COUNT_MAX as usize) == crate::types::WorkerStatus::ALL.len());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobStateCount {
    pub project_slug: String,
    pub job_name: String,
    pub state: crate::types::JobState,
    pub jobs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobCounts {
    pub groups: Vec<JobStateCount>,
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerStatusCount {
    pub status: crate::types::WorkerStatus,
    pub workers: u64,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ProjectSlugRow {
    slug: crate::types::ProjectSlug,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct JobStateCountRow {
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    project_slug: crate::types::ProjectSlug,
    name: crate::types::JobName,
    state: crate::types::JobState,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    jobs: i64,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerStatusCountRow {
    status: crate::types::WorkerStatus,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    workers: i64,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerIdNameRow {
    id: crate::types::WorkerId,
    name: crate::types::ci::WorkerName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct RunProjectSlugRow {
    id: crate::types::RunId,
    #[diesel(embed)]
    project: ProjectSlugRow,
}

pub async fn count_jobs_by_state(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<JobCounts, crate::Error> {
    let page: crate::Page<JobStateCountRow> = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .group_by((
            crate::schema::projects::slug,
            crate::schema::jobs::name,
            crate::schema::jobs::state,
        ))
        .select(JobStateCountRow::as_select())
        .order((
            diesel::dsl::count_star().desc(),
            crate::schema::projects::slug.asc(),
            crate::schema::jobs::name.asc(),
            crate::schema::jobs::state.asc(),
        ))
        .load_page(connection, COUNTED_JOB_GROUPS_MAX)
        .await?;
    let more = page.more_after().is_some();
    let groups = page
        .into_rows()
        .into_iter()
        .map(|row| {
            let jobs = u64::try_from(row.jobs).unwrap_or_else(|_| unreachable!("{}", row.jobs));
            JobStateCount {
                project_slug: row.project_slug.into_string(),
                job_name: row.name.into_string(),
                state: row.state,
                jobs,
            }
        })
        .collect();
    Ok(JobCounts { groups, more })
}

pub async fn count_workers_by_status(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<WorkerStatusCount>, crate::Error> {
    let rows: Vec<WorkerStatusCountRow> = crate::schema::workers::table
        .group_by(crate::schema::workers::status)
        .select(WorkerStatusCountRow::as_select())
        .order(crate::schema::workers::status.asc())
        .load_at_most(connection, WORKER_STATUS_COUNT_MAX)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let workers =
                u64::try_from(row.workers).unwrap_or_else(|_| unreachable!("{}", row.workers));
            WorkerStatusCount { status: row.status, workers }
        })
        .collect())
}

pub async fn get_project_slug(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<String, crate::Error> {
    let row: ProjectSlugRow = crate::schema::projects::table
        .find(project_id)
        .select(ProjectSlugRow::as_select())
        .load_one(connection)
        .await?;
    Ok(row.slug.into_string())
}

pub async fn get_project_slugs_by_run_ids(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<std::collections::BTreeMap<crate::types::RunId, String>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let mut out = std::collections::BTreeMap::new();
    for chunk in run_ids.chunks(usize::from(LOOKUP_IDS_MAX)) {
        let limit = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk len bounded by LOOKUP_IDS_MAX"));
        let rows: Vec<RunProjectSlugRow> = crate::schema::runs::table
            .inner_join(
                crate::schema::projects::table
                    .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
            )
            .filter(crate::schema::runs::id.eq_any(chunk))
            .select(RunProjectSlugRow::as_select())
            .load_at_most(connection, limit)
            .await?;
        for row in rows {
            out.insert(row.id, row.project.slug.into_string());
        }
    }
    Ok(out)
}

pub async fn get_worker_names_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    worker_ids: &[crate::types::WorkerId],
) -> Result<std::collections::BTreeMap<crate::types::WorkerId, String>, crate::Error> {
    if worker_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let mut out = std::collections::BTreeMap::new();
    for chunk in worker_ids.chunks(usize::from(LOOKUP_IDS_MAX)) {
        let limit = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk len bounded by LOOKUP_IDS_MAX"));
        let rows: Vec<WorkerIdNameRow> = crate::schema::workers::table
            .filter(crate::schema::workers::id.eq_any(chunk))
            .select(WorkerIdNameRow::as_select())
            .load_at_most(connection, limit)
            .await?;
        for row in rows {
            out.insert(row.id, row.name.into_string());
        }
    }
    Ok(out)
}
