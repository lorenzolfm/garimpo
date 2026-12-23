pub(crate) const MIB: u64 = 1024 * 1024;
pub(crate) const PEAK_MEMORY_MIB_MAX: u32 = 1_048_576;
pub(crate) const CPU_TIME_MS_MAX: u64 = 5_529_600_000;
const CPU_CORES_MILLICORES_MAX: u32 = 256_000;
const WALL_TIME_MS_MAX: u64 = 172_800_000;

const FIRST_SAMPLE_DELAY: std::time::Duration = std::time::Duration::from_millis(30);
const LINUX_SAMPLE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(150);
const MACOS_SAMPLE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);
pub(crate) const TRACKED_PIDS_MAX: usize = 4_096;
const TRACKED_TASKS_PER_PID_MAX: usize = 4_096;
const TRACKED_CGROUPS_MAX: usize = 256;
pub(crate) const PROC_SCAN_ENTRIES_MAX: usize = 65_536;
const MACOS_PS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

const _: () = assert!(PEAK_MEMORY_MIB_MAX > 0);
const _: () = assert!(CPU_TIME_MS_MAX > 0);
const _: () = assert!(CPU_CORES_MILLICORES_MAX > 0);
const _: () = assert!(WALL_TIME_MS_MAX > 0);
const _: () = assert!(TRACKED_PIDS_MAX > 0);
const _: () = assert!(TRACKED_TASKS_PER_PID_MAX > 0);
const _: () = assert!(TRACKED_CGROUPS_MAX > 0);
const _: () = assert!(PROC_SCAN_ENTRIES_MAX > 0);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MeasuredResources {
    pub peak_memory_mib: Option<u32>,
    pub cpu_time_ms: Option<u64>,
    pub cpu_cores_millicores: Option<u32>,
    pub wall_time_ms: Option<u64>,
}

impl MeasuredResources {
    #[must_use]
    pub fn to_proto(self) -> Option<crate::proto::JobResourceUsage> {
        if self.peak_memory_mib.is_none()
            && self.cpu_time_ms.is_none()
            && self.cpu_cores_millicores.is_none()
            && self.wall_time_ms.is_none()
        {
            return None;
        }
        assert!(self.peak_memory_mib.is_none_or(|v| v > 0 && v <= PEAK_MEMORY_MIB_MAX));
        assert!(self.cpu_time_ms.is_none_or(|v| v > 0 && v <= CPU_TIME_MS_MAX));
        assert!(self.cpu_cores_millicores.is_none_or(|v| v > 0 && v <= CPU_CORES_MILLICORES_MAX));
        assert!(self.wall_time_ms.is_none_or(|v| v > 0 && v <= WALL_TIME_MS_MAX));
        Some(crate::proto::JobResourceUsage {
            peak_memory_mib: self.peak_memory_mib,
            cpu_time_ms: self.cpu_time_ms,
            cpu_cores_millicores: self.cpu_cores_millicores,
            wall_time_ms: self.wall_time_ms,
        })
    }

    #[must_use]
    pub fn from_raw(
        peak_memory_bytes: Option<u64>,
        cpu_time_usec: Option<u64>,
        wall_duration: std::time::Duration,
    ) -> Self {
        let wall_time_ms = u64::try_from(wall_duration.as_millis())
            .unwrap_or(WALL_TIME_MS_MAX)
            .clamp(1, WALL_TIME_MS_MAX);
        let peak_memory_mib = peak_memory_bytes.filter(|&bytes| bytes > 0).map(|bytes| {
            let mib = bytes.div_ceil(MIB).max(1);
            u32::try_from(mib).unwrap_or(PEAK_MEMORY_MIB_MAX).min(PEAK_MEMORY_MIB_MAX)
        });
        let cpu_time_ms = cpu_time_usec
            .filter(|&usec| usec > 0)
            .map(|usec| usec.div_ceil(1_000).clamp(1, CPU_TIME_MS_MAX));
        let cpu_cores_millicores = cpu_time_ms.map(|cpu_ms| {
            let scaled =
                u128::from(cpu_ms).saturating_mul(1_000).div_ceil(u128::from(wall_time_ms));
            u32::try_from(scaled)
                .unwrap_or(CPU_CORES_MILLICORES_MAX)
                .clamp(1, CPU_CORES_MILLICORES_MAX)
        });
        Self {
            peak_memory_mib,
            cpu_time_ms,
            cpu_cores_millicores,
            wall_time_ms: Some(wall_time_ms),
        }
    }
}

#[derive(Debug, Clone)]
pub enum MeasureTarget {
    ProcessTree,
    NixBuild { nix_daemon_cgroup: Option<std::path::PathBuf> },
    NixBuildObserver(crate::daemon_observer::NixBuildObserverTarget),
}

#[derive(Debug, Clone)]
enum LocalMeasureTarget {
    ProcessTree,
    NixBuild { nix_daemon_cgroup: Option<std::path::PathBuf> },
}

impl MeasureTarget {
    #[must_use]
    pub(crate) fn observed_drvs(
        &self,
    ) -> Option<std::sync::Arc<std::sync::Mutex<crate::daemon_observer::ObservedDrvSet>>> {
        match self {
            Self::NixBuildObserver(obs) => Some(std::sync::Arc::clone(&obs.observed_drvs)),
            Self::ProcessTree | Self::NixBuild { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn uses_remote_observer(&self) -> bool {
        matches!(self, Self::NixBuildObserver(_))
    }
}

pub struct ResourceSampler {
    stop: tokio_util::sync::CancellationToken,
    started: std::time::Instant,
    handle: tokio::task::JoinHandle<SampleTotals>,
}

#[derive(Debug, Default, Clone, Copy)]
struct SampleTotals {
    peak_memory_bytes: Option<u64>,
    cpu_time_usec: Option<u64>,
}

impl ResourceSampler {
    #[must_use]
    pub fn start(root_pid: u32, target: MeasureTarget) -> Self {
        assert!(root_pid > 0, "ResourceSampler requires a positive root PID");
        let stop = tokio_util::sync::CancellationToken::new();
        let started = std::time::Instant::now();
        let child_stop = stop.clone();
        let handle = tokio::spawn(async move { run_sampler(root_pid, target, child_stop).await });
        Self { stop, started, handle }
    }

    pub async fn finish(self) -> MeasuredResources {
        let elapsed = self.started.elapsed();
        self.stop.cancel();
        let totals = match self.handle.await {
            Ok(totals) => totals,
            Err(error) => {
                tracing::warn!(%error, "resource sampler task failed");
                SampleTotals::default()
            },
        };
        MeasuredResources::from_raw(totals.peak_memory_bytes, totals.cpu_time_usec, elapsed)
    }

    pub async fn stop(self) {
        self.stop.cancel();
        if let Err(error) = self.handle.await {
            tracing::debug!(%error, "resource sampler task failed while stopping");
        }
    }
}

async fn run_sampler(
    root_pid: u32,
    target: MeasureTarget,
    stop: tokio_util::sync::CancellationToken,
) -> SampleTotals {
    let local_target = match target {
        MeasureTarget::NixBuildObserver(obs) => {
            return run_observer_nix_sampler(obs, stop).await;
        },
        MeasureTarget::ProcessTree => LocalMeasureTarget::ProcessTree,
        MeasureTarget::NixBuild { nix_daemon_cgroup } => {
            LocalMeasureTarget::NixBuild { nix_daemon_cgroup }
        },
    };
    if cfg!(target_os = "macos") {
        run_macos_sampler(root_pid, local_target, stop).await
    } else {
        run_linux_sampler(root_pid, local_target, stop).await
    }
}

#[derive(Default)]
struct LinuxAccumulator {
    handler_pid: Option<u32>,
    tracked_cgroups: std::collections::BTreeMap<std::path::PathBuf, CgroupAcc>,
    peak_concurrent_cgroup_memory_bytes: u64,
    seen_pids_self_ticks: std::collections::BTreeMap<(u32, u64), u64>,
    peak_tree_inclusive_ticks: u64,
    peak_tree_rss_bytes: u64,
    saw_target_process: bool,
}

#[derive(Default, Clone, Copy)]
struct CgroupAcc {
    peak_memory_bytes: u64,
    max_cpu_usec: u64,
}

impl LinuxAccumulator {
    fn sample_once(
        &mut self,
        root_pid: u32,
        target: &LocalMeasureTarget,
        proc_root: &std::path::Path,
        cgroup_root: &std::path::Path,
        page_size: u64,
    ) {
        let roots: Vec<u32> = match target {
            LocalMeasureTarget::ProcessTree => vec![root_pid],
            LocalMeasureTarget::NixBuild { nix_daemon_cgroup } => {
                if self.handler_pid.is_none() {
                    self.handler_pid = find_nix_daemon_handler_pid(
                        proc_root,
                        nix_daemon_cgroup.as_deref(),
                        root_pid,
                    );
                }
                match self.handler_pid {
                    Some(handler) => vec![handler],
                    None => return,
                }
            },
        };

        let pids = collect_linux_descendants(proc_root, &roots);
        if pids.is_empty() {
            return;
        }
        self.saw_target_process = true;

        let mut snapshot_rss_bytes = 0_u64;
        let mut snapshot_inclusive_ticks = 0_u64;
        let mut discovered_cgroups = std::collections::BTreeSet::new();

        for &pid in &pids {
            if let Some(stat) = read_linux_proc_stat(proc_root, pid) {
                let self_ticks = stat.utime.saturating_add(stat.stime);
                let inclusive = self_ticks.saturating_add(stat.cutime).saturating_add(stat.cstime);
                snapshot_inclusive_ticks = snapshot_inclusive_ticks.saturating_add(inclusive);
                let key = (pid, stat.starttime);
                if self.seen_pids_self_ticks.len() < TRACKED_PIDS_MAX
                    || self.seen_pids_self_ticks.contains_key(&key)
                {
                    let entry = self.seen_pids_self_ticks.entry(key).or_insert(0);
                    *entry = (*entry).max(self_ticks);
                }
                let rss_from_stat = stat.rss_pages.saturating_mul(page_size);
                let (vm_rss, vm_hwm) = read_linux_proc_status_mem(proc_root, pid);
                let proc_rss = vm_rss.unwrap_or(rss_from_stat);
                snapshot_rss_bytes = snapshot_rss_bytes.saturating_add(proc_rss);
                if let Some(hwm) = vm_hwm {
                    self.peak_tree_rss_bytes = self.peak_tree_rss_bytes.max(hwm);
                }
            }
            if matches!(target, LocalMeasureTarget::NixBuild { .. })
                && let Some(cg_path) = find_nix_build_cgroup_for_pid(proc_root, cgroup_root, pid)
            {
                discovered_cgroups.insert(cg_path);
            }
        }

        self.peak_tree_rss_bytes = self.peak_tree_rss_bytes.max(snapshot_rss_bytes);
        self.peak_tree_inclusive_ticks =
            self.peak_tree_inclusive_ticks.max(snapshot_inclusive_ticks);

        let mut concurrent_cgroup_mem = 0_u64;
        for cg_path in discovered_cgroups {
            if let Some(current_mem) = read_cgroup_current_memory(&cg_path) {
                concurrent_cgroup_mem = concurrent_cgroup_mem.saturating_add(current_mem);
            }
            if self.tracked_cgroups.len() < TRACKED_CGROUPS_MAX
                || self.tracked_cgroups.contains_key(&cg_path)
            {
                self.tracked_cgroups.entry(cg_path).or_default();
            }
        }
        self.peak_concurrent_cgroup_memory_bytes =
            self.peak_concurrent_cgroup_memory_bytes.max(concurrent_cgroup_mem);

        for (cg_path, acc) in &mut self.tracked_cgroups {
            if let Some(mem) = read_cgroup_peak_or_current_memory(cg_path) {
                acc.peak_memory_bytes = acc.peak_memory_bytes.max(mem);
            }
            if let Some(cpu) = read_cgroup_cpu_usage_usec(cg_path) {
                acc.max_cpu_usec = acc.max_cpu_usec.max(cpu);
            }
        }
    }

    fn totals(&self, ticks_per_sec: u64) -> SampleTotals {
        if !self.saw_target_process && self.tracked_cgroups.is_empty() {
            return SampleTotals::default();
        }
        let max_single_cgroup_mem =
            self.tracked_cgroups.values().map(|c| c.peak_memory_bytes).max().unwrap_or(0);
        let cgroup_peak_mem =
            Some(max_single_cgroup_mem.max(self.peak_concurrent_cgroup_memory_bytes))
                .filter(|&v| v > 0);
        let cgroup_cpu_usec: Option<u64> = (!self.tracked_cgroups.is_empty())
            .then(|| {
                self.tracked_cgroups
                    .values()
                    .fold(0_u64, |sum, c| sum.saturating_add(c.max_cpu_usec))
            })
            .filter(|&v| v > 0);

        let proc_peak_mem = (self.peak_tree_rss_bytes > 0).then_some(self.peak_tree_rss_bytes);
        let sum_seen_ticks =
            self.seen_pids_self_ticks.values().fold(0_u64, |sum, &ticks| sum.saturating_add(ticks));
        let best_ticks = self.peak_tree_inclusive_ticks.max(sum_seen_ticks);
        let proc_cpu_usec = (best_ticks > 0 && ticks_per_sec > 0).then(|| {
            let scaled =
                u128::from(best_ticks).saturating_mul(1_000_000) / u128::from(ticks_per_sec);
            u64::try_from(scaled).unwrap_or(u64::MAX)
        });

        let peak_memory_bytes = match (cgroup_peak_mem, proc_peak_mem) {
            (Some(cg), Some(proc_mem)) => Some(cg.max(proc_mem)),
            (Some(cg), None) => Some(cg),
            (None, Some(proc_mem)) => Some(proc_mem),
            (None, None) => None,
        };
        let cpu_time_usec = cgroup_cpu_usec.or(proc_cpu_usec);

        SampleTotals { peak_memory_bytes, cpu_time_usec }
    }
}

async fn sample_linux_blocking(
    mut acc: LinuxAccumulator,
    root_pid: u32,
    target: LocalMeasureTarget,
    page_size: u64,
) -> LinuxAccumulator {
    match tokio::task::spawn_blocking(move || {
        acc.sample_once(
            root_pid,
            &target,
            std::path::Path::new("/proc"),
            std::path::Path::new("/sys/fs/cgroup"),
            page_size,
        );
        acc
    })
    .await
    {
        Ok(updated) => updated,
        Err(error) => {
            tracing::warn!(%error, "linux resource sample blocking task failed");
            LinuxAccumulator::default()
        },
    }
}

async fn run_linux_sampler(
    root_pid: u32,
    target: LocalMeasureTarget,
    stop: tokio_util::sync::CancellationToken,
) -> SampleTotals {
    let page_size = u64::try_from(rustix::param::page_size()).unwrap_or(4096);
    let ticks_per_sec = rustix::param::clock_ticks_per_second().max(1);
    let mut acc = LinuxAccumulator::default();

    let mut delay = FIRST_SAMPLE_DELAY;
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => {
                acc = sample_linux_blocking(acc, root_pid, target.clone(), page_size).await;
                break;
            },
            () = tokio::time::sleep(delay) => {
                acc = sample_linux_blocking(acc, root_pid, target.clone(), page_size).await;
                delay = LINUX_SAMPLE_INTERVAL;
            },
        }
    }
    acc.totals(ticks_per_sec)
}

async fn run_observer_nix_sampler(
    obs: crate::daemon_observer::NixBuildObserverTarget,
    stop: tokio_util::sync::CancellationToken,
) -> SampleTotals {
    let started = std::time::Instant::now();
    let mut session = crate::daemon_observer::NixBuildObserverSession::default();

    let baseline = tokio::select! {
        biased;
        () = stop.cancelled() => None,
        result = crate::daemon_observer::fetch_snapshot(
            &obs.socket_path,
            crate::daemon_observer::OBSERVER_QUERY_TIMEOUT,
        ) => Some(result),
    };
    match baseline {
        Some(Ok(snapshot)) => {
            session.record_baseline(&snapshot);
            session.record_poll(snapshot);
        },
        Some(Err(error)) => {
            tracing::debug!(
                socket = %obs.socket_path.display(),
                ?error,
                "nix-daemon observer baseline query failed"
            );
            session.record_poll_error(error);
        },
        None => {},
    }

    if !stop.is_cancelled() {
        let mut interval = tokio::time::interval(crate::daemon_observer::OBSERVER_POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => break,
                _ = interval.tick() => {
                    let polled = tokio::select! {
                        biased;
                        () = stop.cancelled() => break,
                        result = crate::daemon_observer::fetch_snapshot(
                            &obs.socket_path,
                            crate::daemon_observer::OBSERVER_QUERY_TIMEOUT,
                        ) => result,
                    };
                    match polled {
                        Ok(snapshot) => session.record_poll(snapshot),
                        Err(error) => {
                            tracing::debug!(
                                socket = %obs.socket_path.display(),
                                ?error,
                                "nix-daemon observer poll failed"
                            );
                            session.record_poll_error(error);
                        },
                    }
                },
            }
        }
    }

    if !session.last_poll_timed_out() {
        match crate::daemon_observer::fetch_snapshot(
            &obs.socket_path,
            crate::daemon_observer::OBSERVER_FAST_QUERY_TIMEOUT,
        )
        .await
        {
            Ok(snapshot) => session.record_poll(snapshot),
            Err(error) => {
                tracing::debug!(
                    socket = %obs.socket_path.display(),
                    ?error,
                    "nix-daemon observer final query failed"
                );
            },
        }
    }

    let observed_drvs = {
        let guard = obs.observed_drvs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.snapshot()
    };
    let (peak_memory_bytes, cpu_time_usec) =
        session.match_totals(&obs.primary_drv, &observed_drvs, started.elapsed());
    SampleTotals { peak_memory_bytes, cpu_time_usec }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct LinuxProcStat {
    pub(crate) ppid: u32,
    pub(crate) utime: u64,
    pub(crate) stime: u64,
    pub(crate) cutime: u64,
    pub(crate) cstime: u64,
    pub(crate) starttime: u64,
    pub(crate) rss_pages: u64,
}

pub(crate) fn read_linux_proc_stat(proc_root: &std::path::Path, pid: u32) -> Option<LinuxProcStat> {
    let text = std::fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?;
    parse_linux_proc_stat(&text)
}

pub(crate) fn parse_linux_proc_stat(text: &str) -> Option<LinuxProcStat> {
    let close = text.rfind(')')?;
    let after = text.get(close + 1..)?.trim_start();
    let fields: Vec<&str> = after.split_ascii_whitespace().collect();
    if fields.len() < 22 {
        return None;
    }
    let ppid = fields[1].parse::<u32>().ok()?;
    let user_ticks = fields[11].parse::<u64>().ok()?;
    let system_ticks = fields[12].parse::<u64>().ok()?;
    let child_user_ticks =
        fields[13].parse::<i64>().ok().and_then(|v| u64::try_from(v).ok()).unwrap_or(0);
    let child_system_ticks =
        fields[14].parse::<i64>().ok().and_then(|v| u64::try_from(v).ok()).unwrap_or(0);
    let starttime = fields[19].parse::<u64>().ok()?;
    let rss_pages = fields[21].parse::<i64>().ok().and_then(|v| u64::try_from(v).ok()).unwrap_or(0);
    Some(LinuxProcStat {
        ppid,
        utime: user_ticks,
        stime: system_ticks,
        cutime: child_user_ticks,
        cstime: child_system_ticks,
        starttime,
        rss_pages,
    })
}

pub(crate) fn read_linux_proc_status_mem(
    proc_root: &std::path::Path,
    pid: u32,
) -> (Option<u64>, Option<u64>) {
    let Ok(text) = std::fs::read_to_string(proc_root.join(pid.to_string()).join("status")) else {
        return (None, None);
    };
    let mut vm_rss = None;
    let mut vm_hwm = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            vm_rss = rest
                .trim()
                .strip_suffix("kB")
                .and_then(|num| num.trim().parse::<u64>().ok())
                .map(|kib| kib.saturating_mul(1024));
        } else if let Some(rest) = line.strip_prefix("VmHWM:") {
            vm_hwm = rest
                .trim()
                .strip_suffix("kB")
                .and_then(|num| num.trim().parse::<u64>().ok())
                .map(|kib| kib.saturating_mul(1024));
        }
        if vm_rss.is_some() && vm_hwm.is_some() {
            break;
        }
    }
    (vm_rss, vm_hwm)
}

pub(crate) fn collect_linux_descendants(proc_root: &std::path::Path, roots: &[u32]) -> Vec<u32> {
    let mut visited = std::collections::BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    for &root in roots {
        if proc_root.join(root.to_string()).is_dir() && visited.insert(root) {
            queue.push_back(root);
        }
    }
    while let Some(pid) = queue.pop_front() {
        if visited.len() >= TRACKED_PIDS_MAX {
            break;
        }
        let task_dir = proc_root.join(pid.to_string()).join("task");
        let Ok(entries) = std::fs::read_dir(&task_dir) else {
            continue;
        };
        for entry in entries.flatten().take(TRACKED_TASKS_PER_PID_MAX) {
            let children_path = entry.path().join("children");
            let Ok(text) = std::fs::read_to_string(children_path) else {
                continue;
            };
            for token in text.split_ascii_whitespace() {
                if visited.len() >= TRACKED_PIDS_MAX {
                    break;
                }
                if let Ok(child_pid) = token.parse::<u32>()
                    && visited.insert(child_pid)
                {
                    queue.push_back(child_pid);
                }
            }
        }
    }
    visited.into_iter().collect()
}

fn cmdline_matches_nix_daemon_client(raw: &[u8], client_pid: u32) -> bool {
    let needle = format!("nix-daemon {client_pid}");
    let normalized: String =
        raw.iter().map(|&b| if b == 0 { ' ' } else { char::from(b) }).collect();
    normalized.trim() == needle || normalized.trim().starts_with(&format!("{needle} "))
}

fn find_nix_daemon_handler_pid(
    proc_root: &std::path::Path,
    nix_daemon_cgroup: Option<&std::path::Path>,
    client_pid: u32,
) -> Option<u32> {
    if let Some(cg_dir) = nix_daemon_cgroup
        && let Ok(procs) = std::fs::read_to_string(cg_dir.join("cgroup.procs"))
    {
        for line in procs.lines().take(TRACKED_PIDS_MAX) {
            if let Ok(pid) = line.trim().parse::<u32>()
                && let Ok(raw) = std::fs::read(proc_root.join(pid.to_string()).join("cmdline"))
                && cmdline_matches_nix_daemon_client(&raw, client_pid)
            {
                return Some(pid);
            }
        }
    }
    let entries = std::fs::read_dir(proc_root).ok()?;
    for entry in entries.flatten().take(PROC_SCAN_ENTRIES_MAX) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(pid) = name.parse::<u32>() else {
            continue;
        };
        let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) else {
            continue;
        };
        if comm.trim() != "nix-daemon" {
            continue;
        }
        if let Ok(raw) = std::fs::read(entry.path().join("cmdline"))
            && cmdline_matches_nix_daemon_client(&raw, client_pid)
        {
            return Some(pid);
        }
    }
    None
}

fn find_nix_build_cgroup_for_pid(
    proc_root: &std::path::Path,
    cgroup_root: &std::path::Path,
    pid: u32,
) -> Option<std::path::PathBuf> {
    let text = std::fs::read_to_string(proc_root.join(pid.to_string()).join("cgroup")).ok()?;
    let rel = text.lines().find_map(|line| line.strip_prefix("0::"))?.trim();
    if !rel.contains("nix-build-") {
        return None;
    }
    let mut path = cgroup_root.to_path_buf();
    for component in std::path::Path::new(rel).components() {
        match component {
            std::path::Component::RootDir | std::path::Component::CurDir => {},
            std::path::Component::Normal(part) => path.push(part),
            std::path::Component::ParentDir | std::path::Component::Prefix(_) => return None,
        }
    }
    path.is_dir().then_some(path)
}

fn read_cgroup_current_memory(cgroup_dir: &std::path::Path) -> Option<u64> {
    std::fs::read_to_string(cgroup_dir.join("memory.current")).ok()?.trim().parse::<u64>().ok()
}

fn read_cgroup_peak_or_current_memory(cgroup_dir: &std::path::Path) -> Option<u64> {
    for filename in ["memory.peak", "memory.current"] {
        if let Ok(text) = std::fs::read_to_string(cgroup_dir.join(filename))
            && let Ok(bytes) = text.trim().parse::<u64>()
        {
            return Some(bytes);
        }
    }
    None
}

fn read_cgroup_cpu_usage_usec(cgroup_dir: &std::path::Path) -> Option<u64> {
    let text = std::fs::read_to_string(cgroup_dir.join("cpu.stat")).ok()?;
    text.lines().find_map(|line| {
        let rest = line.strip_prefix("usage_usec ")?;
        rest.trim().parse::<u64>().ok()
    })
}

async fn run_macos_sampler(
    root_pid: u32,
    target: LocalMeasureTarget,
    stop: tokio_util::sync::CancellationToken,
) -> SampleTotals {
    let mut peak_rss_bytes = 0_u64;
    let mut seen_cpu_usec: std::collections::BTreeMap<u32, u64> = std::collections::BTreeMap::new();
    let mut handler_pid: Option<u32> = None;
    let mut saw_any = false;

    let mut delay = FIRST_SAMPLE_DELAY;
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => {
                sample_macos_once(
                    root_pid,
                    &target,
                    &mut handler_pid,
                    &mut peak_rss_bytes,
                    &mut seen_cpu_usec,
                    &mut saw_any,
                )
                .await;
                break;
            },
            () = tokio::time::sleep(delay) => {
                sample_macos_once(
                    root_pid,
                    &target,
                    &mut handler_pid,
                    &mut peak_rss_bytes,
                    &mut seen_cpu_usec,
                    &mut saw_any,
                )
                .await;
                delay = MACOS_SAMPLE_INTERVAL;
            },
        }
    }
    if !saw_any {
        return SampleTotals::default();
    }
    let total_cpu = seen_cpu_usec.values().fold(0_u64, |sum, &v| sum.saturating_add(v));
    SampleTotals {
        peak_memory_bytes: (peak_rss_bytes > 0).then_some(peak_rss_bytes),
        cpu_time_usec: (total_cpu > 0).then_some(total_cpu),
    }
}

async fn sample_macos_once(
    root_pid: u32,
    target: &LocalMeasureTarget,
    handler_pid: &mut Option<u32>,
    peak_rss_bytes: &mut u64,
    seen_cpu_usec: &mut std::collections::BTreeMap<u32, u64>,
    saw_any: &mut bool,
) {
    let format = match target {
        LocalMeasureTarget::ProcessTree => "pid=,ppid=,rss=,time=",
        LocalMeasureTarget::NixBuild { .. } => "pid=,ppid=,rss=,time=,args=",
    };
    let Ok(Ok(output)) = tokio::time::timeout(
        MACOS_PS_TIMEOUT,
        tokio::process::Command::new("ps")
            .args(["-A", "-o", format])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let rows = parse_macos_ps(
        &String::from_utf8_lossy(&output.stdout),
        matches!(target, LocalMeasureTarget::NixBuild { .. }),
    );
    let seed = match target {
        LocalMeasureTarget::ProcessTree => root_pid,
        LocalMeasureTarget::NixBuild { .. } => {
            if handler_pid.is_none() {
                *handler_pid = rows
                    .iter()
                    .find(|row| row.is_nix_daemon_for_client(root_pid))
                    .map(|row| row.pid);
            }
            let Some(found) = *handler_pid else {
                return;
            };
            found
        },
    };
    let mut children_by_ppid: std::collections::BTreeMap<u32, Vec<usize>> =
        std::collections::BTreeMap::new();
    let mut index_by_pid = std::collections::BTreeMap::new();
    for (idx, row) in rows.iter().enumerate() {
        index_by_pid.insert(row.pid, idx);
        children_by_ppid.entry(row.ppid).or_default().push(idx);
    }
    let Some(&seed_idx) = index_by_pid.get(&seed) else {
        return;
    };
    let mut visited = std::collections::BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    visited.insert(seed_idx);
    queue.push_back(seed_idx);
    let mut snapshot_rss_bytes = 0_u64;
    while let Some(idx) = queue.pop_front() {
        let row = &rows[idx];
        *saw_any = true;
        snapshot_rss_bytes = snapshot_rss_bytes.saturating_add(row.rss_kib.saturating_mul(1024));
        if seen_cpu_usec.len() < TRACKED_PIDS_MAX || seen_cpu_usec.contains_key(&row.pid) {
            let entry = seen_cpu_usec.entry(row.pid).or_insert(0);
            *entry = (*entry).max(row.cpu_usec);
        }
        if let Some(children) = children_by_ppid.get(&row.pid) {
            for &child_idx in children {
                if visited.len() < TRACKED_PIDS_MAX && visited.insert(child_idx) {
                    queue.push_back(child_idx);
                }
            }
        }
    }
    *peak_rss_bytes = (*peak_rss_bytes).max(snapshot_rss_bytes);
}

struct MacosPsRow {
    pid: u32,
    ppid: u32,
    rss_kib: u64,
    cpu_usec: u64,
    nix_daemon_client_pid: Option<u32>,
}

impl MacosPsRow {
    const fn is_nix_daemon_for_client(&self, client_pid: u32) -> bool {
        matches!(self.nix_daemon_client_pid, Some(pid) if pid == client_pid)
    }
}

fn parse_macos_ps(text: &str, with_args: bool) -> Vec<MacosPsRow> {
    let mut rows = Vec::new();
    for line in text.lines().take(PROC_SCAN_ENTRIES_MAX) {
        let mut parts = line.split_ascii_whitespace();
        let (Some(pid_text), Some(parent_text), Some(rss_text), Some(time_text)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(pid), Ok(parent_pid), Ok(rss_kib), Some(cpu_usec)) = (
            pid_text.parse::<u32>(),
            parent_text.parse::<u32>(),
            rss_text.parse::<u64>(),
            parse_ps_cputime_usec(time_text),
        ) else {
            continue;
        };
        let nix_daemon_client_pid = if with_args {
            match (parts.next(), parts.next()) {
                (Some(cmd), Some(client_s))
                    if cmd == "nix-daemon" || cmd.ends_with("/nix-daemon") =>
                {
                    client_s.parse::<u32>().ok()
                },
                _ => None,
            }
        } else {
            None
        };
        rows.push(MacosPsRow { pid, ppid: parent_pid, rss_kib, cpu_usec, nix_daemon_client_pid });
    }
    rows
}

fn parse_ps_cputime_usec(raw: &str) -> Option<u64> {
    let (days, rest) = match raw.split_once('-') {
        Some((d, r)) => (d.parse::<u64>().ok()?, r),
        None => (0, raw),
    };
    let parts: Vec<&str> = rest.split(':').collect();
    let (hours, minutes, secs_str) = match parts.as_slice() {
        [m, s] => (0_u64, m.parse::<u64>().ok()?, *s),
        [h, m, s] => (h.parse::<u64>().ok()?, m.parse::<u64>().ok()?, *s),
        _ => return None,
    };
    let (whole_secs, frac_usec) = match secs_str.split_once('.') {
        Some((s, frac)) => {
            let secs = s.parse::<u64>().ok()?;
            let mut scaled = frac.chars().take(6).collect::<String>();
            while scaled.len() < 6 {
                scaled.push('0');
            }
            let usec = scaled.parse::<u64>().ok()?;
            (secs, usec)
        },
        None => (secs_str.parse::<u64>().ok()?, 0),
    };
    let total_secs = days
        .saturating_mul(86_400)
        .saturating_add(hours.saturating_mul(3_600))
        .saturating_add(minutes.saturating_mul(60))
        .saturating_add(whole_secs);
    Some(total_secs.saturating_mul(1_000_000).saturating_add(frac_usec))
}

#[cfg(test)]
mod tests {
    #[test]
    fn measured_resources_never_emits_zero_for_unknown() {
        let empty =
            super::MeasuredResources::from_raw(None, None, std::time::Duration::from_millis(500));
        assert_eq!(empty.peak_memory_mib, None);
        assert_eq!(empty.cpu_time_ms, None);
        assert_eq!(empty.cpu_cores_millicores, None);
        assert_eq!(empty.wall_time_ms, Some(500));

        let zero_raw = super::MeasuredResources::from_raw(
            Some(0),
            Some(0),
            std::time::Duration::from_millis(200),
        );
        assert_eq!(zero_raw.peak_memory_mib, None);
        assert_eq!(zero_raw.cpu_time_ms, None);
        assert_eq!(zero_raw.cpu_cores_millicores, None);
    }

    #[test]
    fn linux_accumulator_reads_nix_build_cgroup_peak_and_cpu() {
        let root = std::env::temp_dir().join(format!("garimpo-res-cg-{}", uuid::Uuid::new_v4()));
        let proc_root = root.join("proc");
        let cgroup_root = root.join("cgroup");
        let nix_cg = cgroup_root.join("system.slice/nix-daemon.service");
        let build_cg = nix_cg.join("nix-build-uid-30001");
        std::fs::create_dir_all(&build_cg).unwrap();
        std::fs::create_dir_all(proc_root.join("200/task/200")).unwrap();
        std::fs::create_dir_all(proc_root.join("201/task/201")).unwrap();

        std::fs::write(nix_cg.join("cgroup.procs"), "200\n").unwrap();
        std::fs::write(proc_root.join("200/comm"), "nix-daemon\n").unwrap();
        std::fs::write(proc_root.join("200/cmdline"), b"nix-daemon 100\0").unwrap();
        std::fs::write(
            proc_root.join("200/stat"),
            "200 (nix-daemon) S 1 200 200 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 1000 0 500 0\n",
        )
        .unwrap();
        std::fs::write(proc_root.join("200/task/200/children"), "201\n").unwrap();
        std::fs::write(proc_root.join("200/cgroup"), "0::/system.slice/nix-daemon.service\n")
            .unwrap();

        std::fs::write(
            proc_root.join("201/stat"),
            "201 (rustc) R 200 201 201 0 -1 0 0 0 0 0 50 10 0 0 20 0 1 0 1010 0 1000 0\n",
        )
        .unwrap();
        std::fs::write(proc_root.join("201/task/201/children"), "").unwrap();
        std::fs::write(
            proc_root.join("201/cgroup"),
            "0::/system.slice/nix-daemon.service/nix-build-uid-30001\n",
        )
        .unwrap();
        std::fs::write(build_cg.join("memory.peak"), format!("{}\n", 256 * 1024 * 1024_u64))
            .unwrap();
        std::fs::write(build_cg.join("cpu.stat"), "usage_usec 3500000\n").unwrap();

        let mut acc = super::LinuxAccumulator::default();
        acc.sample_once(
            100,
            &super::LocalMeasureTarget::NixBuild { nix_daemon_cgroup: Some(nix_cg) },
            &proc_root,
            &cgroup_root,
            4096,
        );
        let totals = acc.totals(100);
        let measured = super::MeasuredResources::from_raw(
            totals.peak_memory_bytes,
            totals.cpu_time_usec,
            std::time::Duration::from_secs(2),
        );
        assert_eq!(measured.peak_memory_mib, Some(256));
        assert_eq!(measured.cpu_time_ms, Some(3500));
        assert_eq!(measured.cpu_cores_millicores, Some(1750));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nix_build_without_visible_daemon_records_unknown_not_zero() {
        let root =
            std::env::temp_dir().join(format!("garimpo-res-isolated-{}", uuid::Uuid::new_v4()));
        let proc_root = root.join("proc");
        let cgroup_root = root.join("cgroup");
        std::fs::create_dir_all(proc_root.join("100/task/100")).unwrap();
        std::fs::create_dir_all(&cgroup_root).unwrap();
        std::fs::write(
            proc_root.join("100/stat"),
            "100 (nix) S 1 100 100 0 -1 0 0 0 0 0 2 1 0 0 20 0 1 0 1000 0 5000 0\n",
        )
        .unwrap();

        let mut acc = super::LinuxAccumulator::default();
        acc.sample_once(
            100,
            &super::LocalMeasureTarget::NixBuild { nix_daemon_cgroup: None },
            &proc_root,
            &cgroup_root,
            4096,
        );
        let totals = acc.totals(100);
        assert_eq!(totals.peak_memory_bytes, None);
        assert_eq!(totals.cpu_time_usec, None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn macos_ps_parser_extracts_cputime_and_nix_daemon_handler() {
        let text = "\
  100     1   2048  0:01.50 nix build /nix/store/abc.drv
  200     1   4096  0:02.25 nix-daemon 100
  201   200  65536  0:05.75 rustc --crate-name foo
";
        let rows = super::parse_macos_ps(text, true);
        assert_eq!(rows.len(), 3);
        assert!(rows[1].is_nix_daemon_for_client(100));
        assert!(!rows[0].is_nix_daemon_for_client(100));
        assert_eq!(rows[2].rss_kib, 65536);
        assert_eq!(rows[2].cpu_usec, 5_750_000);
    }

    #[test]
    fn linux_accumulator_sums_concurrent_nix_build_cgroups_memory() {
        let root = std::env::temp_dir()
            .join(format!("garimpo-res-cg-concurrent-{}", uuid::Uuid::new_v4()));
        let proc_root = root.join("proc");
        let cgroup_root = root.join("cgroup");
        let nix_cg = cgroup_root.join("system.slice/nix-daemon.service");
        let build_a = nix_cg.join("nix-build-uid-30001");
        let build_b = nix_cg.join("nix-build-uid-30002");
        std::fs::create_dir_all(&build_a).unwrap();
        std::fs::create_dir_all(&build_b).unwrap();
        std::fs::create_dir_all(proc_root.join("200/task/200")).unwrap();
        std::fs::create_dir_all(proc_root.join("201/task/201")).unwrap();
        std::fs::create_dir_all(proc_root.join("202/task/202")).unwrap();

        std::fs::write(nix_cg.join("cgroup.procs"), "200\n").unwrap();
        std::fs::write(proc_root.join("200/comm"), "nix-daemon\n").unwrap();
        std::fs::write(proc_root.join("200/cmdline"), b"nix-daemon 100\0").unwrap();
        std::fs::write(
            proc_root.join("200/stat"),
            "200 (nix-daemon) S 1 200 200 0 -1 0 0 0 0 0 1 1 0 0 20 0 1 0 1000 0 500 0\n",
        )
        .unwrap();
        std::fs::write(proc_root.join("200/task/200/children"), "201 202\n").unwrap();
        std::fs::write(proc_root.join("200/cgroup"), "0::/system.slice/nix-daemon.service\n")
            .unwrap();

        for (pid, cg_name) in [(201, "nix-build-uid-30001"), (202, "nix-build-uid-30002")] {
            std::fs::write(
                proc_root.join(format!("{pid}/stat")),
                format!(
                    "{pid} (cc) R 200 {pid} {pid} 0 -1 0 0 0 0 0 20 5 0 0 20 0 1 0 1010 0 100 0\n"
                ),
            )
            .unwrap();
            std::fs::write(proc_root.join(format!("{pid}/task/{pid}/children")), "").unwrap();
            std::fs::write(
                proc_root.join(format!("{pid}/cgroup")),
                format!("0::/system.slice/nix-daemon.service/{cg_name}\n"),
            )
            .unwrap();
        }
        std::fs::write(build_a.join("memory.peak"), format!("{}\n", 200 * 1024 * 1024_u64))
            .unwrap();
        std::fs::write(build_a.join("memory.current"), format!("{}\n", 180 * 1024 * 1024_u64))
            .unwrap();
        std::fs::write(build_b.join("memory.peak"), format!("{}\n", 220 * 1024 * 1024_u64))
            .unwrap();
        std::fs::write(build_b.join("memory.current"), format!("{}\n", 210 * 1024 * 1024_u64))
            .unwrap();

        let mut acc = super::LinuxAccumulator::default();
        acc.sample_once(
            100,
            &super::LocalMeasureTarget::NixBuild { nix_daemon_cgroup: Some(nix_cg) },
            &proc_root,
            &cgroup_root,
            4096,
        );
        let totals = acc.totals(100);
        let measured = super::MeasuredResources::from_raw(
            totals.peak_memory_bytes,
            totals.cpu_time_usec,
            std::time::Duration::from_secs(1),
        );
        assert_eq!(measured.peak_memory_mib, Some(390));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(target_os = "linux")]
    const KNOWN_WORKLOAD_CPU: std::time::Duration = std::time::Duration::from_millis(700);

    #[cfg(target_os = "linux")]
    const KNOWN_WORKLOAD_MARKER: &str = "known-workload-cpu-ms=";

    #[cfg(target_os = "linux")]
    fn process_cpu_time() -> std::time::Duration {
        let spent = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
        std::time::Duration::try_from(spent).unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "child workload spawned by process_tree_sampler test"]
    fn known_workload_child_helper() {
        use std::io::Write as _;

        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();

        let mut buf = vec![0x5a_u8; 48 * 1024 * 1024];
        for idx in (0..buf.len()).step_by(4096) {
            buf[idx] = u8::try_from(idx & 0xff).unwrap_or(0);
        }
        let mut acc = 0_u64;
        while process_cpu_time() < KNOWN_WORKLOAD_CPU {
            for step in 0..10_000_u64 {
                acc = acc.wrapping_add(std::hint::black_box(step).wrapping_mul(31));
            }
        }
        std::hint::black_box((&buf, acc));

        let mut stdout = std::io::stdout();
        let cpu_ms = process_cpu_time().as_millis();
        write!(stdout, "\n{KNOWN_WORKLOAD_MARKER}{cpu_ms}\n").unwrap();
        stdout.flush().unwrap();
        std::io::stdin().read_line(&mut line).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn process_tree_sampler_measures_known_workload_within_bounds() {
        use tokio::io::AsyncBufReadExt as _;
        use tokio::io::AsyncWriteExt as _;

        let exe = std::env::current_exe().unwrap();
        let mut child = tokio::process::Command::new(exe)
            .args(["--exact", "resources::tests::known_workload_child_helper", "--ignored"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pid = child.id().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut lines = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();

        let sampler = super::ResourceSampler::start(pid, super::MeasureTarget::ProcessTree);
        stdin.write_all(b"\n").await.unwrap();
        let spent_ms = loop {
            let line = lines.next_line().await.unwrap().expect("workload must report its CPU time");
            if let Some(spent) = line.strip_prefix(KNOWN_WORKLOAD_MARKER) {
                break spent.parse::<u64>().unwrap();
            }
        };
        let measured = sampler.finish().await;
        drop(stdin);
        while lines.next_line().await.unwrap().is_some() {}
        assert!(child.wait().await.unwrap().success());

        let peak_mib = measured.peak_memory_mib.expect("known workload must measure memory");
        let cpu_ms = measured.cpu_time_ms.expect("known workload must measure CPU time");
        let cores_mc = measured.cpu_cores_millicores.expect("known workload must measure cores");
        let wall_ms = measured.wall_time_ms.expect("known workload must measure wall time");

        assert!(
            (40..=160).contains(&peak_mib),
            "expected ~48-96 MiB peak memory for 48 MiB allocation, got {peak_mib} MiB"
        );
        assert!(
            (spent_ms.saturating_sub(50)..=spent_ms + 100).contains(&cpu_ms),
            "expected CPU time within [-50ms, +100ms] of what the workload spent: \
             cpu={cpu_ms}ms spent={spent_ms}ms wall={wall_ms}ms"
        );
        assert_eq!(u64::from(cores_mc), (cpu_ms * 1_000).div_ceil(wall_ms));
        assert!(
            cores_mc <= 1_500,
            "expected a single-threaded busy loop to use about one core at most, got {cores_mc}m \
             (cpu={cpu_ms}ms wall={wall_ms}ms)"
        );
    }
}
