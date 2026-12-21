use std::os::unix::fs::FileTypeExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::fs::PermissionsExt as _;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_SAMPLE_INTERVAL_MS: u64 = 150;
pub const SAMPLE_INTERVAL_MS_MIN: u64 = 50;
pub const SAMPLE_INTERVAL_MS_MAX: u64 = 5_000;
pub const DEFAULT_SOCKET_MODE: u32 = 0o600;
pub const OBSERVER_QUERY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);
pub const OBSERVER_FAST_QUERY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(200);
pub const OBSERVER_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
pub const SNAPSHOT_MAX_BYTES: usize = 512 * 1024;
pub const DAEMON_MEMORY_LIMIT_BYTES_MIN: u64 = MIB;
#[expect(clippy::as_conversions, reason = "lossless const widening from u32 to u64")]
pub const DAEMON_MEMORY_LIMIT_BYTES_MAX: u64 = (crate::headroom::MEMORY_MIB_MAX as u64) * MIB;

const MIB: u64 = crate::resources::MIB;
#[expect(clippy::as_conversions, reason = "lossless const widening from u32 to u64")]
const PEAK_MEMORY_BYTES_MAX: u64 = (crate::resources::PEAK_MEMORY_MIB_MAX as u64) * MIB;
const CPU_TIME_USEC_MAX: u64 = crate::resources::CPU_TIME_MS_MAX * 1_000;
const CLIENT_WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);
const MAX_CONCURRENT_CLIENTS: usize = 16;
const TRACKED_HANDLERS_MAX: usize = 256;
const COMPLETED_HANDLERS_MAX: usize = 128;
const SNAPSHOT_HANDLERS_MAX: usize = TRACKED_HANDLERS_MAX + COMPLETED_HANDLERS_MAX;
const COMPLETED_HANDLER_TTL_MS: u64 = 300_000;
const HANDLER_FD_SCAN_MAX: usize = 1_024;
const HANDLER_DRVS_MAX: usize = 64;
const OBSERVED_DRVS_MAX: usize = 256;
const DRV_PATH_MAX_BYTES: usize = 256;
const NIX_STORE_HASH_LEN: usize = 32;
const STDERR_LINE_BUF_MAX: usize = 1_024;
const HEADROOM_SAMPLE_INTERVAL_MS: u64 = 1_000;
const CPU_WINDOW_MS: u64 = 10_000;
const CPU_WINDOW_MIN_ELAPSED_MS: u64 = 500;
const CPU_WINDOW_SAMPLES_MAX: usize = 16;
const DAEMON_ROOTS_MAX: usize = 16;
const SUN_PATH_SAFE_MAX: usize = 104;

const _: () = assert!(PROTOCOL_VERSION > 0);
const _: () = assert!(SAMPLE_INTERVAL_MS_MIN > 0);
const _: () = assert!(SAMPLE_INTERVAL_MS_MIN <= DEFAULT_SAMPLE_INTERVAL_MS);
const _: () = assert!(DEFAULT_SAMPLE_INTERVAL_MS <= SAMPLE_INTERVAL_MS_MAX);
const _: () = assert!(!OBSERVER_QUERY_TIMEOUT.is_zero());
const _: () = assert!(!OBSERVER_FAST_QUERY_TIMEOUT.is_zero());
const _: () = assert!(!OBSERVER_POLL_INTERVAL.is_zero());
const _: () = assert!(SNAPSHOT_MAX_BYTES > 0);
const _: () = assert!(DAEMON_MEMORY_LIMIT_BYTES_MIN > 0);
const _: () = assert!(DAEMON_MEMORY_LIMIT_BYTES_MIN <= DAEMON_MEMORY_LIMIT_BYTES_MAX);
const _: () = assert!(PEAK_MEMORY_BYTES_MAX > 0);
const _: () = assert!(CPU_TIME_USEC_MAX > 0);
const _: () = assert!(MAX_CONCURRENT_CLIENTS > 0);
const _: () = assert!(TRACKED_HANDLERS_MAX > 0);
const _: () = assert!(COMPLETED_HANDLERS_MAX > 0);
const _: () = assert!(HANDLER_FD_SCAN_MAX > 0);
const _: () = assert!(HANDLER_DRVS_MAX > 0);
const _: () = assert!(OBSERVED_DRVS_MAX > 0);
const _: () = assert!(DRV_PATH_MAX_BYTES > NIX_STORE_HASH_LEN + 16);
const _: () = assert!(STDERR_LINE_BUF_MAX >= DRV_PATH_MAX_BYTES);
const _: () = assert!(HEADROOM_SAMPLE_INTERVAL_MS > 0);
const _: () = assert!(CPU_WINDOW_MIN_ELAPSED_MS > 0);
const _: () = assert!(CPU_WINDOW_MIN_ELAPSED_MS < CPU_WINDOW_MS);
const _: () = assert!(CPU_WINDOW_SAMPLES_MAX >= 2);
const _: () = assert!(DAEMON_ROOTS_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObserverSnapshot {
    pub version: u32,
    pub now_ms: u64,
    pub headroom: DaemonHeadroomSnapshot,
    pub handlers: Vec<ObservedHandler>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DaemonHeadroomSnapshot {
    pub memory_limit_mib: Option<u32>,
    pub memory_used_mib: Option<u32>,
    pub memory_available_mib: Option<u32>,
    pub cpu_limit_millicores: Option<u32>,
    pub cpu_used_millicores: Option<u32>,
    pub cores_free_millicores: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObservedHandler {
    pub id: u64,
    pub active: bool,
    pub started_ms: u64,
    pub last_seen_ms: u64,
    pub derivations: Vec<String>,
    pub peak_memory_bytes: u64,
    pub cpu_time_usec: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObserverConfig {
    pub socket_path: std::path::PathBuf,
    pub socket_mode: u32,
    pub daemon_memory_limit_bytes: Option<u64>,
    pub daemon_cpu_limit_millicores: Option<u32>,
    pub daemon_cgroup: Option<std::path::PathBuf>,
    pub sample_interval: std::time::Duration,
}

#[derive(Debug)]
pub enum ObserverError {
    InvalidSocketPath(std::path::PathBuf),
    NotASocket(std::path::PathBuf),
    Bind { path: std::path::PathBuf, source: std::io::Error },
    Permissions { path: std::path::PathBuf, source: std::io::Error },
    Rename { path: std::path::PathBuf, source: std::io::Error },
    Signal(std::io::Error),
}

impl std::fmt::Display for ObserverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSocketPath(path) => {
                write!(f, "observer socket path must be absolute with a parent: {}", path.display())
            },
            Self::NotASocket(path) => {
                write!(f, "refusing to replace non-socket path: {}", path.display())
            },
            Self::Bind { path, source } => {
                write!(f, "failed to bind observer socket {}: {source}", path.display())
            },
            Self::Permissions { path, source } => {
                write!(f, "failed to set permissions on {}: {source}", path.display())
            },
            Self::Rename { path, source } => {
                write!(f, "failed to publish observer socket {}: {source}", path.display())
            },
            Self::Signal(source) => {
                write!(f, "failed to install shutdown signal handler: {source}")
            },
        }
    }
}

impl std::error::Error for ObserverError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bind { source, .. }
            | Self::Permissions { source, .. }
            | Self::Rename { source, .. }
            | Self::Signal(source) => Some(source),
            Self::InvalidSocketPath(_) | Self::NotASocket(_) => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct ObservedDrvSet {
    drvs: std::collections::BTreeSet<String>,
}

impl ObservedDrvSet {
    pub fn insert(&mut self, drv_path: String) {
        if !is_valid_observer_drv_path(&drv_path) {
            return;
        }
        if self.drvs.len() < OBSERVED_DRVS_MAX {
            self.drvs.insert(drv_path);
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> std::collections::BTreeSet<String> {
        self.drvs.clone()
    }
}

#[derive(Debug, Clone)]
pub struct NixBuildObserverTarget {
    pub socket_path: std::path::PathBuf,
    pub primary_drv: String,
    pub observed_drvs: std::sync::Arc<std::sync::Mutex<ObservedDrvSet>>,
}

impl NixBuildObserverTarget {
    #[must_use]
    pub fn new(socket_path: std::path::PathBuf, primary_drv: String) -> Self {
        assert!(socket_path.is_absolute(), "observer socket path must be absolute");
        Self {
            socket_path,
            primary_drv,
            observed_drvs: std::sync::Arc::new(std::sync::Mutex::new(ObservedDrvSet::default())),
        }
    }
}

pub struct StderrDrvLineScanner {
    target: std::sync::Arc<std::sync::Mutex<ObservedDrvSet>>,
    buf: Vec<u8>,
    overflowed: bool,
}

impl StderrDrvLineScanner {
    #[must_use]
    pub fn new(target: std::sync::Arc<std::sync::Mutex<ObservedDrvSet>>) -> Self {
        Self { target, buf: Vec::new(), overflowed: false }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == b'\n' {
                self.flush_line();
                continue;
            }
            if byte == b'\r' {
                continue;
            }
            if !self.overflowed {
                if self.buf.len() < STDERR_LINE_BUF_MAX {
                    self.buf.push(byte);
                } else {
                    self.overflowed = true;
                }
            }
        }
    }

    pub fn finish(&mut self) {
        self.flush_line();
    }

    fn flush_line(&mut self) {
        if !self.overflowed && !self.buf.is_empty() {
            let text = String::from_utf8_lossy(&self.buf);
            if let Some(drv_path) = parse_nix_building_drv_line(&text) {
                let mut guard =
                    self.target.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.insert(drv_path);
            }
        }
        self.buf.clear();
        self.overflowed = false;
    }
}

#[must_use]
pub fn is_valid_observer_drv_path(path: &str) -> bool {
    if path.len() > DRV_PATH_MAX_BYTES {
        return false;
    }
    if crate::nix::validate_drv_path(path).is_err() {
        return false;
    }
    let Some(entry) = path.strip_prefix("/nix/store/") else {
        return false;
    };
    if entry.contains('/') || entry.len() <= NIX_STORE_HASH_LEN + 5 {
        return false;
    }
    let bytes = entry.as_bytes();
    bytes[..NIX_STORE_HASH_LEN].iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && bytes[NIX_STORE_HASH_LEN] == b'-'
}

#[must_use]
pub fn parse_nix_building_drv_line(raw_line: &str) -> Option<String> {
    let cleaned = crate::secrets::strip_ansi(raw_line);
    let rest = cleaned
        .strip_prefix("building '")
        .or_else(|| cleaned.strip_prefix("checking outputs of '"))?;
    let (drv_path, trailing) = rest.split_once('\'')?;
    if !trailing.is_empty() && trailing != "..." {
        return None;
    }
    is_valid_observer_drv_path(drv_path).then(|| drv_path.to_owned())
}

#[must_use]
pub fn parse_drv_path_from_log_fd_target(raw_target: &str) -> Option<String> {
    let trimmed = raw_target.strip_suffix(" (deleted)").unwrap_or(raw_target);
    let (_, after_drvs) = trimmed.rsplit_once("/drvs/")?;
    let (prefix2, raw_name) = after_drvs.split_once('/')?;
    if raw_name.contains('/') || prefix2.len() != 2 {
        return None;
    }
    if !prefix2.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return None;
    }
    let stripped = raw_name
        .strip_suffix(".bz2")
        .or_else(|| raw_name.strip_suffix(".gz"))
        .or_else(|| raw_name.strip_suffix(".zst"))
        .or_else(|| raw_name.strip_suffix(".xz"))
        .unwrap_or(raw_name);
    if !stripped.as_bytes().ends_with(b".drv") {
        return None;
    }
    let drv_path = format!("/nix/store/{prefix2}{stripped}");
    is_valid_observer_drv_path(&drv_path).then_some(drv_path)
}

#[must_use]
pub fn parse_and_validate_snapshot(raw: &[u8]) -> Option<ObserverSnapshot> {
    if raw.is_empty() || raw.len() > SNAPSHOT_MAX_BYTES {
        return None;
    }
    let mut snapshot: ObserverSnapshot = serde_json::from_slice(raw).ok()?;
    if snapshot.version != PROTOCOL_VERSION {
        return None;
    }
    if snapshot.handlers.len() > SNAPSHOT_HANDLERS_MAX {
        return None;
    }
    if !validate_headroom(&snapshot.headroom) {
        return None;
    }
    for handler in &mut snapshot.handlers {
        if handler.id == 0 || handler.last_seen_ms < handler.started_ms {
            return None;
        }
        if handler.peak_memory_bytes > PEAK_MEMORY_BYTES_MAX
            || handler.cpu_time_usec > CPU_TIME_USEC_MAX
        {
            return None;
        }
        if handler.derivations.len() > HANDLER_DRVS_MAX {
            return None;
        }
        if handler.derivations.iter().any(|drv| !is_valid_observer_drv_path(drv)) {
            return None;
        }
    }
    Some(snapshot)
}

fn validate_headroom(headroom: &DaemonHeadroomSnapshot) -> bool {
    let mem_max = crate::headroom::MEMORY_MIB_MAX;
    let cpu_max = crate::headroom::CORES_MILLICORES_MAX;
    headroom.memory_limit_mib.is_none_or(|v| v <= mem_max)
        && headroom.memory_used_mib.is_none_or(|v| v <= mem_max)
        && headroom.memory_available_mib.is_none_or(|v| v <= mem_max)
        && headroom.cpu_limit_millicores.is_none_or(|v| v <= cpu_max)
        && headroom.cpu_used_millicores.is_none_or(|v| v <= cpu_max)
        && headroom.cores_free_millicores.is_none_or(|v| v <= cpu_max)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    TimedOut,
    Failed,
}

pub async fn fetch_snapshot(
    socket_path: &std::path::Path,
    timeout: std::time::Duration,
) -> Result<ObserverSnapshot, FetchError> {
    assert!(socket_path.is_absolute(), "observer socket path must be absolute");
    assert!(!timeout.is_zero(), "observer query timeout must be positive");
    let read_future = async {
        let stream =
            tokio::net::UnixStream::connect(socket_path).await.map_err(|_| FetchError::Failed)?;
        let cap = u64::try_from(SNAPSHOT_MAX_BYTES.saturating_add(1)).unwrap_or(u64::MAX);
        let mut raw = Vec::new();
        stream.take(cap).read_to_end(&mut raw).await.map_err(|_| FetchError::Failed)?;
        parse_and_validate_snapshot(&raw).ok_or(FetchError::Failed)
    };
    match tokio::time::timeout(timeout, read_future).await {
        Ok(result) => result,
        Err(_) => Err(FetchError::TimedOut),
    }
}

#[derive(Debug, Default)]
pub struct NixBuildObserverSession {
    baseline_inactive_ids: std::collections::BTreeSet<u64>,
    seen_handlers: std::collections::BTreeMap<u64, ObservedHandler>,
    last_poll_timed_out: bool,
}

impl NixBuildObserverSession {
    pub fn record_baseline(&mut self, snapshot: &ObserverSnapshot) {
        for handler in &snapshot.handlers {
            if !handler.active && self.baseline_inactive_ids.len() < SNAPSHOT_HANDLERS_MAX {
                self.baseline_inactive_ids.insert(handler.id);
            }
        }
    }

    pub fn record_poll(&mut self, snapshot: ObserverSnapshot) {
        self.last_poll_timed_out = false;
        for handler in snapshot.handlers {
            if self.baseline_inactive_ids.contains(&handler.id) {
                continue;
            }
            if self.seen_handlers.len() < SNAPSHOT_HANDLERS_MAX
                || self.seen_handlers.contains_key(&handler.id)
            {
                self.seen_handlers.insert(handler.id, handler);
            }
        }
    }

    pub fn record_poll_error(&mut self, error: FetchError) {
        self.last_poll_timed_out = error == FetchError::TimedOut;
    }

    #[must_use]
    pub const fn last_poll_timed_out(&self) -> bool {
        self.last_poll_timed_out
    }

    #[must_use]
    pub fn match_totals(
        &self,
        primary_drv: &str,
        observed_drvs: &std::collections::BTreeSet<String>,
    ) -> (Option<u64>, Option<u64>) {
        match match_handler_for_build(&self.seen_handlers, primary_drv, observed_drvs) {
            Some(handler) => (
                (handler.peak_memory_bytes > 0)
                    .then_some(handler.peak_memory_bytes.min(PEAK_MEMORY_BYTES_MAX)),
                (handler.cpu_time_usec > 0).then_some(handler.cpu_time_usec.min(CPU_TIME_USEC_MAX)),
            ),
            None => (None, None),
        }
    }
}

#[must_use]
pub fn match_handler_for_build<'a>(
    handlers: &'a std::collections::BTreeMap<u64, ObservedHandler>,
    primary_drv: &str,
    observed_drvs: &std::collections::BTreeSet<String>,
) -> Option<&'a ObservedHandler> {
    if observed_drvs.is_empty() {
        return None;
    }
    let primary_was_built = observed_drvs.contains(primary_drv);
    handlers
        .values()
        .filter(|handler| handler.peak_memory_bytes > 0 || handler.cpu_time_usec > 0)
        .filter_map(|handler| {
            let overlap =
                handler.derivations.iter().filter(|drv| observed_drvs.contains(*drv)).count();
            if overlap == 0 {
                return None;
            }
            let has_primary =
                primary_was_built && handler.derivations.iter().any(|drv| drv == primary_drv);
            Some((has_primary, overlap, handler.last_seen_ms, handler.id, handler))
        })
        .max_by_key(|&(has_primary, overlap, last_seen_ms, id, _)| {
            (has_primary, overlap, last_seen_ms, id)
        })
        .map(|(_, _, _, _, handler)| handler)
}

#[derive(Default)]
struct ActiveHandler {
    id: u64,
    started_ms: u64,
    last_seen_ms: u64,
    derivations: std::collections::BTreeSet<String>,
    seen_descendant_self_ticks: std::collections::BTreeMap<(u32, u64), u64>,
    peak_inclusive_ticks: u64,
    peak_memory_bytes: u64,
    cpu_time_usec: u64,
}

impl ActiveHandler {
    fn to_observed(&self, active: bool) -> ObservedHandler {
        ObservedHandler {
            id: self.id,
            active,
            started_ms: self.started_ms,
            last_seen_ms: self.last_seen_ms,
            derivations: self.derivations.iter().cloned().collect(),
            peak_memory_bytes: self.peak_memory_bytes.min(PEAK_MEMORY_BYTES_MAX),
            cpu_time_usec: self.cpu_time_usec.min(CPU_TIME_USEC_MAX),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CpuWindowSample {
    at_ms: u64,
    total_cpu_usec: u64,
}

pub struct ObserverState {
    next_handler_id: u64,
    active_handlers: std::collections::BTreeMap<(u32, u64), ActiveHandler>,
    completed_handlers: std::collections::VecDeque<ObservedHandler>,
    daemon_memory_limit_bytes: Option<u64>,
    daemon_cpu_limit_millicores: Option<u32>,
    daemon_cgroup: Option<std::path::PathBuf>,
    last_headroom_sample_ms: Option<u64>,
    retired_roots_cpu_ticks: u64,
    live_roots_cpu_ticks: std::collections::BTreeMap<(u32, u64), u64>,
    cpu_window: std::collections::VecDeque<CpuWindowSample>,
    cached_headroom: DaemonHeadroomSnapshot,
    last_now_ms: u64,
}

impl ObserverState {
    #[must_use]
    pub fn new(
        daemon_memory_limit_bytes: Option<u64>,
        daemon_cpu_limit_millicores: Option<u32>,
        daemon_cgroup: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            next_handler_id: 1,
            active_handlers: std::collections::BTreeMap::new(),
            completed_handlers: std::collections::VecDeque::new(),
            daemon_memory_limit_bytes,
            daemon_cpu_limit_millicores,
            daemon_cgroup,
            last_headroom_sample_ms: None,
            retired_roots_cpu_ticks: 0,
            live_roots_cpu_ticks: std::collections::BTreeMap::new(),
            cpu_window: std::collections::VecDeque::new(),
            cached_headroom: DaemonHeadroomSnapshot::default(),
            last_now_ms: 0,
        }
    }

    pub fn sample_once(
        &mut self,
        proc_root: &std::path::Path,
        cgroup_root: &std::path::Path,
        now_ms: u64,
        page_size: u64,
        ticks_per_sec: u64,
    ) {
        let now_ms = now_ms.max(self.last_now_ms);
        self.last_now_ms = now_ms;

        let scanned = scan_nix_daemon_processes(proc_root);
        let mut seen_keys = std::collections::BTreeSet::new();

        for &(handler_pid, handler_stat) in &scanned.handlers {
            let key = (handler_pid, handler_stat.starttime);
            seen_keys.insert(key);
            if !self.active_handlers.contains_key(&key) {
                if self.active_handlers.len() >= TRACKED_HANDLERS_MAX {
                    continue;
                }
                let id = self.next_handler_id;
                self.next_handler_id = self.next_handler_id.saturating_add(1).max(1);
                self.active_handlers.insert(
                    key,
                    ActiveHandler {
                        id,
                        started_ms: now_ms,
                        last_seen_ms: now_ms,
                        ..ActiveHandler::default()
                    },
                );
            }
            if let Some(handler) = self.active_handlers.get_mut(&key) {
                handler.last_seen_ms = now_ms;
                update_active_handler(
                    handler,
                    handler_pid,
                    handler_stat,
                    proc_root,
                    page_size,
                    ticks_per_sec,
                );
            }
        }

        let finished_keys: Vec<(u32, u64)> =
            self.active_handlers.keys().copied().filter(|key| !seen_keys.contains(key)).collect();
        for key in finished_keys {
            if let Some(finished) = self.active_handlers.remove(&key)
                && (!finished.derivations.is_empty()
                    || finished.peak_memory_bytes > 0
                    || finished.cpu_time_usec > 0)
            {
                if self.completed_handlers.len() >= COMPLETED_HANDLERS_MAX {
                    self.completed_handlers.pop_front();
                }
                self.completed_handlers.push_back(finished.to_observed(false));
            }
        }

        while let Some(oldest) = self.completed_handlers.front() {
            if now_ms.saturating_sub(oldest.last_seen_ms) > COMPLETED_HANDLER_TTL_MS {
                self.completed_handlers.pop_front();
            } else {
                break;
            }
        }

        let headroom_due = self
            .last_headroom_sample_ms
            .is_none_or(|prev| now_ms.saturating_sub(prev) >= HEADROOM_SAMPLE_INTERVAL_MS);
        if headroom_due {
            self.last_headroom_sample_ms = Some(now_ms);
            self.sample_daemon_headroom(
                proc_root,
                cgroup_root,
                &scanned.roots,
                now_ms,
                page_size,
                ticks_per_sec,
            );
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> ObserverSnapshot {
        let mut handlers =
            Vec::with_capacity(self.active_handlers.len() + self.completed_handlers.len());
        for handler in self.active_handlers.values() {
            handlers.push(handler.to_observed(true));
        }
        for handler in &self.completed_handlers {
            handlers.push(handler.clone());
        }
        ObserverSnapshot {
            version: PROTOCOL_VERSION,
            now_ms: self.last_now_ms,
            headroom: self.cached_headroom,
            handlers,
        }
    }

    fn sample_daemon_headroom(
        &mut self,
        proc_root: &std::path::Path,
        cgroup_root: &std::path::Path,
        roots: &[(u32, crate::resources::LinuxProcStat)],
        now_ms: u64,
        page_size: u64,
        ticks_per_sec: u64,
    ) {
        if let Some(cg_dir) = self.daemon_cgroup.clone()
            && cg_dir.is_dir()
        {
            self.sample_daemon_headroom_from_cgroup(cgroup_root, &cg_dir, now_ms);
            return;
        }

        let root_pids: Vec<u32> = roots.iter().map(|&(pid, _)| pid).collect();
        let all_pids = crate::resources::collect_linux_descendants(proc_root, &root_pids);

        let mut used_mem_bytes = 0_u64;
        for &pid in &all_pids {
            let mem = read_proc_pss_bytes(proc_root, pid)
                .or_else(|| crate::resources::read_linux_proc_status_mem(proc_root, pid).0)
                .or_else(|| {
                    crate::resources::read_linux_proc_stat(proc_root, pid)
                        .map(|stat| stat.rss_pages.saturating_mul(page_size))
                })
                .unwrap_or(0);
            used_mem_bytes = used_mem_bytes.saturating_add(mem);
        }

        let mut active_root_keys = std::collections::BTreeSet::new();
        for &(root_pid, _) in roots {
            let Some(root_stat) = crate::resources::read_linux_proc_stat(proc_root, root_pid)
            else {
                continue;
            };
            let key = (root_pid, root_stat.starttime);
            active_root_keys.insert(key);
            let subtree = crate::resources::collect_linux_descendants(proc_root, &[root_pid]);
            let mut subtree_inclusive = 0_u64;
            for &pid in &subtree {
                if let Some(stat) = crate::resources::read_linux_proc_stat(proc_root, pid) {
                    subtree_inclusive = subtree_inclusive
                        .saturating_add(stat.utime)
                        .saturating_add(stat.stime)
                        .saturating_add(stat.cutime)
                        .saturating_add(stat.cstime);
                }
            }
            let entry = self.live_roots_cpu_ticks.entry(key).or_insert(0);
            *entry = (*entry).max(subtree_inclusive);
        }

        let gone_roots: Vec<(u32, u64)> = self
            .live_roots_cpu_ticks
            .keys()
            .copied()
            .filter(|key| !active_root_keys.contains(key))
            .collect();
        for key in gone_roots {
            if let Some(ticks) = self.live_roots_cpu_ticks.remove(&key) {
                self.retired_roots_cpu_ticks = self.retired_roots_cpu_ticks.saturating_add(ticks);
            }
        }

        let total_ticks = self
            .live_roots_cpu_ticks
            .values()
            .fold(self.retired_roots_cpu_ticks, |acc, &v| acc.saturating_add(v));
        let total_cpu_usec = ticks_to_usec(total_ticks, ticks_per_sec);
        let cpu_used_millicores = self.update_cpu_window(now_ms, total_cpu_usec);

        let memory_used_mib = bytes_to_mib_clamped(used_mem_bytes);
        let memory_limit_mib = self.daemon_memory_limit_bytes.map(bytes_to_mib_clamped);
        let memory_available_mib = self
            .daemon_memory_limit_bytes
            .map(|limit| bytes_to_mib_clamped(limit.saturating_sub(used_mem_bytes)));

        let cpu_limit_millicores = self
            .daemon_cpu_limit_millicores
            .map(|limit| limit.min(crate::headroom::CORES_MILLICORES_MAX));
        let cores_free_millicores = cpu_limit_millicores.map(|limit| match cpu_used_millicores {
            Some(used) => limit.saturating_sub(used),
            None => limit,
        });

        self.cached_headroom = DaemonHeadroomSnapshot {
            memory_limit_mib,
            memory_used_mib: (!all_pids.is_empty()).then_some(memory_used_mib),
            memory_available_mib,
            cpu_limit_millicores,
            cpu_used_millicores,
            cores_free_millicores,
        };
    }

    fn sample_daemon_headroom_from_cgroup(
        &mut self,
        cgroup_root: &std::path::Path,
        cg_dir: &std::path::Path,
        now_ms: u64,
    ) {
        let mem_avail_bytes =
            crate::headroom::read_cgroup_memory_available_bytes(cgroup_root, cg_dir);
        let max_bytes = crate::headroom::parse_cgroup_u64_limit(&cg_dir.join("memory.max"));
        let high_bytes = crate::headroom::parse_cgroup_u64_limit(&cg_dir.join("memory.high"));
        let effective_limit = [max_bytes, high_bytes].into_iter().flatten().min();
        let mem_used_bytes =
            crate::headroom::parse_cgroup_u64_limit(&cg_dir.join("memory.current")).map(|raw| {
                raw.saturating_sub(crate::headroom::parse_cgroup_inactive_file_bytes(cg_dir))
            });

        let cpu_limit = crate::headroom::parse_cgroup_cpu_max_millicores(cg_dir)
            .or(self.daemon_cpu_limit_millicores)
            .map(|limit| limit.min(crate::headroom::CORES_MILLICORES_MAX));
        let cpu_used_millicores = crate::headroom::read_cgroup_cpu_usage_usec(cg_dir)
            .and_then(|usage| self.update_cpu_window(now_ms, usage));
        let cores_free_millicores = cpu_limit.map(|limit| match cpu_used_millicores {
            Some(used) => limit.saturating_sub(used),
            None => limit,
        });

        self.cached_headroom = DaemonHeadroomSnapshot {
            memory_limit_mib: effective_limit
                .or(self.daemon_memory_limit_bytes)
                .map(bytes_to_mib_clamped),
            memory_used_mib: mem_used_bytes.map(bytes_to_mib_clamped),
            memory_available_mib: mem_avail_bytes.map(bytes_to_mib_clamped).or_else(|| {
                let limit = self.daemon_memory_limit_bytes?;
                let used = mem_used_bytes?;
                Some(bytes_to_mib_clamped(limit.saturating_sub(used)))
            }),
            cpu_limit_millicores: cpu_limit,
            cpu_used_millicores,
            cores_free_millicores,
        };
    }

    fn update_cpu_window(&mut self, now_ms: u64, total_cpu_usec: u64) -> Option<u32> {
        let monotonic_cpu = self
            .cpu_window
            .back()
            .map_or(total_cpu_usec, |prev| prev.total_cpu_usec.max(total_cpu_usec));
        while self.cpu_window.len() >= CPU_WINDOW_SAMPLES_MAX {
            self.cpu_window.pop_front();
        }
        self.cpu_window.push_back(CpuWindowSample { at_ms: now_ms, total_cpu_usec: monotonic_cpu });
        while self.cpu_window.len() > 2 {
            let Some(front) = self.cpu_window.front() else {
                break;
            };
            if now_ms.saturating_sub(front.at_ms) > CPU_WINDOW_MS {
                self.cpu_window.pop_front();
            } else {
                break;
            }
        }
        let oldest = self.cpu_window.front()?;
        let elapsed_ms = now_ms.saturating_sub(oldest.at_ms);
        if elapsed_ms < CPU_WINDOW_MIN_ELAPSED_MS {
            return None;
        }
        let delta_usec = monotonic_cpu.saturating_sub(oldest.total_cpu_usec);
        let used_mc = delta_usec / elapsed_ms;
        Some(
            u32::try_from(used_mc)
                .unwrap_or(crate::headroom::CORES_MILLICORES_MAX)
                .min(crate::headroom::CORES_MILLICORES_MAX),
        )
    }
}

struct ScannedDaemonProcs {
    roots: Vec<(u32, crate::resources::LinuxProcStat)>,
    handlers: Vec<(u32, crate::resources::LinuxProcStat)>,
}

fn scan_nix_daemon_processes(proc_root: &std::path::Path) -> ScannedDaemonProcs {
    let Ok(entries) = std::fs::read_dir(proc_root) else {
        return ScannedDaemonProcs { roots: Vec::new(), handlers: Vec::new() };
    };
    let mut candidates = Vec::new();
    for entry in entries.flatten().take(crate::resources::PROC_SCAN_ENTRIES_MAX) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(pid) = name.parse::<u32>() else {
            continue;
        };
        let Ok(comm_raw) = std::fs::read_to_string(entry.path().join("comm")) else {
            continue;
        };
        let comm = comm_raw.trim();
        if comm != "nix-daemon" && comm != "nix" {
            continue;
        }
        let Some(stat) = crate::resources::read_linux_proc_stat(proc_root, pid) else {
            continue;
        };
        candidates.push((pid, comm == "nix-daemon", stat));
    }

    let mut nix_daemon_pids = std::collections::BTreeSet::new();
    for &(pid, is_nix_daemon_comm, _) in &candidates {
        if is_nix_daemon_comm {
            nix_daemon_pids.insert(pid);
        }
    }

    let mut roots = Vec::new();
    let mut root_pids = std::collections::BTreeSet::new();
    for &(pid, is_nix_daemon_comm, stat) in &candidates {
        if roots.len() >= DAEMON_ROOTS_MAX {
            break;
        }
        let is_root = if is_nix_daemon_comm {
            !nix_daemon_pids.contains(&stat.ppid) && !cmdline_is_handler_fork(proc_root, pid)
        } else {
            cmdline_is_nix_daemon_subcommand(proc_root, pid)
        };
        if is_root {
            root_pids.insert(pid);
            roots.push((pid, stat));
        }
    }

    let mut handlers = Vec::new();
    for &(pid, _, stat) in &candidates {
        if handlers.len() >= TRACKED_HANDLERS_MAX {
            break;
        }
        if root_pids.contains(&stat.ppid) && !root_pids.contains(&pid) {
            handlers.push((pid, stat));
        }
    }

    ScannedDaemonProcs { roots, handlers }
}

fn cmdline_is_handler_fork(proc_root: &std::path::Path, pid: u32) -> bool {
    let Ok(raw) = std::fs::read(proc_root.join(pid.to_string()).join("cmdline")) else {
        return false;
    };
    let normalized: String =
        raw.iter().map(|&b| if b == 0 { ' ' } else { char::from(b) }).collect();
    let mut words = normalized.split_ascii_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    let base = first.rsplit('/').next().unwrap_or(first);
    if base != "nix-daemon" {
        return false;
    }
    words.next().is_some_and(|second| second.bytes().all(|b| b.is_ascii_digit()))
}

fn cmdline_is_nix_daemon_subcommand(proc_root: &std::path::Path, pid: u32) -> bool {
    let Ok(raw) = std::fs::read(proc_root.join(pid.to_string()).join("cmdline")) else {
        return false;
    };
    let mut parts = raw.split(|&b| b == 0).filter(|slice| !slice.is_empty());
    let Some(first) = parts.next().and_then(|s| std::str::from_utf8(s).ok()) else {
        return false;
    };
    let base = first.rsplit('/').next().unwrap_or(first);
    if base != "nix" {
        return false;
    }
    for part in parts.take(8) {
        let Ok(arg) = std::str::from_utf8(part) else {
            return false;
        };
        if arg == "daemon" {
            return true;
        }
        if !arg.starts_with('-') {
            return false;
        }
    }
    false
}

fn update_active_handler(
    handler: &mut ActiveHandler,
    handler_pid: u32,
    handler_stat: crate::resources::LinuxProcStat,
    proc_root: &std::path::Path,
    page_size: u64,
    ticks_per_sec: u64,
) {
    scan_handler_drv_fds(proc_root, handler_pid, &mut handler.derivations);

    let descendants = crate::resources::collect_linux_descendants(proc_root, &[handler_pid]);
    let mut snapshot_rss_bytes = 0_u64;
    let mut live_descendants_inclusive_ticks = 0_u64;

    for &pid in &descendants {
        if pid == handler_pid {
            continue;
        }
        if let Some(stat) = crate::resources::read_linux_proc_stat(proc_root, pid) {
            let self_ticks = stat.utime.saturating_add(stat.stime);
            let inclusive = self_ticks.saturating_add(stat.cutime).saturating_add(stat.cstime);
            live_descendants_inclusive_ticks =
                live_descendants_inclusive_ticks.saturating_add(inclusive);
            let key = (pid, stat.starttime);
            if handler.seen_descendant_self_ticks.len() < crate::resources::TRACKED_PIDS_MAX
                || handler.seen_descendant_self_ticks.contains_key(&key)
            {
                let entry = handler.seen_descendant_self_ticks.entry(key).or_insert(0);
                *entry = (*entry).max(self_ticks);
            }
            let rss_from_stat = stat.rss_pages.saturating_mul(page_size);
            let (vm_rss, vm_hwm) = crate::resources::read_linux_proc_status_mem(proc_root, pid);
            let proc_rss = vm_rss.unwrap_or(rss_from_stat);
            snapshot_rss_bytes = snapshot_rss_bytes.saturating_add(proc_rss);
            if let Some(hwm) = vm_hwm {
                handler.peak_memory_bytes = handler.peak_memory_bytes.max(hwm);
            }
        }
    }

    handler.peak_memory_bytes = handler.peak_memory_bytes.max(snapshot_rss_bytes);

    let reaped_children_ticks = handler_stat.cutime.saturating_add(handler_stat.cstime);
    let snapshot_inclusive = reaped_children_ticks.saturating_add(live_descendants_inclusive_ticks);
    handler.peak_inclusive_ticks = handler.peak_inclusive_ticks.max(snapshot_inclusive);

    let sum_seen_self = handler
        .seen_descendant_self_ticks
        .values()
        .fold(0_u64, |sum, &ticks| sum.saturating_add(ticks));
    let best_ticks = handler.peak_inclusive_ticks.max(sum_seen_self);
    handler.cpu_time_usec = ticks_to_usec(best_ticks, ticks_per_sec);
}

fn scan_handler_drv_fds(
    proc_root: &std::path::Path,
    handler_pid: u32,
    derivations: &mut std::collections::BTreeSet<String>,
) {
    if derivations.len() >= HANDLER_DRVS_MAX {
        return;
    }
    let fd_dir = proc_root.join(handler_pid.to_string()).join("fd");
    let Ok(entries) = std::fs::read_dir(fd_dir) else {
        return;
    };
    for entry in entries.flatten().take(HANDLER_FD_SCAN_MAX) {
        if derivations.len() >= HANDLER_DRVS_MAX {
            break;
        }
        let Ok(target) = std::fs::read_link(entry.path()) else {
            continue;
        };
        let Some(target_str) = target.to_str() else {
            continue;
        };
        if let Some(drv_path) = parse_drv_path_from_log_fd_target(target_str) {
            derivations.insert(drv_path);
        }
    }
}

fn read_proc_pss_bytes(proc_root: &std::path::Path, pid: u32) -> Option<u64> {
    let text =
        std::fs::read_to_string(proc_root.join(pid.to_string()).join("smaps_rollup")).ok()?;
    parse_smaps_rollup_pss_bytes(&text)
}

fn parse_smaps_rollup_pss_bytes(text: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix("Pss:"))
        .and_then(|rest| rest.trim().strip_suffix("kB"))
        .and_then(|kib| kib.trim().parse::<u64>().ok())
        .map(|kib| kib.saturating_mul(1024))
}

fn ticks_to_usec(ticks: u64, ticks_per_sec: u64) -> u64 {
    if ticks == 0 || ticks_per_sec == 0 {
        return 0;
    }
    let scaled = u128::from(ticks).saturating_mul(1_000_000) / u128::from(ticks_per_sec);
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

fn bytes_to_mib_clamped(bytes: u64) -> u32 {
    u32::try_from(bytes / MIB)
        .unwrap_or(crate::headroom::MEMORY_MIB_MAX)
        .min(crate::headroom::MEMORY_MIB_MAX)
}

fn bind_observer_socket(
    socket_path: &std::path::Path,
    socket_mode: u32,
) -> Result<(tokio::net::UnixListener, u64, u64), ObserverError> {
    if !socket_path.is_absolute() || socket_path.parent().is_none() {
        return Err(ObserverError::InvalidSocketPath(socket_path.to_path_buf()));
    }
    match std::fs::symlink_metadata(socket_path) {
        Ok(meta) if meta.file_type().is_socket() => {},
        Ok(_) => return Err(ObserverError::NotASocket(socket_path.to_path_buf())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(source) => {
            return Err(ObserverError::Bind { path: socket_path.to_path_buf(), source });
        },
    }

    let pid = std::process::id();
    let candidate_tmp = socket_path.with_extension(format!("tmp.{pid}"));
    let use_atomic_rename =
        candidate_tmp.as_os_str().len() <= SUN_PATH_SAFE_MAX && candidate_tmp != socket_path;

    let listener = if use_atomic_rename {
        if let Ok(meta) = std::fs::symlink_metadata(&candidate_tmp) {
            if meta.file_type().is_socket() {
                drop(std::fs::remove_file(&candidate_tmp));
            } else {
                return Err(ObserverError::NotASocket(candidate_tmp));
            }
        }
        let bound = tokio::net::UnixListener::bind(&candidate_tmp)
            .map_err(|source| ObserverError::Bind { path: candidate_tmp.clone(), source })?;
        std::fs::set_permissions(&candidate_tmp, std::fs::Permissions::from_mode(socket_mode))
            .map_err(|source| {
                drop(std::fs::remove_file(&candidate_tmp));
                ObserverError::Permissions { path: candidate_tmp.clone(), source }
            })?;
        std::fs::rename(&candidate_tmp, socket_path).map_err(|source| {
            drop(std::fs::remove_file(&candidate_tmp));
            ObserverError::Rename { path: socket_path.to_path_buf(), source }
        })?;
        bound
    } else {
        if let Ok(meta) = std::fs::symlink_metadata(socket_path)
            && meta.file_type().is_socket()
        {
            std::fs::remove_file(socket_path).map_err(|source| ObserverError::Bind {
                path: socket_path.to_path_buf(),
                source,
            })?;
        }
        let bound = tokio::net::UnixListener::bind(socket_path)
            .map_err(|source| ObserverError::Bind { path: socket_path.to_path_buf(), source })?;
        std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(socket_mode))
            .map_err(|source| ObserverError::Permissions {
                path: socket_path.to_path_buf(),
                source,
            })?;
        bound
    };

    let meta = std::fs::symlink_metadata(socket_path)
        .map_err(|source| ObserverError::Bind { path: socket_path.to_path_buf(), source })?;
    Ok((listener, meta.dev(), meta.ino()))
}

fn cleanup_observer_socket(socket_path: &std::path::Path, expected_dev: u64, expected_ino: u64) {
    if let Ok(meta) = std::fs::symlink_metadata(socket_path)
        && meta.file_type().is_socket()
        && meta.dev() == expected_dev
        && meta.ino() == expected_ino
    {
        drop(std::fs::remove_file(socket_path));
    }
}

fn serialize_snapshot_bytes(snapshot: &ObserverSnapshot) -> std::sync::Arc<Vec<u8>> {
    match serde_json::to_vec(snapshot) {
        Ok(mut bytes) if bytes.len() < SNAPSHOT_MAX_BYTES => {
            bytes.push(b'\n');
            std::sync::Arc::new(bytes)
        },
        Ok(_) => {
            let trimmed = ObserverSnapshot {
                version: snapshot.version,
                now_ms: snapshot.now_ms,
                headroom: snapshot.headroom,
                handlers: Vec::new(),
            };
            let mut bytes = serde_json::to_vec(&trimmed).unwrap_or_default();
            bytes.push(b'\n');
            std::sync::Arc::new(bytes)
        },
        Err(error) => {
            tracing::warn!(%error, "failed to serialize observer snapshot");
            std::sync::Arc::new(Vec::new())
        },
    }
}

pub async fn serve_observer(
    config: ObserverConfig,
    shutdown: tokio_util::sync::CancellationToken,
) -> Result<(), ObserverError> {
    let (listener, sock_dev, sock_ino) =
        bind_observer_socket(&config.socket_path, config.socket_mode)?;
    let page_size = u64::try_from(rustix::param::page_size()).unwrap_or(4096);
    let ticks_per_sec = rustix::param::clock_ticks_per_second().max(1);
    let started = std::time::Instant::now();

    let mut state = ObserverState::new(
        config.daemon_memory_limit_bytes,
        config.daemon_cpu_limit_millicores,
        config.daemon_cgroup.clone(),
    );
    state.sample_once(
        std::path::Path::new("/proc"),
        std::path::Path::new("/sys/fs/cgroup"),
        0,
        page_size,
        ticks_per_sec,
    );
    let initial_bytes = serialize_snapshot_bytes(&state.snapshot());
    let shared_payload = std::sync::Arc::new(std::sync::Mutex::new(initial_bytes));

    tracing::info!(
        socket = %config.socket_path.display(),
        sample_interval_ms = config.sample_interval.as_millis(),
        "nix-daemon observer listening"
    );

    let sampler_payload = std::sync::Arc::clone(&shared_payload);
    let sampler_shutdown = shutdown.clone();
    let sample_interval = config.sample_interval;
    let sampler_task = tokio::spawn(async move {
        let mut interval = tokio::time::interval(sample_interval);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;
        loop {
            tokio::select! {
                biased;
                () = sampler_shutdown.cancelled() => break,
                _ = interval.tick() => {
                    let now_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    state.sample_once(
                        std::path::Path::new("/proc"),
                        std::path::Path::new("/sys/fs/cgroup"),
                        now_ms,
                        page_size,
                        ticks_per_sec,
                    );
                    let bytes = serialize_snapshot_bytes(&state.snapshot());
                    let mut guard = sampler_payload
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    *guard = bytes;
                },
            }
        }
    });

    let client_permits = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_CLIENTS));
    loop {
        tokio::select! {
            biased;
            () = shutdown.cancelled() => break,
            accepted = listener.accept() => {
                match accepted {
                    Ok((mut stream, _)) => {
                        let Ok(permit) = std::sync::Arc::clone(&client_permits).try_acquire_owned()
                        else {
                            drop(stream);
                            continue;
                        };
                        let payload = {
                            let guard = shared_payload
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            std::sync::Arc::clone(&guard)
                        };
                        tokio::spawn(async move {
                            let _permit = permit;
                            drop(tokio::time::timeout(
                                CLIENT_WRITE_TIMEOUT,
                                async {
                                    stream.write_all(&payload).await?;
                                    stream.shutdown().await
                                },
                            ).await);
                        });
                    },
                    Err(error) => {
                        tracing::warn!(%error, "observer accept failed");
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    },
                }
            },
        }
    }

    drop(sampler_task.await);
    drop(listener);
    cleanup_observer_socket(&config.socket_path, sock_dev, sock_ino);
    Ok(())
}

pub async fn run_observer_until_signal(config: ObserverConfig) -> Result<(), ObserverError> {
    let shutdown = tokio_util::sync::CancellationToken::new();
    let signal_shutdown = shutdown.clone();
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(ObserverError::Signal)?;
    let mut sigint = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
        .map_err(ObserverError::Signal)?;
    let signal_task = tokio::spawn(async move {
        tokio::select! {
            _ = sigterm.recv() => {},
            _ = sigint.recv() => {},
        }
        signal_shutdown.cancel();
    });
    let result = serve_observer(config, shutdown).await;
    signal_task.abort();
    result
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt as _;

    fn sample_drv(tag: &str) -> String {
        let mut hash = String::with_capacity(32);
        while hash.len() < 32 {
            hash.push('a');
        }
        format!("/nix/store/{hash}-{tag}.drv")
    }

    fn write_proc_entry(
        proc_root: &std::path::Path,
        pid: u32,
        parent_pid: u32,
        comm: &str,
        cmdline: &[u8],
        user_ticks: u64,
        sys_ticks: u64,
        child_user_ticks: u64,
        child_sys_ticks: u64,
        starttime: u64,
        rss_kib: u64,
        hwm_kib: u64,
        pss_kib: Option<u64>,
        children: &[u32],
    ) {
        let dir = proc_root.join(pid.to_string());
        std::fs::create_dir_all(dir.join(format!("task/{pid}"))).unwrap();
        std::fs::create_dir_all(dir.join("fd")).unwrap();
        std::fs::write(dir.join("comm"), format!("{comm}\n")).unwrap();
        std::fs::write(dir.join("cmdline"), cmdline).unwrap();
        let rss_pages = rss_kib / 4;
        std::fs::write(
            dir.join("stat"),
            format!(
                "{pid} ({comm}) S {parent_pid} {pid} {pid} 0 -1 0 0 0 0 0 {user_ticks} \
                 {sys_ticks} {child_user_ticks} {child_sys_ticks} 20 0 1 0 {starttime} 0 \
                 {rss_pages} 0\n"
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("status"),
            format!("Name:\t{comm}\nVmHWM:\t{hwm_kib} kB\nVmRSS:\t{rss_kib} kB\n"),
        )
        .unwrap();
        if let Some(pss) = pss_kib {
            std::fs::write(
                dir.join("smaps_rollup"),
                format!("0000-ffff ---p 0 00:00 0 [rollup]\nRss:\t{rss_kib} kB\nPss:\t{pss} kB\n"),
            )
            .unwrap();
        }
        let children_str = children.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
        std::fs::write(dir.join(format!("task/{pid}/children")), children_str).unwrap();
    }

    #[test]
    fn parses_drv_path_from_nix_log_fd_targets() {
        assert_eq!(
            super::parse_drv_path_from_log_fd_target(
                "/nix/var/log/nix/drvs/z8/za7v2ncqs5qz03861yy3ah693crr2r-same-drv.drv.bz2"
            ),
            Some("/nix/store/z8za7v2ncqs5qz03861yy3ah693crr2r-same-drv.drv".to_owned())
        );
        assert_eq!(
            super::parse_drv_path_from_log_fd_target(
                "/tmp/root/nix/var/log/nix/drvs/c4/9nm26zp53ld33w4k5rik95aww3m1yc-top.drv"
            ),
            Some("/nix/store/c49nm26zp53ld33w4k5rik95aww3m1yc-top.drv".to_owned())
        );
        assert_eq!(
            super::parse_drv_path_from_log_fd_target(
                "/nix/var/log/nix/drvs/c4/9nm26zp53ld33w4k5rik95aww3m1yc-top.drv.zst (deleted)"
            ),
            Some("/nix/store/c49nm26zp53ld33w4k5rik95aww3m1yc-top.drv".to_owned())
        );
        assert_eq!(super::parse_drv_path_from_log_fd_target("/nix/store/foo-bar.lock"), None);
        assert_eq!(
            super::parse_drv_path_from_log_fd_target("/nix/var/log/nix/drvs/zz/short-bad.drv.bz2"),
            None
        );
        assert_eq!(
            super::parse_drv_path_from_log_fd_target(
                "/nix/var/log/nix/drvs/ab/../../etc/passwd.drv.bz2"
            ),
            None
        );
    }

    #[test]
    fn parses_nix_building_stderr_lines_and_rejects_forged_builder_output() {
        let drv = "/nix/store/zyyv19ljvs8jlqdvzfshcfkwvgbv0dgc-log-prefix-test.drv";
        assert_eq!(
            super::parse_nix_building_drv_line(&format!("building '{drv}'...")),
            Some(drv.to_owned())
        );
        assert_eq!(
            super::parse_nix_building_drv_line(&format!("checking outputs of '{drv}'...")),
            Some(drv.to_owned())
        );
        assert_eq!(
            super::parse_nix_building_drv_line(&format!("\x1b[1mbuilding '{drv}'...\x1b[0m")),
            Some(drv.to_owned())
        );
        assert_eq!(
            super::parse_nix_building_drv_line(&format!("log-prefix-test> building '{drv}'...")),
            None
        );
        assert_eq!(super::parse_nix_building_drv_line(&format!("  building '{drv}'...")), None);
        assert_eq!(
            super::parse_nix_building_drv_line("building '/nix/store/short-bad.drv'..."),
            None
        );
    }

    #[test]
    fn stderr_scanner_handles_chunk_boundaries() {
        let set = std::sync::Arc::new(std::sync::Mutex::new(super::ObservedDrvSet::default()));
        let mut scanner = super::StderrDrvLineScanner::new(std::sync::Arc::clone(&set));
        let drv = "/nix/store/zyyv19ljvs8jlqdvzfshcfkwvgbv0dgc-chunked.drv";
        let fake = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-fake.drv";
        let line = format!("building '{drv}'...\nfake> building '{fake}'...\n");
        for chunk in line.as_bytes().chunks(7) {
            scanner.push(chunk);
        }
        scanner.finish();
        let captured = set.lock().unwrap().snapshot();
        assert_eq!(captured.len(), 1);
        assert!(captured.contains(drv));
    }

    #[test]
    fn observer_separates_concurrent_handlers_and_counts_all_in_headroom() {
        let root = std::env::temp_dir().join(format!("garimpo-obs-{}", uuid::Uuid::new_v4()));
        let proc_root = root.join("proc");
        let cgroup_root = root.join("cgroup");
        std::fs::create_dir_all(&proc_root).unwrap();
        std::fs::create_dir_all(&cgroup_root).unwrap();

        let drv_a = "/nix/store/11111111111111111111111111111111-job-a.drv";
        let drv_b = "/nix/store/22222222222222222222222222222222-job-b.drv";
        let drv_gh = "/nix/store/33333333333333333333333333333333-gh-runner.drv";

        write_proc_entry(
            &proc_root,
            2,
            1,
            "nix-daemon",
            b"nix-daemon\0",
            10,
            5,
            0,
            0,
            100,
            20_480,
            20_480,
            Some(10_240),
            &[10, 20, 30],
        );
        write_proc_entry(
            &proc_root,
            10,
            2,
            "nix-daemon",
            b"nix-daemon 0\0",
            5,
            2,
            0,
            0,
            200,
            20_480,
            20_480,
            Some(4_096),
            &[11],
        );
        write_proc_entry(
            &proc_root,
            11,
            10,
            "rustc",
            b"rustc\0",
            100,
            20,
            0,
            0,
            210,
            204_800,
            256_000,
            Some(204_800),
            &[],
        );
        std::os::unix::fs::symlink(
            "/nix/var/log/nix/drvs/11/111111111111111111111111111111-job-a.drv.bz2",
            proc_root.join("10/fd/26"),
        )
        .unwrap();

        write_proc_entry(
            &proc_root,
            20,
            2,
            "nix-daemon",
            b"nix-daemon 0\0",
            3,
            1,
            0,
            0,
            220,
            20_480,
            20_480,
            Some(4_096),
            &[21],
        );
        write_proc_entry(
            &proc_root,
            21,
            20,
            "cc",
            b"cc\0",
            40,
            10,
            0,
            0,
            230,
            102_400,
            102_400,
            Some(102_400),
            &[],
        );
        std::os::unix::fs::symlink(
            "/nix/var/log/nix/drvs/22/222222222222222222222222222222-job-b.drv.bz2",
            proc_root.join("20/fd/26"),
        )
        .unwrap();

        write_proc_entry(
            &proc_root,
            30,
            2,
            "nix-daemon",
            b"nix-daemon 0\0",
            2,
            1,
            0,
            0,
            240,
            20_480,
            20_480,
            Some(4_096),
            &[31],
        );
        write_proc_entry(
            &proc_root,
            31,
            30,
            "gh-build",
            b"gh-build\0",
            300,
            50,
            0,
            0,
            250,
            512_000,
            512_000,
            Some(512_000),
            &[],
        );
        std::os::unix::fs::symlink(
            "/nix/var/log/nix/drvs/33/333333333333333333333333333333-gh-runner.drv.bz2",
            proc_root.join("30/fd/26"),
        )
        .unwrap();

        let limit_bytes = 2 * 1024 * 1024 * 1024_u64;
        let mut state = super::ObserverState::new(Some(limit_bytes), Some(4_000), None);
        state.sample_once(&proc_root, &cgroup_root, 0, 4096, 100);

        let snap = state.snapshot();
        assert_eq!(snap.handlers.len(), 3);
        let by_id: std::collections::BTreeMap<u64, super::ObservedHandler> =
            snap.handlers.iter().cloned().map(|h| (h.id, h)).collect();

        let obs_a = std::collections::BTreeSet::from([drv_a.to_owned()]);
        let obs_b = std::collections::BTreeSet::from([drv_b.to_owned()]);
        let matched_a = super::match_handler_for_build(&by_id, drv_a, &obs_a).unwrap();
        let matched_b = super::match_handler_for_build(&by_id, drv_b, &obs_b).unwrap();
        assert_eq!(matched_a.peak_memory_bytes, 256_000 * 1024);
        assert_eq!(matched_a.cpu_time_usec, 1_200_000);
        assert_eq!(matched_b.peak_memory_bytes, 102_400 * 1024);
        assert_eq!(matched_b.cpu_time_usec, 500_000);
        assert!(!matched_a.derivations.iter().any(|d| d == drv_gh));
        assert!(!matched_b.derivations.iter().any(|d| d == drv_gh));

        assert_eq!(snap.headroom.memory_limit_mib, Some(2_048));
        assert!(snap.headroom.memory_used_mib.unwrap() >= 800);
        assert!(snap.headroom.memory_available_mib.unwrap() <= 1_250);

        write_proc_entry(
            &proc_root,
            11,
            10,
            "rustc",
            b"rustc\0",
            200,
            20,
            0,
            0,
            210,
            204_800,
            256_000,
            Some(204_800),
            &[],
        );
        write_proc_entry(
            &proc_root,
            31,
            30,
            "gh-build",
            b"gh-build\0",
            400,
            50,
            0,
            0,
            250,
            512_000,
            512_000,
            Some(512_000),
            &[],
        );
        state.sample_once(&proc_root, &cgroup_root, 1_000, 4096, 100);
        let snap2 = state.snapshot();
        assert_eq!(snap2.headroom.cpu_used_millicores, Some(2_000));
        assert_eq!(snap2.headroom.cores_free_millicores, Some(2_000));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn validates_and_rejects_corrupt_or_out_of_bounds_snapshots() {
        let valid = super::ObserverSnapshot {
            version: super::PROTOCOL_VERSION,
            now_ms: 100,
            headroom: super::DaemonHeadroomSnapshot {
                memory_limit_mib: Some(16_384),
                memory_used_mib: Some(4_096),
                memory_available_mib: Some(12_288),
                cpu_limit_millicores: Some(18_000),
                cpu_used_millicores: Some(2_000),
                cores_free_millicores: Some(16_000),
            },
            handlers: vec![super::ObservedHandler {
                id: 1,
                active: true,
                started_ms: 10,
                last_seen_ms: 100,
                derivations: vec![sample_drv("ok")],
                peak_memory_bytes: 64 * 1024 * 1024,
                cpu_time_usec: 500_000,
            }],
        };
        let bytes = serde_json::to_vec(&valid).unwrap();
        assert_eq!(super::parse_and_validate_snapshot(&bytes), Some(valid.clone()));

        let mut bad_ver = valid.clone();
        bad_ver.version = 99;
        assert_eq!(
            super::parse_and_validate_snapshot(&serde_json::to_vec(&bad_ver).unwrap()),
            None
        );

        let mut bad_mem = valid.clone();
        bad_mem.handlers[0].peak_memory_bytes = super::PEAK_MEMORY_BYTES_MAX + 1;
        assert_eq!(
            super::parse_and_validate_snapshot(&serde_json::to_vec(&bad_mem).unwrap()),
            None
        );

        let mut bad_drv = valid;
        bad_drv.handlers[0].derivations = vec!["/etc/passwd".to_owned()];
        assert_eq!(
            super::parse_and_validate_snapshot(&serde_json::to_vec(&bad_drv).unwrap()),
            None
        );

        assert_eq!(super::parse_and_validate_snapshot(b"{not json"), None);
        assert_eq!(super::parse_and_validate_snapshot(b""), None);
    }

    #[tokio::test]
    async fn client_handles_absent_stalled_and_garbage_sockets_without_failing() {
        let dir = std::env::temp_dir()
            .join(format!("obs-fault-{}", &uuid::Uuid::new_v4().as_simple().to_string()[..10]));
        std::fs::create_dir_all(&dir).unwrap();

        let missing = dir.join("missing.sock");
        assert_eq!(
            super::fetch_snapshot(&missing, std::time::Duration::from_millis(100)).await,
            Err(super::FetchError::Failed)
        );

        let garbage_sock = dir.join("garbage.sock");
        let garbage_listener = tokio::net::UnixListener::bind(&garbage_sock).unwrap();
        let garbage_task = tokio::spawn(async move {
            let (mut conn, _) = garbage_listener.accept().await.unwrap();
            let _ = conn.write_all(b"not-valid-json-at-all\n").await;
        });
        assert_eq!(
            super::fetch_snapshot(&garbage_sock, std::time::Duration::from_millis(200)).await,
            Err(super::FetchError::Failed)
        );
        garbage_task.await.unwrap();

        let stall_sock = dir.join("stall.sock");
        let stall_listener = tokio::net::UnixListener::bind(&stall_sock).unwrap();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let stall_task = tokio::spawn(async move {
            let (_conn, _) = stall_listener.accept().await.unwrap();
            let _ = release_rx.await;
        });
        assert_eq!(
            super::fetch_snapshot(&stall_sock, std::time::Duration::from_millis(60)).await,
            Err(super::FetchError::TimedOut)
        );
        let _ = release_tx.send(());
        stall_task.await.unwrap();

        let _ = std::fs::remove_dir_all(&dir);
    }
}
