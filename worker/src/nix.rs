use std::hash::BuildHasher as _;
use std::hash::Hasher as _;
use tokio::io::AsyncBufReadExt as _;
use tokio::io::AsyncReadExt as _;
use zeroize::Zeroize as _;

pub const HOMELAB_2_NIX_DAEMON_CEILING_MIB: u32 = 8_192;
pub const HOMELAB_2_NIX_DAEMON_CEILING: std::num::NonZeroU32 =
    std::num::NonZeroU32::MIN.saturating_add(HOMELAB_2_NIX_DAEMON_CEILING_MIB - 1);
pub const DEFAULT_WORKER_MEMORY_MIB: u32 = 2_048;
pub const MIN_WORKER_MEMORY_MIB: u32 = 512;
pub const MAX_EVAL_WORKERS: u16 = 8;
pub const DEFAULT_NIX_EVAL_TIMEOUT_SECS: u64 = 600;
pub const DEFAULT_NIX_BUILD_TIMEOUT_SECS: u64 = 1_800;
pub const DEFAULT_ATTIC_PUSH_TIMEOUT_SECS: u64 = 300;
pub const MAX_EVAL_LINE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_EVAL_JOBS: usize = 4_096;

const STDERR_READ_CHUNK_BYTES: usize = 8 * 1024;
const STDERR_TAIL_MAX_BYTES: usize = 8 * 1024;
const TEMP_DIR_CREATE_ATTEMPTS_MAX: usize = 64;

const _: () = assert!(HOMELAB_2_NIX_DAEMON_CEILING.get() == HOMELAB_2_NIX_DAEMON_CEILING_MIB);
const _: () = assert!(MIN_WORKER_MEMORY_MIB > 0);
const _: () = assert!(DEFAULT_WORKER_MEMORY_MIB >= MIN_WORKER_MEMORY_MIB);
const _: () = assert!(HOMELAB_2_NIX_DAEMON_CEILING_MIB >= DEFAULT_WORKER_MEMORY_MIB);
const _: () = assert!(MAX_EVAL_WORKERS > 0);
const _: () = assert!(MAX_EVAL_LINE_BYTES > 0);
const _: () = assert!(MAX_EVAL_JOBS > 0);
const _: () = assert!(STDERR_READ_CHUNK_BYTES > 0);
const _: () = assert!(STDERR_TAIL_MAX_BYTES > 0);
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
    Io(String),
    EvalFailed {
        target: String,
        exit_code: Option<i32>,
        stderr_tail: String,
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
    AtticConfigError(String),
    SecretMasker(crate::secrets::SecretMaskerError),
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
            Self::Io(message) => write!(f, "nix executor I/O error: {message}"),
            Self::EvalFailed { target, exit_code, stderr_tail } => {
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
            Self::AtticConfigError(reason) => write!(f, "attic configuration error: {reason}"),
            Self::SecretMasker(error) => std::fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for NixError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SecretMasker(error) => Some(error),
            _ => None,
        }
    }
}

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

    pub fn for_homelab_2(cpu_cores: std::num::NonZeroU32) -> Result<Self, NixError> {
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
    pub build_timeout: std::time::Duration,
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
            build_timeout: std::time::Duration::from_secs(DEFAULT_NIX_BUILD_TIMEOUT_SECS),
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
    pub gc_roots: TempDirGuard,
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
}

#[derive(Debug, Clone)]
pub struct AtticPushConfig {
    pub binary: String,
    pub server_name: String,
    pub server_url: String,
    pub cache_name: String,
    pub token: crate::secrets::SecretValue,
    pub token_allowed_branches: Vec<crate::config::BranchPattern>,
    pub timeout: std::time::Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtticSkipReason {
    NotConfigured,
    BuildFailed,
    NotPushEvent,
    BranchNotAllowedByConfig,
    BranchNotAllowedByToken,
    NoStorePaths,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AtticPushOutcome {
    Pushed {
        store_paths: Vec<String>,
        duration: std::time::Duration,
        log_summary: crate::logs::LogSummary,
    },
    Skipped {
        reason: AtticSkipReason,
    },
    Failed {
        exit_code: Option<i32>,
        duration: std::time::Duration,
        log_summary: crate::logs::LogSummary,
    },
    TimedOut {
        duration: std::time::Duration,
        log_summary: crate::logs::LogSummary,
    },
}

impl AtticPushOutcome {
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        matches!(self, Self::Pushed { .. } | Self::Skipped { .. })
    }

    #[must_use]
    pub const fn duration(&self) -> Option<std::time::Duration> {
        match *self {
            Self::Pushed { duration, .. }
            | Self::Failed { duration, .. }
            | Self::TimedOut { duration, .. } => Some(duration),
            Self::Skipped { .. } => None,
        }
    }

    #[must_use]
    pub const fn log_bytes_lost(&self) -> u64 {
        match self {
            Self::Pushed { log_summary, .. }
            | Self::Failed { log_summary, .. }
            | Self::TimedOut { log_summary, .. } => log_summary.dropped_bytes,
            Self::Skipped { .. } => 0,
        }
    }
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
    gc_roots_dir: &std::path::Path,
    limits: EvalLimits,
    check_cache_status: bool,
) -> Vec<String> {
    let mut args = vec!["--gc-roots-dir".to_owned(), gc_roots_dir.display().to_string()];
    args.extend(limits.cli_args());
    if check_cache_status {
        args.push("--check-cache-status".to_owned());
    }
    args.push("--flake".to_owned());
    args.push(format!("{flake_ref}#{target_attr}"));
    args
}

#[must_use]
pub fn build_nix_build_args(drv_path: &str, rebuild: bool) -> Vec<String> {
    let mut args =
        vec!["build".to_owned(), "--no-link".to_owned(), "--print-build-logs".to_owned()];
    if rebuild {
        args.push("--rebuild".to_owned());
    }
    args.push(format!("{drv_path}^*"));
    args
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
        required_system_features: raw.required_system_features,
        eval_stats: raw.stats,
    }))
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

#[cfg(unix)]
struct ProcessGroupGuard {
    group: Option<rustix::process::Pid>,
}

#[cfg(unix)]
impl ProcessGroupGuard {
    fn from_child(child: &tokio::process::Child) -> Self {
        let group = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(rustix::process::Pid::from_raw);
        Self { group }
    }

    fn kill_now(&mut self) {
        if let Some(group) = self.group.take() {
            match rustix::process::kill_process_group(group, rustix::process::Signal::KILL) {
                Ok(()) | Err(rustix::io::Errno::SRCH) => {},
                Err(error) => {
                    let pid = group.as_raw_nonzero().get();
                    tracing::warn!(pid, %error, "failed to kill nix-eval-jobs process group");
                },
            }
        }
    }
}

#[cfg(unix)]
impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        self.kill_now();
    }
}

struct EvalTargetTask {
    index: usize,
    repo_dir: std::path::PathBuf,
    flake_ref: String,
    target: EvalTarget,
    gc_roots_dir: std::path::PathBuf,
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
}

enum TargetEvalOutcome {
    Completed(TargetEvalOutput),
    Cancelled,
}

async fn evaluate_single_target(task: EvalTargetTask) -> Result<TargetEvalOutcome, NixError> {
    assert!(task.gc_roots_dir.is_dir(), "target gc_roots_dir must exist");
    let target_attr_root = task.target.attr_root();
    let args = build_nix_eval_jobs_args(
        &task.flake_ref,
        &target_attr_root,
        &task.gc_roots_dir,
        task.limits,
        task.check_cache_status,
    );

    let mut command = tokio::process::Command::new(&task.nix_eval_jobs_binary);
    command
        .args(&args)
        .current_dir(&task.repo_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    task.scrubbed.apply_to_tokio_command(&mut command);

    let mut child = command.spawn().map_err(|error| {
        NixError::Io(format!("failed to spawn {}: {error}", task.nix_eval_jobs_binary))
    })?;
    #[cfg(unix)]
    let mut group_guard = ProcessGroupGuard::from_child(&child);

    let Some(stdout) = child.stdout.take() else {
        return Err(NixError::Io("nix-eval-jobs stdout was not piped".to_owned()));
    };
    let Some(stderr) = child.stderr.take() else {
        return Err(NixError::Io("nix-eval-jobs stderr was not piped".to_owned()));
    };

    let mut stderr_task = AbortOnDrop::new(tokio::spawn(async move {
        let mut reader = stderr;
        let mut buf = [0u8; STDERR_READ_CHUNK_BYTES];
        let mut tail = std::collections::VecDeque::with_capacity(STDERR_TAIL_MAX_BYTES);
        loop {
            let read = reader.read(&mut buf).await?;
            if read == 0 {
                break;
            }
            append_bounded_tail(&mut tail, &buf[..read], STDERR_TAIL_MAX_BYTES);
        }
        let bytes: Vec<u8> = tail.into_iter().collect();
        Ok::<String, std::io::Error>(String::from_utf8_lossy(&bytes).into_owned())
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
        let stderr_tail = handle
            .await
            .map_err(|error| NixError::Io(error.to_string()))?
            .map_err(|error| NixError::Io(error.to_string()))?;

        if !status.success() && (status.code().is_none() || target_errors.is_empty()) {
            return Err(NixError::EvalFailed {
                target: target_attr_root.clone(),
                exit_code: status.code(),
                stderr_tail: stderr_tail.trim().to_owned(),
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
            stderr_task.abort();
            #[cfg(unix)]
            group_guard.kill_now();
            drop(child.kill().await);
            drop(child.wait().await);
            return Err(error);
        },
        Some(Err(_)) => {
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
            stderr_task.abort();
            #[cfg(unix)]
            group_guard.kill_now();
            drop(child.kill().await);
            drop(child.wait().await);
            return Ok(TargetEvalOutcome::Cancelled);
        },
    };

    Ok(TargetEvalOutcome::Completed(TargetEvalOutput {
        index: task.index,
        discovered: target_discovered,
        errors: target_errors,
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
    validate_flake_ref(flake_ref)?;

    let limits = executor_config
        .eval_limits
        .apply_config_overrides(nix_config.eval_workers, nix_config.max_memory_size_mib)?;

    let targets = build_eval_targets(nix_config, system);
    let gc_roots = TempDirGuard::create("garimpo-gc-roots")?;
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
    let mut target_gc_dirs = Vec::with_capacity(targets.len());
    for index in 0..targets.len() {
        let dir = gc_roots.path().join(format!("target-{index}"));
        create_private_dir(&dir).map_err(|error| NixError::Io(error.to_string()))?;
        target_gc_dirs.push(dir);
    }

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
        gc_roots_dir: target_gc_dirs[index].clone(),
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

    for (expected_index, output) in completed_targets.into_iter().enumerate() {
        assert_eq!(output.index, expected_index, "sorted targets match 0..targets.len()");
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

    Ok(NixEvalResult { discovered, eval_errors, duration: started.elapsed(), gc_roots })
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

fn append_bounded_tail(tail: &mut std::collections::VecDeque<u8>, data: &[u8], limit: usize) {
    if limit == 0 || data.is_empty() {
        return;
    }
    if data.len() >= limit {
        tail.clear();
        tail.extend(&data[data.len() - limit..]);
        assert!(tail.len() <= limit);
        return;
    }
    let overflow = tail.len().saturating_add(data.len()).saturating_sub(limit);
    if overflow > 0 {
        drop(tail.drain(..overflow));
    }
    tail.extend(data);
    assert!(tail.len() <= limit);
}

fn is_local_nix_store(nix_remote: Option<&str>) -> bool {
    matches!(nix_remote, None | Some("daemon" | "local"))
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

    let args = build_nix_build_args(&job.drv_path, job.rebuild);
    let mut command = tokio::process::Command::new(&executor_config.nix_binary);
    command
        .args(&args)
        .current_dir(repo_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    scrubbed.apply_to_tokio_command(&mut command);

    let started = std::time::Instant::now();
    let mut child = command.spawn().map_err(|error| {
        NixError::Io(format!("failed to spawn {}: {error}", executor_config.nix_binary))
    })?;

    let Some(stdout) = child.stdout.take() else {
        return Err(NixError::Io("nix build stdout was not piped".to_owned()));
    };
    let Some(stderr) = child.stderr.take() else {
        return Err(NixError::Io("nix build stderr was not piped".to_owned()));
    };

    let exit = crate::logs::record_child_output(
        &mut child,
        stdout,
        stderr,
        masker,
        &recorder,
        executor_config.build_timeout,
    )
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
                &format!("build timed out after {}s", executor_config.build_timeout.as_secs()),
            );
            NixBuildStatus::TimedOut
        },
    };

    let duration = started.elapsed();
    let log_summary = recorder.finish();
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
    })
}

pub fn evaluate_attic_push_gate<'a>(
    build_succeeded: bool,
    context: &crate::config::RunContext,
    nix_config: &crate::config::NixConfig,
    attic: Option<&'a AtticPushConfig>,
    store_paths: &[String],
) -> Result<&'a AtticPushConfig, AtticSkipReason> {
    let Some(attic) = attic else {
        return Err(AtticSkipReason::NotConfigured);
    };
    if !build_succeeded {
        return Err(AtticSkipReason::BuildFailed);
    }
    if context.event != crate::config::TriggerEvent::Push {
        return Err(AtticSkipReason::NotPushEvent);
    }
    if !nix_config.allows_attic_push(context) {
        return Err(AtticSkipReason::BranchNotAllowedByConfig);
    }
    if !attic.token_allowed_branches.iter().any(|pattern| pattern.matches(&context.ref_name)) {
        return Err(AtticSkipReason::BranchNotAllowedByToken);
    }
    if store_paths.is_empty() {
        return Err(AtticSkipReason::NoStorePaths);
    }
    Ok(attic)
}

pub async fn push_to_attic(
    build_succeeded: bool,
    context: &crate::config::RunContext,
    nix_config: &crate::config::NixConfig,
    attic: Option<&AtticPushConfig>,
    store_paths: &[String],
    runtime_env: &crate::secrets::WorkerRuntimeEnv,
    log_budget: crate::logs::LogBudget,
    log_sink: &dyn crate::logs::LogSink,
) -> Result<AtticPushOutcome, NixError> {
    let attic =
        match evaluate_attic_push_gate(build_succeeded, context, nix_config, attic, store_paths) {
            Ok(attic) => attic,
            Err(reason) => return Ok(AtticPushOutcome::Skipped { reason }),
        };

    validate_attic_identifier("cache name", &attic.cache_name)?;
    for path in store_paths {
        validate_store_path(path)?;
    }

    let xdg_dir = TempDirGuard::create("garimpo-attic-xdg")?;
    let home_dir = TempDirGuard::create("garimpo-attic-home")?;
    let tmp_dir = TempDirGuard::create("garimpo-attic-tmp")?;
    let attic_cfg_dir = xdg_dir.path().join("attic");
    create_private_dir(&attic_cfg_dir)
        .map_err(|error| NixError::AtticConfigError(error.to_string()))?;

    let mut config_toml =
        render_attic_client_config(&attic.server_name, &attic.server_url, attic.token.expose())?;
    let config_path = attic_cfg_dir.join("config.toml");
    let write_res = write_private_file(&config_path, config_toml.as_bytes());
    config_toml.zeroize();
    write_res?;

    let masker = crate::secrets::SecretMasker::from_secrets([&attic.token])
        .map_err(NixError::SecretMasker)?;
    let recorder = crate::logs::BoundedLogRecorder::new(log_sink, log_budget);

    let mut scrubbed = crate::secrets::ScrubbedEnv::build(
        runtime_env,
        home_dir.path(),
        tmp_dir.path(),
        &std::collections::BTreeMap::new(),
        &[],
        true,
    );
    scrubbed.set_worker_var("XDG_CONFIG_HOME", xdg_dir.path().display().to_string());

    let target_cache = format!("{}:{}", attic.server_name, attic.cache_name);
    let mut command = tokio::process::Command::new(&attic.binary);
    command
        .arg("push")
        .arg(&target_cache)
        .args(store_paths)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    scrubbed.apply_to_tokio_command(&mut command);

    let started = std::time::Instant::now();
    let mut child = command
        .spawn()
        .map_err(|error| NixError::Io(format!("failed to spawn {}: {error}", attic.binary)))?;

    let Some(stdout) = child.stdout.take() else {
        return Err(NixError::Io("attic stdout was not piped".to_owned()));
    };
    let Some(stderr) = child.stderr.take() else {
        return Err(NixError::Io("attic stderr was not piped".to_owned()));
    };

    let exit = crate::logs::record_child_output(
        &mut child,
        stdout,
        stderr,
        &masker,
        &recorder,
        attic.timeout,
    )
    .await
    .map_err(|error| NixError::Io(error.to_string()))?;
    let duration = started.elapsed();
    let outcome = match exit {
        crate::logs::ChildExit::Exited(exit_status) if exit_status.success() => {
            AtticPushOutcome::Pushed {
                store_paths: store_paths.to_vec(),
                duration,
                log_summary: recorder.finish(),
            }
        },
        crate::logs::ChildExit::Exited(exit_status) => AtticPushOutcome::Failed {
            exit_code: exit_status.code(),
            duration,
            log_summary: recorder.finish(),
        },
        crate::logs::ChildExit::TimedOut => {
            recorder.push_system_line(
                &masker,
                &format!("attic push timed out after {}s", attic.timeout.as_secs()),
            );
            AtticPushOutcome::TimedOut { duration, log_summary: recorder.finish() }
        },
    };

    Ok(outcome)
}

fn validate_attic_identifier(kind: &'static str, value: &str) -> Result<(), NixError> {
    let mut bytes = value.bytes();
    let Some(first) = bytes.next() else {
        return Err(NixError::AtticConfigError(format!("invalid attic {kind}: {value:?}")));
    };
    if !first.is_ascii_alphanumeric()
        || !bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(NixError::AtticConfigError(format!("invalid attic {kind}: {value:?}")));
    }
    Ok(())
}

fn render_attic_client_config(
    server_name: &str,
    server_url: &str,
    token: &str,
) -> Result<String, NixError> {
    validate_attic_identifier("server name", server_name)?;
    let url_rest =
        server_url.strip_prefix("https://").or_else(|| server_url.strip_prefix("http://"));
    let Some(host_and_path) = url_rest else {
        return Err(NixError::AtticConfigError(format!(
            "invalid attic server URL: {server_url:?}"
        )));
    };
    if host_and_path.is_empty()
        || server_url.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(NixError::AtticConfigError(format!(
            "invalid attic server URL: {server_url:?}"
        )));
    }
    if token.is_empty() || token.bytes().any(|b| b.is_ascii_control()) {
        return Err(NixError::AtticConfigError(
            "attic token must be non-empty and contain no control characters".to_owned(),
        ));
    }
    let escaped_url = serde_json::to_string(server_url)
        .map_err(|error| NixError::AtticConfigError(error.to_string()))?;
    let escaped_token = serde_json::to_string(token)
        .map_err(|error| NixError::AtticConfigError(error.to_string()))?;
    Ok(format!(
        "default-server = \"{server_name}\"\n\n[servers.{server_name}]\n\
         endpoint = {escaped_url}\ntoken = {escaped_token}\n"
    ))
}

fn write_private_file(path: &std::path::Path, content: &[u8]) -> Result<(), NixError> {
    #[cfg(unix)]
    {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;

        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|error| NixError::AtticConfigError(error.to_string()))?;
        file.write_all(content).map_err(|error| NixError::AtticConfigError(error.to_string()))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, content).map_err(|error| NixError::AtticConfigError(error.to_string()))
    }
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
    let mut raw = format!(
        "### `{}`\n\n- **Status:** {status_text}\n- **System:** `{}`\n\
         - **Duration:** {:.2}s\n- **Derivation:** `{}`\n",
        job.flake_attr,
        job.system,
        duration.as_secs_f64(),
        job.drv_path,
    );
    if !status.is_success() && !logs.tail_text.trim().is_empty() {
        let fence = crate::secrets::markdown_fence_for(&logs.tail_text);
        raw.push_str("\n#### Failure Logs\n\n");
        raw.push_str(&fence);
        raw.push_str("text\n");
        raw.push_str(&logs.tail_text);
        if !raw.ends_with('\n') {
            raw.push('\n');
        }
        raw.push_str(&fence);
        raw.push('\n');
    }
    crate::secrets::sanitize_check_run_summary(&raw, masker, crate::secrets::CHECK_RUN_MAX_BYTES)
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
        let gc = std::path::Path::new("/tmp/gc-roots");
        let args =
            crate::nix::build_nix_eval_jobs_args(".", "checks.x86_64-linux", gc, limits, true);
        assert_eq!(
            args,
            vec![
                "--gc-roots-dir",
                "/tmp/gc-roots",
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
            crate::nix::build_nix_build_args("/nix/store/abc.drv", false),
            vec!["build", "--no-link", "--print-build-logs", "/nix/store/abc.drv^*"]
        );
        assert_eq!(
            crate::nix::build_nix_build_args("/nix/store/abc.drv", true),
            vec!["build", "--no-link", "--print-build-logs", "--rebuild", "/nix/store/abc.drv^*"]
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
            attic_push_branches: vec![crate::config::BranchPattern::parse("main").unwrap()],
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

    #[test]
    fn attic_push_gate_blocks_pull_requests_failures_and_unscoped_branches() {
        let nix_cfg = crate::config::NixConfig {
            attic_push_branches: vec![
                crate::config::BranchPattern::parse("main").unwrap(),
                crate::config::BranchPattern::parse("release/*").unwrap(),
            ],
            ..crate::config::NixConfig::default()
        };
        let attic = crate::nix::AtticPushConfig {
            binary: "attic".to_owned(),
            server_name: "homelab".to_owned(),
            server_url: "http://attic.default.svc.cluster.local:8080".to_owned(),
            cache_name: "main".to_owned(),
            token: crate::secrets::SecretValue::new("attic-secret-token"),
            token_allowed_branches: vec![crate::config::BranchPattern::parse("main").unwrap()],
            timeout: std::time::Duration::from_secs(60),
        };
        let paths = vec!["/nix/store/abc-out".to_owned()];

        assert_eq!(
            crate::nix::evaluate_attic_push_gate(
                false,
                &crate::config::RunContext::push("refs/heads/main"),
                &nix_cfg,
                Some(&attic),
                &paths,
            )
            .err(),
            Some(crate::nix::AtticSkipReason::BuildFailed)
        );
        assert_eq!(
            crate::nix::evaluate_attic_push_gate(
                true,
                &crate::config::RunContext::pull_request("refs/heads/main"),
                &nix_cfg,
                Some(&attic),
                &paths,
            )
            .err(),
            Some(crate::nix::AtticSkipReason::NotPushEvent)
        );
        assert_eq!(
            crate::nix::evaluate_attic_push_gate(
                true,
                &crate::config::RunContext::push("refs/heads/feature"),
                &nix_cfg,
                Some(&attic),
                &paths,
            )
            .err(),
            Some(crate::nix::AtticSkipReason::BranchNotAllowedByConfig)
        );
        assert_eq!(
            crate::nix::evaluate_attic_push_gate(
                true,
                &crate::config::RunContext::push("refs/heads/release/1.0"),
                &nix_cfg,
                Some(&attic),
                &paths,
            )
            .err(),
            Some(crate::nix::AtticSkipReason::BranchNotAllowedByToken)
        );
        assert!(
            crate::nix::evaluate_attic_push_gate(
                true,
                &crate::config::RunContext::push("refs/heads/main"),
                &nix_cfg,
                Some(&attic),
                &paths,
            )
            .is_ok()
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn streams_eval_jobs_builds_and_attic_push_without_leaking_tokens() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-nix-fake").unwrap();
        let argv_log = temp.path().join("eval-argv.txt");
        let attic_argv_log = temp.path().join("attic-argv.txt");
        let attic_cfg_copy = temp.path().join("attic-cfg.txt");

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
                 echo 'error: assertion failed with token attic_push_secret_99' >&2\n\
                 exit 1\n\
                 ;;\n\
               *)\n\
                 echo 'built clippy cleanly'\n\
                 ;;\n\
             esac\n";
        std::fs::write(&fake_nix, nix_script).unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let fake_attic = temp.path().join("fake-attic");
        let attic_script = format!(
            "#!/bin/sh\nset -eu\nprintf '%s\\n' \"$@\" > '{}'\n\
             cp \"$XDG_CONFIG_HOME/attic/config.toml\" '{}'\n\
             echo 'pushing with token attic_push_secret_99' >&2\n",
            attic_argv_log.display(),
            attic_cfg_copy.display()
        );
        std::fs::write(&fake_attic, attic_script).unwrap();
        std::fs::set_permissions(&fake_attic, std::fs::Permissions::from_mode(0o755)).unwrap();

        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(8).unwrap()).unwrap();
        let mut exec_cfg = crate::nix::NixExecutorConfig::new(
            limits,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        exec_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();
        exec_cfg.nix_binary = fake_nix.display().to_string();

        let nix_cfg = crate::config::NixConfig {
            attic_push_branches: vec![crate::config::BranchPattern::parse("main").unwrap()],
            ..crate::config::NixConfig::default()
        };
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

        let secret = crate::secrets::SecretValue::new("attic_push_secret_99");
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

        let attic = crate::nix::AtticPushConfig {
            binary: fake_attic.display().to_string(),
            server_name: "homelab".to_owned(),
            server_url: "http://attic.default.svc.cluster.local:8080".to_owned(),
            cache_name: "main".to_owned(),
            token: secret.clone(),
            token_allowed_branches: vec![crate::config::BranchPattern::parse("main").unwrap()],
            timeout: std::time::Duration::from_secs(30),
        };
        let attic_sink = crate::logs::MemoryLogSink::new();
        let pushed = crate::nix::push_to_attic(
            true,
            &crate::config::RunContext::push("refs/heads/main"),
            &nix_cfg,
            Some(&attic),
            &["/nix/store/fake-clippy-out".to_owned()],
            &exec_cfg.runtime_env,
            exec_cfg.log_budget,
            &attic_sink,
        )
        .await
        .unwrap();
        assert!(matches!(pushed, crate::nix::AtticPushOutcome::Pushed { .. }));

        let attic_argv = std::fs::read_to_string(&attic_argv_log).unwrap();
        assert!(!attic_argv.contains(secret.expose()));
        assert!(attic_argv.contains("homelab:main"));

        let attic_cfg_contents = std::fs::read_to_string(&attic_cfg_copy).unwrap();
        assert!(attic_cfg_contents.contains(secret.expose()));

        let attic_logs = attic_sink.combined_text();
        assert!(!attic_logs.contains(secret.expose()));
        assert!(attic_logs.contains("[REDACTED]"));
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

        assert!(matches!(err, crate::nix::NixError::EvalFailed { exit_code: Some(137), .. }));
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
    async fn evaluates_multiple_targets_concurrently_with_isolated_gc_roots_and_xdg_cache_home() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-eval-par").unwrap();
        let barrier_dir = temp.path().join("barrier");
        std::fs::create_dir(&barrier_dir).unwrap();
        let gc_log = temp.path().join("gc-roots.log");
        let cache_log = temp.path().join("xdg-cache.log");

        let fake_eval = temp.path().join("fake-eval-par");
        let script = format!(
            "#!/bin/sh\nset -eu\n\
             gc_dir=''\n\
             prev=''\n\
             for arg in \"$@\"; do\n\
               if [ \"$prev\" = '--gc-roots-dir' ]; then gc_dir=\"$arg\"; fi\n\
               prev=\"$arg\"\n\
             done\n\
             printf '%s\\n' \"$gc_dir\" >> '{gc_log}'\n\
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
            gc_log = gc_log.display(),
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

        let gc_dirs: std::collections::BTreeSet<String> =
            std::fs::read_to_string(&gc_log).unwrap().lines().map(ToOwned::to_owned).collect();
        assert_eq!(gc_dirs.len(), 2, "each parallel target must get its own gc_roots subdir");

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
}
