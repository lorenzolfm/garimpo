use runner::Runner as _;

const POLL_ITERATIONS_MAX: usize = 100_000;
const DIR_ENTRIES_MAX: usize = 100_000;
const LOG_READ_CHUNKS_MAX: usize = 1_024;
const LOG_CHUNK_BYTES: usize = 65_536;

const _: () = assert!(POLL_ITERATIONS_MAX > 0);
const _: () = assert!(DIR_ENTRIES_MAX > 0);
const _: () = assert!(LOG_READ_CHUNKS_MAX > 0);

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
    PollLimitExceeded,
}

impl std::fmt::Display for BatchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Runner(error) => std::fmt::Display::fmt(error, formatter),
            Self::Layout(error) => std::fmt::Display::fmt(error, formatter),
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::InvalidSpec(message) => write!(formatter, "invalid batch spec: {message}"),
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
            Self::InvalidSpec(_) | Self::PollLimitExceeded => None,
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
    let raw = std::fs::read_to_string(spec_path)
        .map_err(|source| BatchError::Io { context: "read batch spec file", source })?;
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
            let local_config = runner::LocalRunnerConfig::new(data_dir.to_path_buf());
            let local = runner::LocalRunner::new(local_config).map_err(BatchError::Runner)?;
            let handle = local.submit(&spec).await.map_err(BatchError::Runner)?;
            let job_dir = local.job_dir(&handle).await.map_err(BatchError::Runner)?;
            let job_data = job_dir.join("data");
            collect_after_submit(&local, &spec, handle, &job_data, poll_interval).await
        },
    }
}

pub async fn execute_batch_job<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    data_root: &std::path::Path,
    poll_interval: std::time::Duration,
) -> Result<BatchExecutionReport, BatchError> {
    let run_id_str = spec.run_id.to_string();
    let layout =
        artifacts::layout::Layout::for_project(&spec.project_slug).map_err(BatchError::Layout)?;
    let corpus_rel = layout.corpus_dir(&spec.target_name).map_err(BatchError::Layout)?;
    let crashes_rel = layout.crashes_dir(&run_id_str).map_err(BatchError::Layout)?;
    let reports_rel = layout.report_dir(&run_id_str).map_err(BatchError::Layout)?;

    for rel in [&corpus_rel, &crashes_rel, &reports_rel] {
        std::fs::create_dir_all(data_root.join(rel.as_str()))
            .map_err(|source| BatchError::Io { context: "create batch artifact dir", source })?;
    }

    let handle = backend.submit(spec).await.map_err(BatchError::Runner)?;
    collect_after_submit(backend, spec, handle, data_root, poll_interval).await
}

async fn collect_after_submit<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    handle: runner::JobHandle,
    data_root: &std::path::Path,
    poll_interval: std::time::Duration,
) -> Result<BatchExecutionReport, BatchError> {
    let mut final_state = None;
    for _ in 0..POLL_ITERATIONS_MAX {
        let state = backend.poll(&handle).await.map_err(BatchError::Runner)?;
        if state.is_terminal() {
            final_state = Some(state);
            break;
        }
        tokio::time::sleep(poll_interval).await;
    }
    let Some(state) = final_state else {
        return Err(BatchError::PollLimitExceeded);
    };

    let mut log_bytes = Vec::new();
    let mut offset = 0_u64;
    for _ in 0..LOG_READ_CHUNKS_MAX {
        let chunk = backend
            .read_logs(&handle, offset, LOG_CHUNK_BYTES)
            .await
            .map_err(BatchError::Runner)?;
        if !chunk.bytes.is_empty() {
            log_bytes.extend_from_slice(&chunk.bytes);
            offset = chunk.next_offset;
        }
        if chunk.complete || chunk.bytes.is_empty() {
            break;
        }
    }
    let logs = String::from_utf8_lossy(&log_bytes).into_owned();

    let run_id_str = spec.run_id.to_string();
    let layout =
        artifacts::layout::Layout::for_project(&spec.project_slug).map_err(BatchError::Layout)?;
    let corpus_rel = layout.corpus_dir(&spec.target_name).map_err(BatchError::Layout)?;
    let crashes_rel = layout.crashes_dir(&run_id_str).map_err(BatchError::Layout)?;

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

fn count_regular_files(dir: &std::path::Path) -> Result<usize, BatchError> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut count = 0_usize;
    let entries = std::fs::read_dir(dir)
        .map_err(|source| BatchError::Io { context: "read corpus directory", source })?;
    for entry in entries.take(DIR_ENTRIES_MAX) {
        let entry =
            entry.map_err(|source| BatchError::Io { context: "read corpus entry", source })?;
        let file_type = entry
            .file_type()
            .map_err(|source| BatchError::Io { context: "stat corpus entry", source })?;
        if file_type.is_file() {
            count = count.saturating_add(1);
        }
    }
    Ok(count)
}

fn scan_crashes(
    data_root: &std::path::Path,
    crashes_dir: &std::path::Path,
) -> Result<Vec<RecordedCrash>, BatchError> {
    if !crashes_dir.exists() {
        return Ok(Vec::new());
    }
    let mut crashes = Vec::new();
    let entries = std::fs::read_dir(crashes_dir)
        .map_err(|source| BatchError::Io { context: "read crashes directory", source })?;
    for entry in entries.take(DIR_ENTRIES_MAX) {
        let entry =
            entry.map_err(|source| BatchError::Io { context: "read crash entry", source })?;
        let file_type = entry
            .file_type()
            .map_err(|source| BatchError::Io { context: "stat crash entry", source })?;
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let bytes = std::fs::read(&path)
            .map_err(|source| BatchError::Io { context: "read crash artifact", source })?;
        let rel = path.strip_prefix(data_root).ok().and_then(std::path::Path::to_str).unwrap_or("");
        let relative_path =
            artifacts::layout::RelativePath::parse(rel).map_err(BatchError::Layout)?;
        let sha256_hex = artifacts::layout::Sha256Hex::digest(&bytes).as_str().to_owned();
        let size_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        crashes.push(RecordedCrash {
            relative_path: relative_path.as_str().to_owned(),
            size_bytes,
            sha256_hex,
        });
    }
    crashes.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(crashes)
}
