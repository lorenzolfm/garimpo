mod read;
mod write;
pub use self::read::AgendaSlotSummary;
pub use self::read::FuzzRunSummary;
pub use self::read::ListFuzzTargetsAndRunsOutcome;
pub use self::read::ListInsightsOutcome;
pub use self::read::ListMutationRunsOutcome;
pub use self::read::ListSchedulesOutcome;
pub use self::read::MutationRunSummary;
pub use self::read::SCHEDULE_HORIZON_DAYS_DEFAULT;
pub use self::read::SCHEDULE_HORIZON_DAYS_MAX;
pub use self::read::SURVIVORS_PER_RUN_DEFAULT;
pub use self::read::SURVIVORS_PER_RUN_MAX;
pub use self::read::ScheduleHorizonDays;
pub use self::read::ScheduleSummary;
pub use self::read::SurvivorsPerRun;
pub use self::read::get_project_observability;
pub use self::read::list_fuzz_targets_and_runs;
pub use self::read::list_insights;
pub use self::read::list_mutation_runs;
pub use self::read::list_schedules;
pub use self::write::BookSlotWrite;
pub use self::write::CancelSlotWrite;
pub use self::write::CreateScheduleWrite;
pub use self::write::DeleteProjectProbeWrite;
pub use self::write::RUNS_PER_HOUR_DEFAULT;
pub use self::write::RefResolver;
pub use self::write::RequestedRef;
pub use self::write::SetProjectObservabilityWrite;
pub use self::write::SetScheduleEnabledWrite;
pub use self::write::TriggerSettings;
pub use self::write::UpsertProjectProbeWrite;
pub use self::write::WriteOutcome;
pub use self::write::WriteRequest;
pub use self::write::WriteSettings;
pub use self::write::WriteTool;
pub use self::write::execute_write;

pub use database::queries::mcp_read::PAGE_LIMIT_DEFAULT;
pub use database::queries::mcp_read::PAGE_LIMIT_MAX;
pub use database::queries::mcp_read::PageLimit;
pub use database::queries::mcp_read::WorkerVisibility;

pub const JOB_LOG_BYTES_MAX: usize = 65_536;
const JOB_LOG_MARGIN_BYTES: u64 = 8_192;
pub const JOB_LOG_BYTES_DEFAULT: std::num::NonZeroUsize =
    match std::num::NonZeroUsize::new(JOB_LOG_BYTES_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

const _: () = assert!(JOB_LOG_BYTES_DEFAULT.get() <= JOB_LOG_BYTES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectFilter {
    Id(database::types::ProjectId),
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
    Tail { max_bytes: std::num::NonZeroUsize },
    Range { start_byte: u64, max_bytes: std::num::NonZeroUsize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobLogWindow {
    pub start_byte: u64,
    pub end_byte: u64,
    pub requested_bytes: std::num::NonZeroUsize,
    pub clamped: bool,
    pub tail: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobLogPrevRange {
    pub start_byte: u64,
    pub max_bytes: std::num::NonZeroUsize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTimestamp {
    pub start_byte: u64,
    pub end_byte: u64,
    pub received_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLogPage {
    pub timestamps: Vec<LogTimestamp>,
    pub content: String,
    pub start_byte: u64,
    pub end_byte: u64,
    pub total_bytes: u64,
    pub returned_bytes: usize,
    pub truncated: bool,
    pub has_more_before: bool,
    pub has_more_after: bool,
    pub next_offset: Option<u64>,
    pub prev_range: Option<JobLogPrevRange>,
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
    pub wait_reason: Option<String>,
    pub measured_size: Option<database::queries::job_resources::JobResourceUsage>,
    pub expected_size: database::queries::job_resources::JobExpectedSize,
    pub earlier_attempts: Vec<database::queries::retries::EarlierAttempt>,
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
    pub job: database::queries::mcp_read::ActiveWorkerJob,
    pub run_public_id: database::types::Uuidv7,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerWithJobs {
    pub worker: database::queries::mcp_read::WorkerSummaryRow,
    pub headroom: database::queries::ci_workers::LiveWorkerHeadroom,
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
    let window = match request {
        JobLogRequest::Tail { max_bytes } => {
            let clamped = max_bytes.get() > JOB_LOG_BYTES_MAX;
            let requested_bytes = std::num::NonZeroUsize::new(
                max_bytes.get().min(JOB_LOG_BYTES_MAX),
            )
            .unwrap_or_else(|| unreachable!("min of two positive usize values is positive"));
            let span = u64::try_from(requested_bytes.get())
                .unwrap_or_else(|_| unreachable!("JOB_LOG_BYTES_MAX fits in u64"));
            let start_byte = total_bytes.saturating_sub(span);
            JobLogWindow { start_byte, end_byte: total_bytes, requested_bytes, clamped, tail: true }
        },
        JobLogRequest::Range { start_byte, max_bytes } => {
            let clamped = max_bytes.get() > JOB_LOG_BYTES_MAX;
            let requested_bytes = std::num::NonZeroUsize::new(
                max_bytes.get().min(JOB_LOG_BYTES_MAX),
            )
            .unwrap_or_else(|| unreachable!("min of two positive usize values is positive"));
            let span = u64::try_from(requested_bytes.get())
                .unwrap_or_else(|_| unreachable!("JOB_LOG_BYTES_MAX fits in u64"));
            let clamped_start = start_byte.min(total_bytes);
            let end_byte = clamped_start.saturating_add(span).min(total_bytes);
            JobLogWindow {
                start_byte: clamped_start,
                end_byte,
                requested_bytes,
                clamped,
                tail: false,
            }
        },
    };
    assert!(window.start_byte <= window.end_byte);
    assert!(window.end_byte <= total_bytes);
    assert!(
        window.end_byte - window.start_byte
            <= u64::try_from(JOB_LOG_BYTES_MAX)
                .unwrap_or_else(|_| unreachable!("JOB_LOG_BYTES_MAX fits in u64"))
    );
    window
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
    assert!(output.len() <= desired);
    assert!(output.len() <= JOB_LOG_BYTES_MAX);
    output
}

fn leading_utf8_continuation_bytes(bytes: &[u8]) -> usize {
    let mut skip = 0;
    let max_skip = bytes.len().min(3);
    while skip < max_skip && (bytes[skip] & 0b1100_0000) == 0b1000_0000 {
        skip += 1;
    }
    if skip < bytes.len() { skip } else { 0 }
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
    let replacement_len = '\u{FFFD}'.len_utf8();
    let mut rendered = String::with_capacity(slice.len());
    let mut consumed = 0_usize;
    for chunk in slice.utf8_chunks() {
        let valid = chunk.valid();
        if !valid.is_empty() {
            let remaining = JOB_LOG_BYTES_MAX.saturating_sub(rendered.len());
            if valid.len() <= remaining {
                rendered.push_str(valid);
                consumed += valid.len();
            } else {
                let boundary = valid.floor_char_boundary(remaining);
                rendered.push_str(&valid[..boundary]);
                consumed += boundary;
                break;
            }
        }
        let invalid = chunk.invalid();
        if !invalid.is_empty() {
            if rendered.len() + replacement_len <= JOB_LOG_BYTES_MAX {
                rendered.push('\u{FFFD}');
                consumed += invalid.len();
            } else {
                break;
            }
        }
    }
    assert!(rendered.len() <= JOB_LOG_BYTES_MAX);
    assert!(consumed <= slice.len());
    if !slice.is_empty() {
        assert!(consumed > 0);
    }
    (rendered, consumed)
}

#[must_use]
pub fn build_job_log_page(total_bytes: u64, window: JobLogWindow, raw_slice: &[u8]) -> JobLogPage {
    let leading_skip = if window.tail && window.start_byte > 0 {
        leading_utf8_continuation_bytes(raw_slice)
    } else {
        0
    };
    let effective_start = window.start_byte.saturating_add(
        u64::try_from(leading_skip).unwrap_or_else(|_| unreachable!("skip <= 3 fits in u64")),
    );
    let aligned_slice = &raw_slice[leading_skip..];
    let raw_end = effective_start.saturating_add(
        u64::try_from(aligned_slice.len())
            .unwrap_or_else(|_| unreachable!("slice length fits in u64")),
    );
    let at_eof = raw_end >= total_bytes;
    let (content, consumed) =
        decode_bounded_utf8(aligned_slice, at_eof, window.requested_bytes.get());
    let end_byte = effective_start.saturating_add(
        u64::try_from(consumed).unwrap_or_else(|_| unreachable!("consumed length fits in u64")),
    );
    assert!(end_byte <= total_bytes);
    let returned_bytes = content.len();
    assert!(returned_bytes <= JOB_LOG_BYTES_MAX);
    let has_more_before = effective_start > 0;
    let has_more_after = end_byte < total_bytes;
    let truncated = has_more_before || has_more_after || window.clamped;
    let next_offset = has_more_after.then_some(end_byte);
    let prev_range = if has_more_before {
        let max_u64 = u64::try_from(JOB_LOG_BYTES_MAX)
            .unwrap_or_else(|_| unreachable!("JOB_LOG_BYTES_MAX fits in u64"));
        let prev_start = effective_start.saturating_sub(max_u64);
        let prev_len = usize::try_from(effective_start.saturating_sub(prev_start))
            .unwrap_or(JOB_LOG_BYTES_MAX);
        let max_bytes = std::num::NonZeroUsize::new(prev_len)
            .unwrap_or_else(|| unreachable!("effective_start > 0 guarantees prev_len > 0"));
        Some(JobLogPrevRange { start_byte: prev_start, max_bytes })
    } else {
        None
    };
    let paging_hint =
        format_paging_hint(effective_start, end_byte, total_bytes, prev_range, next_offset);
    JobLogPage {
        timestamps: Vec::new(),
        content,
        start_byte: effective_start,
        end_byte,
        total_bytes,
        returned_bytes,
        truncated,
        has_more_before,
        has_more_after,
        next_offset,
        prev_range,
        paging_hint,
    }
}

fn format_paging_hint(
    start_byte: u64,
    end_byte: u64,
    total_bytes: u64,
    prev_range: Option<JobLogPrevRange>,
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
    if let Some(prev) = prev_range {
        parts.push(format!(
            "To read earlier bytes, call job_log with start_byte={} \
             and max_bytes={}.",
            prev.start_byte,
            prev.max_bytes.get()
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

pub(crate) async fn resolve_project_filter(
    connection: &mut database::ReadConnection<'_>,
    filter: &ProjectFilter,
) -> Result<Option<database::queries::projects::ProjectRow>, database::Error> {
    match filter {
        ProjectFilter::Id(id) => database::queries::projects::get_by_id(connection, *id).await,
        ProjectFilter::Slug(slug) => {
            database::queries::projects::get_by_slug(connection, slug).await
        },
        ProjectFilter::PublicId(public_id) => {
            database::queries::projects::get_by_public_id(connection, *public_id).await
        },
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WithinReachOutcome {
    Within(Option<ProjectFilter>),
    ProjectNotFound,
}

pub async fn within_reach(
    pool: &database::Pool,
    reach: database::types::mcp::McpTokenReach,
    asked: Option<ProjectFilter>,
) -> Result<WithinReachOutcome, database::Error> {
    let own = match reach {
        database::types::mcp::McpTokenReach::EveryProject => {
            return Ok(WithinReachOutcome::Within(asked));
        },
        database::types::mcp::McpTokenReach::OneProject(own) => own,
    };
    let pinned = WithinReachOutcome::Within(Some(ProjectFilter::Id(own)));
    let Some(asked) = asked else {
        return Ok(pinned);
    };
    let found =
        pool.read(async move |connection| resolve_project_filter(connection, &asked).await).await?;
    Ok(if found.is_some_and(|found| found.id == own) {
        pinned
    } else {
        WithinReachOutcome::ProjectNotFound
    })
}

pub async fn list_projects(
    pool: &database::Pool,
    reach: database::types::mcp::McpTokenReach,
    include_disabled: bool,
    after: Option<database::types::ProjectId>,
    limit: database::queries::mcp_read::PageLimit,
) -> Result<crate::projects::ListProjectsPage, database::Error> {
    if let database::types::mcp::McpTokenReach::OneProject(own) = reach {
        return crate::projects::only(pool, own, after).await;
    }
    crate::projects::list(pool, include_disabled, after.map(|id| *id), limit.get()).await
}

pub async fn list_runs(
    pool: &database::Pool,
    project: Option<ProjectFilter>,
    ref_name: Option<database::types::GitRefName>,
    state: Option<database::types::RunState>,
    before_id: Option<database::types::RunId>,
    limit: database::queries::mcp_read::PageLimit,
) -> Result<ListRunsOutcome, database::Error> {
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
            limit,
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
    reach: database::types::mcp::McpTokenReach,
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
        let Some(run) = run.filter(|run| reach.holds(run.project_id)) else {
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
        let wait_targets: Vec<database::queries::ci_runs::JobWaitTarget> = job_rows
            .iter()
            .map(database::queries::runs::JobRow::to_wait_target)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect();
        let mut wait_reasons =
            database::queries::ci_runs::load_job_wait_reasons(connection, &wait_targets).await?;
        let measured_targets: Vec<(database::types::JobId, database::types::NonNegativeSmallint)> =
            job_rows.iter().map(|job| (job.id, job.attempt)).collect();
        let expected_keys: Vec<(database::types::JobName, database::types::WorkerArch)> =
            job_rows.iter().map(|job| (job.name.clone(), job.required_arch)).collect();
        let mut measured_sizes = database::queries::job_resources::load_measured_sizes_for_jobs(
            connection,
            &measured_targets,
        )
        .await?;
        let expected_sizes = database::queries::job_resources::load_expected_sizes(
            connection,
            run.project_id,
            &expected_keys,
        )
        .await?;
        let mut earlier_attempts =
            database::queries::retries::of_runs(connection, &[run.id]).await?;
        let jobs = job_rows
            .into_iter()
            .map(|job| {
                let earlier_attempts = earlier_attempts.remove(&job.id).unwrap_or_default();
                let worker_name =
                    job.worker_id.and_then(|worker_id| worker_names.get(&worker_id).cloned());
                let wait_reason = wait_reasons.remove(&job.id);
                let measured_size = measured_sizes.remove(&job.id);
                let expected_size = expected_sizes
                    .get(&(job.name.clone(), job.required_arch))
                    .copied()
                    .unwrap_or_else(
                        database::queries::job_resources::JobExpectedSize::default_slot,
                    );
                JobWithWorker {
                    job,
                    worker_name,
                    wait_reason,
                    measured_size,
                    expected_size,
                    earlier_attempts,
                }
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

async fn log_around(
    connection: &mut database::ReadConnection<'_>,
    job_id: database::types::JobId,
    total_bytes: u64,
    window: JobLogWindow,
    shown: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), database::Error> {
    let shown_bytes =
        u64::try_from(shown.len()).unwrap_or_else(|_| unreachable!("a page's length fits in u64"));
    let shown_end = window.start_byte + shown_bytes;
    let before = window.start_byte.saturating_sub(JOB_LOG_MARGIN_BYTES)..window.start_byte;
    let after = shown_end..(shown_end + JOB_LOG_MARGIN_BYTES).min(total_bytes);
    let mut around = [Vec::new(), Vec::new()];
    for (margin, range) in around.iter_mut().zip([before, after]) {
        if range.is_empty() {
            continue;
        }
        let chunks = database::queries::mcp_read::read_job_log_chunks_for_range(
            connection,
            job_id,
            range.start,
            range.end,
        )
        .await?;
        *margin = slice_log_chunks(&chunks, range.start, range.end);
    }
    let [before, after] = around;
    Ok((before, after))
}

pub async fn job_log(
    pool: &database::Pool,
    reach: database::types::mcp::McpTokenReach,
    lookup: JobLookup,
    request: JobLogRequest,
    timestamps: bool,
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
        let Some(identity) = identity.filter(|identity| reach.holds(identity.project_id)) else {
            return Ok(JobLogOutcome::NotFound);
        };
        let total_bytes =
            database::queries::mcp_read::get_job_log_total_bytes(connection, identity.id).await?;
        let mut window = plan_job_log_window(total_bytes, request);
        let chunks = if window.start_byte < window.end_byte {
            if window.tail {
                let tail_chunks = database::queries::mcp_read::read_job_log_chunks_for_tail(
                    connection,
                    identity.id,
                    window.start_byte,
                )
                .await?;
                if let Some(first) = tail_chunks.first() {
                    let first_offset = u64::try_from(*first.byte_offset)
                        .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u64"));
                    if first_offset > window.start_byte {
                        window.start_byte = first_offset;
                    }
                }
                tail_chunks
            } else {
                database::queries::mcp_read::read_job_log_chunks_for_range(
                    connection,
                    identity.id,
                    window.start_byte,
                    window.end_byte,
                )
                .await?
            }
        } else {
            Vec::new()
        };
        let mut raw_slice = slice_log_chunks(&chunks, window.start_byte, window.end_byte);
        match reach {
            database::types::mcp::McpTokenReach::EveryProject => {},
            database::types::mcp::McpTokenReach::OneProject(_) => {
                let around = log_around(connection, identity.id, total_bytes, window, &raw_slice);
                let (before, after) = around.await?;
                raw_slice = sentinel::redact::mask_between(&before, &raw_slice, &after).bytes;
            },
        }
        let mut page = build_job_log_page(total_bytes, window, &raw_slice);
        if timestamps {
            for chunk in chunks {
                let Some(received_at) = chunk.received_at else { continue };
                let offset = u64::try_from(*chunk.byte_offset)
                    .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u64"));
                let len = u64::try_from(chunk.data.as_bytes().len())
                    .unwrap_or_else(|_| unreachable!("chunk length fits in u64"));
                let start_byte = offset.max(page.start_byte);
                let end_byte = (offset + len).min(page.end_byte);
                if start_byte < end_byte {
                    page.timestamps.push(LogTimestamp { start_byte, end_byte, received_at });
                }
            }
        }
        Ok(JobLogOutcome::Found { job_id: identity.id, job_public_id: identity.public_id, page })
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogReadOutcome {
    Allowed,
    TooMany,
}

pub async fn record_job_log_read(
    pool: &database::Pool,
    token: &database::queries::mcp_tokens::AuthenticatedMcpToken,
    job_id: database::types::JobId,
    page: &JobLogPage,
) -> Result<LogReadOutcome, database::Error> {
    let may_write_insights = token.reach() != database::types::mcp::McpTokenReach::EveryProject
        && token.loop_reads.is_none();
    if !may_write_insights || page.start_byte >= page.end_byte {
        return Ok(LogReadOutcome::Allowed);
    }
    let bytes = |at: u64| {
        i64::try_from(at)
            .ok()
            .and_then(|at| database::types::NonNegativeBigint::try_from(at).ok())
            .unwrap_or_else(|| unreachable!("a job log is far smaller than 2^63 bytes"))
    };
    let read = database::queries::job_log_reads::JobLogRead {
        job_id,
        start_byte: bytes(page.start_byte),
        end_byte: bytes(page.end_byte),
    };
    let token_id = token.id;
    let recorded = pool
        .write(async move |connection| {
            database::queries::job_log_reads::record(connection, token_id, &read).await
        })
        .await?;
    Ok(match recorded {
        database::queries::job_log_reads::RecordOutcome::Recorded
        | database::queries::job_log_reads::RecordOutcome::NotOfAnAnalysis => {
            LogReadOutcome::Allowed
        },
        database::queries::job_log_reads::RecordOutcome::TooMany => LogReadOutcome::TooMany,
    })
}

pub async fn list_workers(
    pool: &database::Pool,
    visibility: database::queries::mcp_read::WorkerVisibility,
    after_id: Option<database::types::WorkerId>,
    limit: database::queries::mcp_read::PageLimit,
) -> Result<ListWorkersPage, database::Error> {
    pool.read(async move |connection| {
        let page =
            database::queries::mcp_read::list_workers_page(connection, visibility, after_id, limit)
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
            let Some(&run_public_id) = run_public_ids.get(&job.run_id) else {
                unreachable!("jobs.run_id references an existing run");
            };
            let worker_id = job.worker_id;
            jobs_by_worker
                .entry(worker_id)
                .or_default()
                .push(WorkerActiveJob { job, run_public_id });
        }
        let now = connection.now().get();
        let workers = worker_rows
            .into_iter()
            .map(|worker| {
                let headroom = worker.live_headroom(now)?;
                let current_jobs = jobs_by_worker.remove(&worker.id).unwrap_or_default();
                Ok(WorkerWithJobs { worker, headroom, current_jobs })
            })
            .collect::<Result<Vec<_>, database::Error>>()?;
        Ok(ListWorkersPage { workers, next_after_id })
    })
    .await
}

pub async fn list_crashes(
    pool: &database::Pool,
    project: Option<ProjectFilter>,
    before_id: Option<database::types::JobArtifactId>,
    limit: database::queries::mcp_read::PageLimit,
) -> Result<ListCrashesOutcome, database::Error> {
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
            connection, project_id, before_id, limit,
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
        let fifty_mb_nz = std::num::NonZeroUsize::new(50 * 1024 * 1024).unwrap();
        let tail_window = crate::mcp::plan_job_log_window(
            fifty_mb,
            crate::mcp::JobLogRequest::Tail { max_bytes: fifty_mb_nz },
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
            tail_page.prev_range,
            Some(crate::mcp::JobLogPrevRange {
                start_byte: fifty_mb - 2 * u64::try_from(crate::mcp::JOB_LOG_BYTES_MAX).unwrap(),
                max_bytes: crate::mcp::JOB_LOG_BYTES_DEFAULT,
            })
        );
        assert!(tail_page.paging_hint.contains("start_byte="), "{}", tail_page.paging_hint);
        assert!(tail_page.paging_hint.contains("65536"), "{}", tail_page.paging_hint);

        let range_window = crate::mcp::plan_job_log_window(
            fifty_mb,
            crate::mcp::JobLogRequest::Range { start_byte: 0, max_bytes: fifty_mb_nz },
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
                max_bytes: crate::mcp::JOB_LOG_BYTES_DEFAULT,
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
                max_bytes: crate::mcp::JOB_LOG_BYTES_DEFAULT,
            },
        );
        let second_page =
            crate::mcp::build_job_log_page(total, second_window, &data[second_start..]);
        assert_eq!(second_page.content, "é");
        assert!(!second_page.has_more_after);
    }

    #[test]
    fn tail_mode_landing_mid_utf8_skips_continuation_and_keeps_true_eof() {
        let mut data = vec![b'a'; 10];
        data.extend_from_slice("é".as_bytes());
        data.extend(std::iter::repeat_n(b'z', crate::mcp::JOB_LOG_BYTES_MAX - 1));
        let total = u64::try_from(data.len()).unwrap();
        let tail_window = crate::mcp::plan_job_log_window(
            total,
            crate::mcp::JobLogRequest::Tail { max_bytes: crate::mcp::JOB_LOG_BYTES_DEFAULT },
        );
        let start = usize::try_from(tail_window.start_byte).unwrap();
        assert_eq!(data[start], 0xA9, "tail start lands on continuation byte of é");
        let page = crate::mcp::build_job_log_page(total, tail_window, &data[start..]);
        assert!(!page.content.contains('\u{FFFD}'));
        assert!(!page.has_more_after);
        assert_eq!(page.end_byte, total);
        assert_eq!(page.start_byte, u64::try_from(start + 1).unwrap());
        assert_eq!(page.content.len(), crate::mcp::JOB_LOG_BYTES_MAX - 1);
        let prev = page.prev_range.unwrap();
        let prev_end = usize::try_from(prev.start_byte).unwrap() + prev.max_bytes.get();
        assert_eq!(
            &data[usize::try_from(prev.start_byte).unwrap()..prev_end],
            b"aaaaaaaaaa\xc3\xa9"
        );
    }

    #[test]
    fn invalid_utf8_mixed_with_multibyte_utf8_stays_within_64_kib_and_never_splits_chars() {
        let mut data = vec![0xFF; 20_000];
        data.extend(std::iter::repeat_n(b'x', 5_535));
        data.extend_from_slice("é".as_bytes());
        data.extend(std::iter::repeat_n(b'y', 40_000));
        let total = u64::try_from(data.len()).unwrap();
        let window = crate::mcp::plan_job_log_window(
            total,
            crate::mcp::JobLogRequest::Range {
                start_byte: 0,
                max_bytes: crate::mcp::JOB_LOG_BYTES_DEFAULT,
            },
        );
        let first_slice = &data[..crate::mcp::JOB_LOG_BYTES_MAX];
        let first_page = crate::mcp::build_job_log_page(total, window, first_slice);
        assert!(first_page.returned_bytes <= crate::mcp::JOB_LOG_BYTES_MAX);
        assert!(first_page.has_more_after);
        assert_eq!(first_page.end_byte, 25_535);
        assert_eq!(first_page.returned_bytes, 65_535);
        let next = usize::try_from(first_page.next_offset.unwrap()).unwrap();
        assert!(std::str::from_utf8(&data[next..next + 2]).is_ok());
    }
}
