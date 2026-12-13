use tokio::io::AsyncBufReadExt as _;

pub const HOMELAB_2_NIX_DAEMON_CEILING_MIB: u32 = 8_192;
pub const DEFAULT_WORKER_MEMORY_MIB: u32 = 2_048;
pub const MIN_WORKER_MEMORY_MIB: u32 = 512;
pub const MAX_EVAL_WORKERS: u16 = 8;
pub const DEFAULT_NIX_EVAL_TIMEOUT_SECS: u64 = 600;
pub const DEFAULT_NIX_BUILD_TIMEOUT_SECS: u64 = 1_800;
pub const DEFAULT_ATTIC_PUSH_TIMEOUT_SECS: u64 = 300;

static TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixError {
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
    InvalidEvalJson {
        line: String,
        reason: String,
    },
    ReporterFailed(String),
    AtticConfigError(String),
}

impl std::fmt::Display for NixError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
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
            Self::Io(message) => write!(f, "nix executor I/O error: {message}"),
            Self::EvalFailed { target, exit_code, stderr_tail } => {
                write!(f, "nix-eval-jobs failed for {target} (exit={exit_code:?}): {stderr_tail}")
            },
            Self::EvalTimedOut { target, timeout_secs } => {
                write!(f, "nix-eval-jobs timed out after {timeout_secs}s for {target}")
            },
            Self::InvalidEvalJson { line, reason } => {
                write!(f, "failed to parse nix-eval-jobs JSON line ({reason}): {line}")
            },
            Self::ReporterFailed(reason) => write!(f, "ReportEvalJobs failed: {reason}"),
            Self::AtticConfigError(reason) => write!(f, "attic configuration error: {reason}"),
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
        let max_by_memory = (budget_mib / per_worker_mib).max(1);
        let max_by_cpu = cpu_cores.get().min(u32::from(MAX_EVAL_WORKERS));
        let worker_count_u32 = max_by_memory.min(max_by_cpu).max(1);
        let worker_count = u16::try_from(worker_count_u32).unwrap_or(1);

        let workers = std::num::NonZeroU16::new(worker_count).unwrap_or(std::num::NonZeroU16::MIN);
        let max_memory_size_mib =
            std::num::NonZeroU32::new(per_worker_mib).unwrap_or(std::num::NonZeroU32::MIN);

        Self::new(workers, max_memory_size_mib, ceiling_mib)
    }

    pub fn for_homelab_2(cpu_cores: std::num::NonZeroU32) -> Result<Self, NixError> {
        let ceiling = std::num::NonZeroU32::new(HOMELAB_2_NIX_DAEMON_CEILING_MIB)
            .unwrap_or(std::num::NonZeroU32::MIN);
        Self::for_memory_ceiling(ceiling, cpu_cores)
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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EvalJobReport {
    pub name: String,
    pub kind: String,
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
            kind: "nix_build".to_owned(),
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
        let id = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir_name = format!("{prefix}-{}-{id}", std::process::id());
        let path = std::env::temp_dir().join(dir_name);
        std::fs::create_dir_all(&path).map_err(|error| NixError::Io(error.to_string()))?;
        Ok(Self { path })
    }

    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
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
    Pushed { store_paths: Vec<String>, duration: std::time::Duration },
    Skipped { reason: AtticSkipReason },
    Failed { exit_code: Option<i32>, log_summary: crate::logs::LogSummary },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalTarget {
    pub attr_root: String,
    pub is_checks_root: bool,
}

#[must_use]
pub fn build_eval_targets(
    nix_config: &crate::config::NixConfig,
    system: crate::NixSystem,
) -> Vec<EvalTarget> {
    if !nix_config.should_evaluate_system(system) {
        return Vec::new();
    }
    let mut targets =
        vec![EvalTarget { attr_root: format!("checks.{}", system.as_str()), is_checks_root: true }];
    let mut seen = std::collections::BTreeSet::new();
    seen.insert(targets[0].attr_root.clone());

    for extra in &nix_config.extra_outputs {
        let expanded = extra.expand_for_system(system);
        if seen.insert(expanded.clone()) {
            targets.push(EvalTarget { attr_root: expanded, is_checks_root: false });
        }
    }
    targets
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

    let flake_attr = if suffix.is_empty() {
        target.attr_root.clone()
    } else {
        format!("{}.{suffix}", target.attr_root)
    };

    if let Some(error) = raw.error {
        return Ok(ParsedEvalLine::Error(EvalAttrError { flake_attr, error }));
    }

    let Some(drv_path) = raw.drv_path else {
        return Err(NixError::InvalidEvalJson {
            line: line.to_owned(),
            reason: "missing both drvPath and error fields".to_owned(),
        });
    };

    let system = match raw.system.as_deref() {
        Some("x86_64-linux") => crate::NixSystem::X86_64Linux,
        Some("aarch64-linux") => crate::NixSystem::Aarch64Linux,
        Some("i686-linux") => crate::NixSystem::I686Linux,
        Some("x86_64-darwin") => crate::NixSystem::X86_64Darwin,
        Some("aarch64-darwin") => crate::NixSystem::Aarch64Darwin,
        _ => fallback_system,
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

    let job_name = if target.is_checks_root && !suffix.is_empty() {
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

pub async fn evaluate_flake(
    repo_dir: &std::path::Path,
    flake_ref: &str,
    nix_config: &crate::config::NixConfig,
    system: crate::NixSystem,
    executor_config: &NixExecutorConfig,
    reporter: &dyn EvalJobReporter,
) -> Result<NixEvalResult, NixError> {
    if flake_ref.trim().is_empty() || flake_ref.starts_with('-') {
        return Err(NixError::InvalidFlakeRef(flake_ref.to_owned()));
    }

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
    let mut discovered = Vec::new();
    let mut eval_errors = Vec::new();
    let mut seen_drvs = std::collections::BTreeSet::new();

    for target in &targets {
        let args = build_nix_eval_jobs_args(
            flake_ref,
            &target.attr_root,
            gc_roots.path(),
            limits,
            executor_config.check_cache_status,
        );

        let mut command = tokio::process::Command::new(&executor_config.nix_eval_jobs_binary);
        command
            .args(&args)
            .current_dir(repo_dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        scrubbed.apply_to_tokio_command(&mut command);

        let mut child = command.spawn().map_err(|error| {
            NixError::Io(format!(
                "failed to spawn {}: {error}",
                executor_config.nix_eval_jobs_binary
            ))
        })?;

        let Some(stdout) = child.stdout.take() else {
            return Err(NixError::Io("nix-eval-jobs stdout was not piped".to_owned()));
        };
        let Some(stderr) = child.stderr.take() else {
            return Err(NixError::Io("nix-eval-jobs stderr was not piped".to_owned()));
        };

        let eval_future = async {
            let mut stdout_lines = tokio::io::BufReader::new(stdout).lines();
            let stderr_task = tokio::spawn(async move {
                let mut reader = tokio::io::BufReader::new(stderr);
                let mut tail = String::new();
                let mut line = String::new();
                while let Ok(read) = reader.read_line(&mut line).await {
                    if read == 0 {
                        break;
                    }
                    tail.push_str(&line);
                    if tail.len() > 8_192 {
                        let drain_to = tail.len() - 8_192;
                        let cut = floor_boundary(&tail, drain_to);
                        drop(tail.drain(..cut));
                    }
                    line.clear();
                }
                tail
            });

            let mut target_discovered = Vec::new();
            let mut target_errors = Vec::new();

            while let Some(line) =
                stdout_lines.next_line().await.map_err(|error| NixError::Io(error.to_string()))?
            {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match parse_eval_job_line(trimmed, target, system, nix_config)? {
                    ParsedEvalLine::Job(job) => {
                        if seen_drvs.insert(job.flake_attr.clone()) {
                            let report =
                                job.to_eval_report(flake_ref, &executor_config.required_labels)?;
                            reporter.report_eval_job(&report).map_err(NixError::ReporterFailed)?;
                            target_discovered.push(job);
                        }
                    },
                    ParsedEvalLine::Error(eval_error) => {
                        target_errors.push(eval_error);
                    },
                }
            }

            let status = child.wait().await.map_err(|error| NixError::Io(error.to_string()))?;
            let stderr_tail = stderr_task.await.unwrap_or_default();

            if !status.success() && target_discovered.is_empty() && target_errors.is_empty() {
                return Err(NixError::EvalFailed {
                    target: target.attr_root.clone(),
                    exit_code: status.code(),
                    stderr_tail: stderr_tail.trim().to_owned(),
                });
            }

            Ok((target_discovered, target_errors))
        };

        let (target_discovered, target_errors) =
            match tokio::time::timeout(executor_config.eval_timeout, eval_future).await {
                Ok(result) => result?,
                Err(_) => {
                    return Err(NixError::EvalTimedOut {
                        target: target.attr_root.clone(),
                        timeout_secs: executor_config.eval_timeout.as_secs(),
                    });
                },
            };

        discovered.extend(target_discovered);
        eval_errors.extend(target_errors);
    }

    Ok(NixEvalResult { discovered, eval_errors, duration: started.elapsed(), gc_roots })
}

pub async fn build_derivation(
    repo_dir: &std::path::Path,
    job: &DiscoveredNixJob,
    executor_config: &NixExecutorConfig,
    masker: &crate::secrets::SecretMasker,
    log_sink: &dyn crate::logs::LogSink,
) -> Result<NixBuildOutcome, NixError> {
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

    let build_future = async {
        let (stdout_res, stderr_res, wait_res) = tokio::join!(
            crate::logs::pump_masked_reader(
                stdout,
                crate::logs::LogStream::Stdout,
                masker,
                &recorder,
            ),
            crate::logs::pump_masked_reader(
                stderr,
                crate::logs::LogStream::Stderr,
                masker,
                &recorder,
            ),
            child.wait(),
        );
        stdout_res.map_err(|error| NixError::Io(error.to_string()))?;
        stderr_res.map_err(|error| NixError::Io(error.to_string()))?;
        wait_res.map_err(|error| NixError::Io(error.to_string()))
    };

    let status = match tokio::time::timeout(executor_config.build_timeout, build_future).await {
        Ok(Ok(exit_status)) => {
            if exit_status.success() {
                let cached = !job.rebuild
                    && matches!(job.cache_status, EvalCacheStatus::Local | EvalCacheStatus::Cached);
                NixBuildStatus::Succeeded { cached }
            } else {
                NixBuildStatus::Failed { exit_code: exit_status.code() }
            }
        },
        Ok(Err(error)) => return Err(error),
        Err(_) => {
            drop(child.kill().await);
            drop(child.wait().await);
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

pub fn evaluate_attic_push_gate(
    build_succeeded: bool,
    context: &crate::config::RunContext,
    nix_config: &crate::config::NixConfig,
    attic: Option<&AtticPushConfig>,
    store_paths: &[String],
) -> Result<(), AtticSkipReason> {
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
    Ok(())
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
    if let Err(reason) =
        evaluate_attic_push_gate(build_succeeded, context, nix_config, attic, store_paths)
    {
        return Ok(AtticPushOutcome::Skipped { reason });
    }
    let Some(attic) = attic else {
        return Ok(AtticPushOutcome::Skipped { reason: AtticSkipReason::NotConfigured });
    };

    let xdg_dir = TempDirGuard::create("garimpo-attic-xdg")?;
    let home_dir = TempDirGuard::create("garimpo-attic-home")?;
    let tmp_dir = TempDirGuard::create("garimpo-attic-tmp")?;
    let attic_cfg_dir = xdg_dir.path().join("attic");
    std::fs::create_dir_all(&attic_cfg_dir)
        .map_err(|error| NixError::AtticConfigError(error.to_string()))?;

    let config_toml =
        render_attic_client_config(&attic.server_name, &attic.server_url, attic.token.expose())?;
    let config_path = attic_cfg_dir.join("config.toml");
    write_private_file(&config_path, config_toml.as_bytes())?;

    let masker = crate::secrets::SecretMasker::from_secrets([&attic.token]);
    let recorder = crate::logs::BoundedLogRecorder::new(log_sink, log_budget);

    let mut extra_env = std::collections::BTreeMap::new();
    let xdg_key = crate::config::EnvKey::parse("XDG_CONFIG_HOME")
        .map_err(|error| NixError::AtticConfigError(error.to_string()))?;
    extra_env.insert(xdg_key, xdg_dir.path().display().to_string());
    let scrubbed = crate::secrets::ScrubbedEnv::build(
        runtime_env,
        home_dir.path(),
        tmp_dir.path(),
        &extra_env,
        &[],
        true,
    );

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

    let push_future = async {
        let (stdout_res, stderr_res, wait_res) = tokio::join!(
            crate::logs::pump_masked_reader(
                stdout,
                crate::logs::LogStream::Stdout,
                &masker,
                &recorder,
            ),
            crate::logs::pump_masked_reader(
                stderr,
                crate::logs::LogStream::Stderr,
                &masker,
                &recorder,
            ),
            child.wait(),
        );
        stdout_res.map_err(|error| NixError::Io(error.to_string()))?;
        stderr_res.map_err(|error| NixError::Io(error.to_string()))?;
        wait_res.map_err(|error| NixError::Io(error.to_string()))
    };

    let outcome = match tokio::time::timeout(attic.timeout, push_future).await {
        Ok(Ok(exit_status)) if exit_status.success() => AtticPushOutcome::Pushed {
            store_paths: store_paths.to_vec(),
            duration: started.elapsed(),
        },
        Ok(Ok(exit_status)) => AtticPushOutcome::Failed {
            exit_code: exit_status.code(),
            log_summary: recorder.finish(),
        },
        Ok(Err(error)) => return Err(error),
        Err(_) => {
            drop(child.kill().await);
            drop(child.wait().await);
            recorder.push_system_line(
                &masker,
                &format!("attic push timed out after {}s", attic.timeout.as_secs()),
            );
            AtticPushOutcome::Failed { exit_code: None, log_summary: recorder.finish() }
        },
    };

    Ok(outcome)
}

fn render_attic_client_config(
    server_name: &str,
    server_url: &str,
    token: &str,
) -> Result<String, NixError> {
    if server_name.is_empty()
        || !server_name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(NixError::AtticConfigError(format!(
            "invalid attic server name: {server_name:?}"
        )));
    }
    if !(server_url.starts_with("http://") || server_url.starts_with("https://")) {
        return Err(NixError::AtticConfigError(format!(
            "invalid attic server URL: {server_url:?}"
        )));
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
        raw.push_str("\n#### Failure Logs\n\n```text\n");
        raw.push_str(&logs.tail_text);
        if !raw.ends_with('\n') {
            raw.push('\n');
        }
        raw.push_str("```\n");
    }
    crate::secrets::sanitize_check_run_summary(&raw, masker, crate::secrets::CHECK_RUN_MAX_BYTES)
}

fn floor_boundary(text: &str, index: usize) -> usize {
    let mut cut = index.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    cut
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

        let checks_target = crate::nix::EvalTarget {
            attr_root: "checks.x86_64-linux".to_owned(),
            is_checks_root: true,
        };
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

        let pkg_target = crate::nix::EvalTarget {
            attr_root: "packages.x86_64-linux.default".to_owned(),
            is_checks_root: false,
        };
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
            ),
            Err(crate::nix::AtticSkipReason::BuildFailed)
        );
        assert_eq!(
            crate::nix::evaluate_attic_push_gate(
                true,
                &crate::config::RunContext::pull_request("refs/heads/main"),
                &nix_cfg,
                Some(&attic),
                &paths,
            ),
            Err(crate::nix::AtticSkipReason::NotPushEvent)
        );
        assert_eq!(
            crate::nix::evaluate_attic_push_gate(
                true,
                &crate::config::RunContext::push("refs/heads/feature"),
                &nix_cfg,
                Some(&attic),
                &paths,
            ),
            Err(crate::nix::AtticSkipReason::BranchNotAllowedByConfig)
        );
        assert_eq!(
            crate::nix::evaluate_attic_push_gate(
                true,
                &crate::config::RunContext::push("refs/heads/release/1.0"),
                &nix_cfg,
                Some(&attic),
                &paths,
            ),
            Err(crate::nix::AtticSkipReason::BranchNotAllowedByToken)
        );
        assert_eq!(
            crate::nix::evaluate_attic_push_gate(
                true,
                &crate::config::RunContext::push("refs/heads/main"),
                &nix_cfg,
                Some(&attic),
                &paths,
            ),
            Ok(())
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
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]);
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
}
