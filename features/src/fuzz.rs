pub use artifacts::libfuzzer::CrashKind;

pub const CRASH_OCCURRENCES_MAX: usize = 64;

const _: () = assert!(CRASH_OCCURRENCES_MAX > 0);
const _: () = assert!(64_u16 <= database::queries::fuzz::PROJECT_CRASHES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectLookup {
    PublicId(database::types::Uuidv7),
    Slug(database::types::ProjectSlug),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FuzzMetrics {
    pub crashes_found: u32,
    pub executions: Option<u64>,
    pub execs_per_sec: Option<u64>,
    pub coverage_edges: Option<u64>,
    pub features: Option<u64>,
    pub corpus_files: Option<u64>,
    pub corpus_total_bytes: Option<u64>,
    pub peak_rss_mb: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviousFuzzRun {
    pub run_id: database::types::RunId,
    pub job_id: database::types::JobId,
    pub state: database::types::JobState,
    pub finished_at: Option<time::OffsetDateTime>,
    pub metrics: FuzzMetrics,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzJobCrashRef {
    pub artifact_public_id: database::types::Uuidv7,
    pub signature: String,
    pub kind: artifacts::libfuzzer::CrashKind,
    pub filename: String,
    pub size_bytes: i64,
    pub sha256_hex: String,
    pub error_summary: Option<String>,
    pub acknowledged_at: Option<time::OffsetDateTime>,
    pub created_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzJobSummary {
    pub job_id: database::types::JobId,
    pub job_public_id: database::types::Uuidv7,
    pub job_name: String,
    pub target_name: String,
    pub state: database::types::JobState,
    pub metrics: FuzzMetrics,
    pub previous: Option<PreviousFuzzRun>,
    pub crashes: Vec<FuzzJobCrashRef>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetRunFuzzSummaryOutcome {
    Found(Vec<FuzzJobSummary>),
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetLastRun {
    pub run_id: database::types::RunId,
    pub run_public_id: database::types::Uuidv7,
    pub job_id: database::types::JobId,
    pub job_public_id: database::types::Uuidv7,
    pub head_sha: String,
    pub state: database::types::JobState,
    pub created_at: time::OffsetDateTime,
    pub started_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
    pub metrics: FuzzMetrics,
    pub previous: Option<PreviousFuzzRun>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzTargetSummary {
    pub target: database::queries::projects::TargetRow,
    pub last_run: Option<TargetLastRun>,
    pub admissibility: crate::batch::BatchTargetAdmissibility,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashGroup {
    pub signature: String,
    pub target_name: String,
    pub kind: artifacts::libfuzzer::CrashKind,
    pub latest_artifact_public_id: database::types::Uuidv7,
    pub latest_run_id: database::types::RunId,
    pub latest_job_id: database::types::JobId,
    pub latest_commit_sha: String,
    pub filename: String,
    pub size_bytes: i64,
    pub sha256_hex: String,
    pub error_summary: Option<String>,
    pub occurrence_count: u32,
    pub first_seen_at: time::OffsetDateTime,
    pub last_seen_at: time::OffsetDateTime,
    pub acknowledged_at: Option<time::OffsetDateTime>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetProjectFuzzingOutcome {
    Found {
        project: Box<database::queries::projects::ProjectRow>,
        targets: Vec<FuzzTargetSummary>,
        unacknowledged_crashes: Vec<CrashGroup>,
        acknowledged_crashes: Vec<CrashGroup>,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetProjectFuzzSummaryOutcome {
    Found {
        project: Box<database::queries::projects::ProjectRow>,
        fuzz_target_count: u32,
        unacknowledged_crash_group_count: u32,
    },
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashOccurrence {
    pub artifact_public_id: database::types::Uuidv7,
    pub run_id: database::types::RunId,
    pub job_id: database::types::JobId,
    pub commit_sha: String,
    pub acknowledged_at: Option<time::OffsetDateTime>,
    pub created_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashReportView {
    pub project: Box<database::queries::projects::ProjectRow>,
    pub artifact: Box<database::queries::runs::JobArtifactRow>,
    pub run_id: database::types::RunId,
    pub run_public_id: database::types::Uuidv7,
    pub job_id: database::types::JobId,
    pub job_public_id: database::types::Uuidv7,
    pub target_name: String,
    pub commit_sha: String,
    pub commit_url: String,
    pub kind: artifacts::libfuzzer::CrashKind,
    pub filename: String,
    pub sha256_hex: String,
    pub signature: String,
    pub error_summary: Option<String>,
    pub stack_lines: Vec<String>,
    pub reproducer_command: String,
    pub inline_reproducer_script: Option<String>,
    pub regression_test: String,
    pub payload_preview: Option<artifacts::report::PayloadPreview>,
    pub group_acknowledged_at: Option<time::OffsetDateTime>,
    pub occurrences: Vec<CrashOccurrence>,
    pub total_occurrence_count: std::num::NonZeroU32,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetCrashReportOutcome {
    Found(Box<CrashReportView>),
    NotFound,
}

struct ResolvedCrashMeta {
    target_name: String,
    kind: artifacts::libfuzzer::CrashKind,
    filename: String,
    sha256_hex: String,
    signature: String,
    error_summary: Option<String>,
    stack_lines: Vec<String>,
}

pub(crate) fn format_sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn json_u64(value: &serde_json::Value, key: &str) -> Option<u64> {
    value.get(key).and_then(serde_json::Value::as_u64)
}

fn json_str<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn json_string_vec(value: &serde_json::Value, key: &str) -> Vec<String> {
    let Some(items) = value.get(key).and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(artifacts::libfuzzer::STACK_FRAMES_MAX)
        .map(str::to_owned)
        .collect()
}

fn resolve_target_name_for_job(
    job: &database::queries::runs::JobRow,
    targets_by_id: &std::collections::BTreeMap<database::types::TargetId, String>,
) -> String {
    if let Some(target_id) = job.target_id
        && let Some(name) = targets_by_id.get(&target_id)
    {
        return name.clone();
    }
    if let Some(name) = json_str(&job.summary_json, "target") {
        return name.to_owned();
    }
    if let Some(name) = json_str(&job.spec_json, "target") {
        return name.to_owned();
    }
    let raw: &str = &job.name;
    raw.strip_prefix("fuzz:").unwrap_or(raw).to_owned()
}

fn resolve_crash_meta(
    artifact: &database::queries::runs::JobArtifactRow,
    job: &database::queries::runs::JobRow,
    targets_by_id: &std::collections::BTreeMap<database::types::TargetId, String>,
    log_fallback: Option<&artifacts::libfuzzer::LibFuzzerReport>,
) -> ResolvedCrashMeta {
    let relative_path: &str = &artifact.relative_path;
    let filename = json_str(&artifact.metadata_json, "filename").map_or_else(
        || relative_path.rsplit('/').next().unwrap_or(relative_path).to_owned(),
        str::to_owned,
    );
    let sha256_hex = format_sha256_hex(artifact.sha256.as_bytes());
    let parsed_name = artifacts::libfuzzer::parse_crash_name(&filename).ok();

    let target_name = json_str(&artifact.metadata_json, "target")
        .map(str::to_owned)
        .or_else(|| job.target_id.and_then(|id| targets_by_id.get(&id).cloned()))
        .or_else(|| json_str(&job.summary_json, "target").map(str::to_owned))
        .or_else(|| json_str(&job.spec_json, "target").map(str::to_owned))
        .or_else(|| parsed_name.as_ref().map(|parsed| parsed.target().to_owned()))
        .unwrap_or_else(|| {
            let raw: &str = &job.name;
            raw.strip_prefix("fuzz:").unwrap_or(raw).to_owned()
        });

    let kind = json_str(&artifact.metadata_json, "kind")
        .and_then(|raw| artifacts::libfuzzer::CrashKind::parse(raw).ok())
        .or_else(|| parsed_name.as_ref().map(artifacts::libfuzzer::CrashArtifactName::kind))
        .unwrap_or(artifacts::libfuzzer::CrashKind::Crash);

    let persisted_error_summary = json_str(&artifact.metadata_json, "error_summary");
    let error_summary = persisted_error_summary
        .map(str::to_owned)
        .or_else(|| log_fallback.and_then(|parsed| parsed.error_summary.clone()));

    let mut stack_lines = json_string_vec(&artifact.metadata_json, "stack_lines");
    let signature = json_str(&artifact.metadata_json, "signature").map_or_else(
        || {
            artifacts::libfuzzer::crash_signature(
                &target_name,
                kind,
                persisted_error_summary,
                &stack_lines,
                &sha256_hex,
            )
        },
        str::to_owned,
    );

    if stack_lines.is_empty()
        && let Some(parsed) = log_fallback
    {
        stack_lines = artifacts::libfuzzer::format_stack_lines(
            parsed.error_summary.as_deref(),
            &parsed.error_lines,
            &parsed.stack_frames,
        );
    }
    if stack_lines.is_empty()
        && let Some(summary) = error_summary.as_ref()
    {
        stack_lines.push(summary.clone());
    }

    ResolvedCrashMeta {
        target_name,
        kind,
        filename,
        sha256_hex,
        signature,
        error_summary,
        stack_lines,
    }
}

pub(crate) fn resolve_crash_signature(
    artifact: &database::queries::runs::JobArtifactRow,
    job: &database::queries::runs::JobRow,
    targets_by_id: &std::collections::BTreeMap<database::types::TargetId, String>,
) -> String {
    resolve_crash_meta(artifact, job, targets_by_id, None).signature
}

pub(crate) fn extract_fuzz_metrics(
    job: &database::queries::runs::JobRow,
    job_artifacts: &[&database::queries::runs::JobArtifactRow],
) -> FuzzMetrics {
    let corpus_artifact = job_artifacts
        .iter()
        .copied()
        .find(|artifact| artifact.kind == database::types::ArtifactKind::CorpusSummary);
    let crash_artifact_count = job_artifacts
        .iter()
        .filter(|artifact| artifact.kind == database::types::ArtifactKind::Crash)
        .count();
    let summary_crash_count =
        json_u64(&job.summary_json, "crash_count").and_then(|v| usize::try_from(v).ok());
    let crashes_found = u32::try_from(crash_artifact_count.max(summary_crash_count.unwrap_or(0)))
        .unwrap_or(u32::MAX);

    let executions = json_u64(&job.summary_json, "executions")
        .or_else(|| corpus_artifact.and_then(|a| json_u64(&a.metadata_json, "executions")));
    let execs_per_sec = json_u64(&job.summary_json, "execs_per_sec")
        .or_else(|| corpus_artifact.and_then(|a| json_u64(&a.metadata_json, "execs_per_sec")));
    let coverage_edges = json_u64(&job.summary_json, "coverage_edges")
        .or_else(|| corpus_artifact.and_then(|a| json_u64(&a.metadata_json, "coverage_edges")));
    let features = json_u64(&job.summary_json, "features")
        .or_else(|| corpus_artifact.and_then(|a| json_u64(&a.metadata_json, "features")));
    let corpus_files = json_u64(&job.summary_json, "corpus_files")
        .or_else(|| corpus_artifact.and_then(|a| json_u64(&a.metadata_json, "files")));
    let corpus_total_bytes = json_u64(&job.summary_json, "corpus_total_bytes")
        .or_else(|| corpus_artifact.and_then(|a| json_u64(&a.metadata_json, "total_bytes")))
        .or_else(|| corpus_artifact.and_then(|a| u64::try_from(*a.size_bytes).ok()));
    let peak_rss_mb = json_u64(&job.summary_json, "peak_rss_mb")
        .or_else(|| corpus_artifact.and_then(|a| json_u64(&a.metadata_json, "peak_rss_mb")));

    FuzzMetrics {
        crashes_found,
        executions,
        execs_per_sec,
        coverage_edges,
        features,
        corpus_files,
        corpus_total_bytes,
        peak_rss_mb,
    }
}

fn is_comparable_fuzz_state(state: database::types::JobState) -> bool {
    database::queries::fuzz::COMPARABLE_FUZZ_JOB_STATES.contains(&state)
}

fn truncate_utf8_bytes(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

fn resolve_safe_crash_path(relative_path: &str, filename: &str) -> artifacts::layout::RelativePath {
    for candidate in [relative_path, filename] {
        if let Ok(parsed) = artifacts::layout::RelativePath::parse(candidate)
            && artifacts::report::format_run_command_for_path("fuzz_target", &parsed).is_ok()
        {
            return parsed;
        }
    }
    artifacts::layout::RelativePath::parse("crash-input")
        .unwrap_or_else(|_| unreachable!("literal crash-input is a valid report path"))
}

fn job_matches_target(
    job: &database::queries::runs::JobRow,
    target: &database::queries::projects::TargetRow,
    targets_by_id: &std::collections::BTreeMap<database::types::TargetId, String>,
) -> bool {
    if let Some(tid) = job.target_id {
        return tid == target.id;
    }
    resolve_target_name_for_job(job, targets_by_id) == *target.name
}

pub async fn get_run_fuzz_summary(
    pool: &database::Pool,
    run_id: database::types::RunId,
) -> Result<GetRunFuzzSummaryOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(run) = database::queries::fuzz::get_run_by_id(connection, run_id).await? else {
            return Ok(GetRunFuzzSummaryOutcome::NotFound);
        };
        let all_jobs = database::queries::runs::list_jobs_for_run(connection, run.id).await?;
        let fuzz_jobs: Vec<database::queries::runs::JobRow> =
            all_jobs.into_iter().filter(|job| job.kind == database::types::JobKind::Fuzz).collect();
        if fuzz_jobs.is_empty() {
            return Ok(GetRunFuzzSummaryOutcome::Found(Vec::new()));
        }

        let targets =
            database::queries::projects::list_targets_for_project(connection, run.project_id)
                .await?;
        let targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
            targets.iter().map(|target| (target.id, target.name.clone().into_string())).collect();

        let mut previous_jobs: std::collections::BTreeMap<
            database::types::JobId,
            database::queries::runs::JobRow,
        > = std::collections::BTreeMap::new();
        for job in &fuzz_jobs {
            if let Some(prev) = database::queries::fuzz::find_previous_fuzz_job(
                connection,
                run.project_id,
                job.id,
                job.target_id,
                &job.name,
            )
            .await?
            {
                previous_jobs.insert(job.id, prev);
            }
        }

        let mut artifact_job_ids: Vec<database::types::JobId> =
            fuzz_jobs.iter().map(|job| job.id).collect();
        for prev in previous_jobs.values() {
            artifact_job_ids.push(prev.id);
        }
        artifact_job_ids.sort_unstable();
        artifact_job_ids.dedup();
        let all_artifacts =
            database::queries::fuzz::list_artifacts_for_jobs(connection, &artifact_job_ids).await?;

        let mut artifacts_by_job: std::collections::BTreeMap<
            database::types::JobId,
            Vec<&database::queries::runs::JobArtifactRow>,
        > = std::collections::BTreeMap::new();
        for artifact in &all_artifacts {
            artifacts_by_job.entry(artifact.job_id).or_default().push(artifact);
        }

        let mut summaries = Vec::with_capacity(fuzz_jobs.len());
        for job in &fuzz_jobs {
            let job_arts = artifacts_by_job.get(&job.id).map_or(&[][..], Vec::as_slice);
            let metrics = extract_fuzz_metrics(job, job_arts);
            let target_name = resolve_target_name_for_job(job, &targets_by_id);

            let previous = previous_jobs.get(&job.id).map(|prev| {
                let prev_arts = artifacts_by_job.get(&prev.id).map_or(&[][..], Vec::as_slice);
                PreviousFuzzRun {
                    run_id: prev.run_id,
                    job_id: prev.id,
                    state: prev.state,
                    finished_at: prev.finished_at,
                    metrics: extract_fuzz_metrics(prev, prev_arts),
                }
            });

            let mut crashes = Vec::new();
            for artifact in job_arts {
                if artifact.kind != database::types::ArtifactKind::Crash {
                    continue;
                }
                let resolved = resolve_crash_meta(artifact, job, &targets_by_id, None);
                crashes.push(FuzzJobCrashRef {
                    artifact_public_id: artifact.public_id,
                    signature: resolved.signature,
                    kind: resolved.kind,
                    filename: resolved.filename,
                    size_bytes: *artifact.size_bytes,
                    sha256_hex: resolved.sha256_hex,
                    error_summary: resolved.error_summary,
                    acknowledged_at: artifact.acknowledged_at,
                    created_at: artifact.created_at,
                });
            }

            summaries.push(FuzzJobSummary {
                job_id: job.id,
                job_public_id: job.public_id,
                job_name: job.name.clone().into_string(),
                target_name,
                state: job.state,
                metrics,
                previous,
                crashes,
            });
        }

        Ok(GetRunFuzzSummaryOutcome::Found(summaries))
    })
    .await
}

struct GroupAccumulator {
    signature: String,
    target_name: String,
    kind: artifacts::libfuzzer::CrashKind,
    representative_artifact_public_id: database::types::Uuidv7,
    representative_run_id: database::types::RunId,
    representative_job_id: database::types::JobId,
    representative_commit_sha: String,
    filename: String,
    size_bytes: i64,
    sha256_hex: String,
    error_summary: Option<String>,
    representative_is_unacked: bool,
    occurrence_count: u32,
    first_seen_at: time::OffsetDateTime,
    last_seen_at: time::OffsetDateTime,
    has_unacknowledged: bool,
    latest_acknowledged_at: Option<time::OffsetDateTime>,
}

pub async fn get_project_fuzzing(
    pool: &database::Pool,
    lookup: ProjectLookup,
) -> Result<GetProjectFuzzingOutcome, database::Error> {
    pool.read(async move |connection| {
        let project = match &lookup {
            ProjectLookup::PublicId(public_id) => {
                database::queries::projects::get_by_public_id(connection, *public_id).await?
            },
            ProjectLookup::Slug(slug) => {
                database::queries::projects::get_by_slug(connection, slug).await?
            },
        };
        let Some(project) = project else {
            return Ok(GetProjectFuzzingOutcome::NotFound);
        };

        let all_targets =
            database::queries::projects::list_targets_for_project(connection, project.id).await?;
        let targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
            all_targets
                .iter()
                .map(|target| (target.id, target.name.clone().into_string()))
                .collect();
        let fuzz_targets: Vec<database::queries::projects::TargetRow> = all_targets
            .into_iter()
            .filter(|target| target.kind == database::types::JobKind::Fuzz)
            .collect();

        let mut admissibility_by_target =
            crate::batch::evaluate_targets_admissibility_for_projects(
                connection,
                fuzz_targets.iter(),
            )
            .await?;

        let fuzz_jobs =
            database::queries::fuzz::list_fuzz_jobs_for_project(connection, project.id).await?;
        let crash_artifacts =
            database::queries::fuzz::list_project_crash_artifacts(connection, project.id).await?;

        let mut jobs_by_id: std::collections::BTreeMap<
            database::types::JobId,
            database::queries::runs::JobRow,
        > = fuzz_jobs.iter().cloned().map(|job| (job.id, job)).collect();

        let mut missing_job_ids: Vec<database::types::JobId> = crash_artifacts
            .iter()
            .map(|artifact| artifact.job_id)
            .filter(|job_id| !jobs_by_id.contains_key(job_id))
            .collect();
        missing_job_ids.sort_unstable();
        missing_job_ids.dedup();
        for job in database::queries::fuzz::list_jobs_by_ids(connection, &missing_job_ids).await? {
            jobs_by_id.insert(job.id, job);
        }

        let mut target_pair_job_ids: Vec<database::types::JobId> = Vec::new();
        let mut target_job_pairs: Vec<(
            database::queries::projects::TargetRow,
            Option<database::types::JobId>,
            Option<database::types::JobId>,
        )> = Vec::with_capacity(fuzz_targets.len());
        for target in fuzz_targets {
            let mut latest_id = None;
            let mut prev_id = None;
            for job in &fuzz_jobs {
                if !job_matches_target(job, &target, &targets_by_id) {
                    continue;
                }
                if latest_id.is_none() {
                    latest_id = Some(job.id);
                    target_pair_job_ids.push(job.id);
                } else if prev_id.is_none() && is_comparable_fuzz_state(job.state) {
                    prev_id = Some(job.id);
                    target_pair_job_ids.push(job.id);
                    break;
                }
            }
            target_job_pairs.push((target, latest_id, prev_id));
        }

        target_pair_job_ids.sort_unstable();
        target_pair_job_ids.dedup();
        let target_artifacts =
            database::queries::fuzz::list_artifacts_for_jobs(connection, &target_pair_job_ids)
                .await?;
        let mut artifacts_by_job: std::collections::BTreeMap<
            database::types::JobId,
            Vec<&database::queries::runs::JobArtifactRow>,
        > = std::collections::BTreeMap::new();
        for artifact in &target_artifacts {
            artifacts_by_job.entry(artifact.job_id).or_default().push(artifact);
        }

        let mut needed_run_ids: Vec<database::types::RunId> = target_pair_job_ids
            .iter()
            .filter_map(|job_id| jobs_by_id.get(job_id).map(|job| job.run_id))
            .collect();
        for artifact in &crash_artifacts {
            if let Some(job) = jobs_by_id.get(&artifact.job_id) {
                needed_run_ids.push(job.run_id);
            }
        }
        needed_run_ids.sort_unstable();
        needed_run_ids.dedup();
        let runs_by_id: std::collections::BTreeMap<
            database::types::RunId,
            database::queries::runs::RunRow,
        > = database::queries::fuzz::list_runs_by_ids(connection, &needed_run_ids)
            .await?
            .into_iter()
            .map(|run| (run.id, run))
            .collect();

        let mut target_summaries = Vec::with_capacity(target_job_pairs.len());
        for (target, latest_id, prev_id) in target_job_pairs {
            let last_run = latest_id.and_then(|jid| {
                let job = jobs_by_id.get(&jid)?;
                let run = runs_by_id.get(&job.run_id)?;
                let job_arts = artifacts_by_job.get(&job.id).map_or(&[][..], Vec::as_slice);
                let metrics = extract_fuzz_metrics(job, job_arts);
                let previous = prev_id.and_then(|pid| {
                    let prev_job = jobs_by_id.get(&pid)?;
                    let prev_arts =
                        artifacts_by_job.get(&prev_job.id).map_or(&[][..], Vec::as_slice);
                    Some(PreviousFuzzRun {
                        run_id: prev_job.run_id,
                        job_id: prev_job.id,
                        state: prev_job.state,
                        finished_at: prev_job.finished_at,
                        metrics: extract_fuzz_metrics(prev_job, prev_arts),
                    })
                });
                Some(TargetLastRun {
                    run_id: run.id,
                    run_public_id: run.public_id,
                    job_id: job.id,
                    job_public_id: job.public_id,
                    head_sha: run.head_sha.to_string(),
                    state: job.state,
                    created_at: job.created_at,
                    started_at: job.started_at,
                    finished_at: job.finished_at,
                    metrics,
                    previous,
                })
            });
            let admissibility = admissibility_by_target
                .remove(&target.id)
                .unwrap_or_else(|| unreachable!("every fuzz target was evaluated"));
            target_summaries.push(FuzzTargetSummary { target, last_run, admissibility });
        }

        let mut groups: std::collections::BTreeMap<String, GroupAccumulator> =
            std::collections::BTreeMap::new();
        for artifact in &crash_artifacts {
            let Some(job) = jobs_by_id.get(&artifact.job_id) else {
                continue;
            };
            let Some(run) = runs_by_id.get(&job.run_id) else {
                continue;
            };
            let resolved = resolve_crash_meta(artifact, job, &targets_by_id, None);
            let is_unacked = artifact.acknowledged_at.is_none();
            match groups.get_mut(&resolved.signature) {
                None => {
                    groups.insert(
                        resolved.signature.clone(),
                        GroupAccumulator {
                            signature: resolved.signature,
                            target_name: resolved.target_name,
                            kind: resolved.kind,
                            representative_artifact_public_id: artifact.public_id,
                            representative_run_id: run.id,
                            representative_job_id: job.id,
                            representative_commit_sha: run.head_sha.to_string(),
                            filename: resolved.filename,
                            size_bytes: *artifact.size_bytes,
                            sha256_hex: resolved.sha256_hex,
                            error_summary: resolved.error_summary,
                            representative_is_unacked: is_unacked,
                            occurrence_count: 1,
                            first_seen_at: artifact.created_at,
                            last_seen_at: artifact.created_at,
                            has_unacknowledged: is_unacked,
                            latest_acknowledged_at: artifact.acknowledged_at,
                        },
                    );
                },
                Some(entry) => {
                    entry.occurrence_count = entry.occurrence_count.saturating_add(1);
                    if artifact.created_at < entry.first_seen_at {
                        entry.first_seen_at = artifact.created_at;
                    }
                    if artifact.created_at > entry.last_seen_at {
                        entry.last_seen_at = artifact.created_at;
                    }
                    if is_unacked {
                        entry.has_unacknowledged = true;
                        if !entry.representative_is_unacked {
                            entry.representative_artifact_public_id = artifact.public_id;
                            entry.representative_run_id = run.id;
                            entry.representative_job_id = job.id;
                            entry.representative_commit_sha = run.head_sha.to_string();
                            entry.filename = resolved.filename;
                            entry.size_bytes = *artifact.size_bytes;
                            entry.sha256_hex = resolved.sha256_hex;
                            entry.error_summary = resolved.error_summary;
                            entry.representative_is_unacked = true;
                        }
                    } else if let Some(ack_at) = artifact.acknowledged_at {
                        entry.latest_acknowledged_at = match entry.latest_acknowledged_at {
                            Some(existing) if existing >= ack_at => Some(existing),
                            _ => Some(ack_at),
                        };
                    }
                },
            }
        }

        let mut unacknowledged_crashes = Vec::new();
        let mut acknowledged_crashes = Vec::new();
        for entry in groups.into_values() {
            let group = CrashGroup {
                signature: entry.signature,
                target_name: entry.target_name,
                kind: entry.kind,
                latest_artifact_public_id: entry.representative_artifact_public_id,
                latest_run_id: entry.representative_run_id,
                latest_job_id: entry.representative_job_id,
                latest_commit_sha: entry.representative_commit_sha,
                filename: entry.filename,
                size_bytes: entry.size_bytes,
                sha256_hex: entry.sha256_hex,
                error_summary: entry.error_summary,
                occurrence_count: entry.occurrence_count,
                first_seen_at: entry.first_seen_at,
                last_seen_at: entry.last_seen_at,
                acknowledged_at: if entry.has_unacknowledged {
                    None
                } else {
                    entry.latest_acknowledged_at
                },
            };
            if entry.has_unacknowledged {
                unacknowledged_crashes.push(group);
            } else {
                acknowledged_crashes.push(group);
            }
        }
        unacknowledged_crashes.sort_by_key(|group| std::cmp::Reverse(group.last_seen_at));
        acknowledged_crashes.sort_by_key(|group| std::cmp::Reverse(group.last_seen_at));

        Ok(GetProjectFuzzingOutcome::Found {
            project: Box::new(project),
            targets: target_summaries,
            unacknowledged_crashes,
            acknowledged_crashes,
        })
    })
    .await
}

pub async fn get_project_fuzz_summary(
    pool: &database::Pool,
    lookup: ProjectLookup,
) -> Result<GetProjectFuzzSummaryOutcome, database::Error> {
    pool.read(async move |connection| {
        let project = match &lookup {
            ProjectLookup::PublicId(public_id) => {
                database::queries::projects::get_by_public_id(connection, *public_id).await?
            },
            ProjectLookup::Slug(slug) => {
                database::queries::projects::get_by_slug(connection, slug).await?
            },
        };
        let Some(project) = project else {
            return Ok(GetProjectFuzzSummaryOutcome::NotFound);
        };

        let all_targets =
            database::queries::projects::list_targets_for_project(connection, project.id).await?;
        assert!(
            all_targets.len() <= usize::from(database::queries::projects::TARGETS_PER_PROJECT_MAX)
        );
        let fuzz_target_count = u32::try_from(
            all_targets
                .iter()
                .filter(|target| target.kind == database::types::JobKind::Fuzz)
                .count(),
        )
        .unwrap_or_else(|_| unreachable!("bounded by TARGETS_PER_PROJECT_MAX"));
        assert!(
            fuzz_target_count <= u32::from(database::queries::projects::TARGETS_PER_PROJECT_MAX)
        );

        let unacked_artifacts =
            database::queries::fuzz::list_unacknowledged_project_crash_artifacts(
                connection, project.id,
            )
            .await?
            .into_rows();
        assert!(
            unacked_artifacts.len() <= usize::from(database::queries::fuzz::PROJECT_CRASHES_MAX)
        );

        let unacknowledged_crash_group_count = if unacked_artifacts.is_empty() {
            0
        } else {
            let targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
                all_targets
                    .iter()
                    .map(|target| (target.id, target.name.clone().into_string()))
                    .collect();
            let mut job_ids: Vec<database::types::JobId> =
                unacked_artifacts.iter().map(|artifact| artifact.job_id).collect();
            job_ids.sort_unstable();
            job_ids.dedup();
            assert!(job_ids.len() <= unacked_artifacts.len());
            let jobs_by_id: std::collections::BTreeMap<
                database::types::JobId,
                database::queries::runs::JobRow,
            > = database::queries::fuzz::list_jobs_by_ids(connection, &job_ids)
                .await?
                .into_iter()
                .map(|job| (job.id, job))
                .collect();
            assert_eq!(jobs_by_id.len(), job_ids.len());

            let mut signatures: std::collections::BTreeSet<String> =
                std::collections::BTreeSet::new();
            for artifact in &unacked_artifacts {
                let job = jobs_by_id.get(&artifact.job_id).unwrap_or_else(|| {
                    unreachable!("job_id loaded from jobs FK in same serializable snapshot")
                });
                signatures.insert(resolve_crash_signature(artifact, job, &targets_by_id));
            }
            assert!(!signatures.is_empty());
            assert!(signatures.len() <= unacked_artifacts.len());
            u32::try_from(signatures.len())
                .unwrap_or_else(|_| unreachable!("bounded by PROJECT_CRASHES_MAX"))
        };
        if !unacked_artifacts.is_empty() {
            assert!(unacknowledged_crash_group_count > 0);
        }

        Ok(GetProjectFuzzSummaryOutcome::Found {
            project: Box::new(project),
            fuzz_target_count,
            unacknowledged_crash_group_count,
        })
    })
    .await
}

pub async fn get_crash_report(
    pool: &database::Pool,
    artifact_public_id: database::types::Uuidv7,
) -> Result<GetCrashReportOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(found) =
            database::queries::runs::get_artifact_with_payload(connection, artifact_public_id)
                .await?
        else {
            return Ok(GetCrashReportOutcome::NotFound);
        };
        if found.artifact.kind != database::types::ArtifactKind::Crash {
            return Ok(GetCrashReportOutcome::NotFound);
        }
        let Some(job) =
            database::queries::fuzz::get_job_by_id(connection, found.artifact.job_id).await?
        else {
            return Ok(GetCrashReportOutcome::NotFound);
        };
        let Some(run) = database::queries::fuzz::get_run_by_id(connection, job.run_id).await?
        else {
            return Ok(GetCrashReportOutcome::NotFound);
        };
        let Some(project) =
            database::queries::fuzz::get_project_by_id(connection, run.project_id).await?
        else {
            return Ok(GetCrashReportOutcome::NotFound);
        };

        let targets =
            database::queries::projects::list_targets_for_project(connection, project.id).await?;
        let targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
            targets.iter().map(|target| (target.id, target.name.clone().into_string())).collect();

        let needs_log_fallback = json_string_vec(&found.artifact.metadata_json, "stack_lines")
            .is_empty()
            && json_str(&found.artifact.metadata_json, "error_summary").is_none();
        let log_fallback = if needs_log_fallback {
            let chunks =
                database::queries::fuzz::list_job_log_chunks_for_fallback(connection, job.id)
                    .await?;
            if chunks.is_empty() {
                None
            } else {
                let mut combined = Vec::new();
                for chunk in chunks {
                    combined.extend_from_slice(chunk.data.as_bytes());
                }
                let text = String::from_utf8_lossy(&combined);
                Some(artifacts::libfuzzer::parse_log(&text))
            }
        } else {
            None
        };

        let resolved =
            resolve_crash_meta(&found.artifact, &job, &targets_by_id, log_fallback.as_ref());

        let project_crashes =
            database::queries::fuzz::list_project_crash_artifacts(connection, project.id).await?;
        assert!(project_crashes.len() <= usize::from(database::queries::fuzz::PROJECT_CRASHES_MAX));
        let mut sibling_job_ids: Vec<database::types::JobId> =
            project_crashes.iter().map(|a| a.job_id).collect();
        sibling_job_ids.sort_unstable();
        sibling_job_ids.dedup();
        let sibling_jobs: std::collections::BTreeMap<
            database::types::JobId,
            database::queries::runs::JobRow,
        > = database::queries::fuzz::list_jobs_by_ids(connection, &sibling_job_ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect();
        let mut sibling_run_ids: Vec<database::types::RunId> =
            sibling_jobs.values().map(|row| row.run_id).collect();
        sibling_run_ids.sort_unstable();
        sibling_run_ids.dedup();
        let sibling_runs: std::collections::BTreeMap<
            database::types::RunId,
            database::queries::runs::RunRow,
        > = database::queries::fuzz::list_runs_by_ids(connection, &sibling_run_ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect();

        let mut all_matching_acked = true;
        let mut latest_ack: Option<time::OffsetDateTime> = None;
        let mut occurrences = Vec::new();
        let mut total_occurrence_count: u32 = 0;
        for item in &project_crashes {
            let Some(item_job) = sibling_jobs.get(&item.job_id) else {
                continue;
            };
            let Some(item_run) = sibling_runs.get(&item_job.run_id) else {
                continue;
            };
            let item_sig = if item.id == found.artifact.id {
                resolved.signature.clone()
            } else {
                resolve_crash_signature(item, item_job, &targets_by_id)
            };
            if item_sig != resolved.signature {
                continue;
            }
            total_occurrence_count = total_occurrence_count
                .checked_add(1)
                .unwrap_or_else(|| unreachable!("bounded by PROJECT_CRASHES_MAX"));
            if let Some(ack_at) = item.acknowledged_at {
                latest_ack = match latest_ack {
                    Some(existing) if existing >= ack_at => Some(existing),
                    _ => Some(ack_at),
                };
            } else {
                all_matching_acked = false;
            }
            if occurrences.len() < CRASH_OCCURRENCES_MAX {
                occurrences.push(CrashOccurrence {
                    artifact_public_id: item.public_id,
                    run_id: item_run.id,
                    job_id: item_job.id,
                    commit_sha: item_run.head_sha.to_string(),
                    acknowledged_at: item.acknowledged_at,
                    created_at: item.created_at,
                });
            }
        }
        if occurrences.is_empty() {
            all_matching_acked = found.artifact.acknowledged_at.is_some();
            latest_ack = found.artifact.acknowledged_at;
            total_occurrence_count = 1;
            occurrences.push(CrashOccurrence {
                artifact_public_id: found.artifact.public_id,
                run_id: run.id,
                job_id: job.id,
                commit_sha: run.head_sha.to_string(),
                acknowledged_at: found.artifact.acknowledged_at,
                created_at: found.artifact.created_at,
            });
        }
        let listed_occurrence_count = u32::try_from(occurrences.len())
            .unwrap_or_else(|_| unreachable!("bounded by CRASH_OCCURRENCES_MAX"));
        assert!(listed_occurrence_count >= 1);
        assert!(occurrences.len() <= CRASH_OCCURRENCES_MAX);
        let total_occurrence_count = std::num::NonZeroU32::new(total_occurrence_count)
            .unwrap_or_else(|| unreachable!("non-empty occurrences guarantees count >= 1"));
        assert!(total_occurrence_count.get() >= listed_occurrence_count);

        let commit_sha = run.head_sha.to_string();
        let commit_url = format!(
            "https://github.com/{}/{}/commit/{commit_sha}",
            &*project.github_owner, &*project.github_repo
        );
        let Reproduction { reproducer_command, inline_reproducer_script, regression_test } =
            reproduce(&project, &run, &found.artifact, &resolved, found.payload.as_deref());

        let payload_preview = found.payload.as_deref().map(|bytes| {
            artifacts::report::format_payload_preview(
                bytes,
                artifacts::report::PreviewByteLimit::DEFAULT_PREVIEW,
            )
        });

        let group_acknowledged_at = if all_matching_acked {
            assert!(latest_ack.is_some());
            latest_ack
        } else {
            None
        };

        Ok(GetCrashReportOutcome::Found(Box::new(CrashReportView {
            project: Box::new(project),
            artifact: Box::new(found.artifact),
            run_id: run.id,
            run_public_id: run.public_id,
            job_id: job.id,
            job_public_id: job.public_id,
            target_name: resolved.target_name,
            commit_sha,
            commit_url,
            kind: resolved.kind,
            filename: resolved.filename,
            sha256_hex: resolved.sha256_hex,
            signature: resolved.signature,
            error_summary: resolved.error_summary,
            stack_lines: resolved.stack_lines,
            reproducer_command,
            inline_reproducer_script,
            regression_test,
            payload_preview,
            group_acknowledged_at,
            occurrences,
            total_occurrence_count,
        })))
    })
    .await
}

struct Reproduction {
    reproducer_command: String,
    inline_reproducer_script: Option<String>,
    regression_test: String,
}

fn reproduce(
    project: &database::queries::projects::ProjectRow,
    run: &database::queries::runs::RunRow,
    artifact: &database::queries::runs::JobArtifactRow,
    resolved: &ResolvedCrashMeta,
    payload: Option<&[u8]>,
) -> Reproduction {
    let repo_url =
        format!("https://github.com/{}/{}", &*project.github_owner, &*project.github_repo);
    let commit_sha = run.head_sha.to_string();

    let crash_path = resolve_safe_crash_path(&artifact.relative_path, &resolved.filename);
    let sha256_parsed = artifacts::layout::Sha256Hex::parse(&resolved.sha256_hex)
        .unwrap_or_else(|_| unreachable!("32-byte digest formats to 64 hex chars"));
    let report_target =
        if artifacts::report::format_run_command_for_path(&resolved.target_name, &crash_path)
            .is_ok()
        {
            resolved.target_name.as_str()
        } else {
            "fuzz_target"
        };

    let bounded_summary = resolved
        .error_summary
        .as_deref()
        .map(|summary| truncate_utf8_bytes(summary, artifacts::report::ERROR_SUMMARY_BYTES_MAX));

    if let Some(bytes) = payload {
        match artifacts::report::CrashReportInput::new(artifacts::report::CrashReportParams {
            project_slug: &project.slug,
            repo_url: &repo_url,
            commit_sha: &commit_sha,
            target: report_target,
            kind: resolved.kind,
            sha256: &sha256_parsed,
            crash_path: &crash_path,
            error_summary: bounded_summary,
            crash_bytes: bytes,
        }) {
            Ok(input) => {
                let cmd = artifacts::report::format_reproducer_command(&input);
                return Reproduction {
                    reproducer_command: cmd.run_command().to_owned(),
                    inline_reproducer_script: cmd.inline_script().map(str::to_owned),
                    regression_test: artifacts::report::render_regression_test(&input),
                };
            },
            Err(error) => {
                tracing::warn!(%error, "falling back to path-only crash report rendering");
            },
        }
    }
    let reproducer_command =
        artifacts::report::format_run_command_for_path(report_target, &crash_path)
            .unwrap_or_else(|_| unreachable!("report_target and crash_path are pre-validated"));
    let regression_test = artifacts::report::render_regression_test_for_path(
        report_target,
        resolved.kind,
        &sha256_parsed,
        &crash_path,
    )
    .unwrap_or_else(|_| unreachable!("report_target and crash_path are pre-validated"));
    Reproduction { reproducer_command, inline_reproducer_script: None, regression_test }
}

pub(crate) struct CrashSignals {
    pub signals: Vec<sentinel::finding::TestSignal>,
    pub incomplete: bool,
}

pub(crate) async fn crash_signals(
    connection: &mut database::ReadConnection<'_>,
    project: &database::queries::projects::ProjectRow,
    targets: &[database::queries::projects::TargetRow],
) -> Result<CrashSignals, database::Error> {
    let artifacts = database::queries::fuzz::list_unacknowledged_project_crash_artifacts(
        connection, project.id,
    )
    .await?;
    let mut incomplete = artifacts.more_after().is_some();
    let artifacts = artifacts.into_rows();
    let targets_by_id = targets.iter().map(|row| (row.id, row.name.as_str().to_owned())).collect();
    let ids: Vec<_> = artifacts.iter().map(|row| row.job_id).collect();
    let jobs: std::collections::BTreeMap<_, _> =
        database::queries::fuzz::list_jobs_by_ids(connection, &ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect();
    let ids: Vec<_> = jobs.values().map(|row| row.run_id).collect();
    let runs: std::collections::BTreeMap<_, _> =
        database::queries::fuzz::list_runs_by_ids(connection, &ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut signals = Vec::new();
    for artifact in artifacts {
        let Some(job) = jobs.get(&artifact.job_id) else {
            incomplete = true;
            continue;
        };
        if job.kind != database::types::JobKind::Fuzz {
            continue;
        }
        let Some(run) = runs.get(&job.run_id) else {
            incomplete = true;
            continue;
        };
        let resolved = resolve_crash_meta(&artifact, job, &targets_by_id, None);
        if !seen.insert(resolved.signature.clone()) {
            continue;
        }
        let payload = if usize::try_from(*artifact.size_bytes)
            .is_ok_and(|size| size <= artifacts::report::DEFAULT_PREVIEW_BYTES_MAX)
        {
            database::queries::runs::artifact_payload(connection, &artifact).await?
        } else {
            None
        };
        let report = reproduce(project, run, &artifact, &resolved, payload.as_deref());
        signals.push(sentinel::finding::TestSignal::Crash {
            target: resolved.target_name,
            crash_kind: resolved.kind.as_str().to_owned(),
            commit: run.head_sha.to_string(),
            signature: resolved.signature,
            reproducer: report.inline_reproducer_script.unwrap_or(report.reproducer_command),
            regression_test: report.regression_test,
        });
    }
    assert_eq!(signals.len(), seen.len());
    assert!(signals.len() <= usize::from(database::queries::fuzz::PROJECT_CRASHES_MAX));
    Ok(CrashSignals { signals, incomplete })
}
