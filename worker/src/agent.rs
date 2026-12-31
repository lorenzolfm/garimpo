use std::io::Write as _;
use std::os::unix::fs::DirBuilderExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::fs::PermissionsExt as _;

pub const HEARTBEAT_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
pub const POLL_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
pub const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
pub const RPC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(30);
const NIX_PROBE_FLAG: &str = "--version";
const NIX_EVAL_JOBS_PROBE_FLAG: &str = "--help";
const PODMAN_PROBE_FLAG: &str = "--version";
const NIX_PROBE_LIMITS: ProbeLimits = ProbeLimits {
    timeout: std::time::Duration::from_secs(10),
    attempts_max: std::num::NonZeroU32::MIN,
};
const PODMAN_PROBE_LIMITS: ProbeLimits = ProbeLimits {
    timeout: std::time::Duration::from_secs(30),
    attempts_max: std::num::NonZeroU32::MIN.saturating_add(2),
};
pub const CREDENTIAL_FILE: &str = "credential";
pub const JOBS_DIR: &str = "jobs";
pub const CACHE_DIR: &str = "cache";
pub const GIT_CACHE_DIR: &str = "git";
const TOKEN_BYTES_MAX: usize = 256;
const MIB: u64 = 1024 * 1024;
pub const FLAKE_CACHE_ENTRIES_MAX: usize = 512;
pub const FLAKE_PROBE_CONCURRENCY_MAX: usize = 2;
const FLAKE_PROBE_TASKS_MAX: usize = 8;
pub const NIX_EVAL_LANES: u16 = 1;
pub const NIX_CACHED_BUILD_LANES: u16 = 2;

const _: () = assert!(FLAKE_CACHE_ENTRIES_MAX > 0);
const _: () = assert!(FLAKE_PROBE_CONCURRENCY_MAX > 0);
const _: () = assert!(FLAKE_PROBE_CONCURRENCY_MAX <= FLAKE_PROBE_TASKS_MAX);
const _: () = assert!(NIX_EVAL_LANES > 0);
const _: () = assert!(NIX_CACHED_BUILD_LANES > 0);
const _: () = assert!(!NIX_PROBE_LIMITS.timeout.is_zero());
const _: () = assert!(!PODMAN_PROBE_LIMITS.timeout.is_zero());
const _: () = assert!(PODMAN_PROBE_LIMITS.attempts_max.get() == 3);

pub type Client = crate::proto::worker_service_client::WorkerServiceClient<
    tonic::service::interceptor::InterceptedService<tonic::transport::Channel, Bearer>,
>;

#[derive(Clone)]
pub struct Bearer(tonic::metadata::MetadataValue<tonic::metadata::Ascii>);

impl tonic::service::Interceptor for Bearer {
    fn call(
        &mut self,
        mut request: tonic::Request<()>,
    ) -> Result<tonic::Request<()>, tonic::Status> {
        request.metadata_mut().insert("authorization", self.0.clone());
        Ok(request)
    }
}

#[derive(Debug)]
pub enum Error {
    Detect(crate::DetectError),
    StateDir(std::path::PathBuf, std::io::Error),
    ReadToken(std::path::PathBuf, std::io::Error),
    BadToken(std::path::PathBuf),
    PairedToken,
    NoCredential(std::path::PathBuf),
    WriteCredential(std::path::PathBuf, std::io::Error),
    Endpoint(tonic::transport::Error),
    Pair(tonic::Status),
    Unauthenticated(tonic::Status),
    Hardware(std::io::Error),
    Signal(std::io::Error),
    Batch(crate::batch::BatchError),
    Task(tokio::task::JoinError),
    NotADeploy { job_id: i64, reason: &'static str },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Detect(error) => std::fmt::Display::fmt(error, f),
            Self::StateDir(path, error) => {
                write!(f, "failed to prepare the state dir {}: {error}", path.display())
            },
            Self::ReadToken(path, error) => write!(f, "failed to read {}: {error}", path.display()),
            Self::BadToken(path) => {
                write!(f, "{} must hold one token of 1..=256 printable ASCII bytes", path.display())
            },
            Self::PairedToken => f.write_str(
                "garimpo answered Pair with a bearer token that is not 1..=256 printable ASCII \
                 bytes, so this worker cannot save it; the pairing token is spent, so create a \
                 new one",
            ),
            Self::NoCredential(path) => write!(
                f,
                "no credential at {} and no --token-file to pair with; create a pairing token \
                 in garimpo and pass it with --token-file",
                path.display()
            ),
            Self::WriteCredential(path, error) => {
                write!(f, "failed to save the credential to {}: {error}", path.display())
            },
            Self::Endpoint(error) => write!(f, "invalid --server: {error}"),
            Self::Pair(status) => write!(f, "pairing failed: {}", status.message()),
            Self::Unauthenticated(status) => write!(
                f,
                "garimpo refused this worker's credential ({}); if it was revoked, remove the \
                 credential file and pair again with a new token",
                status.message()
            ),
            Self::Hardware(error) => write!(f, "failed to read the host's memory or disk: {error}"),
            Self::Signal(error) => write!(f, "failed to watch for SIGTERM: {error}"),
            Self::Batch(error) => write!(f, "failed to initialize batch backend: {error}"),
            Self::Task(error) => write!(f, "a worker task failed: {error}"),
            Self::NotADeploy { job_id, reason } => write!(
                f,
                "garimpo leased job {job_id} to this deploy worker, but {reason}; the worker \
                 released it and stopped"
            ),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Default)]
pub struct GitMirrorLocks {
    locks: std::sync::Mutex<
        std::collections::BTreeMap<
            artifacts::layout::Sha256Hex,
            std::sync::Weak<tokio::sync::Mutex<()>>,
        >,
    >,
}

impl GitMirrorLocks {
    #[must_use]
    pub fn for_key(
        &self,
        key: &artifacts::layout::Sha256Hex,
    ) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        let mut guard = self.locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.retain(|_, weak| weak.strong_count() > 0);
        if let Some(existing) = guard.get(key).and_then(std::sync::Weak::upgrade) {
            return existing;
        }
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        guard.insert(key.clone(), std::sync::Arc::downgrade(&lock));
        assert!(guard.contains_key(key), "inserted mirror lock key must be present");
        lock
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FlakeChecksKey {
    pub mirror_key: artifacts::layout::Sha256Hex,
    pub head_sha: String,
}

#[derive(Default)]
struct FlakeChecksCacheState {
    entries: std::collections::BTreeMap<FlakeChecksKey, bool>,
    order: std::collections::VecDeque<FlakeChecksKey>,
    in_flight: std::collections::BTreeMap<FlakeChecksKey, tokio::sync::watch::Sender<Option<bool>>>,
}

#[derive(Clone)]
pub struct FlakeChecksCache {
    capacity: usize,
    state: std::sync::Arc<std::sync::Mutex<FlakeChecksCacheState>>,
}

impl Default for FlakeChecksCache {
    fn default() -> Self {
        Self::with_capacity(FLAKE_CACHE_ENTRIES_MAX)
    }
}

pub enum FlakeProbeClaim {
    Cached(bool),
    InFlight(tokio::sync::watch::Receiver<Option<bool>>),
    StartProbe(FlakeProbeGuard),
}

#[derive(Clone, Copy)]
pub enum FlakeProbeResult {
    Locked(bool),
    Unlocked(bool),
}

impl FlakeProbeResult {
    #[must_use]
    pub const fn value(self) -> bool {
        match self {
            Self::Locked(value) | Self::Unlocked(value) => value,
        }
    }
}

pub struct FlakeProbeGuard {
    cache: FlakeChecksCache,
    key: FlakeChecksKey,
    result: Option<FlakeProbeResult>,
}

impl FlakeProbeGuard {
    pub fn finish(mut self, result: Option<FlakeProbeResult>) {
        self.result = result;
    }
}

impl Drop for FlakeProbeGuard {
    fn drop(&mut self) {
        self.cache.finish_probe(&self.key, self.result);
    }
}

impl FlakeChecksCache {
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        assert!(capacity > 0, "flake checks cache capacity must be positive");
        Self {
            capacity,
            state: std::sync::Arc::new(std::sync::Mutex::new(FlakeChecksCacheState::default())),
        }
    }

    pub fn get(&self, key: &FlakeChecksKey) -> Option<bool> {
        let state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.entries.get(key).copied()
    }

    #[must_use]
    pub fn try_begin_probe(&self, key: &FlakeChecksKey) -> FlakeProbeClaim {
        let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(&value) = state.entries.get(key) {
            return FlakeProbeClaim::Cached(value);
        }
        match state.in_flight.entry(key.clone()) {
            std::collections::btree_map::Entry::Occupied(entry) => {
                return FlakeProbeClaim::InFlight(entry.get().subscribe());
            },
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(tokio::sync::watch::Sender::new(None));
            },
        }
        FlakeProbeClaim::StartProbe(FlakeProbeGuard {
            cache: self.clone(),
            key: key.clone(),
            result: None,
        })
    }

    fn finish_probe(&self, key: &FlakeChecksKey, result: Option<FlakeProbeResult>) {
        let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(sender) = state.in_flight.remove(key) else {
            unreachable!("only an active probe can finish");
        };
        if let Some(FlakeProbeResult::Locked(value)) = result {
            if state.entries.len() == self.capacity {
                let Some(oldest) = state.order.pop_front() else {
                    unreachable!("a full cache has an oldest entry");
                };
                assert!(state.entries.remove(&oldest).is_some());
            }
            state.order.push_back(key.clone());
            assert!(state.entries.insert(key.clone(), value).is_none());
        }
        sender.send_replace(result.map(FlakeProbeResult::value));
        assert_eq!(state.entries.len(), state.order.len());
        assert!(state.entries.len() <= self.capacity);
    }
}

#[derive(Default)]
pub struct FlakeProbeTasks {
    tasks: std::sync::Mutex<tokio::task::JoinSet<()>>,
}

impl FlakeProbeTasks {
    #[must_use]
    pub fn try_spawn<F>(&self, future: F) -> bool
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let mut set = self.tasks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while let Some(joined) = set.try_join_next() {
            Self::check_task(joined);
        }
        if set.len() == FLAKE_PROBE_TASKS_MAX {
            return false;
        }
        set.spawn(future);
        assert!(set.len() <= FLAKE_PROBE_TASKS_MAX);
        true
    }

    fn check_task(joined: Result<(), tokio::task::JoinError>) {
        if let Err(error) = joined {
            tracing::warn!(%error, "a background flake probe task failed");
        }
    }

    pub async fn drain(&self) {
        let mut set = {
            let mut guard = self.tasks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            std::mem::take(&mut *guard)
        };
        while let Some(joined) = set.join_next().await {
            Self::check_task(joined);
        }
    }
}

pub struct BatchRuntime {
    pub runner: crate::batch::BatchRunner,
    pub data_dir: std::path::PathBuf,
    pub schedule: crate::batch::PollSchedule,
    pub budget: runner::ResourceBudget,
    pub corpus_locks: crate::corpus_merge::CorpusLocks,
    pub minimization_policy: artifacts::corpus::MinimizationPolicy,
}

pub struct Context {
    pub client: Client,
    pub options: crate::options::RunOptions,
    pub runtime_env: crate::secrets::WorkerRuntimeEnv,
    pub nix_daemon: Option<crate::nix_daemon::DaemonSocket>,
    pub nix_roots: tokio::sync::Mutex<crate::nix::roots::RootedRuns>,
    pub heartbeat_wake: tokio::sync::Notify,
    pub nix_daemon_health: crate::nix_daemon::DaemonHealth,
    pub batch: Option<BatchRuntime>,
    pub poll_every: std::time::Duration,
    pub host: crate::HostInfo,
    pub jobs_dir: std::path::PathBuf,
    pub git_cache_dir: std::path::PathBuf,
    pub git_mirrors: GitMirrorLocks,
    pub flake_checks: FlakeChecksCache,
    pub flake_probe_permits: tokio::sync::Semaphore,
    pub flake_probes: FlakeProbeTasks,
    pub github_token: Option<Token>,
    pub shutdown: tokio_util::sync::CancellationToken,
    pub draining: std::sync::atomic::AtomicBool,
    pub dedicated_lanes: std::sync::atomic::AtomicBool,
    pub dedicated_lanes_wake: tokio::sync::Notify,
    pub active_jobs: std::sync::atomic::AtomicU32,
    pub slots: std::sync::Arc<crate::slots::SlotPool>,
    pub local_work: crate::local_work::LocalWork,
    pub gate: std::sync::Arc<crate::gate::GateController>,
    pub headroom: crate::headroom::HeadroomSampler,
    pub machine_watch: MachineWatch,
    pub running_jobs: crate::workstation::RunningJobs,
    pub prepares: crate::prepare::Prepares,
    pub nix_gc: crate::nix_gc::NixGc,
    pub has_nix: bool,
}

pub enum MachineWatch {
    Nothing,
    Workstation(crate::workstation::Workstation),
    Node(crate::node::NodeWatch),
}

impl MachineWatch {
    async fn start(
        role: &crate::options::Role,
        headroom: &crate::headroom::HeadroomSampler,
    ) -> Self {
        match role {
            crate::options::Role::Deploy => Self::Nothing,
            crate::options::Role::Workstation(config) => {
                Self::Workstation(crate::workstation::Workstation::new(config.clone()))
            },
            crate::options::Role::Server(config) => {
                let node_watch = crate::node::NodeWatch::start(config, headroom).await;
                node_watch.map_or(Self::Nothing, Self::Node)
            },
        }
    }

    const fn supports_budget_leasing(&self) -> bool {
        match self {
            Self::Nothing => false,
            Self::Workstation(_) | Self::Node(_) => true,
        }
    }

    const fn is_workstation(&self) -> bool {
        matches!(self, Self::Workstation(_))
    }
}

impl Context {
    pub fn request_heartbeat(&self) {
        self.heartbeat_wake.notify_one();
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.active_jobs.load(std::sync::atomic::Ordering::Relaxed) > 0
            || self.prepares.is_running()
    }

    async fn nix_daemon_ready(&self, slot: u16) -> bool {
        let Some(daemon) = self.nix_daemon.as_ref() else {
            return true;
        };
        if self.nix_daemon_health.answered_recently(tokio::time::Instant::now()) {
            return true;
        }
        let probed = tokio::select! {
            biased;
            () = self.shutdown.cancelled() => return false,
            result = daemon.probe() => result,
        };
        match probed {
            Ok(()) => {
                if self.nix_daemon_health.record_available(tokio::time::Instant::now()) {
                    tracing::info!(
                        slot,
                        socket = %daemon.path().display(),
                        "Nix daemon answered again; resuming job leasing"
                    );
                }
                true
            },
            Err(error) => {
                let reason = error.to_string();
                if self.nix_daemon_health.record_unavailable(&reason, tokio::time::Instant::now()) {
                    tracing::warn!(
                        slot,
                        socket = %daemon.path().display(),
                        %reason,
                        "Nix daemon did not answer; not leasing jobs"
                    );
                } else {
                    tracing::debug!(
                        slot,
                        socket = %daemon.path().display(),
                        %reason,
                        "Nix daemon still unavailable; not leasing jobs"
                    );
                }
                false
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct BatchLane {
    max_cpu_millicores: std::num::NonZeroU32,
    max_memory_mib: std::num::NonZeroU32,
}

#[derive(Debug, Clone, Copy)]
struct Probe {
    host: crate::HostInfo,
    nix: bool,
    nix_eval_jobs: bool,
    podman: bool,
    batch_lane: Option<BatchLane>,
}

impl Probe {
    fn target(self) -> crate::proto::WorkerTargetInput {
        let target = match self.host.nix_system() {
            crate::NixSystem::X86_64Linux => {
                crate::proto::worker_target_input::Target::X8664Linux(())
            },
            crate::NixSystem::Aarch64Linux => {
                crate::proto::worker_target_input::Target::Aarch64Linux(())
            },
            crate::NixSystem::I686Linux => crate::proto::worker_target_input::Target::I686Linux(()),
            crate::NixSystem::X86_64Darwin => {
                crate::proto::worker_target_input::Target::X8664Darwin(())
            },
            crate::NixSystem::Aarch64Darwin => {
                crate::proto::worker_target_input::Target::Aarch64Darwin(())
            },
        };
        crate::proto::WorkerTargetInput { target: Some(target) }
    }

    const fn capabilities(self) -> crate::proto::WorkerCapabilities {
        let batch_lane = match self.batch_lane {
            Some(lane) => Some(crate::proto::BatchLaneCapacity {
                max_cpu_millicores: lane.max_cpu_millicores.get(),
                max_memory_mib: lane.max_memory_mib.get(),
            }),
            None => None,
        };
        crate::proto::WorkerCapabilities {
            nix: self.nix,
            nix_eval_jobs: self.nix_eval_jobs,
            podman: self.podman,
            docker: false,
            fuzz: self.batch_lane.is_some(),
            batch_lane,
        }
    }
}

async fn memory_mib() -> Result<u32, std::io::Error> {
    let bytes = if cfg!(target_os = "macos") {
        let output = tokio::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .stdin(std::process::Stdio::null())
            .output()
            .await?;
        if !output.status.success() {
            return Err(std::io::Error::other("sysctl -n hw.memsize failed"));
        }
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u64>()
            .map_err(|error| std::io::Error::other(format!("hw.memsize: {error}")))?
    } else {
        let meminfo = tokio::fs::read_to_string("/proc/meminfo").await?;
        let kib = meminfo
            .lines()
            .find_map(|line| line.strip_prefix("MemTotal:"))
            .and_then(|rest| rest.trim().strip_suffix("kB"))
            .and_then(|kib| kib.trim().parse::<u64>().ok())
            .ok_or_else(|| std::io::Error::other("/proc/meminfo has no MemTotal in kB"))?;
        kib.saturating_mul(1024)
    };
    u32::try_from(bytes / MIB)
        .ok()
        .filter(|mib| *mib > 0)
        .ok_or_else(|| std::io::Error::other("memory size out of range"))
}

pub(crate) fn disk_free_mib(path: &std::path::Path) -> Result<u64, std::io::Error> {
    Ok(crate::nix_gc::DiskUsage::for_path(path)?.available_mib())
}

async fn hardware(
    probe: Probe,
    state_dir: &std::path::Path,
) -> Result<crate::proto::WorkerHardware, Error> {
    assert!(state_dir.is_absolute(), "state_dir must be absolute");
    let dir = state_dir.to_owned();
    let disk_free_mib = tokio::task::spawn_blocking(move || disk_free_mib(&dir))
        .await
        .map_err(Error::Task)?
        .map_err(Error::Hardware)?;
    Ok(crate::proto::WorkerHardware {
        cpu_cores: probe.host.cpu_cores().get(),
        memory_mib: memory_mib().await.map_err(Error::Hardware)?,
        disk_free_mib,
    })
}

#[derive(Debug, Clone, Copy)]
struct ProbeLimits {
    timeout: std::time::Duration,
    attempts_max: std::num::NonZeroU32,
}

async fn has_tool(
    binary: &str,
    probe_flag: &str,
    capability: &str,
    home: &std::path::Path,
    limits: ProbeLimits,
) -> bool {
    let attempts_max = limits.attempts_max.get();
    assert!(home.is_absolute(), "tool probe HOME must be an absolute path: {}", home.display());
    assert!(home.is_dir(), "tool probe HOME must be an existing directory: {}", home.display());
    for attempt in 1..=attempts_max {
        let probed = tokio::time::timeout(
            limits.timeout,
            tokio::process::Command::new(binary)
                .arg(probe_flag)
                .env("HOME", home)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .status(),
        )
        .await;
        match probed {
            Ok(Ok(status)) if status.success() => return true,
            Ok(Ok(status)) => {
                tracing::warn!(
                    %status,
                    binary,
                    probe_flag,
                    capability,
                    "tool probe failed; pairing without capability"
                );
                return false;
            },
            Ok(Err(error)) => {
                tracing::warn!(
                    %error,
                    binary,
                    capability,
                    "tool unavailable; pairing without capability"
                );
                return false;
            },
            Err(_) if attempt < attempts_max => {
                tracing::warn!(
                    binary,
                    probe_flag,
                    capability,
                    attempt,
                    attempts_max,
                    "tool probe hung; trying again"
                );
            },
            Err(_) => {
                tracing::warn!(
                    binary,
                    probe_flag,
                    capability,
                    attempt,
                    attempts_max,
                    "tool probe hung; pairing without capability"
                );
            },
        }
    }
    false
}

fn private_dir(path: &std::path::Path) -> Result<(), Error> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|error| Error::StateDir(path.to_owned(), error))
}

pub fn remove_tree(root: &std::path::Path) -> Result<bool, std::io::Error> {
    match std::fs::remove_dir_all(root) {
        Ok(()) => return Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {},
        Err(error) => return Err(error),
    }
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let metadata = std::fs::symlink_metadata(&dir)?;
        if !metadata.is_dir() {
            continue;
        }
        if metadata.permissions().mode() & 0o700 != 0o700 {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
            }
        }
    }
    std::fs::remove_dir_all(root)?;
    Ok(true)
}

fn prepare_state_dir(state_dir: &std::path::Path) -> Result<std::path::PathBuf, Error> {
    private_dir(state_dir)?;
    let jobs_dir = state_dir.join(JOBS_DIR);
    match remove_tree(&jobs_dir) {
        Ok(true) => {
            tracing::info!(path = %jobs_dir.display(), "removed the scratch dirs a past run left");
        },
        Ok(false) => {},
        Err(error) => return Err(Error::StateDir(jobs_dir, error)),
    }
    private_dir(&jobs_dir)?;
    let cache_dir = state_dir.join(CACHE_DIR);
    private_dir(&cache_dir)?;
    private_dir(&cache_dir.join(GIT_CACHE_DIR))?;
    Ok(jobs_dir)
}

#[must_use]
pub fn parse_token(text: &str) -> Option<&str> {
    let token = text.trim();
    let printable = token.bytes().all(|byte| byte.is_ascii_graphic());
    (!token.is_empty() && token.len() <= TOKEN_BYTES_MAX && printable).then_some(token)
}

pub struct Token(zeroize::Zeroizing<String>);

impl Token {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        parse_token(text).map(|token| Self(zeroize::Zeroizing::new(token.to_owned())))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn read_token(path: &std::path::Path) -> Result<Token, Error> {
    let text = zeroize::Zeroizing::new(
        std::fs::read_to_string(path).map_err(|error| Error::ReadToken(path.to_owned(), error))?,
    );
    Token::parse(&text).ok_or_else(|| Error::BadToken(path.to_owned()))
}

fn write_credential(path: &std::path::Path, token: &Token) -> Result<(), Error> {
    let fail = |error| Error::WriteCredential(path.to_owned(), error);
    let partial = path.with_extension("partial");
    match std::fs::remove_file(&partial) {
        Ok(()) => {},
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(fail(error)),
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&partial)
        .map_err(fail)?;
    file.write_all(token.as_str().as_bytes()).map_err(fail)?;
    file.write_all(b"\n").map_err(fail)?;
    file.sync_all().map_err(fail)?;
    drop(file);
    std::fs::rename(&partial, path).map_err(fail)?;
    let Some(dir) = path.parent() else {
        unreachable!("the credential path is <state-dir>/{CREDENTIAL_FILE}");
    };
    std::fs::File::open(dir).and_then(|dir| dir.sync_all()).map_err(fail)
}

pub(crate) fn bearer(token: &Token) -> Bearer {
    let parsed: Result<tonic::metadata::MetadataValue<tonic::metadata::Ascii>, _> =
        format!("Bearer {}", token.as_str()).parse();
    let Ok(mut value) = parsed else {
        unreachable!("a Token is printable ASCII, which is a valid header value");
    };
    value.set_sensitive(true);
    Bearer(value)
}

fn read_saved_credential(path: &std::path::Path) -> Result<Option<Token>, Error> {
    assert!(path.is_absolute(), "credential path must be absolute");
    assert_eq!(
        path.file_name(),
        Some(std::ffi::OsStr::new(CREDENTIAL_FILE)),
        "credential path must name the credential file",
    );
    match std::fs::metadata(path) {
        Ok(metadata) => {
            if metadata.permissions().mode() & 0o077 != 0 {
                tracing::warn!(path = %path.display(), "others could read the credential");
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                    .map_err(|error| Error::WriteCredential(path.to_owned(), error))?;
            }
            let token = read_token(path)?;
            tracing::info!(path = %path.display(), "using the saved worker credential");
            Ok(Some(token))
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::ReadToken(path.to_owned(), error)),
    }
}

async fn credential(
    options: &crate::options::RunOptions,
    channel: &tonic::transport::Channel,
    probe: Probe,
    supports_budget_leasing: bool,
) -> Result<Bearer, Error> {
    let path = options.state_dir.join(CREDENTIAL_FILE);
    let check_path = path.clone();
    if let Some(token) = tokio::task::spawn_blocking(move || read_saved_credential(&check_path))
        .await
        .map_err(Error::Task)??
    {
        return Ok(bearer(&token));
    }
    let Some(token_file) = options.token_file.clone() else {
        return Err(Error::NoCredential(path));
    };
    let pairing_token = tokio::task::spawn_blocking(move || read_token(&token_file))
        .await
        .map_err(Error::Task)??;
    let mut client = crate::proto::worker_service_client::WorkerServiceClient::new(channel.clone());
    let mut request = tonic::Request::new(crate::proto::PairRequest {
        pairing_token: pairing_token.as_str().to_owned(),
        name: options.name.clone(),
        target: Some(probe.target()),
        hardware: Some(hardware(probe, &options.state_dir).await?),
        capabilities: Some(probe.capabilities()),
        labels: options.labels.clone(),
        max_concurrency: u32::from(options.max_concurrency.get()),
        accepting_work: true,
        budget: options.budget.map(|budget| crate::proto::WorkerBudget {
            cores_millicores: budget.cores_millicores.get(),
            memory_mib: budget.memory_mib.get(),
            max_jobs: Some(u32::from(budget.max_jobs.get())),
            memory_floor_mib: Some(budget.memory_floor_mib.get()),
        }),
        supports_budget_leasing,
    });
    request.set_timeout(RPC_TIMEOUT);
    let paired = client.pair(request).await.map_err(Error::Pair)?.into_inner();
    let answered = zeroize::Zeroizing::new(paired.bearer_token);
    let bearer_token = Token::parse(&answered)
        .filter(|token| token.as_str() == answered.as_str())
        .ok_or(Error::PairedToken)?;
    let worker_id = paired.worker.map(|worker| worker.id);
    let auth = bearer(&bearer_token);
    let save_path = path.clone();
    tokio::task::spawn_blocking(move || write_credential(&save_path, &bearer_token))
        .await
        .map_err(Error::Task)??;
    tracing::info!(?worker_id, path = %path.display(), "paired, and saved the credential");
    Ok(auth)
}

async fn heartbeat_once(context: &Context, probe: Probe) -> Result<bool, tonic::Status> {
    let mut hardware = hardware(probe, &context.options.state_dir)
        .await
        .map_err(|error| tonic::Status::internal(error.to_string()))?;
    let mut capabilities = probe.capabilities();
    let (advertised_eval_capacity, rooted) = {
        let roots = context.nix_roots.lock().await;
        let has_capacity = roots.has_capacity();
        capabilities.nix_eval_jobs &= has_capacity;
        (has_capacity, roots.snapshot())
    };
    let blocked = context.slots.blocked_snapshot();
    let veto = context.gate.current_veto();
    let headroom = match &context.machine_watch {
        MachineWatch::Nothing | MachineWatch::Node(_) => {
            context.headroom.sample(veto.as_ref()).await
        },
        MachineWatch::Workstation(workstation) => {
            let is_present = workstation.presence() == crate::workstation::Presence::Present;
            context.headroom.sample_for_known_owner(veto.as_ref(), is_present).await
        },
    };
    if let Some(cores) = context.headroom.remote_daemon_cores() {
        hardware.cpu_cores = cores.get();
    }
    let (owner_budget, budget_limit) = match &context.machine_watch {
        MachineWatch::Nothing => (None, None),
        MachineWatch::Workstation(workstation) => (Some(workstation.budget_report()), None),
        MachineWatch::Node(node_watch) => {
            (None, node_watch.budget_limit().map(crate::node::BudgetLimit::to_proto))
        },
    };
    let accepting_work =
        !context.draining.load(std::sync::atomic::Ordering::Relaxed) && veto.is_none();
    let mut request = tonic::Request::new(crate::proto::HeartbeatRequest {
        hardware: Some(hardware),
        capabilities: Some(capabilities),
        accepting_work,
        active_jobs: context.active_jobs.load(std::sync::atomic::Ordering::Relaxed),
        blocked_ci_slots: u32::from(blocked.blocked_ci_slots),
        blocked_ci_slots_by: blocked.held_by,
        rooted_run_ids: rooted.keys().copied().collect(),
        gate: veto.as_ref().map(crate::gate::GateVeto::to_proto),
        headroom,
        supports_budget_leasing: context.machine_watch.supports_budget_leasing(),
        owner_budget,
        build: crate::BUILD.map(str::to_owned),
        budget_limit,
        nix_daemon_memory: context.headroom.nix_daemon_memory(),
    });
    request.set_timeout(RPC_TIMEOUT);
    let response = context.client.clone().heartbeat(request).await?.into_inner();
    if let MachineWatch::Node(node_watch) = &context.machine_watch {
        let worker = response.worker.as_ref().filter(|worker| worker.budget_leasing);
        let budget = worker.and_then(|worker| worker.budget.as_ref());
        if node_watch.follow(budget, &context.gate) {
            check_machine(context).await;
            context.request_heartbeat();
        }
    }
    if !context.options.is_deploy_worker()
        && let Some(raw_limit) = response.build_concurrency_limit
    {
        let limit = u16::try_from(raw_limit).unwrap_or(u16::MAX);
        if let Some(applied) = context.slots.set_ci_concurrency_limit(limit) {
            tracing::info!(
                build_concurrency_limit = applied,
                "updated build concurrency limit from server heartbeat"
            );
        }
    }
    let had_dedicated_lanes = context
        .dedicated_lanes
        .swap(response.dedicated_lanes, std::sync::atomic::Ordering::Relaxed);
    if response.dedicated_lanes && !had_dedicated_lanes {
        context.dedicated_lanes_wake.notify_waiters();
    }
    let capacity_restored = {
        let mut roots = context.nix_roots.lock().await;
        roots.release(&rooted, &response.release_rooted_run_ids);
        !advertised_eval_capacity && roots.has_capacity()
    };
    if capacity_restored {
        context.request_heartbeat();
    }
    Ok(response.drain_requested)
}

async fn heartbeats(context: std::sync::Arc<Context>, probe: Probe) -> Result<(), Error> {
    loop {
        tokio::select! {
            () = context.shutdown.cancelled() => return Ok(()),
            () = tokio::time::sleep(HEARTBEAT_EVERY) => {},
            () = context.slots.wait_heartbeat_requested() => {},
            () = context.heartbeat_wake.notified() => {},
        }
        match heartbeat_once(&context, probe).await {
            Ok(drain_requested) => {
                let was =
                    context.draining.swap(drain_requested, std::sync::atomic::Ordering::Relaxed);
                if drain_requested && !was {
                    tracing::info!("garimpo asked this worker to drain; it takes no new jobs");
                } else if was && !drain_requested {
                    tracing::info!("garimpo ended this worker's drain; it takes jobs again");
                }
            },
            Err(status) if status.code() == tonic::Code::Unauthenticated => {
                context.shutdown.cancel();
                return Err(Error::Unauthenticated(status));
            },
            Err(status) => tracing::warn!(%status, "a heartbeat failed; trying again"),
        }
    }
}

async fn lease_in_lane(
    context: &Context,
    lane: Option<crate::proto::lease_lane_input::Lane>,
) -> Result<crate::proto::LeaseJobResponse, tonic::Status> {
    let ttl = context.options.lease_ttl;
    let mut request = tonic::Request::new(crate::proto::LeaseJobRequest {
        lease_ttl: Some(prost_types::Duration {
            seconds: i64::try_from(ttl.as_secs()).unwrap_or(i64::MAX),
            nanos: 0,
        }),
        lane: lane.map(|lane| crate::proto::LeaseLaneInput { lane: Some(lane) }),
    });
    request.set_timeout(RPC_TIMEOUT);
    Ok(context.client.clone().lease_job(request).await?.into_inner())
}

fn start_prepare(context: &std::sync::Arc<Context>, waiting: &[i64]) {
    let Some(preparation) = context.prepares.choose(waiting) else {
        return;
    };
    let context = std::sync::Arc::clone(context);
    tokio::spawn(async move {
        let preparing = std::sync::Arc::clone(&context);
        let prepared =
            tokio::spawn(async move { crate::job::prepare(&preparing, preparation).await });
        if let Err(error) = prepared.await {
            tracing::error!(%error, "a prepare command panicked; stopping the worker");
            context.shutdown.cancel();
        }
        context.local_work.reap_if_idle();
    });
}

async fn wait_dedicated_lanes(context: &Context) -> bool {
    loop {
        if context.shutdown.is_cancelled() {
            return false;
        }
        let notified = context.dedicated_lanes_wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if context.dedicated_lanes.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        tokio::select! {
            biased;
            () = context.shutdown.cancelled() => return false,
            () = notified => {},
        }
    }
}

async fn pause(context: &Context, duration: std::time::Duration) {
    tokio::select! {
        () = context.shutdown.cancelled() => {},
        () = tokio::time::sleep(duration) => {},
    }
}

async fn gate_monitor(context: std::sync::Arc<Context>) {
    let Some(interval) = context.gate.interval() else {
        return;
    };
    loop {
        tokio::select! {
            biased;
            () = context.shutdown.cancelled() => return,
            () = tokio::time::sleep(interval) => {},
        }
        let changed = context.gate.poll_once(context.is_busy()).await;
        if changed {
            context.request_heartbeat();
        }
        if collect_garbage_when_idle(&context).await && context.gate.poll_once(false).await {
            context.request_heartbeat();
        }
    }
}

async fn check_machine(context: &Context) -> bool {
    let pause_changed = context
        .options
        .pause_file
        .as_deref()
        .is_some_and(|path| crate::workstation::check_pause(path, &context.gate));
    let watch_changed = match &context.machine_watch {
        MachineWatch::Nothing => false,
        MachineWatch::Workstation(workstation) => {
            workstation
                .check(
                    &context.headroom,
                    &context.options.state_dir,
                    &context.gate,
                    &context.running_jobs,
                )
                .await
        },
        MachineWatch::Node(node_watch) => {
            node_watch.check(&context.headroom, &context.gate, &context.running_jobs).await
        },
    };
    pause_changed || watch_changed
}

async fn machine_monitor(context: std::sync::Arc<Context>) {
    tokio::join!(watch_machine(&context), collect_garbage_for_workstation(&context));
}

async fn watch_machine(context: &Context) {
    loop {
        tokio::select! {
            biased;
            () = context.shutdown.cancelled() => return,
            () = tokio::time::sleep(crate::pressure::CHECK_EVERY) => {},
        }
        if check_machine(context).await {
            context.request_heartbeat();
        }
    }
}

async fn collect_garbage_for_workstation(context: &Context) {
    if !context.machine_watch.is_workstation() {
        return;
    }
    loop {
        tokio::select! {
            biased;
            () = context.shutdown.cancelled() => return,
            () = tokio::time::sleep(crate::pressure::CHECK_EVERY) => {},
        }
        collect_garbage_when_idle(context).await;
    }
}

async fn collect_garbage_when_idle(context: &Context) -> bool {
    let waits_for_disk = context
        .gate
        .current_veto()
        .is_some_and(|veto| veto.kind == crate::proto::WorkerGateKind::Disk);
    if !context.has_nix || context.is_busy() || !waits_for_disk {
        return false;
    }
    context
        .nix_gc
        .maybe_collect(
            &context.options.state_dir,
            &context.runtime_env,
            "nix-store",
            &context.shutdown,
        )
        .await
}

async fn slot(context: std::sync::Arc<Context>, slot: u16) -> Result<(), Error> {
    while !context.shutdown.is_cancelled() {
        if context.draining.load(std::sync::atomic::Ordering::Relaxed) {
            context.prepares.stop(crate::prepare::StopReason::Draining);
            pause(&context, context.poll_every).await;
            continue;
        }
        if context.gate.is_vetoed() {
            context
                .gate
                .wait_until_available_or_shutdown(&context.shutdown, context.poll_every)
                .await;
            continue;
        }
        if !context.nix_daemon_ready(slot).await {
            pause(&context, context.poll_every).await;
            continue;
        }
        let Some(mut permit) = context.slots.wait_for_lease_permit(&context.shutdown).await else {
            break;
        };
        let turn = if context.prepares.is_running() {
            context.local_work.postpone()
        } else {
            tokio::select! {
                biased;
                () = context.shutdown.cancelled() => break,
                turn = context.local_work.share() => turn,
            }
        };
        if context.draining.load(std::sync::atomic::Ordering::Relaxed)
            || !context.gate.check_before_lease(&context.heartbeat_wake).await
        {
            drop(turn);
            drop(permit);
            pause(&context, context.poll_every).await;
            continue;
        }
        let lane = context
            .dedicated_lanes
            .load(std::sync::atomic::Ordering::Relaxed)
            .then_some(crate::proto::lease_lane_input::Lane::Build(()));
        match lease_in_lane(&context, lane).await {
            Ok(crate::proto::LeaseJobResponse { assignment: Some(mut assignment), .. }) => {
                if context.options.is_deploy_worker() {
                    if let Some(reason) = crate::job::deploy_refusal(&assignment) {
                        context.shutdown.cancel();
                        let job_id = assignment.job.as_ref().map_or(0, |job| job.id);
                        crate::job::refuse(&context, &assignment).await;
                        return Err(Error::NotADeploy { job_id, reason });
                    }
                    crate::job::forget_caches(&mut assignment);
                }
                if let Some((weight, held_by)) = crate::job::batch_slot_hold_for_assignment(
                    &assignment,
                    context.options.ci_slot_memory_mib,
                    context.options.max_concurrency,
                ) {
                    let weight = if context.machine_watch.is_workstation() { 0 } else { weight };
                    permit.into_batch(weight, &held_by);
                } else {
                    permit.into_ci();
                }
                let job_kind = assignment.job.as_ref().map(crate::proto::Job::kind);
                context.active_jobs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let outcome = crate::job::run(
                    &context,
                    assignment,
                    turn,
                    crate::job::BuildSlotMode::BuildSlot,
                )
                .await;
                context.local_work.reap_if_idle();
                context.active_jobs.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                drop(permit);
                if context.has_nix {
                    context
                        .nix_gc
                        .maybe_collect(
                            &context.options.state_dir,
                            &context.runtime_env,
                            "nix-store",
                            &context.shutdown,
                        )
                        .await;
                }
                if job_kind == Some(crate::proto::JobKind::NixBuild)
                    && !context.nix_roots.lock().await.is_empty()
                {
                    context.request_heartbeat();
                }
                if outcome == crate::job::RunOutcome::RequeuedNoNixRoots {
                    pause(&context, context.poll_every).await;
                }
            },
            Ok(crate::proto::LeaseJobResponse { assignment: None, prepares }) => {
                drop(turn);
                drop(permit);
                if context.options.is_deploy_worker()
                    && let Some(waiting) = prepares
                {
                    start_prepare(&context, &waiting.job_ids);
                }
                pause(&context, context.poll_every).await;
            },
            Err(status) => {
                drop(turn);
                drop(permit);
                tracing::warn!(slot, %status, "leasing a job failed; trying again");
                pause(&context, RETRY_AFTER).await;
            },
        }
    }
    Ok(())
}

async fn eval_lane(context: std::sync::Arc<Context>, lane_slot: u16) -> Result<(), Error> {
    while !context.shutdown.is_cancelled() {
        if !wait_dedicated_lanes(&context).await {
            break;
        }
        if context.draining.load(std::sync::atomic::Ordering::Relaxed) {
            pause(&context, context.poll_every).await;
            continue;
        }
        if context.gate.is_vetoed() {
            context
                .gate
                .wait_until_available_or_shutdown(&context.shutdown, context.poll_every)
                .await;
            continue;
        }
        if !context.nix_daemon_ready(lane_slot).await {
            pause(&context, context.poll_every).await;
            continue;
        }
        if !context.nix_roots.lock().await.has_capacity() {
            pause(&context, context.poll_every).await;
            continue;
        }
        let turn = tokio::select! {
            biased;
            () = context.shutdown.cancelled() => break,
            turn = context.local_work.share() => turn,
        };
        if context.draining.load(std::sync::atomic::Ordering::Relaxed)
            || !context.dedicated_lanes.load(std::sync::atomic::Ordering::Relaxed)
            || !context.gate.check_before_lease(&context.heartbeat_wake).await
        {
            drop(turn);
            pause(&context, context.poll_every).await;
            continue;
        }
        match lease_in_lane(&context, Some(crate::proto::lease_lane_input::Lane::NixEval(()))).await
        {
            Ok(crate::proto::LeaseJobResponse { assignment: Some(assignment), .. }) => {
                let job_kind = assignment.job.as_ref().map(crate::proto::Job::kind);
                if job_kind != Some(crate::proto::JobKind::NixEval) {
                    tracing::error!(
                        lane_slot,
                        ?job_kind,
                        "garimpo leased a non-eval job to the nix_eval lane; releasing lease"
                    );
                    drop(turn);
                    crate::job::refuse(&context, &assignment).await;
                    pause(&context, context.poll_every).await;
                    continue;
                }
                context.active_jobs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let outcome = crate::job::run(
                    &context,
                    assignment,
                    turn,
                    crate::job::BuildSlotMode::BuildSlot,
                )
                .await;
                context.local_work.reap_if_idle();
                context.active_jobs.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                if outcome == crate::job::RunOutcome::RequeuedNoNixRoots {
                    pause(&context, context.poll_every).await;
                }
            },
            Ok(crate::proto::LeaseJobResponse { assignment: None, .. }) => {
                drop(turn);
                pause(&context, context.poll_every).await;
            },
            Err(status) => {
                drop(turn);
                tracing::warn!(lane_slot, %status, "leasing a nix_eval job failed; trying again");
                pause(&context, RETRY_AFTER).await;
            },
        }
    }
    Ok(())
}

async fn cached_build_lane(context: std::sync::Arc<Context>, lane_slot: u16) -> Result<(), Error> {
    while !context.shutdown.is_cancelled() {
        if !wait_dedicated_lanes(&context).await {
            break;
        }
        if context.draining.load(std::sync::atomic::Ordering::Relaxed) {
            pause(&context, context.poll_every).await;
            continue;
        }
        if context.gate.is_vetoed() {
            context
                .gate
                .wait_until_available_or_shutdown(&context.shutdown, context.poll_every)
                .await;
            continue;
        }
        if !context.nix_daemon_ready(lane_slot).await {
            pause(&context, context.poll_every).await;
            continue;
        }
        let turn = tokio::select! {
            biased;
            () = context.shutdown.cancelled() => break,
            turn = context.local_work.share() => turn,
        };
        if context.draining.load(std::sync::atomic::Ordering::Relaxed)
            || !context.dedicated_lanes.load(std::sync::atomic::Ordering::Relaxed)
            || !context.gate.check_before_lease(&context.heartbeat_wake).await
        {
            drop(turn);
            pause(&context, context.poll_every).await;
            continue;
        }
        match lease_in_lane(&context, Some(crate::proto::lease_lane_input::Lane::CachedBuild(())))
            .await
        {
            Ok(crate::proto::LeaseJobResponse { assignment: Some(assignment), .. }) => {
                let job_kind = assignment.job.as_ref().map(crate::proto::Job::kind);
                if job_kind != Some(crate::proto::JobKind::NixBuild) {
                    tracing::error!(
                        lane_slot,
                        ?job_kind,
                        "garimpo leased a non-build job to the cached_build lane; releasing lease"
                    );
                    drop(turn);
                    crate::job::refuse(&context, &assignment).await;
                    pause(&context, context.poll_every).await;
                    continue;
                }
                context.active_jobs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let outcome = crate::job::run(
                    &context,
                    assignment,
                    turn,
                    crate::job::BuildSlotMode::CachedOnly,
                )
                .await;
                context.local_work.reap_if_idle();
                context.active_jobs.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                if context.has_nix && outcome == crate::job::RunOutcome::Finished {
                    context
                        .nix_gc
                        .maybe_collect(
                            &context.options.state_dir,
                            &context.runtime_env,
                            "nix-store",
                            &context.shutdown,
                        )
                        .await;
                }
                if outcome == crate::job::RunOutcome::Finished
                    && !context.nix_roots.lock().await.is_empty()
                {
                    context.request_heartbeat();
                }
                if outcome == crate::job::RunOutcome::RequeuedNeedsBuildSlot {
                    tracing::debug!(
                        lane_slot,
                        "demoted cached_build lease back to regular build slot queue"
                    );
                }
            },
            Ok(crate::proto::LeaseJobResponse { assignment: None, .. }) => {
                drop(turn);
                pause(&context, context.poll_every).await;
            },
            Err(status) => {
                drop(turn);
                tracing::warn!(
                    lane_slot,
                    %status,
                    "leasing a cached nix_build job failed; trying again"
                );
                pause(&context, RETRY_AFTER).await;
            },
        }
    }
    Ok(())
}

fn signals(shutdown: tokio_util::sync::CancellationToken) -> Result<(), Error> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(Error::Signal)?;
    let mut interrupt = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
        .map_err(Error::Signal)?;
    tokio::spawn(async move {
        let name = tokio::select! {
            _ = terminate.recv() => "SIGTERM",
            _ = interrupt.recv() => "SIGINT",
            () = shutdown.cancelled() => return,
        };
        tracing::info!(
            signal = name,
            "stopping: taking no new jobs and releasing interrupted jobs back to the queue"
        );
        shutdown.cancel();
    });
    Ok(())
}

pub async fn serve(options: crate::options::RunOptions) -> Result<(), Error> {
    let shutdown = tokio_util::sync::CancellationToken::new();
    signals(shutdown.clone())?;
    let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
    serve_with_runtime(options, runtime_env, POLL_EVERY, shutdown).await
}

pub async fn serve_with_runtime(
    options: crate::options::RunOptions,
    runtime_env: crate::secrets::WorkerRuntimeEnv,
    poll_every: std::time::Duration,
    shutdown: tokio_util::sync::CancellationToken,
) -> Result<(), Error> {
    assert!(!poll_every.is_zero(), "worker poll_every must be positive");
    let has_deploy_label = options.labels.iter().any(|label| label == crate::options::DEPLOY_LABEL);
    assert_eq!(options.is_deploy_worker(), has_deploy_label, "the deploy label sets the role");
    let local_work = crate::local_work::LocalWork::contain();
    let host = crate::HostInfo::detect().map_err(Error::Detect)?;
    let state_dir = options.state_dir.clone();
    let jobs_dir = tokio::task::spawn_blocking(move || prepare_state_dir(&state_dir))
        .await
        .map_err(Error::Task)??;
    let nix = has_tool(&options.nix_binary, NIX_PROBE_FLAG, "nix", &jobs_dir, NIX_PROBE_LIMITS)
        .await
        && has_tool("nix-store", NIX_PROBE_FLAG, "nix", &jobs_dir, NIX_PROBE_LIMITS).await;
    let nix_eval_jobs = nix
        && has_tool(
            &options.nix_eval_jobs_binary,
            NIX_EVAL_JOBS_PROBE_FLAG,
            "nix_eval_jobs",
            &jobs_dir,
            NIX_PROBE_LIMITS,
        )
        .await;
    let batch = if let Some(batch_cfg) = &options.batch {
        let data_dir = batch_cfg.data_dir.clone();
        tokio::task::spawn_blocking(move || private_dir(&data_dir))
            .await
            .map_err(Error::Task)??;
        let podman_available = match &batch_cfg.backend {
            crate::batch::BatchBackend::Podman { binary } => {
                let binary_str = binary.to_string_lossy();
                tokio::select! {
                    () = shutdown.cancelled() => return Ok(()),
                    available = has_tool(
                        &binary_str,
                        PODMAN_PROBE_FLAG,
                        "podman",
                        &jobs_dir,
                        PODMAN_PROBE_LIMITS,
                    ) => available,
                }
            },
            crate::batch::BatchBackend::Kubernetes { .. } | crate::batch::BatchBackend::Local => {
                true
            },
        };
        if podman_available {
            let local_jobs_dir = jobs_dir.join("local-batch");
            let runner = crate::batch::BatchRunner::from_backend(batch_cfg, &local_jobs_dir)
                .map_err(Error::Batch)?;
            let schedule = crate::batch::PollSchedule::for_backend(&batch_cfg.backend);
            let budget = runner::ResourceBudget {
                max_cpu_millicores: batch_cfg.max_cpu_millicores,
                max_memory_mib: batch_cfg.max_memory_mib,
                ..runner::ResourceBudget::default()
            };
            let recover_dir = batch_cfg.data_dir.clone();
            match tokio::task::spawn_blocking(move || {
                crate::corpus_merge::recover_all_corpora(&recover_dir)
            })
            .await
            {
                Ok(Ok(recovered)) if recovered.any_action() => {
                    tracing::info!(
                        restored_from_backup = recovered.restored_from_backup,
                        removed_staging_dirs = recovered.removed_staging_dirs,
                        removed_control_files = recovered.removed_control_files,
                        removed_backup_dirs = recovered.removed_backup_dirs,
                        removed_temp_files = recovered.removed_temp_files,
                        "recovered corpus directories on worker startup",
                    );
                },
                Ok(Ok(_)) => {},
                Ok(Err(error)) => {
                    tracing::warn!(%error, "startup corpus recovery encountered an error");
                },
                Err(error) => {
                    tracing::warn!(%error, "startup corpus recovery task failed");
                },
            }
            let lane = BatchLane {
                max_cpu_millicores: batch_cfg.max_cpu_millicores,
                max_memory_mib: batch_cfg.max_memory_mib,
            };
            Some((
                BatchRuntime {
                    runner,
                    data_dir: batch_cfg.data_dir.clone(),
                    schedule,
                    budget,
                    corpus_locks: crate::corpus_merge::CorpusLocks::default(),
                    minimization_policy: artifacts::corpus::MinimizationPolicy::default(),
                },
                lane,
            ))
        } else {
            None
        }
    } else {
        None
    };
    let (batch, batch_lane) = match batch {
        Some((runtime, lane)) => (Some(runtime), Some(lane)),
        None => (None, None),
    };
    let podman =
        batch.as_ref().is_some_and(|rt| matches!(rt.runner, crate::batch::BatchRunner::Podman(_)));
    let probe = Probe { host, nix, nix_eval_jobs, podman, batch_lane };
    let nix_daemon =
        crate::nix_daemon::DaemonSocket::for_worker(probe.nix, runtime_env.nix_remote.as_deref());
    let channel = build_channel(
        options.server.clone(),
        options.bind_interface.clone(),
        options.bind_address,
    )?;
    let headroom = crate::headroom::HeadroomSampler::new(
        host.cpu_cores().get(),
        probe.nix,
        options.nix_daemon_cgroup.clone(),
        options.owner_active_cmd.clone(),
    )
    .with_nix_daemon_observer(options.nix_daemon_observer.clone());
    let machine_watch = MachineWatch::start(&options.role, &headroom).await;
    let supports_budget_leasing = machine_watch.supports_budget_leasing();
    let bearer = credential(&options, &channel, probe, supports_budget_leasing).await?;
    let github_token = match options.github_token_file.clone() {
        Some(path) => Some(
            tokio::task::spawn_blocking(move || read_token(&path)).await.map_err(Error::Task)??,
        ),
        None => None,
    };
    let git_cache_dir = options.state_dir.join(CACHE_DIR).join(GIT_CACHE_DIR);
    let max_poller_slots = if options.is_deploy_worker() {
        options.max_concurrency
    } else {
        std::num::NonZeroU16::new(
            options.max_concurrency.get().max(crate::options::BUDGET_MAX_JOBS_MAX),
        )
        .unwrap_or_else(|| unreachable!("BUDGET_MAX_JOBS_MAX is positive"))
    };
    let slots_pool = crate::slots::SlotPool::with_poller_cap(
        options.max_concurrency,
        max_poller_slots,
        batch_lane.is_some(),
    );
    let gate = std::sync::Arc::new(crate::gate::GateController::new(options.gate.clone()));
    let nix_gc = crate::nix_gc::NixGc::new(options.nix_gc);
    gate.check_initial().await;
    let context = std::sync::Arc::new(Context {
        client: crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
            channel, bearer,
        ),
        runtime_env,
        nix_daemon,
        nix_roots: tokio::sync::Mutex::default(),
        heartbeat_wake: tokio::sync::Notify::new(),
        nix_daemon_health: crate::nix_daemon::DaemonHealth::default(),
        batch,
        poll_every,
        host,
        jobs_dir,
        git_cache_dir,
        git_mirrors: GitMirrorLocks::default(),
        flake_checks: FlakeChecksCache::default(),
        flake_probe_permits: tokio::sync::Semaphore::new(FLAKE_PROBE_CONCURRENCY_MAX),
        flake_probes: FlakeProbeTasks::default(),
        github_token,
        draining: std::sync::atomic::AtomicBool::new(false),
        dedicated_lanes: std::sync::atomic::AtomicBool::new(false),
        dedicated_lanes_wake: tokio::sync::Notify::new(),
        shutdown,
        active_jobs: std::sync::atomic::AtomicU32::new(0),
        slots: slots_pool,
        local_work,
        gate,
        headroom,
        machine_watch,
        running_jobs: crate::workstation::RunningJobs::default(),
        prepares: crate::prepare::Prepares::default(),
        nix_gc,
        has_nix: probe.nix,
        options,
    });
    check_machine(&context).await;
    loop {
        match heartbeat_once(&context, probe).await {
            Ok(drain_requested) => {
                context.draining.store(drain_requested, std::sync::atomic::Ordering::Relaxed);
                break;
            },
            Err(status) if status.code() == tonic::Code::Unauthenticated => {
                return Err(Error::Unauthenticated(status));
            },
            Err(status) => {
                tracing::warn!(%status, "the first heartbeat failed; trying again");
                tokio::select! {
                    () = context.shutdown.cancelled() => return Ok(()),
                    () = tokio::time::sleep(RETRY_AFTER) => {},
                }
            },
        }
    }
    let total_slots = if context.batch.is_some() {
        context.options.max_concurrency.get().saturating_add(1)
    } else {
        context.options.max_concurrency.get()
    };
    let poller_slots = if context.batch.is_some() {
        max_poller_slots.get().saturating_add(1)
    } else {
        max_poller_slots.get()
    };
    let eval_lanes =
        if probe.nix_eval_jobs && !context.options.is_deploy_worker() { NIX_EVAL_LANES } else { 0 };
    let cached_lanes =
        if probe.nix && !context.options.is_deploy_worker() { NIX_CACHED_BUILD_LANES } else { 0 };
    tracing::info!(
        name = context.options.name,
        server = context.options.server,
        slots = total_slots,
        ci_slots = context.options.max_concurrency.get(),
        budget_slots_cap = max_poller_slots.get(),
        eval_lanes,
        cached_build_lanes = cached_lanes,
        dedicated_lanes = context.dedicated_lanes.load(std::sync::atomic::Ordering::Relaxed),
        ci_slot_memory_mib = context.options.ci_slot_memory_mib.get(),
        command = context.options.command.join(" "),
        nix = probe.nix,
        nix_eval_jobs = probe.nix_eval_jobs,
        podman = probe.podman,
        fuzz = probe.batch_lane.is_some(),
        nix_daemon_socket = ?context.nix_daemon.as_ref().map(crate::nix_daemon::DaemonSocket::path),
        "garimpo-worker is online and leasing jobs"
    );
    let mut slots = tokio::task::JoinSet::new();
    for index in 0..poller_slots {
        slots.spawn(slot(std::sync::Arc::clone(&context), index));
    }
    for index in 0..eval_lanes {
        slots.spawn(eval_lane(std::sync::Arc::clone(&context), poller_slots.saturating_add(index)));
    }
    for index in 0..cached_lanes {
        slots.spawn(cached_build_lane(
            std::sync::Arc::clone(&context),
            poller_slots.saturating_add(eval_lanes).saturating_add(index),
        ));
    }
    let mut beating = tokio::task::JoinSet::new();
    beating.spawn(heartbeats(std::sync::Arc::clone(&context), probe));
    let gate_task = context
        .gate
        .is_configured()
        .then(|| tokio::spawn(gate_monitor(std::sync::Arc::clone(&context))));
    let watches_machine =
        context.machine_watch.supports_budget_leasing() || context.options.pause_file.is_some();
    let machine_task =
        watches_machine.then(|| tokio::spawn(machine_monitor(std::sync::Arc::clone(&context))));
    let reaper_task = context.local_work.is_contained().then(|| {
        let context = std::sync::Arc::clone(&context);
        tokio::spawn(async move {
            context.local_work.reap_orphans_periodically(context.shutdown.clone()).await;
        })
    });
    let mut slot_result = Ok(());
    while let Some(joined) = slots.join_next().await {
        if let Err(error) = joined.map_err(Error::Task).flatten() {
            context.shutdown.cancel();
            slot_result = slot_result.and(Err(error));
        }
    }
    context.shutdown.cancel();
    context.prepares.ended().await;
    for task in [gate_task, machine_task, reaper_task].into_iter().flatten() {
        task.await.map_err(Error::Task)?;
    }
    context.flake_probes.drain().await;
    assert_eq!(beating.len(), 1, "beating JoinSet must hold the heartbeat task");
    let Some(joined) = beating.join_next().await else {
        unreachable!("beating JoinSet holds one heartbeat task");
    };
    joined.map_err(Error::Task)??;
    assert!(beating.is_empty());
    tracing::info!("garimpo-worker stopped");
    slot_result
}

pub(crate) fn build_channel(
    server: String,
    bind_interface: Option<String>,
    bind_address: Option<std::net::IpAddr>,
) -> Result<tonic::transport::Channel, Error> {
    let endpoint = tonic::transport::Endpoint::from_shared(server)
        .map_err(Error::Endpoint)?
        .connect_timeout(CONNECT_TIMEOUT)
        .tcp_keepalive(Some(KEEPALIVE))
        .http2_keep_alive_interval(KEEPALIVE)
        .keep_alive_while_idle(true);
    if bind_interface.is_none() && bind_address.is_none() {
        return Ok(endpoint.connect_lazy());
    }
    let connector = crate::bound_grpc::BoundConnector {
        bind_interface,
        bind_address,
        connect_timeout: CONNECT_TIMEOUT,
        keepalive: KEEPALIVE,
    };
    Ok(endpoint.connect_with_connector_lazy(connector))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_one_printable_token() {
        assert_eq!(crate::agent::parse_token("abc-_DEF\n"), Some("abc-_DEF"));
        assert_eq!(crate::agent::parse_token("  tok  "), Some("tok"));
        assert_eq!(crate::agent::parse_token(""), None);
        assert_eq!(crate::agent::parse_token("two words"), None);
        assert_eq!(crate::agent::parse_token(&"x".repeat(257)), None);
        assert_eq!(crate::agent::parse_token("caf\u{e9}"), None);
    }

    #[tokio::test]
    async fn detects_nix_eval_jobs_which_rejects_the_version_flag() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("garimpo-worker-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("nix-eval-jobs");
        std::fs::write(&tool, "#!/bin/sh\n[ \"$1\" = --help ]\n").unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let binary = tool.to_str().unwrap();

        let flag = crate::agent::NIX_EVAL_JOBS_PROBE_FLAG;
        let limits = crate::agent::NIX_PROBE_LIMITS;
        assert!(crate::agent::has_tool(binary, flag, "nix_eval_jobs", &dir, limits).await);
        assert!(!crate::agent::has_tool(binary, "--version", "nix_eval_jobs", &dir, limits).await);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn probes_a_tool_again_only_when_it_hangs() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir =
            std::env::temp_dir().join(format!("garimpo-worker-hung-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let write_tool = |name: &str, script: &str| {
            let tool = dir.join(name);
            std::fs::write(&tool, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
            tool.to_str().unwrap().to_owned()
        };
        let slow_once = write_tool(
            "slow-once",
            "[ -e \"$HOME/started\" ] && exit 0\n: > \"$HOME/started\"\nexec sleep 600",
        );
        let broken = write_tool("broken", "echo run >> \"$HOME/broken-runs\"\nexit 1");
        let limits = |attempts_max| crate::agent::ProbeLimits {
            timeout: std::time::Duration::from_secs(2),
            attempts_max: std::num::NonZeroU32::new(attempts_max).unwrap(),
        };

        assert!(!crate::agent::has_tool(&slow_once, "--version", "podman", &dir, limits(1)).await);
        let _ = std::fs::remove_file(dir.join("started"));
        assert!(crate::agent::has_tool(&slow_once, "--version", "podman", &dir, limits(10)).await);

        let patient = crate::agent::PODMAN_PROBE_LIMITS;
        assert!(!crate::agent::has_tool(&broken, "--version", "podman", &dir, patient).await);
        assert_eq!(std::fs::read_to_string(dir.join("broken-runs")).unwrap(), "run\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn removes_a_tree_with_read_only_dirs_and_leaves_a_symlinks_target_alone() {
        use std::os::unix::fs::PermissionsExt as _;

        let base = std::env::temp_dir().join(format!("garimpo-worker-tree-{}", std::process::id()));
        let root = base.join("jobs");
        let locked = root.join("job-1-lease-1/home/go/pkg/mod/example@v1");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("go.mod"), "module example\n").unwrap();
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o500)).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("job-1-lease-1/link")).unwrap();
        for dir in [locked.clone(), locked.parent().unwrap().to_path_buf()] {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        }
        if !rustix::process::geteuid().is_root() {
            assert_eq!(
                std::fs::remove_dir_all(&root).unwrap_err().kind(),
                std::io::ErrorKind::PermissionDenied
            );
        }

        assert!(crate::agent::remove_tree(&root).unwrap());
        assert!(!root.exists());
        assert!(!crate::agent::remove_tree(&root).unwrap());
        let mode = std::fs::metadata(&outside).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o500);
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn saves_the_credential_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("garimpo-worker-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::agent::CREDENTIAL_FILE);
        let secret = crate::agent::Token::parse("secret").unwrap();
        crate::agent::write_credential(&path, &secret).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "secret\n");
        let again = crate::agent::Token::parse("again").unwrap();
        crate::agent::write_credential(&path, &again).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "again\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_saved_credential_tightening_loose_mode_and_failing_closed_on_bad_token() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!(
            "garimpo-worker-read-cred-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4(),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::agent::CREDENTIAL_FILE);

        assert!(crate::agent::read_saved_credential(&path).unwrap().is_none());

        std::fs::write(&path, "saved-secret\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let token = crate::agent::read_saved_credential(&path).unwrap().unwrap();
        assert_eq!(token.as_str(), "saved-secret");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        std::fs::write(&path, "   \n").unwrap();
        assert!(matches!(
            crate::agent::read_saved_credential(&path),
            Err(crate::agent::Error::BadToken(bad_path)) if bad_path == path
        ));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn git_mirror_locks_share_active_lock_and_prune_dropped_entries() {
        let locks = crate::agent::GitMirrorLocks::default();
        let key_a = artifacts::layout::Sha256Hex::digest(b"https://github.com/a/repo.git");
        let key_b = artifacts::layout::Sha256Hex::digest(b"https://github.com/b/repo.git");

        let first_a = locks.for_key(&key_a);
        let second_a = locks.for_key(&key_a);
        assert!(std::sync::Arc::ptr_eq(&first_a, &second_a));

        drop(first_a);
        drop(second_a);

        let lock_b = locks.for_key(&key_b);
        let guard = locks.locks.lock().unwrap();
        assert_eq!(guard.len(), 1);
        assert!(guard.contains_key(&key_b));
        assert!(!guard.contains_key(&key_a));
        drop(guard);
        drop(lock_b);
    }

    #[tokio::test]
    async fn probe_tasks_bound_pending_work_and_reuse_capacity() {
        let tasks = crate::agent::FlakeProbeTasks::default();
        let release = tokio_util::sync::CancellationToken::new();
        for _ in 0..crate::agent::FLAKE_PROBE_TASKS_MAX {
            assert!(tasks.try_spawn(release.clone().cancelled_owned()));
        }
        assert!(!tasks.try_spawn(std::future::ready(())));
        release.cancel();
        tasks.drain().await;
        assert!(tasks.try_spawn(std::future::ready(())));
        tasks.drain().await;
    }

    #[test]
    fn flake_checks_cache_deduplicates_in_flight_and_evicts_bounded_entries() {
        let cache = crate::agent::FlakeChecksCache::with_capacity(2);
        let mirror = artifacts::layout::Sha256Hex::digest(b"https://github.com/a/repo.git");
        let key_a =
            crate::agent::FlakeChecksKey { mirror_key: mirror.clone(), head_sha: "a".repeat(40) };
        let key_b =
            crate::agent::FlakeChecksKey { mirror_key: mirror.clone(), head_sha: "b".repeat(40) };
        let key_c = crate::agent::FlakeChecksKey { mirror_key: mirror, head_sha: "c".repeat(40) };

        let crate::agent::FlakeProbeClaim::StartProbe(guard_a) = cache.try_begin_probe(&key_a)
        else {
            panic!("expected StartProbe for key_a");
        };
        assert!(matches!(
            cache.try_begin_probe(&key_a),
            crate::agent::FlakeProbeClaim::InFlight(_)
        ));

        drop(guard_a);
        let crate::agent::FlakeProbeClaim::StartProbe(guard_a) = cache.try_begin_probe(&key_a)
        else {
            panic!("dropping guard must release in_flight key");
        };
        guard_a.finish(None);
        let crate::agent::FlakeProbeClaim::StartProbe(guard_a) = cache.try_begin_probe(&key_a)
        else {
            panic!("finishing with None must not populate cache");
        };
        guard_a.finish(Some(crate::agent::FlakeProbeResult::Unlocked(false)));
        let crate::agent::FlakeProbeClaim::StartProbe(guard_a) = cache.try_begin_probe(&key_a)
        else {
            panic!("an unlocked observation must not populate the commit cache");
        };
        guard_a.finish(Some(crate::agent::FlakeProbeResult::Locked(true)));
        assert!(matches!(
            cache.try_begin_probe(&key_a),
            crate::agent::FlakeProbeClaim::Cached(true)
        ));

        let crate::agent::FlakeProbeClaim::StartProbe(guard_b) = cache.try_begin_probe(&key_b)
        else {
            panic!("expected StartProbe for key_b");
        };
        guard_b.finish(Some(crate::agent::FlakeProbeResult::Locked(false)));
        assert!(matches!(
            cache.try_begin_probe(&key_b),
            crate::agent::FlakeProbeClaim::Cached(false)
        ));

        let crate::agent::FlakeProbeClaim::StartProbe(guard_c) = cache.try_begin_probe(&key_c)
        else {
            panic!("expected StartProbe for key_c");
        };
        guard_c.finish(Some(crate::agent::FlakeProbeResult::Locked(true)));
        assert!(matches!(
            cache.try_begin_probe(&key_c),
            crate::agent::FlakeProbeClaim::Cached(true)
        ));
        assert!(matches!(
            cache.try_begin_probe(&key_b),
            crate::agent::FlakeProbeClaim::Cached(false)
        ));
        assert!(matches!(
            cache.try_begin_probe(&key_a),
            crate::agent::FlakeProbeClaim::StartProbe(_)
        ));
    }

    #[tokio::test]
    async fn dark_wake_veto_reports_power_gate_state_and_skips_lease_job() {
        let dir =
            std::env::temp_dir().join(format!("garimpo-dark-wake-slot-{}", uuid::Uuid::new_v4()));
        let jobs_dir = dir.join("jobs");
        let git_cache_dir = dir.join("git");
        std::fs::create_dir_all(&jobs_dir).unwrap();
        std::fs::create_dir_all(&git_cache_dir).unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let connections_task = std::sync::Arc::clone(&connections);
        let accept_task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                connections_task.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(stream);
            }
        });

        let server = format!("http://{addr}");
        let channel =
            tonic::transport::Endpoint::from_shared(server.clone()).unwrap().connect_lazy();
        let token = crate::agent::Token::parse("test-worker-token").unwrap();
        let client = crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
            channel,
            crate::agent::bearer(&token),
        );
        let gate = std::sync::Arc::new(crate::gate::GateController::with_power_check(None, || {
            crate::macos_power::MacosPowerState::DarkWake.veto()
        }));
        let shutdown = tokio_util::sync::CancellationToken::new();
        let host = crate::HostInfo::detect().unwrap();
        let headroom =
            crate::headroom::HeadroomSampler::new(host.cpu_cores().get(), false, None, None);
        let options = crate::options::RunOptions {
            server,
            name: "macbook-dark-wake".to_owned(),
            state_dir: dir.clone(),
            token_file: None,
            github_token_file: None,
            max_concurrency: std::num::NonZeroU16::MIN,
            labels: Vec::new(),
            command: vec!["true".to_owned()],
            git_base_url: "https://github.com".to_owned(),
            lease_ttl: std::time::Duration::from_secs(30),
            job_timeout: std::time::Duration::from_secs(60),
            nix_binary: "/nonexistent/nix".to_owned(),
            nix_eval_jobs_binary: "/nonexistent/nix-eval-jobs".to_owned(),
            nix_cores: None,
            nix_max_jobs: None,
            cache_url: None,
            bind_interface: None,
            bind_address: None,
            caffeinate_per_job: None,
            memory_ceiling_mib: crate::nix::HOMELAB_2_NIX_DAEMON_CEILING,
            ci_slot_memory_mib: crate::options::CI_SLOT_MEMORY_DEFAULT,
            batch: None,
            gate: None,
            nix_gc: None,
            nix_daemon_cgroup: None,
            nix_daemon_observer: None,
            owner_active_cmd: None,
            budget: None,
            role: crate::options::Role::Server(crate::node::Config::default()),
            pause_file: None,
        };
        let context = std::sync::Arc::new(crate::agent::Context {
            machine_watch: crate::agent::MachineWatch::Nothing,
            running_jobs: crate::workstation::RunningJobs::default(),
            prepares: crate::prepare::Prepares::default(),
            client,
            options,
            host,
            runtime_env: crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            nix_daemon: None,
            nix_roots: tokio::sync::Mutex::default(),
            heartbeat_wake: tokio::sync::Notify::new(),
            nix_daemon_health: crate::nix_daemon::DaemonHealth::default(),
            batch: None,
            poll_every: std::time::Duration::from_millis(20),
            jobs_dir,
            git_cache_dir,
            git_mirrors: crate::agent::GitMirrorLocks::default(),
            flake_checks: crate::agent::FlakeChecksCache::default(),
            flake_probe_permits: tokio::sync::Semaphore::new(
                crate::agent::FLAKE_PROBE_CONCURRENCY_MAX,
            ),
            flake_probes: crate::agent::FlakeProbeTasks::default(),
            local_work: crate::local_work::LocalWork::contain(),
            github_token: None,
            shutdown: shutdown.clone(),
            draining: std::sync::atomic::AtomicBool::new(false),
            dedicated_lanes: std::sync::atomic::AtomicBool::new(false),
            dedicated_lanes_wake: tokio::sync::Notify::new(),
            active_jobs: std::sync::atomic::AtomicU32::new(0),
            slots: crate::slots::SlotPool::new(std::num::NonZeroU16::MIN, false),
            gate: std::sync::Arc::clone(&gate),
            headroom,
            nix_gc: crate::nix_gc::NixGc::new(None),
            has_nix: false,
        });

        let slot_task = tokio::spawn(crate::agent::slot(std::sync::Arc::clone(&context), 0));
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        shutdown.cancel();
        slot_task.await.unwrap().unwrap();
        accept_task.abort();

        let state = gate
            .current_veto()
            .map(|veto| veto.to_proto())
            .expect("Dark Wake veto must be recorded in WorkerGateState");
        assert_eq!(state.kind, i32::from(crate::proto::WorkerGateKind::Power));
        assert!(state.reason.contains("Dark Wake"), "reason: {}", state.reason);
        assert_eq!(
            connections.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "worker must not call LeaseJob while Dark Wake veto is active"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn build_channel_uses_bound_connector_and_fails_closed_on_invalid_binding() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_url = format!("http://{addr}");

        let unbound = crate::agent::build_channel(server_url.clone(), None, None).unwrap();
        drop(unbound);

        let bad_iface = crate::agent::build_channel(
            server_url.clone(),
            Some("no_such_iface0".to_owned()),
            None,
        )
        .unwrap();
        let mut client = crate::proto::worker_service_client::WorkerServiceClient::new(bad_iface);
        let status = client
            .pair(crate::proto::PairRequest::default())
            .await
            .err()
            .expect("expected bad interface connect failure");
        assert_eq!(status.code(), tonic::Code::Unavailable);

        let mismatched = crate::agent::build_channel(
            server_url,
            None,
            Some(std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)),
        )
        .unwrap();
        let mut client = crate::proto::worker_service_client::WorkerServiceClient::new(mismatched);
        let status = client
            .pair(crate::proto::PairRequest::default())
            .await
            .err()
            .expect("expected mismatched address family connect failure");
        assert_eq!(status.code(), tonic::Code::Unavailable);
        drop(listener);
    }
}
