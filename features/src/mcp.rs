pub const PAGE_LIMIT_DEFAULT: u16 = 25;
pub const PAGE_LIMIT_MAX: u16 = database::queries::mcp_read::PAGE_LIMIT_MAX;
pub const JOB_LOG_BYTES_MAX: usize = 65_536;
pub const JOB_LOG_BYTES_DEFAULT: usize = 65_536;

const _: () = assert!(PAGE_LIMIT_DEFAULT >= 1 && PAGE_LIMIT_DEFAULT <= PAGE_LIMIT_MAX);
const _: () = assert!(JOB_LOG_BYTES_DEFAULT >= 1 && JOB_LOG_BYTES_DEFAULT <= JOB_LOG_BYTES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectFilter {
    Slug(database::types::ProjectSlug),
    PublicId(database::types::Uuidv7),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunLookup {
    PublicId(database::types::Uuidv7),
    Id(database::types::RunId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobLookup {
    PublicId(database::types::Uuidv7),
    Id(database::types::JobId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobLogRequest {
    Tail { max_bytes: usize },
    Range { start_byte: u64, max_bytes: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobLogWindow {
    pub start_byte: u64,
    pub end_byte: u64,
    pub requested_bytes: usize,
    pub clamped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLogPage {
    pub content: String,
    pub start_byte: u64,
    pub end_byte: u64,
    pub total_bytes: u64,
    pub returned_bytes: usize,
    pub truncated: bool,
    pub has_more_before: bool,
    pub has_more_after: bool,
    pub next_offset: Option<u64>,
    pub prev_start_byte: Option<u64>,
    pub prev_max_bytes: Option<usize>,
    pub paging_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub run: database::queries::runs::RunRow,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListRunsOutcome {
    Listed { runs: Vec<RunSummary>, next_before_id: Option<database::types::RunId> },
    ProjectNotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobWithWorker {
    pub job: database::queries::runs::JobRow,
    pub worker_name: Option<database::types::WorkerName>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetRunOutcome {
    Found {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        run: Box<database::queries::runs::RunRow>,
        jobs: Vec<JobWithWorker>,
        artifacts: Vec<database::queries::runs::JobArtifactRow>,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobLogOutcome {
    Found {
        job_id: database::types::JobId,
        job_public_id: database::types::Uuidv7,
        page: JobLogPage,
    },
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerActiveJob {
    pub job: database::queries::mcp_read::ActiveWorkerJobRow,
    pub run_public_id: database::types::Uuidv7,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerWithJobs {
    pub worker: database::queries::mcp_read::WorkerSummaryRow,
    pub current_jobs: Vec<WorkerActiveJob>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListWorkersPage {
    pub workers: Vec<WorkerWithJobs>,
    pub next_after_id: Option<database::types::WorkerId>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListCrashesOutcome {
    Listed {
        crashes: Vec<database::queries::mcp_read::UnacknowledgedCrashRow>,
        next_before_id: Option<database::types::JobArtifactId>,
    },
    ProjectNotFound,
}

#[must_use]
pub fn plan_job_log_window(total_bytes: u64, request: JobLogRequest) -> JobLogWindow {
    match request {
        JobLogRequest::Tail { max_bytes } => {
            let clamped = max_bytes > JOB_LOG_BYTES_MAX;
            let requested_bytes = max_bytes.clamp(1, JOB_LOG_BYTES_MAX);
            let span = u64::try_from(requested_bytes)
                .unwrap_or_else(|_| unreachable!("JOB_LOG_BYTES_MAX fits in u64"));
            let start_byte = total_bytes.saturating_sub(span);
            JobLogWindow { start_byte, end_byte: total_bytes, requested_bytes, clamped }
        },
        JobLogRequest::Range { start_byte, max_bytes } => {
            let clamped = max_bytes > JOB_LOG_BYTES_MAX;
            let requested_bytes = max_bytes.clamp(1, JOB_LOG_BYTES_MAX);
            let span = u64::try_from(requested_bytes)
                .unwrap_or_else(|_| unreachable!("JOB_LOG_BYTES_MAX fits in u64"));
            let clamped_start = start_byte.min(total_bytes);
            let end_byte = clamped_start.saturating_add(span).min(total_bytes);
            JobLogWindow { start_byte: clamped_start, end_byte, requested_bytes, clamped }
        },
    }
}

#[must_use]
pub fn slice_log_chunks(
    chunks: &[database::queries::mcp_read::LogChunkRow],
    start_byte: u64,
    end_byte: u64,
) -> Vec<u8> {
    if start_byte >= end_byte {
        return Vec::new();
    }
    let desired = usize::try_from(end_byte.saturating_sub(start_byte))
        .unwrap_or(JOB_LOG_BYTES_MAX)
        .min(JOB_LOG_BYTES_MAX);
    let mut output = Vec::with_capacity(desired);
    let mut cursor = start_byte;
    for chunk in chunks {
        if output.len() >= desired {
            break;
        }
        let chunk_start = u64::try_from(*chunk.byte_offset)
            .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u64"));
        let bytes = chunk.data.as_bytes();
        let chunk_len =
            u64::try_from(bytes.len()).unwrap_or_else(|_| unreachable!("chunk length fits in u64"));
        let chunk_end = chunk_start.saturating_add(chunk_len);
        if chunk_end <= cursor {
            continue;
        }
        if chunk_start >= end_byte {
            break;
        }
        let local_start = usize::try_from(cursor.saturating_sub(chunk_start))
            .unwrap_or_else(|_| unreachable!("slice offset within chunk fits in usize"));
        let remaining = desired.saturating_sub(output.len());
        let local_end = bytes.len().min(local_start.saturating_add(remaining));
        if local_start < local_end {
            output.extend_from_slice(&bytes[local_start..local_end]);
            let added = u64::try_from(local_end.saturating_sub(local_start))
                .unwrap_or_else(|_| unreachable!("chunk slice length fits in u64"));
            cursor = cursor.saturating_add(added);
        }
    }
    assert!(output.len() <= JOB_LOG_BYTES_MAX);
    output
}

fn trim_trailing_incomplete_utf8(bytes: &[u8]) -> &[u8] {
    let check_len = bytes.len().min(3);
    let tail_start = bytes.len() - check_len;
    for split in (tail_start..bytes.len()).rev() {
        let lead = bytes[split];
        if lead < 0x80 {
            return bytes;
        }
        if (lead & 0b1100_0000) != 0b1000_0000 {
            let expected = if (lead & 0b1110_0000) == 0b1100_0000 {
                2
            } else if (lead & 0b1111_0000) == 0b1110_0000 {
                3
            } else if (lead & 0b1111_1000) == 0b1111_0000 {
                4
            } else {
                return bytes;
            };
            let available = bytes.len() - split;
            if available < expected {
                return &bytes[..split];
            }
            return bytes;
        }
    }
    bytes
}

fn decode_bounded_utf8(raw_slice: &[u8], at_eof: bool, max_output_bytes: usize) -> (String, usize) {
    let cap = max_output_bytes.min(JOB_LOG_BYTES_MAX);
    let mut slice = &raw_slice[..raw_slice.len().min(cap)];
    if !at_eof {
        let trimmed = trim_trailing_incomplete_utf8(slice);
        if !trimmed.is_empty() {
            slice = trimmed;
        }
    }
    let mut rendered = String::from_utf8_lossy(slice).into_owned();
    let mut consumed = slice.len();
    while rendered.len() > JOB_LOG_BYTES_MAX && consumed > 1 {
        let shrink = (rendered.len() - JOB_LOG_BYTES_MAX).div_ceil(3).max(1);
        consumed = consumed.saturating_sub(shrink).max(1);
        rendered = String::from_utf8_lossy(&raw_slice[..consumed]).into_owned();
    }
    assert!(rendered.len() <= JOB_LOG_BYTES_MAX);
    (rendered, consumed)
}

#[must_use]
pub fn build_job_log_page(total_bytes: u64, window: JobLogWindow, raw_slice: &[u8]) -> JobLogPage {
    let raw_end = window.start_byte.saturating_add(
        u64::try_from(raw_slice.len()).unwrap_or_else(|_| unreachable!("slice length fits in u64")),
    );
    let at_eof = raw_end >= total_bytes;
    let (content, consumed) = decode_bounded_utf8(raw_slice, at_eof, window.requested_bytes);
    let end_byte = window.start_byte.saturating_add(
        u64::try_from(consumed).unwrap_or_else(|_| unreachable!("consumed length fits in u64")),
    );
    let returned_bytes = content.len();
    let has_more_before = window.start_byte > 0;
    let has_more_after = end_byte < total_bytes;
    let truncated = has_more_before || has_more_after || window.clamped;
    let next_offset = has_more_after.then_some(end_byte);
    let (prev_start_byte, prev_max_bytes) = if has_more_before {
        let max_u64 = u64::try_from(JOB_LOG_BYTES_MAX)
            .unwrap_or_else(|_| unreachable!("JOB_LOG_BYTES_MAX fits in u64"));
        let prev_start = window.start_byte.saturating_sub(max_u64);
        let prev_len = usize::try_from(window.start_byte.saturating_sub(prev_start))
            .unwrap_or(JOB_LOG_BYTES_MAX);
        (Some(prev_start), Some(prev_len))
    } else {
        (None, None)
    };
    let paging_hint = format_paging_hint(
        window.start_byte,
        end_byte,
        total_bytes,
        prev_start_byte,
        prev_max_bytes,
        next_offset,
    );
    JobLogPage {
        content,
        start_byte: window.start_byte,
        end_byte,
        total_bytes,
        returned_bytes,
        truncated,
        has_more_before,
        has_more_after,
        next_offset,
        prev_start_byte,
        prev_max_bytes,
        paging_hint,
    }
}

fn format_paging_hint(
    start_byte: u64,
    end_byte: u64,
    total_bytes: u64,
    prev_start_byte: Option<u64>,
    prev_max_bytes: Option<usize>,
    next_offset: Option<u64>,
) -> String {
    if total_bytes == 0 {
        return "Job has no log output yet (0 bytes).".to_owned();
    }
    if start_byte == 0 && end_byte >= total_bytes {
        return format!("Complete log returned ({total_bytes} bytes).");
    }
    let mut parts = Vec::with_capacity(3);
    parts.push(format!(
        "Showing bytes {start_byte}..{end_byte} of {total_bytes} \
         (capped at {JOB_LOG_BYTES_MAX} bytes per call)."
    ));
    if let (Some(prev_start), Some(prev_max)) = (prev_start_byte, prev_max_bytes) {
        parts.push(format!(
            "To read earlier bytes, call job_log with start_byte={prev_start} \
             and max_bytes={prev_max}."
        ));
    }
    if let Some(next) = next_offset {
        parts.push(format!(
            "To read the next page, call job_log with start_byte={next} \
             and max_bytes={JOB_LOG_BYTES_MAX}."
        ));
    }
    parts.join(" ")
}

async fn resolve_project_filter(
    connection: &mut database::ReadConnection<'_>,
    filter: &ProjectFilter,
) -> Result<Option<database::queries::projects::ProjectRow>, database::Error> {
    match filter {
        ProjectFilter::Slug(slug) => {
            database::queries::projects::get_by_slug(connection, slug).await
        },
        ProjectFilter::PublicId(public_id) => {
            database::queries::projects::get_by_public_id(connection, *public_id).await
        },
    }
}

pub async fn list_projects(
    pool: &database::Pool,
    include_disabled: bool,
    after: Option<i64>,
    limit: std::num::NonZeroU16,
) -> Result<crate::projects::ListProjectsPage, database::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(PAGE_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    crate::projects::list(pool, include_disabled, after, capped).await
}

pub async fn list_runs(
    pool: &database::Pool,
    project: Option<ProjectFilter>,
    ref_name: Option<database::types::GitRefName>,
    state: Option<database::types::RunState>,
    before_id: Option<database::types::RunId>,
    limit: std::num::NonZeroU16,
) -> Result<ListRunsOutcome, database::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(PAGE_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    pool.read(async move |connection| {
        let resolved_project = match &project {
            None => None,
            Some(filter) => {
                let Some(found) = resolve_project_filter(connection, filter).await? else {
                    return Ok(ListRunsOutcome::ProjectNotFound);
                };
                Some(found)
            },
        };
        let page = database::queries::mcp_read::list_runs_filtered(
            connection,
            resolved_project.as_ref().map(|row| row.id),
            ref_name.as_ref(),
            state,
            before_id,
            capped,
        )
        .await?;
        let next_before_id = page.more_after().map(|run| run.id);
        let rows = page.into_rows();
        let project_refs: std::collections::BTreeMap<
            database::types::ProjectId,
            (database::types::Uuidv7, database::types::ProjectSlug),
        > = if let Some(found) = resolved_project {
            std::collections::BTreeMap::from([(found.id, (found.public_id, found.slug))])
        } else {
            let unique_ids: Vec<database::types::ProjectId> = rows
                .iter()
                .map(|run| run.project_id)
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            database::queries::mcp_read::get_project_refs_by_ids(connection, &unique_ids)
                .await?
                .into_iter()
                .map(|row| (row.id, (row.public_id, row.slug)))
                .collect()
        };
        let mut runs = Vec::with_capacity(rows.len());
        for run in rows {
            let Some((project_public_id, project_slug)) = project_refs.get(&run.project_id) else {
                unreachable!("runs.project_id references an existing project");
            };
            runs.push(RunSummary {
                project_public_id: *project_public_id,
                project_slug: project_slug.clone(),
                run,
            });
        }
        Ok(ListRunsOutcome::Listed { runs, next_before_id })
    })
    .await
}

pub async fn get_run(
    pool: &database::Pool,
    lookup: RunLookup,
) -> Result<GetRunOutcome, database::Error> {
    pool.read(async move |connection| {
        let run = match lookup {
            RunLookup::PublicId(public_id) => {
                database::queries::runs::get_run_by_public_id(connection, public_id).await?
            },
            RunLookup::Id(run_id) => {
                database::queries::mcp_read::get_run_by_id(connection, run_id).await?
            },
        };
        let Some(run) = run else {
            return Ok(GetRunOutcome::NotFound);
        };
        let project =
            database::queries::mcp_read::get_project_ref_by_id(connection, run.project_id).await?;
        let job_rows = database::queries::runs::list_jobs_for_run(connection, run.id).await?;
        let worker_ids: Vec<database::types::WorkerId> = job_rows
            .iter()
            .filter_map(|job| job.worker_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let worker_names: std::collections::BTreeMap<
            database::types::WorkerId,
            database::types::WorkerName,
        > = database::queries::mcp_read::get_worker_names_by_ids(connection, &worker_ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row.name))
            .collect();
        let jobs = job_rows
            .into_iter()
            .map(|job| {
                let worker_name =
                    job.worker_id.and_then(|worker_id| worker_names.get(&worker_id).cloned());
                JobWithWorker { job, worker_name }
            })
            .collect();
        let artifacts =
            database::queries::runs::list_artifacts_for_run(connection, run.id, None, false)
                .await?;
        Ok(GetRunOutcome::Found {
            project_public_id: project.public_id,
            project_slug: project.slug,
            run: Box::new(run),
            jobs,
            artifacts,
        })
    })
    .await
}

pub async fn job_log(
    pool: &database::Pool,
    lookup: JobLookup,
    request: JobLogRequest,
) -> Result<JobLogOutcome, database::Error> {
    pool.read(async move |connection| {
        let identity = match lookup {
            JobLookup::PublicId(public_id) => {
                database::queries::mcp_read::get_job_identity_by_public_id(connection, public_id)
                    .await?
            },
            JobLookup::Id(job_id) => {
                database::queries::mcp_read::get_job_identity_by_id(connection, job_id).await?
            },
        };
        let Some(identity) = identity else {
            return Ok(JobLogOutcome::NotFound);
        };
        let total_bytes =
            database::queries::mcp_read::get_job_log_total_bytes(connection, identity.id).await?;
        let window = plan_job_log_window(total_bytes, request);
        let chunks = if window.start_byte < window.end_byte {
            database::queries::mcp_read::read_job_log_chunks_for_range(
                connection,
                identity.id,
                window.start_byte,
                window.end_byte,
            )
            .await?
        } else {
            Vec::new()
        };
        let raw_slice = slice_log_chunks(&chunks, window.start_byte, window.end_byte);
        let page = build_job_log_page(total_bytes, window, &raw_slice);
        Ok(JobLogOutcome::Found { job_id: identity.id, job_public_id: identity.public_id, page })
    })
    .await
}

pub async fn list_workers(
    pool: &database::Pool,
    online_only: bool,
    include_revoked: bool,
    after_id: Option<database::types::WorkerId>,
    limit: std::num::NonZeroU16,
) -> Result<ListWorkersPage, database::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(PAGE_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    pool.read(async move |connection| {
        let page = database::queries::mcp_read::list_workers_page(
            connection,
            online_only,
            include_revoked,
            after_id,
            capped,
        )
        .await?;
        let next_after_id = page.more_after().map(|worker| worker.id);
        let worker_rows = page.into_rows();
        let worker_ids: Vec<database::types::WorkerId> =
            worker_rows.iter().map(|worker| worker.id).collect();
        let active_jobs =
            database::queries::mcp_read::list_active_jobs_for_workers(connection, &worker_ids)
                .await?;
        let run_ids: Vec<database::types::RunId> = active_jobs
            .iter()
            .map(|job| job.run_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let run_public_ids: std::collections::BTreeMap<
            database::types::RunId,
            database::types::Uuidv7,
        > = database::queries::mcp_read::get_run_public_ids_by_ids(connection, &run_ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row.public_id))
            .collect();
        let mut jobs_by_worker: std::collections::BTreeMap<
            database::types::WorkerId,
            Vec<WorkerActiveJob>,
        > = std::collections::BTreeMap::new();
        for job in active_jobs {
            if let (Some(worker_id), Some(&run_public_id)) =
                (job.worker_id, run_public_ids.get(&job.run_id))
            {
                jobs_by_worker
                    .entry(worker_id)
                    .or_default()
                    .push(WorkerActiveJob { job, run_public_id });
            }
        }
        let workers = worker_rows
            .into_iter()
            .map(|worker| {
                let current_jobs = jobs_by_worker.remove(&worker.id).unwrap_or_default();
                WorkerWithJobs { worker, current_jobs }
            })
            .collect();
        Ok(ListWorkersPage { workers, next_after_id })
    })
    .await
}

pub async fn list_crashes(
    pool: &database::Pool,
    project: Option<ProjectFilter>,
    before_id: Option<database::types::JobArtifactId>,
    limit: std::num::NonZeroU16,
) -> Result<ListCrashesOutcome, database::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(PAGE_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    pool.read(async move |connection| {
        let project_id = match &project {
            None => None,
            Some(filter) => {
                let Some(found) = resolve_project_filter(connection, filter).await? else {
                    return Ok(ListCrashesOutcome::ProjectNotFound);
                };
                Some(found.id)
            },
        };
        let (crashes, next_before_id) = database::queries::mcp_read::list_unacknowledged_crashes(
            connection, project_id, before_id, capped,
        )
        .await?;
        Ok(ListCrashesOutcome::Listed { crashes, next_before_id })
    })
    .await
}

#[cfg(test)]
mod tests {
    #[test]
    fn fifty_megabyte_log_caps_at_64_kib_and_explains_how_to_page() {
        let fifty_mb: u64 = 50 * 1024 * 1024;
        let tail_window = crate::mcp::plan_job_log_window(
            fifty_mb,
            crate::mcp::JobLogRequest::Tail { max_bytes: 50 * 1024 * 1024 },
        );
        assert!(tail_window.clamped);
        assert_eq!(tail_window.end_byte, fifty_mb);
        assert_eq!(
            tail_window.end_byte - tail_window.start_byte,
            u64::try_from(crate::mcp::JOB_LOG_BYTES_MAX).unwrap()
        );
        let tail_bytes = vec![b'z'; crate::mcp::JOB_LOG_BYTES_MAX];
        let tail_page = crate::mcp::build_job_log_page(fifty_mb, tail_window, &tail_bytes);
        assert!(tail_page.returned_bytes <= crate::mcp::JOB_LOG_BYTES_MAX);
        assert_eq!(tail_page.content.len(), crate::mcp::JOB_LOG_BYTES_MAX);
        assert!(tail_page.truncated);
        assert!(tail_page.has_more_before);
        assert!(!tail_page.has_more_after);
        assert_eq!(tail_page.next_offset, None);
        assert_eq!(
            tail_page.prev_start_byte,
            Some(fifty_mb - 2 * u64::try_from(crate::mcp::JOB_LOG_BYTES_MAX).unwrap())
        );
        assert!(tail_page.paging_hint.contains("start_byte="), "{}", tail_page.paging_hint);
        assert!(tail_page.paging_hint.contains("65536"), "{}", tail_page.paging_hint);

        let range_window = crate::mcp::plan_job_log_window(
            fifty_mb,
            crate::mcp::JobLogRequest::Range { start_byte: 0, max_bytes: 50 * 1024 * 1024 },
        );
        assert!(range_window.clamped);
        assert_eq!(range_window.start_byte, 0);
        assert_eq!(range_window.end_byte, u64::try_from(crate::mcp::JOB_LOG_BYTES_MAX).unwrap());
        let range_bytes = vec![b'a'; crate::mcp::JOB_LOG_BYTES_MAX];
        let range_page = crate::mcp::build_job_log_page(fifty_mb, range_window, &range_bytes);
        assert_eq!(range_page.returned_bytes, crate::mcp::JOB_LOG_BYTES_MAX);
        assert!(range_page.truncated);
        assert!(!range_page.has_more_before);
        assert!(range_page.has_more_after);
        assert_eq!(
            range_page.next_offset,
            Some(u64::try_from(crate::mcp::JOB_LOG_BYTES_MAX).unwrap())
        );
        assert!(range_page.paging_hint.contains("start_byte=65536"), "{}", range_page.paging_hint);
    }

    #[test]
    fn split_multibyte_utf8_at_page_boundary_advances_cleanly() {
        let mut data = vec![b'x'; crate::mcp::JOB_LOG_BYTES_MAX - 1];
        data.extend_from_slice("é".as_bytes());
        let total = u64::try_from(data.len()).unwrap();
        let first_window = crate::mcp::plan_job_log_window(
            total,
            crate::mcp::JobLogRequest::Range {
                start_byte: 0,
                max_bytes: crate::mcp::JOB_LOG_BYTES_MAX,
            },
        );
        let first_slice = &data[..crate::mcp::JOB_LOG_BYTES_MAX];
        let first_page = crate::mcp::build_job_log_page(total, first_window, first_slice);
        assert_eq!(first_page.end_byte, u64::try_from(crate::mcp::JOB_LOG_BYTES_MAX - 1).unwrap());
        assert_eq!(first_page.next_offset, Some(first_page.end_byte));
        assert!(!first_page.content.contains('\u{FFFD}'));

        let second_start = usize::try_from(first_page.next_offset.unwrap()).unwrap();
        let second_window = crate::mcp::plan_job_log_window(
            total,
            crate::mcp::JobLogRequest::Range {
                start_byte: first_page.next_offset.unwrap(),
                max_bytes: crate::mcp::JOB_LOG_BYTES_MAX,
            },
        );
        let second_page =
            crate::mcp::build_job_log_page(total, second_window, &data[second_start..]);
        assert_eq!(second_page.content, "é");
        assert!(!second_page.has_more_after);
    }
}
