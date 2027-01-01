use crate::Run as _;
use diesel::PgJsonbExpressionMethods as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const PAGE_LIMIT_DEFAULT: u16 = 25;
pub const PAGE_LIMIT_MAX: u16 = 50;
pub const LOG_CHUNKS_SCAN_MAX: u16 = 1024;
pub const LOG_RANGES_MAX: usize = 64;
pub const LOG_CHUNKS_BATCH_SCAN_MAX: u16 = 8192;
pub const ACTIVE_JOBS_PER_PAGE_MAX: u16 = 2048;

const _: () = assert!(PAGE_LIMIT_DEFAULT >= 1 && PAGE_LIMIT_DEFAULT <= PAGE_LIMIT_MAX);

const fn nonzero_u16(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

const LOG_CHUNKS_SCAN_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(LOG_CHUNKS_SCAN_MAX);
const LOG_CHUNKS_BATCH_SCAN_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(LOG_CHUNKS_BATCH_SCAN_MAX);
const ACTIVE_JOBS_PER_PAGE_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(ACTIVE_JOBS_PER_PAGE_MAX);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageLimit(std::num::NonZeroU16);

impl PageLimit {
    pub const DEFAULT: Self = Self(nonzero_u16(PAGE_LIMIT_DEFAULT));

    #[must_use]
    pub const fn try_new(value: u16) -> Option<Self> {
        if value == 0 || value > PAGE_LIMIT_MAX {
            return None;
        }
        Some(Self(nonzero_u16(value)))
    }

    #[must_use]
    pub const fn get(self) -> std::num::NonZeroU16 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerVisibility {
    OnlineOnly,
    NonRevoked,
    All,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
pub struct ProjectRefRow {
    pub id: crate::types::ProjectId,
    pub public_id: crate::types::Uuidv7,
    pub slug: crate::types::ProjectSlug,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::workers)]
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
#[diesel(table_name = crate::schema::jobs)]
pub struct JobIdentityRow {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
    #[diesel(select_expression = crate::schema::runs::project_id)]
    pub project_id: crate::types::ProjectId,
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
#[diesel(table_name = crate::schema::runs)]
pub struct RunPublicIdRow {
    pub id: crate::types::RunId,
    pub public_id: crate::types::Uuidv7,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_log_chunks)]
pub struct LogChunkRow {
    pub received_at: Option<time::OffsetDateTime>,
    pub seq: crate::types::NonNegativeBigint,
    pub stream: crate::types::JobLogStream,
    pub byte_offset: crate::types::NonNegativeInteger,
    pub data: crate::types::ci::JobLogChunkData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobLogRange {
    pub job_id: crate::types::JobId,
    start_byte: crate::types::NonNegativeInteger,
    end_byte: crate::types::NonNegativeInteger,
}

impl JobLogRange {
    #[must_use]
    pub fn try_new(job_id: crate::types::JobId, bytes: std::ops::Range<u64>) -> Option<Self> {
        let start = i32::try_from(bytes.start).ok()?;
        let end = i32::try_from(bytes.end).ok()?;
        if start >= end || end > crate::types::ci::JOB_LOG_TOTAL_BYTES_MAX {
            return None;
        }
        Some(Self { job_id, start_byte: start.try_into().ok()?, end_byte: end.try_into().ok()? })
    }

    #[must_use]
    pub fn bytes(self) -> std::ops::Range<u64> {
        let bytes = |offset: crate::types::NonNegativeInteger| {
            u64::try_from(*offset).unwrap_or_else(|_| unreachable!("a log offset is nonnegative"))
        };
        bytes(self.start_byte)..bytes(self.end_byte)
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_log_chunks)]
struct JobLogChunkRow {
    job_id: crate::types::JobId,
    #[diesel(embed)]
    chunk: LogChunkRow,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Diesel projection of public worker status and capability columns"
)]
#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::workers)]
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
    pub labels: crate::types::ci::Labels,
    pub max_concurrency: crate::types::ci::MaxConcurrency,
    pub paused: bool,
    pub accepting_work: bool,
    pub created_at: time::OffsetDateTime,
    pub last_heartbeat_at: time::OffsetDateTime,
    pub gate_kind: Option<crate::types::WorkerGateKind>,
    pub gate_reason: Option<crate::types::ci::GateReason>,
    pub gated_since: Option<time::OffsetDateTime>,
    pub headroom_cores_free_millicores: Option<crate::types::NonNegativeInteger>,
    pub headroom_memory_available_mib: Option<crate::types::NonNegativeInteger>,
    pub headroom_root_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    pub headroom_nix_store_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    pub headroom_owner_active: Option<bool>,
    pub headroom_reported_at: Option<time::OffsetDateTime>,
    pub budget_leasing_enabled: Option<crate::types::Tautology>,
    pub supports_budget_leasing: Option<crate::types::Tautology>,
    pub budget_cores_millicores: Option<crate::types::PositiveInteger>,
    pub budget_memory_mib: Option<crate::types::PositiveInteger>,
    pub budget_max_jobs: Option<crate::types::PositiveSmallint>,
    pub budget_memory_floor_mib: Option<crate::types::PositiveInteger>,
    pub owner_budget: Option<crate::types::WorkerOwnerBudget>,
    pub budget_limit_cores_millicores: Option<crate::types::PositiveInteger>,
    pub budget_limit_memory_mib: Option<crate::types::PositiveInteger>,
    pub nix_daemon_memory_limit_mib: Option<crate::types::PositiveInteger>,
    pub nix_daemon_memory_room_mib: Option<crate::types::PositiveInteger>,
    pub code_rule: crate::types::WorkerCodeRule,
    pub code_projects: Option<crate::types::ci::CodeProjects>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerSummaryGate {
    pub kind: crate::types::WorkerGateKind,
    pub reason: crate::types::ci::GateReason,
    pub since: time::OffsetDateTime,
}

impl WorkerSummaryRow {
    pub fn gate(&self) -> Result<Option<WorkerSummaryGate>, crate::Error> {
        match (self.status, self.gate_kind, &self.gate_reason, self.gated_since) {
            (crate::types::WorkerStatus::Gated, Some(kind), Some(reason), Some(since)) => {
                Ok(Some(WorkerSummaryGate { kind, reason: reason.clone(), since }))
            },
            (
                crate::types::WorkerStatus::Online
                | crate::types::WorkerStatus::Offline
                | crate::types::WorkerStatus::Draining
                | crate::types::WorkerStatus::Revoked,
                None,
                None,
                None,
            ) => Ok(None),
            _ => Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                format!(
                    "worker {} has inconsistent status={:?} and gate columns",
                    *self.id, self.status
                )
                .into(),
            ))),
        }
    }

    pub fn live_headroom(
        &self,
        now: time::OffsetDateTime,
    ) -> Result<crate::queries::ci_workers::LiveWorkerHeadroom, crate::Error> {
        let stored = crate::queries::ci_workers::StoredWorkerHeadroom::from_columns(
            self.id,
            self.headroom_cores_free_millicores,
            self.headroom_memory_available_mib,
            self.headroom_root_disk_free_mib,
            self.headroom_nix_store_disk_free_mib,
            self.headroom_owner_active,
            self.headroom_reported_at,
        )?;
        Ok(crate::queries::ci_workers::LiveWorkerHeadroom::resolve(self.status, stored, now))
    }

    pub fn budget(&self) -> Result<Option<crate::queries::ci_workers::WorkerBudget>, crate::Error> {
        crate::queries::ci_workers::WorkerBudget::from_columns(
            self.id,
            self.budget_cores_millicores,
            self.budget_memory_mib,
            self.budget_max_jobs,
            self.budget_memory_floor_mib,
        )
    }

    pub fn budget_limit(
        &self,
    ) -> Result<Option<crate::queries::ci_workers::WorkerBudgetLimit>, crate::Error> {
        crate::queries::ci_workers::WorkerBudgetLimit::from_columns(
            self.id,
            self.budget_limit_cores_millicores,
            self.budget_limit_memory_mib,
        )
    }

    pub fn nix_daemon_memory(
        &self,
    ) -> Result<Option<crate::queries::ci_workers::NixDaemonMemory>, crate::Error> {
        crate::queries::ci_workers::NixDaemonMemory::from_columns(
            self.id,
            self.nix_daemon_memory_limit_mib,
            self.nix_daemon_memory_room_mib,
        )
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct ActiveWorkerJobRow {
    id: crate::types::JobId,
    public_id: crate::types::Uuidv7,
    run_id: crate::types::RunId,
    worker_id: Option<crate::types::WorkerId>,
    name: crate::types::JobName,
    kind: crate::types::JobKind,
    state: crate::types::JobState,
    started_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveWorkerJob {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
    pub run_id: crate::types::RunId,
    pub worker_id: crate::types::WorkerId,
    pub name: crate::types::JobName,
    pub kind: crate::types::JobKind,
    pub state: crate::types::JobState,
    pub started_at: Option<time::OffsetDateTime>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs)]
struct CrashJobRefRow {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::JobName,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs)]
struct CrashRunRefRow {
    pub public_id: crate::types::Uuidv7,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_artifacts)]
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
    assert!(project_ids.len() <= usize::from(PAGE_LIMIT_MAX) * 2);
    let count = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by 2 * PAGE_LIMIT_MAX"));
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
    limit: PageLimit,
) -> Result<crate::Page<crate::queries::runs::RunRow>, crate::Error> {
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
    query.load_page(connection, limit.get()).await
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
        .inner_join(crate::schema::runs::table)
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
        .inner_join(crate::schema::runs::table)
        .select(JobIdentityRow::as_select())
        .load_at_most_one(connection)
        .await
}

type LogChunkOctetLength =
    database_schema::sql_functions::chunk_octet_length<crate::schema::job_log_chunks::data>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks)]
struct LogChunkTailRow {
    byte_offset: crate::types::NonNegativeInteger,
    #[diesel(
        select_expression = database_schema::sql_functions::chunk_octet_length(
            crate::schema::job_log_chunks::data
        )
    )]
    #[diesel(select_expression_type = LogChunkOctetLength)]
    data_len: i32,
}

pub async fn get_job_log_total_bytes(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<u64, crate::Error> {
    let last: Option<LogChunkTailRow> = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .select(LogChunkTailRow::as_select())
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
            let len = u64::try_from(chunk.data_len)
                .unwrap_or_else(|_| unreachable!("octet_length is non-negative"));
            offset.saturating_add(len)
        },
    })
}

fn assert_chunks_monotonic(chunks: &[LogChunkRow]) {
    for pair in chunks.windows(2) {
        assert!(*pair[0].seq < *pair[1].seq);
        assert!(*pair[0].byte_offset < *pair[1].byte_offset);
    }
}

async fn find_first_chunk_seq_at_or_before(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    start_byte: u64,
) -> Result<Option<crate::types::NonNegativeBigint>, crate::Error> {
    let Ok(start_i32) = i32::try_from(start_byte) else {
        return Ok(None);
    };
    let start_offset = crate::types::NonNegativeInteger::try_from(start_i32)
        .unwrap_or_else(|_| unreachable!("u64 narrowed to i32 is non-negative"));
    let seq = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .filter(crate::schema::job_log_chunks::byte_offset.le(start_offset))
        .select(crate::schema::job_log_chunks::seq)
        .order(crate::schema::job_log_chunks::byte_offset.desc())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next();
    Ok(seq)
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
    let Some(first_seq) = find_first_chunk_seq_at_or_before(connection, job_id, start_byte).await?
    else {
        return Ok(Vec::new());
    };
    let end_i32 = i32::try_from(end_byte).unwrap_or(i32::MAX);
    let end_offset = crate::types::NonNegativeInteger::try_from(end_i32)
        .unwrap_or_else(|_| unreachable!("positive end_byte fits in NonNegativeInteger"));
    let chunks = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .filter(crate::schema::job_log_chunks::seq.ge(first_seq))
        .filter(crate::schema::job_log_chunks::byte_offset.lt(end_offset))
        .select(LogChunkRow::as_select())
        .order(crate::schema::job_log_chunks::seq.asc())
        .load_up_to(connection, LOG_CHUNKS_SCAN_MAX_NZ)
        .await?;
    assert_chunks_monotonic(&chunks);
    Ok(chunks)
}

fn coalesce_job_log_ranges(
    ranges: &[JobLogRange],
) -> std::collections::BTreeMap<
    crate::types::JobId,
    Vec<(crate::types::NonNegativeInteger, crate::types::NonNegativeInteger)>,
> {
    let chunk_max_minus_one = i32::try_from(crate::types::ci::JOB_LOG_CHUNK_BYTES_MAX - 1)
        .unwrap_or_else(|_| unreachable!("JOB_LOG_CHUNK_BYTES_MAX fits in i32"));
    let mut by_job: std::collections::BTreeMap<
        crate::types::JobId,
        Vec<(crate::types::NonNegativeInteger, crate::types::NonNegativeInteger)>,
    > = std::collections::BTreeMap::new();
    for range in ranges {
        let lower_bound = (*range.start_byte - chunk_max_minus_one).max(0);
        let min_offset = crate::types::NonNegativeInteger::try_from(lower_bound)
            .unwrap_or_else(|_| unreachable!("the lower bound is clamped to zero"));
        by_job.entry(range.job_id).or_default().push((min_offset, range.end_byte));
    }
    for intervals in by_job.values_mut() {
        intervals.sort_unstable_by_key(|&(start, end)| (*start, *end));
        let mut merged: Vec<(crate::types::NonNegativeInteger, crate::types::NonNegativeInteger)> =
            Vec::with_capacity(intervals.len());
        for (start, end) in intervals.drain(..) {
            match merged.last_mut() {
                Some((_, last_end)) if *start <= **last_end => {
                    if *end > **last_end {
                        *last_end = end;
                    }
                },
                Some(_) | None => merged.push((start, end)),
            }
        }
        *intervals = merged;
    }
    by_job
}

pub async fn read_job_log_chunks_for_ranges(
    connection: &mut crate::ReadConnection<'_>,
    ranges: &[JobLogRange],
) -> Result<std::collections::BTreeMap<crate::types::JobId, Vec<LogChunkRow>>, crate::Error> {
    assert!(ranges.len() <= LOG_RANGES_MAX);
    let coalesced = coalesce_job_log_ranges(ranges);
    if coalesced.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let mut query = crate::schema::job_log_chunks::table
        .select(JobLogChunkRow::as_select())
        .order((
            crate::schema::job_log_chunks::job_id.asc(),
            crate::schema::job_log_chunks::seq.asc(),
        ))
        .into_boxed();
    let mut first = true;
    for (job_id, intervals) in coalesced {
        for (min_offset, end_offset) in intervals {
            let condition = crate::schema::job_log_chunks::job_id
                .eq(job_id)
                .and(crate::schema::job_log_chunks::byte_offset.ge(min_offset))
                .and(crate::schema::job_log_chunks::byte_offset.lt(end_offset));
            query = if first {
                first = false;
                query.filter(condition)
            } else {
                query.or_filter(condition)
            };
        }
    }
    let rows = query.load_up_to(connection, LOG_CHUNKS_BATCH_SCAN_MAX_NZ).await?;
    if rows.len() < usize::from(LOG_CHUNKS_BATCH_SCAN_MAX) {
        let mut by_job: std::collections::BTreeMap<crate::types::JobId, Vec<LogChunkRow>> =
            std::collections::BTreeMap::new();
        for row in rows {
            by_job.entry(row.job_id).or_default().push(row.chunk);
        }
        for chunks in by_job.values() {
            assert_chunks_monotonic(chunks);
        }
        return Ok(by_job);
    }
    drop(rows);
    let mut deduped: std::collections::BTreeMap<
        crate::types::JobId,
        std::collections::BTreeMap<crate::types::NonNegativeBigint, LogChunkRow>,
    > = std::collections::BTreeMap::new();
    for range in ranges {
        let bytes = range.bytes();
        let chunks =
            read_job_log_chunks_for_range(connection, range.job_id, bytes.start, bytes.end).await?;
        let job_chunks = deduped.entry(range.job_id).or_default();
        for chunk in chunks {
            job_chunks.insert(chunk.seq, chunk);
        }
    }
    let mut by_job: std::collections::BTreeMap<crate::types::JobId, Vec<LogChunkRow>> =
        std::collections::BTreeMap::new();
    for (job_id, chunks) in deduped {
        let ordered: Vec<LogChunkRow> = chunks.into_values().collect();
        assert_chunks_monotonic(&ordered);
        by_job.insert(job_id, ordered);
    }
    Ok(by_job)
}

pub async fn read_job_log_chunks_for_tail(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    start_byte: u64,
) -> Result<Vec<LogChunkRow>, crate::Error> {
    let Some(first_seq) = find_first_chunk_seq_at_or_before(connection, job_id, start_byte).await?
    else {
        return Ok(Vec::new());
    };
    let mut chunks = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .filter(crate::schema::job_log_chunks::seq.ge(first_seq))
        .select(LogChunkRow::as_select())
        .order(crate::schema::job_log_chunks::seq.desc())
        .load_up_to(connection, LOG_CHUNKS_SCAN_MAX_NZ)
        .await?;
    chunks.reverse();
    assert_chunks_monotonic(&chunks);
    Ok(chunks)
}

pub async fn list_workers_page(
    connection: &mut crate::ReadConnection<'_>,
    visibility: WorkerVisibility,
    after_id: Option<crate::types::WorkerId>,
    limit: PageLimit,
) -> Result<crate::Page<WorkerSummaryRow>, crate::Error> {
    let mut query = crate::schema::workers::table
        .select(WorkerSummaryRow::as_select())
        .order(crate::schema::workers::id.asc())
        .into_boxed();
    match visibility {
        WorkerVisibility::OnlineOnly => {
            query =
                query.filter(crate::schema::workers::status.eq(crate::types::WorkerStatus::Online));
        },
        WorkerVisibility::NonRevoked => {
            query = query
                .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked));
        },
        WorkerVisibility::All => {},
    }
    if let Some(cursor) = after_id {
        query = query.filter(crate::schema::workers::id.gt(cursor));
    }
    query.load_page(connection, limit.get()).await
}

pub async fn list_active_jobs_for_workers(
    connection: &mut crate::ReadConnection<'_>,
    worker_ids: &[crate::types::WorkerId],
) -> Result<Vec<ActiveWorkerJob>, crate::Error> {
    if worker_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(worker_ids.len() <= usize::from(PAGE_LIMIT_MAX));
    let active_states = [
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    let rows = crate::schema::jobs::table
        .filter(
            crate::schema::jobs::worker_id
                .eq_any(worker_ids.iter().copied().map(Some).collect::<Vec<_>>())
                .and(crate::schema::jobs::state.eq_any(active_states)),
        )
        .select(ActiveWorkerJobRow::as_select())
        .order((crate::schema::jobs::worker_id.asc(), crate::schema::jobs::id.asc()))
        .load_up_to(connection, ACTIVE_JOBS_PER_PAGE_MAX_NZ)
        .await?;
    assert!(rows.len() <= usize::from(ACTIVE_JOBS_PER_PAGE_MAX));
    rows.into_iter()
        .map(|row| {
            let Some(worker_id) = row.worker_id else {
                return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!("active job {} has null worker_id", *row.id).into(),
                )));
            };
            Ok(ActiveWorkerJob {
                id: row.id,
                public_id: row.public_id,
                run_id: row.run_id,
                worker_id,
                name: row.name,
                kind: row.kind,
                state: row.state,
                started_at: row.started_at,
            })
        })
        .collect()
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
    limit: PageLimit,
) -> Result<(Vec<UnacknowledgedCrashRow>, Option<crate::types::JobArtifactId>), crate::Error> {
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
    let page = query.load_page(connection, limit.get()).await?;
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

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::targets)]
pub struct TargetNameRow {
    pub id: crate::types::TargetId,
    pub name: crate::types::TargetName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::targets)]
struct JoinedTargetRow {
    #[diesel(embed)]
    target: crate::queries::projects::TargetRow,
    #[diesel(embed)]
    project: ProjectRefRow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetWithProjectRow {
    pub target: crate::queries::projects::TargetRow,
    pub project_public_id: crate::types::Uuidv7,
    pub project_slug: crate::types::ProjectSlug,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs)]
struct BatchJobRunRefRow {
    pub public_id: crate::types::Uuidv7,
    pub head_sha: crate::types::Commit,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct JoinedBatchJobRow {
    #[diesel(embed)]
    job: crate::queries::runs::JobRow,
    #[diesel(embed)]
    run: BatchJobRunRefRow,
    #[diesel(embed)]
    project: ProjectRefRow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchJobWithRunRow {
    pub job: crate::queries::runs::JobRow,
    pub run_public_id: crate::types::Uuidv7,
    pub head_sha: crate::types::Commit,
    pub project_public_id: crate::types::Uuidv7,
    pub project_slug: crate::types::ProjectSlug,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
struct InsightProjectRefRow {
    pub public_id: crate::types::Uuidv7,
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::insights)]
struct InsightFieldsRow {
    pub id: crate::types::InsightId,
    pub public_id: crate::types::Uuidv7,
    pub metric: crate::types::insights::InsightMetric,
    pub scope_kind: crate::types::insights::InsightScopeKind,
    pub scope_value: Option<crate::types::NonEmptyText>,
    pub title: crate::types::insights::InsightTitle,
    pub action: crate::types::insights::InsightAction,
    pub state: crate::types::insights::InsightState,
    pub baseline_value: f64,
    pub baseline_window_start: time::OffsetDateTime,
    pub baseline_window_end: time::OffsetDateTime,
    pub baseline_sample_count: crate::types::NonNegativeInteger,
    pub result_value: Option<f64>,
    pub result_window_start: Option<time::OffsetDateTime>,
    pub result_window_end: Option<time::OffsetDateTime>,
    pub result_sample_count: Option<crate::types::NonNegativeInteger>,
    pub threshold_ratio: f64,
    pub reflect_window_days: crate::types::PositiveSmallint,
    pub reflect_min_runs: crate::types::PositiveInteger,
    pub github_issue_number: Option<crate::types::PositiveInteger>,
    pub tracking_started_at: Option<time::OffsetDateTime>,
    pub evaluated_at: Option<time::OffsetDateTime>,
    pub resolved_at: Option<time::OffsetDateTime>,
    pub resolved_reason: Option<crate::types::NonEmptyText>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::insights)]
struct JoinedInsightRow {
    #[diesel(embed)]
    insight: InsightFieldsRow,
    #[diesel(embed)]
    project: InsightProjectRefRow,
}

#[derive(Debug, Clone, PartialEq)]
pub struct McpInsightRow {
    pub id: crate::types::InsightId,
    pub public_id: crate::types::Uuidv7,
    pub project_public_id: crate::types::Uuidv7,
    pub project_slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub metric: crate::types::insights::InsightMetric,
    pub scope_kind: crate::types::insights::InsightScopeKind,
    pub scope_value: Option<crate::types::NonEmptyText>,
    pub title: crate::types::insights::InsightTitle,
    pub action: crate::types::insights::InsightAction,
    pub state: crate::types::insights::InsightState,
    pub baseline_value: f64,
    pub baseline_window_start: time::OffsetDateTime,
    pub baseline_window_end: time::OffsetDateTime,
    pub baseline_sample_count: crate::types::NonNegativeInteger,
    pub result_value: Option<f64>,
    pub result_window_start: Option<time::OffsetDateTime>,
    pub result_window_end: Option<time::OffsetDateTime>,
    pub result_sample_count: Option<crate::types::NonNegativeInteger>,
    pub threshold_ratio: f64,
    pub reflect_window_days: crate::types::PositiveSmallint,
    pub reflect_min_runs: crate::types::PositiveInteger,
    pub github_issue_number: Option<crate::types::PositiveInteger>,
    pub tracking_started_at: Option<time::OffsetDateTime>,
    pub evaluated_at: Option<time::OffsetDateTime>,
    pub resolved_at: Option<time::OffsetDateTime>,
    pub resolved_reason: Option<crate::types::NonEmptyText>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

pub async fn list_schedules_filtered(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    capacity_unit: Option<&crate::types::CapacityUnitId>,
    include_disabled: bool,
    limit: PageLimit,
) -> Result<crate::Page<crate::queries::schedules::ScheduleRow>, crate::Error> {
    let mut query = crate::schema::schedules::table
        .select(crate::queries::schedules::ScheduleRow::as_select())
        .order(crate::schema::schedules::id.asc())
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::schedules::project_id.eq(pid));
    }
    if let Some(unit) = capacity_unit {
        query = query.filter(crate::schema::schedules::capacity_unit.eq(unit));
    }
    if !include_disabled {
        query = query.filter(crate::schema::schedules::enabled.eq(true));
    }
    query.load_page(connection, limit.get()).await
}

pub async fn list_upcoming_slots_filtered(
    connection: &mut crate::ReadConnection<'_>,
    range_start: time::OffsetDateTime,
    range_end: time::OffsetDateTime,
    project_id: Option<crate::types::ProjectId>,
    capacity_unit: Option<&crate::types::CapacityUnitId>,
    include_cancelled: bool,
    limit: PageLimit,
) -> Result<crate::Page<crate::queries::schedules::SlotRow>, crate::Error> {
    assert!(range_end > range_start);
    let mut query = crate::schema::slots::table
        .filter(
            crate::schema::slots::starts_at
                .lt(range_end)
                .and(crate::schema::slots::ends_at.gt(range_start)),
        )
        .order((
            crate::schema::slots::starts_at.asc(),
            crate::schema::slots::ends_at.asc(),
            crate::schema::slots::capacity_unit.asc(),
            crate::schema::slots::id.asc(),
        ))
        .select(crate::queries::schedules::SlotRow::as_select())
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::slots::project_id.eq(pid));
    }
    if let Some(unit) = capacity_unit {
        query = query.filter(crate::schema::slots::capacity_unit.eq(unit));
    }
    if !include_cancelled {
        query = query.filter(crate::schema::slots::status.ne(crate::types::SlotStatus::Cancelled));
    }
    query.load_page(connection, limit.get()).await
}

pub async fn list_fuzz_targets_filtered(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    include_disabled: bool,
    limit: PageLimit,
) -> Result<Vec<TargetWithProjectRow>, crate::Error> {
    let mut query = crate::schema::targets::table
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::targets::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::targets::kind.eq(crate::types::JobKind::Fuzz))
        .select(JoinedTargetRow::as_select())
        .order((
            crate::schema::projects::slug.asc(),
            crate::schema::targets::name.asc(),
            crate::schema::targets::id.asc(),
        ))
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::targets::project_id.eq(pid));
    }
    if !include_disabled {
        query = query.filter(crate::schema::targets::enabled.eq(true));
    }
    let rows = query.load_up_to(connection, limit.get()).await?;
    Ok(rows
        .into_iter()
        .map(|row| TargetWithProjectRow {
            target: row.target,
            project_public_id: row.project.public_id,
            project_slug: row.project.slug,
        })
        .collect())
}

pub async fn list_target_names_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    target_ids: &[crate::types::TargetId],
) -> Result<Vec<TargetNameRow>, crate::Error> {
    if target_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(target_ids.len() <= usize::from(PAGE_LIMIT_MAX));
    let count = u16::try_from(target_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by PAGE_LIMIT_MAX"));
    crate::schema::targets::table
        .filter(crate::schema::targets::id.eq_any(target_ids))
        .select(TargetNameRow::as_select())
        .load_at_most(connection, count)
        .await
}

pub async fn list_jobs_by_kind_filtered(
    connection: &mut crate::ReadConnection<'_>,
    kind: crate::types::JobKind,
    project_id: Option<crate::types::ProjectId>,
    before_job_id: Option<crate::types::JobId>,
    limit: PageLimit,
) -> Result<(Vec<BatchJobWithRunRow>, Option<crate::types::JobId>), crate::Error> {
    let mut query = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::jobs::kind.eq(kind))
        .select(JoinedBatchJobRow::as_select())
        .order(crate::schema::jobs::id.desc())
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::runs::project_id.eq(pid));
    }
    if let Some(cursor) = before_job_id {
        query = query.filter(crate::schema::jobs::id.lt(cursor));
    }
    let page = query.load_page(connection, limit.get()).await?;
    let next_before_job_id = page.more_after().map(|row| row.job.id);
    let jobs = page
        .into_rows()
        .into_iter()
        .map(|row| BatchJobWithRunRow {
            job: row.job,
            run_public_id: row.run.public_id,
            head_sha: row.run.head_sha,
            project_public_id: row.project.public_id,
            project_slug: row.project.slug,
        })
        .collect();
    Ok((jobs, next_before_job_id))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsightsOf {
    EveryProject,
    ProjectAndFleet(crate::types::ProjectId),
}

pub async fn list_insights_filtered(
    connection: &mut crate::ReadConnection<'_>,
    of: InsightsOf,
    state: Option<crate::types::insights::InsightState>,
    before_id: Option<crate::types::InsightId>,
    limit: PageLimit,
) -> Result<(Vec<McpInsightRow>, Option<crate::types::InsightId>), crate::Error> {
    let mut query = crate::schema::insights::table
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::insights::project_id.eq(crate::schema::projects::id)),
        )
        .select(JoinedInsightRow::as_select())
        .order(crate::schema::insights::id.desc())
        .into_boxed();
    query = match of {
        InsightsOf::EveryProject => query,
        InsightsOf::ProjectAndFleet(project) => {
            let affected = serde_json::json!({"affected_projects": [{"id": *project}]});
            query.filter(
                crate::schema::insights::project_id
                    .eq(project)
                    .or(crate::schema::insights::evidence_json.contains(affected)),
            )
        },
    };
    if let Some(filter_state) = state {
        query = query.filter(crate::schema::insights::state.eq(filter_state));
    }
    if let Some(cursor) = before_id {
        query = query.filter(crate::schema::insights::id.lt(cursor));
    }
    let page = query.load_page(connection, limit.get()).await?;
    let next_before_id = page.more_after().map(|row| row.insight.id);
    let insights = page
        .into_rows()
        .into_iter()
        .map(|row| McpInsightRow {
            id: row.insight.id,
            public_id: row.insight.public_id,
            project_public_id: row.project.public_id,
            project_slug: row.project.slug,
            github_owner: row.project.github_owner,
            github_repo: row.project.github_repo,
            metric: row.insight.metric,
            scope_kind: row.insight.scope_kind,
            scope_value: row.insight.scope_value,
            title: row.insight.title,
            action: row.insight.action,
            state: row.insight.state,
            baseline_value: row.insight.baseline_value,
            baseline_window_start: row.insight.baseline_window_start,
            baseline_window_end: row.insight.baseline_window_end,
            baseline_sample_count: row.insight.baseline_sample_count,
            result_value: row.insight.result_value,
            result_window_start: row.insight.result_window_start,
            result_window_end: row.insight.result_window_end,
            result_sample_count: row.insight.result_sample_count,
            threshold_ratio: row.insight.threshold_ratio,
            reflect_window_days: row.insight.reflect_window_days,
            reflect_min_runs: row.insight.reflect_min_runs,
            github_issue_number: row.insight.github_issue_number,
            tracking_started_at: row.insight.tracking_started_at,
            evaluated_at: row.insight.evaluated_at,
            resolved_at: row.insight.resolved_at,
            resolved_reason: row.insight.resolved_reason,
            created_at: row.insight.created_at,
            updated_at: row.insight.updated_at,
        })
        .collect();
    Ok((insights, next_before_id))
}

#[cfg(test)]
mod tests {
    fn range(job_id: i64, start: u64, end: u64) -> Option<super::JobLogRange> {
        super::JobLogRange::try_new(job_id.try_into().unwrap(), start..end)
    }

    #[test]
    fn ranges_must_fit_a_job_log() {
        let limit = u64::try_from(crate::types::ci::JOB_LOG_TOTAL_BYTES_MAX).unwrap();
        assert_eq!(range(1, limit - 1, limit).unwrap().bytes(), limit - 1..limit);
        assert!(range(1, 100, 100).is_none());
        assert!(range(1, 2, 1).is_none());
        assert!(range(1, 0, limit + 1).is_none());
        assert!(range(1, 0, u64::MAX).is_none());
    }

    #[test]
    fn coalesce_job_log_ranges_merges_overlaps_per_job() {
        let job_1 = crate::types::JobId::try_from(1).unwrap();
        let job_2 = crate::types::JobId::try_from(2).unwrap();
        let coalesced = super::coalesce_job_log_ranges(&[
            range(1, 200_000, 201_000).unwrap(),
            range(1, 10, 50).unwrap(),
            range(1, 40, 90).unwrap(),
            range(2, 5, 20).unwrap(),
        ]);
        let job_1_intervals = coalesced.get(&job_1).unwrap();
        assert_eq!(job_1_intervals.len(), 2);
        assert_eq!((*job_1_intervals[0].0, *job_1_intervals[0].1), (0, 90));
        assert_eq!((*job_1_intervals[1].0, *job_1_intervals[1].1), (200_000 - 65_535, 201_000));
        let job_2_intervals = coalesced.get(&job_2).unwrap();
        assert_eq!(job_2_intervals.len(), 1);
        assert_eq!((*job_2_intervals[0].0, *job_2_intervals[0].1), (0, 20));
    }
}
