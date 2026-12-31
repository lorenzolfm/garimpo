pub mod roots;
use std::hash::BuildHasher as _;
use std::hash::Hasher as _;
use tokio::io::AsyncBufReadExt as _;
use tokio::io::AsyncReadExt as _;

pub const HOMELAB_2_NIX_DAEMON_CEILING_MIB: u32 = 8_192;
pub const HOMELAB_2_NIX_DAEMON_CEILING: std::num::NonZeroU32 =
    std::num::NonZeroU32::MIN.saturating_add(HOMELAB_2_NIX_DAEMON_CEILING_MIB - 1);
pub const DEFAULT_WORKER_MEMORY_MIB: u32 = 2_048;
pub const MIN_WORKER_MEMORY_MIB: u32 = 512;
pub const MAX_EVAL_WORKERS: u16 = 8;
pub const DEFAULT_NIX_EVAL_TIMEOUT_SECS: u64 = 600;
pub const MAX_EVAL_LINE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_EVAL_JOBS: usize = 4_096;
pub const CACHED_FETCH_PATHS_MAX: u64 = 256;
pub const CACHED_FETCH_DOWNLOAD_BYTES_MAX: u64 = 256 * 1024 * 1024;
pub const CACHED_FETCH_UNPACKED_BYTES_MAX: u64 = 1024 * 1024 * 1024;
pub const CACHED_DRY_RUN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
pub const CACHED_FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(5);
const CACHED_OUTPUT_SUMMARY_PATHS_MAX: usize = 8;

const STDERR_READ_CHUNK_BYTES: usize = 8 * 1024;
const STDERR_TAIL_MAX_BYTES: usize = 8 * 1024;
const STDERR_TAIL_CAP: std::num::NonZeroUsize =
    match std::num::NonZeroUsize::new(STDERR_TAIL_MAX_BYTES) {
        Some(cap) => cap,
        None => unreachable!(),
    };
const TEMP_DIR_CREATE_ATTEMPTS_MAX: usize = 64;

const _: () = assert!(HOMELAB_2_NIX_DAEMON_CEILING.get() == HOMELAB_2_NIX_DAEMON_CEILING_MIB);
const _: () = assert!(MIN_WORKER_MEMORY_MIB > 0);
const _: () = assert!(DEFAULT_WORKER_MEMORY_MIB >= MIN_WORKER_MEMORY_MIB);
const _: () = assert!(HOMELAB_2_NIX_DAEMON_CEILING_MIB >= DEFAULT_WORKER_MEMORY_MIB);
const _: () = assert!(MAX_EVAL_WORKERS > 0);
const _: () = assert!(MAX_EVAL_LINE_BYTES > 0);
const _: () = assert!(MAX_EVAL_JOBS > 0);
const _: () = assert!(CACHED_FETCH_PATHS_MAX > 0);
const _: () = assert!(CACHED_FETCH_DOWNLOAD_BYTES_MAX > 0);
const _: () = assert!(CACHED_FETCH_UNPACKED_BYTES_MAX >= CACHED_FETCH_DOWNLOAD_BYTES_MAX);
const _: () = assert!(!CACHED_DRY_RUN_TIMEOUT.is_zero());
const _: () = assert!(!CACHED_FETCH_TIMEOUT.is_zero());
const _: () = assert!(CACHED_OUTPUT_SUMMARY_PATHS_MAX > 0);
const _: () = assert!(STDERR_READ_CHUNK_BYTES > 0);
const _: () = assert!(STDERR_TAIL_CAP.get() == STDERR_TAIL_MAX_BYTES);
const _: () = assert!(TEMP_DIR_CREATE_ATTEMPTS_MAX > 0);

static TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixError {
    EvalWorkersExceedMax {
        workers: u16,
        max_workers: u16,
    },
    WorkerMemoryTooSmall {
        max_memory_size_mib: u32,
        minimum_mib: u32,
    },
    EvalMemoryExceedsCeiling {
        workers: u16,
        max_memory_size_mib: u32,
        total_mib: u64,
        ceiling_mib: u32,
    },
    MemoryCeilingTooSmall {
        ceiling_mib: u32,
        minimum_mib: u32,
    },
    InvalidFlakeRef(String),
    InvalidStorePath(String),
    MissingDerivation(String),
    RootSession(String),
    Io(String),
    EvalFailed {
        target: String,
        exit_code: Option<i32>,
        stderr_tail: String,
        fetch_failure: Option<crate::network_fetch::FetchFailure>,
    },
    EvalTimedOut {
        target: String,
        timeout_secs: u64,
    },
    EvalOutputLimitExceeded {
        target: String,
        reason: &'static str,
    },
    InvalidEvalJson {
        line: String,
        reason: String,
    },
    ReporterFailed(String),
}

impl std::fmt::Display for NixError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EvalWorkersExceedMax { workers, max_workers } => {
                write!(f, "nix-eval-jobs workers={workers} exceeds maximum {max_workers}")
            },
            Self::WorkerMemoryTooSmall { max_memory_size_mib, minimum_mib } => write!(
                f,
                "nix-eval-jobs max_memory_size_mib={max_memory_size_mib} is below minimum \
                 {minimum_mib} MiB"
            ),
            Self::EvalMemoryExceedsCeiling {
                workers,
                max_memory_size_mib,
                total_mib,
                ceiling_mib,
            } => write!(
                f,
                "nix-eval-jobs budget ({workers} workers * {max_memory_size_mib} MiB = \
                 {total_mib} MiB) exceeds ceiling of {ceiling_mib} MiB"
            ),
            Self::MemoryCeilingTooSmall { ceiling_mib, minimum_mib } => {
                write!(f, "memory ceiling {ceiling_mib} MiB is below minimum {minimum_mib} MiB")
            },
            Self::InvalidFlakeRef(reference) => write!(f, "invalid flake reference: {reference:?}"),
            Self::InvalidStorePath(path) => write!(f, "invalid Nix store path: {path:?}"),
            Self::MissingDerivation(path) => {
                write!(f, "derivation disappeared during evaluation: {path}")
            },
            Self::RootSession(message) => write!(f, "nix-store --serve: {message}"),
            Self::Io(message) => write!(f, "nix executor I/O error: {message}"),
            Self::EvalFailed { target, exit_code, stderr_tail, fetch_failure: _ } => {
                write!(f, "nix-eval-jobs failed for {target} (exit={exit_code:?}): {stderr_tail}")
            },
            Self::EvalTimedOut { target, timeout_secs } => {
                write!(f, "nix-eval-jobs timed out after {timeout_secs}s for {target}")
            },
            Self::EvalOutputLimitExceeded { target, reason } => {
                write!(f, "nix-eval-jobs output limit exceeded for {target}: {reason}")
            },
            Self::InvalidEvalJson { line, reason } => {
                write!(f, "failed to parse nix-eval-jobs JSON line ({reason}): {line}")
            },
            Self::ReporterFailed(reason) => write!(f, "ReportEvalJobs failed: {reason}"),
        }
    }
}

impl std::error::Error for NixError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvalLimits {
    workers: std::num::NonZeroU16,
    max_memory_size_mib: std::num::NonZeroU32,
    memory_ceiling_mib: std::num::NonZeroU32,
}

impl EvalLimits {
    pub fn new(
        workers: std::num::NonZeroU16,
        max_memory_size_mib: std::num::NonZeroU32,
        memory_ceiling_mib: std::num::NonZeroU32,
    ) -> Result<Self, NixError> {
        if workers.get() > MAX_EVAL_WORKERS {
            return Err(NixError::EvalWorkersExceedMax {
                workers: workers.get(),
                max_workers: MAX_EVAL_WORKERS,
            });
        }
        if max_memory_size_mib.get() < MIN_WORKER_MEMORY_MIB {
            return Err(NixError::WorkerMemoryTooSmall {
                max_memory_size_mib: max_memory_size_mib.get(),
                minimum_mib: MIN_WORKER_MEMORY_MIB,
            });
        }
        let total_mib = u64::from(workers.get()) * u64::from(max_memory_size_mib.get());
        if total_mib > u64::from(memory_ceiling_mib.get()) {
            return Err(NixError::EvalMemoryExceedsCeiling {
                workers: workers.get(),
                max_memory_size_mib: max_memory_size_mib.get(),
                total_mib,
                ceiling_mib: memory_ceiling_mib.get(),
            });
        }
        Ok(Self { workers, max_memory_size_mib, memory_ceiling_mib })
    }

    pub fn for_memory_ceiling(
        ceiling_mib: std::num::NonZeroU32,
        cpu_cores: std::num::NonZeroU32,
    ) -> Result<Self, NixError> {
        let ceiling = ceiling_mib.get();
        if ceiling < MIN_WORKER_MEMORY_MIB {
            return Err(NixError::MemoryCeilingTooSmall {
                ceiling_mib: ceiling,
                minimum_mib: MIN_WORKER_MEMORY_MIB,
            });
        }

        let headroom_mib = (ceiling / 4).max(if ceiling >= 4_096 { 1_024 } else { 0 });
        let budget_mib = ceiling.saturating_sub(headroom_mib).max(MIN_WORKER_MEMORY_MIB);

        let per_worker_mib = DEFAULT_WORKER_MEMORY_MIB.min(budget_mib);
        assert!(per_worker_mib >= MIN_WORKER_MEMORY_MIB);
        let max_by_memory = (budget_mib / per_worker_mib).max(1);
        let max_by_cpu = cpu_cores.get().min(u32::from(MAX_EVAL_WORKERS));
        let worker_count_u32 = max_by_memory.min(max_by_cpu).max(1);
        let worker_count = u16::try_from(worker_count_u32).unwrap_or(1);
        assert!(worker_count >= 1);
        assert!(worker_count <= MAX_EVAL_WORKERS);

        let workers = std::num::NonZeroU16::new(worker_count).unwrap_or(std::num::NonZeroU16::MIN);
        let max_memory_size_mib =
            std::num::NonZeroU32::new(per_worker_mib).unwrap_or(std::num::NonZeroU32::MIN);

        Self::new(workers, max_memory_size_mib, ceiling_mib)
    }

    #[cfg(test)]
    pub(crate) fn for_homelab_2(cpu_cores: std::num::NonZeroU32) -> Result<Self, NixError> {
        Self::for_memory_ceiling(HOMELAB_2_NIX_DAEMON_CEILING, cpu_cores)
    }

    pub fn apply_config_overrides(
        self,
        workers_override: Option<std::num::NonZeroU16>,
        max_memory_override: Option<std::num::NonZeroU32>,
    ) -> Result<Self, NixError> {
        let workers = workers_override.unwrap_or(self.workers);
        let max_memory_size_mib = max_memory_override.unwrap_or(self.max_memory_size_mib);
        Self::new(workers, max_memory_size_mib, self.memory_ceiling_mib)
    }

    #[must_use]
    pub const fn workers(self) -> std::num::NonZeroU16 {
        self.workers
    }

    #[must_use]
    pub const fn max_memory_size_mib(self) -> std::num::NonZeroU32 {
        self.max_memory_size_mib
    }

    #[must_use]
    pub const fn memory_ceiling_mib(self) -> std::num::NonZeroU32 {
        self.memory_ceiling_mib
    }

    #[must_use]
    pub fn total_eval_budget_mib(self) -> u64 {
        u64::from(self.workers.get()) * u64::from(self.max_memory_size_mib.get())
    }

    #[must_use]
    pub fn cli_args(self) -> [String; 4] {
        [
            "--workers".to_owned(),
            self.workers.get().to_string(),
            "--max-memory-size".to_owned(),
            self.max_memory_size_mib.get().to_string(),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvalCacheStatus {
    Local,
    Cached,
    NotBuilt,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EvalStats {
    #[serde(rename = "allocBytes", default)]
    pub alloc_bytes: Option<u64>,
    #[serde(rename = "wallMs", default)]
    pub wall_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NixBuildJobSpec {
    pub flake_ref: String,
    pub flake_attr: String,
    pub drv_path: String,
    pub derivation_name: String,
    pub system: String,
    pub outputs: std::collections::BTreeMap<String, String>,
    pub cache_status: EvalCacheStatus,
    pub rebuild: bool,
    pub required_system_features: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<crate::config::JobTimeout>,
}

#[must_use]
pub fn build_time_limit(
    flake_attr: &str,
    configured: Option<crate::config::JobTimeout>,
) -> std::time::Duration {
    let default = if flake_attr.starts_with("checks.") {
        crate::config::JobTimeout::DEFAULT_CHECK
    } else {
        crate::config::JobTimeout::DEFAULT_BUILD
    };
    configured.unwrap_or(default).as_duration()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvalJobKind {
    NixBuild,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EvalJobReport {
    pub name: String,
    pub kind: EvalJobKind,
    pub depends_on: Vec<String>,
    pub required_arch: String,
    pub required_labels: Vec<String>,
    pub spec_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredNixJob {
    pub job_name: String,
    pub short_name: String,
    pub flake_attr: String,
    pub drv_path: String,
    pub derivation_name: String,
    pub system: crate::NixSystem,
    pub outputs: std::collections::BTreeMap<String, String>,
    pub cache_status: EvalCacheStatus,
    pub rebuild: bool,
    pub timeout_secs: Option<crate::config::JobTimeout>,
    pub required_system_features: Vec<String>,
    pub eval_stats: Option<EvalStats>,
}

impl DiscoveredNixJob {
    pub fn to_eval_report(
        &self,
        flake_ref: &str,
        required_labels: &[String],
    ) -> Result<EvalJobReport, NixError> {
        let spec = NixBuildJobSpec {
            flake_ref: flake_ref.to_owned(),
            flake_attr: self.flake_attr.clone(),
            drv_path: self.drv_path.clone(),
            derivation_name: self.derivation_name.clone(),
            system: self.system.as_str().to_owned(),
            outputs: self.outputs.clone(),
            cache_status: self.cache_status,
            rebuild: self.rebuild,
            required_system_features: self.required_system_features.clone(),
            timeout_secs: self.timeout_secs,
        };
        let spec_json = serde_json::to_string(&spec)
            .map_err(|error| NixError::ReporterFailed(error.to_string()))?;
        Ok(EvalJobReport {
            name: self.job_name.clone(),
            kind: EvalJobKind::NixBuild,
            depends_on: Vec::new(),
            required_arch: self.system.rust_arch().to_owned(),
            required_labels: required_labels.to_vec(),
            spec_json,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalAttrError {
    pub flake_attr: String,
    pub error: String,
}

pub trait EvalJobReporter: Send + Sync {
    fn report_eval_job(&self, report: &EvalJobReport) -> Result<(), String>;
}

#[derive(Debug, Default)]
pub struct MemoryEvalReporter {
    reports: std::sync::Mutex<Vec<EvalJobReport>>,
}

impl MemoryEvalReporter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn reports(&self) -> Vec<EvalJobReport> {
        let guard = self.reports.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.clone()
    }
}

impl EvalJobReporter for MemoryEvalReporter {
    fn report_eval_job(&self, report: &EvalJobReport) -> Result<(), String> {
        let mut guard = self.reports.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.push(report.clone());
        Ok(())
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoopEvalReporter;

impl EvalJobReporter for NoopEvalReporter {
    fn report_eval_job(&self, _report: &EvalJobReport) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Debug)]
pub struct TempDirGuard {
    path: std::path::PathBuf,
}

impl TempDirGuard {
    pub fn create(prefix: &str) -> Result<Self, NixError> {
        if prefix.is_empty()
            || !prefix.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(NixError::Io(format!("invalid temp directory prefix: {prefix:?}")));
        }

        let base = std::env::temp_dir();
        let pid = std::process::id();

        for attempt in 0..TEMP_DIR_CREATE_ATTEMPTS_MAX {
            let id = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u32(pid);
            hasher.write_u64(id);
            hasher.write_usize(attempt);
            let nonce = hasher.finish();
            let dir_name = format!("{prefix}-{pid}-{id}-{nonce:016x}");
            let path = base.join(dir_name);

            match create_private_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
                Err(error) => return Err(NixError::Io(error.to_string())),
            }
        }

        Err(NixError::Io(format!(
            "failed to create unique temporary directory for {prefix:?} after \
             {TEMP_DIR_CREATE_ATTEMPTS_MAX} attempts"
        )))
    }

    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

fn create_private_dir(path: &std::path::Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;

        builder.mode(0o700);
    }
    builder.create(path)
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.path));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixExecutorConfig {
    pub nix_binary: String,
    pub nix_eval_jobs_binary: String,
    pub eval_limits: EvalLimits,
    pub eval_timeout: std::time::Duration,
    pub check_cache_status: bool,
    pub runtime_env: crate::secrets::WorkerRuntimeEnv,
    pub log_budget: crate::logs::LogBudget,
    pub required_labels: Vec<String>,
}

impl NixExecutorConfig {
    #[must_use]
    pub fn new(eval_limits: EvalLimits, runtime_env: crate::secrets::WorkerRuntimeEnv) -> Self {
        Self {
            nix_binary: "nix".to_owned(),
            nix_eval_jobs_binary: "nix-eval-jobs".to_owned(),
            eval_limits,
            eval_timeout: std::time::Duration::from_secs(DEFAULT_NIX_EVAL_TIMEOUT_SECS),
            check_cache_status: true,
            runtime_env,
            log_budget: crate::logs::LogBudget::default(),
            required_labels: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub struct NixEvalResult {
    pub discovered: Vec<DiscoveredNixJob>,
    pub eval_errors: Vec<EvalAttrError>,
    pub duration: std::time::Duration,
    pub gc_roots: roots::GcRoots,
    pub resources: Option<crate::resources::MeasuredResources>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NixBuildStatus {
    Succeeded { cached: bool },
    Failed { exit_code: Option<i32> },
    TimedOut,
}

impl NixBuildStatus {
    #[must_use]
    pub const fn is_success(self) -> bool {
        matches!(self, Self::Succeeded { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixBuildOutcome {
    pub job_name: String,
    pub short_name: String,
    pub flake_attr: String,
    pub drv_path: String,
    pub status: NixBuildStatus,
    pub duration: std::time::Duration,
    pub outputs: std::collections::BTreeMap<String, String>,
    pub log_summary: crate::logs::LogSummary,
    pub summary_markdown: String,
    pub annotations: Vec<crate::annotations::DiagnosticAnnotation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalTarget {
    Checks(crate::NixSystem),
    ExtraOutput(String),
}

impl EvalTarget {
    #[must_use]
    pub fn attr_root(&self) -> String {
        match self {
            Self::Checks(system) => format!("checks.{}", system.as_str()),
            Self::ExtraOutput(attr) => attr.clone(),
        }
    }

    #[must_use]
    pub const fn is_checks_root(&self) -> bool {
        matches!(self, Self::Checks(_))
    }
}

#[must_use]
pub fn build_eval_targets(
    nix_config: &crate::config::NixConfig,
    system: crate::NixSystem,
) -> Vec<EvalTarget> {
    if !nix_config.should_evaluate_system(system) {
        return Vec::new();
    }
    let checks_target = EvalTarget::Checks(system);
    let mut seen = std::collections::BTreeSet::new();
    seen.insert(checks_target.attr_root());
    let mut targets = vec![checks_target];

    for extra in &nix_config.extra_outputs {
        let expanded = extra.expand_for_system(system);
        if seen.insert(expanded.clone()) {
            targets.push(EvalTarget::ExtraOutput(expanded));
        }
    }
    targets
}

pub fn validate_flake_ref(flake_ref: &str) -> Result<(), NixError> {
    if flake_ref.is_empty()
        || flake_ref.starts_with('-')
        || flake_ref.contains('#')
        || flake_ref.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(NixError::InvalidFlakeRef(flake_ref.to_owned()));
    }
    Ok(())
}

pub fn validate_store_path(path: &str) -> Result<(), NixError> {
    const PREFIX: &str = "/nix/store/";

    let Some(entry) = path.strip_prefix(PREFIX) else {
        return Err(NixError::InvalidStorePath(path.to_owned()));
    };
    if entry.is_empty()
        || entry.contains("..")
        || entry.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(NixError::InvalidStorePath(path.to_owned()));
    }
    Ok(())
}

pub fn validate_drv_path(path: &str) -> Result<(), NixError> {
    validate_store_path(path)?;
    if !path.as_bytes().ends_with(b".drv") {
        return Err(NixError::InvalidStorePath(path.to_owned()));
    }
    Ok(())
}

#[must_use]
pub fn build_nix_eval_jobs_args(
    flake_ref: &str,
    target_attr: &str,
    limits: EvalLimits,
    check_cache_status: bool,
) -> Vec<String> {
    let mut args = limits.cli_args().to_vec();
    if check_cache_status {
        args.push("--check-cache-status".to_owned());
    }
    args.push("--flake".to_owned());
    args.push(format!("{flake_ref}#{target_attr}"));
    args
}

#[must_use]
pub fn build_nix_build_args(
    drv_path: &str,
    rebuild: bool,
    cores: Option<std::num::NonZeroU32>,
) -> Vec<String> {
    let mut args =
        vec!["build".to_owned(), "--no-link".to_owned(), "--print-build-logs".to_owned()];
    if let Some(cores) = cores {
        args.push("--cores".to_owned());
        args.push(cores.get().to_string());
    }
    if rebuild {
        args.push("--rebuild".to_owned());
    }
    args.push(format!("{drv_path}^*"));
    args
}

#[must_use]
pub fn build_nix_cached_dry_run_args(targets: &[String]) -> Vec<String> {
    assert!(!targets.is_empty(), "cached dry-run requires at least one Nix target");
    let mut args = Vec::with_capacity(8 + targets.len());
    args.extend([
        "build".to_owned(),
        "--dry-run".to_owned(),
        "--no-link".to_owned(),
        "--max-jobs".to_owned(),
        "0".to_owned(),
        "--log-format".to_owned(),
        "raw".to_owned(),
        "--".to_owned(),
    ]);
    args.extend(targets.iter().cloned());
    args
}

#[must_use]
pub fn build_nix_cached_fetch_args(targets: &[String]) -> Vec<String> {
    assert!(!targets.is_empty(), "cached fetch requires at least one Nix target");
    let mut args = Vec::with_capacity(6 + targets.len());
    args.extend([
        "build".to_owned(),
        "--no-link".to_owned(),
        "--max-jobs".to_owned(),
        "0".to_owned(),
        "--print-build-logs".to_owned(),
        "--".to_owned(),
    ]);
    args.extend(targets.iter().cloned());
    args
}

#[must_use]
pub fn format_cached_output_paths(outputs: &std::collections::BTreeMap<String, String>) -> String {
    if outputs.is_empty() {
        return String::new();
    }
    if outputs.len() == 1
        && let Some(path) = outputs.values().next()
    {
        return format!("`{path}`");
    }
    let mut parts: Vec<String> = outputs
        .iter()
        .take(CACHED_OUTPUT_SUMMARY_PATHS_MAX)
        .map(|(name, path)| format!("`{name}`=`{path}`"))
        .collect();
    if outputs.len() > CACHED_OUTPUT_SUMMARY_PATHS_MAX {
        parts.push(format!("+{} more", outputs.len() - CACHED_OUTPUT_SUMMARY_PATHS_MAX));
    }
    parts.join(", ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchEstimate {
    pub path_count: u64,
    pub download_bytes: u64,
    pub unpacked_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DryRunDecision {
    AlreadyLocal,
    FetchAllowed(FetchEstimate),
    NeedsBuild { reason: String },
    ExceedsBounds { estimate: FetchEstimate, reason: String },
    UnrecognizedOutput { reason: String },
}

#[must_use]
pub fn parse_nix_size_bytes(raw: &str) -> Option<u64> {
    let mut parts = raw.split_whitespace();
    let number = parts.next()?;
    let unit = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let multiplier: u128 = match unit {
        "B" => 1,
        "KiB" => 1_024,
        "MiB" => 1_024 * 1_024,
        "GiB" => 1_024 * 1_024 * 1_024,
        "TiB" => 1_024 * 1_024 * 1_024 * 1_024,
        "KB" => 1_000,
        "MB" => 1_000 * 1_000,
        "GB" => 1_000 * 1_000 * 1_000,
        "TB" => 1_000 * 1_000 * 1_000 * 1_000,
        _ => return None,
    };
    let (whole_str, frac_str) = match number.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (number, None),
    };
    if whole_str.is_empty() || !whole_str.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let whole = whole_str.parse::<u128>().ok()?;
    let mut total = whole.checked_mul(multiplier)?;
    if let Some(frac) = frac_str {
        if frac.is_empty() || frac.len() > 9 || !frac.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let frac_value = frac.parse::<u128>().ok()?;
        let digits = u32::try_from(frac.len()).ok()?;
        let scale = 10_u128.checked_pow(digits)?;
        let extra = frac_value.checked_mul(multiplier)?.div_ceil(scale);
        total = total.checked_add(extra)?;
    }
    u64::try_from(total).ok()
}

fn parse_fetch_header(line: &str) -> Option<(u64, Option<u64>, Option<u64>)> {
    const FETCH_SIZE_PARTS_MAX: usize = 2;

    let trimmed = line.trim();
    let (count, rest) = if let Some(rest) = trimmed.strip_prefix("this path will be fetched") {
        (1_u64, rest)
    } else {
        let after_these = trimmed.strip_prefix("these ")?;
        let (digits, after_digits) = after_these.split_once(' ')?;
        let count = digits.parse::<u64>().ok().filter(|&value| value > 0)?;
        let rest = after_digits.strip_prefix("paths will be fetched")?;
        (count, rest)
    };
    let rest = rest.trim();
    let rest = rest.strip_suffix(':')?;
    if rest.is_empty() {
        return Some((count, None, None));
    }
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
    let mut download_bytes = None;
    let mut unpacked_bytes = None;
    let mut part_count = 0_usize;
    for part in inner.split(',') {
        part_count += 1;
        if part_count > FETCH_SIZE_PARTS_MAX {
            return None;
        }
        let segment = part.trim();
        if let Some(size_str) = segment.strip_suffix(" download") {
            if download_bytes.is_some() {
                return None;
            }
            download_bytes = Some(parse_nix_size_bytes(size_str)?);
        } else {
            let size_str = segment.strip_suffix(" unpacked")?;
            if unpacked_bytes.is_some() {
                return None;
            }
            unpacked_bytes = Some(parse_nix_size_bytes(size_str)?);
        }
    }
    Some((count, download_bytes, unpacked_bytes))
}

#[must_use]
pub fn parse_dry_run_fetch_plan(stderr: &str) -> DryRunDecision {
    let mut fetch_header: Option<(u64, Option<u64>, Option<u64>)> = None;
    let mut listed_fetch_paths: u64 = 0;
    let mut in_fetch_list = false;
    let mut unexpected_line: Option<String> = None;

    for raw_line in stderr.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            in_fetch_list = false;
            continue;
        }
        if in_fetch_list && trimmed.starts_with("/nix/store/") {
            listed_fetch_paths = listed_fetch_paths.saturating_add(1);
            continue;
        }
        if trimmed.contains("will be built")
            || trimmed.contains("don't know how to build")
            || trimmed.starts_with("error:")
        {
            return DryRunDecision::NeedsBuild { reason: trimmed.to_owned() };
        }
        if let Some(header) = parse_fetch_header(trimmed) {
            if fetch_header.is_some() {
                return DryRunDecision::UnrecognizedOutput {
                    reason: "multiple fetch headers in nix build --dry-run output".to_owned(),
                };
            }
            fetch_header = Some(header);
            in_fetch_list = true;
            continue;
        }
        in_fetch_list = false;
        if trimmed.starts_with("warning:")
            || trimmed.starts_with("querying info about ")
            || trimmed.starts_with("evaluating ")
        {
            continue;
        }
        if unexpected_line.is_none() {
            unexpected_line = Some(trimmed.to_owned());
        }
    }

    if let Some(line) = unexpected_line {
        return DryRunDecision::UnrecognizedOutput {
            reason: format!("unexpected nix build --dry-run output: {line}"),
        };
    }

    let Some((header_count, download_bytes, unpacked_bytes)) = fetch_header else {
        return DryRunDecision::AlreadyLocal;
    };

    let (Some(download_bytes), Some(unpacked_bytes)) = (download_bytes, unpacked_bytes) else {
        return DryRunDecision::UnrecognizedOutput {
            reason: "nix build --dry-run omitted closure download or unpacked size".to_owned(),
        };
    };

    let path_count = header_count.max(listed_fetch_paths);
    assert!(path_count > 0, "parsed fetch header count must be positive");
    let estimate = FetchEstimate { path_count, download_bytes, unpacked_bytes };
    if path_count > CACHED_FETCH_PATHS_MAX {
        return DryRunDecision::ExceedsBounds {
            estimate,
            reason: format!(
                "closure fetch requires {path_count} paths, exceeding cached-lane limit of \
                 {CACHED_FETCH_PATHS_MAX}"
            ),
        };
    }
    if download_bytes > CACHED_FETCH_DOWNLOAD_BYTES_MAX {
        return DryRunDecision::ExceedsBounds {
            estimate,
            reason: format!(
                "closure download size ({download_bytes} bytes) exceeds cached-lane limit of \
                 {CACHED_FETCH_DOWNLOAD_BYTES_MAX} bytes"
            ),
        };
    }
    if unpacked_bytes > CACHED_FETCH_UNPACKED_BYTES_MAX {
        return DryRunDecision::ExceedsBounds {
            estimate,
            reason: format!(
                "closure unpacked size ({unpacked_bytes} bytes) exceeds cached-lane limit of \
                 {CACHED_FETCH_UNPACKED_BYTES_MAX} bytes"
            ),
        };
    }
    assert!(estimate.path_count <= CACHED_FETCH_PATHS_MAX);
    assert!(estimate.download_bytes <= CACHED_FETCH_DOWNLOAD_BYTES_MAX);
    assert!(estimate.unpacked_bytes <= CACHED_FETCH_UNPACKED_BYTES_MAX);
    DryRunDecision::FetchAllowed(estimate)
}

#[derive(serde::Deserialize)]
struct RawEvalJobLine {
    #[serde(default)]
    attr: String,
    #[serde(rename = "attrPath", default)]
    attr_path: Vec<String>,
    name: Option<String>,
    #[serde(rename = "drvPath")]
    drv_path: Option<String>,
    system: Option<String>,
    #[serde(default)]
    outputs: std::collections::BTreeMap<String, String>,
    #[serde(rename = "cacheStatus")]
    cache_status: Option<String>,
    #[serde(rename = "isCached")]
    is_cached: Option<bool>,
    #[serde(rename = "requiredSystemFeatures", default)]
    required_system_features: Vec<String>,
    stats: Option<EvalStats>,
    error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedEvalLine {
    Job(DiscoveredNixJob),
    Error(EvalAttrError),
}

pub fn parse_eval_job_line(
    line: &str,
    target: &EvalTarget,
    fallback_system: crate::NixSystem,
    nix_config: &crate::config::NixConfig,
) -> Result<ParsedEvalLine, NixError> {
    let raw: RawEvalJobLine = serde_json::from_str(line).map_err(|error| {
        NixError::InvalidEvalJson { line: line.to_owned(), reason: error.to_string() }
    })?;

    let suffix = if !raw.attr.is_empty() {
        raw.attr.clone()
    } else if !raw.attr_path.is_empty() {
        raw.attr_path.join(".")
    } else {
        String::new()
    };

    let attr_root = target.attr_root();
    let flake_attr = if suffix.is_empty() { attr_root } else { format!("{attr_root}.{suffix}") };

    if let Some(error) = raw.error {
        return Ok(ParsedEvalLine::Error(EvalAttrError { flake_attr, error }));
    }

    let Some(drv_path) = raw.drv_path else {
        return Err(NixError::InvalidEvalJson {
            line: line.to_owned(),
            reason: "missing both drvPath and error fields".to_owned(),
        });
    };
    validate_drv_path(&drv_path).map_err(|_| NixError::InvalidEvalJson {
        line: line.to_owned(),
        reason: format!("invalid drvPath {drv_path:?}"),
    })?;
    for store_path in raw.outputs.values() {
        validate_store_path(store_path).map_err(|_| NixError::InvalidEvalJson {
            line: line.to_owned(),
            reason: format!("invalid output store path {store_path:?}"),
        })?;
    }

    let system = match raw.system.as_deref() {
        None => fallback_system,
        Some(raw_system) => {
            crate::NixSystem::from_nix_str(raw_system).ok_or_else(|| NixError::InvalidEvalJson {
                line: line.to_owned(),
                reason: format!("unsupported Nix system {raw_system:?}"),
            })?
        },
    };

    let cache_status = match raw.cache_status.as_deref() {
        Some("local") => EvalCacheStatus::Local,
        Some("cached") => EvalCacheStatus::Cached,
        Some("notBuilt") => EvalCacheStatus::NotBuilt,
        _ => match raw.is_cached {
            Some(true) => EvalCacheStatus::Cached,
            Some(false) => EvalCacheStatus::NotBuilt,
            None => EvalCacheStatus::Unknown,
        },
    };

    let job_name = if target.is_checks_root() && !suffix.is_empty() {
        suffix.clone()
    } else {
        flake_attr.clone()
    };

    let short_name = flake_attr.rsplit('.').next().unwrap_or(&job_name).to_owned();
    let derivation_name = raw.name.unwrap_or_else(|| short_name.clone());
    let rebuild = nix_config.should_rebuild(&flake_attr, system);
    let timeout_secs = nix_config.timeout_secs_for(&flake_attr, system);

    Ok(ParsedEvalLine::Job(DiscoveredNixJob {
        job_name,
        short_name,
        flake_attr,
        drv_path,
        derivation_name,
        system,
        outputs: raw.outputs,
        cache_status,
        rebuild,
        timeout_secs,
        required_system_features: raw.required_system_features,
        eval_stats: raw.stats,
    }))
}

#[must_use]
pub fn job_aliases(discovered: &[DiscoveredNixJob]) -> std::collections::BTreeMap<&str, &str> {
    let mut aliases = std::collections::BTreeMap::new();
    for job in discovered {
        aliases.insert(job.job_name.as_str(), job.job_name.as_str());
        aliases.insert(job.flake_attr.as_str(), job.job_name.as_str());
        aliases.entry(job.short_name.as_str()).or_insert(job.job_name.as_str());
    }
    aliases
}

const EVAL_TARGET_CONCURRENCY_MAX: u16 = 4;

const _: () = assert!(EVAL_TARGET_CONCURRENCY_MAX > 0);
const _: () = assert!(EVAL_TARGET_CONCURRENCY_MAX <= MAX_EVAL_WORKERS);

fn eval_target_budget(
    limits: EvalLimits,
    target_count: usize,
) -> (std::num::NonZeroUsize, EvalLimits) {
    let target_count_u16 = u16::try_from(target_count).unwrap_or(u16::MAX);
    let max_parallel_u16 =
        target_count_u16.min(limits.workers().get()).clamp(1, EVAL_TARGET_CONCURRENCY_MAX);
    let per_target_workers_u16 = (limits.workers().get() / max_parallel_u16).max(1);
    assert!(per_target_workers_u16 >= 1);
    assert!(per_target_workers_u16 <= limits.workers().get());
    let Some(per_target_workers) = std::num::NonZeroU16::new(per_target_workers_u16) else {
        unreachable!("per_target_workers_u16 is at least 1");
    };
    let Ok(per_target_limits) = EvalLimits::new(
        per_target_workers,
        limits.max_memory_size_mib(),
        limits.memory_ceiling_mib(),
    ) else {
        unreachable!("per-target workers <= limits.workers preserves EvalLimits invariants");
    };
    let Some(max_parallel_nz) = std::num::NonZeroUsize::new(usize::from(max_parallel_u16)) else {
        unreachable!("max_parallel_u16 is clamped to at least 1");
    };
    assert!(
        u64::from(max_parallel_u16).saturating_mul(per_target_limits.total_eval_budget_mib())
            <= u64::from(limits.memory_ceiling_mib().get()),
        "parallel eval target budget must never exceed memory ceiling",
    );
    (max_parallel_nz, per_target_limits)
}

struct AbortOnDrop<T>(Option<tokio::task::JoinHandle<T>>);

impl<T> AbortOnDrop<T> {
    const fn new(handle: tokio::task::JoinHandle<T>) -> Self {
        Self(Some(handle))
    }

    fn take(&mut self) -> Option<tokio::task::JoinHandle<T>> {
        self.0.take()
    }

    fn abort(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.abort();
    }
}

struct EvalTargetTask {
    index: usize,
    repo_dir: std::path::PathBuf,
    flake_ref: String,
    target: EvalTarget,
    gc_roots: roots::GcRoots,
    limits: EvalLimits,
    system: crate::NixSystem,
    nix_config: crate::config::NixConfig,
    nix_eval_jobs_binary: String,
    check_cache_status: bool,
    eval_timeout: std::time::Duration,
    scrubbed: crate::secrets::ScrubbedEnv,
    cancel: tokio_util::sync::CancellationToken,
    global_records: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

struct TargetEvalOutput {
    index: usize,
    discovered: Vec<DiscoveredNixJob>,
    errors: Vec<EvalAttrError>,
    resources: Option<crate::resources::MeasuredResources>,
}

enum TargetEvalOutcome {
    Completed(TargetEvalOutput),
    Cancelled,
}

async fn evaluate_single_target(task: EvalTargetTask) -> Result<TargetEvalOutcome, NixError> {
    let target_attr_root = task.target.attr_root();
    let args = build_nix_eval_jobs_args(
        &task.flake_ref,
        &target_attr_root,
        task.limits,
        task.check_cache_status,
    );

    let crate::process::PipedChild { mut child, stdout, stderr } =
        crate::process::spawn_scrubbed_piped(
            &task.nix_eval_jobs_binary,
            &args,
            Some(&task.repo_dir),
            &task.scrubbed,
            crate::process::ProcessGroup::New,
        )
        .map_err(NixError::Io)?;
    #[cfg(unix)]
    let mut group_guard = crate::process::ProcessGroupGuard::from_child(&child);
    let sampler = child.id().map(|pid| {
        crate::resources::ResourceSampler::start(pid, crate::resources::MeasureTarget::ProcessTree)
    });

    let mut stderr_task = AbortOnDrop::new(tokio::spawn(async move {
        let mut reader = stderr;
        let mut buf = [0u8; STDERR_READ_CHUNK_BYTES];
        let mut tail = std::collections::VecDeque::with_capacity(STDERR_TAIL_MAX_BYTES);
        let mut scanner = crate::network_fetch::StderrScanner::new();
        loop {
            let read = reader.read(&mut buf).await?;
            if read == 0 {
                break;
            }
            scanner.push(&buf[..read]);
            crate::logs::append_tail(&mut tail, &buf[..read], STDERR_TAIL_CAP);
        }
        let bytes: Vec<u8> = tail.into_iter().collect();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        Ok::<_, std::io::Error>((text, scanner.finish()))
    }));

    let eval_future = async {
        let mut stdout_reader = tokio::io::BufReader::new(stdout);
        let mut raw_line = Vec::new();
        let mut target_discovered = Vec::new();
        let mut target_errors = Vec::new();

        loop {
            match read_bounded_line(&mut stdout_reader, &mut raw_line, MAX_EVAL_LINE_BYTES)
                .await
                .map_err(|error| NixError::Io(error.to_string()))?
            {
                BoundedLine::Eof => break,
                BoundedLine::TooLong => {
                    return Err(NixError::EvalOutputLimitExceeded {
                        target: target_attr_root.clone(),
                        reason: "eval JSON line exceeds maximum allowed byte length",
                    });
                },
                BoundedLine::Line => {},
            }
            let line =
                String::from_utf8(raw_line.clone()).map_err(|error| NixError::InvalidEvalJson {
                    line: String::from_utf8_lossy(&raw_line).into_owned(),
                    reason: error.to_string(),
                })?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let previous = task.global_records.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if previous >= MAX_EVAL_JOBS {
                return Err(NixError::EvalOutputLimitExceeded {
                    target: target_attr_root.clone(),
                    reason: "eval job count exceeds maximum allowed records",
                });
            }
            match parse_eval_job_line(trimmed, &task.target, task.system, &task.nix_config)? {
                ParsedEvalLine::Job(job) => {
                    task.gc_roots.protect(&task.scrubbed, &job.drv_path, &job.outputs).await?;
                    target_discovered.push(job);
                },
                ParsedEvalLine::Error(eval_error) => {
                    target_errors.push(eval_error);
                },
            }
        }

        let status = child.wait().await.map_err(|error| NixError::Io(error.to_string()))?;
        #[cfg(unix)]
        group_guard.kill_now();
        let Some(handle) = stderr_task.take() else {
            return Err(NixError::Io("nix-eval-jobs stderr task missing".to_owned()));
        };
        let (stderr_tail, fetch_failure) = handle
            .await
            .map_err(|error| NixError::Io(error.to_string()))?
            .map_err(|error| NixError::Io(error.to_string()))?;

        if !status.success() && (status.code().is_none() || target_errors.is_empty()) {
            return Err(NixError::EvalFailed {
                target: target_attr_root.clone(),
                exit_code: status.code(),
                stderr_tail: stderr_tail.trim().to_owned(),
                fetch_failure,
            });
        }

        Ok((target_discovered, target_errors))
    };

    let raced = tokio::select! {
        timed = tokio::time::timeout(task.eval_timeout, eval_future) => Some(timed),
        () = task.cancel.cancelled() => None,
    };

    let (target_discovered, target_errors) = match raced {
        Some(Ok(Ok(pair))) => pair,
        Some(Ok(Err(error))) => {
            if let Some(sampler) = sampler {
                sampler.stop().await;
            }
            stderr_task.abort();
            #[cfg(unix)]
            group_guard.kill_now();
            drop(child.kill().await);
            drop(child.wait().await);
            return Err(error);
        },
        Some(Err(_)) => {
            if let Some(sampler) = sampler {
                sampler.stop().await;
            }
            stderr_task.abort();
            #[cfg(unix)]
            group_guard.kill_now();
            drop(child.kill().await);
            drop(child.wait().await);
            return Err(NixError::EvalTimedOut {
                target: target_attr_root,
                timeout_secs: task.eval_timeout.as_secs(),
            });
        },
        None => {
            if let Some(sampler) = sampler {
                sampler.stop().await;
            }
            stderr_task.abort();
            #[cfg(unix)]
            group_guard.kill_now();
            drop(child.kill().await);
            drop(child.wait().await);
            return Ok(TargetEvalOutcome::Cancelled);
        },
    };
    let resources = match sampler {
        Some(sampler) => Some(sampler.finish().await),
        None => None,
    };

    Ok(TargetEvalOutcome::Completed(TargetEvalOutput {
        index: task.index,
        discovered: target_discovered,
        errors: target_errors,
        resources,
    }))
}

pub async fn evaluate_flake(
    repo_dir: &std::path::Path,
    flake_ref: &str,
    nix_config: &crate::config::NixConfig,
    system: crate::NixSystem,
    executor_config: &NixExecutorConfig,
    reporter: &dyn EvalJobReporter,
) -> Result<NixEvalResult, NixError> {
    let evaluate =
        || evaluate_once(repo_dir, flake_ref, nix_config, system, executor_config, reporter);
    match evaluate().await {
        Err(NixError::MissingDerivation(_)) => evaluate().await,
        result => result,
    }
}

async fn evaluate_once(
    repo_dir: &std::path::Path,
    flake_ref: &str,
    nix_config: &crate::config::NixConfig,
    system: crate::NixSystem,
    executor_config: &NixExecutorConfig,
    reporter: &dyn EvalJobReporter,
) -> Result<NixEvalResult, NixError> {
    validate_flake_ref(flake_ref)?;

    let limits = executor_config
        .eval_limits
        .apply_config_overrides(nix_config.eval_workers, nix_config.max_memory_size_mib)?;

    let targets = build_eval_targets(nix_config, system);
    let gc_roots = roots::GcRoots::default();
    let eval_home = TempDirGuard::create("garimpo-eval-home")?;
    let eval_tmp = TempDirGuard::create("garimpo-eval-tmp")?;
    let scrubbed = crate::secrets::ScrubbedEnv::build(
        &executor_config.runtime_env,
        eval_home.path(),
        eval_tmp.path(),
        &std::collections::BTreeMap::new(),
        &[],
        true,
    );

    let started = std::time::Instant::now();
    let (max_parallel, target_limits) = eval_target_budget(limits, targets.len());
    let cancel = tokio_util::sync::CancellationToken::new();
    let global_records = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut pending = targets.iter().enumerate();
    let mut running = tokio::task::JoinSet::new();
    let mut completed_targets: Vec<TargetEvalOutput> = Vec::with_capacity(targets.len());

    let make_task = |index: usize, target: &EvalTarget| EvalTargetTask {
        index,
        repo_dir: repo_dir.to_path_buf(),
        flake_ref: flake_ref.to_owned(),
        target: target.clone(),
        gc_roots: gc_roots.clone(),
        limits: target_limits,
        system,
        nix_config: nix_config.clone(),
        nix_eval_jobs_binary: executor_config.nix_eval_jobs_binary.clone(),
        check_cache_status: executor_config.check_cache_status,
        eval_timeout: executor_config.eval_timeout,
        scrubbed: scrubbed.clone(),
        cancel: cancel.clone(),
        global_records: std::sync::Arc::clone(&global_records),
    };

    for _ in 0..max_parallel.get() {
        if let Some((index, target)) = pending.next() {
            running.spawn(evaluate_single_target(make_task(index, target)));
        }
    }

    while let Some(joined) = running.join_next().await {
        let outcome = match joined {
            Ok(Ok(TargetEvalOutcome::Completed(output))) => output,
            Ok(Ok(TargetEvalOutcome::Cancelled)) => {
                assert!(cancel.is_cancelled(), "target only cancels when sibling fails");
                continue;
            },
            Ok(Err(error)) => {
                cancel.cancel();
                while running.join_next().await.is_some() {}
                return Err(error);
            },
            Err(error) => {
                cancel.cancel();
                while running.join_next().await.is_some() {}
                return Err(NixError::Io(format!("nix eval task failed: {error}")));
            },
        };
        assert!(outcome.index < targets.len(), "target index within bounds");
        completed_targets.push(outcome);
        if let Some((next_index, next_target)) = pending.next() {
            running.spawn(evaluate_single_target(make_task(next_index, next_target)));
        }
    }

    assert_eq!(completed_targets.len(), targets.len(), "every target task completed");
    completed_targets.sort_by_key(|output| output.index);

    let mut discovered = Vec::new();
    let mut eval_errors = Vec::new();
    let mut seen_flake_attrs = std::collections::BTreeSet::new();
    let mut total_records: usize = 0;
    let mut target_peak_memories_mib: Vec<u32> = Vec::with_capacity(completed_targets.len());
    let mut sum_cpu_time_ms: Option<u64> = None;

    for (expected_index, output) in completed_targets.into_iter().enumerate() {
        assert_eq!(output.index, expected_index, "sorted targets match 0..targets.len()");
        if let Some(res) = output.resources {
            if let Some(mem) = res.peak_memory_mib {
                target_peak_memories_mib.push(mem);
            }
            if let Some(cpu) = res.cpu_time_ms {
                sum_cpu_time_ms =
                    Some(sum_cpu_time_ms.map_or(cpu, |prev| prev.saturating_add(cpu)));
            }
        }
        let target_attr_root = targets[expected_index].attr_root();
        for job in output.discovered {
            total_records += 1;
            if total_records > MAX_EVAL_JOBS {
                return Err(NixError::EvalOutputLimitExceeded {
                    target: target_attr_root,
                    reason: "eval job count exceeds maximum allowed records",
                });
            }
            if seen_flake_attrs.insert(job.flake_attr.clone()) {
                let report = job.to_eval_report(flake_ref, &executor_config.required_labels)?;
                reporter.report_eval_job(&report).map_err(NixError::ReporterFailed)?;
                discovered.push(job);
            }
        }
        for eval_error in output.errors {
            total_records += 1;
            if total_records > MAX_EVAL_JOBS {
                return Err(NixError::EvalOutputLimitExceeded {
                    target: target_attr_root,
                    reason: "eval job count exceeds maximum allowed records",
                });
            }
            eval_errors.push(eval_error);
        }
    }

    let duration = started.elapsed();
    target_peak_memories_mib.sort_unstable_by(|a, b| b.cmp(a));
    let concurrent_peak_memory_bytes = (!target_peak_memories_mib.is_empty()).then(|| {
        target_peak_memories_mib
            .iter()
            .take(max_parallel.get())
            .fold(0_u64, |sum, &mib| sum.saturating_add(u64::from(mib)))
            .saturating_mul(1024 * 1024)
    });
    let resources = Some(crate::resources::MeasuredResources::from_raw(
        concurrent_peak_memory_bytes,
        sum_cpu_time_ms.map(|ms| ms.saturating_mul(1_000)),
        duration,
    ));

    Ok(NixEvalResult { discovered, eval_errors, duration, gc_roots, resources })
}

enum BoundedLine {
    Eof,
    Line,
    TooLong,
}

async fn read_bounded_line<R>(
    reader: &mut R,
    out: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<BoundedLine>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    out.clear();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(if out.is_empty() { BoundedLine::Eof } else { BoundedLine::Line });
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if out.len().saturating_add(take) > max_bytes {
                reader.consume(take);
                return Ok(BoundedLine::TooLong);
            }
            out.extend_from_slice(&available[..take]);
            reader.consume(take);
            assert!(out.len() <= max_bytes);
            return Ok(BoundedLine::Line);
        }
        let chunk_len = available.len();
        if out.len().saturating_add(chunk_len) > max_bytes {
            reader.consume(chunk_len);
            return Ok(BoundedLine::TooLong);
        }
        out.extend_from_slice(available);
        reader.consume(chunk_len);
    }
}

fn is_local_nix_store(nix_remote: Option<&str>) -> bool {
    match nix_remote {
        None | Some("daemon" | "local") => true,
        Some(remote) => remote.starts_with("unix://") && !remote.contains('?'),
    }
}

pub async fn build_derivation(
    repo_dir: &std::path::Path,
    job: &DiscoveredNixJob,
    executor_config: &NixExecutorConfig,
    masker: &crate::secrets::SecretMasker,
    log_sink: &dyn crate::logs::LogSink,
) -> Result<NixBuildOutcome, NixError> {
    validate_drv_path(&job.drv_path)?;

    if !job.rebuild
        && job.cache_status == EvalCacheStatus::Local
        && is_local_nix_store(executor_config.runtime_env.nix_remote.as_deref())
        && !job.outputs.is_empty()
        && job.outputs.values().all(|path| std::fs::symlink_metadata(path).is_ok())
    {
        let recorder = crate::logs::BoundedLogRecorder::new(log_sink, executor_config.log_budget);
        recorder.push_system_line(
            masker,
            &format!("cached locally: {} ({})", job.flake_attr, job.drv_path),
        );
        let status = NixBuildStatus::Succeeded { cached: true };
        let duration = std::time::Duration::ZERO;
        let log_summary = recorder.finish();
        let summary_markdown =
            format_nix_check_run_summary(job, status, duration, &log_summary, masker);
        return Ok(NixBuildOutcome {
            job_name: job.job_name.clone(),
            short_name: job.short_name.clone(),
            flake_attr: job.flake_attr.clone(),
            drv_path: job.drv_path.clone(),
            status,
            duration,
            outputs: job.outputs.clone(),
            log_summary,
            summary_markdown,
            annotations: Vec::new(),
        });
    }

    let build_home = TempDirGuard::create("garimpo-build-home")?;
    let build_tmp = TempDirGuard::create("garimpo-build-tmp")?;
    let scrubbed = crate::secrets::ScrubbedEnv::build(
        &executor_config.runtime_env,
        build_home.path(),
        build_tmp.path(),
        &std::collections::BTreeMap::new(),
        &[],
        true,
    );

    let recorder = crate::logs::BoundedLogRecorder::new(log_sink, executor_config.log_budget);
    recorder.push_system_line(masker, &format!("building {} ({})", job.flake_attr, job.drv_path));

    let time_limit = build_time_limit(&job.flake_attr, job.timeout_secs);
    let args = build_nix_build_args(&job.drv_path, job.rebuild, None);
    let started = std::time::Instant::now();
    let crate::process::PipedChild { mut child, stdout, stderr } =
        crate::process::spawn_scrubbed_piped(
            &executor_config.nix_binary,
            &args,
            Some(repo_dir),
            &scrubbed,
            crate::process::ProcessGroup::Inherit,
        )
        .map_err(NixError::Io)?;

    let exit =
        crate::logs::record_child_output(&mut child, stdout, stderr, masker, &recorder, time_limit)
            .await
            .map_err(|error| NixError::Io(error.to_string()))?;
    let status = match exit {
        crate::logs::ChildExit::Exited(exit_status) => {
            if exit_status.success() {
                let cached = !job.rebuild
                    && matches!(job.cache_status, EvalCacheStatus::Local | EvalCacheStatus::Cached);
                NixBuildStatus::Succeeded { cached }
            } else {
                NixBuildStatus::Failed { exit_code: exit_status.code() }
            }
        },
        crate::logs::ChildExit::TimedOut => {
            recorder.push_system_line(
                masker,
                &format!("build timed out after {}s", time_limit.as_secs()),
            );
            NixBuildStatus::TimedOut
        },
    };

    let duration = started.elapsed();
    let log_summary = recorder.finish();
    let annotations = crate::annotations::extract_annotations(&log_summary.tail_text, masker);
    let summary_markdown =
        format_nix_check_run_summary(job, status, duration, &log_summary, masker);

    Ok(NixBuildOutcome {
        job_name: job.job_name.clone(),
        short_name: job.short_name.clone(),
        flake_attr: job.flake_attr.clone(),
        drv_path: job.drv_path.clone(),
        status,
        duration,
        outputs: job.outputs.clone(),
        log_summary,
        summary_markdown,
        annotations,
    })
}

fn format_nix_check_run_summary(
    job: &DiscoveredNixJob,
    status: NixBuildStatus,
    duration: std::time::Duration,
    logs: &crate::logs::LogSummary,
    masker: &crate::secrets::SecretMasker,
) -> String {
    let status_text = match status {
        NixBuildStatus::Succeeded { cached: true } => "succeeded (cached)".to_owned(),
        NixBuildStatus::Succeeded { cached: false } => "succeeded".to_owned(),
        NixBuildStatus::Failed { exit_code: Some(code) } => format!("failed (exit {code})"),
        NixBuildStatus::Failed { exit_code: None } => "failed (terminated by signal)".to_owned(),
        NixBuildStatus::TimedOut => "timed out".to_owned(),
    };
    let raw = format!(
        "### `{}`\n\n- **Status:** {status_text}\n- **System:** `{}`\n\
         - **Duration:** {:.2}s\n- **Derivation:** `{}`\n",
        job.flake_attr,
        job.system,
        duration.as_secs_f64(),
        job.drv_path,
    );
    let failure_logs = (!status.is_success()).then_some(logs.tail_text.as_str());
    crate::secrets::finalize_check_run_summary(raw, failure_logs, masker)
}

#[cfg(test)]
mod tests {
    #[test]
    fn homelab_2_eval_limits_respect_8_gib_ceiling_and_reject_over_budget() {
        let cores_16 = std::num::NonZeroU32::new(16).unwrap();
        let limits = crate::nix::EvalLimits::for_homelab_2(cores_16).unwrap();
        assert_eq!(limits.memory_ceiling_mib().get(), 8_192);
        assert!(limits.total_eval_budget_mib() <= 6_144);
        assert!(limits.total_eval_budget_mib() < 8_192);
        assert_eq!(
            limits.cli_args(),
            [
                "--workers".to_owned(),
                limits.workers().get().to_string(),
                "--max-memory-size".to_owned(),
                limits.max_memory_size_mib().get().to_string(),
            ]
        );

        let too_many_workers = std::num::NonZeroU16::new(8).unwrap();
        let too_much_mem = std::num::NonZeroU32::new(2_048).unwrap();
        let rejected = limits.apply_config_overrides(Some(too_many_workers), Some(too_much_mem));
        assert!(matches!(
            rejected,
            Err(crate::nix::NixError::EvalMemoryExceedsCeiling {
                total_mib: 16_384,
                ceiling_mib: 8_192,
                ..
            })
        ));

        let within_budget = limits.apply_config_overrides(
            Some(std::num::NonZeroU16::new(2).unwrap()),
            Some(std::num::NonZeroU32::new(3_072).unwrap()),
        );
        let adjusted = within_budget.unwrap();
        assert_eq!(adjusted.total_eval_budget_mib(), 6_144);
    }

    #[test]
    fn builds_memory_bounded_nix_eval_jobs_and_nix_build_arguments() {
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(8).unwrap()).unwrap();
        let args = crate::nix::build_nix_eval_jobs_args(".", "checks.x86_64-linux", limits, true);
        assert_eq!(
            args,
            vec![
                "--workers",
                "3",
                "--max-memory-size",
                "2048",
                "--check-cache-status",
                "--flake",
                ".#checks.x86_64-linux",
            ]
        );

        assert_eq!(
            crate::nix::build_nix_build_args("/nix/store/abc.drv", false, None),
            vec!["build", "--no-link", "--print-build-logs", "/nix/store/abc.drv^*"]
        );
        assert_eq!(
            crate::nix::build_nix_build_args("/nix/store/abc.drv", true, None),
            vec!["build", "--no-link", "--print-build-logs", "--rebuild", "/nix/store/abc.drv^*"]
        );
        assert_eq!(
            crate::nix::build_nix_build_args(
                "/nix/store/abc.drv",
                false,
                Some(std::num::NonZeroU32::new(4).unwrap()),
            ),
            vec![
                "build",
                "--no-link",
                "--print-build-logs",
                "--cores",
                "4",
                "/nix/store/abc.drv^*"
            ]
        );
    }

    #[test]
    fn parses_checks_attrset_and_single_derivation_extra_output_lines() {
        let nix_cfg = crate::config::NixConfig {
            enabled: true,
            systems: vec![crate::NixSystem::X86_64Linux],
            extra_outputs: vec![
                crate::config::FlakeAttr::parse("packages.{system}.default").unwrap(),
                crate::config::FlakeAttr::parse("packages.{system}.image").unwrap(),
            ],
            rebuild_outputs: vec![crate::config::FlakeAttr::parse("default").unwrap()],
            timeout_secs: std::collections::BTreeMap::from([(
                crate::config::FlakeAttr::parse("default").unwrap(),
                crate::config::JobTimeout::try_from(5_400).unwrap(),
            )]),
            deploy_gate_exempt: std::collections::BTreeMap::new(),
            when: std::collections::BTreeMap::new(),
            eval_workers: None,
            max_memory_size_mib: None,
        };

        let checks_target = crate::nix::EvalTarget::Checks(crate::NixSystem::X86_64Linux);
        let check_line = concat!(
            r#"{"attr":"clippy","attrPath":["clippy"],"#,
            r#""drvPath":"/nix/store/abc-clippy.drv","name":"clippy","#,
            r#""outputs":{"out":"/nix/store/xyz-clippy"},"#,
            r#""cacheStatus":"cached","system":"x86_64-linux"}"#,
        );
        let parsed = crate::nix::parse_eval_job_line(
            check_line,
            &checks_target,
            crate::NixSystem::X86_64Linux,
            &nix_cfg,
        )
        .unwrap();
        let crate::nix::ParsedEvalLine::Job(job) = parsed else {
            panic!("expected job");
        };
        assert_eq!(job.job_name, "clippy");
        assert_eq!(job.flake_attr, "checks.x86_64-linux.clippy");
        assert_eq!(job.cache_status, crate::nix::EvalCacheStatus::Cached);
        assert!(!job.rebuild);
        assert_eq!(job.timeout_secs, None);

        let pkg_target =
            crate::nix::EvalTarget::ExtraOutput("packages.x86_64-linux.default".to_owned());
        let single_drv_line = concat!(
            r#"{"attr":"","attrPath":[],"drvPath":"/nix/store/def-app.drv","#,
            r#""name":"app","outputs":{"out":"/nix/store/uvw-app"},"#,
            r#""cacheStatus":"notBuilt","system":"x86_64-linux"}"#,
        );
        let parsed_pkg = crate::nix::parse_eval_job_line(
            single_drv_line,
            &pkg_target,
            crate::NixSystem::X86_64Linux,
            &nix_cfg,
        )
        .unwrap();
        let crate::nix::ParsedEvalLine::Job(pkg_job) = parsed_pkg else {
            panic!("expected job");
        };
        assert_eq!(pkg_job.job_name, "packages.x86_64-linux.default");
        assert_eq!(pkg_job.short_name, "default");
        assert!(pkg_job.rebuild);
        assert_eq!(pkg_job.cache_status, crate::nix::EvalCacheStatus::NotBuilt);
        let report = pkg_job.to_eval_report(".", &[]).unwrap();
        let spec: serde_json::Value = serde_json::from_str(&report.spec_json).unwrap();
        assert_eq!(spec["cache_status"], "not_built");
        assert_eq!(spec["rebuild"], true);
        assert_eq!(spec["timeout_secs"], 5_400);
        for secs in [0, crate::config::MAX_JOB_TIMEOUT_SECS + 1] {
            let mut out_of_range = spec.clone();
            out_of_range["timeout_secs"] = secs.into();
            let parsed = serde_json::from_value::<crate::nix::NixBuildJobSpec>(out_of_range);
            assert!(parsed.unwrap_err().to_string().contains("must be within"), "{secs}");
        }
        for (status, stored) in [
            (crate::nix::EvalCacheStatus::Local, "local"),
            (crate::nix::EvalCacheStatus::Cached, "cached"),
        ] {
            assert_eq!(serde_json::to_value(status).unwrap(), stored);
        }

        let error_line = r#"{"attr":"broken","attrPath":["broken"],"error":"assertion failed"}"#;
        let parsed_err = crate::nix::parse_eval_job_line(
            error_line,
            &checks_target,
            crate::NixSystem::X86_64Linux,
            &nix_cfg,
        )
        .unwrap();
        assert!(matches!(
            parsed_err,
            crate::nix::ParsedEvalLine::Error(err) if err.flake_attr == "checks.x86_64-linux.broken"
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn streams_eval_jobs_and_builds_without_leaking_tokens() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-nix-fake").unwrap();
        let argv_log = temp.path().join("eval-argv.txt");

        let fake_eval = temp.path().join("fake-nix-eval-jobs");
        let eval_script = format!(
            "#!/bin/sh\nset -eu\nprintf '%s\\n' \"$@\" > '{}'\n\
             printf '%s\\n' '{{\"attr\":\"clippy\",\"attrPath\":[\"clippy\"],\
             \"drvPath\":\"/nix/store/fake-clippy.drv\",\"name\":\"clippy\",\
             \"outputs\":{{\"out\":\"/nix/store/fake-clippy-out\"}},\
             \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}}'\n\
             printf '%s\\n' '{{\"attr\":\"broken\",\"attrPath\":[\"broken\"],\
             \"drvPath\":\"/nix/store/fake-broken.drv\",\"name\":\"broken\",\
             \"outputs\":{{\"out\":\"/nix/store/fake-broken-out\"}},\
             \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}}'\n",
            argv_log.display()
        );
        std::fs::write(&fake_eval, eval_script).unwrap();
        std::fs::set_permissions(&fake_eval, std::fs::Permissions::from_mode(0o755)).unwrap();

        let fake_nix = temp.path().join("fake-nix");
        let nix_script = "#!/bin/sh\nset -eu\n\
             case \"$*\" in\n\
               *fake-broken.drv*)\n\
                 echo 'error: assertion failed with token build_secret_99' >&2\n\
                 exit 1\n\
                 ;;\n\
               *)\n\
                 echo 'built clippy cleanly'\n\
                 ;;\n\
             esac\n";
        std::fs::write(&fake_nix, nix_script).unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(8).unwrap()).unwrap();
        let mut exec_cfg = crate::nix::NixExecutorConfig::new(
            limits,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        crate::nix::roots::install_fake_store(temp.path(), &mut exec_cfg.runtime_env).unwrap();
        exec_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();
        exec_cfg.nix_binary = fake_nix.display().to_string();

        let nix_cfg = crate::config::NixConfig::default();
        let reporter = crate::nix::MemoryEvalReporter::new();

        let eval = crate::nix::evaluate_flake(
            temp.path(),
            ".",
            &nix_cfg,
            crate::NixSystem::X86_64Linux,
            &exec_cfg,
            &reporter,
        )
        .await
        .unwrap();

        assert_eq!(eval.discovered.len(), 2);
        let reports = reporter.reports();
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].name, "clippy");
        assert_eq!(reports[1].name, "broken");

        let recorded_argv = std::fs::read_to_string(&argv_log).unwrap();
        assert!(recorded_argv.contains("--workers\n3\n"));
        assert!(recorded_argv.contains("--max-memory-size\n2048\n"));

        let secret = crate::secrets::SecretValue::new("build_secret_99");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let sink = crate::logs::MemoryLogSink::new();

        let ok_build = crate::nix::build_derivation(
            temp.path(),
            &eval.discovered[0],
            &exec_cfg,
            &masker,
            &sink,
        )
        .await
        .unwrap();
        assert!(ok_build.status.is_success());

        let fail_build = crate::nix::build_derivation(
            temp.path(),
            &eval.discovered[1],
            &exec_cfg,
            &masker,
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(fail_build.status, crate::nix::NixBuildStatus::Failed { exit_code: Some(1) });
        assert!(!fail_build.summary_markdown.contains(secret.expose()));
        assert!(fail_build.summary_markdown.contains("[REDACTED]"));

        assert!(!sink.combined_text().contains(secret.expose()));
    }

    #[test]
    fn rejects_eval_worker_fork_bomb_and_invalid_eval_json_inputs() {
        let ceiling = std::num::NonZeroU32::new(8_192).unwrap();
        let limits = crate::nix::EvalLimits::for_memory_ceiling(
            ceiling,
            std::num::NonZeroU32::new(8).unwrap(),
        )
        .unwrap();

        assert!(matches!(
            limits.apply_config_overrides(
                Some(std::num::NonZeroU16::new(64).unwrap()),
                Some(std::num::NonZeroU32::new(64).unwrap()),
            ),
            Err(crate::nix::NixError::EvalWorkersExceedMax { workers: 64, .. })
        ));
        assert!(matches!(
            limits.apply_config_overrides(
                Some(std::num::NonZeroU16::new(2).unwrap()),
                Some(std::num::NonZeroU32::new(128).unwrap()),
            ),
            Err(crate::nix::NixError::WorkerMemoryTooSmall { max_memory_size_mib: 128, .. })
        ));

        let target = crate::nix::EvalTarget::Checks(crate::NixSystem::X86_64Linux);
        let nix_cfg = crate::config::NixConfig::default();

        let unknown_sys = concat!(
            r#"{"attr":"foo","drvPath":"/nix/store/abc-foo.drv","#,
            r#""system":"riscv64-linux"}"#,
        );
        assert!(matches!(
            crate::nix::parse_eval_job_line(
                unknown_sys,
                &target,
                crate::NixSystem::X86_64Linux,
                &nix_cfg,
            ),
            Err(crate::nix::NixError::InvalidEvalJson { .. })
        ));

        let bad_drv = r#"{"attr":"foo","drvPath":"--evil","system":"x86_64-linux"}"#;
        assert!(matches!(
            crate::nix::parse_eval_job_line(
                bad_drv,
                &target,
                crate::NixSystem::X86_64Linux,
                &nix_cfg,
            ),
            Err(crate::nix::NixError::InvalidEvalJson { .. })
        ));

        let bad_out = concat!(
            r#"{"attr":"foo","drvPath":"/nix/store/abc-foo.drv","#,
            r#""outputs":{"out":"--stdin"},"system":"x86_64-linux"}"#,
        );
        assert!(matches!(
            crate::nix::parse_eval_job_line(
                bad_out,
                &target,
                crate::NixSystem::X86_64Linux,
                &nix_cfg,
            ),
            Err(crate::nix::NixError::InvalidEvalJson { .. })
        ));

        assert!(crate::nix::validate_flake_ref(".#injected").is_err());
        assert!(crate::nix::validate_flake_ref("-bad").is_err());
        assert!(crate::nix::TempDirGuard::create("../escape").is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn retries_missing_derivations_once_and_reports_store_failures_separately() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-root-retry").unwrap();
        let fake_eval = temp.path().join("eval");
        std::fs::write(
            &fake_eval,
            r#"#!/bin/sh
set -eu
echo eval >> attempts
echo '{"attr":"a","drvPath":"/nix/store/a.drv","outputs":{"out":"/nix/store/a"}}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&fake_eval, std::fs::Permissions::from_mode(0o755)).unwrap();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let mut exec = crate::nix::NixExecutorConfig::new(
            limits,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        exec.nix_eval_jobs_binary = fake_eval.display().to_string();
        crate::nix::roots::install_fake_store(temp.path(), &mut exec.runtime_env).unwrap();
        std::fs::write(temp.path().join("missing"), "").unwrap();
        let reporter = crate::nix::MemoryEvalReporter::new();
        let config = crate::config::NixConfig::default();
        let evaluate = || {
            crate::nix::evaluate_flake(
                temp.path(),
                ".",
                &config,
                crate::NixSystem::X86_64Linux,
                &exec,
                &reporter,
            )
        };
        assert!(matches!(evaluate().await, Err(crate::nix::NixError::MissingDerivation(_))));
        assert_eq!(std::fs::read_to_string(temp.path().join("attempts")).unwrap(), "eval\neval\n");
        std::fs::write(temp.path().join("nix-store"), "#!/bin/sh\nexit 1\n").unwrap();
        assert!(matches!(evaluate().await, Err(crate::nix::NixError::RootSession(_))));
        assert_eq!(reporter.reports(), Vec::<crate::nix::EvalJobReport>::new());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fails_closed_when_nix_eval_jobs_crashes_after_partial_output() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-eval-crash").unwrap();
        let mode = std::fs::metadata(temp.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);

        let fake_eval = temp.path().join("fake-eval-crash");
        let script = "#!/bin/sh\nset -eu\n\
             printf '%s\\n' '{\"attr\":\"clippy\",\"attrPath\":[\"clippy\"],\
             \"drvPath\":\"/nix/store/fake-clippy.drv\",\"name\":\"clippy\",\
             \"outputs\":{\"out\":\"/nix/store/fake-clippy-out\"},\
             \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}'\n\
             echo 'fatal: out of memory' >&2\n\
             exit 137\n";
        std::fs::write(&fake_eval, script).unwrap();
        std::fs::set_permissions(&fake_eval, std::fs::Permissions::from_mode(0o755)).unwrap();

        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let mut exec_cfg = crate::nix::NixExecutorConfig::new(
            limits,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        crate::nix::roots::install_fake_store(temp.path(), &mut exec_cfg.runtime_env).unwrap();
        exec_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();

        let err = crate::nix::evaluate_flake(
            temp.path(),
            ".",
            &crate::config::NixConfig::default(),
            crate::NixSystem::X86_64Linux,
            &exec_cfg,
            &crate::nix::NoopEvalReporter,
        )
        .await
        .unwrap_err();

        assert!(matches!(
            err,
            crate::nix::NixError::EvalFailed { exit_code: Some(137), fetch_failure: None, .. }
        ));

        std::fs::write(
            temp.path().join("failure"),
            "error: unable to download 'https://github.com/a.tar.gz': HTTP error 502\n",
        )
        .unwrap();
        let script = "#!/bin/sh\ncat \"$(dirname \"$0\")/failure\" >&2\nexit 1\n";
        std::fs::write(&fake_eval, script).unwrap();
        let err = crate::nix::evaluate_flake(
            temp.path(),
            ".",
            &crate::config::NixConfig::default(),
            crate::NixSystem::X86_64Linux,
            &exec_cfg,
            &crate::nix::NoopEvalReporter,
        )
        .await
        .unwrap_err();
        let crate::nix::NixError::EvalFailed { fetch_failure: Some(failure), .. } = err else {
            panic!("expected a network failure, got {err:?}");
        };
        assert_eq!(failure.kind, crate::network_fetch::FetchKind::NixDownload);
    }

    #[tokio::test]
    async fn skips_nix_build_when_local_outputs_exist_on_disk() {
        let temp = crate::nix::TempDirGuard::create("garimpo-local-skip").unwrap();
        let existing_out = temp.path().join("realized-out");
        std::fs::write(&existing_out, b"ok").unwrap();

        let mut outputs = std::collections::BTreeMap::new();
        outputs.insert("out".to_owned(), existing_out.display().to_string());
        let job = crate::nix::DiscoveredNixJob {
            job_name: "nix:clippy".to_owned(),
            short_name: "clippy".to_owned(),
            flake_attr: "checks.x86_64-linux.clippy".to_owned(),
            drv_path: "/nix/store/local-clippy.drv".to_owned(),
            derivation_name: "clippy".to_owned(),
            system: crate::NixSystem::X86_64Linux,
            outputs,
            cache_status: crate::nix::EvalCacheStatus::Local,
            rebuild: false,
            timeout_secs: None,
            required_system_features: Vec::new(),
            eval_stats: None,
        };
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let mut exec_cfg =
            crate::nix::NixExecutorConfig::new(limits, crate::secrets::WorkerRuntimeEnv::default());
        exec_cfg.nix_binary = "/nonexistent/nix-binary".to_owned();
        let sink = crate::logs::MemoryLogSink::new();
        let outcome = crate::nix::build_derivation(
            temp.path(),
            &job,
            &exec_cfg,
            &crate::secrets::SecretMasker::empty(),
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, crate::nix::NixBuildStatus::Succeeded { cached: true });
        assert!(sink.combined_text().contains("cached locally"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rebuilds_local_output_when_rebuild_flag_is_set() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-local-rebuild").unwrap();
        let existing_out = temp.path().join("realized-out");
        std::fs::write(&existing_out, b"ok").unwrap();

        let marker = temp.path().join("ran.txt");
        let fake_nix = temp.path().join("fake-nix");
        let script = format!(
            "#!/bin/sh\nset -eu\nprintf '%s\\n' \"$XDG_CACHE_HOME\" > '{}'\necho rebuilt\n",
            marker.display()
        );
        std::fs::write(&fake_nix, script).unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut outputs = std::collections::BTreeMap::new();
        outputs.insert("out".to_owned(), existing_out.display().to_string());
        let job = crate::nix::DiscoveredNixJob {
            job_name: "nix:clippy".to_owned(),
            short_name: "clippy".to_owned(),
            flake_attr: "checks.x86_64-linux.clippy".to_owned(),
            drv_path: "/nix/store/local-clippy.drv".to_owned(),
            derivation_name: "clippy".to_owned(),
            system: crate::NixSystem::X86_64Linux,
            outputs,
            cache_status: crate::nix::EvalCacheStatus::Local,
            rebuild: true,
            timeout_secs: None,
            required_system_features: Vec::new(),
            eval_stats: None,
        };
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv {
            xdg_cache_home: Some("/var/lib/garimpo-worker/cache".to_owned()),
            ..crate::secrets::WorkerRuntimeEnv::from_host_minimal()
        };
        let mut exec_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env);
        exec_cfg.nix_binary = fake_nix.display().to_string();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::nix::build_derivation(
            temp.path(),
            &job,
            &exec_cfg,
            &crate::secrets::SecretMasker::empty(),
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, crate::nix::NixBuildStatus::Succeeded { cached: false });
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap().trim(),
            "/var/lib/garimpo-worker/cache"
        );
    }

    #[test]
    fn eval_target_budget_stays_within_memory_ceiling() {
        let homelab =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(8).unwrap()).unwrap();
        assert_eq!(homelab.workers().get(), 3);

        let (p1, l1) = crate::nix::eval_target_budget(homelab, 1);
        assert_eq!(p1.get(), 1);
        assert_eq!(l1.workers().get(), 3);

        let (p2, l2) = crate::nix::eval_target_budget(homelab, 2);
        assert_eq!(p2.get(), 2);
        assert_eq!(l2.workers().get(), 1);
        assert!(u64::try_from(p2.get()).unwrap() * l2.total_eval_budget_mib() <= 8_192);

        let (p4, l4) = crate::nix::eval_target_budget(homelab, 4);
        assert_eq!(p4.get(), 3);
        assert_eq!(l4.workers().get(), 1);
        assert!(u64::try_from(p4.get()).unwrap() * l4.total_eval_budget_mib() <= 8_192);

        let single_worker = crate::nix::EvalLimits::new(
            std::num::NonZeroU16::new(1).unwrap(),
            std::num::NonZeroU32::new(2_048).unwrap(),
            std::num::NonZeroU32::new(2_048).unwrap(),
        )
        .unwrap();
        let (ps, ls) = crate::nix::eval_target_budget(single_worker, 4);
        assert_eq!(ps.get(), 1);
        assert_eq!(ls.workers().get(), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn evaluates_multiple_targets_concurrently_with_shared_roots_and_xdg_cache_home() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-eval-par").unwrap();
        let barrier_dir = temp.path().join("barrier");
        std::fs::create_dir(&barrier_dir).unwrap();
        let cache_log = temp.path().join("xdg-cache.log");

        let fake_eval = temp.path().join("fake-eval-par");
        let script = format!(
            "#!/bin/sh\nset -eu\n\
             printf '%s\\n' \"${{XDG_CACHE_HOME:-}}\" >> '{cache_log}'\n\
             case \"$*\" in\n\
               *packages.x86_64-linux.default*)\n\
                 touch '{barrier}/pkg.ready'\n\
                 i=0\n\
                 while [ ! -f '{barrier}/chk.ready' ] && [ \"$i\" -lt 200 ]; do\n\
                   sleep 0.01\n\
                   i=$((i + 1))\n\
                 done\n\
                 [ -f '{barrier}/chk.ready' ]\n\
                 printf '%s\\n' '{{\"attr\":\"\",\"attrPath\":[],\
                 \"drvPath\":\"/nix/store/pkg-default.drv\",\"name\":\"default\",\
                 \"outputs\":{{\"out\":\"/nix/store/pkg-default-out\"}},\
                 \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}}'\n\
                 ;;\n\
               *)\n\
                 touch '{barrier}/chk.ready'\n\
                 i=0\n\
                 while [ ! -f '{barrier}/pkg.ready' ] && [ \"$i\" -lt 200 ]; do\n\
                   sleep 0.01\n\
                   i=$((i + 1))\n\
                 done\n\
                 [ -f '{barrier}/pkg.ready' ]\n\
                 printf '%s\\n' '{{\"attr\":\"clippy\",\"attrPath\":[\"clippy\"],\
                 \"drvPath\":\"/nix/store/chk-clippy.drv\",\"name\":\"clippy\",\
                 \"outputs\":{{\"out\":\"/nix/store/chk-clippy-out\"}},\
                 \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}}'\n\
                 ;;\n\
             esac\n",
            cache_log = cache_log.display(),
            barrier = barrier_dir.display(),
        );
        std::fs::write(&fake_eval, script).unwrap();
        std::fs::set_permissions(&fake_eval, std::fs::Permissions::from_mode(0o755)).unwrap();

        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(8).unwrap()).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv {
            xdg_cache_home: Some("/var/lib/garimpo-worker/cache".to_owned()),
            ..crate::secrets::WorkerRuntimeEnv::from_host_minimal()
        };
        let mut exec_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env);
        crate::nix::roots::install_fake_store(temp.path(), &mut exec_cfg.runtime_env).unwrap();
        exec_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();

        let nix_cfg = crate::config::NixConfig {
            extra_outputs: vec![
                crate::config::FlakeAttr::parse("packages.{system}.default").unwrap(),
            ],
            ..crate::config::NixConfig::default()
        };
        let reporter = crate::nix::MemoryEvalReporter::new();

        let result = crate::nix::evaluate_flake(
            temp.path(),
            ".",
            &nix_cfg,
            crate::NixSystem::X86_64Linux,
            &exec_cfg,
            &reporter,
        )
        .await
        .unwrap();

        assert_eq!(result.discovered.len(), 2);
        assert_eq!(result.discovered[0].flake_attr, "checks.x86_64-linux.clippy");
        assert_eq!(result.discovered[1].flake_attr, "packages.x86_64-linux.default");

        let caches: Vec<String> =
            std::fs::read_to_string(&cache_log).unwrap().lines().map(ToOwned::to_owned).collect();
        assert_eq!(caches, vec!["/var/lib/garimpo-worker/cache"; 2]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn does_not_skip_local_outputs_when_nix_remote_is_non_local() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-remote-noskip").unwrap();
        let existing_out = temp.path().join("realized-out");
        std::fs::write(&existing_out, b"ok").unwrap();

        let ran = temp.path().join("ran.flag");
        let fake_nix = temp.path().join("fake-nix");
        let script = format!("#!/bin/sh\nset -eu\n: > '{}'\n", ran.display());
        std::fs::write(&fake_nix, script).unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut outputs = std::collections::BTreeMap::new();
        outputs.insert("out".to_owned(), existing_out.display().to_string());
        let job = crate::nix::DiscoveredNixJob {
            job_name: "nix:clippy".to_owned(),
            short_name: "clippy".to_owned(),
            flake_attr: "checks.x86_64-linux.clippy".to_owned(),
            drv_path: "/nix/store/local-clippy.drv".to_owned(),
            derivation_name: "clippy".to_owned(),
            system: crate::NixSystem::X86_64Linux,
            outputs,
            cache_status: crate::nix::EvalCacheStatus::Local,
            rebuild: false,
            timeout_secs: None,
            required_system_features: Vec::new(),
            eval_stats: None,
        };
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv {
            nix_remote: Some("ssh-ng://remote-builder".to_owned()),
            ..crate::secrets::WorkerRuntimeEnv::from_host_minimal()
        };
        let mut exec_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env);
        exec_cfg.nix_binary = fake_nix.display().to_string();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::nix::build_derivation(
            temp.path(),
            &job,
            &exec_cfg,
            &crate::secrets::SecretMasker::empty(),
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, crate::nix::NixBuildStatus::Succeeded { cached: true });
        assert!(ran.exists(), "non-local NIX_REMOTE must still invoke nix build");
    }

    #[test]
    fn parse_nix_size_bytes_handles_iec_si_and_rejects_invalid() {
        assert_eq!(crate::nix::parse_nix_size_bytes("0 B"), Some(0));
        assert_eq!(crate::nix::parse_nix_size_bytes("512 B"), Some(512));
        assert_eq!(crate::nix::parse_nix_size_bytes("73.5 KiB"), Some(75_264));
        assert_eq!(crate::nix::parse_nix_size_bytes("10.9 MiB"), Some(11_429_479));
        assert_eq!(crate::nix::parse_nix_size_bytes("0.00 MiB"), Some(0));
        assert_eq!(crate::nix::parse_nix_size_bytes("1 GiB"), Some(1_073_741_824));
        assert_eq!(crate::nix::parse_nix_size_bytes("1.5 MB"), Some(1_500_000));
        assert_eq!(crate::nix::parse_nix_size_bytes("-1 MiB"), None);
        assert_eq!(crate::nix::parse_nix_size_bytes("10 XB"), None);
        assert_eq!(crate::nix::parse_nix_size_bytes("10. MiB"), None);
        assert_eq!(crate::nix::parse_nix_size_bytes("10 MiB extra"), None);
    }

    #[test]
    fn parse_dry_run_fetch_plan_enforces_bounds_and_fails_closed() {
        assert_eq!(
            crate::nix::parse_dry_run_fetch_plan(""),
            crate::nix::DryRunDecision::AlreadyLocal
        );
        assert_eq!(
            crate::nix::parse_dry_run_fetch_plan("warning: Git tree '/tmp/repo' is dirty\n"),
            crate::nix::DryRunDecision::AlreadyLocal
        );

        let single = "this path will be fetched (73.5 KiB download, 197.5 KiB unpacked):\n  \
                      /nix/store/5yk9i4x442q0gi3xhjwlkmzq30m8dxmr-xgcc-16.2.0-libgcc\n";
        assert_eq!(
            crate::nix::parse_dry_run_fetch_plan(single),
            crate::nix::DryRunDecision::FetchAllowed(crate::nix::FetchEstimate {
                path_count: 1,
                download_bytes: 75_264,
                unpacked_bytes: 202_240,
            })
        );

        let multi = "these 2 paths will be fetched (10.9 MiB download, 49.6 MiB unpacked):\n  \
                     /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-a\n  \
                     /nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-b\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(multi),
            crate::nix::DryRunDecision::FetchAllowed(crate::nix::FetchEstimate {
                path_count: 2,
                download_bytes: 11_429_479,
                unpacked_bytes: 52_009_370,
            })
        ));

        let too_many_paths =
            "these 257 paths will be fetched (10.0 MiB download, 20.0 MiB unpacked):\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(too_many_paths),
            crate::nix::DryRunDecision::ExceedsBounds { .. }
        ));

        let too_large_download =
            "these 4 paths will be fetched (256.1 MiB download, 300.0 MiB unpacked):\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(too_large_download),
            crate::nix::DryRunDecision::ExceedsBounds { .. }
        ));

        let too_large_unpacked =
            "these 4 paths will be fetched (100.0 MiB download, 1.1 GiB unpacked):\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(too_large_unpacked),
            crate::nix::DryRunDecision::ExceedsBounds { .. }
        ));

        let needs_build = "these 1 derivations will be built:\n  /nix/store/abc-foo.drv\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(needs_build),
            crate::nix::DryRunDecision::NeedsBuild { .. }
        ));

        let unknown_path = "don't know how to build these paths:\n  /nix/store/abc-missing-out\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(unknown_path),
            crate::nix::DryRunDecision::NeedsBuild { .. }
        ));

        let missing_sizes = "these 2 paths will be fetched:\n  /nix/store/abc-a\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(missing_sizes),
            crate::nix::DryRunDecision::UnrecognizedOutput { .. }
        ));

        let download_only =
            "these 2 paths will be fetched (10.0 MiB download):\n  /nix/store/abc-a\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(download_only),
            crate::nix::DryRunDecision::UnrecognizedOutput { .. }
        ));

        let unpacked_only =
            "these 2 paths will be fetched (10.0 MiB unpacked):\n  /nix/store/abc-a\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(unpacked_only),
            crate::nix::DryRunDecision::UnrecognizedOutput { .. }
        ));

        let duplicate_download =
            "these 2 paths will be fetched (1.0 MiB download, 2.0 MiB download):\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(duplicate_download),
            crate::nix::DryRunDecision::UnrecognizedOutput { .. }
        ));

        let with_extra = concat!(
            "this path will be fetched (1.0 MiB download, 2.0 MiB unpacked):\n",
            "  /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-a\n",
            "some unrecognized trailing section\n",
        );
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(with_extra),
            crate::nix::DryRunDecision::UnrecognizedOutput { .. }
        ));

        let path_with_phrase = concat!(
            "this path will be fetched (1.0 MiB download, 2.0 MiB unpacked):\n",
            "  /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-will-be-built\n",
        );
        assert_eq!(
            crate::nix::parse_dry_run_fetch_plan(path_with_phrase),
            crate::nix::DryRunDecision::FetchAllowed(crate::nix::FetchEstimate {
                path_count: 1,
                download_bytes: 1_048_576,
                unpacked_bytes: 2_097_152,
            })
        );

        let mystery = "something unexpected from nix\n";
        assert!(matches!(
            crate::nix::parse_dry_run_fetch_plan(mystery),
            crate::nix::DryRunDecision::UnrecognizedOutput { .. }
        ));

        let targets = vec!["/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-out".to_owned()];
        let dry_args = crate::nix::build_nix_cached_dry_run_args(&targets);
        assert_eq!(dry_args[dry_args.len() - 2], "--");
        let fetch_args = crate::nix::build_nix_cached_fetch_args(&targets);
        assert_eq!(fetch_args[fetch_args.len() - 2], "--");
    }

    #[test]
    fn format_cached_output_paths_formats_single_multi_and_truncated_outputs() {
        let mut single = std::collections::BTreeMap::new();
        single.insert("out".to_owned(), "/nix/store/abc-out".to_owned());
        assert_eq!(crate::nix::format_cached_output_paths(&single), "`/nix/store/abc-out`");

        let mut multi = std::collections::BTreeMap::new();
        multi.insert("dev".to_owned(), "/nix/store/abc-dev".to_owned());
        multi.insert("out".to_owned(), "/nix/store/abc-out".to_owned());
        assert_eq!(
            crate::nix::format_cached_output_paths(&multi),
            "`dev`=`/nix/store/abc-dev`, `out`=`/nix/store/abc-out`"
        );
    }
}
