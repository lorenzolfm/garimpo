const MIB: u64 = 1024 * 1024;
const CGROUP_ANCESTOR_DEPTH_MAX: usize = 32;
const CGROUP_CPU_STATE_ENTRIES_MAX: usize = (CGROUP_ANCESTOR_DEPTH_MAX * 2) + 2;
pub(crate) const CORES_MILLICORES_MAX: u32 = 256_000;
pub(crate) const MEMORY_MIB_MAX: u32 = 16_777_216;
const NIX_DAEMON_LIMIT_MIB_MIN: u32 = 512;
const OWNER_IDLE_THRESHOLD_SECS: u64 = 300;
const OWNER_CMD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const DEFAULT_NIX_DAEMON_CGROUP: &str = "/sys/fs/cgroup/system.slice/nix-daemon.service";

const _: () = assert!(CGROUP_ANCESTOR_DEPTH_MAX > 0);
const _: () = assert!(CGROUP_CPU_STATE_ENTRIES_MAX >= CGROUP_ANCESTOR_DEPTH_MAX * 2);
const _: () = assert!(CORES_MILLICORES_MAX > 0);
const _: () = assert!(MEMORY_MIB_MAX > 0);
const _: () = assert!(OWNER_IDLE_THRESHOLD_SECS > 0);
const _: () = assert!(!OWNER_CMD_TIMEOUT.is_zero());

#[derive(Debug, Clone, Copy)]
struct CpuTicksSample {
    idle: u64,
    total: u64,
}

#[derive(Debug, Clone, Copy)]
struct CgroupCpuSample {
    at: std::time::Instant,
    usage_usec: u64,
}

#[derive(Default)]
struct SamplerState {
    prev_host_cpu: Option<CpuTicksSample>,
    prev_cgroup_cpu: std::collections::BTreeMap<std::path::PathBuf, CgroupCpuSample>,
    remote_daemon_cores: Option<std::num::NonZeroU32>,
}

pub struct HeadroomSampler {
    #[cfg(feature = "testing")]
    test_memory_available_mib: Option<u32>,
    host_cores: u32,
    nix_daemon_cgroup: Option<std::path::PathBuf>,
    nix_daemon_observer: Option<std::path::PathBuf>,
    owner_active_cmd: Option<std::path::PathBuf>,
    state: std::sync::Arc<std::sync::Mutex<SamplerState>>,
    nix_daemon_limit: std::sync::Mutex<NixDaemonLimit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NixDaemonLimit {
    NeverRead,
    Absent,
    Mib(u32),
}

impl NixDaemonLimit {
    fn from_snapshot(limit_mib: Option<u32>) -> Self {
        limit_mib.map_or(Self::Absent, |limit| {
            Self::Mib(limit.clamp(NIX_DAEMON_LIMIT_MIB_MIN, MEMORY_MIB_MAX))
        })
    }
}

#[derive(Debug, Clone, Copy)]
enum OwnerPresenceOverride {
    Auto,
    Fixed(Option<bool>),
}

impl HeadroomSampler {
    #[must_use]
    pub fn new(
        host_cores: u32,
        has_nix: bool,
        nix_daemon_cgroup: Option<std::path::PathBuf>,
        owner_active_cmd: Option<std::path::PathBuf>,
    ) -> Self {
        assert!(host_cores > 0, "host_cores must be positive");
        if let Some(path) = nix_daemon_cgroup.as_deref() {
            assert!(path.is_absolute(), "nix_daemon_cgroup must be absolute");
        }
        let resolved_nix_cgroup = nix_daemon_cgroup.or_else(|| {
            if cfg!(target_os = "linux") && has_nix {
                let candidate = std::path::PathBuf::from(DEFAULT_NIX_DAEMON_CGROUP);
                candidate.is_dir().then_some(candidate)
            } else {
                None
            }
        });
        Self {
            host_cores,
            #[cfg(feature = "testing")]
            test_memory_available_mib: None,
            nix_daemon_cgroup: resolved_nix_cgroup,
            nix_daemon_observer: None,
            owner_active_cmd,
            state: std::sync::Arc::new(std::sync::Mutex::new(SamplerState::default())),
            nix_daemon_limit: std::sync::Mutex::new(NixDaemonLimit::NeverRead),
        }
    }

    #[must_use]
    pub fn with_nix_daemon_observer(mut self, socket: Option<std::path::PathBuf>) -> Self {
        if let Some(path) = socket.as_deref() {
            assert!(path.is_absolute(), "observer socket path must be absolute");
            assert!(path.file_name().is_some(), "observer socket path must name a file");
        }
        self.nix_daemon_observer = socket;
        self
    }

    #[must_use]
    pub fn nix_daemon_cgroup(&self) -> Option<&std::path::Path> {
        self.nix_daemon_cgroup.as_deref()
    }

    #[must_use]
    pub fn nix_daemon_observer(&self) -> Option<&std::path::Path> {
        self.nix_daemon_observer.as_deref()
    }

    #[must_use]
    pub fn nix_daemon_limit_mib(&self) -> Option<u32> {
        match self.last_nix_daemon_limit() {
            NixDaemonLimit::Mib(limit) => Some(limit),
            NixDaemonLimit::NeverRead | NixDaemonLimit::Absent => None,
        }
    }

    #[must_use]
    pub fn nix_daemon_memory(&self) -> Option<crate::proto::NixDaemonMemoryReport> {
        self.nix_daemon_observer.as_ref()?;
        let limit = match self.last_nix_daemon_limit() {
            NixDaemonLimit::NeverRead => {
                crate::proto::nix_daemon_memory_report::Limit::Unreadable(())
            },
            NixDaemonLimit::Absent => return None,
            NixDaemonLimit::Mib(limit) => {
                crate::proto::nix_daemon_memory_report::Limit::LimitMib(limit)
            },
        };
        Some(crate::proto::NixDaemonMemoryReport { limit: Some(limit) })
    }

    fn last_nix_daemon_limit(&self) -> NixDaemonLimit {
        *self.nix_daemon_limit.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[must_use]
    pub fn remote_daemon_cores(&self) -> Option<std::num::NonZeroU32> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remote_daemon_cores
    }

    pub async fn owner_active(&self) -> Option<bool> {
        match self.owner_active_cmd.as_deref() {
            Some(cmd) => run_owner_active_cmd(cmd).await,
            None if cfg!(target_os = "macos") => macos_owner_active().await,
            None => detect_linux_owner_active(std::path::Path::new("/run")),
        }
    }

    #[cfg(feature = "testing")]
    pub(crate) fn with_test_memory(mut self, memory_mib: u32) -> Self {
        assert!(memory_mib <= MEMORY_MIB_MAX);
        self.test_memory_available_mib = Some(memory_mib);
        self
    }

    pub async fn node_pressure(&self) -> crate::pressure::Readings {
        #[cfg(feature = "testing")]
        if let Some(memory_mib) = self.test_memory_available_mib {
            return [
                (crate::pressure::Signal::MemoryAvailable, memory_mib.into()),
                (crate::pressure::Signal::MemoryStall, 0.into()),
                (crate::pressure::Signal::CpuStall, 0.into()),
                (crate::pressure::Signal::IoStall, 0.into()),
                (crate::pressure::Signal::Load, 0.into()),
            ]
            .into();
        }
        if cfg!(target_os = "macos") {
            macos_pressure(self.host_cores).await
        } else {
            tokio::task::spawn_blocking(|| linux_pressure(std::path::Path::new("/proc")))
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "linux node pressure sampler task failed");
                    crate::pressure::Readings::new()
                })
        }
    }

    pub async fn pressure(&self, state_dir: &std::path::Path) -> crate::pressure::Readings {
        assert!(state_dir.is_absolute(), "state_dir must be absolute");
        if cfg!(target_os = "macos") {
            let mut readings = macos_pressure(self.host_cores).await;
            let state_dir = state_dir.to_owned();
            let disk_used = tokio::task::spawn_blocking(move || {
                fuller_disk(&state_dir, crate::nix_gc::DiskUsage::for_path)
            })
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "macos disk pressure sampler task failed");
                None
            });
            readings.extend(disk_used.map(|disk| (crate::pressure::Signal::DiskUsed, disk)));
            readings
        } else {
            let state_dir = state_dir.to_owned();
            let nix_daemon_cgroup = self.nix_daemon_cgroup.clone();
            tokio::task::spawn_blocking(move || {
                let mut readings = linux_pressure(std::path::Path::new("/proc"));
                apply_linux_cgroup_stalls(
                    &mut readings,
                    std::path::Path::new("/proc"),
                    std::path::Path::new("/sys/fs/cgroup"),
                    nix_daemon_cgroup.as_deref(),
                );
                let disk_used = fuller_disk(&state_dir, crate::nix_gc::DiskUsage::for_path);
                readings.extend(disk_used.map(|disk| (crate::pressure::Signal::DiskUsed, disk)));
                readings
            })
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "linux pressure sampler task failed");
                crate::pressure::Readings::new()
            })
        }
    }

    pub async fn sample(
        &self,
        gate_veto: Option<&crate::gate::GateVeto>,
    ) -> Option<crate::proto::WorkerHeadroomReport> {
        #[cfg(feature = "testing")]
        if let Some(memory_mib) = self.test_memory_available_mib {
            return Some(crate::proto::WorkerHeadroomReport {
                memory_available_mib: Some(memory_mib),
                ..Default::default()
            });
        }
        let owner_override = match self.owner_active_cmd.as_deref() {
            Some(cmd) => OwnerPresenceOverride::Fixed(run_owner_active_cmd(cmd).await),
            None => OwnerPresenceOverride::Auto,
        };
        self.sample_with_owner(gate_veto, owner_override).await
    }

    pub async fn sample_for_known_owner(
        &self,
        gate_veto: Option<&crate::gate::GateVeto>,
        owner_active: bool,
    ) -> Option<crate::proto::WorkerHeadroomReport> {
        let known = OwnerPresenceOverride::Fixed(Some(owner_active));
        self.sample_with_owner(gate_veto, known).await
    }

    async fn sample_with_owner(
        &self,
        gate_veto: Option<&crate::gate::GateVeto>,
        owner_override: OwnerPresenceOverride,
    ) -> Option<crate::proto::WorkerHeadroomReport> {
        let gate_idle =
            gate_veto.is_some_and(|veto| veto.kind == crate::proto::WorkerGateKind::Idle);

        let mut report = if cfg!(target_os = "macos") {
            sample_macos(self.host_cores, owner_override, gate_idle).await
        } else {
            let host_cores = self.host_cores;
            let nix_daemon_cgroup = self.nix_daemon_cgroup.clone();
            let state = std::sync::Arc::clone(&self.state);
            match tokio::task::spawn_blocking(move || {
                let mut guard = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                sample_linux_with_roots(
                    host_cores,
                    std::path::Path::new("/proc"),
                    std::path::Path::new("/sys/fs/cgroup"),
                    std::path::Path::new("/run"),
                    nix_daemon_cgroup.as_deref(),
                    owner_override,
                    gate_idle,
                    &mut guard,
                    std::time::Instant::now(),
                )
            })
            .await
            {
                Ok(report) => report,
                Err(error) => {
                    tracing::warn!(%error, "linux headroom sampler task failed");
                    return None;
                },
            }
        };

        if let Some(observer_socket) = self.nix_daemon_observer.as_deref() {
            match crate::daemon_observer::fetch_snapshot(
                observer_socket,
                crate::daemon_observer::OBSERVER_QUERY_TIMEOUT,
            )
            .await
            {
                Ok(snapshot) => {
                    *self
                        .nix_daemon_limit
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        NixDaemonLimit::from_snapshot(snapshot.headroom.memory_limit_mib);
                    apply_remote_daemon_headroom(&mut report, snapshot.headroom);
                    let node_cpus = read_node_cpus(std::path::Path::new("/proc"));
                    self.state
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .remote_daemon_cores = daemon_cores(snapshot.headroom, node_cpus);
                },
                Err(error) => {
                    tracing::debug!(
                        socket = %observer_socket.display(),
                        ?error,
                        "nix-daemon observer headroom query failed"
                    );
                },
            }
        }

        if report.cores_free_millicores.is_none()
            && report.memory_available_mib.is_none()
            && report.root_disk_free_mib.is_none()
            && report.nix_store_disk_free_mib.is_none()
            && report.owner_active.is_none()
        {
            None
        } else {
            Some(report)
        }
    }
}

async fn run_owner_active_cmd(command: &std::path::Path) -> Option<bool> {
    let output = tokio::time::timeout(
        OWNER_CMD_TIMEOUT,
        tokio::process::Command::new(command)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await;
    match output {
        Ok(Ok(status)) => match status.code() {
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => None,
        },
        Ok(Err(_)) | Err(_) => None,
    }
}

pub(crate) fn fuller_disk(
    state_dir: &std::path::Path,
    measure: impl Fn(&std::path::Path) -> Result<crate::nix_gc::DiskUsage, std::io::Error>,
) -> Option<crate::pressure::Reading> {
    [state_dir, std::path::Path::new(crate::nix_gc::NIX_STORE)]
        .into_iter()
        .filter_map(|path| Some((path, measure(path).ok()?.used_percent)))
        .max_by_key(|&(_, used_percent)| used_percent)
        .map(|(path, used_percent)| crate::pressure::Reading {
            value: u32::from(used_percent),
            path: Some(path.to_path_buf()),
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "pure Linux headroom sampler accepts injectable roots for tests"
)]
fn sample_linux_with_roots(
    host_cores: u32,
    proc_root: &std::path::Path,
    cgroup_root: &std::path::Path,
    run_root: &std::path::Path,
    nix_daemon_cgroup: Option<&std::path::Path>,
    owner_override: OwnerPresenceOverride,
    gate_idle: bool,
    state: &mut SamplerState,
    now: std::time::Instant,
) -> crate::proto::WorkerHeadroomReport {
    assert!(host_cores > 0, "host_cores must be positive");
    let self_cgroup_dir = resolve_own_cgroup(proc_root, cgroup_root);

    let host_mem_bytes = read_mem_available_bytes(proc_root);
    let self_mem_bytes = self_cgroup_dir
        .as_deref()
        .and_then(|dir| read_cgroup_memory_available_bytes(cgroup_root, dir));
    let nix_mem_bytes =
        nix_daemon_cgroup.and_then(|dir| read_cgroup_memory_available_bytes(cgroup_root, dir));
    let memory_available_mib = min_option_u64([host_mem_bytes, self_mem_bytes, nix_mem_bytes])
        .map(|bytes| u32::try_from(bytes / MIB).unwrap_or(MEMORY_MIB_MAX).min(MEMORY_MIB_MAX));

    let host_cores_free = compute_linux_host_cores_free(host_cores, proc_root, state);
    let self_cores_free = self_cgroup_dir
        .as_deref()
        .and_then(|dir| compute_cgroup_cores_free(cgroup_root, dir, state, now));
    let nix_cores_free =
        nix_daemon_cgroup.and_then(|dir| compute_cgroup_cores_free(cgroup_root, dir, state, now));
    let cores_free_millicores = min_option_u32([host_cores_free, self_cores_free, nix_cores_free])
        .map(|mc| mc.min(CORES_MILLICORES_MAX));

    let root_disk_free_mib = crate::agent::disk_free_mib(std::path::Path::new("/")).ok();
    let nix_store_disk_free_mib =
        crate::agent::disk_free_mib(std::path::Path::new(crate::nix_gc::NIX_STORE)).ok();

    let owner_active = match owner_override {
        OwnerPresenceOverride::Fixed(value) => value,
        OwnerPresenceOverride::Auto if gate_idle => Some(true),
        OwnerPresenceOverride::Auto => detect_linux_owner_active(run_root),
    };

    crate::proto::WorkerHeadroomReport {
        cores_free_millicores,
        memory_available_mib,
        root_disk_free_mib,
        nix_store_disk_free_mib,
        owner_active,
    }
}

fn min_option_u64<const N: usize>(values: [Option<u64>; N]) -> Option<u64> {
    values.into_iter().flatten().min()
}

fn min_option_u32<const N: usize>(values: [Option<u32>; N]) -> Option<u32> {
    values.into_iter().flatten().min()
}

fn daemon_cores(
    daemon: crate::daemon_observer::DaemonHeadroomSnapshot,
    node_cpus: Option<std::num::NonZeroU32>,
) -> Option<std::num::NonZeroU32> {
    let limit = daemon.cpu_limit_millicores?.min(CORES_MILLICORES_MAX) / 1_000;
    let limit = std::num::NonZeroU32::new(limit).unwrap_or(std::num::NonZeroU32::MIN);
    Some(node_cpus.map_or(limit, |cpus| cpus.min(limit)))
}

fn read_node_cpus(proc_root: &std::path::Path) -> Option<std::num::NonZeroU32> {
    let stat = std::fs::read_to_string(proc_root.join("stat")).ok()?;
    let is_cpu = |line: &&str| {
        line.strip_prefix("cpu").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    u32::try_from(stat.lines().filter(is_cpu).count()).ok().and_then(std::num::NonZeroU32::new)
}

pub(crate) fn apply_remote_daemon_headroom(
    report: &mut crate::proto::WorkerHeadroomReport,
    daemon: crate::daemon_observer::DaemonHeadroomSnapshot,
) {
    if let Some(daemon_mem) = daemon.memory_available_mib {
        let bounded = daemon_mem.min(MEMORY_MIB_MAX);
        report.memory_available_mib = min_option_u32([report.memory_available_mib, Some(bounded)]);
    }
    if let Some(daemon_cpu) = daemon.cores_free_millicores {
        let bounded = daemon_cpu.min(CORES_MILLICORES_MAX);
        report.cores_free_millicores =
            min_option_u32([report.cores_free_millicores, Some(bounded)]);
    }
    assert!(report.memory_available_mib.is_none_or(|v| v <= MEMORY_MIB_MAX));
    assert!(report.cores_free_millicores.is_none_or(|v| v <= CORES_MILLICORES_MAX));
}

fn join_within_root(
    cgroup_root: &std::path::Path,
    relpath: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let mut path = cgroup_root.to_path_buf();
    for component in relpath.components() {
        match component {
            std::path::Component::RootDir | std::path::Component::CurDir => {},
            std::path::Component::Normal(part) => path.push(part),
            std::path::Component::ParentDir | std::path::Component::Prefix(_) => return None,
        }
    }
    path.is_dir().then_some(path)
}

fn read_mem_available_bytes(proc_root: &std::path::Path) -> Option<u64> {
    let meminfo = std::fs::read_to_string(proc_root.join("meminfo")).ok()?;
    let kib = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))
        .and_then(|rest| rest.trim().strip_suffix("kB"))
        .and_then(|kib| kib.trim().parse::<u64>().ok())?;
    Some(kib.saturating_mul(1024))
}

fn read_cpu_stat_ticks(proc_root: &std::path::Path) -> Option<CpuTicksSample> {
    let stat = std::fs::read_to_string(proc_root.join("stat")).ok()?;
    let line = stat.lines().find(|line| line.starts_with("cpu "))?;
    let mut parts = line.split_ascii_whitespace();
    let label = parts.next()?;
    if label != "cpu" {
        return None;
    }
    let mut total = 0_u64;
    let mut idle = 0_u64;
    let mut count = 0_usize;
    for part in parts.take(8) {
        let value = part.parse::<u64>().ok()?;
        if count == 3 || count == 4 {
            idle = idle.saturating_add(value);
        }
        total = total.saturating_add(value);
        count += 1;
    }
    (count >= 4 && total > 0).then_some(CpuTicksSample { idle, total })
}

fn read_loadavg_1m(proc_root: &std::path::Path) -> Option<f64> {
    let text = std::fs::read_to_string(proc_root.join("loadavg")).ok()?;
    let first = text.split_ascii_whitespace().next()?;
    let value = first.parse::<f64>().ok()?;
    (value.is_finite() && value >= 0.0).then_some(value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StallOf {
    SomeTask,
    EveryTask,
}

fn read_psi_avg10(path: &std::path::Path, stall: StallOf) -> Option<f64> {
    let text = std::fs::read_to_string(path).ok()?;
    let prefix = match stall {
        StallOf::SomeTask => "some ",
        StallOf::EveryTask => "full ",
    };
    let line = text.lines().find(|line| line.starts_with(prefix))?;
    let avg10 = line
        .split_ascii_whitespace()
        .find_map(|token| token.strip_prefix("avg10="))?
        .parse::<f64>()
        .ok()?;
    (avg10.is_finite() && avg10 >= 0.0).then(|| avg10.min(100.0))
}

fn read_cpu_psi_some_avg10(proc_root: &std::path::Path) -> Option<f64> {
    read_psi_avg10(&proc_root.join("pressure").join("cpu"), StallOf::SomeTask)
}

fn whole_percent(value: f64, max: u32) -> u32 {
    assert!(value.is_finite());
    assert!(value >= 0.0);
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "value is finite and non-negative and clamped to max"
    )]
    let percent = value.min(f64::from(max)).round() as u32;
    assert!(percent <= max);
    percent
}

pub(crate) fn linux_pressure(proc_root: &std::path::Path) -> crate::pressure::Readings {
    let every_task_stall =
        |name: &str| read_psi_avg10(&proc_root.join("pressure").join(name), StallOf::EveryTask);
    let memory_available_mib = read_mem_available_bytes(proc_root)
        .map(|bytes| u32::try_from(bytes / MIB).unwrap_or(MEMORY_MIB_MAX).min(MEMORY_MIB_MAX));
    let percents = [
        (crate::pressure::Signal::CpuStall, read_cpu_psi_some_avg10(proc_root)),
        (crate::pressure::Signal::MemoryStall, every_task_stall("memory")),
        (crate::pressure::Signal::IoStall, every_task_stall("io")),
    ];
    percents
        .into_iter()
        .filter_map(|(signal, value)| {
            Some((signal, whole_percent(value?, crate::pressure::PERCENT_MAX)))
        })
        .chain(memory_available_mib.map(|mib| (crate::pressure::Signal::MemoryAvailable, mib)))
        .map(|(signal, value)| (signal, value.into()))
        .collect()
}

fn resolve_own_cgroup(
    proc_root: &std::path::Path,
    cgroup_root: &std::path::Path,
) -> Option<std::path::PathBuf> {
    assert!(proc_root.is_absolute());
    assert!(cgroup_root.is_absolute());
    let own =
        read_self_cgroup_v2_relpath(proc_root).and_then(|rel| join_within_root(cgroup_root, &rel));
    if let Some(path) = own.as_deref() {
        assert!(path.starts_with(cgroup_root));
    }
    own
}

fn ci_slice_cgroups(
    own_cgroup: Option<&std::path::Path>,
    cgroup_root: &std::path::Path,
) -> [Option<std::path::PathBuf>; 3] {
    assert!(cgroup_root.is_absolute());
    let Some(parent) = own_cgroup.and_then(std::path::Path::parent) else {
        return [None, None, None];
    };
    if parent == cgroup_root || !parent.starts_with(cgroup_root) {
        return [None, None, None];
    }
    let is_garimpo_slice = parent
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|name| name == "garimpo-worker.slice" || name == "garimpo.slice");
    if !is_garimpo_slice {
        return [None, None, None];
    }
    [
        Some(parent.to_path_buf()),
        Some(parent.join("garimpo-batch.service")),
        Some(parent.join("garimpo-batch-images.service")),
    ]
}

fn apply_linux_cgroup_stalls(
    readings: &mut crate::pressure::Readings,
    proc_root: &std::path::Path,
    cgroup_root: &std::path::Path,
    nix_daemon_cgroup: Option<&std::path::Path>,
) {
    assert!(proc_root.is_absolute());
    assert!(cgroup_root.is_absolute());
    if let Some(path) = nix_daemon_cgroup {
        assert!(path.is_absolute());
    }
    let own_cgroup = resolve_own_cgroup(proc_root, cgroup_root);
    if let Some(percent) =
        linux_owner_cpu_stall(own_cgroup.as_deref(), cgroup_root, nix_daemon_cgroup)
    {
        assert!(percent <= crate::pressure::PERCENT_MAX);
        readings.insert(crate::pressure::Signal::CpuStall, percent.into());
    }
    if let Some(percent) = linux_ci_io_stall(own_cgroup.as_deref(), cgroup_root, nix_daemon_cgroup)
    {
        assert!(percent <= crate::pressure::PERCENT_MAX);
        readings.insert(crate::pressure::Signal::IoStall, percent.into());
    }
}

fn linux_ci_io_stall(
    own_cgroup: Option<&std::path::Path>,
    cgroup_root: &std::path::Path,
    nix_daemon_cgroup: Option<&std::path::Path>,
) -> Option<u32> {
    assert!(cgroup_root.is_absolute());
    if let Some(path) = own_cgroup {
        assert!(path.starts_with(cgroup_root));
    }
    if let Some(path) = nix_daemon_cgroup {
        assert!(path.is_absolute());
    }
    let [slice_cg, batch_cg, batch_images_cg] = ci_slice_cgroups(own_cgroup, cgroup_root);
    let percent = [
        own_cgroup,
        nix_daemon_cgroup,
        slice_cg.as_deref(),
        batch_cg.as_deref(),
        batch_images_cg.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|cgroup| read_psi_avg10(&cgroup.join("io.pressure"), StallOf::EveryTask))
    .max_by(f64::total_cmp)
    .map(|percent| whole_percent(percent, crate::pressure::PERCENT_MAX));
    if let Some(value) = percent {
        assert!(value <= crate::pressure::PERCENT_MAX);
    }
    percent
}

fn linux_owner_cpu_stall(
    own_cgroup: Option<&std::path::Path>,
    cgroup_root: &std::path::Path,
    nix_daemon_cgroup: Option<&std::path::Path>,
) -> Option<u32> {
    assert!(cgroup_root.is_absolute());
    let holds_ci = |slice: &std::path::Path| {
        [own_cgroup, nix_daemon_cgroup]
            .into_iter()
            .flatten()
            .any(|cgroup| cgroup.starts_with(slice))
    };
    ["user.slice", "system.slice"]
        .into_iter()
        .map(|name| cgroup_root.join(name))
        .filter(|slice| !holds_ci(slice))
        .filter_map(|slice| read_psi_avg10(&slice.join("cpu.pressure"), StallOf::SomeTask))
        .max_by(f64::total_cmp)
        .map(|percent| whole_percent(percent, crate::pressure::PERCENT_MAX))
}

fn compute_linux_host_cores_free(
    host_cores: u32,
    proc_root: &std::path::Path,
    state: &mut SamplerState,
) -> Option<u32> {
    let total_millicores = host_cores.saturating_mul(1000).min(CORES_MILLICORES_MAX);
    let mut free_millicores = None;
    if let Some(current) = read_cpu_stat_ticks(proc_root) {
        if let Some(previous) = state.prev_host_cpu {
            let delta_total = current.total.saturating_sub(previous.total);
            let delta_idle = current.idle.saturating_sub(previous.idle).min(delta_total);
            if delta_total > 0 {
                let scaled = u128::from(total_millicores).saturating_mul(u128::from(delta_idle))
                    / u128::from(delta_total);
                free_millicores = Some(u32::try_from(scaled).unwrap_or(total_millicores));
            }
        }
        state.prev_host_cpu = Some(current);
    }
    if free_millicores.is_none()
        && let Some(load1) = read_loadavg_1m(proc_root)
    {
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "load1 is validated finite and non-negative and clamped to total_millicores"
        )]
        let load_mc = (load1 * 1000.0).round().min(f64::from(total_millicores)) as u32;
        free_millicores = Some(total_millicores.saturating_sub(load_mc));
    }
    let free = free_millicores?;
    if let Some(psi_avg10) = read_cpu_psi_some_avg10(proc_root)
        && psi_avg10 > 0.0
    {
        let factor = ((100.0 - psi_avg10) / 100.0).clamp(0.0, 1.0);
        #[expect(
            clippy::as_conversions,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "product of non-negative u32 and factor in [0, 1] fits in u32"
        )]
        return Some((f64::from(free) * factor).round() as u32);
    }
    Some(free)
}

fn read_self_cgroup_v2_relpath(proc_root: &std::path::Path) -> Option<std::path::PathBuf> {
    let text = std::fs::read_to_string(proc_root.join("self").join("cgroup")).ok()?;
    let rel = text.lines().find_map(|line| line.strip_prefix("0::"))?;
    Some(std::path::PathBuf::from(rel.trim()))
}

pub(crate) fn parse_cgroup_u64_limit(path: &std::path::Path) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    if trimmed == "max" {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

pub(crate) fn parse_cgroup_inactive_file_bytes(dir: &std::path::Path) -> u64 {
    let Ok(text) = std::fs::read_to_string(dir.join("memory.stat")) else {
        return 0;
    };
    text.lines()
        .find_map(|line| {
            let rest = line.strip_prefix("inactive_file ")?;
            rest.trim().parse::<u64>().ok()
        })
        .unwrap_or(0)
}

pub(crate) fn read_cgroup_memory_available_bytes(
    cgroup_root: &std::path::Path,
    cgroup_dir: &std::path::Path,
) -> Option<u64> {
    let mut current = cgroup_dir;
    let mut min_avail: Option<u64> = None;
    for _ in 0..CGROUP_ANCESTOR_DEPTH_MAX {
        let max_bytes = parse_cgroup_u64_limit(&current.join("memory.max"));
        let high_bytes = parse_cgroup_u64_limit(&current.join("memory.high"));
        let effective_limit = min_option_u64([max_bytes, high_bytes]);
        if let Some(limit) = effective_limit
            && let Some(used_raw) = parse_cgroup_u64_limit(&current.join("memory.current"))
        {
            let inactive_file = parse_cgroup_inactive_file_bytes(current);
            let working_set = used_raw.saturating_sub(inactive_file);
            let avail = limit.saturating_sub(working_set);
            min_avail = Some(min_avail.map_or(avail, |prev| prev.min(avail)));
        }
        if current == cgroup_root {
            break;
        }
        let Some(parent) = current.parent() else {
            break;
        };
        if !parent.starts_with(cgroup_root) {
            break;
        }
        current = parent;
    }
    min_avail
}

pub(crate) fn parse_cgroup_cpu_max_millicores(cgroup_dir: &std::path::Path) -> Option<u32> {
    let text = std::fs::read_to_string(cgroup_dir.join("cpu.max")).ok()?;
    let mut parts = text.split_ascii_whitespace();
    let (Some(quota_str), Some(period_str)) = (parts.next(), parts.next()) else {
        return None;
    };
    if quota_str == "max" {
        return None;
    }
    let quota = quota_str.parse::<u64>().ok()?;
    let period = period_str.parse::<u64>().ok()?;
    if period == 0 {
        return None;
    }
    let limit_mc = u128::from(quota).saturating_mul(1000) / u128::from(period);
    Some(u32::try_from(limit_mc).unwrap_or(CORES_MILLICORES_MAX).min(CORES_MILLICORES_MAX))
}

pub(crate) fn read_cgroup_cpu_usage_usec(cgroup_dir: &std::path::Path) -> Option<u64> {
    let text = std::fs::read_to_string(cgroup_dir.join("cpu.stat")).ok()?;
    text.lines().find_map(|line| {
        let rest = line.strip_prefix("usage_usec ")?;
        rest.trim().parse::<u64>().ok()
    })
}

fn compute_single_cgroup_cores_free(
    cgroup_dir: &std::path::Path,
    limit_mc: u32,
    state: &mut SamplerState,
    now: std::time::Instant,
) -> u32 {
    let Some(usage_usec) = read_cgroup_cpu_usage_usec(cgroup_dir) else {
        return limit_mc;
    };
    let key = cgroup_dir.to_path_buf();
    let prev = if state.prev_cgroup_cpu.len() < CGROUP_CPU_STATE_ENTRIES_MAX
        || state.prev_cgroup_cpu.contains_key(&key)
    {
        state.prev_cgroup_cpu.insert(key, CgroupCpuSample { at: now, usage_usec })
    } else {
        None
    };
    let Some(prev) = prev else {
        return limit_mc;
    };
    let elapsed_usec = now.saturating_duration_since(prev.at).as_micros();
    if elapsed_usec == 0 {
        return limit_mc;
    }
    let delta_usage = u128::from(usage_usec.saturating_sub(prev.usage_usec));
    let used_mc = delta_usage.saturating_mul(1000) / elapsed_usec;
    let used_bounded = u32::try_from(used_mc).unwrap_or(limit_mc);
    limit_mc.saturating_sub(used_bounded)
}

fn compute_cgroup_cores_free(
    cgroup_root: &std::path::Path,
    cgroup_dir: &std::path::Path,
    state: &mut SamplerState,
    now: std::time::Instant,
) -> Option<u32> {
    let mut current = cgroup_dir;
    let mut min_free: Option<u32> = None;
    for _ in 0..CGROUP_ANCESTOR_DEPTH_MAX {
        if let Some(limit_mc) = parse_cgroup_cpu_max_millicores(current) {
            let free_mc = compute_single_cgroup_cores_free(current, limit_mc, state, now);
            min_free = Some(min_free.map_or(free_mc, |prev| prev.min(free_mc)));
        }
        if current == cgroup_root {
            break;
        }
        let Some(parent) = current.parent() else {
            break;
        };
        if !parent.starts_with(cgroup_root) {
            break;
        }
        current = parent;
    }
    min_free
}

fn is_single_normal_path_component(value: &str) -> bool {
    if value.is_empty() || value.contains('\0') || value.contains('\\') {
        return false;
    }
    let mut components = std::path::Path::new(value).components();
    matches!(components.next(), Some(std::path::Component::Normal(_)))
        && components.next().is_none()
}

fn detect_linux_owner_active(run_root: &std::path::Path) -> Option<bool> {
    let seat_path = run_root.join("systemd").join("seats").join("seat0");
    let seat_text = match std::fs::read_to_string(&seat_path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    let active_session = seat_text
        .lines()
        .find_map(|line| line.strip_prefix("ACTIVE="))
        .map(str::trim)
        .filter(|sid| !sid.is_empty());
    let Some(session_id) = active_session else {
        return Some(false);
    };
    if !is_single_normal_path_component(session_id) {
        return None;
    }
    let session_path = run_root.join("systemd").join("sessions").join(session_id);
    let session_text = match std::fs::read_to_string(session_path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    let mut state_active = false;
    let mut class_user = false;
    let mut remote_yes = false;
    for line in session_text.lines() {
        if let Some(value) = line.strip_prefix("STATE=") {
            state_active = value.trim() == "active";
        } else if let Some(value) = line.strip_prefix("CLASS=") {
            class_user = value.trim() == "user";
        } else if let Some(value) = line.strip_prefix("REMOTE=") {
            remote_yes = value.trim() == "yes";
        }
    }
    Some(state_active && class_user && !remote_yes)
}

async fn macos_sysctl(name: &str) -> Option<String> {
    let output = tokio::time::timeout(
        OWNER_CMD_TIMEOUT,
        tokio::process::Command::new("sysctl")
            .args(["-n", name])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse_macos_memory_stall(text: &str) -> Option<u32> {
    let limits = crate::pressure::Limits::default_for(crate::pressure::Signal::MemoryStall);
    match text.trim() {
        "1" => Some(0),
        "2" => Some(limits.hold()),
        "4" => Some(limits.shed()),
        _ => None,
    }
}

fn parse_macos_load_percent(host_cores: u32, text: &str) -> Option<u32> {
    let load = parse_macos_load1(text)?;
    Some(whole_percent(load * 100.0 / f64::from(host_cores), crate::pressure::LOAD_PERCENT_MAX))
}

async fn macos_pressure(host_cores: u32) -> crate::pressure::Readings {
    let (memory_available, stall, load) = tokio::join!(
        macos_memory_available_mib(),
        macos_sysctl("kern.memorystatus_vm_pressure_level"),
        macos_sysctl("vm.loadavg"),
    );
    let load = load.and_then(|text| parse_macos_load_percent(host_cores, &text));
    [
        (crate::pressure::Signal::MemoryAvailable, memory_available),
        (
            crate::pressure::Signal::MemoryStall,
            stall.and_then(|text| parse_macos_memory_stall(&text)),
        ),
        (crate::pressure::Signal::Load, load),
    ]
    .into_iter()
    .filter_map(|(signal, value)| Some((signal, value?.into())))
    .collect()
}

async fn sample_macos(
    host_cores: u32,
    owner_override: OwnerPresenceOverride,
    gate_idle: bool,
) -> crate::proto::WorkerHeadroomReport {
    assert!(host_cores > 0, "host_cores must be positive");
    let memory_available_mib = macos_memory_available_mib().await;
    let cores_free_millicores = macos_cores_free_millicores(host_cores).await;
    let (root_disk_free_mib, nix_store_disk_free_mib) = tokio::task::spawn_blocking(|| {
        (
            crate::agent::disk_free_mib(std::path::Path::new("/")).ok(),
            crate::agent::disk_free_mib(std::path::Path::new(crate::nix_gc::NIX_STORE)).ok(),
        )
    })
    .await
    .unwrap_or_else(|error| {
        tracing::warn!(%error, "macos disk headroom sampler task failed");
        (None, None)
    });
    let owner_active = match owner_override {
        OwnerPresenceOverride::Fixed(value) => value,
        OwnerPresenceOverride::Auto if gate_idle => Some(true),
        OwnerPresenceOverride::Auto => macos_owner_active().await,
    };
    crate::proto::WorkerHeadroomReport {
        cores_free_millicores,
        memory_available_mib,
        root_disk_free_mib,
        nix_store_disk_free_mib,
        owner_active,
    }
}

async fn macos_memory_available_mib() -> Option<u32> {
    let output = tokio::time::timeout(
        OWNER_CMD_TIMEOUT,
        tokio::process::Command::new("vm_stat")
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_macos_vm_stat_available_mib(&String::from_utf8_lossy(&output.stdout))
}

fn parse_macos_vm_stat_available_mib(text: &str) -> Option<u32> {
    let mut page_size = 4096_u64;
    let mut free_pages = 0_u64;
    let mut inactive_pages = 0_u64;
    let mut speculative_pages = 0_u64;
    let mut saw_any = false;
    for line in text.lines() {
        if let Some(after) = line.split("page size of ").nth(1)
            && let Some(num) = after.split_ascii_whitespace().next()
            && let Ok(parsed) = num.parse::<u64>()
            && parsed > 0
        {
            page_size = parsed;
            continue;
        }
        let parse_pages = |prefix: &str| -> Option<u64> {
            let rest = line.strip_prefix(prefix)?;
            rest.trim().trim_end_matches('.').parse::<u64>().ok()
        };
        if let Some(pages) = parse_pages("Pages free:") {
            free_pages = pages;
            saw_any = true;
        } else if let Some(pages) = parse_pages("Pages inactive:") {
            inactive_pages = pages;
            saw_any = true;
        } else if let Some(pages) = parse_pages("Pages speculative:") {
            speculative_pages = pages;
            saw_any = true;
        }
    }
    if !saw_any {
        return None;
    }
    let bytes = free_pages
        .saturating_add(inactive_pages)
        .saturating_add(speculative_pages)
        .saturating_mul(page_size);
    Some(u32::try_from(bytes / MIB).unwrap_or(MEMORY_MIB_MAX).min(MEMORY_MIB_MAX))
}

async fn macos_cores_free_millicores(host_cores: u32) -> Option<u32> {
    let output = tokio::time::timeout(
        OWNER_CMD_TIMEOUT,
        tokio::process::Command::new("sysctl")
            .args(["-n", "vm.loadavg"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_macos_loadavg_cores_free(host_cores, &String::from_utf8_lossy(&output.stdout))
}

fn parse_macos_load1(text: &str) -> Option<f64> {
    let load1 = text
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .split_ascii_whitespace()
        .next()?
        .parse::<f64>()
        .ok()?;
    (load1.is_finite() && load1 >= 0.0).then_some(load1)
}

fn parse_macos_loadavg_cores_free(host_cores: u32, text: &str) -> Option<u32> {
    let total_mc = host_cores.saturating_mul(1000).min(CORES_MILLICORES_MAX);
    let load1 = parse_macos_load1(text)?;
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "load1 is finite and non-negative and clamped to total_mc"
    )]
    let load_mc = (load1 * 1000.0).round().min(f64::from(total_mc)) as u32;
    Some(total_mc.saturating_sub(load_mc))
}

async fn macos_owner_active() -> Option<bool> {
    let (power, hid) = tokio::join!(
        crate::macos_power::check_power_state(),
        crate::macos_power::ioreg("IOHIDSystem"),
    );
    combine_macos_owner_active(power, hid.as_deref().and_then(parse_macos_hid_owner_active))
}

fn combine_macos_owner_active(
    power: crate::macos_power::MacosPowerState,
    hid_owner_active: Option<bool>,
) -> Option<bool> {
    if power.allows_admission() { hid_owner_active } else { None }
}

fn parse_macos_hid_owner_active(text: &str) -> Option<bool> {
    for line in text.lines() {
        if let Some((_, rhs)) = line.split_once("\"HIDIdleTime\"") {
            let digits = rhs.trim().strip_prefix('=')?.trim();
            let nanos = digits.parse::<u64>().ok()?;
            let idle_secs = nanos / 1_000_000_000;
            return Some(idle_secs < OWNER_IDLE_THRESHOLD_SECS);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    fn unique_temp_dir(label: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("garimpo-headroom-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn linux_headroom_reports_against_tighter_cgroup_memory_and_cpu_limits() {
        let root = unique_temp_dir("cgroup-limit");
        let proc_root = root.join("proc");
        let cgroup_root = root.join("cgroup");
        let run_root = root.join("run");
        std::fs::create_dir_all(proc_root.join("self")).unwrap();
        std::fs::create_dir_all(proc_root.join("pressure")).unwrap();
        std::fs::create_dir_all(cgroup_root.join("kubepods/pod1/worker")).unwrap();
        std::fs::create_dir_all(cgroup_root.join("system.slice/nix-daemon.service")).unwrap();

        std::fs::write(
            proc_root.join("meminfo"),
            "MemTotal:       65536000 kB\nMemAvailable:   49152000 kB\n",
        )
        .unwrap();
        std::fs::write(proc_root.join("stat"), "cpu  1000 0 200 8800 0 0 0 0 0 0\n").unwrap();
        std::fs::write(proc_root.join("loadavg"), "1.00 1.00 1.00 1/200 1234\n").unwrap();
        std::fs::write(
            proc_root.join("pressure/cpu"),
            "some avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
        )
        .unwrap();
        std::fs::write(proc_root.join("self/cgroup"), "0::/kubepods/pod1/worker\n").unwrap();

        let worker_cg = cgroup_root.join("kubepods/pod1/worker");
        std::fs::write(worker_cg.join("memory.max"), format!("{}\n", 4 * 1024 * 1024 * 1024_u64))
            .unwrap();
        std::fs::write(worker_cg.join("memory.current"), format!("{}\n", 1536 * 1024 * 1024_u64))
            .unwrap();
        std::fs::write(
            worker_cg.join("memory.stat"),
            format!("inactive_file {}\n", 512 * 1024 * 1024_u64),
        )
        .unwrap();
        std::fs::write(worker_cg.join("cpu.max"), "600000 100000\n").unwrap();
        std::fs::write(worker_cg.join("cpu.stat"), "usage_usec 1000000\n").unwrap();

        let nix_cg = cgroup_root.join("system.slice/nix-daemon.service");
        std::fs::write(nix_cg.join("memory.max"), format!("{}\n", 8 * 1024 * 1024 * 1024_u64))
            .unwrap();
        std::fs::write(nix_cg.join("memory.current"), format!("{}\n", 7 * 1024 * 1024 * 1024_u64))
            .unwrap();
        std::fs::write(nix_cg.join("cpu.max"), "400000 100000\n").unwrap();
        std::fs::write(nix_cg.join("cpu.stat"), "usage_usec 500000\n").unwrap();

        let mut state = super::SamplerState::default();
        let t0 = std::time::Instant::now();
        let first = super::sample_linux_with_roots(
            16,
            &proc_root,
            &cgroup_root,
            &run_root,
            Some(&nix_cg),
            super::OwnerPresenceOverride::Auto,
            false,
            &mut state,
            t0,
        );
        assert_eq!(first.memory_available_mib, Some(1024));
        assert_eq!(first.cores_free_millicores, Some(4000));
        assert_eq!(first.owner_active, Some(false));

        std::fs::write(proc_root.join("stat"), "cpu  1200 0 300 9500 0 0 0 0 0 0\n").unwrap();
        std::fs::write(worker_cg.join("cpu.stat"), "usage_usec 3000000\n").unwrap();
        std::fs::write(nix_cg.join("cpu.stat"), "usage_usec 2000000\n").unwrap();
        let second = super::sample_linux_with_roots(
            16,
            &proc_root,
            &cgroup_root,
            &run_root,
            Some(&nix_cg),
            super::OwnerPresenceOverride::Auto,
            false,
            &mut state,
            t0 + std::time::Duration::from_secs(1),
        );
        assert_eq!(second.cores_free_millicores, Some(2500));

        std::fs::write(nix_cg.join("memory.current"), format!("{}\n", 1024 * 1024 * 1024_u64))
            .unwrap();
        let third = super::sample_linux_with_roots(
            16,
            &proc_root,
            &cgroup_root,
            &run_root,
            Some(&nix_cg),
            super::OwnerPresenceOverride::Auto,
            false,
            &mut state,
            t0 + std::time::Duration::from_secs(2),
        );
        assert_eq!(third.memory_available_mib, Some(3072));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn linux_owner_active_reads_logind_seat_and_session() {
        let root = unique_temp_dir("logind-owner");
        std::fs::create_dir_all(root.join("systemd/seats")).unwrap();
        std::fs::create_dir_all(root.join("systemd/sessions")).unwrap();

        assert_eq!(super::detect_linux_owner_active(&root), Some(false));

        std::fs::write(root.join("systemd/seats/seat0"), "ACTIVE=3\n").unwrap();
        std::fs::write(
            root.join("systemd/sessions/3"),
            "STATE=active\nCLASS=user\nTYPE=wayland\nREMOTE=no\n",
        )
        .unwrap();
        assert_eq!(super::detect_linux_owner_active(&root), Some(true));

        std::fs::write(
            root.join("systemd/sessions/3"),
            "STATE=online\nCLASS=user\nTYPE=wayland\nREMOTE=no\n",
        )
        .unwrap();
        assert_eq!(super::detect_linux_owner_active(&root), Some(false));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn macos_parsers_extract_available_memory_cores_and_idle() {
        let vm = "\
Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                               10000.
Pages active:                             50000.
Pages inactive:                           20000.
Pages speculative:                         2768.
";
        assert_eq!(super::parse_macos_vm_stat_available_mib(vm), Some(512));
        assert_eq!(super::parse_macos_loadavg_cores_free(8, "{ 2.50 1.80 1.20 }\n"), Some(5500));
        assert_eq!(
            super::parse_macos_hid_owner_active("  \"HIDIdleTime\" = 120000000000\n"),
            Some(true)
        );
        assert_eq!(
            super::parse_macos_hid_owner_active("  \"HIDIdleTime\" = 400000000000\n"),
            Some(false)
        );
    }

    #[test]
    fn linux_cpu_stat_excludes_guest_columns_and_ancestor_cpu_stat_limits_cores() {
        let root = unique_temp_dir("ancestor-cpu-and-guest");
        let proc_root = root.join("proc");
        let cgroup_root = root.join("cgroup");
        let run_root = root.join("run");
        let pod_cg = cgroup_root.join("kubepods/pod1");
        let worker_cg = pod_cg.join("worker");
        std::fs::create_dir_all(proc_root.join("self")).unwrap();
        std::fs::create_dir_all(&worker_cg).unwrap();

        std::fs::write(proc_root.join("stat"), "cpu  1000 0 0 1000 0 0 0 0 500 0\n").unwrap();
        std::fs::write(proc_root.join("self/cgroup"), "0::/kubepods/pod1/worker\n").unwrap();
        std::fs::write(pod_cg.join("cpu.max"), "400000 100000\n").unwrap();
        std::fs::write(pod_cg.join("cpu.stat"), "usage_usec 1000000\n").unwrap();
        std::fs::write(worker_cg.join("cpu.max"), "max 100000\n").unwrap();
        std::fs::write(worker_cg.join("cpu.stat"), "usage_usec 100000\n").unwrap();

        let mut state = super::SamplerState::default();
        let t0 = std::time::Instant::now();
        let _ = super::sample_linux_with_roots(
            8,
            &proc_root,
            &cgroup_root,
            &run_root,
            None,
            super::OwnerPresenceOverride::Auto,
            false,
            &mut state,
            t0,
        );

        std::fs::write(proc_root.join("stat"), "cpu  1500 0 0 1500 0 0 0 0 1000 0\n").unwrap();
        std::fs::write(pod_cg.join("cpu.stat"), "usage_usec 4000000\n").unwrap();
        std::fs::write(worker_cg.join("cpu.stat"), "usage_usec 200000\n").unwrap();
        let second = super::sample_linux_with_roots(
            8,
            &proc_root,
            &cgroup_root,
            &run_root,
            None,
            super::OwnerPresenceOverride::Auto,
            false,
            &mut state,
            t0 + std::time::Duration::from_secs(1),
        );
        assert_eq!(second.cores_free_millicores, Some(1000));

        let mut host_only_state = super::SamplerState::default();
        let _ = super::compute_linux_host_cores_free(8, &proc_root, &mut host_only_state);
        std::fs::write(proc_root.join("stat"), "cpu  2000 0 0 2000 0 0 0 0 1500 0\n").unwrap();
        let host_free = super::compute_linux_host_cores_free(8, &proc_root, &mut host_only_state);
        assert_eq!(host_free, Some(4000));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn linux_owner_active_returns_none_on_non_not_found_io_error() {
        let root = unique_temp_dir("logind-io-error");
        std::fs::create_dir_all(root.join("systemd/seats/seat0")).unwrap();
        assert_eq!(super::detect_linux_owner_active(&root), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_remote_daemon_builds_on_its_own_cpu_limit_but_never_on_more_than_the_node_has() {
        let root = unique_temp_dir("node-cpus");
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(super::read_node_cpus(&root), None);
        std::fs::write(root.join("stat"), "cpu  9 0 9 9\ncpu0 1 0 1 1\ncpu1 1 0 1 1\nctxt 5\n")
            .unwrap();
        assert_eq!(super::read_node_cpus(&root).map(std::num::NonZeroU32::get), Some(2));
        let _ = std::fs::remove_dir_all(&root);

        let cores = |limit: Option<u32>, node_cpus: Option<u32>| {
            let daemon = crate::daemon_observer::DaemonHeadroomSnapshot {
                memory_limit_mib: None,
                memory_used_mib: None,
                memory_available_mib: None,
                cpu_limit_millicores: limit,
                cpu_used_millicores: None,
                cores_free_millicores: None,
            };
            super::daemon_cores(daemon, node_cpus.and_then(std::num::NonZeroU32::new))
                .map(std::num::NonZeroU32::get)
        };
        assert_eq!(cores(Some(18_000), Some(24)), Some(18));
        assert_eq!(cores(Some(18_000), Some(12)), Some(12));
        assert_eq!(cores(Some(18_000), None), Some(18));
        assert_eq!(cores(Some(500), Some(12)), Some(1));
        assert_eq!(cores(None, Some(12)), None);
    }

    #[tokio::test]
    async fn remote_daemon_headroom_clamps_to_tightest_of_node_worker_and_daemon() {
        use tokio::io::AsyncWriteExt as _;

        let mut report = crate::proto::WorkerHeadroomReport {
            cores_free_millicores: Some(8_000),
            memory_available_mib: Some(12_288),
            root_disk_free_mib: Some(10_000),
            nix_store_disk_free_mib: None,
            owner_active: Some(false),
        };
        super::apply_remote_daemon_headroom(
            &mut report,
            crate::daemon_observer::DaemonHeadroomSnapshot {
                memory_limit_mib: Some(16_384),
                memory_used_mib: Some(13_312),
                memory_available_mib: Some(3_072),
                cpu_limit_millicores: Some(18_000),
                cpu_used_millicores: Some(15_000),
                cores_free_millicores: Some(3_000),
            },
        );
        assert_eq!(report.memory_available_mib, Some(3_072));
        assert_eq!(report.cores_free_millicores, Some(3_000));

        let mut tighter_worker = crate::proto::WorkerHeadroomReport {
            cores_free_millicores: Some(6_000),
            memory_available_mib: Some(10_240),
            root_disk_free_mib: Some(10_000),
            nix_store_disk_free_mib: None,
            owner_active: Some(false),
        };
        super::apply_remote_daemon_headroom(
            &mut tighter_worker,
            crate::daemon_observer::DaemonHeadroomSnapshot {
                memory_limit_mib: Some(16_384),
                memory_used_mib: Some(1_024),
                memory_available_mib: Some(15_360),
                cpu_limit_millicores: Some(18_000),
                cpu_used_millicores: Some(2_000),
                cores_free_millicores: Some(16_000),
            },
        );
        assert_eq!(tighter_worker.memory_available_mib, Some(10_240));
        assert_eq!(tighter_worker.cores_free_millicores, Some(6_000));

        let id = uuid::Uuid::new_v4().as_simple().to_string();
        let dir = std::env::temp_dir().join(format!("hr-obs-{}", &id[..10]));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("obs.sock");
        let listener = tokio::net::UnixListener::bind(&sock).unwrap();
        let payload = serde_json::to_vec(&crate::daemon_observer::ObserverSnapshot {
            version: crate::daemon_observer::PROTOCOL_VERSION,
            instance_id: std::num::NonZeroU64::MIN,
            now_ms: 500,
            headroom: crate::daemon_observer::DaemonHeadroomSnapshot {
                memory_limit_mib: Some(16_384),
                memory_used_mib: Some(16_000),
                memory_available_mib: Some(384),
                cpu_limit_millicores: Some(18_000),
                cpu_used_millicores: Some(17_500),
                cores_free_millicores: Some(500),
            },
            handlers: Vec::new(),
        })
        .unwrap();
        let server = tokio::spawn(async move {
            if let Ok((mut conn, _)) = listener.accept().await {
                let _ = conn.write_all(&payload).await;
            }
        });
        let sampler =
            super::HeadroomSampler::new(8, true, None, None).with_nix_daemon_observer(Some(sock));
        assert_eq!(sampler.remote_daemon_cores(), None);
        let result = sampler.sample(None).await.unwrap();
        server.await.unwrap();
        assert!(result.memory_available_mib.unwrap() <= 384);
        assert!(result.cores_free_millicores.unwrap() <= 500);
        let daemon_cores = sampler.remote_daemon_cores();
        assert!(daemon_cores.is_some_and(|cores| cores.get() <= 18));
        assert!(sampler.sample(None).await.is_some(), "the observer is gone");
        assert_eq!(sampler.remote_daemon_cores(), daemon_cores, "a limit outlives one lost query");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_sampler_reports_the_memory_limit_of_the_daemon_it_last_reached() {
        use tokio::io::AsyncWriteExt as _;

        let own_daemon = super::HeadroomSampler::new(8, true, None, None);
        assert_eq!(own_daemon.nix_daemon_memory(), None, "no observer, so no limit to report");

        let id = uuid::Uuid::new_v4().as_simple().to_string();
        let dir = std::env::temp_dir().join(format!("hr-lim-{}", &id[..10]));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("obs.sock");
        let sampler = super::HeadroomSampler::new(8, true, None, None)
            .with_nix_daemon_observer(Some(sock.clone()));
        let report = |limit| Some(crate::proto::NixDaemonMemoryReport { limit: Some(limit) });
        let reported = |mib| report(crate::proto::nix_daemon_memory_report::Limit::LimitMib(mib));

        sampler.sample(None).await.unwrap();
        assert_eq!(
            sampler.nix_daemon_memory(),
            report(crate::proto::nix_daemon_memory_report::Limit::Unreadable(())),
            "it can't say that there is none"
        );
        assert_eq!(sampler.nix_daemon_limit_mib(), None);

        for (limit, expected) in [
            (Some(10_240), reported(10_240)),
            (Some(100), reported(512)),
            (None, None),
            (Some(10_240), reported(10_240)),
        ] {
            let listener = tokio::net::UnixListener::bind(&sock).unwrap();
            let payload = serde_json::to_vec(&crate::daemon_observer::ObserverSnapshot {
                version: crate::daemon_observer::PROTOCOL_VERSION,
                instance_id: std::num::NonZeroU64::MIN,
                now_ms: 500,
                headroom: crate::daemon_observer::DaemonHeadroomSnapshot {
                    memory_limit_mib: limit,
                    memory_used_mib: None,
                    memory_available_mib: None,
                    cpu_limit_millicores: None,
                    cpu_used_millicores: None,
                    cores_free_millicores: None,
                },
                handlers: Vec::new(),
            })
            .unwrap();
            let server = tokio::spawn(async move {
                let (mut connection, _) = listener.accept().await.unwrap();
                connection.write_all(&payload).await.unwrap();
            });
            sampler.sample(None).await.unwrap();
            server.await.unwrap();
            std::fs::remove_file(&sock).unwrap();
            assert_eq!(sampler.nix_daemon_memory(), expected);
        }

        sampler.sample(None).await.unwrap();
        assert_eq!(
            sampler.nix_daemon_memory(),
            reported(10_240),
            "a daemon that restarts still has its limit"
        );
        assert_eq!(sampler.nix_daemon_limit_mib(), Some(10_240));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_owners_cpu_stall_leaves_out_the_slices_that_hold_ci_and_the_nodes_does_not() {
        let dir = std::env::temp_dir().join(format!("garimpo-pressure-{}", std::process::id()));
        let (proc_root, cgroup_root) = (dir.join("proc"), dir.join("cgroup"));
        std::fs::create_dir_all(proc_root.join("pressure")).unwrap();
        std::fs::create_dir_all(proc_root.join("self")).unwrap();
        let stall = |some: u32, full: u32| {
            format!(
                "some avg10={some}.00 avg60=0.00 avg300=0.00 total=1\n\
                 full avg10={full}.00 avg60=0.00 avg300=0.00 total=1\n"
            )
        };
        std::fs::write(proc_root.join("meminfo"), "MemAvailable:    4194304 kB\n").unwrap();
        std::fs::write(proc_root.join("self/cgroup"), "0::/garimpo.slice/w.service\n").unwrap();
        for (name, some, full) in [("cpu", 95, 0), ("memory", 30, 7), ("io", 60, 25)] {
            std::fs::write(proc_root.join("pressure").join(name), stall(some, full)).unwrap();
        }
        for (slice, some) in [("user.slice", 12), ("system.slice", 70), ("garimpo.slice", 99)] {
            std::fs::create_dir_all(cgroup_root.join(slice).join("w.service")).unwrap();
            std::fs::write(cgroup_root.join(slice).join("cpu.pressure"), stall(some, 0)).unwrap();
        }
        let node = crate::headroom::linux_pressure(&proc_root);
        assert_eq!(node[&crate::pressure::Signal::CpuStall].value, 95, "a node counts CI too");
        assert_eq!(node[&crate::pressure::Signal::MemoryStall].value, 7);
        assert_eq!(node[&crate::pressure::Signal::IoStall].value, 25);
        assert_eq!(node[&crate::pressure::Signal::MemoryAvailable].value, 4_096);
        let owner = |cgroup_root: &std::path::Path, daemon: Option<&std::path::Path>| {
            let own = crate::headroom::resolve_own_cgroup(&proc_root, cgroup_root);
            crate::headroom::linux_owner_cpu_stall(own.as_deref(), cgroup_root, daemon)
        };
        assert_eq!(owner(&cgroup_root, None), Some(70));
        let host_daemon = cgroup_root.join("system.slice/nix-daemon.service");
        assert_eq!(owner(&cgroup_root, Some(&host_daemon)), Some(12));
        assert_eq!(owner(&dir.join("a-pod-has-no-slices"), None), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_fuller_disk_of_the_store_and_the_state_directory_counts() {
        let state_dir = std::path::Path::new("/var/lib/garimpo-worker");
        let fuller = |store: Option<u64>, state: Option<u64>| {
            let disk = crate::headroom::fuller_disk(state_dir, |path| {
                let used = if path == state_dir { state } else { store };
                let used = used.ok_or(std::io::ErrorKind::NotFound)?;
                Ok(crate::nix_gc::DiskUsage::from_counts(used, 100 - used))
            })?;
            Some((disk.value, disk.path?.to_str()?.to_owned()))
        };
        let disk = |used, path: &str| Some((used, path.to_owned()));
        assert_eq!(fuller(Some(83), Some(40)), disk(83, "/nix/store"));
        assert_eq!(fuller(Some(40), Some(83)), disk(83, "/var/lib/garimpo-worker"));
        assert_eq!(fuller(Some(65), Some(65)), disk(65, "/nix/store"));
        assert_eq!(fuller(None, Some(65)), disk(65, "/var/lib/garimpo-worker"));
        assert_eq!(fuller(None, None), None);
    }

    #[test]
    fn macos_pressure_level_and_load_become_percentages() {
        let limits = crate::pressure::Limits::default_for(crate::pressure::Signal::MemoryStall);
        assert_eq!(crate::headroom::parse_macos_memory_stall("1\n"), Some(0));
        assert_eq!(crate::headroom::parse_macos_memory_stall("2\n"), Some(limits.hold()));
        assert_eq!(crate::headroom::parse_macos_memory_stall("4\n"), Some(limits.shed()));
        assert_eq!(crate::headroom::parse_macos_memory_stall("3\n"), None);
        let load = crate::headroom::parse_macos_load_percent(8, "{ 12.00 3.00 2.00 }\n");
        assert_eq!(load, Some(150));
    }

    #[test]
    fn workstation_io_stall_ignores_user_slice_io_uring_and_tracks_ci_cgroups() {
        let dir = unique_temp_dir("ci-io-stall");
        let (proc_root, cgroup_root) = (dir.join("proc"), dir.join("cgroup"));
        let worker_cg = cgroup_root.join("garimpo.slice/w.service");
        let nix_cg = cgroup_root.join("system.slice/nix-daemon.service");
        let user_slice = cgroup_root.join("user.slice");
        std::fs::create_dir_all(proc_root.join("pressure")).unwrap();
        std::fs::create_dir_all(proc_root.join("self")).unwrap();
        std::fs::create_dir_all(&worker_cg).unwrap();
        std::fs::create_dir_all(&nix_cg).unwrap();
        std::fs::create_dir_all(&user_slice).unwrap();

        let psi = |some: u32, full: u32| {
            format!(
                "some avg10={some}.00 avg60=0.00 avg300=0.00 total=1\n\
                 full avg10={full}.00 avg60=0.00 avg300=0.00 total=1\n"
            )
        };
        std::fs::write(proc_root.join("self/cgroup"), "0::/garimpo.slice/w.service\n").unwrap();
        std::fs::write(proc_root.join("pressure/io"), psi(90, 88)).unwrap();
        std::fs::write(user_slice.join("io.pressure"), psi(90, 88)).unwrap();
        std::fs::write(worker_cg.join("io.pressure"), psi(0, 0)).unwrap();
        std::fs::write(nix_cg.join("io.pressure"), psi(0, 0)).unwrap();

        let sample = |daemon: Option<&std::path::Path>| {
            let mut readings = super::linux_pressure(&proc_root);
            super::apply_linux_cgroup_stalls(&mut readings, &proc_root, &cgroup_root, daemon);
            readings
        };

        let baseline = super::linux_pressure(&proc_root);
        assert_eq!(baseline[&crate::pressure::Signal::IoStall].value, 88);

        let idle_ci = sample(Some(&nix_cg));
        assert_eq!(idle_ci[&crate::pressure::Signal::IoStall].value, 0);
        let mut watch = crate::pressure::Watch::new(crate::pressure::Thresholds::default());
        let t0 = tokio::time::Instant::now();
        assert_eq!(watch.see(t0, &idle_ci, false), None);
        assert_eq!(watch.hold(), None);

        std::fs::write(worker_cg.join("io.pressure"), psi(30, 25)).unwrap();
        let worker_busy = sample(Some(&nix_cg));
        assert_eq!(worker_busy[&crate::pressure::Signal::IoStall].value, 25);
        assert_eq!(watch.see(t0 + crate::pressure::CHECK_EVERY, &worker_busy, false), None);
        assert!(watch.hold().is_some());

        std::fs::write(nix_cg.join("io.pressure"), psi(50, 45)).unwrap();
        let nix_saturated = sample(Some(&nix_cg));
        assert_eq!(nix_saturated[&crate::pressure::Signal::IoStall].value, 45);
        let t2 = t0 + crate::pressure::CHECK_EVERY * 2;
        assert_eq!(watch.see(t2, &nix_saturated, false), None);
        let t3 = t0 + crate::pressure::CHECK_EVERY * 3;
        assert!(watch.see(t3, &nix_saturated, false).is_some());

        std::fs::write(worker_cg.join("io.pressure"), psi(0, 0)).unwrap();
        std::fs::write(nix_cg.join("io.pressure"), psi(0, 0)).unwrap();
        let calm = sample(Some(&nix_cg));
        let t4 = t0 + crate::pressure::CHECK_EVERY * 4;
        assert_eq!(watch.see(t4, &calm, false), None);
        assert!(watch.hold().is_some());
        assert_eq!(watch.see(t4 + crate::pressure::RESUME_AFTER, &calm, false), None);
        assert_eq!(watch.hold(), None);

        std::fs::remove_file(nix_cg.join("io.pressure")).unwrap();
        std::fs::write(worker_cg.join("io.pressure"), psi(35, 30)).unwrap();
        let only_worker = sample(Some(&nix_cg));
        assert_eq!(only_worker[&crate::pressure::Signal::IoStall].value, 30);

        std::fs::remove_file(worker_cg.join("io.pressure")).unwrap();
        std::fs::write(nix_cg.join("io.pressure"), psi(40, 35)).unwrap();
        let only_nix = sample(Some(&nix_cg));
        assert_eq!(only_nix[&crate::pressure::Signal::IoStall].value, 35);

        std::fs::remove_file(nix_cg.join("io.pressure")).unwrap();
        let fallback = sample(Some(&nix_cg));
        assert_eq!(fallback[&crate::pressure::Signal::IoStall].value, 88);

        let no_cgroup_v2 = super::linux_pressure(&proc_root);
        let mut fallback_no_cg = no_cgroup_v2;
        super::apply_linux_cgroup_stalls(
            &mut fallback_no_cg,
            &proc_root,
            &dir.join("missing-cgroup-v2"),
            None,
        );
        assert_eq!(fallback_no_cg[&crate::pressure::Signal::IoStall].value, 88);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn workstation_io_stall_tracks_garimpo_worker_slice_and_batch_units_but_not_user_slice() {
        let dir = unique_temp_dir("ci-slice-io-stall");
        let (proc_root, cgroup_root) = (dir.join("proc"), dir.join("cgroup"));
        let slice_cg = cgroup_root.join("garimpo.slice/garimpo-worker.slice");
        let worker_cg = slice_cg.join("garimpo-worker.service");
        let nix_cg = slice_cg.join("garimpo-nix-daemon.service");
        let batch_cg = slice_cg.join("garimpo-batch.service");
        let batch_images_cg = slice_cg.join("garimpo-batch-images.service");
        let user_parent = cgroup_root.join("user.slice/user-1000.slice");
        let user_scope = user_parent.join("session-1.scope");
        for path in [
            proc_root.join("pressure"),
            proc_root.join("self"),
            worker_cg.clone(),
            nix_cg.clone(),
            batch_cg.clone(),
            batch_images_cg.clone(),
            user_scope.clone(),
        ] {
            std::fs::create_dir_all(path).unwrap();
        }

        let psi = |some: u32, full: u32| {
            format!(
                "some avg10={some}.00 avg60=0.00 avg300=0.00 total=1\n\
                 full avg10={full}.00 avg60=0.00 avg300=0.00 total=1\n"
            )
        };
        std::fs::write(
            proc_root.join("self/cgroup"),
            "0::/garimpo.slice/garimpo-worker.slice/garimpo-worker.service\n",
        )
        .unwrap();
        std::fs::write(proc_root.join("pressure/io"), psi(90, 88)).unwrap();
        std::fs::write(user_parent.join("io.pressure"), psi(90, 88)).unwrap();
        std::fs::write(slice_cg.join("io.pressure"), psi(0, 0)).unwrap();
        std::fs::write(worker_cg.join("io.pressure"), psi(0, 0)).unwrap();
        std::fs::write(nix_cg.join("io.pressure"), psi(0, 0)).unwrap();
        std::fs::write(batch_cg.join("io.pressure"), psi(0, 0)).unwrap();
        std::fs::write(batch_images_cg.join("io.pressure"), psi(0, 0)).unwrap();

        let sample = || {
            let mut readings = super::linux_pressure(&proc_root);
            super::apply_linux_cgroup_stalls(
                &mut readings,
                &proc_root,
                &cgroup_root,
                Some(&nix_cg),
            );
            readings[&crate::pressure::Signal::IoStall].value
        };

        assert_eq!(sample(), 0);

        std::fs::write(batch_cg.join("io.pressure"), psi(55, 45)).unwrap();
        assert_eq!(sample(), 45);

        std::fs::write(batch_cg.join("io.pressure"), psi(0, 0)).unwrap();
        std::fs::write(batch_images_cg.join("io.pressure"), psi(35, 30)).unwrap();
        assert_eq!(sample(), 30);

        std::fs::write(batch_images_cg.join("io.pressure"), psi(0, 0)).unwrap();
        std::fs::write(slice_cg.join("io.pressure"), psi(30, 25)).unwrap();
        assert_eq!(sample(), 25);

        std::fs::write(
            proc_root.join("self/cgroup"),
            "0::/user.slice/user-1000.slice/session-1.scope\n",
        )
        .unwrap();
        std::fs::write(user_scope.join("io.pressure"), psi(0, 0)).unwrap();
        let mut user_readings = super::linux_pressure(&proc_root);
        super::apply_linux_cgroup_stalls(&mut user_readings, &proc_root, &cgroup_root, None);
        assert_eq!(user_readings[&crate::pressure::Signal::IoStall].value, 0);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn macos_owner_active_treats_dark_wake_as_unavailable_not_away() {
        let idle_hid = "  |   \"HIDIdleTime\" = 900000000000\n";
        let active_hid = "  |   \"HIDIdleTime\" = 10000000000\n";
        let hid_away = super::parse_macos_hid_owner_active(idle_hid);
        let hid_present = super::parse_macos_hid_owner_active(active_hid);
        assert_eq!(hid_away, Some(false));
        assert_eq!(hid_present, Some(true));

        assert_eq!(
            super::combine_macos_owner_active(
                crate::macos_power::MacosPowerState::FullWake,
                hid_away
            ),
            Some(false)
        );
        assert_eq!(
            super::combine_macos_owner_active(
                crate::macos_power::MacosPowerState::FullWake,
                hid_present
            ),
            Some(true)
        );
        for non_wake in [
            crate::macos_power::MacosPowerState::DarkWake,
            crate::macos_power::MacosPowerState::Sleeping,
            crate::macos_power::MacosPowerState::Unknown,
        ] {
            assert_eq!(super::combine_macos_owner_active(non_wake, hid_away), None, "{non_wake:?}");
            assert_eq!(
                super::combine_macos_owner_active(non_wake, hid_present),
                None,
                "{non_wake:?}"
            );
        }
    }
}
