use runner::Runner as _;
use sha2::Digest as _;
use std::io::Read as _;

const POLL_ITERATIONS_MAX: usize = 1_000_000;
const POLL_GRACE_EXTRA_SECONDS: u32 = 60;
const POLL_GRACE_SECONDS: u32 =
    runner::k8s_manifest::ACTIVE_DEADLINE_GRACE_SECONDS + POLL_GRACE_EXTRA_SECONDS;
pub const DEFAULT_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);
const ADAPTIVE_POLL_SCHEDULE: PollSchedule =
    PollSchedule::exponential(DEFAULT_POLL_INTERVAL, std::time::Duration::from_secs(2), 2);
const RETRY_SCHEDULE: PollSchedule = PollSchedule::exponential(
    std::time::Duration::from_secs(1),
    std::time::Duration::from_secs(30),
    2,
);
const OUTAGE_MAX: std::time::Duration = std::time::Duration::from_mins(5);
const START_GRACE: std::time::Duration = std::time::Duration::from_secs(1)
    .saturating_mul(runner::k8s_manifest::ACTIVE_DEADLINE_GRACE_SECONDS);
pub const DIR_ENTRIES_MAX: usize = 100_000;
const LOG_READ_CHUNKS_MAX: usize = 1_024;
const LOG_CHUNK_BYTES: usize = 65_536;
const PARSED_LOG_BYTES_MAX: usize = 2 * 1024 * 1024;
const PARSED_LOG_HEAD_BYTES_MAX: usize = 256 * 1024;
const PARSED_LOG_TRUNCATION_MARKER: &[u8] = b"\n... [truncated] ...\n";
const SPEC_FILE_BYTES_MAX: usize = 1024 * 1024;
const CRASH_ARTIFACT_BYTES_MAX: usize = artifacts::report::CRASH_PAYLOAD_BYTES_MAX;
const CRASH_ARTIFACTS_PER_JOB_MAX: usize = 60;
const CRASH_TOTAL_PAYLOAD_BYTES_MAX: usize = 64 * 1024 * 1024;
const ABANDON_LOG_DRAIN_CHUNKS_MAX: usize = 16;

const _: () = assert!(POLL_ITERATIONS_MAX > 0);
const _: () = assert!(
    POLL_GRACE_SECONDS
        >= runner::k8s_manifest::ACTIVE_DEADLINE_GRACE_SECONDS
            + runner::k8s_manifest::DEFAULT_TERMINATION_GRACE_PERIOD_SECONDS
);
const _: () = assert!(!DEFAULT_POLL_INTERVAL.is_zero());
const _: () = assert!(
    OUTAGE_MAX.as_secs() > runner::k8s_client::DEFAULT_REQUEST_TIMEOUT.as_secs(),
    "one unanswered request must leave time to ask again"
);
const _: () = assert!(DIR_ENTRIES_MAX > 0);
const _: () = assert!(LOG_READ_CHUNKS_MAX > 0);
const _: () = assert!(PARSED_LOG_BYTES_MAX > 0);
const _: () =
    assert!(PARSED_LOG_HEAD_BYTES_MAX + PARSED_LOG_TRUNCATION_MARKER.len() < PARSED_LOG_BYTES_MAX);
const _: () = assert!(SPEC_FILE_BYTES_MAX > 0);
const _: () = assert!(CRASH_ARTIFACT_BYTES_MAX > 0);
const _: () = assert!(CRASH_ARTIFACTS_PER_JOB_MAX > 0);
const _: () = assert!(CRASH_TOTAL_PAYLOAD_BYTES_MAX >= CRASH_ARTIFACT_BYTES_MAX);
const _: () = assert!(ABANDON_LOG_DRAIN_CHUNKS_MAX > 0);

#[must_use]
fn poll_budget(deadline_seconds: std::num::NonZeroU32) -> std::time::Duration {
    let deadline = u64::from(deadline_seconds.get());
    let total_seconds = deadline.saturating_add(u64::from(POLL_GRACE_SECONDS));
    assert!(total_seconds > deadline);
    assert!(
        total_seconds
            >= deadline
                .saturating_add(u64::from(runner::k8s_manifest::ACTIVE_DEADLINE_GRACE_SECONDS))
                .saturating_add(u64::from(
                    runner::k8s_manifest::DEFAULT_TERMINATION_GRACE_PERIOD_SECONDS
                ))
    );
    std::time::Duration::from_secs(total_seconds)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecordedCrash {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedCrash {
    pub relative_path: String,
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: [u8; 32],
    pub sha256_hex: String,
    pub kind: artifacts::libfuzzer::CrashKind,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CorpusScan {
    pub files: usize,
    pub total_bytes: u64,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeExecutionOutcome {
    pub handle: String,
    pub state: runner::JobState,
    pub stopped_by: Option<crate::process::StopCause>,
    pub logs: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamedBatchReport {
    pub handle: String,
    pub state: runner::JobState,
    pub stopped_by: Option<crate::process::StopCause>,
    pub logs: String,
    pub corpus_dir: String,
    pub corpus_files: usize,
    pub corpus_total_bytes: u64,
    pub corpus_scan_truncated: bool,
    pub crashes: Vec<CollectedCrash>,
    pub libfuzzer_report: Option<artifacts::libfuzzer::LibFuzzerReport>,
}

pub enum BatchRunner {
    Kubernetes(runner::K8sClient),
    Podman(runner::PodmanRunner),
    Local(runner::LocalRunner),
}

impl BatchRunner {
    pub fn from_backend(
        batch: &crate::options::BatchConfig,
        local_jobs_dir: &std::path::Path,
    ) -> Result<Self, BatchError> {
        let budget = runner::ResourceBudget {
            max_cpu_millicores: batch.max_cpu_millicores,
            max_memory_mib: batch.max_memory_mib,
            ..runner::ResourceBudget::default()
        };
        match &batch.backend {
            BatchBackend::Kubernetes { namespace, node_name, pvc_name, image_pull_secrets } => {
                let mut config = k8s_config(namespace, node_name, pvc_name, image_pull_secrets);
                config.budget = budget;
                let client = runner::K8sClient::in_cluster(config).map_err(BatchError::Runner)?;
                Ok(Self::Kubernetes(client))
            },
            BatchBackend::Podman { binary } => {
                let mut config = runner::PodmanRunnerConfig::new(batch.data_dir.clone());
                config.binary.clone_from(binary);
                config.budget = budget;
                let podman = runner::PodmanRunner::new(config).map_err(BatchError::Runner)?;
                Ok(Self::Podman(podman))
            },
            BatchBackend::Local => {
                let mut config = runner::LocalRunnerConfig::new(local_jobs_dir.to_path_buf());
                config.shared_data_dir = Some(batch.data_dir.clone());
                config.budget = budget;
                let local = runner::LocalRunner::new(config).map_err(BatchError::Runner)?;
                Ok(Self::Local(local))
            },
        }
    }

    pub async fn execute_leased(
        &self,
        spec: &runner::RunSpec,
        data_root: &std::path::Path,
        schedule: PollSchedule,
        logs: &crate::upload::Sender,
        stopper: &mut crate::process::Stopper,
    ) -> Result<StreamedBatchReport, BatchError> {
        match self {
            Self::Kubernetes(client) => {
                execute_leased_batch_job(client, spec, data_root, schedule, logs, stopper).await
            },
            Self::Podman(podman) => {
                execute_leased_batch_job(podman, spec, data_root, schedule, logs, stopper).await
            },
            Self::Local(local) => {
                execute_leased_batch_job(local, spec, data_root, schedule, logs, stopper).await
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BatchExecutionReport {
    pub handle: String,
    pub state: runner::JobState,
    pub logs: String,
    pub corpus_dir: String,
    pub corpus_files: usize,
    #[serde(default)]
    pub corpus_scan_truncated: bool,
    pub crashes: Vec<RecordedCrash>,
    pub libfuzzer_report: Option<artifacts::libfuzzer::LibFuzzerReport>,
}

#[derive(Debug)]
pub enum BatchError {
    Runner(runner::RunnerError),
    Layout(artifacts::layout::PathError),
    Io { context: &'static str, source: std::io::Error },
    InvalidSpec(String),
    InvalidMutationReport(String),
    UnsafePath(String),
    LimitExceeded(&'static str),
    PollLimitExceeded,
    NeverStarted(runner::StartBlock),
}

impl std::fmt::Display for BatchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Runner(error) => std::fmt::Display::fmt(error, formatter),
            Self::Layout(error) => std::fmt::Display::fmt(error, formatter),
            Self::Io { context, source } => write!(formatter, "{context}: {source}"),
            Self::InvalidSpec(message) => write!(formatter, "invalid batch spec: {message}"),
            Self::InvalidMutationReport(message) => formatter.write_str(message),
            Self::UnsafePath(message) => write!(formatter, "unsafe batch artifact path: {message}"),
            Self::LimitExceeded(message) => write!(formatter, "batch limit exceeded: {message}"),
            Self::PollLimitExceeded => {
                formatter.write_str("batch job exceeded maximum poll iterations")
            },
            Self::NeverStarted(block) => write!(formatter, "batch job never started: {block}"),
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
            | Self::InvalidMutationReport(_)
            | Self::UnsafePath(_)
            | Self::LimitExceeded(_)
            | Self::PollLimitExceeded
            | Self::NeverStarted(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchBackend {
    Kubernetes {
        namespace: String,
        node_name: String,
        pvc_name: String,
        image_pull_secrets: Vec<String>,
    },
    Podman {
        binary: std::path::PathBuf,
    },
    Local,
}

fn k8s_config(
    namespace: &str,
    node_name: &str,
    pvc_name: &str,
    image_pull_secrets: &[String],
) -> runner::K8sRunnerConfig {
    runner::K8sRunnerConfig {
        namespace: namespace.to_owned(),
        node_name: node_name.to_owned(),
        pvc_name: pvc_name.to_owned(),
        image_pull_secrets: image_pull_secrets.to_vec(),
        ..runner::K8sRunnerConfig::default()
    }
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
    pub const fn for_backend(backend: &BatchBackend) -> Self {
        match backend {
            BatchBackend::Kubernetes { .. } | BatchBackend::Podman { .. } => ADAPTIVE_POLL_SCHEDULE,
            BatchBackend::Local => Self::fixed(DEFAULT_POLL_INTERVAL),
        }
    }

    #[must_use]
    pub fn next_interval(self, current: std::time::Duration) -> std::time::Duration {
        current.saturating_mul(self.multiplier).min(self.max)
    }

    fn assert_valid(self) {
        assert!(!self.initial.is_zero());
        assert!(self.max >= self.initial);
        assert!(self.multiplier >= 1);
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
        BatchBackend::Kubernetes { namespace, node_name, pvc_name, image_pull_secrets } => {
            let config = k8s_config(namespace, node_name, pvc_name, image_pull_secrets);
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

struct BatchDirs {
    corpus: artifacts::layout::RelativePath,
    crashes: artifacts::layout::RelativePath,
    reports: artifacts::layout::RelativePath,
}

fn validate_spec_layout(spec: &runner::RunSpec) -> Result<BatchDirs, BatchError> {
    let run_id_str = spec.run_id.to_string();
    let layout =
        artifacts::layout::Layout::for_project(&spec.project_slug).map_err(BatchError::Layout)?;
    let corpus = layout.corpus_dir(&spec.target_name).map_err(BatchError::Layout)?;
    let crashes = layout.crashes_dir(&run_id_str).map_err(BatchError::Layout)?;
    let reports = layout.report_dir(&run_id_str).map_err(BatchError::Layout)?;
    Ok(BatchDirs { corpus, crashes, reports })
}

fn prepare_batch_dirs(
    spec: &runner::RunSpec,
    data_root: &std::path::Path,
) -> Result<BatchDirs, BatchError> {
    let dirs = validate_spec_layout(spec)?;
    for rel in [&dirs.corpus, &dirs.crashes, &dirs.reports] {
        verify_no_symlink_components(data_root, rel.as_str())?;
        std::fs::create_dir_all(data_root.join(rel.as_str()))
            .map_err(|source| BatchError::Io { context: "create batch artifact dir", source })?;
    }
    Ok(dirs)
}

pub async fn execute_batch_job_with_schedule<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    data_root: &std::path::Path,
    schedule: PollSchedule,
) -> Result<BatchExecutionReport, BatchError> {
    schedule.assert_valid();
    prepare_batch_dirs(spec, data_root)?;

    let handle = backend.submit(spec).await.map_err(BatchError::Runner)?;
    collect_after_submit(backend, spec, handle, data_root, schedule).await
}

struct BoundedLogBuffer {
    head: Vec<u8>,
    tail: std::collections::VecDeque<u8>,
    head_bytes_max: usize,
    tail_bytes_max: usize,
    truncated: bool,
}

impl BoundedLogBuffer {
    fn new() -> Self {
        Self::with_limits(PARSED_LOG_BYTES_MAX, PARSED_LOG_HEAD_BYTES_MAX)
    }

    fn with_limits(bytes_max: usize, head_bytes_max: usize) -> Self {
        assert!(head_bytes_max + PARSED_LOG_TRUNCATION_MARKER.len() < bytes_max);
        Self {
            head: Vec::new(),
            tail: std::collections::VecDeque::new(),
            head_bytes_max,
            tail_bytes_max: bytes_max - head_bytes_max,
            truncated: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        let head_room = self.head_bytes_max - self.head.len();
        let (to_head, to_tail) = bytes.split_at(head_room.min(bytes.len()));
        self.head.extend_from_slice(to_head);

        let kept = &to_tail[to_tail.len().saturating_sub(self.tail_bytes_max)..];
        let evicted = (self.tail.len() + kept.len()).saturating_sub(self.tail_bytes_max);
        self.tail.drain(..evicted);
        self.tail.extend(kept);
        if evicted > 0 || kept.len() < to_tail.len() {
            self.truncated = true;
        }

        assert!(self.head.len() <= self.head_bytes_max);
        assert!(self.tail.len() <= self.tail_bytes_max);
    }

    fn into_bytes(mut self) -> Vec<u8> {
        let mut out = self.head;
        let mut tail: &[u8] = self.tail.make_contiguous();
        if self.truncated {
            assert_eq!(out.len(), self.head_bytes_max);
            assert_eq!(tail.len(), self.tail_bytes_max);
            if let Err(error) = std::str::from_utf8(&out)
                && error.error_len().is_none()
            {
                out.truncate(error.valid_up_to());
            }
            out.extend_from_slice(PARSED_LOG_TRUNCATION_MARKER);
            tail = &tail[PARSED_LOG_TRUNCATION_MARKER.len()..];
            let split_char_bytes =
                tail.iter().take(3).take_while(|&&byte| byte & 0b1100_0000 == 0b1000_0000).count();
            tail = &tail[split_char_bytes..];
        }
        out.extend_from_slice(tail);
        assert!(out.len() <= self.head_bytes_max + self.tail_bytes_max);
        out
    }

    fn into_lossy_string(self) -> String {
        String::from_utf8_lossy(&self.into_bytes()).into_owned()
    }
}

async fn pump_available_logs<R: runner::Runner>(
    backend: &R,
    handle: &runner::JobHandle,
    offset: &mut u64,
    captured: &mut BoundedLogBuffer,
    logs: &crate::upload::Sender,
    max_chunks: usize,
) -> Result<(), BatchError> {
    assert!(max_chunks > 0, "pump_available_logs requires a positive chunk budget");
    for _ in 0..max_chunks {
        let previous_offset = *offset;
        let chunk = match backend.read_logs(handle, previous_offset, LOG_CHUNK_BYTES).await {
            Ok(chunk) => chunk,
            Err(runner::RunnerError::NotFound { .. }) => break,
            Err(error) => return Err(BatchError::Runner(error)),
        };
        assert!(chunk.bytes.len() <= LOG_CHUNK_BYTES);
        assert!(chunk.next_offset >= previous_offset);
        let chunk_empty = chunk.bytes.is_empty();
        if !chunk_empty {
            captured.push(&chunk.bytes);
            logs.send(crate::upload::Stream::Stdout, chunk.bytes).await;
            *offset = chunk.next_offset;
        }
        if chunk.complete || chunk_empty || chunk.next_offset == previous_offset {
            break;
        }
    }
    Ok(())
}

struct LogReadFailureSummary {
    count: std::num::NonZeroUsize,
    last_error: BatchError,
}

struct LogReadFailures {
    handle: runner::JobHandle,
    summary: Option<LogReadFailureSummary>,
}

impl LogReadFailures {
    fn new(handle: runner::JobHandle) -> Self {
        Self { handle, summary: None }
    }

    fn record(&mut self, error: BatchError) {
        let summary = match &mut self.summary {
            Some(existing) => {
                existing.count = existing.count.saturating_add(1);
                existing.last_error = error;
                existing
            },
            None => self.summary.insert(LogReadFailureSummary {
                count: std::num::NonZeroUsize::MIN,
                last_error: error,
            }),
        };
        tracing::debug!(
            error = %summary.last_error,
            handle = %self.handle,
            failures = summary.count.get(),
            "batch log read failed",
        );
    }

    fn emit(mut self) {
        self.flush();
    }

    fn flush(&mut self) {
        if let Some(summary) = self.summary.take() {
            tracing::warn!(
                error = %summary.last_error,
                handle = %self.handle,
                failures = summary.count.get(),
                "batch log read failed",
            );
        }
    }
}

impl Drop for LogReadFailures {
    fn drop(&mut self) {
        self.flush();
    }
}

#[derive(Debug)]
enum StartWatch {
    Unseen,
    Waiting,
    Blocked { since: tokio::time::Instant, block: runner::StartBlock },
    Started,
}

impl StartWatch {
    fn observe(
        &mut self,
        state: &runner::JobState,
        now: tokio::time::Instant,
    ) -> Option<runner::StartBlock> {
        match state {
            runner::JobState::Running => {
                *self = Self::Started;
                None
            },
            runner::JobState::Pending => {
                if !matches!(self, Self::Started) {
                    *self = Self::Waiting;
                }
                None
            },
            runner::JobState::Blocked(block) => self.observe_block(block, now),
            runner::JobState::Succeeded
            | runner::JobState::Failed { .. }
            | runner::JobState::TimedOut
            | runner::JobState::Cancelled => None,
        }
    }

    fn observe_block(
        &mut self,
        block: &runner::StartBlock,
        now: tokio::time::Instant,
    ) -> Option<runner::StartBlock> {
        let (since, changed) = match self {
            Self::Started => return None,
            Self::Unseen | Self::Waiting => (now, true),
            Self::Blocked { since, block: last } => (*since, last.reason() != block.reason()),
        };
        assert!(since <= now);
        *self = Self::Blocked { since, block: block.clone() };
        changed.then(|| block.clone())
    }

    fn lose_sight(&mut self) {
        match self {
            Self::Unseen | Self::Waiting | Self::Blocked { .. } => *self = Self::Unseen,
            Self::Started => {},
        }
    }

    fn grace_expired(&self, now: tokio::time::Instant) -> Option<runner::StartBlock> {
        match self {
            Self::Blocked { since, block } => {
                (now.saturating_duration_since(*since) >= START_GRACE).then(|| block.clone())
            },
            Self::Unseen | Self::Waiting | Self::Started => None,
        }
    }

    fn timed_out_before_start(&self, state: &runner::JobState) -> Option<runner::StartBlock> {
        assert!(state.is_terminal());
        if *state != runner::JobState::TimedOut {
            return None;
        }
        match self {
            Self::Blocked { block, .. } => Some(block.clone()),
            Self::Waiting => Some(deadline_before_start()),
            Self::Unseen | Self::Started => None,
        }
    }
}

fn deadline_before_start() -> runner::StartBlock {
    runner::StartBlock::new("DeadlineExceeded", Some("no container ran before the deadline"))
}

async fn abandon_unstarted<R: runner::Runner>(
    backend: &R,
    handle: &runner::JobHandle,
    block: runner::StartBlock,
) -> BatchError {
    if let Err(cancel_error) = backend.cancel(handle).await {
        tracing::warn!(%cancel_error, %handle, "failed to cancel a batch job that never started");
    }
    BatchError::NeverStarted(block)
}

struct LeasedPollContext<'a> {
    logs: &'a crate::upload::Sender,
    stopper: &'a mut crate::process::Stopper,
    log_failures: &'a mut LogReadFailures,
    log_bytes: &'a mut BoundedLogBuffer,
    log_offset: &'a mut u64,
}

struct OutageText {
    failed: &'static str,
    recovered: &'static str,
}

const SUBMIT_OUTAGE: OutageText =
    OutageText { failed: "can't submit the batch job", recovered: "the batch job is submitted" };
const STATUS_OUTAGE: OutageText = OutageText {
    failed: "can't read the batch job's status",
    recovered: "the batch job's status can be read again",
};
const STOP_OUTAGE: OutageText =
    OutageText { failed: "can't stop the batch job", recovered: "the batch job is stopped" };

#[derive(Debug, Clone, Copy)]
struct Outage {
    since: tokio::time::Instant,
    backoff: std::time::Duration,
}

impl Outage {
    const fn new(now: tokio::time::Instant) -> Self {
        Self { since: now, backoff: RETRY_SCHEDULE.initial }
    }

    fn next_wait(&mut self, now: tokio::time::Instant) -> Option<std::time::Duration> {
        assert!(self.since <= now);
        let left = OUTAGE_MAX.saturating_sub(now.saturating_duration_since(self.since));
        if left.is_zero() {
            return None;
        }
        let wait = self.backoff.min(left);
        self.backoff = RETRY_SCHEDULE.next_interval(self.backoff);
        assert!(!wait.is_zero());
        Some(wait)
    }

    async fn wait_after(
        outage: &mut Option<Self>,
        error: &runner::RunnerError,
        text: &OutageText,
        logs: Option<&crate::upload::Sender>,
        handle: &runner::JobHandle,
    ) -> Option<std::time::Duration> {
        assert!(error.is_transient());
        let now = tokio::time::Instant::now();
        if outage.is_none() {
            let limit = crate::job::backoff_text(OUTAGE_MAX);
            let failed = text.failed;
            if let Some(logs) = logs {
                logs.system(&format!("{failed}, trying again for up to {limit}: {error}")).await;
            } else {
                tracing::warn!(%handle, %error, %limit, "{failed}, trying again");
            }
        }
        outage.get_or_insert(Self::new(now)).next_wait(now)
    }

    async fn report_recovery(
        self,
        text: &OutageText,
        logs: Option<&crate::upload::Sender>,
        handle: &runner::JobHandle,
    ) {
        let lasted = std::time::Duration::from_secs(self.since.elapsed().as_secs().max(1));
        let lasted = crate::job::backoff_text(lasted);
        let recovered = text.recovered;
        if let Some(logs) = logs {
            logs.system(&format!("{recovered}, after {lasted}")).await;
        } else {
            tracing::warn!(%handle, %lasted, "{recovered}");
        }
    }
}

enum PollEnd {
    Finished(runner::JobState),
    Stopped(crate::process::StopCause),
    SubDeadlineReached,
    OutOfTime,
}

async fn unless_stopped<T>(
    leased: Option<&mut LeasedPollContext<'_>>,
    work: impl std::future::Future<Output = T>,
) -> Result<T, crate::process::StopCause> {
    let Some(ctx) = leased else {
        return Ok(work.await);
    };
    tokio::select! {
        biased;
        cause = ctx.stopper.wait() => Err(cause),
        output = work => Ok(output),
    }
}

async fn submit_leased<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<(runner::JobHandle, Option<crate::process::StopCause>), BatchError> {
    let expected = runner::JobHandle::for_run(spec.run_id);
    let mut outage: Option<Outage> = None;
    loop {
        let error = match backend.submit(spec).await {
            Ok(handle) => {
                assert_eq!(handle, expected);
                break;
            },
            Err(runner::RunnerError::AlreadyExists { .. }) if outage.is_some() => break,
            Err(error) if error.is_transient() && backend.can_repeat_submit() => error,
            Err(error) => return Err(BatchError::Runner(error)),
        };
        let Some(wait) =
            Outage::wait_after(&mut outage, &error, &SUBMIT_OUTAGE, Some(logs), &expected).await
        else {
            return Err(BatchError::Runner(error));
        };
        tokio::select! {
            biased;
            cause = stopper.wait() => return Ok((expected, Some(cause))),
            () = tokio::time::sleep(wait) => {},
        }
    }
    if let Some(ended) = outage {
        ended.report_recovery(&SUBMIT_OUTAGE, Some(logs), &expected).await;
    }
    Ok((expected, None))
}

async fn cancel_timed_out<R: runner::Runner>(
    backend: &R,
    handle: &runner::JobHandle,
    leased: &mut LeasedPollContext<'_>,
) -> Result<(), runner::RunnerError> {
    let mut outage: Option<Outage> = None;
    loop {
        let error = match backend.cancel(handle).await {
            Ok(()) => break,
            Err(error) if error.is_transient() => error,
            Err(error) => return Err(error),
        };
        let Some(wait) =
            Outage::wait_after(&mut outage, &error, &STOP_OUTAGE, Some(leased.logs), handle).await
        else {
            return Err(error);
        };
        tokio::select! {
            biased;
            _ = leased.stopper.wait_past_deadline() => return Err(error),
            () = tokio::time::sleep(wait) => {},
        }
    }
    if let Some(ended) = outage {
        ended.report_recovery(&STOP_OUTAGE, Some(leased.logs), handle).await;
    }
    Ok(())
}

async fn stop_job<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    handle: &runner::JobHandle,
    cause: crate::process::StopCause,
    leased: Option<&mut LeasedPollContext<'_>>,
) -> Result<runner::JobState, BatchError> {
    let cancelled = match leased {
        Some(leased) if cause == crate::process::StopCause::TimedOut => {
            cancel_timed_out(backend, handle, leased).await
        },
        _ => backend.cancel(handle).await,
    };
    if let Err(cancel_error) = cancelled {
        if spec.kind == runner::RunKind::Mutation {
            return Err(BatchError::Runner(cancel_error));
        }
        tracing::warn!(%cancel_error, %handle, "graceful batch cancel failed");
    }
    Ok(match cause {
        crate::process::StopCause::TimedOut => runner::JobState::TimedOut,
        crate::process::StopCause::Cancelled
        | crate::process::StopCause::Shutdown
        | crate::process::StopCause::GateVetoed
        | crate::process::StopCause::LeaseLost => runner::JobState::Cancelled,
    })
}

async fn poll_until_terminal<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    handle: &runner::JobHandle,
    schedule: PollSchedule,
    mut leased: Option<LeasedPollContext<'_>>,
    sub_deadline: Option<tokio::time::Instant>,
) -> Result<(runner::JobState, Option<crate::process::StopCause>), BatchError> {
    schedule.assert_valid();
    let budget = poll_budget(spec.deadline_seconds);
    let poll_deadline = tokio::time::Instant::now() + budget;
    let mut current_interval = schedule.initial;
    let mut end = PollEnd::OutOfTime;
    let mut start = StartWatch::Unseen;
    let mut outage: Option<Outage> = None;

    for _ in 0..POLL_ITERATIONS_MAX {
        if outage.is_none()
            && let Some(ctx) = leased.as_mut()
            && let Err(error) =
                pump_available_logs(backend, handle, ctx.log_offset, ctx.log_bytes, ctx.logs, 8)
                    .await
        {
            ctx.log_failures.record(error);
        }
        let polled = if outage.is_none() {
            backend.poll(handle).await
        } else {
            match unless_stopped(leased.as_mut(), backend.poll(handle)).await {
                Ok(polled) => polled,
                Err(cause) => {
                    end = PollEnd::Stopped(cause);
                    break;
                },
            }
        };
        let now = tokio::time::Instant::now();
        let wait = match polled {
            Ok(state) => {
                if let Some(ended) = outage.take() {
                    let logs = leased.as_ref().map(|ctx| ctx.logs);
                    ended.report_recovery(&STATUS_OUTAGE, logs, handle).await;
                }
                if let Some(block) = start.observe(&state, now) {
                    if let Some(ctx) = leased.as_ref() {
                        ctx.logs
                            .system(&format!("waiting for the batch job to start: {block}"))
                            .await;
                    } else {
                        tracing::warn!(%handle, %block, "batch job has not started");
                    }
                }
                if state.is_terminal() {
                    end = PollEnd::Finished(state);
                    break;
                }
                if let Some(block) = start.grace_expired(now) {
                    return Err(abandon_unstarted(backend, handle, block).await);
                }
                let wait = current_interval;
                current_interval = schedule.next_interval(current_interval);
                wait
            },
            Err(error) if error.is_transient() => {
                start.lose_sight();
                let logs = leased.as_ref().map(|ctx| ctx.logs);
                let Some(wait) =
                    Outage::wait_after(&mut outage, &error, &STATUS_OUTAGE, logs, handle).await
                else {
                    return Err(BatchError::Runner(error));
                };
                wait
            },
            Err(error) => return Err(BatchError::Runner(error)),
        };
        let (effective_deadline, expired_end) = match sub_deadline {
            Some(limit) if limit <= poll_deadline => (limit, PollEnd::SubDeadlineReached),
            _ => (poll_deadline, PollEnd::OutOfTime),
        };
        let Some(remaining) = effective_deadline.checked_duration_since(now) else {
            end = expired_end;
            break;
        };
        if remaining.is_zero() {
            end = expired_end;
            break;
        }
        let wake_at = now + wait.min(remaining);
        if let Err(cause) = unless_stopped(leased.as_mut(), tokio::time::sleep_until(wake_at)).await
        {
            end = PollEnd::Stopped(cause);
            break;
        }
        if let Some(limit) = sub_deadline
            && tokio::time::Instant::now() >= limit
        {
            end = PollEnd::SubDeadlineReached;
            break;
        }
    }

    let (state, stopped_by, already_cancelled) = match end {
        PollEnd::Finished(state) => (state, None, false),
        PollEnd::Stopped(cause) => {
            (stop_job(backend, spec, handle, cause, leased.as_mut()).await?, Some(cause), true)
        },
        PollEnd::SubDeadlineReached => {
            if let Err(cancel_error) = backend.cancel(handle).await {
                tracing::warn!(%cancel_error, %handle, "corpus merge cancel at deadline failed");
            }
            (runner::JobState::TimedOut, None, true)
        },
        PollEnd::OutOfTime => {
            backend.cancel(handle).await.map_err(BatchError::Runner)?;
            return Err(BatchError::PollLimitExceeded);
        },
    };
    if let Some(block) = start.timed_out_before_start(&state) {
        if already_cancelled {
            return Err(BatchError::NeverStarted(block));
        }
        return Err(abandon_unstarted(backend, handle, block).await);
    }
    Ok((state, stopped_by))
}

pub async fn execute_merge_job<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    data_root: &std::path::Path,
    staging_rel: &artifacts::layout::RelativePath,
    schedule: PollSchedule,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<MergeExecutionOutcome, BatchError> {
    schedule.assert_valid();
    let prepare_root = data_root.to_path_buf();
    let prepare_staging = staging_rel.as_str().to_owned();
    tokio::task::spawn_blocking(move || {
        verify_no_symlink_components(&prepare_root, &prepare_staging)?;
        std::fs::create_dir_all(prepare_root.join(&prepare_staging))
            .map_err(|source| BatchError::Io { context: "create corpus merge staging dir", source })
    })
    .await
    .map_err(|error| BatchError::Io {
        context: "join corpus merge staging dir creation",
        source: std::io::Error::other(error),
    })??;

    let merge_deadline = tokio::time::Instant::now()
        + std::time::Duration::from_secs(u64::from(spec.deadline_seconds.get()));
    let (handle, stopped_early) = submit_leased(backend, spec, logs, stopper).await?;
    let mut log_failures = LogReadFailures::new(handle.clone());
    let mut log_bytes = BoundedLogBuffer::new();
    let mut log_offset = 0_u64;
    let mut leased = LeasedPollContext {
        logs,
        stopper,
        log_failures: &mut log_failures,
        log_bytes: &mut log_bytes,
        log_offset: &mut log_offset,
    };
    let (state, stopped_by) = if let Some(cause) = stopped_early {
        (stop_job(backend, spec, &handle, cause, Some(&mut leased)).await?, Some(cause))
    } else {
        poll_until_terminal(backend, spec, &handle, schedule, Some(leased), Some(merge_deadline))
            .await?
    };

    let drain_chunks =
        if stopped_by.is_some() { ABANDON_LOG_DRAIN_CHUNKS_MAX } else { LOG_READ_CHUNKS_MAX };
    if let Err(error) =
        pump_available_logs(backend, &handle, &mut log_offset, &mut log_bytes, logs, drain_chunks)
            .await
    {
        log_failures.record(error);
    }
    log_failures.emit();

    let logs_text = log_bytes.into_lossy_string();
    Ok(MergeExecutionOutcome {
        handle: handle.as_str().to_owned(),
        state,
        stopped_by,
        logs: logs_text,
    })
}

pub async fn execute_leased_batch_job<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    data_root: &std::path::Path,
    schedule: PollSchedule,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<StreamedBatchReport, BatchError> {
    schedule.assert_valid();
    let dirs = prepare_batch_dirs(spec, data_root)?;

    let (handle, stopped_early) = submit_leased(backend, spec, logs, stopper).await?;
    let mut log_failures = LogReadFailures::new(handle.clone());
    let mut log_bytes = BoundedLogBuffer::new();
    let mut log_offset = 0_u64;
    let mut leased = LeasedPollContext {
        logs,
        stopper,
        log_failures: &mut log_failures,
        log_bytes: &mut log_bytes,
        log_offset: &mut log_offset,
    };
    let (state, stopped_by) = if let Some(cause) = stopped_early {
        (stop_job(backend, spec, &handle, cause, Some(&mut leased)).await?, Some(cause))
    } else {
        poll_until_terminal(backend, spec, &handle, schedule, Some(leased), None).await?
    };

    let abandoned = matches!(
        stopped_by,
        Some(
            crate::process::StopCause::Cancelled
                | crate::process::StopCause::Shutdown
                | crate::process::StopCause::GateVetoed
                | crate::process::StopCause::LeaseLost
        )
    );
    let drain_chunks = if abandoned { ABANDON_LOG_DRAIN_CHUNKS_MAX } else { LOG_READ_CHUNKS_MAX };
    if let Err(error) =
        pump_available_logs(backend, &handle, &mut log_offset, &mut log_bytes, logs, drain_chunks)
            .await
    {
        log_failures.record(error);
    }
    log_failures.emit();

    let logs_text = log_bytes.into_lossy_string();
    let salvage_fuzz_crashes = spec.kind == runner::RunKind::Fuzz
        && matches!(
            stopped_by,
            Some(crate::process::StopCause::GateVetoed | crate::process::StopCause::Shutdown)
        );
    if salvage_fuzz_crashes {
        let libfuzzer_report = Some(artifacts::libfuzzer::parse_log(&logs_text));
        let fallback_kind = libfuzzer_report
            .as_ref()
            .and_then(|report| report.crash_kind)
            .unwrap_or(artifacts::libfuzzer::CrashKind::Crash);
        let scan_root = data_root.to_path_buf();
        let scan_crashes_rel = dirs.crashes.as_str().to_owned();
        let crashes = match tokio::task::spawn_blocking(move || {
            verify_no_symlink_components(&scan_root, &scan_crashes_rel)?;
            collect_crashes(&scan_root, &scan_root.join(&scan_crashes_rel), fallback_kind)
        })
        .await
        {
            Ok(Ok(crashes)) => crashes,
            Ok(Err(error)) => {
                tracing::warn!(%error, "failed to collect fuzz crashes on stop");
                Vec::new()
            },
            Err(error) => {
                tracing::warn!(%error, "fuzz crash collection task failed on stop");
                Vec::new()
            },
        };
        return Ok(StreamedBatchReport {
            handle: handle.as_str().to_owned(),
            state,
            stopped_by,
            logs: logs_text,
            corpus_dir: dirs.corpus.as_str().to_owned(),
            corpus_files: 0,
            corpus_total_bytes: 0,
            corpus_scan_truncated: false,
            crashes,
            libfuzzer_report,
        });
    }
    if abandoned || spec.kind == runner::RunKind::Mutation {
        return Ok(StreamedBatchReport {
            handle: handle.as_str().to_owned(),
            state,
            stopped_by,
            logs: logs_text,
            corpus_dir: dirs.corpus.as_str().to_owned(),
            corpus_files: 0,
            corpus_total_bytes: 0,
            corpus_scan_truncated: false,
            crashes: Vec::new(),
            libfuzzer_report: None,
        });
    }

    let libfuzzer_report = if spec.kind == runner::RunKind::Fuzz {
        Some(artifacts::libfuzzer::parse_log(&logs_text))
    } else {
        None
    };
    let fallback_kind = libfuzzer_report
        .as_ref()
        .and_then(|report| report.crash_kind)
        .unwrap_or(artifacts::libfuzzer::CrashKind::Crash);
    let scan_root = data_root.to_path_buf();
    let scan_corpus_rel = dirs.corpus.as_str().to_owned();
    let scan_crashes_rel = dirs.crashes.as_str().to_owned();
    let (corpus_scan, crashes) = tokio::task::spawn_blocking(move || {
        verify_no_symlink_components(&scan_root, &scan_corpus_rel)?;
        verify_no_symlink_components(&scan_root, &scan_crashes_rel)?;
        let corpus_path = scan_root.join(&scan_corpus_rel);
        let corpus_scan = scan_corpus_dir(&corpus_path)?;
        let crashes =
            collect_crashes(&scan_root, &scan_root.join(&scan_crashes_rel), fallback_kind)?;
        Ok::<_, BatchError>((corpus_scan, crashes))
    })
    .await
    .map_err(|error| BatchError::Io {
        context: "join batch artifact scan",
        source: std::io::Error::other(error),
    })??;

    Ok(StreamedBatchReport {
        handle: handle.as_str().to_owned(),
        state,
        stopped_by,
        logs: logs_text,
        corpus_dir: dirs.corpus.as_str().to_owned(),
        corpus_files: corpus_scan.files,
        corpus_total_bytes: corpus_scan.total_bytes,
        corpus_scan_truncated: corpus_scan.truncated,
        crashes,
        libfuzzer_report,
    })
}

async fn collect_after_submit<R: runner::Runner>(
    backend: &R,
    spec: &runner::RunSpec,
    handle: runner::JobHandle,
    data_root: &std::path::Path,
    schedule: PollSchedule,
) -> Result<BatchExecutionReport, BatchError> {
    let (state, _) = poll_until_terminal(backend, spec, &handle, schedule, None, None).await?;

    let mut log_bytes = BoundedLogBuffer::new();
    let mut offset = 0_u64;
    for _ in 0..LOG_READ_CHUNKS_MAX {
        let chunk = backend
            .read_logs(&handle, offset, LOG_CHUNK_BYTES)
            .await
            .map_err(BatchError::Runner)?;
        assert!(chunk.bytes.len() <= LOG_CHUNK_BYTES);
        if !chunk.bytes.is_empty() {
            assert!(chunk.next_offset >= offset);
            log_bytes.push(&chunk.bytes);
            offset = chunk.next_offset;
        }
        if chunk.complete || chunk.bytes.is_empty() {
            break;
        }
    }
    let logs = log_bytes.into_lossy_string();

    let dirs = validate_spec_layout(spec)?;
    verify_no_symlink_components(data_root, dirs.corpus.as_str())?;
    verify_no_symlink_components(data_root, dirs.crashes.as_str())?;

    let corpus_path = data_root.join(dirs.corpus.as_str());
    let corpus_scan = scan_corpus_dir(&corpus_path)?;
    let crashes = scan_crashes(data_root, &data_root.join(dirs.crashes.as_str()))?;
    let libfuzzer_report = if spec.kind == runner::RunKind::Fuzz {
        Some(artifacts::libfuzzer::parse_log(&logs))
    } else {
        None
    };

    Ok(BatchExecutionReport {
        handle: handle.as_str().to_owned(),
        state,
        logs,
        corpus_dir: dirs.corpus.as_str().to_owned(),
        corpus_files: corpus_scan.files,
        corpus_scan_truncated: corpus_scan.truncated,
        crashes,
        libfuzzer_report,
    })
}

pub(crate) fn verify_no_symlink_components(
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

pub(crate) fn read_bounded_utf8_file(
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
        return Err(BatchError::LimitExceeded("artifact exceeds maximum byte size"));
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
        return Err(BatchError::LimitExceeded("artifact exceeds maximum byte size"));
    }
    Ok(bytes)
}

#[derive(Debug)]
pub(crate) struct MutationArtifacts {
    pub directory: String,
    pub outcomes: Option<Vec<u8>>,
    pub inventory: Option<Vec<u8>>,
    pub report: artifacts::mutants::MutationReport,
    pub total: Option<u64>,
}

#[must_use]
pub(crate) fn ran_out_of_memory(state: &runner::JobState) -> bool {
    matches!(state, runner::JobState::Failed { reason, .. } if reason.contains("OOMKilled"))
}

#[must_use]
pub(crate) fn died_early_for_tool(
    tool: project_config::MutationTool,
    state: &runner::JobState,
) -> bool {
    ran_out_of_memory(state)
        || match tool {
            project_config::MutationTool::CargoMutants => matches!(
                state,
                runner::JobState::Failed { exit_code, .. } if !matches!(exit_code, Some(2..=4))
            ),
            project_config::MutationTool::Stryker => {
                matches!(state, runner::JobState::Failed { .. })
            },
        }
}

pub(crate) fn mutation_tool_for_spec(
    spec: &runner::RunSpec,
) -> Result<project_config::MutationTool, BatchError> {
    match spec.env.get("GARIMPO_MUTATION_TOOL") {
        None => Ok(project_config::MutationTool::CargoMutants),
        Some(value) => project_config::MutationTool::parse(value).ok_or_else(|| {
            BatchError::InvalidSpec(format!("unknown GARIMPO_MUTATION_TOOL `{value}`"))
        }),
    }
}

pub(crate) fn collect_mutation(
    root: &std::path::Path,
    spec: &runner::RunSpec,
    interrupted: bool,
    allow_missing_outcomes: bool,
) -> Result<MutationArtifacts, BatchError> {
    assert_eq!(spec.kind, runner::RunKind::Mutation);
    let tool = mutation_tool_for_spec(spec)?;
    let directory = validate_spec_layout(spec)?.reports;
    let read = |name: &str, limit: usize| {
        let relative = format!("{directory}/{name}");
        verify_no_symlink_components(root, &relative)?;
        match read_bounded_regular_file(&root.join(relative), limit, "read mutation artifact") {
            Ok(bytes) => Ok(Some(bytes)),
            Err(BatchError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                Ok(None)
            },
            Err(error) => Err(error),
        }
    };
    let empty = || artifacts::mutants::MutationReport {
        caught: 0,
        unviable: 0,
        timeout: 0,
        baseline_failed: false,
        missed_mutants: Vec::new(),
    };
    if tool == project_config::MutationTool::Stryker {
        let mutation_dir = match spec.env.get("GARIMPO_MUTATION_DIR") {
            None => None,
            Some(raw) => {
                Some(project_config::normalize_priority_path_prefix(raw).ok_or_else(|| {
                    BatchError::InvalidSpec(format!(
                        "stryker: invalid GARIMPO_MUTATION_DIR `{raw}`"
                    ))
                })?)
            },
        };
        let bytes = read("mutation-report.json", artifacts::mutants::OUTCOMES_JSON_BYTES_MAX)?;
        let (mut report, total, outcomes) = match bytes {
            Some(bytes) => {
                let json = std::str::from_utf8(&bytes).map_err(|error| {
                    BatchError::InvalidMutationReport(format!("stryker: {error}"))
                })?;
                match artifacts::mutants::parse_stryker_report_json(json) {
                    Ok(report) => {
                        let total = Some(report.total());
                        let outcomes = (bytes.len() <= CRASH_ARTIFACT_BYTES_MAX).then_some(bytes);
                        (report, total, outcomes)
                    },
                    Err(artifacts::mutants::MutantsParseError::InvalidJson(error))
                        if interrupted && error.is_eof() =>
                    {
                        tracing::warn!(%error, "stryker report truncated during stop");
                        (empty(), None, None)
                    },
                    Err(error) => {
                        return Err(BatchError::InvalidMutationReport(format!("stryker: {error}")));
                    },
                }
            },
            None if interrupted || allow_missing_outcomes => (empty(), None, None),
            None => {
                return Err(BatchError::InvalidMutationReport(
                    "stryker: missing mutation-report.json".to_owned(),
                ));
            },
        };
        if let Some(dir) = mutation_dir {
            for mutant in &mut report.missed_mutants {
                if mutant.package.is_none() {
                    mutant.package = Some(dir.clone());
                }
                let prefixed = format!("{dir}/{}", mutant.file);
                mutant.file =
                    artifacts::layout::RelativePath::parse(&prefixed).map_err(|error| {
                        BatchError::InvalidMutationReport(format!("stryker: {error}"))
                    })?;
            }
        }
        let base_size = serde_json::to_vec(&report)
            .map_err(|error| BatchError::InvalidMutationReport(error.to_string()))?
            .len();
        if base_size > CRASH_ARTIFACT_BYTES_MAX {
            return Err(BatchError::LimitExceeded("mutation report exceeds size limit"));
        }
        return Ok(MutationArtifacts {
            directory: directory.to_string(),
            inventory: None,
            outcomes,
            report,
            total,
        });
    }
    let raw_outcomes = read("outcomes.json", artifacts::mutants::OUTCOMES_JSON_BYTES_MAX)?;
    let (mut report, outcomes) = match raw_outcomes {
        Some(bytes) => {
            let json = std::str::from_utf8(&bytes)
                .map_err(|error| BatchError::InvalidMutationReport(error.to_string()))?;
            match artifacts::mutants::parse_outcomes_json(json) {
                Ok(report) => {
                    let outcomes = (bytes.len() <= CRASH_ARTIFACT_BYTES_MAX).then_some(bytes);
                    (report, outcomes)
                },
                Err(artifacts::mutants::MutantsParseError::InvalidJson(error))
                    if interrupted && error.is_eof() =>
                {
                    tracing::warn!(%error, "mutation outcomes truncated during stop");
                    let outcomes = (bytes.len() <= CRASH_ARTIFACT_BYTES_MAX).then_some(bytes);
                    (empty(), outcomes)
                },
                Err(error) => return Err(BatchError::InvalidMutationReport(error.to_string())),
            }
        },
        None if interrupted || allow_missing_outcomes => (empty(), None),
        None => return Err(BatchError::InvalidMutationReport("missing outcomes.json".to_owned())),
    };
    let total = match read("mutants.json", artifacts::mutants::OUTCOMES_JSON_BYTES_MAX)? {
        Some(bytes) => match serde_json::from_slice::<Vec<serde::de::IgnoredAny>>(&bytes) {
            Ok(inventory) => {
                let count = u64::try_from(inventory.len()).unwrap_or_else(|_| unreachable!());
                if count < report.total() {
                    return Err(BatchError::InvalidMutationReport(
                        "more outcomes than mutants".to_owned(),
                    ));
                }
                Some(count)
            },
            Err(error) if interrupted && error.is_eof() => {
                tracing::warn!(%error, "mutation inventory truncated during stop");
                None
            },
            Err(error) => {
                return Err(BatchError::InvalidMutationReport(format!(
                    "invalid mutants.json: {error}"
                )));
            },
        },
        None if interrupted => None,
        None => Some(report.total()),
    };
    let base_size = serde_json::to_vec(&report)
        .map_err(|error| BatchError::InvalidMutationReport(error.to_string()))?
        .len();
    let mut remaining = CRASH_ARTIFACT_BYTES_MAX
        .checked_sub(base_size)
        .ok_or(BatchError::LimitExceeded("mutation report exceeds size limit"))?;
    for mutant in &mut report.missed_mutants {
        if mutant.diff.is_none()
            && let Some(path) = &mutant.diff_path
        {
            if !std::path::Path::new(path.as_str())
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("diff"))
            {
                return Err(BatchError::UnsafePath(path.to_string()));
            }
            let bytes = match read(path.as_str(), remaining.max(1)) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(BatchError::LimitExceeded(_)) => {
                    tracing::warn!(%path, "mutation diff exceeds remaining report budget");
                    break;
                },
                Err(error) => return Err(error),
            };
            let diff = String::from_utf8_lossy(&bytes).into_owned();
            let encoded = serde_json::to_vec(&diff)
                .map_err(|error| BatchError::InvalidMutationReport(error.to_string()))?;
            let Some(left) = remaining.checked_sub(encoded.len()) else {
                tracing::warn!(%path, "encoded mutation diff exceeds remaining report budget");
                break;
            };
            remaining = left;
            mutant.diff = Some(diff);
        }
    }
    assert!(total.is_none_or(|count| report.total() <= count));
    let inventory = read("inventory.json", CRASH_ARTIFACT_BYTES_MAX)?;
    Ok(MutationArtifacts { directory: directory.to_string(), inventory, outcomes, report, total })
}

pub(crate) fn scan_corpus_dir(dir: &std::path::Path) -> Result<CorpusScan, BatchError> {
    scan_corpus_dir_with_limit(dir, DIR_ENTRIES_MAX)
}

pub(crate) fn scan_corpus_dir_with_limit(
    dir: &std::path::Path,
    limit: usize,
) -> Result<CorpusScan, BatchError> {
    assert!(limit > 0);
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(BatchError::UnsafePath(format!(
                    "corpus path is not a regular directory: {}",
                    dir.display()
                )));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CorpusScan { files: 0, total_bytes: 0, truncated: false });
        },
        Err(source) => {
            return Err(BatchError::Io { context: "stat corpus directory", source });
        },
    }
    let mut count = 0_usize;
    let mut total_bytes = 0_u64;
    let mut entries = std::fs::read_dir(dir)
        .map_err(|source| BatchError::Io { context: "read corpus directory", source })?;
    for _ in 0..limit {
        let Some(entry) = entries.next() else {
            return Ok(CorpusScan { files: count, total_bytes, truncated: false });
        };
        let entry =
            entry.map_err(|source| BatchError::Io { context: "read corpus entry", source })?;
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|source| BatchError::Io { context: "stat corpus entry", source })?;
        if file_type.is_file() {
            let metadata = entry
                .metadata()
                .map_err(|source| BatchError::Io { context: "stat corpus entry size", source })?;
            count = count.saturating_add(1);
            total_bytes = total_bytes.saturating_add(metadata.len());
        }
    }
    let truncated = match entries.next() {
        Some(Ok(_)) => true,
        Some(Err(source)) => {
            return Err(BatchError::Io { context: "read corpus entry", source });
        },
        None => false,
    };
    assert!(count <= limit);
    Ok(CorpusScan { files: count, total_bytes, truncated })
}

fn infer_crash_kind(
    filename: &str,
    fallback: artifacts::libfuzzer::CrashKind,
) -> artifacts::libfuzzer::CrashKind {
    if let Ok(parsed) = artifacts::libfuzzer::parse_crash_name(filename) {
        return parsed.kind();
    }
    if filename.starts_with("oom-") {
        return artifacts::libfuzzer::CrashKind::Oom;
    }
    if filename.starts_with("timeout-") {
        return artifacts::libfuzzer::CrashKind::Timeout;
    }
    if filename.starts_with("leak-") {
        return artifacts::libfuzzer::CrashKind::Leak;
    }
    if filename.starts_with("slow-unit-") {
        return artifacts::libfuzzer::CrashKind::SlowUnit;
    }
    fallback
}

fn format_sha256_hex(digest: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in digest {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    assert_eq!(out.len(), 64);
    out
}

struct CrashEntry {
    relative_path: String,
    filename: String,
    path: std::path::PathBuf,
}

struct HashedCrashPayload {
    sha256: [u8; 32],
    sha256_hex: String,
    size_bytes: u64,
}

fn list_crash_entries(
    data_root: &std::path::Path,
    crashes_dir: &std::path::Path,
) -> Result<Vec<CrashEntry>, BatchError> {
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
    let mut listed = Vec::new();
    let mut entries = std::fs::read_dir(crashes_dir)
        .map_err(|source| BatchError::Io { context: "read crashes directory", source })?;
    for _ in 0..DIR_ENTRIES_MAX {
        let Some(entry) = entries.next() else {
            break;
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
        let Some(filename) = entry.file_name().to_str().map(str::to_owned) else {
            return Err(BatchError::UnsafePath("crash filename is not valid UTF-8".to_owned()));
        };
        let relative_path =
            artifacts::layout::RelativePath::parse(rel).map_err(BatchError::Layout)?;
        listed.push(CrashEntry {
            relative_path: relative_path.as_str().to_owned(),
            filename,
            path,
        });
    }
    if entries.next().is_some() {
        return Err(BatchError::LimitExceeded("crashes directory entry count exceeds maximum"));
    }
    listed.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(listed)
}

fn hash_crash_payload(payload: &[u8]) -> HashedCrashPayload {
    let sha256: [u8; 32] = sha2::Sha256::digest(payload).into();
    let sha256_hex = format_sha256_hex(&sha256);
    let size_bytes = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    HashedCrashPayload { sha256, sha256_hex, size_bytes }
}

fn collect_crashes(
    data_root: &std::path::Path,
    crashes_dir: &std::path::Path,
    fallback_kind: artifacts::libfuzzer::CrashKind,
) -> Result<Vec<CollectedCrash>, BatchError> {
    let entries = list_crash_entries(data_root, crashes_dir)?;
    let mut crashes: Vec<CollectedCrash> = Vec::new();
    let mut total_payload_bytes = 0_usize;
    for entry in entries {
        if crashes.len() >= CRASH_ARTIFACTS_PER_JOB_MAX {
            tracing::warn!(
                limit = CRASH_ARTIFACTS_PER_JOB_MAX,
                "crash artifact count reached per-job collection cap; skipping remaining files",
            );
            break;
        }
        let payload = read_bounded_regular_file(
            &entry.path,
            CRASH_ARTIFACT_BYTES_MAX,
            "read crash artifact",
        )?;
        if total_payload_bytes.saturating_add(payload.len()) > CRASH_TOTAL_PAYLOAD_BYTES_MAX {
            tracing::warn!(
                limit = CRASH_TOTAL_PAYLOAD_BYTES_MAX,
                relative_path = entry.relative_path,
                "crash payload total reached per-job memory cap; skipping remaining files",
            );
            break;
        }
        total_payload_bytes = total_payload_bytes.saturating_add(payload.len());
        let hashed = hash_crash_payload(&payload);
        let kind = infer_crash_kind(&entry.filename, fallback_kind);
        crashes.push(CollectedCrash {
            relative_path: entry.relative_path,
            filename: entry.filename,
            size_bytes: hashed.size_bytes,
            sha256: hashed.sha256,
            sha256_hex: hashed.sha256_hex,
            kind,
            payload,
        });
    }
    assert!(crashes.len() <= CRASH_ARTIFACTS_PER_JOB_MAX);
    assert!(total_payload_bytes <= CRASH_TOTAL_PAYLOAD_BYTES_MAX);
    Ok(crashes)
}

fn scan_crashes(
    data_root: &std::path::Path,
    crashes_dir: &std::path::Path,
) -> Result<Vec<RecordedCrash>, BatchError> {
    let entries = list_crash_entries(data_root, crashes_dir)?;
    let mut crashes = Vec::with_capacity(entries.len());
    for entry in entries {
        let bytes = read_bounded_regular_file(
            &entry.path,
            CRASH_ARTIFACT_BYTES_MAX,
            "read crash artifact",
        )?;
        let hashed = hash_crash_payload(&bytes);
        crashes.push(RecordedCrash {
            relative_path: entry.relative_path,
            size_bytes: hashed.size_bytes,
            sha256_hex: hashed.sha256_hex,
        });
    }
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
            seed_corpus_dir: None,
        }
    }

    #[test]
    fn collect_mutation_stryker_reads_mutation_report_and_rejects_missing_or_pending() {
        let mut spec = sample_spec(30);
        spec.kind = runner::RunKind::Mutation;
        spec.env.insert("GARIMPO_MUTATION_TOOL".to_owned(), "stryker".to_owned());
        spec.env.insert("GARIMPO_MUTATION_DIR".to_owned(), "frontend".to_owned());
        let root = std::env::temp_dir().join(spec.run_id.to_string());
        let directory = crate::batch::validate_spec_layout(&spec).unwrap().reports;
        let dir = root.join(directory.as_str());
        std::fs::create_dir_all(&dir).unwrap();

        let missing_err = crate::batch::collect_mutation(&root, &spec, false, false).unwrap_err();
        assert!(missing_err.to_string().contains("stryker: missing mutation-report.json"));

        let interrupted_empty = crate::batch::collect_mutation(&root, &spec, true, false).unwrap();
        assert_eq!(interrupted_empty.total, None);
        assert_eq!(interrupted_empty.report.total(), 0);
        assert!(interrupted_empty.outcomes.is_none());

        let mut bad_tool_spec = spec.clone();
        bad_tool_spec.env.insert("GARIMPO_MUTATION_TOOL".to_owned(), "unknown".to_owned());
        assert!(crate::batch::collect_mutation(&root, &bad_tool_spec, false, false).is_err());

        let mut bad_dir_spec = spec.clone();
        bad_dir_spec.env.insert("GARIMPO_MUTATION_DIR".to_owned(), "../escape".to_owned());
        assert!(crate::batch::collect_mutation(&root, &bad_dir_spec, false, false).is_err());

        let report_path = dir.join("mutation-report.json");
        std::fs::write(
            &report_path,
            r#"{
                "schemaVersion": "1",
                "files": {
                    "src/lib/math.ts": {
                        "mutants": [
                            {
                                "mutatorName": "ArithmeticOperator",
                                "replacement": "a - b",
                                "location": {
                                    "start": { "line": 3, "column": 12 },
                                    "end": { "line": 3, "column": 17 }
                                },
                                "status": "Killed"
                            },
                            {
                                "mutatorName": "ConditionalExpression",
                                "replacement": "true",
                                "location": {
                                    "start": { "line": 7, "column": 4 },
                                    "end": { "line": 7, "column": 10 }
                                },
                                "status": "Survived"
                            }
                        ]
                    }
                }
            }"#,
        )
        .unwrap();
        let collected = crate::batch::collect_mutation(&root, &spec, false, false).unwrap();
        assert_eq!(collected.total, Some(2));
        assert_eq!(collected.report.caught, 1);
        assert_eq!(collected.report.missed(), 1);
        assert_eq!(collected.report.missed_mutants[0].file.as_str(), "frontend/src/lib/math.ts");
        assert_eq!(collected.report.missed_mutants[0].package.as_deref(), Some("frontend"));

        std::fs::write(
            &report_path,
            r#"{
                "schemaVersion": "1",
                "files": {
                    "src/lib/math.ts": {
                        "mutants": [{
                            "mutatorName": "BooleanLiteral",
                            "replacement": "false",
                            "location": {
                                "start": { "line": 1, "column": 1 },
                                "end": { "line": 1, "column": 5 }
                            },
                            "status": "Pending"
                        }]
                    }
                }
            }"#,
        )
        .unwrap();
        let pending_err = crate::batch::collect_mutation(&root, &spec, true, false).unwrap_err();
        assert!(pending_err.to_string().contains("stryker"));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mutation_before_baseline_keeps_inventory_and_rejects_unsafe_files() {
        let mut spec = sample_spec(30);
        spec.kind = runner::RunKind::Mutation;
        let root = std::env::temp_dir().join(spec.run_id.to_string());
        let directory = crate::batch::validate_spec_layout(&spec).unwrap().reports;
        let dir = root.join(directory.as_str());
        std::fs::create_dir_all(&dir).unwrap();
        let inventory = dir.join("mutants.json");
        std::fs::write(&inventory, "[{},{}]").unwrap();
        let partial = crate::batch::collect_mutation(&root, &spec, true, false).unwrap();
        assert_eq!(partial.total, Some(2));
        assert_eq!(partial.report.total(), 0);
        assert!(partial.outcomes.is_none());
        let missing = crate::batch::collect_mutation(&root, &spec, false, false).unwrap_err();
        assert!(matches!(missing, crate::batch::BatchError::InvalidMutationReport(_)));
        assert_eq!(missing.to_string(), "missing outcomes.json");
        assert!(!missing.to_string().contains("invalid batch spec"));
        std::fs::remove_file(&inventory).unwrap();
        let zero_diff = crate::batch::collect_mutation(&root, &spec, false, true).unwrap();
        assert_eq!(zero_diff.total, Some(0));
        assert_eq!(zero_diff.report.total(), 0);
        assert!(zero_diff.outcomes.is_none());
        let outcomes = dir.join("outcomes.json");
        std::fs::write(&inventory, "[{},").unwrap();
        std::fs::write(&outcomes, r#"{"outcomes":["#).unwrap();
        let partial = crate::batch::collect_mutation(&root, &spec, true, false).unwrap();
        assert_eq!(partial.total, None);
        assert_eq!(partial.outcomes.unwrap(), br#"{"outcomes":["#);
        let truncated = crate::batch::collect_mutation(&root, &spec, false, false).unwrap_err();
        assert!(matches!(truncated, crate::batch::BatchError::InvalidMutationReport(_)));
        assert!(!truncated.to_string().contains("invalid batch spec"));
        std::fs::remove_file(&outcomes).unwrap();
        std::os::unix::fs::symlink(&inventory, &outcomes).unwrap();
        assert!(matches!(
            crate::batch::collect_mutation(&root, &spec, true, false),
            Err(crate::batch::BatchError::UnsafePath(_))
        ));
        std::fs::remove_dir_all(root).unwrap();
    }

    fn adaptive_backends() -> [crate::batch::BatchBackend; 2] {
        [
            crate::batch::BatchBackend::Podman { binary: std::path::PathBuf::from("podman") },
            crate::batch::BatchBackend::Kubernetes {
                namespace: "garimpo".to_owned(),
                node_name: "homelab-2".to_owned(),
                pvc_name: "garimpo-data".to_owned(),
                image_pull_secrets: Vec::new(),
            },
        ]
    }

    #[tokio::test(start_paused = true)]
    async fn active_job_polling_reduces_60_second_polls_with_adaptive_backoff() {
        let dir = crate::nix::TempDirGuard::create("garimpo-worker-backoff-bench").unwrap();
        let spec = sample_spec(120);
        let run_duration = std::time::Duration::from_secs(60);
        let local_schedule =
            crate::batch::PollSchedule::for_backend(&crate::batch::BatchBackend::Local);
        assert_eq!(
            local_schedule,
            crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(100))
        );

        let fixed_runner = TimedMockRunner::new(Some(run_duration));
        let fixed_report = crate::batch::execute_batch_job_with_schedule(
            &fixed_runner,
            &spec,
            dir.path(),
            local_schedule,
        )
        .await
        .unwrap();
        assert_eq!(fixed_report.state, runner::JobState::Succeeded);
        assert_eq!(fixed_runner.poll_times().len(), 601);

        for backend in adaptive_backends() {
            let runner = TimedMockRunner::new(Some(run_duration));
            let report = crate::batch::execute_batch_job_with_schedule(
                &runner,
                &spec,
                dir.path(),
                crate::batch::PollSchedule::for_backend(&backend),
            )
            .await
            .unwrap();
            assert_eq!(report.state, runner::JobState::Succeeded, "{backend:?}");
            assert_eq!(runner.poll_times().len(), 35, "{backend:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn adaptive_backends_poll_at_the_grace_deadline_before_cancelling() {
        let dir = crate::nix::TempDirGuard::create("garimpo-worker-backoff-deadline").unwrap();
        let spec = sample_spec(10);
        let budget = std::time::Duration::from_secs(
            u64::from(spec.deadline_seconds.get()) + u64::from(crate::batch::POLL_GRACE_SECONDS),
        );

        for backend in adaptive_backends() {
            let schedule = crate::batch::PollSchedule::for_backend(&backend);
            let runner = TimedMockRunner::new(None);
            let deadline = runner.started_at + budget;
            let err =
                crate::batch::execute_batch_job_with_schedule(&runner, &spec, dir.path(), schedule)
                    .await
                    .unwrap_err();
            assert!(
                matches!(err, crate::batch::BatchError::PollLimitExceeded),
                "{backend:?}: {err:?}"
            );
            assert!(runner.was_cancelled(), "{backend:?}");
            assert_eq!(tokio::time::Instant::now(), deadline, "{backend:?}");

            let poll_times = runner.poll_times();
            assert_eq!(poll_times.first(), Some(&runner.started_at), "{backend:?}");
            assert_eq!(poll_times.last(), Some(&deadline), "{backend:?}");
            let mut deltas = poll_times.windows(2).map(|pair| pair[1] - pair[0]);
            let expected_ramp =
                [100, 200, 400, 800, 1_600, 2_000, 2_000].map(std::time::Duration::from_millis);
            assert!(deltas.clone().take(expected_ramp.len()).eq(expected_ramp), "{backend:?}");
            assert!(deltas.all(|delta| delta <= std::time::Duration::from_secs(2)), "{backend:?}");

            let runner = TimedMockRunner::new(Some(budget));
            let report =
                crate::batch::execute_batch_job_with_schedule(&runner, &spec, dir.path(), schedule)
                    .await
                    .unwrap();
            assert_eq!(report.state, runner::JobState::Succeeded, "{backend:?}");
            assert!(!runner.was_cancelled(), "{backend:?}");
            assert_eq!(tokio::time::Instant::now(), runner.started_at + budget, "{backend:?}");
        }
    }

    struct MultiChunkLogRunner {
        payload: Vec<u8>,
    }

    impl runner::Runner for MultiChunkLogRunner {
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
            Box::pin(async move { Ok(runner::JobState::Succeeded) })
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
            Box::pin(async move { Ok(()) })
        }

        fn read_logs<'life0, 'life1, 'async_trait>(
            &'life0 self,
            _handle: &'life1 runner::JobHandle,
            offset: u64,
            max_bytes: usize,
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
                let start =
                    usize::try_from(offset).unwrap_or(self.payload.len()).min(self.payload.len());
                let end = start.saturating_add(max_bytes).min(self.payload.len());
                let bytes = self.payload[start..end].to_vec();
                let next_offset = u64::try_from(end).unwrap_or(u64::MAX);
                Ok(runner::LogChunk { bytes, next_offset, complete: end >= self.payload.len() })
            })
        }
    }

    #[tokio::test]
    async fn pump_available_logs_drains_multiple_chunks_and_collect_crashes_respects_cap() {
        let mut big_log = vec![b'a'; crate::batch::LOG_CHUNK_BYTES * 2 + 128];
        big_log.extend_from_slice(
            b"\n#4096\tDONE   cov: 128 ft: 256 corp: 2/16b exec/s: 2048 rss: 64Mb\n",
        );
        let backend = MultiChunkLogRunner { payload: big_log.clone() };
        let handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
        let (tx, mut rx) = crate::upload::channel();
        let drain_rx = tokio::spawn(async move {
            let mut received = Vec::new();
            while let Some((_stream, chunk, _)) = rx.recv().await {
                received.extend_from_slice(&chunk);
            }
            received
        });
        let mut offset = 0_u64;
        let mut captured = crate::batch::BoundedLogBuffer::new();
        crate::batch::pump_available_logs(&backend, &handle, &mut offset, &mut captured, &tx, 16)
            .await
            .unwrap();
        drop(tx);
        let received = drain_rx.await.unwrap();
        assert_eq!(received, big_log);
        let captured_bytes = captured.into_bytes();
        assert_eq!(captured_bytes, big_log);
        assert_eq!(offset, u64::try_from(big_log.len()).unwrap());
        let parsed = artifacts::libfuzzer::parse_log(&String::from_utf8_lossy(&captured_bytes));
        assert_eq!(parsed.stats.unwrap().executions, 4096);

        let dir = crate::nix::TempDirGuard::create("garimpo-worker-crash-cap").unwrap();
        let crashes_dir = dir.path().join("projects/demo/crashes/run1");
        std::fs::create_dir_all(&crashes_dir).unwrap();
        for index in 0..(crate::batch::CRASH_ARTIFACTS_PER_JOB_MAX + 5) {
            std::fs::write(crashes_dir.join(format!("crash-{index:04}")), b"boom").unwrap();
        }
        let collected = crate::batch::collect_crashes(
            dir.path(),
            &crashes_dir,
            artifacts::libfuzzer::CrashKind::Crash,
        )
        .unwrap();
        assert_eq!(collected.len(), crate::batch::CRASH_ARTIFACTS_PER_JOB_MAX);
        assert_eq!(collected[0].filename, "crash-0000");
        assert_eq!(collected[crate::batch::CRASH_ARTIFACTS_PER_JOB_MAX - 1].filename, "crash-0059");
    }

    #[derive(Clone, Default)]
    struct CapturedLines(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for CapturedLines {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl tracing_subscriber::fmt::MakeWriter<'_> for CapturedLines {
        type Writer = Self;

        fn make_writer(&self) -> Self {
            self.clone()
        }
    }

    impl CapturedLines {
        fn json_lines(&self) -> Vec<serde_json::Value> {
            let text = String::from_utf8(self.0.lock().unwrap().clone()).unwrap();
            text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
        }
    }

    enum ScriptedPoll {
        State(runner::JobState),
        Err(runner::RunnerError),
        Hang,
    }

    enum ScriptedLogRead {
        Ok(Vec<u8>, bool),
        Err406,
        Err503,
    }

    struct ScriptedBatchRunner {
        polls: std::sync::Mutex<std::collections::VecDeque<ScriptedPoll>>,
        log_reads: std::sync::Mutex<std::collections::VecDeque<ScriptedLogRead>>,
        poll_times: std::sync::Mutex<Vec<tokio::time::Instant>>,
        submit_errors: std::sync::Mutex<std::collections::VecDeque<runner::RunnerError>>,
        submits: std::sync::atomic::AtomicUsize,
        repeats_submit: bool,
        cancel_errors: std::sync::Mutex<std::collections::VecDeque<runner::RunnerError>>,
        cancels: std::sync::atomic::AtomicUsize,
    }

    impl ScriptedBatchRunner {
        fn new(polls: Vec<ScriptedPoll>, log_reads: Vec<ScriptedLogRead>) -> Self {
            Self {
                polls: std::sync::Mutex::new(std::collections::VecDeque::from(polls)),
                log_reads: std::sync::Mutex::new(std::collections::VecDeque::from(log_reads)),
                poll_times: std::sync::Mutex::new(Vec::new()),
                submit_errors: std::sync::Mutex::new(std::collections::VecDeque::new()),
                submits: std::sync::atomic::AtomicUsize::new(0),
                repeats_submit: true,
                cancel_errors: std::sync::Mutex::new(std::collections::VecDeque::new()),
                cancels: std::sync::atomic::AtomicUsize::new(0),
            }
        }

        fn failing_submits(errors: Vec<runner::RunnerError>) -> Self {
            Self {
                submit_errors: std::sync::Mutex::new(std::collections::VecDeque::from(errors)),
                ..Self::new(Vec::new(), Vec::new())
            }
        }

        fn failing_cancels(errors: Vec<runner::RunnerError>) -> Self {
            let running = std::iter::repeat_with(|| ScriptedPoll::State(runner::JobState::Running));
            Self {
                cancel_errors: std::sync::Mutex::new(std::collections::VecDeque::from(errors)),
                ..Self::new(running.take(1_000).collect(), Vec::new())
            }
        }
    }

    impl runner::Runner for ScriptedBatchRunner {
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
            Box::pin(async move {
                self.submits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                self.submit_errors.lock().unwrap().pop_front().map_or(Ok(handle), Err)
            })
        }

        fn can_repeat_submit(&self) -> bool {
            self.repeats_submit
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
                self.poll_times.lock().unwrap().push(tokio::time::Instant::now());
                let scripted = self.polls.lock().unwrap().pop_front();
                match scripted {
                    Some(ScriptedPoll::State(state)) => Ok(state),
                    Some(ScriptedPoll::Err(error)) => Err(error),
                    Some(ScriptedPoll::Hang) => std::future::pending().await,
                    None => Ok(runner::JobState::Succeeded),
                }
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
                self.cancels.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                self.cancel_errors.lock().unwrap().pop_front().map_or(Ok(()), Err)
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
                match self.log_reads.lock().unwrap().pop_front() {
                    Some(ScriptedLogRead::Ok(bytes, complete)) => {
                        let next_offset =
                            offset.saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
                        Ok(runner::LogChunk { bytes, next_offset, complete })
                    },
                    Some(ScriptedLogRead::Err406) => Err(runner::RunnerError::KubernetesApi {
                        status: 406,
                        reason: "NotAcceptable".to_owned(),
                        message: "only application/json accepted".to_owned(),
                    }),
                    Some(ScriptedLogRead::Err503) => Err(runner::RunnerError::KubernetesApi {
                        status: 503,
                        reason: "ServiceUnavailable".to_owned(),
                        message: "apiserver unavailable".to_owned(),
                    }),
                    None => Ok(runner::LogChunk {
                        bytes: Vec::new(),
                        next_offset: offset,
                        complete: true,
                    }),
                }
            })
        }
    }

    fn test_stopper() -> crate::process::Stopper {
        crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_secs(600),
            tokio::spawn(std::future::pending()),
        )
    }

    fn pull_block(reason: &str) -> runner::JobState {
        let message = "failed to authorize: 401 Unauthorized";
        runner::JobState::Blocked(runner::StartBlock::new(reason, Some(message)))
    }

    fn api_error(status: u16, reason: &str) -> runner::RunnerError {
        runner::RunnerError::KubernetesApi {
            status,
            reason: reason.to_owned(),
            message: "scripted".to_owned(),
        }
    }

    fn unanswered() -> runner::RunnerError {
        runner::RunnerError::Http {
            context: "kubernetes api request",
            message: "timed out after 30s".to_owned(),
        }
    }

    struct ScriptedRun {
        result: Result<crate::batch::StreamedBatchReport, crate::batch::BatchError>,
        log: String,
        elapsed: std::time::Duration,
        polled_after: Vec<std::time::Duration>,
        submits: usize,
        cancels: usize,
        cancelled: bool,
    }

    async fn run_scripted_polls(
        polls: Vec<ScriptedPoll>,
        deadline_seconds: u32,
        stopper: crate::process::Stopper,
    ) -> ScriptedRun {
        let backend = ScriptedBatchRunner::new(polls, Vec::new());
        run_scripted_backend(&backend, &sample_spec(deadline_seconds), stopper).await
    }

    async fn run_scripted_backend(
        backend: &ScriptedBatchRunner,
        spec: &runner::RunSpec,
        mut stopper: crate::process::Stopper,
    ) -> ScriptedRun {
        let dir = crate::nix::TempDirGuard::create("garimpo-worker-scripted-polls").unwrap();
        let (logs, mut rx) = crate::upload::channel();
        let drained = tokio::spawn(async move {
            let mut received = Vec::new();
            while let Some((_stream, chunk, _)) = rx.recv().await {
                received.extend_from_slice(&chunk);
            }
            String::from_utf8(received).unwrap()
        });
        let started = tokio::time::Instant::now();
        let result = crate::batch::execute_leased_batch_job(
            backend,
            spec,
            dir.path(),
            crate::batch::PollSchedule::fixed(std::time::Duration::from_secs(1)),
            &logs,
            &mut stopper,
        )
        .await;
        let elapsed = started.elapsed();
        drop(logs);
        let poll_times = backend.poll_times.lock().unwrap().clone();
        let cancels = backend.cancels.load(std::sync::atomic::Ordering::SeqCst);
        ScriptedRun {
            result,
            log: drained.await.unwrap(),
            elapsed,
            polled_after: poll_times.into_iter().map(|at| at - started).collect(),
            submits: backend.submits.load(std::sync::atomic::Ordering::SeqCst),
            cancels,
            cancelled: cancels > 0,
        }
    }

    async fn run_scripted(
        polls: Vec<runner::JobState>,
        deadline_seconds: u32,
    ) -> (Result<runner::JobState, crate::batch::BatchError>, String, std::time::Duration, bool)
    {
        let polls = polls.into_iter().map(ScriptedPoll::State).collect();
        let run = run_scripted_polls(polls, deadline_seconds, test_stopper()).await;
        (run.result.map(|report| report.state), run.log, run.elapsed, run.cancelled)
    }

    fn failing_polls() -> Vec<ScriptedPoll> {
        std::iter::repeat_with(|| ScriptedPoll::Err(unanswered())).take(1_000).collect()
    }

    fn lease_lost_after(wait: std::time::Duration) -> crate::process::Stopper {
        crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_hours(1),
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                crate::process::StopCause::LeaseLost
            }),
        )
    }

    const POLL_FAILED_LINE: &str = concat!(
        "[garimpo-worker] can't read the batch job's status, trying again for up to 5m: ",
        "kubernetes api request: timed out after 30s\n",
    );

    #[tokio::test(start_paused = true)]
    async fn failed_poll_is_retried_and_the_log_says_once_that_it_failed_and_recovered() {
        let recovered = |after: &str| {
            format!("[garimpo-worker] the batch job's status can be read again, after {after}\n")
        };

        let one_failure = vec![
            ScriptedPoll::State(runner::JobState::Running),
            ScriptedPoll::Err(unanswered()),
            ScriptedPoll::State(runner::JobState::Running),
            ScriptedPoll::State(runner::JobState::Succeeded),
        ];
        let run = run_scripted_polls(one_failure, 400, test_stopper()).await;
        assert_eq!(run.result.unwrap().state, runner::JobState::Succeeded);
        assert_eq!(run.log, format!("{POLL_FAILED_LINE}{}", recovered("1s")));
        assert_eq!(run.polled_after, [0, 1, 2, 3].map(std::time::Duration::from_secs));
        assert!(!run.cancelled);

        let several_failures = vec![
            ScriptedPoll::Err(unanswered()),
            ScriptedPoll::Err(api_error(503, "ServiceUnavailable")),
            ScriptedPoll::Err(api_error(429, "TooManyRequests")),
            ScriptedPoll::State(runner::JobState::Succeeded),
        ];
        let run = run_scripted_polls(several_failures, 400, test_stopper()).await;
        assert_eq!(run.result.unwrap().state, runner::JobState::Succeeded);
        assert_eq!(run.log, format!("{POLL_FAILED_LINE}{}", recovered("7s")));
        assert_eq!(run.polled_after, [0, 1, 3, 7].map(std::time::Duration::from_secs));
    }

    #[tokio::test(start_paused = true)]
    async fn each_answer_restarts_the_time_allowed_for_failed_polls() {
        let polls = (0..200)
            .flat_map(|_| {
                [ScriptedPoll::Err(unanswered()), ScriptedPoll::State(runner::JobState::Running)]
            })
            .collect();

        let run = run_scripted_polls(polls, 600, test_stopper()).await;

        assert_eq!(run.result.unwrap().state, runner::JobState::Succeeded);
        assert!(run.elapsed > crate::batch::OUTAGE_MAX, "{:?}", run.elapsed);
    }

    #[tokio::test(start_paused = true)]
    async fn polls_that_keep_failing_end_the_job_with_the_last_error() {
        let run = run_scripted_polls(failing_polls(), 3_600, test_stopper()).await;

        assert_eq!(
            run.result.unwrap_err().to_string(),
            "kubernetes api request: timed out after 30s",
        );
        assert_eq!(run.log, POLL_FAILED_LINE);
        assert_eq!(run.elapsed, crate::batch::OUTAGE_MAX);
        assert_eq!(
            run.polled_after,
            [0, 1, 3, 7, 15, 31, 61, 91, 121, 151, 181, 211, 241, 271, 300]
                .map(std::time::Duration::from_secs),
        );
    }

    #[tokio::test(start_paused = true)]
    async fn job_deadline_still_applies_while_polls_fail() {
        let deadline = std::num::NonZeroU32::new(10).unwrap();
        let budget = crate::batch::poll_budget(deadline);
        assert!(budget < crate::batch::OUTAGE_MAX);

        let run = run_scripted_polls(failing_polls(), deadline.get(), test_stopper()).await;

        let error = run.result.unwrap_err();
        assert!(matches!(error, crate::batch::BatchError::PollLimitExceeded), "{error:?}");
        assert_eq!(run.elapsed, budget);
        assert!(run.cancelled);
    }

    #[tokio::test(start_paused = true)]
    async fn permanent_poll_error_ends_the_job_at_once() {
        let permanent = [
            runner::RunnerError::NotFound { handle: "garimpo-1".to_owned() },
            api_error(403, "Forbidden"),
            runner::RunnerError::Parse {
                context: "kubernetes job status",
                message: "expected value".to_owned(),
            },
        ];
        for error in permanent {
            let expected = error.to_string();
            let run = run_scripted_polls(vec![ScriptedPoll::Err(error)], 400, test_stopper()).await;
            assert_eq!(run.result.unwrap_err().to_string(), expected);
            assert_eq!(run.log, "", "{expected}");
            assert_eq!(run.elapsed, std::time::Duration::ZERO, "{expected}");
            assert_eq!(run.polled_after.len(), 1, "{expected}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn failed_polls_leave_it_unknown_whether_the_job_started() {
        let ended_unseen = vec![
            ScriptedPoll::State(runner::JobState::Pending),
            ScriptedPoll::Err(unanswered()),
            ScriptedPoll::State(runner::JobState::TimedOut),
        ];
        let run = run_scripted_polls(ended_unseen, 400, test_stopper()).await;
        assert_eq!(run.result.unwrap().state, runner::JobState::TimedOut);

        let block = || ScriptedPoll::State(pull_block("ImagePullBackOff"));
        let mut blocked_around_an_outage = vec![block()];
        blocked_around_an_outage.extend(failing_polls().into_iter().take(8));
        blocked_around_an_outage.extend([block(), ScriptedPoll::State(runner::JobState::Running)]);
        let run = run_scripted_polls(blocked_around_an_outage, 400, test_stopper()).await;
        assert_eq!(run.result.unwrap().state, runner::JobState::Succeeded);
        assert!(run.elapsed > crate::batch::START_GRACE, "{:?}", run.elapsed);
        assert!(!run.cancelled);
    }

    #[tokio::test(start_paused = true)]
    async fn lost_lease_is_noticed_between_retries_and_during_an_unanswered_retry() {
        let lost_after = std::time::Duration::from_secs(10);
        let unanswered_retry = vec![ScriptedPoll::Err(unanswered()), ScriptedPoll::Hang];

        for (polls, polled) in [(failing_polls(), 4), (unanswered_retry, 2)] {
            let run = run_scripted_polls(polls, 400, lease_lost_after(lost_after)).await;
            let report = run.result.unwrap();
            assert_eq!(report.state, runner::JobState::Cancelled);
            assert_eq!(report.stopped_by, Some(crate::process::StopCause::LeaseLost));
            assert_eq!(run.elapsed, lost_after);
            assert_eq!(run.polled_after.len(), polled);
            assert!(run.cancelled);
        }
    }

    fn already_exists() -> runner::RunnerError {
        runner::RunnerError::AlreadyExists { handle: "garimpo-1".to_owned() }
    }

    const UNANSWERED: &str = "kubernetes api request: timed out after 30s";

    #[tokio::test(start_paused = true)]
    async fn unanswered_submit_is_repeated_and_finds_the_job_it_created() {
        let expected_log = format!(
            "[garimpo-worker] can't submit the batch job, trying again for up to 5m: \
             {UNANSWERED}\n\
             [garimpo-worker] the batch job is submitted, after 3s\n",
        );
        for last_answer in [None, Some(already_exists())] {
            let mut errors = vec![unanswered(), api_error(503, "ServiceUnavailable")];
            errors.extend(last_answer);
            let backend = ScriptedBatchRunner::failing_submits(errors);
            let run = run_scripted_backend(&backend, &sample_spec(400), test_stopper()).await;
            assert_eq!(run.result.unwrap().state, runner::JobState::Succeeded);
            assert_eq!(run.log, expected_log);
            assert_eq!(run.submits, 3);
            assert!(!run.cancelled);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn submit_is_not_repeated_after_a_refusal_or_on_a_backend_that_cannot() {
        for error in [already_exists(), api_error(403, "Forbidden")] {
            let expected = error.to_string();
            let backend = ScriptedBatchRunner::failing_submits(vec![error]);
            let run = run_scripted_backend(&backend, &sample_spec(400), test_stopper()).await;
            assert_eq!(run.result.unwrap_err().to_string(), expected);
            assert_eq!((run.submits, run.log.as_str()), (1, ""));
        }

        let backend = ScriptedBatchRunner {
            repeats_submit: false,
            ..ScriptedBatchRunner::failing_submits(vec![unanswered()])
        };
        let run = run_scripted_backend(&backend, &sample_spec(400), test_stopper()).await;
        assert_eq!(run.result.unwrap_err().to_string(), UNANSWERED);
        assert_eq!((run.submits, run.log.as_str()), (1, ""));
    }

    #[tokio::test(start_paused = true)]
    async fn submits_that_keep_failing_end_at_the_limit_or_when_the_lease_is_lost() {
        let failing = || std::iter::repeat_with(unanswered).take(1_000).collect();

        let backend = ScriptedBatchRunner::failing_submits(failing());
        let run = run_scripted_backend(&backend, &sample_spec(400), test_stopper()).await;
        assert_eq!(run.result.unwrap_err().to_string(), UNANSWERED);
        assert_eq!(run.elapsed, crate::batch::OUTAGE_MAX);

        let lost_after = std::time::Duration::from_secs(10);
        let backend = ScriptedBatchRunner::failing_submits(failing());
        let run =
            run_scripted_backend(&backend, &sample_spec(400), lease_lost_after(lost_after)).await;
        let report = run.result.unwrap();
        assert_eq!(report.state, runner::JobState::Cancelled);
        assert_eq!(report.stopped_by, Some(crate::process::StopCause::LeaseLost));
        assert_eq!(run.elapsed, lost_after);
        assert_eq!(run.cancels, 1);
        assert_eq!(run.polled_after, Vec::<std::time::Duration>::new());
    }

    fn mutation_spec() -> runner::RunSpec {
        runner::RunSpec { kind: runner::RunKind::Mutation, ..sample_spec(3_600) }
    }

    fn stopper_with_limit(
        limit: std::time::Duration,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> crate::process::Stopper {
        crate::process::Stopper::new(shutdown, limit, tokio::spawn(std::future::pending()))
    }

    #[tokio::test(start_paused = true)]
    async fn unanswered_stop_at_the_time_limit_is_repeated_and_keeps_the_results() {
        let limit = std::time::Duration::from_secs(10);
        let never = tokio_util::sync::CancellationToken::new();

        let backend = ScriptedBatchRunner::failing_cancels(vec![unanswered(), unanswered()]);
        let stopper = stopper_with_limit(limit, never.clone());
        let run = run_scripted_backend(&backend, &mutation_spec(), stopper).await;
        let report = run.result.unwrap();
        assert_eq!(report.state, runner::JobState::TimedOut);
        assert_eq!(report.stopped_by, Some(crate::process::StopCause::TimedOut));
        assert_eq!(
            run.log,
            format!(
                "[garimpo-worker] can't stop the batch job, trying again for up to 5m: \
                 {UNANSWERED}\n\
                 [garimpo-worker] the batch job is stopped, after 3s\n",
            ),
        );
        assert_eq!(run.cancels, 3);

        let failing = std::iter::repeat_with(unanswered).take(1_000).collect();
        let backend = ScriptedBatchRunner::failing_cancels(failing);
        let stopper = stopper_with_limit(limit, never);
        let run = run_scripted_backend(&backend, &mutation_spec(), stopper).await;
        assert_eq!(run.result.unwrap_err().to_string(), UNANSWERED);
        assert_eq!(run.elapsed, limit + crate::batch::OUTAGE_MAX);
    }

    #[tokio::test(start_paused = true)]
    async fn stop_is_not_repeated_for_a_lost_lease_or_past_a_shutdown() {
        let lost_after = std::time::Duration::from_secs(10);
        let backend = ScriptedBatchRunner::failing_cancels(vec![unanswered()]);
        let run =
            run_scripted_backend(&backend, &mutation_spec(), lease_lost_after(lost_after)).await;
        assert_eq!(run.result.unwrap_err().to_string(), UNANSWERED);
        assert_eq!((run.cancels, run.elapsed), (1, lost_after));

        let shutdown = tokio_util::sync::CancellationToken::new();
        let limit = std::time::Duration::from_secs(10);
        let shutdown_after = std::time::Duration::from_secs(15);
        let trigger = shutdown.clone();
        tokio::spawn(async move {
            tokio::time::sleep(shutdown_after).await;
            trigger.cancel();
        });
        let failing = std::iter::repeat_with(unanswered).take(1_000).collect();
        let backend = ScriptedBatchRunner::failing_cancels(failing);
        let stopper = stopper_with_limit(limit, shutdown);
        let run = run_scripted_backend(&backend, &mutation_spec(), stopper).await;
        assert_eq!(run.result.unwrap_err().to_string(), UNANSWERED);
        assert_eq!(run.elapsed, shutdown_after);
    }

    #[tokio::test(start_paused = true)]
    async fn unpullable_image_fails_early_with_the_kubernetes_reason_in_the_log() {
        let mut polls = vec![runner::JobState::Pending, pull_block("ErrImagePull")];
        polls.extend(std::iter::repeat_n(pull_block("ImagePullBackOff"), 1_000));

        let (result, log, elapsed, cancelled) = run_scripted(polls, 400).await;

        let error = result.unwrap_err();
        assert_eq!(
            error.to_string(),
            "batch job never started: ImagePullBackOff: failed to authorize: 401 Unauthorized",
        );
        assert_eq!(
            log,
            concat!(
                "[garimpo-worker] waiting for the batch job to start: ",
                "ErrImagePull: failed to authorize: 401 Unauthorized\n",
                "[garimpo-worker] waiting for the batch job to start: ",
                "ImagePullBackOff: failed to authorize: 401 Unauthorized\n",
            ),
        );
        assert_eq!(elapsed, std::time::Duration::from_secs(1) + crate::batch::START_GRACE);
        assert!(cancelled);
    }

    #[tokio::test(start_paused = true)]
    async fn job_that_recovers_from_a_pull_error_keeps_its_own_outcome() {
        let mut polls = vec![pull_block("ErrImagePull"); 60];
        polls.extend(std::iter::repeat_n(runner::JobState::Running, 300));
        polls.extend([runner::JobState::Pending, runner::JobState::TimedOut]);

        let (result, _, _, cancelled) = run_scripted(polls, 400).await;

        assert_eq!(result.unwrap(), runner::JobState::TimedOut);
        assert!(!cancelled);
    }

    #[tokio::test(start_paused = true)]
    async fn cleared_start_block_restarts_the_grace_and_is_not_blamed_for_the_deadline() {
        let mut polls = vec![pull_block("Unschedulable"); 10];
        polls.extend(std::iter::repeat_n(runner::JobState::Pending, 200));
        polls.extend(vec![pull_block("ErrImagePull"); 10]);
        polls.extend([runner::JobState::Running, runner::JobState::Succeeded]);
        let (result, _, _, cancelled) = run_scripted(polls, 400).await;
        assert_eq!(result.unwrap(), runner::JobState::Succeeded);
        assert!(!cancelled);

        let mut polls = vec![pull_block("Unschedulable"); 10];
        polls.extend(std::iter::repeat_n(runner::JobState::Pending, 130));
        polls.push(runner::JobState::TimedOut);
        let (result, _, _, _) = run_scripted(polls, 30).await;
        assert!(matches!(
            result.unwrap_err(),
            crate::batch::BatchError::NeverStarted(block) if block.reason() == "DeadlineExceeded"
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn deadline_before_any_container_ran_is_not_a_fuzzing_timeout() {
        let mut polls = vec![runner::JobState::Pending; 150];
        polls.push(runner::JobState::TimedOut);

        let (result, _, _, _) = run_scripted(polls, 30).await;

        assert!(matches!(
            result.unwrap_err(),
            crate::batch::BatchError::NeverStarted(block) if block.reason() == "DeadlineExceeded"
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn execute_leased_batch_job_emits_one_warn_with_count_for_repeated_log_failures() {
        use tracing::instrument::WithSubscriber as _;

        let dir = crate::nix::TempDirGuard::create("garimpo-worker-log-warn-dedup").unwrap();
        let schedule = crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(10));

        let spec = sample_spec(30);
        let expected_handle = runner::JobHandle::for_run(spec.run_id);
        let runner = ScriptedBatchRunner::new(
            vec![
                ScriptedPoll::State(runner::JobState::Running),
                ScriptedPoll::State(runner::JobState::Running),
                ScriptedPoll::State(runner::JobState::Running),
                ScriptedPoll::State(runner::JobState::Succeeded),
            ],
            vec![
                ScriptedLogRead::Err503,
                ScriptedLogRead::Err406,
                ScriptedLogRead::Err406,
                ScriptedLogRead::Err406,
                ScriptedLogRead::Err406,
            ],
        );
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let lines = CapturedLines::default();
        let subscriber = crate::logging::subscriber(
            crate::logging::LogFormat::Json,
            tracing_subscriber::EnvFilter::new("garimpo_worker::batch=debug"),
            lines.clone(),
        );
        let report = crate::batch::execute_leased_batch_job(
            &runner,
            &spec,
            dir.path(),
            schedule,
            &logs,
            &mut stopper,
        )
        .with_subscriber(subscriber)
        .await
        .unwrap();
        assert_eq!(report.state, runner::JobState::Succeeded);
        let events = lines.json_lines();
        let debug_events: Vec<&serde_json::Value> =
            events.iter().filter(|event| event["level"] == "DEBUG").collect();
        let warn_events: Vec<&serde_json::Value> =
            events.iter().filter(|event| event["level"] == "WARN").collect();
        assert_eq!(debug_events.len(), 5, "{events:?}");
        assert_eq!(debug_events[0]["failures"], 1);
        assert!(
            debug_events[0]["error"]
                .as_str()
                .is_some_and(|msg| msg.contains("503 (ServiceUnavailable)")),
            "{:?}",
            debug_events[0],
        );
        assert_eq!(debug_events[4]["failures"], 5);
        assert_eq!(warn_events.len(), 1, "{events:?}");
        assert_eq!(warn_events[0]["level"], "WARN");
        assert_eq!(warn_events[0]["target"], "garimpo_worker::batch");
        assert_eq!(warn_events[0]["message"], "batch log read failed");
        assert_eq!(warn_events[0]["handle"], expected_handle.as_str());
        assert_eq!(warn_events[0]["failures"], 5);
        assert!(
            warn_events[0]["error"].as_str().is_some_and(|msg| msg.contains("406 (NotAcceptable)")),
            "{:?}",
            warn_events[0],
        );

        let final_only_spec = sample_spec(30);
        let final_only_runner = ScriptedBatchRunner::new(
            vec![ScriptedPoll::State(runner::JobState::Succeeded)],
            vec![ScriptedLogRead::Ok(Vec::new(), false), ScriptedLogRead::Err406],
        );
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let lines = CapturedLines::default();
        let subscriber = crate::logging::subscriber(
            crate::logging::LogFormat::Json,
            tracing_subscriber::EnvFilter::new("warn"),
            lines.clone(),
        );
        crate::batch::execute_leased_batch_job(
            &final_only_runner,
            &final_only_spec,
            dir.path(),
            schedule,
            &logs,
            &mut stopper,
        )
        .with_subscriber(subscriber)
        .await
        .unwrap();
        let events = lines.json_lines();
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(events[0]["failures"], 1);

        let early_err_spec = sample_spec(30);
        let early_err_runner = ScriptedBatchRunner::new(
            vec![
                ScriptedPoll::State(runner::JobState::Running),
                ScriptedPoll::Err(api_error(403, "Forbidden")),
            ],
            vec![ScriptedLogRead::Err406, ScriptedLogRead::Err406],
        );
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let lines = CapturedLines::default();
        let subscriber = crate::logging::subscriber(
            crate::logging::LogFormat::Json,
            tracing_subscriber::EnvFilter::new("warn"),
            lines.clone(),
        );
        let err = crate::batch::execute_leased_batch_job(
            &early_err_runner,
            &early_err_spec,
            dir.path(),
            schedule,
            &logs,
            &mut stopper,
        )
        .with_subscriber(subscriber)
        .await
        .unwrap_err();
        assert!(matches!(err, crate::batch::BatchError::Runner(_)), "{err:?}");
        let events = lines.json_lines();
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(events[0]["failures"], 2);

        let ok_spec = sample_spec(30);
        let fuzz_log = concat!(
            "#2\tINITED cov: 12 ft: 24 corp: 2/16b lim: 4 exec/s: 0 rss: 32Mb\n",
            "#4096\tDONE   cov: 128 ft: 256 corp: 6/48b lim: 4096 exec/s: 2048 rss: 40Mb\n",
        );
        let ok_runner = ScriptedBatchRunner::new(
            vec![ScriptedPoll::State(runner::JobState::Succeeded)],
            vec![ScriptedLogRead::Ok(fuzz_log.as_bytes().to_vec(), true)],
        );
        let (logs, mut rx) = crate::upload::channel();
        let drain_rx = tokio::spawn(async move {
            let mut received = Vec::new();
            while let Some((_stream, chunk, _)) = rx.recv().await {
                received.extend_from_slice(&chunk);
            }
            received
        });
        let mut stopper = test_stopper();
        let lines = CapturedLines::default();
        let subscriber = crate::logging::subscriber(
            crate::logging::LogFormat::Json,
            tracing_subscriber::EnvFilter::new("warn"),
            lines.clone(),
        );
        let ok_report = crate::batch::execute_leased_batch_job(
            &ok_runner,
            &ok_spec,
            dir.path(),
            schedule,
            &logs,
            &mut stopper,
        )
        .with_subscriber(subscriber)
        .await
        .unwrap();
        drop(logs);
        let streamed = drain_rx.await.unwrap();
        assert_eq!(streamed, fuzz_log.as_bytes());
        assert_eq!(ok_report.logs, fuzz_log);
        let stats = ok_report.libfuzzer_report.unwrap().stats.unwrap();
        assert_eq!(stats.corpus_count, 6);
        assert_eq!(stats.execs_per_sec, 2048);
        assert_eq!(lines.json_lines(), Vec::<serde_json::Value>::new());
    }

    #[tokio::test(start_paused = true)]
    async fn collect_after_submit_handles_start_blocks_failed_polls_and_deadline_timeouts() {
        use tracing::instrument::WithSubscriber as _;

        let dir = crate::nix::TempDirGuard::create("garimpo-worker-collect-start-block").unwrap();
        let schedule = crate::batch::PollSchedule::fixed(std::time::Duration::from_secs(1));

        let spec = sample_spec(400);
        let handle = runner::JobHandle::for_run(spec.run_id);
        let mut polls = vec![runner::JobState::Pending, pull_block("ErrImagePull")];
        polls.extend(std::iter::repeat_n(pull_block("ImagePullBackOff"), 1_000));
        let backend = ScriptedBatchRunner::new(
            polls.into_iter().map(ScriptedPoll::State).collect(),
            Vec::new(),
        );
        let lines = CapturedLines::default();
        let subscriber = crate::logging::subscriber(
            crate::logging::LogFormat::Json,
            tracing_subscriber::EnvFilter::new("warn"),
            lines.clone(),
        );
        let started = tokio::time::Instant::now();
        let err = crate::batch::collect_after_submit(&backend, &spec, handle, dir.path(), schedule)
            .with_subscriber(subscriber)
            .await
            .unwrap_err();
        let elapsed = started.elapsed();
        assert_eq!(
            err.to_string(),
            "batch job never started: ImagePullBackOff: failed to authorize: 401 Unauthorized",
        );
        assert_eq!(elapsed, std::time::Duration::from_secs(1) + crate::batch::START_GRACE);
        assert_eq!(backend.cancels.load(std::sync::atomic::Ordering::SeqCst), 1);
        let events = lines.json_lines();
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0]["message"], "batch job has not started");
        assert_eq!(events[1]["message"], "batch job has not started");

        let flaky_spec = sample_spec(400);
        let flaky_handle = runner::JobHandle::for_run(flaky_spec.run_id);
        let flaky_backend = ScriptedBatchRunner::new(
            vec![ScriptedPoll::Err(unanswered()), ScriptedPoll::Err(unanswered())],
            Vec::new(),
        );
        let lines = CapturedLines::default();
        let subscriber = crate::logging::subscriber(
            crate::logging::LogFormat::Json,
            tracing_subscriber::EnvFilter::new("warn"),
            lines.clone(),
        );
        let report = crate::batch::collect_after_submit(
            &flaky_backend,
            &flaky_spec,
            flaky_handle,
            dir.path(),
            schedule,
        )
        .with_subscriber(subscriber)
        .await
        .unwrap();
        assert_eq!(report.state, runner::JobState::Succeeded);
        let events = lines.json_lines();
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0]["message"], "can't read the batch job's status, trying again");
        assert_eq!(events[1]["message"], "the batch job's status can be read again");

        let deadline_spec = sample_spec(30);
        let deadline_handle = runner::JobHandle::for_run(deadline_spec.run_id);
        let mut deadline_polls = vec![runner::JobState::Pending; 10];
        deadline_polls.push(runner::JobState::TimedOut);
        let deadline_backend = ScriptedBatchRunner::new(
            deadline_polls.into_iter().map(ScriptedPoll::State).collect(),
            Vec::new(),
        );
        let deadline_err = crate::batch::collect_after_submit(
            &deadline_backend,
            &deadline_spec,
            deadline_handle,
            dir.path(),
            schedule,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            deadline_err,
            crate::batch::BatchError::NeverStarted(block) if block.reason() == "DeadlineExceeded"
        ));
        assert_eq!(deadline_backend.cancels.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn scan_crashes_handles_missing_dir_symlinks_and_sorted_sha256_output() {
        let dir = crate::nix::TempDirGuard::create("garimpo-worker-scan-crashes").unwrap();
        let missing = dir.path().join("projects/demo/crashes/missing");
        assert_eq!(crate::batch::scan_crashes(dir.path(), &missing).unwrap(), Vec::new());

        let target = dir.path().join("projects/demo/crashes/target");
        std::fs::create_dir_all(&target).unwrap();
        let symlink_dir = dir.path().join("projects/demo/crashes/symlinked");
        std::os::unix::fs::symlink(&target, &symlink_dir).unwrap();
        assert!(matches!(
            crate::batch::scan_crashes(dir.path(), &symlink_dir),
            Err(crate::batch::BatchError::UnsafePath(_))
        ));

        let regular_file = dir.path().join("projects/demo/crashes/not-a-dir");
        std::fs::write(&regular_file, b"file").unwrap();
        assert!(matches!(
            crate::batch::scan_crashes(dir.path(), &regular_file),
            Err(crate::batch::BatchError::UnsafePath(_))
        ));

        let crashes_dir = dir.path().join("projects/demo/crashes/run1");
        std::fs::create_dir_all(crashes_dir.join("nested")).unwrap();
        std::fs::write(crashes_dir.join("crash-z"), b"alpha").unwrap();
        std::fs::write(crashes_dir.join("crash-a"), b"beta-payload").unwrap();

        let recorded = crate::batch::scan_crashes(dir.path(), &crashes_dir).unwrap();
        assert_eq!(
            recorded,
            vec![
                crate::batch::RecordedCrash {
                    relative_path: "projects/demo/crashes/run1/crash-a".to_owned(),
                    size_bytes: 12,
                    sha256_hex: "3baf89640a80492f8875fb50360a1c9d64ac051169ec6916e4fe5a8578859e27"
                        .to_owned(),
                },
                crate::batch::RecordedCrash {
                    relative_path: "projects/demo/crashes/run1/crash-z".to_owned(),
                    size_bytes: 5,
                    sha256_hex: "8ed3f6ad685b959ead7022518e1af76cd816f8e8ec7ccdda1ed4018e8f2223f8"
                        .to_owned(),
                },
            ],
        );
    }

    #[tokio::test]
    async fn fuzz_run_keeps_stats_and_crashes_when_corpus_exceeds_scan_limit() {
        let dir = crate::nix::TempDirGuard::create("garimpo-worker-over-limit-fuzz").unwrap();
        let spec = sample_spec(30);
        let corpus_dir =
            dir.path().join(format!("projects/{}/corpus/{}", spec.project_slug, spec.target_name));
        let crashes_dir =
            dir.path().join(format!("projects/{}/crashes/{}", spec.project_slug, spec.run_id));
        std::fs::create_dir_all(&corpus_dir).unwrap();
        std::fs::create_dir_all(&crashes_dir).unwrap();
        for index in 0..=crate::batch::DIR_ENTRIES_MAX {
            std::fs::write(corpus_dir.join(format!("f-{index:06}")), b"a").unwrap();
        }
        std::fs::write(crashes_dir.join("crash-deadbeef"), b"boom").unwrap();

        let log_line =
            b"#4096\tDONE   cov: 4594 ft: 9100 corp: 100001/100Kb exec/s: 2048 rss: 128Mb\n"
                .to_vec();
        let backend = ScriptedBatchRunner::new(
            vec![ScriptedPoll::State(runner::JobState::Succeeded)],
            vec![ScriptedLogRead::Ok(log_line, true)],
        );
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_secs(60),
            tokio::spawn(std::future::pending()),
        );
        let report = crate::batch::execute_leased_batch_job(
            &backend,
            &spec,
            dir.path(),
            crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
            &logs,
            &mut stopper,
        )
        .await
        .unwrap();

        assert_eq!(report.state, runner::JobState::Succeeded);
        assert!(report.corpus_scan_truncated);
        assert_eq!(report.corpus_files, crate::batch::DIR_ENTRIES_MAX);
        assert_eq!(report.crashes.len(), 1);
        assert_eq!(report.crashes[0].payload, b"boom");
        let stats = report.libfuzzer_report.unwrap().stats.unwrap();
        assert_eq!(stats.executions, 4096);
        assert_eq!(stats.coverage_edges, 4594);
    }

    #[tokio::test]
    async fn fuzz_run_collects_crashes_on_gate_veto_and_shutdown_without_scanning_corpus() {
        for cause in [crate::process::StopCause::GateVetoed, crate::process::StopCause::Shutdown] {
            let dir = crate::nix::TempDirGuard::create("garimpo-worker-salvage-fuzz-stop").unwrap();
            let spec = sample_spec(30);
            let corpus_dir = dir
                .path()
                .join(format!("projects/{}/corpus/{}", spec.project_slug, spec.target_name));
            let crashes_dir =
                dir.path().join(format!("projects/{}/crashes/{}", spec.project_slug, spec.run_id));
            std::fs::create_dir_all(&corpus_dir).unwrap();
            std::fs::create_dir_all(&crashes_dir).unwrap();
            std::fs::write(corpus_dir.join("seed-1"), b"corpus-bytes").unwrap();
            std::fs::write(crashes_dir.join("crash-deadbeef"), b"boom").unwrap();

            let log_line =
                b"#1024\tDONE   cov: 120 ft: 240 corp: 5/64b exec/s: 512 rss: 64Mb\n".to_vec();
            let backend = ScriptedBatchRunner::new(
                vec![ScriptedPoll::State(runner::JobState::Running)],
                vec![ScriptedLogRead::Ok(log_line, true)],
            );
            let (logs, _rx) = crate::upload::channel();
            let shutdown = tokio_util::sync::CancellationToken::new();
            let gate = tokio_util::sync::CancellationToken::new();
            let mut stopper = crate::process::Stopper::new(
                shutdown.clone(),
                std::time::Duration::from_secs(60),
                tokio::spawn(std::future::pending()),
            )
            .with_gate_cancel(gate.clone());
            match cause {
                crate::process::StopCause::GateVetoed => gate.cancel(),
                crate::process::StopCause::Shutdown => shutdown.cancel(),
                _ => unreachable!(),
            }

            let report = crate::batch::execute_leased_batch_job(
                &backend,
                &spec,
                dir.path(),
                crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
                &logs,
                &mut stopper,
            )
            .await
            .unwrap();

            assert_eq!(report.stopped_by, Some(cause));
            assert_eq!(report.corpus_files, 0);
            assert_eq!(report.corpus_total_bytes, 0);
            assert!(!report.corpus_scan_truncated);
            assert_eq!(report.crashes.len(), 1);
            assert_eq!(report.crashes[0].payload, b"boom");
            let stats = report.libfuzzer_report.unwrap().stats.unwrap();
            assert_eq!(stats.executions, 1024);
            assert_eq!(stats.coverage_edges, 120);
        }
    }

    #[tokio::test]
    async fn fuzz_run_stop_falls_back_to_empty_crashes_when_collection_fails() {
        for cause in [crate::process::StopCause::GateVetoed, crate::process::StopCause::Shutdown] {
            let dir = crate::nix::TempDirGuard::create("garimpo-worker-salvage-fuzz-err").unwrap();
            let spec = sample_spec(30);
            let crashes_dir =
                dir.path().join(format!("projects/{}/crashes/{}", spec.project_slug, spec.run_id));
            std::fs::create_dir_all(&crashes_dir).unwrap();
            let oversized = std::fs::File::create(crashes_dir.join("crash-oversized")).unwrap();
            let limit = u64::try_from(crate::batch::CRASH_ARTIFACT_BYTES_MAX).unwrap();
            oversized.set_len(limit + 1).unwrap();

            let backend = ScriptedBatchRunner::new(
                vec![ScriptedPoll::State(runner::JobState::Running)],
                Vec::new(),
            );
            let (logs, _rx) = crate::upload::channel();
            let shutdown = tokio_util::sync::CancellationToken::new();
            let gate = tokio_util::sync::CancellationToken::new();
            let mut stopper = crate::process::Stopper::new(
                shutdown.clone(),
                std::time::Duration::from_secs(60),
                tokio::spawn(std::future::pending()),
            )
            .with_gate_cancel(gate.clone());
            match cause {
                crate::process::StopCause::GateVetoed => gate.cancel(),
                crate::process::StopCause::Shutdown => shutdown.cancel(),
                _ => unreachable!(),
            }

            let report = crate::batch::execute_leased_batch_job(
                &backend,
                &spec,
                dir.path(),
                crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
                &logs,
                &mut stopper,
            )
            .await
            .unwrap();

            assert_eq!(report.stopped_by, Some(cause));
            assert_eq!(report.crashes, Vec::new());
        }
    }

    #[tokio::test]
    async fn cancelled_lease_lost_and_mutation_stop_skip_crash_collection() {
        let cases = [
            (sample_spec(30), crate::process::StopCause::Cancelled),
            (sample_spec(30), crate::process::StopCause::LeaseLost),
            (mutation_spec(), crate::process::StopCause::GateVetoed),
            (mutation_spec(), crate::process::StopCause::Shutdown),
        ];
        for (spec, cause) in cases {
            let dir =
                crate::nix::TempDirGuard::create("garimpo-worker-skip-crash-salvage").unwrap();
            let crashes_dir =
                dir.path().join(format!("projects/{}/crashes/{}", spec.project_slug, spec.run_id));
            std::fs::create_dir_all(&crashes_dir).unwrap();
            std::fs::write(crashes_dir.join("crash-deadbeef"), b"boom").unwrap();

            let backend = ScriptedBatchRunner::new(
                vec![ScriptedPoll::State(runner::JobState::Running)],
                Vec::new(),
            );
            let (logs, _rx) = crate::upload::channel();
            let shutdown = tokio_util::sync::CancellationToken::new();
            let gate = tokio_util::sync::CancellationToken::new();
            let keeper = match cause {
                crate::process::StopCause::Cancelled => {
                    tokio::spawn(std::future::ready(crate::process::StopCause::Cancelled))
                },
                crate::process::StopCause::LeaseLost => {
                    tokio::spawn(std::future::ready(crate::process::StopCause::LeaseLost))
                },
                _ => tokio::spawn(std::future::pending()),
            };
            let mut stopper = crate::process::Stopper::new(
                shutdown.clone(),
                std::time::Duration::from_secs(60),
                keeper,
            )
            .with_gate_cancel(gate.clone());
            match cause {
                crate::process::StopCause::GateVetoed => gate.cancel(),
                crate::process::StopCause::Shutdown => shutdown.cancel(),
                _ => {},
            }

            let report = crate::batch::execute_leased_batch_job(
                &backend,
                &spec,
                dir.path(),
                crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
                &logs,
                &mut stopper,
            )
            .await
            .unwrap();

            assert_eq!(report.stopped_by, Some(cause));
            assert_eq!(report.crashes, Vec::new());
            assert!(report.libfuzzer_report.is_none());
        }
    }

    #[tokio::test]
    async fn bounded_log_buffer_preserves_head_and_tail_beyond_two_mib() {
        let head_banner = b"INFO: Seed: 12345\n";
        let tail_summary =
            b"\n#65536\tDONE   cov: 800 ft: 1600 corp: 12/4Kb exec/s: 2048 rss: 128Mb\n\
              thread '<unnamed>' panicked at src/decoder.rs:88:5:\n\
              unexpected end of input\n";
        let mut big_log = Vec::with_capacity(crate::batch::PARSED_LOG_BYTES_MAX + 512 * 1024);
        big_log.extend_from_slice(head_banner);
        big_log.resize(crate::batch::PARSED_LOG_BYTES_MAX + 256 * 1024, b'x');
        big_log.extend_from_slice(tail_summary);

        let backend = MultiChunkLogRunner { payload: big_log.clone() };
        let handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
        let (tx, mut rx) = crate::upload::channel();
        let drain_rx = tokio::spawn(async move {
            let mut total = 0_usize;
            while let Some((_stream, chunk, _)) = rx.recv().await {
                total = total.saturating_add(chunk.len());
            }
            total
        });

        let mut offset = 0_u64;
        let mut captured = crate::batch::BoundedLogBuffer::new();
        crate::batch::pump_available_logs(&backend, &handle, &mut offset, &mut captured, &tx, 64)
            .await
            .unwrap();
        drop(tx);
        let streamed_total = drain_rx.await.unwrap();
        assert_eq!(streamed_total, big_log.len());

        let logs_text = captured.into_lossy_string();
        assert_eq!(logs_text.len(), crate::batch::PARSED_LOG_BYTES_MAX);
        assert!(logs_text.as_bytes().starts_with(head_banner));
        assert!(logs_text.as_bytes().ends_with(tail_summary));
        assert!(logs_text.contains("... [truncated] ..."));
        let parsed = artifacts::libfuzzer::parse_log(&logs_text);
        assert!(parsed.completed);
        assert_eq!(parsed.stats.unwrap().executions, 65_536);
        assert_eq!(parsed.crash_kind, Some(artifacts::libfuzzer::CrashKind::Panic));
        assert_eq!(
            parsed.error_summary.as_deref(),
            Some("thread '<unnamed>' panicked at src/decoder.rs:88:5: unexpected end of input"),
        );
    }

    #[test]
    fn bounded_log_buffer_keeps_the_same_bytes_for_any_chunk_size() {
        let marker = crate::batch::PARSED_LOG_TRUNCATION_MARKER;
        let log: Vec<u8> = (b'!'..=b'~').cycle().take(200).collect();
        for log_len in [0, 1, 9, 10, 11, 63, 64, 65, 66, 128, 200] {
            let log = &log[..log_len];
            let expected = if log_len <= 64 {
                log.to_vec()
            } else {
                [&log[..10], marker, &log[log_len - (54 - marker.len())..]].concat()
            };
            for chunk_len in [1, 7, 10, 53, 54, 55, 64, 200] {
                let mut buffer = crate::batch::BoundedLogBuffer::with_limits(64, 10);
                for chunk in log.chunks(chunk_len) {
                    buffer.push(chunk);
                }
                assert_eq!(buffer.into_bytes(), expected, "log {log_len}, chunks {chunk_len}");
            }
        }
    }

    #[test]
    fn bounded_log_buffer_handles_split_utf8_across_head_and_tail_boundaries() {
        let mut buffer = crate::batch::BoundedLogBuffer::with_limits(64, 10);
        let head = "a".repeat(9) + "é";
        let middle = "é".repeat(40);
        let tail = "tail-ok\n";
        buffer.push(head.as_bytes());
        buffer.push(middle.as_bytes());
        buffer.push(tail.as_bytes());

        let text = buffer.into_lossy_string();
        assert!(text.len() <= 64);
        assert!(!text.contains('\u{FFFD}'), "{text:?}");
        assert!(text.starts_with(&"a".repeat(9)));
        assert!(text.contains("... [truncated] ..."));
        assert!(text.ends_with(tail));
    }

    #[tokio::test]
    async fn collect_after_submit_bounds_oversized_logs_and_keeps_tail_report() {
        let dir = crate::nix::TempDirGuard::create("garimpo-worker-collect-bounded").unwrap();
        let spec = sample_spec(31);
        let handle = runner::JobHandle::for_run(spec.run_id);
        let head_line = b"INFO: startup\n";
        let tail_line = b"\n#8192\tDONE   cov: 320 ft: 640 corp: 8/1Kb exec/s: 1024 rss: 64Mb\n";
        let mut big_log = Vec::with_capacity(crate::batch::PARSED_LOG_BYTES_MAX + 256 * 1024);
        big_log.extend_from_slice(head_line);
        big_log.resize(crate::batch::PARSED_LOG_BYTES_MAX + 128 * 1024, b'y');
        big_log.extend_from_slice(tail_line);

        let backend = MultiChunkLogRunner { payload: big_log };
        crate::batch::prepare_batch_dirs(&spec, dir.path()).unwrap();
        let report = crate::batch::collect_after_submit(
            &backend,
            &spec,
            handle,
            dir.path(),
            crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
        )
        .await
        .unwrap();

        assert!(report.logs.len() <= crate::batch::PARSED_LOG_BYTES_MAX);
        assert!(report.logs.starts_with("INFO: startup\n"));
        assert!(report.logs.contains("... [truncated] ..."));
        let parsed = report.libfuzzer_report.unwrap();
        assert!(parsed.completed);
        assert_eq!(parsed.stats.unwrap().executions, 8_192);
    }
}
