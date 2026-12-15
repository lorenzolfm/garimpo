use runner::Runner as _;
use std::io::Read as _;

const POLL_ITERATIONS_MAX: usize = 1_000_000;
const POLL_GRACE_SECONDS: u64 = 60;
pub const DEFAULT_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);
pub const K8S_POLL_MAX_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);
const K8S_POLL_BACKOFF_MULTIPLIER: u32 = 2;
const DIR_ENTRIES_MAX: usize = 100_000;
const LOG_READ_CHUNKS_MAX: usize = 1_024;
const LOG_CHUNK_BYTES: usize = 65_536;
const SPEC_FILE_BYTES_MAX: usize = 1024 * 1024;
const CRASH_ARTIFACT_BYTES_MAX: usize = artifacts::report::CRASH_PAYLOAD_BYTES_MAX;

const _: () = assert!(POLL_ITERATIONS_MAX > 0);
const _: () = assert!(!DEFAULT_POLL_INTERVAL.is_zero());
const _: () = assert!(K8S_POLL_MAX_INTERVAL.as_nanos() >= DEFAULT_POLL_INTERVAL.as_nanos());
const _: () = assert!(K8S_POLL_BACKOFF_MULTIPLIER >= 1);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollSchedule {
    initial: std::time::Duration,
    max: std::time::Duration,
    multiplier: u32,
}

impl PollSchedule {
    #[must_use]
    pub const fn fixed(interval: std::time::Duration) -> Self {
        assert!(!interval.is_zero());
        Self { initial: interval, max: interval, multiplier: 1 }
    }

    #[must_use]
    pub const fn exponential(
        initial: std::time::Duration,
        max: std::time::Duration,
        multiplier: u32,
    ) -> Self {
        assert!(!initial.is_zero());
        assert!(max.as_nanos() >= initial.as_nanos());
        assert!(multiplier >= 1);
        Self { initial, max, multiplier }
    }

    #[must_use]
    pub const fn kubernetes_default() -> Self {
        Self::exponential(DEFAULT_POLL_INTERVAL, K8S_POLL_MAX_INTERVAL, K8S_POLL_BACKOFF_MULTIPLIER)
    }

    #[must_use]
    pub const fn for_backend(backend: &BatchBackend) -> Self {
        match backend {
            BatchBackend::Kubernetes { .. } | BatchBackend::Podman { .. } => {
                Self::kubernetes_default()
            },
            BatchBackend::Local => Self::fixed(DEFAULT_POLL_INTERVAL),
        }
    }

    #[must_use]
    pub const fn initial_interval(self) -> std::time::Duration {
        self.initial
    }

    #[must_use]
    pub const fn max_interval(self) -> std::time::Duration {
        self.max
    }

    #[must_use]
    pub fn next_interval(self, current: std::time::Duration) -> std::time::Duration {
        current.saturating_mul(self.multiplier).min(self.max)
    }
}

pub async fn run_batch_command(
    backend: &BatchBackend,
    spec_path: &std::path::Path,
    data_dir: &std::path::Path,
) -> Result<BatchExecutionReport, BatchError> {
    let raw = read_bounded_utf8_file(spec_path, SPEC_FILE_BYTES_MAX, "read batch spec file")?;
    let spec: runner::RunSpec =
        serde_json::from_str(&raw).map_err(|error| BatchError::InvalidSpec(error.to_string()))?;
    let schedule = PollSchedule::for_backend(backend);

    match backend {
        BatchBackend::Kubernetes { namespace, node_name, pvc_name } => {
            let mut config = runner::K8sRunnerConfig::default();
            config.namespace.clone_from(namespace);
            config.node_name.clone_from(node_name);
            config.pvc_name.clone_from(pvc_name);
            let client = runner::K8sClient::in_cluster(config).map_err(BatchError::Runner)?;
            execute_batch_job_with_schedule(&client, &spec, data_dir, schedule).await
        },
        BatchBackend::Podman { binary } => {
            let mut config = runner::PodmanRunnerConfig::new(data_dir.to_path_buf());
            config.binary.clone_from(binary);
            let podman = runner::PodmanRunner::new(config).map_err(BatchError::Runner)?;
            execute_batch_job_with_schedule(&podman, &spec, data_dir, schedule).await
        },
        BatchBackend::Local => {
            validate_spec_layout(&spec)?;
            let local_config = runner::LocalRunnerConfig::new(data_dir.to_path_buf());
            let local = runner::LocalRunner::new(local_config).map_err(BatchError::Runner)?;
            let handle = local.submit(&spec).await.map_err(BatchError::Runner)?;
            let job_dir = local.job_dir(&handle).await.map_err(BatchError::Runner)?;
            let job_data = job_dir.join("data");
            collect_after_submit(&local, &spec, handle, &job_data, schedule).await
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
    execute_batch_job_with_schedule(backend, spec, data_root, PollSchedule::fixed(poll_interval))
        .await
}

pub async fn execute_batch_job_with_schedule<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    data_root: &std::path::Path,
    schedule: PollSchedule,
) -> Result<BatchExecutionReport, BatchError> {
    assert!(!schedule.initial.is_zero());
    assert!(schedule.max >= schedule.initial);
    assert!(schedule.multiplier >= 1);
    let (corpus_rel, crashes_rel, reports_rel) = validate_spec_layout(spec)?;

    for rel in [&corpus_rel, &crashes_rel, &reports_rel] {
        verify_no_symlink_components(data_root, rel.as_str())?;
        std::fs::create_dir_all(data_root.join(rel.as_str()))
            .map_err(|source| BatchError::Io { context: "create batch artifact dir", source })?;
    }

    let handle = backend.submit(spec).await.map_err(BatchError::Runner)?;
    collect_after_submit(backend, spec, handle, data_root, schedule).await
}

async fn collect_after_submit<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    handle: runner::JobHandle,
    data_root: &std::path::Path,
    schedule: PollSchedule,
) -> Result<BatchExecutionReport, BatchError> {
    assert!(!schedule.initial.is_zero());
    assert!(schedule.max >= schedule.initial);
    assert!(schedule.multiplier >= 1);
    let budget = std::time::Duration::from_secs(
        u64::from(spec.deadline_seconds.get()).saturating_add(POLL_GRACE_SECONDS),
    );
    let poll_deadline = tokio::time::Instant::now() + budget;
    let mut current_interval = schedule.initial;
    let mut final_state = None;
    for _ in 0..POLL_ITERATIONS_MAX {
        let state = backend.poll(&handle).await.map_err(BatchError::Runner)?;
        if state.is_terminal() {
            final_state = Some(state);
            break;
        }
        let now = tokio::time::Instant::now();
        let Some(remaining) = poll_deadline.checked_duration_since(now) else {
            break;
        };
        if remaining.is_zero() {
            break;
        }
        let sleep_for = current_interval.min(remaining);
        tokio::time::sleep_until(now + sleep_for).await;
        current_interval = schedule.next_interval(current_interval);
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

#[cfg(test)]
mod tests {
    struct TimedMockRunner {
        started_at: tokio::time::Instant,
        complete_after: Option<std::time::Duration>,
        poll_times: std::sync::Mutex<Vec<tokio::time::Instant>>,
        cancelled: std::sync::atomic::AtomicBool,
    }

    impl TimedMockRunner {
        fn new(complete_after: Option<std::time::Duration>) -> Self {
            Self {
                started_at: tokio::time::Instant::now(),
                complete_after,
                poll_times: std::sync::Mutex::new(Vec::new()),
                cancelled: std::sync::atomic::AtomicBool::new(false),
            }
        }

        fn poll_times(&self) -> Vec<tokio::time::Instant> {
            self.poll_times.lock().unwrap().clone()
        }

        fn was_cancelled(&self) -> bool {
            self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl runner::Runner for TimedMockRunner {
        fn submit<'life0, 'life1, 'async_trait>(
            &'life0 self,
            spec: &'life1 runner::RunSpec,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<runner::JobHandle, runner::RunnerError>>
                    + Send
                    + 'async_trait,
            >,
        >
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            let handle = runner::JobHandle::for_run(spec.run_id);
            Box::pin(async move { Ok(handle) })
        }

        fn poll<'life0, 'life1, 'async_trait>(
            &'life0 self,
            _handle: &'life1 runner::JobHandle,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<runner::JobState, runner::RunnerError>>
                    + Send
                    + 'async_trait,
            >,
        >
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                let now = tokio::time::Instant::now();
                self.poll_times.lock().unwrap().push(now);
                if let Some(after) = self.complete_after
                    && now.saturating_duration_since(self.started_at) >= after
                {
                    return Ok(runner::JobState::Succeeded);
                }
                Ok(runner::JobState::Running)
            })
        }

        fn cancel<'life0, 'life1, 'async_trait>(
            &'life0 self,
            _handle: &'life1 runner::JobHandle,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<(), runner::RunnerError>>
                    + Send
                    + 'async_trait,
            >,
        >
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                self.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            })
        }

        fn read_logs<'life0, 'life1, 'async_trait>(
            &'life0 self,
            _handle: &'life1 runner::JobHandle,
            offset: u64,
            _max_bytes: usize,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<runner::LogChunk, runner::RunnerError>>
                    + Send
                    + 'async_trait,
            >,
        >
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                Ok(runner::LogChunk { bytes: Vec::new(), next_offset: offset, complete: true })
            })
        }
    }

    fn sample_spec(deadline_seconds: u32) -> runner::RunSpec {
        runner::RunSpec {
            run_id: uuid::Uuid::new_v4(),
            project_slug: "elo".to_owned(),
            target_name: "cbor_reader".to_owned(),
            kind: runner::RunKind::Fuzz,
            image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
            command: vec!["/bin/true".to_owned()],
            args: Vec::new(),
            env: std::collections::BTreeMap::new(),
            commit_ref: "main".to_owned(),
            cpu_millicores: std::num::NonZeroU32::new(1_000).unwrap(),
            memory_mib: std::num::NonZeroU32::new(512).unwrap(),
            deadline_seconds: std::num::NonZeroU32::new(deadline_seconds).unwrap(),
            data_mount_path: "/data".to_owned(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn active_job_polling_reduces_60_second_polls_with_adaptive_backoff() {
        let dir = std::env::temp_dir()
            .join(format!("garimpo-worker-backoff-bench-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let spec = sample_spec(120);
        let run_duration = std::time::Duration::from_secs(60);

        let fixed_runner = TimedMockRunner::new(Some(run_duration));
        let fixed_report = crate::batch::execute_batch_job_with_schedule(
            &fixed_runner,
            &spec,
            &dir,
            crate::batch::PollSchedule::fixed(crate::batch::DEFAULT_POLL_INTERVAL),
        )
        .await
        .unwrap();
        assert_eq!(fixed_report.state, runner::JobState::Succeeded);
        let baseline_polls = fixed_runner.poll_times().len();

        let k8s_backend = crate::batch::BatchBackend::Kubernetes {
            namespace: "garimpo".to_owned(),
            node_name: "homelab-2".to_owned(),
            pvc_name: "garimpo-data".to_owned(),
        };
        let k8s_runner = TimedMockRunner::new(Some(run_duration));
        let k8s_report = crate::batch::execute_batch_job_with_schedule(
            &k8s_runner,
            &spec,
            &dir,
            crate::batch::PollSchedule::for_backend(&k8s_backend),
        )
        .await
        .unwrap();
        assert_eq!(k8s_report.state, runner::JobState::Succeeded);
        let adaptive_polls = k8s_runner.poll_times().len();

        assert_eq!(baseline_polls, 601);
        assert_eq!(adaptive_polls, 35);
        assert!(adaptive_polls * 10 <= baseline_polls);

        drop(std::fs::remove_dir_all(&dir));
    }

    #[tokio::test(start_paused = true)]
    async fn kubernetes_backoff_caps_at_two_seconds_and_enforces_exact_deadline_grace_window() {
        let local_schedule =
            crate::batch::PollSchedule::for_backend(&crate::batch::BatchBackend::Local);
        assert_eq!(local_schedule.initial_interval(), std::time::Duration::from_millis(100));
        assert_eq!(local_schedule.max_interval(), std::time::Duration::from_millis(100));
        assert_eq!(
            local_schedule.next_interval(std::time::Duration::from_millis(100)),
            std::time::Duration::from_millis(100),
        );

        let podman_schedule =
            crate::batch::PollSchedule::for_backend(&crate::batch::BatchBackend::Podman {
                binary: std::path::PathBuf::from("podman"),
            });
        assert_eq!(podman_schedule.initial_interval(), std::time::Duration::from_millis(100));
        assert_eq!(podman_schedule.max_interval(), std::time::Duration::from_secs(2));
        assert_ne!(podman_schedule, local_schedule);

        let k8s_schedule =
            crate::batch::PollSchedule::for_backend(&crate::batch::BatchBackend::Kubernetes {
                namespace: "garimpo".to_owned(),
                node_name: "homelab-2".to_owned(),
                pvc_name: "garimpo-data".to_owned(),
            });
        assert_eq!(k8s_schedule.initial_interval(), std::time::Duration::from_millis(100));
        assert_eq!(k8s_schedule.max_interval(), std::time::Duration::from_secs(2));
        assert_eq!(podman_schedule, k8s_schedule);

        let dir = std::env::temp_dir()
            .join(format!("garimpo-worker-backoff-deadline-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let spec = sample_spec(10);
        let expected_budget = std::time::Duration::from_secs(10 + crate::batch::POLL_GRACE_SECONDS);

        let started_at = tokio::time::Instant::now();
        let mock_runner = TimedMockRunner::new(None);
        let err =
            crate::batch::execute_batch_job_with_schedule(&mock_runner, &spec, &dir, k8s_schedule)
                .await
                .unwrap_err();
        assert!(matches!(err, crate::batch::BatchError::PollLimitExceeded), "{err:?}");
        assert!(mock_runner.was_cancelled());

        let elapsed = tokio::time::Instant::now().saturating_duration_since(started_at);
        assert_eq!(elapsed, expected_budget);

        let poll_times = mock_runner.poll_times();
        let deltas: Vec<std::time::Duration> =
            poll_times.windows(2).map(|pair| pair[1].saturating_duration_since(pair[0])).collect();
        assert!(deltas.len() >= 7);
        assert_eq!(
            &deltas[..7],
            &[
                std::time::Duration::from_millis(100),
                std::time::Duration::from_millis(200),
                std::time::Duration::from_millis(400),
                std::time::Duration::from_millis(800),
                std::time::Duration::from_millis(1_600),
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(2),
            ],
        );
        for delta in &deltas {
            assert!(*delta <= std::time::Duration::from_secs(2));
        }

        drop(std::fs::remove_dir_all(&dir));
    }

    #[tokio::test(start_paused = true)]
    async fn podman_backoff_reduces_60_second_polls_and_enforces_exact_deadline_grace_window() {
        let dir = std::env::temp_dir()
            .join(format!("garimpo-worker-podman-backoff-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let podman_backend =
            crate::batch::BatchBackend::Podman { binary: std::path::PathBuf::from("podman") };
        let podman_schedule = crate::batch::PollSchedule::for_backend(&podman_backend);

        let run_spec = sample_spec(120);
        let run_duration = std::time::Duration::from_secs(60);

        let fixed_runner = TimedMockRunner::new(Some(run_duration));
        let fixed_report = crate::batch::execute_batch_job_with_schedule(
            &fixed_runner,
            &run_spec,
            &dir,
            crate::batch::PollSchedule::fixed(crate::batch::DEFAULT_POLL_INTERVAL),
        )
        .await
        .unwrap();
        assert_eq!(fixed_report.state, runner::JobState::Succeeded);
        let baseline_polls = fixed_runner.poll_times().len();

        let podman_runner = TimedMockRunner::new(Some(run_duration));
        let podman_report = crate::batch::execute_batch_job_with_schedule(
            &podman_runner,
            &run_spec,
            &dir,
            podman_schedule,
        )
        .await
        .unwrap();
        assert_eq!(podman_report.state, runner::JobState::Succeeded);
        let adaptive_polls = podman_runner.poll_times().len();

        assert_eq!(baseline_polls, 601);
        assert_eq!(adaptive_polls, 35);
        assert!(adaptive_polls * 10 <= baseline_polls);

        let overdue_spec = sample_spec(10);
        let expected_budget = std::time::Duration::from_secs(10 + crate::batch::POLL_GRACE_SECONDS);
        let started_at = tokio::time::Instant::now();
        let overdue_runner = TimedMockRunner::new(None);
        let err = crate::batch::execute_batch_job_with_schedule(
            &overdue_runner,
            &overdue_spec,
            &dir,
            podman_schedule,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, crate::batch::BatchError::PollLimitExceeded), "{err:?}");
        assert!(overdue_runner.was_cancelled());

        let elapsed = tokio::time::Instant::now().saturating_duration_since(started_at);
        assert_eq!(elapsed, expected_budget);

        let poll_times = overdue_runner.poll_times();
        let deltas: Vec<std::time::Duration> =
            poll_times.windows(2).map(|pair| pair[1].saturating_duration_since(pair[0])).collect();
        assert!(deltas.len() >= 7);
        assert_eq!(
            &deltas[..7],
            &[
                std::time::Duration::from_millis(100),
                std::time::Duration::from_millis(200),
                std::time::Duration::from_millis(400),
                std::time::Duration::from_millis(800),
                std::time::Duration::from_millis(1_600),
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(2),
            ],
        );
        for delta in &deltas {
            assert!(*delta <= std::time::Duration::from_secs(2));
        }

        drop(std::fs::remove_dir_all(&dir));
    }
}
