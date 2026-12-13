use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const PAGE_LIMIT_MAX: u16 = 50;
pub const LOG_CHUNKS_SCAN_MAX: u16 = 1024;
pub const ACTIVE_JOBS_PER_PAGE_MAX: u16 = 2048;

const fn nonzero_u16(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

const LOG_CHUNKS_SCAN_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(LOG_CHUNKS_SCAN_MAX);

macro_rules! pair_not_equal {
    ($a:path, $b:path) => {
        impl diesel::query_source::TableNotEqual<$b> for $a {}
        impl diesel::query_source::TableNotEqual<$a> for $b {}
    };
}

pair_not_equal!(crate::schema::job_artifacts::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_artifacts::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::job_artifacts::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::jobs::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::jobs::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::runs::table, crate::schema::projects::table);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
pub struct ProjectRefRow {
    pub id: crate::types::ProjectId,
    pub public_id: crate::types::Uuidv7,
    pub slug: crate::types::ProjectSlug,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
pub struct WorkerNameRow {
    pub id: crate::types::WorkerId,
    pub name: crate::types::WorkerName,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
pub struct JobIdentityRow {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
pub struct RunPublicIdRow {
    pub id: crate::types::RunId,
    pub public_id: crate::types::Uuidv7,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_log_chunks, check_for_backend(diesel::pg::Pg))]
pub struct LogChunkRow {
    pub seq: crate::types::NonNegativeBigint,
    pub stream: crate::types::JobLogStream,
    pub byte_offset: crate::types::NonNegativeInteger,
    pub data: crate::types::ci::JobLogChunkData,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Diesel projection of public worker status and capability columns"
)]
#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
pub struct WorkerSummaryRow {
    pub id: crate::types::WorkerId,
    pub name: crate::types::WorkerName,
    pub status: crate::types::WorkerStatus,
    pub os: crate::types::WorkerOs,
    pub arch: crate::types::WorkerArch,
    pub cpu_cores: crate::types::PositiveInteger,
    pub memory_mib: crate::types::PositiveInteger,
    pub disk_free_mib: crate::types::NonNegativeBigint,
    pub cap_nix: bool,
    pub cap_nix_eval_jobs: bool,
    pub cap_podman: bool,
    pub cap_docker: bool,
    pub cap_attic: bool,
    pub labels: Vec<Option<String>>,
    pub max_concurrency: crate::types::PositiveSmallint,
    pub paused: bool,
    pub accepting_work: bool,
    pub created_at: time::OffsetDateTime,
    pub last_heartbeat_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
pub struct ActiveWorkerJobRow {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
    pub run_id: crate::types::RunId,
    pub worker_id: Option<crate::types::WorkerId>,
    pub name: crate::types::JobName,
    pub kind: crate::types::JobKind,
    pub state: crate::types::JobState,
    pub started_at: Option<time::OffsetDateTime>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct CrashJobRefRow {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::JobName,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct CrashRunRefRow {
    pub public_id: crate::types::Uuidv7,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_artifacts, check_for_backend(diesel::pg::Pg))]
struct JoinedCrashRow {
    #[diesel(embed)]
    artifact: crate::queries::runs::JobArtifactRow,
    #[diesel(embed)]
    job: CrashJobRefRow,
    #[diesel(embed)]
    run: CrashRunRefRow,
    #[diesel(embed)]
    project: ProjectRefRow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnacknowledgedCrashRow {
    pub artifact: crate::queries::runs::JobArtifactRow,
    pub job_id: crate::types::JobId,
    pub job_public_id: crate::types::Uuidv7,
    pub job_name: crate::types::JobName,
    pub run_public_id: crate::types::Uuidv7,
    pub project_public_id: crate::types::Uuidv7,
    pub project_slug: crate::types::ProjectSlug,
}

pub async fn get_project_refs_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
) -> Result<Vec<ProjectRefRow>, crate::Error> {
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(project_ids.len() <= usize::from(PAGE_LIMIT_MAX));
    let count = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by PAGE_LIMIT_MAX"));
    crate::schema::projects::table
        .filter(crate::schema::projects::id.eq_any(project_ids))
        .select(ProjectRefRow::as_select())
        .load_at_most(connection, count)
        .await
}

pub async fn get_project_ref_by_id(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<ProjectRefRow, crate::Error> {
    crate::schema::projects::table
        .find(project_id)
        .select(ProjectRefRow::as_select())
        .load_one(connection)
        .await
}

pub async fn list_runs_filtered(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    ref_name: Option<&crate::types::GitRefName>,
    state: Option<crate::types::RunState>,
    before_id: Option<crate::types::RunId>,
    limit: std::num::NonZeroU16,
) -> Result<crate::Page<crate::queries::runs::RunRow>, crate::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(PAGE_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let mut query = crate::schema::runs::table
        .select(crate::queries::runs::RunRow::as_select())
        .order(crate::schema::runs::id.desc())
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::runs::project_id.eq(pid));
    }
    if let Some(branch_ref) = ref_name {
        query = query.filter(crate::schema::runs::ref_name.eq(branch_ref));
    }
    if let Some(filter_state) = state {
        query = query.filter(crate::schema::runs::state.eq(filter_state));
    }
    if let Some(cursor) = before_id {
        query = query.filter(crate::schema::runs::id.lt(cursor));
    }
    query.load_page(connection, capped).await
}

pub async fn get_run_by_id(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<crate::queries::runs::RunRow>, crate::Error> {
    crate::schema::runs::table
        .find(run_id)
        .select(crate::queries::runs::RunRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_worker_names_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    worker_ids: &[crate::types::WorkerId],
) -> Result<Vec<WorkerNameRow>, crate::Error> {
    if worker_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(worker_ids.len() <= usize::from(crate::queries::runs::JOBS_PER_RUN_MAX));
    let count = u16::try_from(worker_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by JOBS_PER_RUN_MAX"));
    crate::schema::workers::table
        .filter(crate::schema::workers::id.eq_any(worker_ids))
        .select(WorkerNameRow::as_select())
        .load_at_most(connection, count)
        .await
}

pub async fn get_job_identity_by_public_id(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<JobIdentityRow>, crate::Error> {
    crate::schema::jobs::table
        .filter(crate::schema::jobs::public_id.eq(public_id))
        .select(JobIdentityRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_job_identity_by_id(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<Option<JobIdentityRow>, crate::Error> {
    crate::schema::jobs::table
        .find(job_id)
        .select(JobIdentityRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_job_log_total_bytes(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<u64, crate::Error> {
    let last: Option<LogChunkRow> = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .select(LogChunkRow::as_select())
        .order(crate::schema::job_log_chunks::seq.desc())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next();
    Ok(match last {
        None => 0,
        Some(chunk) => {
            let offset = u64::try_from(*chunk.byte_offset)
                .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u64"));
            let len = u64::try_from(chunk.data.as_bytes().len())
                .unwrap_or_else(|_| unreachable!("chunk length fits in u64"));
            offset.saturating_add(len)
        },
    })
}

pub async fn read_job_log_chunks_for_range(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    start_byte: u64,
    end_byte: u64,
) -> Result<Vec<LogChunkRow>, crate::Error> {
    if start_byte >= end_byte {
        return Ok(Vec::new());
    }
    let Ok(start_i32) = i32::try_from(start_byte) else {
        return Ok(Vec::new());
    };
    let start_offset = crate::types::NonNegativeInteger::try_from(start_i32)
        .unwrap_or_else(|_| unreachable!("u64 narrowed to i32 is non-negative"));
    let first_seq: Option<crate::types::NonNegativeBigint> = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .filter(crate::schema::job_log_chunks::byte_offset.le(start_offset))
        .select(crate::schema::job_log_chunks::seq)
        .order(crate::schema::job_log_chunks::byte_offset.desc())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next();
    let Some(first_seq) = first_seq else {
        return Ok(Vec::new());
    };
    let end_i32 = i32::try_from(end_byte).unwrap_or(i32::MAX);
    let end_offset = crate::types::NonNegativeInteger::try_from(end_i32)
        .unwrap_or_else(|_| unreachable!("positive end_byte fits in NonNegativeInteger"));
    crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .filter(crate::schema::job_log_chunks::seq.ge(first_seq))
        .filter(crate::schema::job_log_chunks::byte_offset.lt(end_offset))
        .select(LogChunkRow::as_select())
        .order(crate::schema::job_log_chunks::seq.asc())
        .load_up_to(connection, LOG_CHUNKS_SCAN_MAX_NZ)
        .await
}

pub async fn list_workers_page(
    connection: &mut crate::ReadConnection<'_>,
    online_only: bool,
    include_revoked: bool,
    after_id: Option<crate::types::WorkerId>,
    limit: std::num::NonZeroU16,
) -> Result<crate::Page<WorkerSummaryRow>, crate::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(PAGE_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let mut query = crate::schema::workers::table
        .select(WorkerSummaryRow::as_select())
        .order(crate::schema::workers::id.asc())
        .into_boxed();
    if online_only {
        query = query.filter(crate::schema::workers::status.eq(crate::types::WorkerStatus::Online));
    } else if !include_revoked {
        query =
            query.filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked));
    }
    if let Some(cursor) = after_id {
        query = query.filter(crate::schema::workers::id.gt(cursor));
    }
    query.load_page(connection, capped).await
}

pub async fn list_active_jobs_for_workers(
    connection: &mut crate::ReadConnection<'_>,
    worker_ids: &[crate::types::WorkerId],
) -> Result<Vec<ActiveWorkerJobRow>, crate::Error> {
    if worker_ids.is_empty() {
        return Ok(Vec::new());
    }
    let active_states = [
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    crate::schema::jobs::table
        .filter(
            crate::schema::jobs::worker_id
                .eq_any(worker_ids.iter().copied().map(Some).collect::<Vec<_>>())
                .and(crate::schema::jobs::state.eq_any(active_states)),
        )
        .select(ActiveWorkerJobRow::as_select())
        .order((crate::schema::jobs::worker_id.asc(), crate::schema::jobs::id.asc()))
        .load_at_most(connection, ACTIVE_JOBS_PER_PAGE_MAX)
        .await
}

pub async fn get_run_public_ids_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<RunPublicIdRow>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(run_ids.len() <= usize::from(ACTIVE_JOBS_PER_PAGE_MAX));
    let count = u16::try_from(run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by ACTIVE_JOBS_PER_PAGE_MAX"));
    crate::schema::runs::table
        .filter(crate::schema::runs::id.eq_any(run_ids))
        .select(RunPublicIdRow::as_select())
        .load_at_most(connection, count)
        .await
}

pub async fn list_unacknowledged_crashes(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    before_id: Option<crate::types::JobArtifactId>,
    limit: std::num::NonZeroU16,
) -> Result<(Vec<UnacknowledgedCrashRow>, Option<crate::types::JobArtifactId>), crate::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(PAGE_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let mut query = crate::schema::job_artifacts::table
        .inner_join(
            crate::schema::jobs::table
                .on(crate::schema::job_artifacts::job_id.eq(crate::schema::jobs::id)),
        )
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash))
        .filter(crate::schema::job_artifacts::acknowledged_at.is_null())
        .select(JoinedCrashRow::as_select())
        .order(crate::schema::job_artifacts::id.desc())
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::projects::id.eq(pid));
    }
    if let Some(cursor) = before_id {
        query = query.filter(crate::schema::job_artifacts::id.lt(cursor));
    }
    let page = query.load_page(connection, capped).await?;
    let next_before_id = page.more_after().map(|row| row.artifact.id);
    let crashes = page
        .into_rows()
        .into_iter()
        .map(|row| UnacknowledgedCrashRow {
            artifact: row.artifact,
            job_id: row.job.id,
            job_public_id: row.job.public_id,
            job_name: row.job.name,
            run_public_id: row.run.public_id,
            project_public_id: row.project.public_id,
            project_slug: row.project.slug,
        })
        .collect();
    Ok((crashes, next_before_id))
}
