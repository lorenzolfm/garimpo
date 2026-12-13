use runner::Runner as _;
use std::io::Read as _;

const POLL_ITERATIONS_MAX: usize = 1_000_000;
const POLL_GRACE_SECONDS: u64 = 60;
const DIR_ENTRIES_MAX: usize = 100_000;
const LOG_READ_CHUNKS_MAX: usize = 1_024;
const LOG_CHUNK_BYTES: usize = 65_536;
const SPEC_FILE_BYTES_MAX: usize = 1024 * 1024;
const CRASH_ARTIFACT_BYTES_MAX: usize = artifacts::report::CRASH_PAYLOAD_BYTES_MAX;

const _: () = assert!(POLL_ITERATIONS_MAX > 0);
const _: () = assert!(DIR_ENTRIES_MAX > 0);
const _: () = assert!(LOG_READ_CHUNKS_MAX > 0);
const _: () = assert!(SPEC_FILE_BYTES_MAX > 0);
const _: () = assert!(CRASH_ARTIFACT_BYTES_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecordedCrash {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BatchExecutionReport {
    pub handle: String,
    pub state: runner::JobState,
    pub logs: String,
    pub corpus_dir: String,
    pub corpus_files: usize,
    pub crashes: Vec<RecordedCrash>,
    pub libfuzzer_report: Option<artifacts::libfuzzer::LibFuzzerReport>,
}

#[derive(Debug)]
pub enum BatchError {
    Runner(runner::RunnerError),
    Layout(artifacts::layout::PathError),
    Io { context: &'static str, source: std::io::Error },
    InvalidSpec(String),
    UnsafePath(String),
    LimitExceeded(&'static str),
    PollLimitExceeded,
}

impl std::fmt::Display for BatchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Runner(error) => std::fmt::Display::fmt(error, formatter),
            Self::Layout(error) => std::fmt::Display::fmt(error, formatter),
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::InvalidSpec(message) => write!(formatter, "invalid batch spec: {message}"),
            Self::UnsafePath(message) => write!(formatter, "unsafe batch artifact path: {message}"),
            Self::LimitExceeded(message) => write!(formatter, "batch limit exceeded: {message}"),
            Self::PollLimitExceeded => {
                formatter.write_str("batch job exceeded maximum poll iterations")
            },
        }
    }
}

impl std::error::Error for BatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Runner(error) => Some(error),
            Self::Layout(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            Self::InvalidSpec(_)
            | Self::UnsafePath(_)
            | Self::LimitExceeded(_)
            | Self::PollLimitExceeded => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchBackend {
    Kubernetes { namespace: String, node_name: String, pvc_name: String },
    Podman { binary: std::path::PathBuf },
    Local,
}

pub async fn run_batch_command(
    backend: &BatchBackend,
    spec_path: &std::path::Path,
    data_dir: &std::path::Path,
) -> Result<BatchExecutionReport, BatchError> {
    let raw = read_bounded_utf8_file(spec_path, SPEC_FILE_BYTES_MAX, "read batch spec file")?;
    let spec: runner::RunSpec =
        serde_json::from_str(&raw).map_err(|error| BatchError::InvalidSpec(error.to_string()))?;
    let poll_interval = std::time::Duration::from_millis(100);

    match backend {
        BatchBackend::Kubernetes { namespace, node_name, pvc_name } => {
            let mut config = runner::K8sRunnerConfig::default();
            config.namespace.clone_from(namespace);
            config.node_name.clone_from(node_name);
            config.pvc_name.clone_from(pvc_name);
            let client = runner::K8sClient::in_cluster(config).map_err(BatchError::Runner)?;
            execute_batch_job(&client, &spec, data_dir, poll_interval).await
        },
        BatchBackend::Podman { binary } => {
            let mut config = runner::PodmanRunnerConfig::new(data_dir.to_path_buf());
            config.binary.clone_from(binary);
            let podman = runner::PodmanRunner::new(config).map_err(BatchError::Runner)?;
            execute_batch_job(&podman, &spec, data_dir, poll_interval).await
        },
        BatchBackend::Local => {
            validate_spec_layout(&spec)?;
            let local_config = runner::LocalRunnerConfig::new(data_dir.to_path_buf());
            let local = runner::LocalRunner::new(local_config).map_err(BatchError::Runner)?;
            let handle = local.submit(&spec).await.map_err(BatchError::Runner)?;
            let job_dir = local.job_dir(&handle).await.map_err(BatchError::Runner)?;
            let job_data = job_dir.join("data");
            collect_after_submit(&local, &spec, handle, &job_data, poll_interval).await
        },
    }
}

fn validate_spec_layout(
    spec: &runner::RunSpec,
) -> Result<
    (
        artifacts::layout::RelativePath,
        artifacts::layout::RelativePath,
        artifacts::layout::RelativePath,
    ),
    BatchError,
> {
    let run_id_str = spec.run_id.to_string();
    let layout =
        artifacts::layout::Layout::for_project(&spec.project_slug).map_err(BatchError::Layout)?;
    let corpus_rel = layout.corpus_dir(&spec.target_name).map_err(BatchError::Layout)?;
    let crashes_rel = layout.crashes_dir(&run_id_str).map_err(BatchError::Layout)?;
    let reports_rel = layout.report_dir(&run_id_str).map_err(BatchError::Layout)?;
    Ok((corpus_rel, crashes_rel, reports_rel))
}

pub async fn execute_batch_job<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    data_root: &std::path::Path,
    poll_interval: std::time::Duration,
) -> Result<BatchExecutionReport, BatchError> {
    assert!(!poll_interval.is_zero());
    let (corpus_rel, crashes_rel, reports_rel) = validate_spec_layout(spec)?;

    for rel in [&corpus_rel, &crashes_rel, &reports_rel] {
        verify_no_symlink_components(data_root, rel.as_str())?;
        std::fs::create_dir_all(data_root.join(rel.as_str()))
            .map_err(|source| BatchError::Io { context: "create batch artifact dir", source })?;
    }

    let handle = backend.submit(spec).await.map_err(BatchError::Runner)?;
    collect_after_submit(backend, spec, handle, data_root, poll_interval).await
}

fn compute_poll_iterations_max(
    deadline_seconds: std::num::NonZeroU32,
    poll_interval: std::time::Duration,
) -> usize {
    assert!(!poll_interval.is_zero());
    let interval_ms = poll_interval.as_millis().max(1);
    let budget_ms =
        u128::from(u64::from(deadline_seconds.get()).saturating_add(POLL_GRACE_SECONDS))
            .saturating_mul(1_000);
    let needed = budget_ms.div_ceil(interval_ms);
    let capped = usize::try_from(needed).unwrap_or(POLL_ITERATIONS_MAX);
    capped.clamp(1, POLL_ITERATIONS_MAX)
}

async fn collect_after_submit<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    handle: runner::JobHandle,
    data_root: &std::path::Path,
    poll_interval: std::time::Duration,
) -> Result<BatchExecutionReport, BatchError> {
    assert!(!poll_interval.is_zero());
    let poll_limit = compute_poll_iterations_max(spec.deadline_seconds, poll_interval);
    let mut final_state = None;
    for _ in 0..poll_limit {
        let state = backend.poll(&handle).await.map_err(BatchError::Runner)?;
        if state.is_terminal() {
            final_state = Some(state);
            break;
        }
        tokio::time::sleep(poll_interval).await;
    }
    let Some(state) = final_state else {
        if let Err(cancel_error) = backend.cancel(&handle).await {
            return Err(BatchError::Runner(cancel_error));
        }
        return Err(BatchError::PollLimitExceeded);
    };

    let mut log_bytes = Vec::new();
    let mut offset = 0_u64;
    for _ in 0..LOG_READ_CHUNKS_MAX {
        let chunk = backend
            .read_logs(&handle, offset, LOG_CHUNK_BYTES)
            .await
            .map_err(BatchError::Runner)?;
        assert!(chunk.bytes.len() <= LOG_CHUNK_BYTES);
        if !chunk.bytes.is_empty() {
            assert!(chunk.next_offset >= offset);
            log_bytes.extend_from_slice(&chunk.bytes);
            offset = chunk.next_offset;
        }
        if chunk.complete || chunk.bytes.is_empty() {
            break;
        }
    }
    let logs = String::from_utf8_lossy(&log_bytes).into_owned();

    let (corpus_rel, crashes_rel, _reports_rel) = validate_spec_layout(spec)?;
    verify_no_symlink_components(data_root, corpus_rel.as_str())?;
    verify_no_symlink_components(data_root, crashes_rel.as_str())?;

    let corpus_path = data_root.join(corpus_rel.as_str());
    let corpus_files = count_regular_files(&corpus_path)?;
    let crashes = scan_crashes(data_root, &data_root.join(crashes_rel.as_str()))?;
    let libfuzzer_report = if spec.kind == runner::RunKind::Fuzz {
        Some(artifacts::libfuzzer::parse_log(&logs))
    } else {
        None
    };

    Ok(BatchExecutionReport {
        handle: handle.as_str().to_owned(),
        state,
        logs,
        corpus_dir: corpus_rel.as_str().to_owned(),
        corpus_files,
        crashes,
        libfuzzer_report,
    })
}

fn verify_no_symlink_components(
    data_root: &std::path::Path,
    relative_path: &str,
) -> Result<(), BatchError> {
    let mut current = data_root.to_path_buf();
    for component in relative_path.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(BatchError::UnsafePath(format!(
                "invalid relative path component in {relative_path:?}"
            )));
        }
        current.push(component);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(BatchError::UnsafePath(format!(
                        "refusing symlink component at {}",
                        current.display()
                    )));
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(BatchError::Io { context: "inspect batch artifact path", source });
            },
        }
    }
    Ok(())
}

fn read_bounded_utf8_file(
    path: &std::path::Path,
    max_bytes: usize,
    context: &'static str,
) -> Result<String, BatchError> {
    assert!(max_bytes > 0);
    let file = std::fs::File::open(path).map_err(|source| BatchError::Io { context, source })?;
    let cap = u64::try_from(max_bytes.saturating_add(1)).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes).map_err(|source| BatchError::Io { context, source })?;
    if bytes.len() > max_bytes {
        return Err(BatchError::LimitExceeded("batch spec file exceeds size limit"));
    }
    String::from_utf8(bytes)
        .map_err(|error| BatchError::InvalidSpec(format!("batch spec is not UTF-8: {error}")))
}

fn read_bounded_regular_file(
    path: &std::path::Path,
    max_bytes: usize,
    context: &'static str,
) -> Result<Vec<u8>, BatchError> {
    assert!(max_bytes > 0);
    let lstat =
        std::fs::symlink_metadata(path).map_err(|source| BatchError::Io { context, source })?;
    if lstat.file_type().is_symlink() || !lstat.file_type().is_file() {
        return Err(BatchError::UnsafePath(format!(
            "refusing non-regular or symlink file at {}",
            path.display()
        )));
    }
    let max_u64 = u64::try_from(max_bytes).unwrap_or(u64::MAX);
    if lstat.len() > max_u64 {
        return Err(BatchError::LimitExceeded("crash artifact exceeds maximum byte size"));
    }
    let file = std::fs::File::open(path).map_err(|source| BatchError::Io { context, source })?;
    let fstat = file.metadata().map_err(|source| BatchError::Io { context, source })?;
    if !fstat.file_type().is_file() {
        return Err(BatchError::UnsafePath(format!(
            "opened path is not a regular file: {}",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if lstat.dev() != fstat.dev() || lstat.ino() != fstat.ino() {
            return Err(BatchError::UnsafePath(format!(
                "file identity changed while opening {}",
                path.display()
            )));
        }
    }
    let cap = u64::try_from(max_bytes.saturating_add(1)).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes).map_err(|source| BatchError::Io { context, source })?;
    if bytes.len() > max_bytes {
        return Err(BatchError::LimitExceeded("crash artifact exceeds maximum byte size"));
    }
    Ok(bytes)
}

fn count_regular_files(dir: &std::path::Path) -> Result<usize, BatchError> {
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(BatchError::UnsafePath(format!(
                    "corpus path is not a regular directory: {}",
                    dir.display()
                )));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(source) => {
            return Err(BatchError::Io { context: "stat corpus directory", source });
        },
    }
    let mut count = 0_usize;
    let mut entries = std::fs::read_dir(dir)
        .map_err(|source| BatchError::Io { context: "read corpus directory", source })?;
    for _ in 0..DIR_ENTRIES_MAX {
        let Some(entry) = entries.next() else {
            return Ok(count);
        };
        let entry =
            entry.map_err(|source| BatchError::Io { context: "read corpus entry", source })?;
        let file_type = entry
            .file_type()
            .map_err(|source| BatchError::Io { context: "stat corpus entry", source })?;
        if file_type.is_file() {
            count = count.saturating_add(1);
        }
    }
    if entries.next().is_some() {
        return Err(BatchError::LimitExceeded("corpus directory entry count exceeds maximum"));
    }
    Ok(count)
}

fn scan_crashes(
    data_root: &std::path::Path,
    crashes_dir: &std::path::Path,
) -> Result<Vec<RecordedCrash>, BatchError> {
    match std::fs::symlink_metadata(crashes_dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(BatchError::UnsafePath(format!(
                    "crashes path is not a regular directory: {}",
                    crashes_dir.display()
                )));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(BatchError::Io { context: "stat crashes directory", source });
        },
    }
    let mut crashes: Vec<RecordedCrash> = Vec::new();
    let mut entries = std::fs::read_dir(crashes_dir)
        .map_err(|source| BatchError::Io { context: "read crashes directory", source })?;
    for _ in 0..DIR_ENTRIES_MAX {
        let Some(entry) = entries.next() else {
            crashes.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
            return Ok(crashes);
        };
        let entry =
            entry.map_err(|source| BatchError::Io { context: "read crash entry", source })?;
        let file_type = entry
            .file_type()
            .map_err(|source| BatchError::Io { context: "stat crash entry", source })?;
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let rel_path = path.strip_prefix(data_root).map_err(|error| {
            BatchError::UnsafePath(format!("crash path escaped data root: {error}"))
        })?;
        let Some(rel) = rel_path.to_str() else {
            return Err(BatchError::UnsafePath("crash path is not valid UTF-8".to_owned()));
        };
        let relative_path =
            artifacts::layout::RelativePath::parse(rel).map_err(BatchError::Layout)?;
        let bytes =
            read_bounded_regular_file(&path, CRASH_ARTIFACT_BYTES_MAX, "read crash artifact")?;
        let sha256_hex = artifacts::layout::Sha256Hex::digest(&bytes).as_str().to_owned();
        let size_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        crashes.push(RecordedCrash {
            relative_path: relative_path.as_str().to_owned(),
            size_bytes,
            sha256_hex,
        });
    }
    if entries.next().is_some() {
        return Err(BatchError::LimitExceeded("crashes directory entry count exceeds maximum"));
    }
    crashes.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(crashes)
}
