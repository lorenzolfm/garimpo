pub const COMMAND_DEFAULT: [&str; 4] = ["nix", "flake", "check", "-L"];
pub const NIX_BINARY_DEFAULT: &str = "nix";
pub const NIX_EVAL_JOBS_BINARY_DEFAULT: &str = "nix-eval-jobs";
pub const GIT_BASE_URL_DEFAULT: &str = "https://github.com";
pub const LEASE_TTL_DEFAULT: std::time::Duration = std::time::Duration::from_secs(180);
pub const LEASE_TTL_MIN: std::time::Duration = std::time::Duration::from_secs(3);
pub const LEASE_TTL_MAX: std::time::Duration = std::time::Duration::from_hours(1);
pub const JOB_TIMEOUT_DEFAULT: std::time::Duration = std::time::Duration::from_hours(3);
pub const JOB_TIMEOUT_MAX: std::time::Duration = std::time::Duration::from_hours(24);
pub const MAX_CONCURRENCY_MAX: u16 = 256;
pub const NIX_CORES_MAX: u32 = 256;
pub const NIX_MAX_JOBS_MAX: u32 = 256;
pub const BIND_INTERFACE_LEN_MAX: usize = 15;
pub const ENV_NIX_CORES: &str = "GARIMPO_WORKER_NIX_CORES";
pub const ENV_NIX_MAX_JOBS: &str = "GARIMPO_WORKER_NIX_MAX_JOBS";
pub const ENV_CACHE_URL: &str = "GARIMPO_WORKER_CACHE_URL";
pub const ENV_BIND_INTERFACE: &str = "GARIMPO_WORKER_BIND_INTERFACE";
pub const ENV_BIND_ADDRESS: &str = "GARIMPO_WORKER_BIND_ADDRESS";
pub const BUDGET_CORES_MILLICORES_MIN: u32 = 1_000;
pub const BUDGET_CORES_MILLICORES_MAX: u32 = 256_000;
pub const BUDGET_MEMORY_MIB_MIN: u32 = 256;
pub const BUDGET_MEMORY_MIB_MAX: u32 = 16_777_216;
pub const BUDGET_MAX_JOBS_DEFAULT: u16 = 8;
pub const BUDGET_MAX_JOBS_MAX: u16 = 32;
pub const BUDGET_MEMORY_FLOOR_MIB_MIN: u32 = 256;
pub const BUDGET_MEMORY_FLOOR_MIB_DEFAULT: u32 = 2_048;
pub const BUDGET_MEMORY_FLOOR_MIB_MAX: u32 = 16_777_216;
pub const CI_SLOT_MEMORY_MIB_DEFAULT: u32 = 2_048;
pub const CI_SLOT_MEMORY_MIB_MIN: u32 = 64;
pub const CI_SLOT_MEMORY_MIB_MAX: u32 = 1_048_576;
pub const BATCH_SLOT_BASELINE_MEMORY_MIB: u32 = 1_024;
pub const BATCH_MAX_CPU_MILLICORES_MIN: u32 = project_config::CPU_MILLICORES_MIN;
pub const BATCH_MAX_CPU_MILLICORES_DEFAULT: std::num::NonZeroU32 =
    runner::spec::DEFAULT_MAX_CPU_MILLICORES;
pub const BATCH_MAX_CPU_MILLICORES_MAX: u32 = 64_000;
pub const BATCH_MAX_MEMORY_MIB_MIN: u32 = project_config::MEMORY_MIB_MIN;
pub const BATCH_MAX_MEMORY_MIB_DEFAULT: std::num::NonZeroU32 = runner::spec::DEFAULT_MAX_MEMORY_MIB;
pub const BATCH_MAX_MEMORY_MIB_MAX: u32 = CI_SLOT_MEMORY_MIB_MAX;
pub const LABELS_MAX: usize = 32;
pub const COMMAND_ARGS_MAX: usize = 64;
pub const DEPLOY_LABEL: &str = "deploy";
const BUDGET_LIMIT_CORES: &str = "--budget-limit-cores-millicores";
const BUDGET_LIMIT_MEMORY: &str = "--budget-limit-memory-mib";

const _: () = assert!(LEASE_TTL_MIN.as_secs() <= LEASE_TTL_DEFAULT.as_secs());
const _: () = assert!(LEASE_TTL_DEFAULT.as_secs() <= LEASE_TTL_MAX.as_secs());
const _: () = assert!(JOB_TIMEOUT_DEFAULT.as_secs() <= JOB_TIMEOUT_MAX.as_secs());
const _: () = assert!(BUDGET_CORES_MILLICORES_MIN > 0);
const _: () = assert!(BUDGET_CORES_MILLICORES_MIN <= BUDGET_CORES_MILLICORES_MAX);
const _: () = assert!(BUDGET_MEMORY_MIB_MIN > 0);
const _: () = assert!(BUDGET_MEMORY_MIB_MIN <= BUDGET_MEMORY_MIB_MAX);
const _: () = assert!(BUDGET_MAX_JOBS_DEFAULT > 0);
const _: () = assert!(BUDGET_MAX_JOBS_DEFAULT <= BUDGET_MAX_JOBS_MAX);
const _: () = assert!(BUDGET_MEMORY_FLOOR_MIB_MIN > 0);
const _: () = assert!(BUDGET_MEMORY_FLOOR_MIB_MIN <= BUDGET_MEMORY_FLOOR_MIB_DEFAULT);
const _: () = assert!(BUDGET_MEMORY_FLOOR_MIB_DEFAULT <= BUDGET_MEMORY_FLOOR_MIB_MAX);
const _: () = assert!(CI_SLOT_MEMORY_MIB_MIN > 0);
const _: () = assert!(CI_SLOT_MEMORY_MIB_MIN <= CI_SLOT_MEMORY_MIB_DEFAULT);
const _: () = assert!(CI_SLOT_MEMORY_MIB_DEFAULT <= CI_SLOT_MEMORY_MIB_MAX);
const _: () = assert!(BATCH_SLOT_BASELINE_MEMORY_MIB > 0);
const _: () = assert!(BATCH_MAX_CPU_MILLICORES_MIN > 0);
const _: () =
    assert!(BATCH_MAX_CPU_MILLICORES_MIN <= runner::spec::DEFAULT_MAX_CPU_MILLICORES.get());
const _: () =
    assert!(runner::spec::DEFAULT_MAX_CPU_MILLICORES.get() <= BATCH_MAX_CPU_MILLICORES_MAX);
const _: () = assert!(BATCH_MAX_MEMORY_MIB_MIN > 0);
const _: () = assert!(BATCH_MAX_MEMORY_MIB_MIN <= runner::spec::DEFAULT_MAX_MEMORY_MIB.get());
const _: () = assert!(runner::spec::DEFAULT_MAX_MEMORY_MIB.get() <= BATCH_MAX_MEMORY_MIB_MAX);

pub const CI_SLOT_MEMORY_DEFAULT: std::num::NonZeroU32 =
    std::num::NonZeroU32::MIN.saturating_add(CI_SLOT_MEMORY_MIB_DEFAULT - 1);

const _: () = assert!(CI_SLOT_MEMORY_DEFAULT.get() == CI_SLOT_MEMORY_MIB_DEFAULT);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetConfig {
    pub cores_millicores: std::num::NonZeroU32,
    pub memory_mib: std::num::NonZeroU32,
    pub max_jobs: std::num::NonZeroU16,
    pub memory_floor_mib: std::num::NonZeroU32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchConfig {
    pub backend: crate::batch::BatchBackend,
    pub data_dir: std::path::PathBuf,
    pub max_cpu_millicores: std::num::NonZeroU32,
    pub max_memory_mib: std::num::NonZeroU32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    pub server: String,
    pub name: String,
    pub state_dir: std::path::PathBuf,
    pub token_file: Option<std::path::PathBuf>,
    pub github_token_file: Option<std::path::PathBuf>,
    pub max_concurrency: std::num::NonZeroU16,
    pub labels: Vec<String>,
    pub command: Vec<String>,
    pub git_base_url: String,
    pub lease_ttl: std::time::Duration,
    pub job_timeout: std::time::Duration,
    pub nix_binary: String,
    pub nix_eval_jobs_binary: String,
    pub nix_cores: Option<std::num::NonZeroU32>,
    pub nix_max_jobs: Option<std::num::NonZeroU32>,
    pub cache_url: Option<crate::machines::CacheOrigin>,
    pub bind_interface: Option<String>,
    pub bind_address: Option<std::net::IpAddr>,
    pub caffeinate_per_job: Option<std::path::PathBuf>,
    pub memory_ceiling_mib: std::num::NonZeroU32,
    pub ci_slot_memory_mib: std::num::NonZeroU32,
    pub batch: Option<BatchConfig>,
    pub gate: Option<crate::gate::GateConfig>,
    pub nix_gc: Option<crate::nix_gc::NixGcConfig>,
    pub nix_daemon_cgroup: Option<std::path::PathBuf>,
    pub nix_daemon_observer: Option<std::path::PathBuf>,
    pub owner_active_cmd: Option<std::path::PathBuf>,
    pub budget: Option<BudgetConfig>,
    pub step_cache: crate::step_cache::StepCacheConfig,
    pub role: Role,
    pub pause_file: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Deploy,
    Workstation(crate::workstation::Config),
    Server(crate::node::Config),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionError {
    Unknown(String),
    MissingValue(&'static str),
    Repeated(&'static str),
    Missing(&'static str),
    Invalid { flag: &'static str, reason: &'static str },
}

impl std::fmt::Display for OptionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(flag) => write!(f, "unknown option for run: {flag}"),
            Self::MissingValue(flag) => write!(f, "{flag} needs a value"),
            Self::Repeated(flag) => write!(f, "{flag} given more than once"),
            Self::Missing(flag) => write!(f, "run needs {flag}"),
            Self::Invalid { flag, reason } => write!(f, "{flag}: {reason}"),
        }
    }
}

impl std::error::Error for OptionError {}

#[derive(Default)]
struct Given {
    server: Option<String>,
    name: Option<String>,
    state_dir: Option<String>,
    token_file: Option<String>,
    github_token_file: Option<String>,
    max_concurrency: Option<String>,
    labels: Vec<String>,
    command: Option<String>,
    git_base_url: Option<String>,
    lease_ttl_secs: Option<String>,
    job_timeout_secs: Option<String>,
    nix_binary: Option<String>,
    nix_eval_jobs_binary: Option<String>,
    nix_cores: Option<String>,
    nix_max_jobs: Option<String>,
    cache_url: Option<String>,
    bind_interface: Option<String>,
    bind_address: Option<String>,
    caffeinate_per_job: Option<String>,
    memory_ceiling_mib: Option<String>,
    ci_slot_memory_mib: Option<String>,
    batch_backend: Option<String>,
    batch_data_dir: Option<String>,
    batch_namespace: Option<String>,
    batch_node_name: Option<String>,
    batch_pvc_name: Option<String>,
    batch_image_pull_secrets: Vec<String>,
    batch_max_cpu_millicores: Option<String>,
    batch_max_memory_mib: Option<String>,
    podman_bin: Option<String>,
    gate_cmd: Option<String>,
    gate_interval_secs: Option<String>,
    hysteresis_secs: Option<String>,
    nix_gc_trigger_disk_percent: Option<String>,
    nix_gc_target_disk_percent: Option<String>,
    nix_daemon_cgroup: Option<String>,
    nix_daemon_observer: Option<String>,
    owner_active_cmd: Option<String>,
    budget_cores_millicores: Option<String>,
    budget_memory_mib: Option<String>,
    budget_max_jobs: Option<String>,
    budget_memory_floor_mib: Option<String>,
    step_cache_max_mib: Option<String>,
    step_cache_idle_ttl_secs: Option<String>,
    budget_limit_cores_millicores: Option<String>,
    budget_limit_memory_mib: Option<String>,
    present_budget_cores_millicores: Option<String>,
    present_budget_memory_mib: Option<String>,
    present_budget_max_jobs: Option<String>,
    pressure: Vec<String>,
    pause_file: Option<String>,
}

fn set_once(
    slot: &mut Option<String>,
    flag: &'static str,
    value: String,
) -> Result<(), OptionError> {
    if slot.is_some() {
        return Err(OptionError::Repeated(flag));
    }
    *slot = Some(value);
    Ok(())
}

fn absolute_path(flag: &'static str, raw: String) -> Result<std::path::PathBuf, OptionError> {
    let path = std::path::PathBuf::from(raw);
    if !path.is_absolute() {
        return Err(OptionError::Invalid { flag, reason: "must be an absolute path" });
    }
    Ok(path)
}

fn seconds(
    flag: &'static str,
    raw: &str,
    min: std::time::Duration,
    max: std::time::Duration,
    reason: &'static str,
) -> Result<std::time::Duration, OptionError> {
    let secs: u64 = raw.parse().map_err(|_| OptionError::Invalid { flag, reason })?;
    let duration = std::time::Duration::from_secs(secs);
    if duration < min || duration > max {
        return Err(OptionError::Invalid { flag, reason });
    }
    Ok(duration)
}

impl RunOptions {
    #[must_use]
    pub const fn is_deploy_worker(&self) -> bool {
        matches!(self.role, Role::Deploy)
    }

    pub fn parse(arguments: Vec<String>) -> Result<Self, OptionError> {
        #[expect(
            clippy::disallowed_methods,
            reason = "worker CLI options fall back to GARIMPO_WORKER_* runtime env vars"
        )]
        let env =
            |key: &str| std::env::var_os(key).map(|value| value.to_string_lossy().into_owned());
        Self::parse_with_env(arguments, env)
    }

    pub fn parse_with_env(
        arguments: Vec<String>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, OptionError> {
        let mut given = Given::default();
        let mut iter = arguments.into_iter();
        while let Some(flag) = iter.next() {
            let name: &'static str = match flag.as_str() {
                "--server" => "--server",
                "--name" => "--name",
                "--state-dir" => "--state-dir",
                "--token-file" => "--token-file",
                "--github-token-file" => "--github-token-file",
                "--max-concurrency" => "--max-concurrency",
                "--label" => "--label",
                "--command" => "--command",
                "--git-base-url" => "--git-base-url",
                "--lease-ttl-secs" => "--lease-ttl-secs",
                "--job-timeout-secs" => "--job-timeout-secs",
                "--nix-binary" => "--nix-binary",
                "--nix-eval-jobs" => "--nix-eval-jobs",
                "--nix-cores" => "--nix-cores",
                "--nix-max-jobs" => "--nix-max-jobs",
                "--cache-url" => "--cache-url",
                "--bind-interface" => "--bind-interface",
                "--bind-address" => "--bind-address",
                "--caffeinate-per-job" => "--caffeinate-per-job",
                "--memory-ceiling-mib" => "--memory-ceiling-mib",
                "--ci-slot-memory-mib" => "--ci-slot-memory-mib",
                "--batch-backend" => "--batch-backend",
                "--batch-data-dir" => "--batch-data-dir",
                "--batch-namespace" => "--batch-namespace",
                "--batch-node-name" => "--batch-node-name",
                "--batch-pvc-name" => "--batch-pvc-name",
                "--batch-image-pull-secret" => "--batch-image-pull-secret",
                "--batch-max-cpu-millicores" => "--batch-max-cpu-millicores",
                "--batch-max-memory-mib" => "--batch-max-memory-mib",
                "--podman-bin" => "--podman-bin",
                "--gate-cmd" => "--gate-cmd",
                "--gate-interval-secs" => "--gate-interval-secs",
                "--hysteresis-secs" => "--hysteresis-secs",
                "--nix-gc-trigger-disk-percent" => "--nix-gc-trigger-disk-percent",
                "--nix-gc-target-disk-percent" => "--nix-gc-target-disk-percent",
                "--nix-daemon-cgroup" => "--nix-daemon-cgroup",
                "--nix-daemon-observer" => "--nix-daemon-observer",
                "--owner-active-cmd" => "--owner-active-cmd",
                "--budget-cores-millicores" => "--budget-cores-millicores",
                "--budget-memory-mib" => "--budget-memory-mib",
                "--budget-max-jobs" => "--budget-max-jobs",
                "--budget-memory-floor-mib" => "--budget-memory-floor-mib",
                "--step-cache-max-mib" => "--step-cache-max-mib",
                "--step-cache-idle-ttl-secs" => "--step-cache-idle-ttl-secs",
                "--budget-limit-cores-millicores" => "--budget-limit-cores-millicores",
                "--budget-limit-memory-mib" => "--budget-limit-memory-mib",
                "--present-budget-cores-millicores" => "--present-budget-cores-millicores",
                "--present-budget-memory-mib" => "--present-budget-memory-mib",
                "--present-budget-max-jobs" => "--present-budget-max-jobs",
                "--pressure" => "--pressure",
                "--pause-file" => "--pause-file",
                _ => return Err(OptionError::Unknown(flag)),
            };
            let value = iter.next().ok_or(OptionError::MissingValue(name))?;
            match name {
                "--server" => set_once(&mut given.server, name, value)?,
                "--name" => set_once(&mut given.name, name, value)?,
                "--state-dir" => set_once(&mut given.state_dir, name, value)?,
                "--token-file" => set_once(&mut given.token_file, name, value)?,
                "--github-token-file" => set_once(&mut given.github_token_file, name, value)?,
                "--max-concurrency" => set_once(&mut given.max_concurrency, name, value)?,
                "--label" => given.labels.push(value),
                "--command" => set_once(&mut given.command, name, value)?,
                "--git-base-url" => set_once(&mut given.git_base_url, name, value)?,
                "--lease-ttl-secs" => set_once(&mut given.lease_ttl_secs, name, value)?,
                "--job-timeout-secs" => set_once(&mut given.job_timeout_secs, name, value)?,
                "--nix-binary" => set_once(&mut given.nix_binary, name, value)?,
                "--nix-eval-jobs" => set_once(&mut given.nix_eval_jobs_binary, name, value)?,
                "--nix-cores" => set_once(&mut given.nix_cores, name, value)?,
                "--nix-max-jobs" => set_once(&mut given.nix_max_jobs, name, value)?,
                "--cache-url" => set_once(&mut given.cache_url, name, value)?,
                "--bind-interface" => set_once(&mut given.bind_interface, name, value)?,
                "--bind-address" => set_once(&mut given.bind_address, name, value)?,
                "--caffeinate-per-job" => set_once(&mut given.caffeinate_per_job, name, value)?,
                "--memory-ceiling-mib" => set_once(&mut given.memory_ceiling_mib, name, value)?,
                "--ci-slot-memory-mib" => set_once(&mut given.ci_slot_memory_mib, name, value)?,
                "--batch-backend" => set_once(&mut given.batch_backend, name, value)?,
                "--batch-data-dir" => set_once(&mut given.batch_data_dir, name, value)?,
                "--batch-namespace" => set_once(&mut given.batch_namespace, name, value)?,
                "--batch-node-name" => set_once(&mut given.batch_node_name, name, value)?,
                "--batch-pvc-name" => set_once(&mut given.batch_pvc_name, name, value)?,
                "--batch-image-pull-secret" => given.batch_image_pull_secrets.push(value),
                "--batch-max-cpu-millicores" => {
                    set_once(&mut given.batch_max_cpu_millicores, name, value)?;
                },
                "--batch-max-memory-mib" => {
                    set_once(&mut given.batch_max_memory_mib, name, value)?;
                },
                "--podman-bin" => set_once(&mut given.podman_bin, name, value)?,
                "--gate-cmd" => set_once(&mut given.gate_cmd, name, value)?,
                "--gate-interval-secs" => set_once(&mut given.gate_interval_secs, name, value)?,
                "--hysteresis-secs" => set_once(&mut given.hysteresis_secs, name, value)?,
                "--nix-gc-trigger-disk-percent" => {
                    set_once(&mut given.nix_gc_trigger_disk_percent, name, value)?;
                },
                "--nix-gc-target-disk-percent" => {
                    set_once(&mut given.nix_gc_target_disk_percent, name, value)?;
                },
                "--nix-daemon-cgroup" => set_once(&mut given.nix_daemon_cgroup, name, value)?,
                "--nix-daemon-observer" => {
                    set_once(&mut given.nix_daemon_observer, name, value)?;
                },
                "--owner-active-cmd" => set_once(&mut given.owner_active_cmd, name, value)?,
                "--budget-cores-millicores" => {
                    set_once(&mut given.budget_cores_millicores, name, value)?;
                },
                "--budget-memory-mib" => set_once(&mut given.budget_memory_mib, name, value)?,
                "--budget-max-jobs" => set_once(&mut given.budget_max_jobs, name, value)?,
                "--budget-memory-floor-mib" => {
                    set_once(&mut given.budget_memory_floor_mib, name, value)?;
                },
                "--step-cache-max-mib" => {
                    set_once(&mut given.step_cache_max_mib, name, value)?;
                },
                "--step-cache-idle-ttl-secs" => {
                    set_once(&mut given.step_cache_idle_ttl_secs, name, value)?;
                },
                "--budget-limit-cores-millicores" => {
                    set_once(&mut given.budget_limit_cores_millicores, name, value)?;
                },
                "--budget-limit-memory-mib" => {
                    set_once(&mut given.budget_limit_memory_mib, name, value)?;
                },
                "--present-budget-cores-millicores" => {
                    set_once(&mut given.present_budget_cores_millicores, name, value)?;
                },
                "--present-budget-memory-mib" => {
                    set_once(&mut given.present_budget_memory_mib, name, value)?;
                },
                "--present-budget-max-jobs" => {
                    set_once(&mut given.present_budget_max_jobs, name, value)?;
                },
                "--pressure" => given.pressure.push(value),
                "--pause-file" => set_once(&mut given.pause_file, name, value)?,
                _ => unreachable!("{name} is matched above"),
            }
        }
        Self::from_given(given, &env)
    }

    fn from_given(
        given: Given,
        env: &impl Fn(&str) -> Option<String>,
    ) -> Result<Self, OptionError> {
        let server = given.server.ok_or(OptionError::Missing("--server"))?;
        if server.starts_with("https://") {
            return Err(OptionError::Invalid {
                flag: "--server",
                reason: "garimpo-worker has no TLS built in yet; reach garimpo's gRPC port over \
                         http:// inside the cluster or the tailnet",
            });
        }
        if !server.starts_with("http://") || server.len() == "http://".len() {
            return Err(OptionError::Invalid {
                flag: "--server",
                reason: "must be an http:// URL, as http://garimpo:50051",
            });
        }
        let name = given.name.ok_or(OptionError::Missing("--name"))?;
        if name.is_empty() {
            return Err(OptionError::Invalid { flag: "--name", reason: "must not be empty" });
        }
        let state_dir = absolute_path(
            "--state-dir",
            given.state_dir.ok_or(OptionError::Missing("--state-dir"))?,
        )?;
        let batch = parse_batch_config(
            given.batch_backend.as_deref(),
            given.batch_data_dir,
            given.batch_namespace,
            given.batch_node_name,
            given.batch_pvc_name,
            given.batch_image_pull_secrets,
            given.batch_max_cpu_millicores.as_deref(),
            given.batch_max_memory_mib.as_deref(),
            given.podman_bin.as_deref(),
            &name,
            &state_dir,
        )?;
        let token_file =
            given.token_file.map(|raw| absolute_path("--token-file", raw)).transpose()?;
        let github_token_file = given
            .github_token_file
            .map(|raw| absolute_path("--github-token-file", raw))
            .transpose()?;
        let max_concurrency = match given.max_concurrency {
            None => std::num::NonZeroU16::MIN,
            Some(raw) => raw
                .parse::<std::num::NonZeroU16>()
                .ok()
                .filter(|count| count.get() <= MAX_CONCURRENCY_MAX)
                .ok_or(OptionError::Invalid {
                    flag: "--max-concurrency",
                    reason: "must be in 1..=256",
                })?,
        };
        if given.labels.len() > LABELS_MAX {
            return Err(OptionError::Invalid { flag: "--label", reason: "at most 32 labels" });
        }
        if given.labels.iter().any(String::is_empty) {
            return Err(OptionError::Invalid { flag: "--label", reason: "must not be empty" });
        }
        let command: Vec<String> = match given.command {
            None => COMMAND_DEFAULT.iter().map(|part| (*part).to_owned()).collect(),
            Some(raw) => raw.split_ascii_whitespace().map(str::to_owned).collect(),
        };
        if command.is_empty() || command.len() > COMMAND_ARGS_MAX {
            return Err(OptionError::Invalid {
                flag: "--command",
                reason: "must hold 1..=64 words, split on whitespace, with no shell",
            });
        }
        let git_base_url = given.git_base_url.unwrap_or_else(|| GIT_BASE_URL_DEFAULT.to_owned());
        let scheme_ok = ["https://", "http://", "file://"]
            .iter()
            .any(|scheme| git_base_url.starts_with(scheme) && git_base_url.len() > scheme.len());
        if !scheme_ok || git_base_url.ends_with('/') {
            return Err(OptionError::Invalid {
                flag: "--git-base-url",
                reason: "must be an https://, http:// or file:// URL with no trailing slash",
            });
        }
        let lease_ttl = match given.lease_ttl_secs {
            None => LEASE_TTL_DEFAULT,
            Some(raw) => seconds(
                "--lease-ttl-secs",
                &raw,
                LEASE_TTL_MIN,
                LEASE_TTL_MAX,
                "must be whole seconds in 3..=3600",
            )?,
        };
        let job_timeout = match given.job_timeout_secs {
            None => JOB_TIMEOUT_DEFAULT,
            Some(raw) => seconds(
                "--job-timeout-secs",
                &raw,
                std::time::Duration::from_secs(1),
                JOB_TIMEOUT_MAX,
                "must be whole seconds in 1..=86400",
            )?,
        };
        let nix_binary = match given.nix_binary {
            None => NIX_BINARY_DEFAULT.to_owned(),
            Some(raw) if raw.trim().is_empty() || raw.contains('\0') => {
                return Err(OptionError::Invalid {
                    flag: "--nix-binary",
                    reason: "must not be empty or contain NUL",
                });
            },
            Some(raw) => raw,
        };
        let nix_eval_jobs_binary = match given.nix_eval_jobs_binary {
            None => NIX_EVAL_JOBS_BINARY_DEFAULT.to_owned(),
            Some(raw) if raw.trim().is_empty() || raw.contains('\0') => {
                return Err(OptionError::Invalid {
                    flag: "--nix-eval-jobs",
                    reason: "must not be empty or contain NUL",
                });
            },
            Some(raw) => raw,
        };
        let env_unless_empty = |key: &str| env(key).filter(|value| !value.is_empty());
        let nix_cores = given
            .nix_cores
            .or_else(|| env_unless_empty(ENV_NIX_CORES))
            .map(|raw| {
                raw.parse::<std::num::NonZeroU32>()
                    .ok()
                    .filter(|value| value.get() <= NIX_CORES_MAX)
                    .ok_or(OptionError::Invalid {
                        flag: "--nix-cores",
                        reason: "must be a whole number in 1..=256",
                    })
            })
            .transpose()?;
        let nix_max_jobs = given
            .nix_max_jobs
            .or_else(|| env_unless_empty(ENV_NIX_MAX_JOBS))
            .map(|raw| {
                raw.parse::<std::num::NonZeroU32>()
                    .ok()
                    .filter(|value| value.get() <= NIX_MAX_JOBS_MAX)
                    .ok_or(OptionError::Invalid {
                        flag: "--nix-max-jobs",
                        reason: "must be a whole number in 1..=256",
                    })
            })
            .transpose()?;
        let cache_url = given
            .cache_url
            .or_else(|| env_unless_empty(ENV_CACHE_URL))
            .map(|raw| {
                crate::machines::CacheOrigin::parse(&raw).ok_or(OptionError::Invalid {
                    flag: "--cache-url",
                    reason: "must be an http:// or https:// origin without credentials, path, \
                             query, or fragment",
                })
            })
            .transpose()?;
        let bind_interface = given
            .bind_interface
            .or_else(|| env(ENV_BIND_INTERFACE))
            .map(|raw| parse_bind_interface("--bind-interface", raw))
            .transpose()?;
        let bind_address = given
            .bind_address
            .or_else(|| env(ENV_BIND_ADDRESS))
            .map(|raw| parse_bind_address("--bind-address", &raw))
            .transpose()?;
        let caffeinate_per_job = given
            .caffeinate_per_job
            .map(|raw| absolute_path("--caffeinate-per-job", raw))
            .transpose()?;
        let memory_ceiling_mib = match given.memory_ceiling_mib {
            None => crate::nix::HOMELAB_2_NIX_DAEMON_CEILING,
            Some(raw) => raw
                .parse::<std::num::NonZeroU32>()
                .ok()
                .filter(|mib| mib.get() >= crate::nix::MIN_WORKER_MEMORY_MIB)
                .ok_or(OptionError::Invalid {
                    flag: "--memory-ceiling-mib",
                    reason: "must be whole MiB >= 512",
                })?,
        };
        let ci_slot_memory_mib = match given.ci_slot_memory_mib {
            None => CI_SLOT_MEMORY_DEFAULT,
            Some(raw) => raw
                .parse::<std::num::NonZeroU32>()
                .ok()
                .filter(|mib| {
                    (CI_SLOT_MEMORY_MIB_MIN..=CI_SLOT_MEMORY_MIB_MAX).contains(&mib.get())
                })
                .ok_or(OptionError::Invalid {
                    flag: "--ci-slot-memory-mib",
                    reason: "must be whole MiB in 64..=1048576",
                })?,
        };
        let gate = parse_gate_config(
            given.gate_cmd,
            given.gate_interval_secs.as_deref(),
            given.hysteresis_secs.as_deref(),
        )?;
        let nix_gc = parse_nix_gc_config(
            given.nix_gc_trigger_disk_percent.as_deref(),
            given.nix_gc_target_disk_percent.as_deref(),
        )?;
        let nix_daemon_cgroup = given
            .nix_daemon_cgroup
            .map(|raw| absolute_path("--nix-daemon-cgroup", raw))
            .transpose()?;
        let nix_daemon_observer = given
            .nix_daemon_observer
            .map(|raw| {
                let path = absolute_path("--nix-daemon-observer", raw)?;
                if path.file_name().is_none() {
                    return Err(OptionError::Invalid {
                        flag: "--nix-daemon-observer",
                        reason: "must name a socket file",
                    });
                }
                Ok(path)
            })
            .transpose()?;
        let owner_active_cmd = given
            .owner_active_cmd
            .map(|raw| absolute_path("--owner-active-cmd", raw))
            .transpose()?;
        let is_deploy = given.labels.iter().any(|label| label == DEPLOY_LABEL);
        let budget = parse_budget_config(
            given.budget_cores_millicores.as_deref(),
            given.budget_memory_mib.as_deref(),
            given.budget_max_jobs.as_deref(),
            given.budget_memory_floor_mib.as_deref(),
            is_deploy,
        )?;
        let step_cache = parse_step_cache_config(
            given.step_cache_max_mib.as_deref(),
            given.step_cache_idle_ttl_secs.as_deref(),
        )?;
        let workstation = parse_workstation_config(
            budget,
            given.present_budget_cores_millicores.as_deref(),
            given.present_budget_memory_mib.as_deref(),
            given.present_budget_max_jobs.as_deref(),
            &given.pressure,
        )?;
        let limits_given = [
            (BUDGET_LIMIT_CORES, given.budget_limit_cores_millicores.is_some()),
            (BUDGET_LIMIT_MEMORY, given.budget_limit_memory_mib.is_some()),
        ];
        let role = if is_deploy {
            let reason = "deploy workers cannot use budget leasing";
            refuse_given(&limits_given, reason)?;
            refuse_given(&[("--pressure", !given.pressure.is_empty())], reason)?;
            Role::Deploy
        } else if let Some(workstation) = workstation {
            refuse_given(&limits_given, "the owner of a workstation sets its budgets")?;
            Role::Workstation(workstation)
        } else {
            Role::Server(parse_node_config(
                budget,
                given.budget_limit_cores_millicores.as_deref(),
                given.budget_limit_memory_mib.as_deref(),
                &given.pressure,
            )?)
        };
        let pause_file =
            given.pause_file.map(|raw| absolute_path("--pause-file", raw)).transpose()?;
        Ok(Self {
            server,
            name,
            state_dir,
            token_file,
            github_token_file,
            max_concurrency,
            labels: given.labels,
            command,
            git_base_url,
            lease_ttl,
            job_timeout,
            nix_binary,
            nix_eval_jobs_binary,
            nix_cores,
            nix_max_jobs,
            cache_url,
            bind_interface,
            bind_address,
            caffeinate_per_job,
            memory_ceiling_mib,
            ci_slot_memory_mib,
            batch,
            gate,
            nix_gc,
            nix_daemon_cgroup,
            nix_daemon_observer,
            owner_active_cmd,
            budget,
            step_cache,
            role,
            pause_file,
        })
    }
}

fn parse_step_cache_config(
    max_mib_raw: Option<&str>,
    idle_ttl_secs_raw: Option<&str>,
) -> Result<crate::step_cache::StepCacheConfig, OptionError> {
    let default = crate::step_cache::StepCacheConfig::default();
    let max_bytes = match max_mib_raw {
        None => default.max_bytes,
        Some(raw) => {
            let mib: u64 = raw.parse().map_err(|_| OptionError::Invalid {
                flag: "--step-cache-max-mib",
                reason: "must be whole MiB in 1..=1048576",
            })?;
            if !(crate::step_cache::STEP_CACHE_MAX_MIB_MIN
                ..=crate::step_cache::STEP_CACHE_MAX_MIB_MAX)
                .contains(&mib)
            {
                return Err(OptionError::Invalid {
                    flag: "--step-cache-max-mib",
                    reason: "must be whole MiB in 1..=1048576",
                });
            }
            mib * 1024 * 1024
        },
    };
    let idle_ttl = match idle_ttl_secs_raw {
        None => default.idle_ttl,
        Some(raw) => seconds(
            "--step-cache-idle-ttl-secs",
            raw,
            std::time::Duration::from_secs(crate::step_cache::STEP_CACHE_IDLE_TTL_SECS_MIN),
            std::time::Duration::from_secs(crate::step_cache::STEP_CACHE_IDLE_TTL_SECS_MAX),
            "must be whole seconds in 60..=31536000",
        )?,
    };
    Ok(crate::step_cache::StepCacheConfig { max_bytes, idle_ttl })
}

fn parse_bind_interface(flag: &'static str, raw: String) -> Result<String, OptionError> {
    let bytes = raw.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= BIND_INTERFACE_LEN_MAX
        && (bytes[0].is_ascii_alphanumeric() || bytes[0] == b'_')
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    if !valid {
        return Err(OptionError::Invalid {
            flag,
            reason: "must be 1..=15 ASCII characters matching [A-Za-z0-9_][A-Za-z0-9._-]*",
        });
    }
    Ok(raw)
}

fn parse_bind_address(flag: &'static str, raw: &str) -> Result<std::net::IpAddr, OptionError> {
    let ip: std::net::IpAddr = raw.parse().map_err(|_| OptionError::Invalid {
        flag,
        reason: "must be a valid local IPv4 or IPv6 address",
    })?;
    if ip.is_unspecified() {
        return Err(OptionError::Invalid {
            flag,
            reason: "must be a concrete local IP address, not 0.0.0.0 or ::",
        });
    }
    Ok(ip)
}

fn parse_pressure(values: &[String]) -> Result<crate::pressure::Thresholds, OptionError> {
    const INVALID: OptionError = OptionError::Invalid {
        flag: "--pressure",
        reason: "must be <signal>=<hold>:<shed>, where the shed limit is the worse one; signals \
                 are memory-available-mib, disk-used-percent, cpu-stall-percent, \
                 memory-stall-percent, io-stall-percent and load-percent",
    };
    let mut thresholds = crate::pressure::Thresholds::default();
    let mut given = std::collections::BTreeSet::new();
    for value in values {
        let (name, limits) = value.split_once('=').ok_or(INVALID)?;
        let (hold, shed) = limits.split_once(':').ok_or(INVALID)?;
        let signal = crate::pressure::Signal::ALL
            .into_iter()
            .find(|signal| signal.flag_name() == name)
            .ok_or(INVALID)?;
        if !given.insert(signal) {
            return Err(OptionError::Repeated("--pressure"));
        }
        let hold: u32 = hold.parse().map_err(|_| INVALID)?;
        let shed: u32 = shed.parse().map_err(|_| INVALID)?;
        let limits = crate::pressure::Limits::try_new(signal, hold, shed).ok_or(INVALID)?;
        thresholds.set(signal, limits);
    }
    Ok(thresholds)
}

fn parse_workstation_config(
    away: Option<BudgetConfig>,
    cores_raw: Option<&str>,
    memory_raw: Option<&str>,
    max_jobs_raw: Option<&str>,
    pressure: &[String],
) -> Result<Option<crate::workstation::Config>, OptionError> {
    let (Some(cores_text), Some(memory_text)) = (cores_raw, memory_raw) else {
        for (flag, given) in [
            ("--present-budget-cores-millicores", cores_raw.is_some()),
            ("--present-budget-memory-mib", memory_raw.is_some()),
            ("--present-budget-max-jobs", max_jobs_raw.is_some()),
        ] {
            if given {
                return Err(OptionError::Invalid {
                    flag,
                    reason: "requires --present-budget-cores-millicores and \
                             --present-budget-memory-mib",
                });
            }
        }
        return Ok(None);
    };
    let away = away.ok_or(OptionError::Invalid {
        flag: "--present-budget-cores-millicores",
        reason: "requires --budget-cores-millicores and --budget-memory-mib, which apply while \
                 the owner is away",
    })?;
    let thresholds = parse_pressure(pressure)?;
    let cores: u32 = cores_text.parse().map_err(|_| OptionError::Invalid {
        flag: "--present-budget-cores-millicores",
        reason: "must be 0 or whole millicores in 1000..=256000",
    })?;
    let memory: u32 = memory_text.parse().map_err(|_| OptionError::Invalid {
        flag: "--present-budget-memory-mib",
        reason: "must be 0 or whole MiB in 256..=16777216",
    })?;
    if (cores == 0) != (memory == 0) {
        return Err(OptionError::Invalid {
            flag: "--present-budget-cores-millicores",
            reason: "must be 0 exactly when --present-budget-memory-mib is 0",
        });
    }
    let present = if cores == 0 {
        if max_jobs_raw.is_some() {
            return Err(OptionError::Invalid {
                flag: "--present-budget-max-jobs",
                reason: "a present budget of zero holds no jobs",
            });
        }
        crate::workstation::PresentBudget::NoJobs
    } else {
        let away_jobs = away.max_jobs.get().to_string();
        let share = parse_budget_config(
            Some(cores_text),
            Some(memory_text),
            Some(max_jobs_raw.unwrap_or(&away_jobs)),
            None,
            false,
        )?
        .unwrap_or_else(|| unreachable!("cores and memory are given"));
        if share.cores_millicores > away.cores_millicores
            || share.memory_mib > away.memory_mib
            || share.max_jobs > away.max_jobs
        {
            return Err(OptionError::Invalid {
                flag: "--present-budget-cores-millicores",
                reason: "the present budget must not be larger than the away budget",
            });
        }
        crate::workstation::PresentBudget::Share(BudgetConfig {
            memory_floor_mib: away.memory_floor_mib,
            ..share
        })
    };
    Ok(Some(crate::workstation::Config { away, present, thresholds }))
}

fn refuse_given(flags: &[(&'static str, bool)], reason: &'static str) -> Result<(), OptionError> {
    match flags.iter().find(|&&(_, given)| given) {
        Some(&(flag, _)) => Err(OptionError::Invalid { flag, reason }),
        None => Ok(()),
    }
}

fn parse_node_config(
    budget: Option<BudgetConfig>,
    limit_cores_raw: Option<&str>,
    limit_memory_raw: Option<&str>,
    pressure: &[String],
) -> Result<crate::node::Config, OptionError> {
    let budget_limit = match (limit_cores_raw, limit_memory_raw) {
        (None, None) => None,
        (Some(_), None) => {
            return Err(OptionError::Invalid {
                flag: BUDGET_LIMIT_CORES,
                reason: "must be set alongside --budget-limit-memory-mib",
            });
        },
        (None, Some(_)) => {
            return Err(OptionError::Invalid {
                flag: BUDGET_LIMIT_MEMORY,
                reason: "must be set alongside --budget-limit-cores-millicores",
            });
        },
        (Some(cores), Some(memory)) => Some(crate::node::BudgetLimit {
            cores_millicores: budget_cores(BUDGET_LIMIT_CORES, cores)?,
            memory_mib: budget_memory(BUDGET_LIMIT_MEMORY, memory)?,
        }),
    };
    if let (Some(limit), Some(budget)) = (budget_limit, budget)
        && !limit.holds(&budget)
    {
        return Err(OptionError::Invalid {
            flag: BUDGET_LIMIT_CORES,
            reason: "--budget-cores-millicores and --budget-memory-mib must not be larger than \
                     the budget limit",
        });
    }
    let disk = crate::pressure::Signal::DiskUsed.flag_name();
    if pressure.iter().any(|value| value.split('=').next() == Some(disk)) {
        return Err(OptionError::Invalid {
            flag: "--pressure",
            reason: "disk-used-percent requires --present-budget-cores-millicores and \
                     --present-budget-memory-mib; without them, use --gate-cmd or \
                     --nix-gc-trigger-disk-percent",
        });
    }
    Ok(crate::node::Config { thresholds: parse_pressure(pressure)?, budget_limit })
}

fn budget_cores(flag: &'static str, raw: &str) -> Result<std::num::NonZeroU32, OptionError> {
    raw.parse::<std::num::NonZeroU32>()
        .ok()
        .filter(|v| (BUDGET_CORES_MILLICORES_MIN..=BUDGET_CORES_MILLICORES_MAX).contains(&v.get()))
        .ok_or(OptionError::Invalid { flag, reason: "must be whole millicores in 1000..=256000" })
}

fn budget_memory(flag: &'static str, raw: &str) -> Result<std::num::NonZeroU32, OptionError> {
    raw.parse::<std::num::NonZeroU32>()
        .ok()
        .filter(|v| (BUDGET_MEMORY_MIB_MIN..=BUDGET_MEMORY_MIB_MAX).contains(&v.get()))
        .ok_or(OptionError::Invalid { flag, reason: "must be whole MiB in 256..=16777216" })
}

fn parse_budget_config(
    cores_raw: Option<&str>,
    memory_raw: Option<&str>,
    max_jobs_raw: Option<&str>,
    floor_raw: Option<&str>,
    is_deploy: bool,
) -> Result<Option<BudgetConfig>, OptionError> {
    if cores_raw.is_none() && memory_raw.is_none() && max_jobs_raw.is_none() && floor_raw.is_none()
    {
        return Ok(None);
    }
    if is_deploy {
        return Err(OptionError::Invalid {
            flag: "--budget-cores-millicores",
            reason: "deploy workers cannot use budget leasing",
        });
    }
    let cores_text = cores_raw.ok_or(OptionError::Invalid {
        flag: "--budget-cores-millicores",
        reason: "must be set alongside --budget-memory-mib",
    })?;
    let memory_text = memory_raw.ok_or(OptionError::Invalid {
        flag: "--budget-memory-mib",
        reason: "must be set alongside --budget-cores-millicores",
    })?;
    let cores_millicores = budget_cores("--budget-cores-millicores", cores_text)?;
    let memory_mib = budget_memory("--budget-memory-mib", memory_text)?;
    let max_jobs = match max_jobs_raw {
        None => std::num::NonZeroU16::new(BUDGET_MAX_JOBS_DEFAULT)
            .unwrap_or_else(|| unreachable!("BUDGET_MAX_JOBS_DEFAULT is positive")),
        Some(raw) => raw
            .parse::<std::num::NonZeroU16>()
            .ok()
            .filter(|v| v.get() <= BUDGET_MAX_JOBS_MAX)
            .ok_or(OptionError::Invalid {
                flag: "--budget-max-jobs",
                reason: "must be in 1..=32",
            })?,
    };
    let memory_floor_mib = match floor_raw {
        None => std::num::NonZeroU32::new(BUDGET_MEMORY_FLOOR_MIB_DEFAULT)
            .unwrap_or_else(|| unreachable!("BUDGET_MEMORY_FLOOR_MIB_DEFAULT is positive")),
        Some(raw) => raw
            .parse::<std::num::NonZeroU32>()
            .ok()
            .filter(|v| {
                (BUDGET_MEMORY_FLOOR_MIB_MIN..=BUDGET_MEMORY_FLOOR_MIB_MAX).contains(&v.get())
            })
            .ok_or(OptionError::Invalid {
                flag: "--budget-memory-floor-mib",
                reason: "must be whole MiB in 256..=16777216",
            })?,
    };
    Ok(Some(BudgetConfig { cores_millicores, memory_mib, max_jobs, memory_floor_mib }))
}

fn parse_gate_config(
    gate_cmd: Option<String>,
    gate_interval_secs: Option<&str>,
    hysteresis_secs: Option<&str>,
) -> Result<Option<crate::gate::GateConfig>, OptionError> {
    let Some(raw_cmd) = gate_cmd else {
        if gate_interval_secs.is_some() {
            return Err(OptionError::Invalid {
                flag: "--gate-interval-secs",
                reason: "requires --gate-cmd",
            });
        }
        if hysteresis_secs.is_some() {
            return Err(OptionError::Invalid {
                flag: "--hysteresis-secs",
                reason: "requires --gate-cmd",
            });
        }
        return Ok(None);
    };
    let command = absolute_path("--gate-cmd", raw_cmd)?;
    let interval = match gate_interval_secs {
        None => crate::gate::GATE_INTERVAL_DEFAULT,
        Some(raw) => seconds(
            "--gate-interval-secs",
            raw,
            crate::gate::GATE_INTERVAL_MIN,
            crate::gate::GATE_INTERVAL_MAX,
            "must be whole seconds in 1..=3600",
        )?,
    };
    let hysteresis = match hysteresis_secs {
        None => crate::gate::GATE_HYSTERESIS_DEFAULT,
        Some(raw) => seconds(
            "--hysteresis-secs",
            raw,
            std::time::Duration::ZERO,
            crate::gate::GATE_HYSTERESIS_MAX,
            "must be whole seconds in 0..=86400",
        )?,
    };
    Ok(Some(crate::gate::GateConfig { command, interval, hysteresis }))
}

fn parse_nix_gc_config(
    trigger_raw: Option<&str>,
    target_raw: Option<&str>,
) -> Result<Option<crate::nix_gc::NixGcConfig>, OptionError> {
    match (trigger_raw, target_raw) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(OptionError::Invalid {
            flag: "--nix-gc-target-disk-percent",
            reason: "requires --nix-gc-trigger-disk-percent",
        }),
        (Some(trigger_str), target_opt) => {
            let trigger: u8 = trigger_str.parse().map_err(|_| OptionError::Invalid {
                flag: "--nix-gc-trigger-disk-percent",
                reason: "must be an integer in 2..=99",
            })?;
            if !(2..=99).contains(&trigger) {
                return Err(OptionError::Invalid {
                    flag: "--nix-gc-trigger-disk-percent",
                    reason: "must be an integer in 2..=99",
                });
            }
            let target: u8 = match target_opt {
                None => trigger.saturating_sub(5).max(1),
                Some(raw) => raw.parse().map_err(|_| OptionError::Invalid {
                    flag: "--nix-gc-target-disk-percent",
                    reason: "must be an integer in 1..<trigger>",
                })?,
            };
            crate::nix_gc::NixGcConfig::try_new(trigger, target).map(Some).ok_or(
                OptionError::Invalid {
                    flag: "--nix-gc-target-disk-percent",
                    reason: "must be an integer in 1..<trigger>",
                },
            )
        },
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "parses the CLI batch flags alongside worker name and state dir"
)]
fn parse_batch_config(
    batch_backend: Option<&str>,
    batch_data_dir: Option<String>,
    batch_namespace: Option<String>,
    batch_node_name: Option<String>,
    batch_pvc_name: Option<String>,
    batch_image_pull_secrets: Vec<String>,
    batch_max_cpu_millicores: Option<&str>,
    batch_max_memory_mib: Option<&str>,
    podman_bin: Option<&str>,
    worker_name: &str,
    state_dir: &std::path::Path,
) -> Result<Option<BatchConfig>, OptionError> {
    let Some(backend_name) = batch_backend else {
        for (flag, present) in [
            ("--batch-data-dir", batch_data_dir.is_some()),
            ("--batch-namespace", batch_namespace.is_some()),
            ("--batch-node-name", batch_node_name.is_some()),
            ("--batch-pvc-name", batch_pvc_name.is_some()),
            ("--batch-image-pull-secret", !batch_image_pull_secrets.is_empty()),
            ("--batch-max-cpu-millicores", batch_max_cpu_millicores.is_some()),
            ("--batch-max-memory-mib", batch_max_memory_mib.is_some()),
            ("--podman-bin", podman_bin.is_some()),
        ] {
            if present {
                return Err(OptionError::Invalid { flag, reason: "requires --batch-backend" });
            }
        }
        return Ok(None);
    };
    let max_cpu_millicores = match batch_max_cpu_millicores {
        None => runner::spec::DEFAULT_MAX_CPU_MILLICORES,
        Some(raw) => raw
            .parse::<std::num::NonZeroU32>()
            .ok()
            .filter(|cpu| {
                (BATCH_MAX_CPU_MILLICORES_MIN..=BATCH_MAX_CPU_MILLICORES_MAX).contains(&cpu.get())
            })
            .ok_or(OptionError::Invalid {
                flag: "--batch-max-cpu-millicores",
                reason: "must be whole millicores in 100..=64000",
            })?,
    };
    let max_memory_mib = match batch_max_memory_mib {
        None => runner::spec::DEFAULT_MAX_MEMORY_MIB,
        Some(raw) => raw
            .parse::<std::num::NonZeroU32>()
            .ok()
            .filter(|mib| {
                (BATCH_MAX_MEMORY_MIB_MIN..=BATCH_MAX_MEMORY_MIB_MAX).contains(&mib.get())
            })
            .ok_or(OptionError::Invalid {
                flag: "--batch-max-memory-mib",
                reason: "must be whole MiB in 64..=1048576",
            })?,
    };
    let data_dir = match batch_data_dir {
        Some(raw) => absolute_path("--batch-data-dir", raw)?,
        None => state_dir.join("batch-data"),
    };
    let backend = match backend_name {
        "k8s" => {
            if podman_bin.is_some() {
                return Err(OptionError::Invalid {
                    flag: "--podman-bin",
                    reason: "is only valid with --batch-backend podman",
                });
            }
            let defaults = runner::K8sRunnerConfig::default();
            let namespace = batch_namespace.unwrap_or(defaults.namespace);
            let node_name = batch_node_name.unwrap_or_else(|| worker_name.to_owned());
            let pvc_name = batch_pvc_name.unwrap_or(defaults.pvc_name);
            if namespace.trim().is_empty() {
                return Err(OptionError::Invalid {
                    flag: "--batch-namespace",
                    reason: "must not be empty",
                });
            }
            if node_name.trim().is_empty() {
                return Err(OptionError::Invalid {
                    flag: "--batch-node-name",
                    reason: "must not be empty",
                });
            }
            if pvc_name.trim().is_empty() {
                return Err(OptionError::Invalid {
                    flag: "--batch-pvc-name",
                    reason: "must not be empty",
                });
            }
            if batch_image_pull_secrets.len() > runner::k8s_manifest::IMAGE_PULL_SECRETS_MAX {
                return Err(OptionError::Invalid {
                    flag: "--batch-image-pull-secret",
                    reason: "at most 8 secrets",
                });
            }
            if batch_image_pull_secrets.iter().any(|secret| secret.trim().is_empty()) {
                return Err(OptionError::Invalid {
                    flag: "--batch-image-pull-secret",
                    reason: "must not be empty",
                });
            }
            crate::batch::BatchBackend::Kubernetes {
                namespace,
                node_name,
                pvc_name,
                image_pull_secrets: batch_image_pull_secrets,
            }
        },
        "podman" => {
            for (flag, present) in [
                ("--batch-namespace", batch_namespace.is_some()),
                ("--batch-node-name", batch_node_name.is_some()),
                ("--batch-pvc-name", batch_pvc_name.is_some()),
                ("--batch-image-pull-secret", !batch_image_pull_secrets.is_empty()),
            ] {
                if present {
                    return Err(OptionError::Invalid {
                        flag,
                        reason: "is only valid with --batch-backend k8s",
                    });
                }
            }
            let binary_raw = podman_bin.unwrap_or("podman");
            if binary_raw.trim().is_empty() || binary_raw.contains('\0') {
                return Err(OptionError::Invalid {
                    flag: "--podman-bin",
                    reason: "must not be empty or contain NUL",
                });
            }
            crate::batch::BatchBackend::Podman { binary: std::path::PathBuf::from(binary_raw) }
        },
        "local" => {
            for (flag, present) in [
                ("--batch-namespace", batch_namespace.is_some()),
                ("--batch-node-name", batch_node_name.is_some()),
                ("--batch-pvc-name", batch_pvc_name.is_some()),
                ("--batch-image-pull-secret", !batch_image_pull_secrets.is_empty()),
                ("--podman-bin", podman_bin.is_some()),
            ] {
                if present {
                    return Err(OptionError::Invalid {
                        flag,
                        reason: "is not valid with --batch-backend local",
                    });
                }
            }
            crate::batch::BatchBackend::Local
        },
        _ => {
            return Err(OptionError::Invalid {
                flag: "--batch-backend",
                reason: "must be k8s, podman, or local",
            });
        },
    };
    Ok(Some(BatchConfig { backend, data_dir, max_cpu_millicores, max_memory_mib }))
}

#[cfg(test)]
mod tests {
    fn parse(
        arguments: &[&str],
    ) -> Result<crate::options::RunOptions, crate::options::OptionError> {
        crate::options::RunOptions::parse(arguments.iter().map(|part| (*part).to_owned()).collect())
    }

    const REQUIRED: [&str; 6] =
        ["--server", "http://garimpo:50051", "--name", "homelab-2", "--state-dir", "/var/lib/w"];

    #[test]
    fn takes_the_required_options_and_defaults_the_rest() {
        let options = parse(&REQUIRED).unwrap();
        assert_eq!(options.server, "http://garimpo:50051");
        assert_eq!(options.name, "homelab-2");
        assert_eq!(options.state_dir, std::path::PathBuf::from("/var/lib/w"));
        assert_eq!(options.token_file, None);
        assert_eq!(options.max_concurrency.get(), 1);
        assert_eq!(options.command, ["nix", "flake", "check", "-L"]);
        assert_eq!(options.git_base_url, "https://github.com");
        assert_eq!(options.lease_ttl, crate::options::LEASE_TTL_DEFAULT);
        assert_eq!(options.job_timeout, crate::options::JOB_TIMEOUT_DEFAULT);
        assert_eq!(options.nix_binary, "nix");
        assert_eq!(options.nix_eval_jobs_binary, "nix-eval-jobs");
        assert_eq!(options.memory_ceiling_mib, crate::nix::HOMELAB_2_NIX_DAEMON_CEILING);
        assert_eq!(options.ci_slot_memory_mib, crate::options::CI_SLOT_MEMORY_DEFAULT);
    }

    #[test]
    fn takes_every_option_the_nixos_module_passes() {
        let mut arguments = REQUIRED.to_vec();
        arguments.extend([
            "--max-concurrency",
            "2",
            "--label",
            "homelab-2",
            "--label",
            "nix",
            "--token-file",
            "/run/credentials/token",
            "--github-token-file",
            "/run/credentials/github",
            "--command",
            "  nix   build -L ",
            "--git-base-url",
            "file:///srv/git",
            "--lease-ttl-secs",
            "15",
            "--job-timeout-secs",
            "60",
            "--nix-binary",
            "/run/current-system/sw/bin/nix",
            "--nix-eval-jobs",
            "/run/current-system/sw/bin/nix-eval-jobs",
            "--memory-ceiling-mib",
            "4096",
            "--ci-slot-memory-mib",
            "1024",
        ]);
        let options = parse(&arguments).unwrap();
        assert_eq!(options.max_concurrency.get(), 2);
        assert_eq!(options.labels, ["homelab-2", "nix"]);
        assert_eq!(options.token_file, Some(std::path::PathBuf::from("/run/credentials/token")));
        assert_eq!(options.command, ["nix", "build", "-L"]);
        assert_eq!(options.git_base_url, "file:///srv/git");
        assert_eq!(options.lease_ttl, std::time::Duration::from_secs(15));
        assert_eq!(options.job_timeout, std::time::Duration::from_mins(1));
        assert_eq!(options.nix_binary, "/run/current-system/sw/bin/nix");
        assert_eq!(options.nix_eval_jobs_binary, "/run/current-system/sw/bin/nix-eval-jobs");
        assert_eq!(options.memory_ceiling_mib.get(), 4096);
        assert_eq!(options.ci_slot_memory_mib.get(), 1024);
    }

    #[test]
    fn refuses_missing_repeated_unknown_and_out_of_range_options() {
        assert_eq!(parse(&[]), Err(crate::options::OptionError::Missing("--server")));
        assert_eq!(
            parse(&["--server"]),
            Err(crate::options::OptionError::MissingValue("--server"))
        );
        assert_eq!(
            parse(&["--unknown-option", "main"]),
            Err(crate::options::OptionError::Unknown("--unknown-option".to_owned()))
        );
        let refused = |extra: &[&str]| {
            let mut arguments = REQUIRED.to_vec();
            arguments.extend(extra);
            parse(&arguments).unwrap_err()
        };
        assert_eq!(refused(&["--name", "again"]), crate::options::OptionError::Repeated("--name"));
        for extra in [
            ["--max-concurrency", "0"],
            ["--max-concurrency", "257"],
            ["--lease-ttl-secs", "2"],
            ["--lease-ttl-secs", "3601"],
            ["--job-timeout-secs", "0"],
            ["--command", "   "],
            ["--git-base-url", "https://github.com/"],
            ["--git-base-url", "ssh://github.com"],
            ["--token-file", "relative/token"],
            ["--label", ""],
            ["--nix-binary", "   "],
            ["--nix-binary", "nix\0bad"],
            ["--nix-eval-jobs", ""],
            ["--nix-eval-jobs", "nix-eval-jobs\0bad"],
            ["--memory-ceiling-mib", "0"],
            ["--memory-ceiling-mib", "511"],
            ["--memory-ceiling-mib", "not-a-number"],
            ["--ci-slot-memory-mib", "0"],
            ["--ci-slot-memory-mib", "63"],
            ["--ci-slot-memory-mib", "1048577"],
            ["--ci-slot-memory-mib", "not-a-number"],
        ] {
            assert!(
                matches!(refused(&extra), crate::options::OptionError::Invalid { .. }),
                "{extra:?}"
            );
        }
        let https = ["--server", "https://garimpo", "--name", "n", "--state-dir", "/s"];
        assert!(matches!(parse(&https), Err(crate::options::OptionError::Invalid { .. })));
        let relative = ["--server", "http://g:1", "--name", "n", "--state-dir", "s"];
        assert!(matches!(parse(&relative), Err(crate::options::OptionError::Invalid { .. })));
    }

    #[test]
    fn parses_batch_backend_options_and_rejects_mismatched_flags() {
        let none = parse(&REQUIRED).unwrap();
        assert_eq!(none.batch, None);

        let mut local_args = REQUIRED.to_vec();
        local_args.extend(["--batch-backend", "local"]);
        let local = parse(&local_args).unwrap();
        assert_eq!(
            local.batch,
            Some(crate::options::BatchConfig {
                backend: crate::batch::BatchBackend::Local,
                data_dir: std::path::PathBuf::from("/var/lib/w/batch-data"),
                max_cpu_millicores: runner::spec::DEFAULT_MAX_CPU_MILLICORES,
                max_memory_mib: runner::spec::DEFAULT_MAX_MEMORY_MIB,
            })
        );

        let mut podman_args = REQUIRED.to_vec();
        podman_args.extend([
            "--batch-backend",
            "podman",
            "--batch-data-dir",
            "/srv/garimpo-data",
            "--batch-max-cpu-millicores",
            "2000",
            "--batch-max-memory-mib",
            "2048",
            "--podman-bin",
            "/run/current-system/sw/bin/podman",
        ]);
        let podman = parse(&podman_args).unwrap();
        assert_eq!(
            podman.batch,
            Some(crate::options::BatchConfig {
                backend: crate::batch::BatchBackend::Podman {
                    binary: std::path::PathBuf::from("/run/current-system/sw/bin/podman"),
                },
                data_dir: std::path::PathBuf::from("/srv/garimpo-data"),
                max_cpu_millicores: std::num::NonZeroU32::new(2_000).unwrap(),
                max_memory_mib: std::num::NonZeroU32::new(2_048).unwrap(),
            })
        );

        let mut k8s_args = REQUIRED.to_vec();
        k8s_args.extend([
            "--batch-backend",
            "k8s",
            "--batch-namespace",
            "fuzz-ns",
            "--batch-node-name",
            "worker-node-1",
            "--batch-pvc-name",
            "fuzz-pvc",
            "--batch-image-pull-secret",
            "ghcr-pull",
            "--batch-image-pull-secret",
            "mirror-pull",
        ]);
        let k8s = parse(&k8s_args).unwrap();
        assert_eq!(
            k8s.batch,
            Some(crate::options::BatchConfig {
                backend: crate::batch::BatchBackend::Kubernetes {
                    namespace: "fuzz-ns".to_owned(),
                    node_name: "worker-node-1".to_owned(),
                    pvc_name: "fuzz-pvc".to_owned(),
                    image_pull_secrets: vec!["ghcr-pull".to_owned(), "mirror-pull".to_owned()],
                },
                data_dir: std::path::PathBuf::from("/var/lib/w/batch-data"),
                max_cpu_millicores: runner::spec::DEFAULT_MAX_CPU_MILLICORES,
                max_memory_mib: runner::spec::DEFAULT_MAX_MEMORY_MIB,
            })
        );

        let refused = |extra: &[&str]| {
            let mut arguments = REQUIRED.to_vec();
            arguments.extend(extra);
            parse(&arguments).unwrap_err()
        };
        for extra in [
            &["--batch-backend", "docker"][..],
            &["--batch-data-dir", "/srv/data"][..],
            &["--batch-namespace", "garimpo"][..],
            &["--batch-max-cpu-millicores", "2000"][..],
            &["--batch-max-memory-mib", "2048"][..],
            &["--podman-bin", "podman"][..],
            &["--batch-backend", "local", "--batch-data-dir", "relative/dir"][..],
            &["--batch-backend", "local", "--batch-max-cpu-millicores", "99"][..],
            &["--batch-backend", "local", "--batch-max-cpu-millicores", "64001"][..],
            &["--batch-backend", "local", "--batch-max-memory-mib", "63"][..],
            &["--batch-backend", "local", "--batch-max-memory-mib", "1048577"][..],
            &["--batch-backend", "local", "--podman-bin", "podman"][..],
            &["--batch-backend", "local", "--batch-namespace", "garimpo"][..],
            &["--batch-backend", "podman", "--batch-namespace", "garimpo"][..],
            &["--batch-backend", "podman", "--podman-bin", "   "][..],
            &["--batch-backend", "k8s", "--podman-bin", "podman"][..],
            &["--batch-backend", "k8s", "--batch-namespace", "   "][..],
            &["--batch-image-pull-secret", "ghcr-pull"][..],
            &["--batch-backend", "local", "--batch-image-pull-secret", "ghcr-pull"][..],
            &["--batch-backend", "podman", "--batch-image-pull-secret", "ghcr-pull"][..],
            &["--batch-backend", "k8s", "--batch-image-pull-secret", " "][..],
        ] {
            assert!(
                matches!(refused(extra), crate::options::OptionError::Invalid { .. }),
                "{extra:?}"
            );
        }
    }

    #[test]
    fn gate_and_nix_gc_flags_parse_and_reject_invalid_combinations() {
        let mut args = REQUIRED.to_vec();
        args.extend([
            "--gate-cmd",
            "/nix/store/abc-gate/bin/gate",
            "--gate-interval-secs",
            "5",
            "--hysteresis-secs",
            "120",
            "--nix-gc-trigger-disk-percent",
            "75",
            "--nix-gc-target-disk-percent",
            "70",
        ]);
        let parsed = parse(&args).unwrap();
        assert_eq!(
            parsed.gate,
            Some(crate::gate::GateConfig {
                command: std::path::PathBuf::from("/nix/store/abc-gate/bin/gate"),
                interval: std::time::Duration::from_secs(5),
                hysteresis: std::time::Duration::from_secs(120),
            })
        );
        assert_eq!(parsed.nix_gc, crate::nix_gc::NixGcConfig::try_new(75, 70));

        let mut default_args = REQUIRED.to_vec();
        default_args.extend([
            "--gate-cmd",
            "/usr/local/bin/gate",
            "--nix-gc-trigger-disk-percent",
            "75",
        ]);
        let defaults = parse(&default_args).unwrap();
        assert_eq!(
            defaults.gate,
            Some(crate::gate::GateConfig {
                command: std::path::PathBuf::from("/usr/local/bin/gate"),
                interval: crate::gate::GATE_INTERVAL_DEFAULT,
                hysteresis: crate::gate::GATE_HYSTERESIS_DEFAULT,
            })
        );
        assert_eq!(defaults.nix_gc, crate::nix_gc::NixGcConfig::try_new(75, 70));

        for invalid in [
            &["--gate-cmd", "relative/gate.sh"][..],
            &["--gate-interval-secs", "10"][..],
            &["--hysteresis-secs", "30"][..],
            &["--gate-cmd", "/bin/true", "--gate-interval-secs", "0"][..],
            &["--gate-cmd", "/bin/true", "--hysteresis-secs", "86401"][..],
            &["--nix-gc-target-disk-percent", "70"][..],
            &["--nix-gc-trigger-disk-percent", "1"][..],
            &["--nix-gc-trigger-disk-percent", "100"][..],
            &["--nix-gc-trigger-disk-percent", "75", "--nix-gc-target-disk-percent", "75"][..],
            &["--nix-gc-trigger-disk-percent", "75", "--nix-gc-target-disk-percent", "80"][..],
            &["--nix-daemon-observer", "relative/observer.sock"][..],
            &["--nix-daemon-observer", "/"][..],
            &["--nix-daemon-observer", "/tmp/.."][..],
        ] {
            let mut arguments = REQUIRED.to_vec();
            arguments.extend(invalid);
            assert!(
                matches!(parse(&arguments), Err(crate::options::OptionError::Invalid { .. })),
                "{invalid:?}"
            );
        }

        let mut obs_args = REQUIRED.to_vec();
        obs_args.extend(["--nix-daemon-observer", "/nix/var/nix/daemon-socket/observer.sock"]);
        let obs_parsed = parse(&obs_args).unwrap();
        assert_eq!(
            obs_parsed.nix_daemon_observer,
            Some(std::path::PathBuf::from("/nix/var/nix/daemon-socket/observer.sock"))
        );

        let mut budget_args = REQUIRED.to_vec();
        budget_args.extend([
            "--budget-cores-millicores",
            "12000",
            "--budget-memory-mib",
            "12288",
            "--budget-max-jobs",
            "8",
            "--budget-memory-floor-mib",
            "2048",
        ]);
        let budget_parsed = parse(&budget_args).unwrap();
        assert_eq!(
            budget_parsed.budget,
            Some(crate::options::BudgetConfig {
                cores_millicores: std::num::NonZeroU32::new(12_000).unwrap(),
                memory_mib: std::num::NonZeroU32::new(12_288).unwrap(),
                max_jobs: std::num::NonZeroU16::new(8).unwrap(),
                memory_floor_mib: std::num::NonZeroU32::new(2_048).unwrap(),
            })
        );

        for invalid_budget in [
            &["--budget-cores-millicores", "12000"][..],
            &["--budget-memory-mib", "12288"][..],
            &["--budget-cores-millicores", "500", "--budget-memory-mib", "12288"][..],
            &["--budget-cores-millicores", "12000", "--budget-memory-mib", "128"][..],
            &[
                "--budget-cores-millicores",
                "12000",
                "--budget-memory-mib",
                "12288",
                "--budget-max-jobs",
                "33",
            ][..],
            &[
                "--label",
                "deploy",
                "--budget-cores-millicores",
                "12000",
                "--budget-memory-mib",
                "12288",
            ][..],
        ] {
            let mut arguments = REQUIRED.to_vec();
            arguments.extend(invalid_budget);
            assert!(
                matches!(parse(&arguments), Err(crate::options::OptionError::Invalid { .. })),
                "{invalid_budget:?}"
            );
        }
    }

    fn server(options: crate::options::RunOptions) -> crate::node::Config {
        match options.role {
            crate::options::Role::Server(config) => config,
            other => panic!("expected a server, got {other:?}"),
        }
    }

    fn workstation(options: crate::options::RunOptions) -> crate::workstation::Config {
        match options.role {
            crate::options::Role::Workstation(config) => config,
            other => panic!("expected a workstation, got {other:?}"),
        }
    }

    #[test]
    fn parses_step_cache_quota_and_idle_ttl_options() {
        let default_parsed = parse(&REQUIRED).unwrap();
        assert_eq!(default_parsed.step_cache, crate::step_cache::StepCacheConfig::default());

        let mut custom = REQUIRED.to_vec();
        custom.extend(["--step-cache-max-mib", "512", "--step-cache-idle-ttl-secs", "3600"]);
        let parsed = parse(&custom).unwrap();
        assert_eq!(parsed.step_cache.max_bytes, 512 * 1024 * 1024);
        assert_eq!(parsed.step_cache.idle_ttl, std::time::Duration::from_secs(3600));

        for invalid in [
            &["--step-cache-max-mib", "0"][..],
            &["--step-cache-max-mib", "1048577"][..],
            &["--step-cache-idle-ttl-secs", "59"][..],
            &["--step-cache-idle-ttl-secs", "31536001"][..],
        ] {
            let mut arguments = REQUIRED.to_vec();
            arguments.extend(invalid);
            assert!(
                matches!(parse(&arguments), Err(crate::options::OptionError::Invalid { .. })),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn a_present_budget_makes_the_worker_a_workstation() {
        let run = |extra: &[&str]| {
            let away = ["--budget-cores-millicores", "24000", "--budget-memory-mib", "40960"];
            parse(&[&REQUIRED[..], &away, extra].concat())
        };
        assert_eq!(server(run(&[]).unwrap()), crate::node::Config::default());

        let zero = ["--present-budget-cores-millicores", "0", "--present-budget-memory-mib", "0"];
        let config = workstation(run(&zero).unwrap());
        assert_eq!(config.present, crate::workstation::PresentBudget::NoJobs);
        assert_eq!(config.away.cores_millicores.get(), 24_000);
        assert_eq!(config.thresholds, crate::pressure::Thresholds::default());

        let share =
            ["--present-budget-cores-millicores", "4000", "--present-budget-memory-mib", "8192"];
        let pressure = ["--pressure", "cpu-stall-percent=30:60"];
        let config = workstation(run(&[&share[..], &pressure].concat()).unwrap());
        let crate::workstation::PresentBudget::Share(present) = config.present else {
            panic!("expected a share, got {:?}", config.present);
        };
        assert_eq!((present.cores_millicores.get(), present.memory_mib.get()), (4_000, 8_192));
        assert_eq!(present.max_jobs, config.away.max_jobs);
        let limits = config.thresholds.get(crate::pressure::Signal::CpuStall);
        assert_eq!((limits.hold(), limits.shed()), (30, 60));

        for refused in [
            &["--present-budget-cores-millicores", "0"][..],
            &["--present-budget-cores-millicores", "0", "--present-budget-memory-mib", "256"],
            &["--present-budget-cores-millicores", "25000", "--present-budget-memory-mib", "256"],
            &["--pressure", "disk-used-percent=70:75"],
            &[&share[..], &LIMIT].concat(),
            &[&share[..], &["--pressure", "cpu-stall-percent=60:30"]].concat(),
            &[&share[..], &["--pressure", "memory-available-mib=1:2"]].concat(),
            &[&share[..], &["--pressure", "noise=1:2"]].concat(),
            &[&share[..], &pressure, &pressure].concat(),
            &[&zero[..], &["--present-budget-max-jobs", "1"]].concat(),
        ] {
            assert!(run(refused).is_err(), "{refused:?}");
        }
        assert!(parse(&[&REQUIRED[..], &zero].concat()).is_err(), "it needs an away budget");
        assert!(run(&["--pause-file", "relative"]).is_err());
    }

    const LIMIT: [&str; 4] =
        ["--budget-limit-cores-millicores", "11000", "--budget-limit-memory-mib", "9391"];

    #[test]
    fn a_server_worker_watches_its_node_and_declares_the_largest_budget_it_can_have() {
        let run = |extra: &[&str]| parse(&[&REQUIRED[..], extra].concat());
        assert_eq!(server(run(&[]).unwrap()), crate::node::Config::default());

        let pressure = ["--pressure", "io-stall-percent=10:30"];
        let node = server(run(&[&LIMIT[..], &pressure].concat()).unwrap());
        let limit = node.budget_limit.unwrap();
        assert_eq!((limit.cores_millicores.get(), limit.memory_mib.get()), (11_000, 9_391));
        let io = node.thresholds.get(crate::pressure::Signal::IoStall);
        assert_eq!((io.hold(), io.shed()), (10, 30));

        let budget = |cores: &'static str, memory: &'static str| {
            [&LIMIT[..], &["--budget-cores-millicores", cores, "--budget-memory-mib", memory]]
                .concat()
        };
        assert!(run(&budget("11000", "9391")).unwrap().budget.is_some());
        for refused in [
            &LIMIT[..2],
            &LIMIT[2..],
            &["--budget-limit-cores-millicores", "999", "--budget-limit-memory-mib", "9391"],
            &["--budget-limit-cores-millicores", "11000", "--budget-limit-memory-mib", "255"],
            &budget("11001", "9391"),
            &budget("11000", "9392"),
            &["--pressure", "disk-used-percent=80:85"],
            &[&["--label", "deploy"][..], &LIMIT].concat(),
            &[&["--label", "deploy"][..], &pressure].concat(),
        ] {
            assert!(run(refused).is_err(), "{refused:?}");
        }
        assert!(run(&["--label", "deploy"]).unwrap().is_deploy_worker());
    }

    #[test]
    fn parses_workstation_nix_limits_cache_url_bind_and_caffeinate_with_env_fallbacks() {
        let parse_env = |extra: &[&str], vars: &[(&str, &str)]| {
            let args: Vec<String> =
                [&REQUIRED[..], extra].concat().into_iter().map(str::to_owned).collect();
            let map: std::collections::BTreeMap<&str, &str> = vars.iter().copied().collect();
            crate::options::RunOptions::parse_with_env(args, move |key| {
                map.get(key).map(|value| (*value).to_owned())
            })
        };

        let defaults = parse_env(&[], &[]).unwrap();
        assert_eq!(defaults.nix_cores, None);
        assert_eq!(defaults.nix_max_jobs, None);
        assert_eq!(defaults.cache_url, None);
        assert_eq!(defaults.bind_interface, None);
        assert_eq!(defaults.bind_address, None);
        assert_eq!(defaults.caffeinate_per_job, None);

        let from_env = parse_env(
            &[],
            &[
                (crate::options::ENV_NIX_CORES, "4"),
                (crate::options::ENV_NIX_MAX_JOBS, "2"),
                (crate::options::ENV_CACHE_URL, "https://cache.tail.ts.net/"),
                (crate::options::ENV_BIND_INTERFACE, "utun4"),
                (crate::options::ENV_BIND_ADDRESS, "100.64.0.10"),
            ],
        )
        .unwrap();
        assert_eq!(from_env.nix_cores, std::num::NonZeroU32::new(4));
        assert_eq!(from_env.nix_max_jobs, std::num::NonZeroU32::new(2));
        assert_eq!(
            from_env.cache_url.as_ref().map(crate::machines::CacheOrigin::as_str),
            Some("https://cache.tail.ts.net")
        );
        assert_eq!(from_env.bind_interface.as_deref(), Some("utun4"));
        assert_eq!(
            from_env.bind_address,
            Some(std::net::IpAddr::V4(std::net::Ipv4Addr::new(100, 64, 0, 10)))
        );

        let cli_overrides = parse_env(
            &[
                "--nix-cores",
                "6",
                "--nix-max-jobs",
                "3",
                "--cache-url",
                "http://[::1]:8083/",
                "--bind-interface",
                "tailscale0",
                "--bind-address",
                "::1",
                "--caffeinate-per-job",
                "/usr/bin/caffeinate",
            ],
            &[
                (crate::options::ENV_NIX_CORES, "2"),
                (crate::options::ENV_NIX_MAX_JOBS, "1"),
                (crate::options::ENV_CACHE_URL, "https://ignored.example"),
                (crate::options::ENV_BIND_INTERFACE, "utun0"),
                (crate::options::ENV_BIND_ADDRESS, "127.0.0.1"),
            ],
        )
        .unwrap();
        assert_eq!(cli_overrides.nix_cores, std::num::NonZeroU32::new(6));
        assert_eq!(cli_overrides.nix_max_jobs, std::num::NonZeroU32::new(3));
        assert_eq!(
            cli_overrides.cache_url.as_ref().map(crate::machines::CacheOrigin::as_str),
            Some("http://[::1]:8083")
        );
        assert_eq!(cli_overrides.bind_interface.as_deref(), Some("tailscale0"));
        assert_eq!(
            cli_overrides.bind_address,
            Some(std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST))
        );
        assert_eq!(
            cli_overrides.caffeinate_per_job,
            Some(std::path::PathBuf::from("/usr/bin/caffeinate"))
        );

        let empty_env = parse_env(
            &[],
            &[
                (crate::options::ENV_NIX_CORES, ""),
                (crate::options::ENV_NIX_MAX_JOBS, ""),
                (crate::options::ENV_CACHE_URL, ""),
            ],
        )
        .unwrap();
        assert_eq!(empty_env.nix_cores, None);
        assert_eq!(empty_env.nix_max_jobs, None);
        assert_eq!(empty_env.cache_url, None);

        for (variable, flag) in [
            (crate::options::ENV_BIND_INTERFACE, "--bind-interface"),
            (crate::options::ENV_BIND_ADDRESS, "--bind-address"),
        ] {
            for unresolved in ["", "\u{fffd}"] {
                let refused = parse_env(&[], &[(variable, unresolved)]).unwrap_err();
                assert!(
                    matches!(refused, crate::options::OptionError::Invalid { flag: at, .. }
                        if at == flag),
                    "{variable}={unresolved:?}: {refused}"
                );
            }
        }

        for invalid in [
            &["--nix-cores", "0"][..],
            &["--nix-cores", "257"][..],
            &["--nix-cores", "four"][..],
            &["--nix-max-jobs", "0"][..],
            &["--nix-max-jobs", "257"][..],
            &["--cache-url", "ftp://cache.example"][..],
            &["--cache-url", "https://user@cache.example"][..],
            &["--cache-url", "https://cache.example/cache/main"][..],
            &["--cache-url", "https://cache.example?foo=1"][..],
            &["--cache-url", "https://cache.example#frag"][..],
            &["--cache-url", "https://:8083"][..],
            &["--cache-url", "https://cache.example:0"][..],
            &["--bind-interface", ""][..],
            &["--bind-interface", "this-interface-name-is-too-long"][..],
            &["--bind-interface", "-bad"][..],
            &["--bind-interface", "utun4/0"][..],
            &["--bind-address", "not-an-ip"][..],
            &["--bind-address", "0.0.0.0"][..],
            &["--bind-address", "::"][..],
            &["--caffeinate-per-job", "caffeinate"][..],
        ] {
            assert!(
                matches!(parse_env(invalid, &[]), Err(crate::options::OptionError::Invalid { .. })),
                "{invalid:?}"
            );
        }

        assert!(matches!(
            parse_env(&[], &[(crate::options::ENV_NIX_CORES, "0")]),
            Err(crate::options::OptionError::Invalid { flag: "--nix-cores", .. })
        ));
        assert!(matches!(
            parse_env(&[], &[(crate::options::ENV_CACHE_URL, "https://cache.example/path")]),
            Err(crate::options::OptionError::Invalid { flag: "--cache-url", .. })
        ));
        assert!(matches!(
            parse_env(&[], &[(crate::options::ENV_BIND_ADDRESS, "0.0.0.0")]),
            Err(crate::options::OptionError::Invalid { flag: "--bind-address", .. })
        ));
    }
}
