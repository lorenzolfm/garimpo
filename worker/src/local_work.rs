#[cfg(target_os = "linux")]
const CLEAR_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(target_os = "linux")]
const CLEAR_RETRY_AFTER: std::time::Duration = std::time::Duration::from_millis(20);
#[cfg(target_os = "linux")]
const CLEAN_SCANS: u8 = 2;
#[cfg(target_os = "linux")]
const ORPHAN_SCAN_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(target_os = "linux")]
const ORPHAN_MIN_DEAD_AGE: std::time::Duration = std::time::Duration::from_secs(60);
#[cfg(target_os = "linux")]
const ORPHAN_PROC_SCAN_ENTRIES_MAX: usize = 65_536;
#[cfg(target_os = "linux")]
const ORPHAN_CANDIDATES_MAX: usize = 4_096;
#[cfg(target_os = "linux")]
const DEAD_CHILDREN_WARN_THRESHOLD: usize = 256;
#[cfg(target_os = "linux")]
const DEAD_CHILDREN_WARN_SCANS: u32 = 3;

#[cfg(target_os = "linux")]
const _: () = assert!(CLEAR_RETRY_AFTER.as_millis() < CLEAR_WITHIN.as_millis());
#[cfg(target_os = "linux")]
const _: () = assert!(CLEAN_SCANS > 0);
#[cfg(target_os = "linux")]
const _: () = assert!(!ORPHAN_SCAN_INTERVAL.is_zero());
#[cfg(target_os = "linux")]
const _: () = assert!(ORPHAN_SCAN_INTERVAL.as_secs() <= ORPHAN_MIN_DEAD_AGE.as_secs());
#[cfg(target_os = "linux")]
const _: () = assert!(ORPHAN_MIN_DEAD_AGE.as_secs() >= 60);
#[cfg(target_os = "linux")]
const _: () = assert!(ORPHAN_PROC_SCAN_ENTRIES_MAX > 0);
#[cfg(target_os = "linux")]
const _: () = assert!(ORPHAN_CANDIDATES_MAX > 0);
#[cfg(target_os = "linux")]
const _: () = assert!(DEAD_CHILDREN_WARN_THRESHOLD > 0);
#[cfg(target_os = "linux")]
const _: () = assert!(DEAD_CHILDREN_WARN_THRESHOLD <= ORPHAN_CANDIDATES_MAX);
#[cfg(target_os = "linux")]
const _: () = assert!(DEAD_CHILDREN_WARN_SCANS >= 2);

#[derive(Debug)]
pub enum AloneError {
    Uncontained,
    StillRunning(Vec<i32>),
    Scan(std::io::Error),
}

impl std::fmt::Display for AloneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Uncontained => f.write_str(
                "this worker's host offers no way to find the processes that earlier jobs left",
            ),
            Self::StillRunning(pids) => {
                write!(f, "processes of earlier jobs could not be killed: {pids:?}")
            },
            Self::Scan(error) => write!(f, "could not list the worker's processes: {error}"),
        }
    }
}

impl std::error::Error for AloneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Scan(error) => Some(error),
            Self::Uncontained | Self::StillRunning(_) => None,
        }
    }
}

#[derive(Debug)]
pub struct LocalWork {
    lock: std::sync::Arc<tokio::sync::RwLock<()>>,
    #[cfg(target_os = "linux")]
    reaper: std::sync::Arc<tokio::sync::Mutex<OrphanReaper>>,
    contained: bool,
}

#[derive(Debug)]
enum Hold {
    Nothing,
    Shared { _guard: tokio::sync::OwnedRwLockReadGuard<()> },
    Alone { _guard: tokio::sync::OwnedRwLockWriteGuard<()> },
}

#[derive(Debug)]
pub struct Turn {
    lock: std::sync::Arc<tokio::sync::RwLock<()>>,
    #[cfg(target_os = "linux")]
    reaper: std::sync::Arc<tokio::sync::Mutex<OrphanReaper>>,
    contained: bool,
    hold: Hold,
}

#[derive(Debug)]
pub(crate) struct TrackedChild {
    #[cfg(target_os = "linux")]
    pid: Option<i32>,
}

impl TrackedChild {
    #[must_use]
    pub(crate) const fn empty() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            pid: None,
        }
    }

    #[must_use]
    pub(crate) fn from_child(child: &tokio::process::Child) -> Self {
        let mut tracked = Self::empty();
        tracked.track_child(child);
        tracked
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn track_child(&mut self, child: &tokio::process::Child) {
        if let Some(pid) = child.id().and_then(|id| i32::try_from(id).ok())
            && pid > 0
        {
            self.track_pid(pid);
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn track_child(&mut self, _child: &tokio::process::Child) {
        *self = Self::empty();
    }

    #[cfg(target_os = "linux")]
    fn track_pid(&mut self, pid: i32) {
        if let Some(previous) = self.pid.replace(pid) {
            unregister_tracked_child(previous);
        }
        register_tracked_child(pid);
    }
}

#[cfg(target_os = "linux")]
impl Drop for TrackedChild {
    fn drop(&mut self) {
        if let Some(pid) = self.pid.take() {
            unregister_tracked_child(pid);
        }
    }
}

impl LocalWork {
    #[must_use]
    pub fn contain() -> Self {
        let contained = match hide_memory_and_adopt_orphans() {
            Ok(contained) => contained,
            Err(error) => {
                tracing::warn!(%error, "could not contain jobs; refusing steps with secrets");
                false
            },
        };
        Self {
            lock: std::sync::Arc::default(),
            #[cfg(target_os = "linux")]
            reaper: std::sync::Arc::new(tokio::sync::Mutex::new(OrphanReaper::new(
                ReaperPolicy::DEFAULT,
            ))),
            contained,
        }
    }

    #[must_use]
    pub const fn is_contained(&self) -> bool {
        self.contained
    }

    pub async fn share(&self) -> Turn {
        let guard = std::sync::Arc::clone(&self.lock).read_owned().await;
        Turn {
            lock: std::sync::Arc::clone(&self.lock),
            #[cfg(target_os = "linux")]
            reaper: std::sync::Arc::clone(&self.reaper),
            contained: self.contained,
            hold: Hold::Shared { _guard: guard },
        }
    }

    #[must_use]
    pub fn postpone(&self) -> Turn {
        Turn {
            lock: std::sync::Arc::clone(&self.lock),
            #[cfg(target_os = "linux")]
            reaper: std::sync::Arc::clone(&self.reaper),
            contained: self.contained,
            hold: Hold::Nothing,
        }
    }

    pub fn reap_if_idle(&self) {
        #[cfg(target_os = "linux")]
        if self.contained
            && let Ok(alone) = self.lock.try_write()
            && let Ok(mut reaper) = self.reaper.try_lock()
        {
            match reap_orphans_idle(&mut reaper) {
                Ok(reaped) if reaped > 0 => {
                    tracing::info!(reaped, "reaped orphaned child processes while idle");
                },
                Ok(_) => {},
                Err(error) => {
                    tracing::warn!(%error, "could not reap the processes that jobs left");
                },
            }
            drop(reaper);
            drop(alone);
        }
        #[cfg(not(target_os = "linux"))]
        if self.contained
            && let Ok(alone) = self.lock.try_write()
        {
            drop(alone);
        }
    }

    pub async fn reap_orphans_periodically(&self, shutdown: tokio_util::sync::CancellationToken) {
        if !self.contained {
            return;
        }
        #[cfg(target_os = "linux")]
        self.reap_orphans_at_interval(ORPHAN_SCAN_INTERVAL, shutdown).await;
        #[cfg(not(target_os = "linux"))]
        {
            drop(shutdown);
            std::future::ready(()).await;
        }
    }

    #[cfg(target_os = "linux")]
    async fn reap_orphans_at_interval(
        &self,
        interval: std::time::Duration,
        shutdown: tokio_util::sync::CancellationToken,
    ) {
        assert!(!interval.is_zero(), "orphan scan interval must be positive");
        let mut ticks = tokio::time::interval(interval);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticks.tick().await;
        loop {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => return,
                _ = ticks.tick() => {},
            }
            self.scan_and_reap_orphans_at(tokio::time::Instant::now()).await;
        }
    }

    #[cfg(target_os = "linux")]
    async fn scan_and_reap_orphans_at(&self, now: tokio::time::Instant) -> Option<ScanReport> {
        if !self.contained {
            return None;
        }
        let Ok(mut reaper) = std::sync::Arc::clone(&self.reaper).try_lock_owned() else {
            return None;
        };
        let joined = tokio::task::spawn_blocking(move || {
            let policy = reaper.policy;
            let report = reaper.scan_and_reap(now);
            drop(reaper);
            (policy, report)
        })
        .await;
        match joined {
            Ok((policy, Ok(report))) => {
                log_scan_report(report, policy);
                Some(report)
            },
            Ok((_, Err(error))) => {
                tracing::warn!(%error, "could not scan for orphaned child processes");
                None
            },
            Err(error) => {
                tracing::warn!(%error, "orphan reaper blocking scan failed");
                None
            },
        }
    }
}

impl Turn {
    pub fn leave(&mut self) {
        self.hold = Hold::Nothing;
    }

    pub async fn share(&mut self) {
        if matches!(self.hold, Hold::Nothing) {
            let guard = std::sync::Arc::clone(&self.lock).read_owned().await;
            self.hold = Hold::Shared { _guard: guard };
        }
    }

    pub async fn go_alone(&mut self) -> Result<(), AloneError> {
        if !self.contained {
            return Err(AloneError::Uncontained);
        }
        self.leave();
        let guard = std::sync::Arc::clone(&self.lock).write_owned().await;
        self.hold = Hold::Alone { _guard: guard };
        self.clear().await
    }

    #[must_use]
    pub const fn is_alone(&self) -> bool {
        matches!(self.hold, Hold::Alone { .. })
    }

    pub async fn clear(&self) -> Result<(), AloneError> {
        assert!(self.is_alone(), "clearing would kill the processes of other jobs");
        #[cfg(target_os = "linux")]
        {
            let mut reaper = self.reaper.lock().await;
            let result = clear_processes(&mut reaper).await;
            drop(reaper);
            result
        }
        #[cfg(not(target_os = "linux"))]
        clear_processes().await
    }
}

#[cfg(target_os = "linux")]
fn tracked_children() -> &'static std::sync::Mutex<std::collections::BTreeMap<i32, usize>> {
    static TRACKED: std::sync::OnceLock<std::sync::Mutex<std::collections::BTreeMap<i32, usize>>> =
        std::sync::OnceLock::new();
    TRACKED.get_or_init(|| std::sync::Mutex::new(std::collections::BTreeMap::new()))
}

#[cfg(target_os = "linux")]
fn register_tracked_child(pid: i32) {
    assert!(pid > 0, "tracked child pid must be positive");
    let mut tracked = tracked_children().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let count = tracked.entry(pid).or_insert(0);
    *count = count.saturating_add(1);
}

#[cfg(target_os = "linux")]
fn unregister_tracked_child(pid: i32) {
    let mut tracked = tracked_children().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let std::collections::btree_map::Entry::Occupied(mut entry) = tracked.entry(pid) {
        if *entry.get() <= 1 {
            entry.remove();
        } else {
            *entry.get_mut() -= 1;
        }
    }
}

#[cfg(target_os = "linux")]
fn is_tracked_child(pid: i32) -> bool {
    tracked_children().lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(&pid)
}

#[cfg(target_os = "linux")]
fn hide_memory_and_adopt_orphans() -> std::io::Result<bool> {
    rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
    rustix::process::set_child_subreaper(Some(rustix::process::getpid()))?;
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
#[expect(clippy::unnecessary_wraps, reason = "matches the signature on Linux")]
const fn hide_memory_and_adopt_orphans() -> std::io::Result<bool> {
    Ok(false)
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Process {
    pid: i32,
    parent: i32,
    group: i32,
    start_time: u64,
    dead: bool,
}

#[cfg(target_os = "linux")]
impl Process {
    fn parse(stat: &str) -> Option<Self> {
        let (head, tail) = stat.rsplit_once(')')?;
        let pid = head.split_once(' ')?.0.parse().ok()?;
        let mut fields = tail.split_ascii_whitespace();
        let state = fields.next()?;
        let parent = fields.next()?.parse().ok()?;
        let group = fields.next()?.parse().ok()?;
        let threads: u32 = fields.nth(14)?.parse().ok()?;
        let start_time: u64 = fields.nth(1)?.parse().ok()?;
        Some(Self {
            pid,
            parent,
            group,
            start_time,
            dead: matches!(state, "Z" | "X") && threads <= 1,
        })
    }

    const fn identity(self) -> ProcessIdentity {
        ProcessIdentity { pid: self.pid, start_time: self.start_time }
    }
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ProcessIdentity {
    pid: i32,
    start_time: u64,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy)]
struct ReaperPolicy {
    min_dead_age: std::time::Duration,
    candidates_max: usize,
    proc_entries_max: usize,
    warn_threshold: usize,
    warn_after_scans: u32,
}

#[cfg(target_os = "linux")]
impl ReaperPolicy {
    const DEFAULT: Self = Self {
        min_dead_age: ORPHAN_MIN_DEAD_AGE,
        candidates_max: ORPHAN_CANDIDATES_MAX,
        proc_entries_max: ORPHAN_PROC_SCAN_ENTRIES_MAX,
        warn_threshold: DEAD_CHILDREN_WARN_THRESHOLD,
        warn_after_scans: DEAD_CHILDREN_WARN_SCANS,
    };
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScanReport {
    reaped: usize,
    remaining_dead: usize,
    candidates: usize,
    warn: bool,
    truncated: bool,
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
struct DirectDeadScan {
    dead_children: Vec<Process>,
    truncated: bool,
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
struct OrphanReaper {
    policy: ReaperPolicy,
    candidates: std::collections::BTreeMap<ProcessIdentity, tokio::time::Instant>,
    consecutive_high_dead_scans: u32,
}

#[cfg(target_os = "linux")]
impl OrphanReaper {
    fn new(policy: ReaperPolicy) -> Self {
        assert!(policy.candidates_max > 0, "candidate bound must be positive");
        assert!(policy.proc_entries_max > 0, "proc scan bound must be positive");
        assert!(policy.warn_after_scans > 0, "warn scan count must be positive");
        Self {
            policy,
            candidates: std::collections::BTreeMap::new(),
            consecutive_high_dead_scans: 0,
        }
    }

    fn scan_and_reap(&mut self, now: tokio::time::Instant) -> std::io::Result<ScanReport> {
        let worker = rustix::process::getpid().as_raw_nonzero().get();
        let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
        let scan = scan_direct_dead_children(worker, self.policy.proc_entries_max)?;
        self.process_scan(now, worker, own_group, scan, is_tracked_child, waitpid_nohang)
    }

    fn process_scan<T, R>(
        &mut self,
        now: tokio::time::Instant,
        worker: i32,
        own_group: i32,
        scan: DirectDeadScan,
        is_tracked: T,
        mut reap_pid: R,
    ) -> std::io::Result<ScanReport>
    where
        T: Fn(i32) -> bool,
        R: FnMut(i32) -> std::io::Result<bool>,
    {
        let mut total_dead = 0_usize;
        let mut eligible = std::collections::BTreeSet::new();
        let mut observed_pids = std::collections::BTreeMap::new();
        for process in scan.dead_children {
            if process.parent != worker || !process.dead {
                continue;
            }
            total_dead = total_dead.saturating_add(1);
            observed_pids.insert(process.pid, process.start_time);
            if process.group != own_group && !is_tracked(process.pid) {
                eligible.insert(process.identity());
            }
        }

        if scan.truncated {
            self.candidates.retain(|id, _| {
                if is_tracked(id.pid) {
                    return false;
                }
                observed_pids.get(&id.pid).is_none_or(|&start_time| start_time == id.start_time)
            });
        } else {
            self.candidates.retain(|id, _| eligible.contains(id));
        }

        let mut ready = Vec::new();
        let mut unseen = Vec::new();
        for id in eligible {
            if let Some(&first_seen) = self.candidates.get(&id) {
                if now.saturating_duration_since(first_seen) >= self.policy.min_dead_age {
                    ready.push(id);
                }
            } else {
                unseen.push(id);
            }
        }

        let mut reaped = 0_usize;
        for id in ready {
            self.candidates.remove(&id);
            if is_tracked(id.pid) {
                continue;
            }
            if reap_pid(id.pid)? {
                reaped = reaped.saturating_add(1);
            }
        }

        for id in unseen {
            if self.candidates.len() >= self.policy.candidates_max {
                break;
            }
            self.candidates.insert(id, now);
        }
        assert!(self.candidates.len() <= self.policy.candidates_max);

        let remaining_dead = total_dead.saturating_sub(reaped);
        if remaining_dead > self.policy.warn_threshold {
            self.consecutive_high_dead_scans = self.consecutive_high_dead_scans.saturating_add(1);
        } else {
            self.consecutive_high_dead_scans = 0;
        }
        let warn = self.consecutive_high_dead_scans >= self.policy.warn_after_scans;

        Ok(ScanReport {
            reaped,
            remaining_dead,
            candidates: self.candidates.len(),
            warn,
            truncated: scan.truncated,
        })
    }

    fn clear_candidates(&mut self) {
        self.candidates.clear();
        self.consecutive_high_dead_scans = 0;
    }
}

#[cfg(target_os = "linux")]
fn log_scan_report(report: ScanReport, policy: ReaperPolicy) {
    if report.reaped > 0 {
        tracing::info!(
            reaped = report.reaped,
            remaining_dead = report.remaining_dead,
            tracked_candidates = report.candidates,
            "reaped orphaned child processes"
        );
    }
    if report.truncated {
        tracing::warn!(
            entry_limit = policy.proc_entries_max,
            remaining_dead = report.remaining_dead,
            "stopped scanning /proc for orphaned child processes at entry bound"
        );
    }
    if report.warn {
        tracing::warn!(
            dead_children = report.remaining_dead,
            reaped = report.reaped,
            tracked_candidates = report.candidates,
            threshold = policy.warn_threshold,
            "dead child processes remain above bound"
        );
    }
}

#[cfg(target_os = "linux")]
fn descendants_of(root: i32, mut others: Vec<Process>) -> Vec<Process> {
    let mut family = std::collections::BTreeSet::from([root]);
    let mut found = Vec::new();
    loop {
        let (related, rest): (Vec<_>, Vec<_>) =
            others.into_iter().partition(|process| family.contains(&process.parent));
        if related.is_empty() {
            return found;
        }
        family.extend(related.iter().map(|process| process.pid));
        found.extend(related);
        others = rest;
    }
}

#[cfg(target_os = "linux")]
fn descendants() -> std::io::Result<Vec<Process>> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        if !entry.file_name().as_encoded_bytes().first().is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let Ok(stat) = std::fs::read(entry.path().join("stat")) else {
            continue;
        };
        if stat.is_empty() {
            continue;
        }
        let stat = String::from_utf8_lossy(&stat);
        all.push(Process::parse(&stat).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, format!("bad stat: {stat}"))
        })?);
    }
    Ok(descendants_of(rustix::process::getpid().as_raw_nonzero().get(), all))
}

#[cfg(target_os = "linux")]
fn scan_direct_dead_children(worker: i32, entry_limit: usize) -> std::io::Result<DirectDeadScan> {
    assert!(entry_limit > 0, "proc scan entry limit must be positive");
    let mut dead_children = Vec::new();
    let mut scanned = 0_usize;
    let mut truncated = false;
    for entry in std::fs::read_dir("/proc")? {
        if scanned >= entry_limit {
            truncated = true;
            break;
        }
        scanned = scanned.saturating_add(1);
        let entry = entry?;
        if !entry.file_name().as_encoded_bytes().first().is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let Ok(stat) = std::fs::read(entry.path().join("stat")) else {
            continue;
        };
        if stat.is_empty() {
            continue;
        }
        let stat = String::from_utf8_lossy(&stat);
        let process = Process::parse(&stat).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, format!("bad stat: {stat}"))
        })?;
        if process.parent == worker && process.dead {
            dead_children.push(process);
        }
    }
    Ok(DirectDeadScan { dead_children, truncated })
}

#[cfg(target_os = "linux")]
fn waitpid_nohang(pid: i32) -> std::io::Result<bool> {
    let Some(pid) = rustix::process::Pid::from_raw(pid) else {
        return Ok(false);
    };
    match rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG) {
        Ok(Some(_)) => Ok(true),
        Ok(None) | Err(rustix::io::Errno::CHILD) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[cfg(target_os = "linux")]
fn reap_orphans_idle(reaper: &mut OrphanReaper) -> std::io::Result<usize> {
    let worker = rustix::process::getpid().as_raw_nonzero().get();
    let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
    let scan = scan_direct_dead_children(worker, reaper.policy.proc_entries_max)?;
    let mut count = 0_usize;
    for process in scan.dead_children {
        if process.group != own_group && !is_tracked_child(process.pid) {
            reaper.candidates.remove(&process.identity());
            if waitpid_nohang(process.pid)? {
                count = count.saturating_add(1);
            }
        }
    }
    Ok(count)
}

#[cfg(target_os = "linux")]
fn reap_orphans() -> std::io::Result<()> {
    let worker = rustix::process::getpid().as_raw_nonzero().get();
    let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
    for process in descendants()? {
        if process.dead && process.parent == worker && process.group != own_group {
            waitpid_nohang(process.pid)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
async fn clear_processes(reaper: &mut OrphanReaper) -> Result<(), AloneError> {
    let deadline = tokio::time::Instant::now() + CLEAR_WITHIN;
    let mut clean_scans = 0;
    loop {
        let alive: Vec<i32> = descendants()
            .map_err(AloneError::Scan)?
            .into_iter()
            .filter(|process| !process.dead)
            .map(|process| process.pid)
            .collect();
        if alive.is_empty() {
            clean_scans += 1;
            if clean_scans == CLEAN_SCANS {
                reap_orphans().map_err(AloneError::Scan)?;
                reaper.clear_candidates();
                return Ok(());
            }
        } else {
            clean_scans = 0;
            if tokio::time::Instant::now() >= deadline {
                return Err(AloneError::StillRunning(alive));
            }
            for pid in alive.into_iter().filter_map(rustix::process::Pid::from_raw) {
                match rustix::process::kill_process(pid, rustix::process::Signal::KILL) {
                    Ok(()) | Err(rustix::io::Errno::SRCH) => {},
                    Err(error) => {
                        let pid = pid.as_raw_nonzero().get();
                        tracing::warn!(pid, %error, "could not kill a process that a job left");
                    },
                }
            }
        }
        tokio::time::sleep(CLEAR_RETRY_AFTER).await;
    }
}

#[cfg(not(target_os = "linux"))]
fn clear_processes() -> std::future::Ready<Result<(), AloneError>> {
    std::future::ready(Err(AloneError::Uncontained))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    fn process(pid: i32, parent: i32) -> crate::local_work::Process {
        crate::local_work::Process { pid, parent, group: pid, start_time: 10, dead: false }
    }

    fn dead_process(
        pid: i32,
        parent: i32,
        group: i32,
        start_time: u64,
    ) -> crate::local_work::Process {
        crate::local_work::Process { pid, parent, group, start_time, dead: true }
    }

    async fn wait_for_zombie(pid: i32) -> crate::local_work::Process {
        let stat_path = std::path::PathBuf::from(format!("/proc/{pid}/stat"));
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Ok(bytes) = std::fs::read(&stat_path) {
                let text = String::from_utf8_lossy(&bytes);
                if let Some(proc_info) = crate::local_work::Process::parse(&text)
                    && proc_info.dead
                {
                    return proc_info;
                }
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "process {pid} did not become a zombie in time"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    async fn spawn_dead_orphan() -> std::io::Result<crate::local_work::Process> {
        let env = crate::secrets::WorkerRuntimeEnv::from_host_minimal().path;
        let output = tokio::process::Command::new("sh")
            .args(["-c", "sh -c 'sleep 0.05; exit 0' </dev/null >/dev/null 2>&1 & echo $!"])
            .env("PATH", env)
            .process_group(0)
            .output()
            .await?;
        assert!(output.status.success(), "{output:?}");
        let pid_text = String::from_utf8(output.stdout)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        let orphan_pid: i32 = pid_text
            .trim()
            .parse()
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        let worker = rustix::process::getpid().as_raw_nonzero().get();
        let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let proc_info = wait_for_zombie(orphan_pid).await;
            if proc_info.parent == worker && proc_info.group != own_group {
                return Ok(proc_info);
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "orphan {orphan_pid} was not adopted by worker {worker}: {proc_info:?}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    #[test]
    fn parses_stat_lines_with_hostile_names_and_dead_leaders() {
        let stat = |state: &str, threads: u32| {
            format!("42 (a) S 1 (b) {state} 7 9 9 0 -1 4 0 0 0 0 0 0 0 0 20 0 {threads} 0 5 0 0")
        };
        let parse = |text: &str| crate::local_work::Process::parse(text).unwrap();
        let running = parse(&stat("S", 1));
        assert_eq!((running.pid, running.parent, running.group, running.start_time), (42, 7, 9, 5));
        assert!(!running.dead);
        assert!(parse(&stat("Z", 1)).dead);
        assert!(!parse(&stat("Z", 2)).dead, "a dead leader can leave threads running");
        assert_eq!(crate::local_work::Process::parse("42 (a"), None);
        assert_eq!(
            crate::local_work::Process::parse("42 (a) Z 7 9 9 0 -1 4 0 0 0 0 0 0 0 0 20 0 1 0"),
            None
        );
    }

    #[test]
    fn finds_only_the_descendants_of_the_worker() {
        let all = vec![process(5, 4), process(4, 1), process(3, 2), process(9, 8), process(2, 1)];
        let mut found: Vec<i32> = crate::local_work::descendants_of(1, all)
            .into_iter()
            .map(|process| process.pid)
            .collect();
        found.sort_unstable();
        assert_eq!(found, [2, 3, 4, 5]);
    }

    #[test]
    fn pid_reused_between_scans_is_not_reaped() {
        let policy = crate::local_work::ReaperPolicy {
            min_dead_age: std::time::Duration::from_secs(60),
            candidates_max: 8,
            proc_entries_max: 64,
            warn_threshold: 4,
            warn_after_scans: 3,
        };
        let mut reaper = crate::local_work::OrphanReaper::new(policy);
        let t0 = tokio::time::Instant::now();
        let mut reaped_pids = Vec::new();

        let first = reaper
            .process_scan(
                t0,
                100,
                100,
                crate::local_work::DirectDeadScan {
                    dead_children: vec![dead_process(4242, 100, 4242, 1000)],
                    truncated: false,
                },
                |_| false,
                |pid| {
                    reaped_pids.push(pid);
                    Ok(true)
                },
            )
            .unwrap();
        assert_eq!(first.reaped, 0);
        assert_eq!(first.candidates, 1);
        assert_eq!(reaped_pids, Vec::<i32>::new());

        let reused = reaper
            .process_scan(
                t0 + std::time::Duration::from_secs(61),
                100,
                100,
                crate::local_work::DirectDeadScan {
                    dead_children: vec![dead_process(4242, 100, 4242, 2000)],
                    truncated: false,
                },
                |_| false,
                |pid| {
                    reaped_pids.push(pid);
                    Ok(true)
                },
            )
            .unwrap();
        assert_eq!(reused.reaped, 0);
        assert_eq!(reused.candidates, 1);
        assert_eq!(reaped_pids, Vec::<i32>::new());

        let aged = reaper
            .process_scan(
                t0 + std::time::Duration::from_secs(122),
                100,
                100,
                crate::local_work::DirectDeadScan {
                    dead_children: vec![dead_process(4242, 100, 4242, 2000)],
                    truncated: false,
                },
                |_| false,
                |pid| {
                    reaped_pids.push(pid);
                    Ok(true)
                },
            )
            .unwrap();
        assert_eq!(aged.reaped, 1);
        assert_eq!(aged.candidates, 0);
        assert_eq!(reaped_pids, [4242]);
    }

    #[test]
    fn bounds_remembered_candidates_and_warns_only_when_dead_children_stay_high() {
        let policy = crate::local_work::ReaperPolicy {
            min_dead_age: std::time::Duration::from_secs(60),
            candidates_max: 2,
            proc_entries_max: 64,
            warn_threshold: 2,
            warn_after_scans: 3,
        };
        let mut reaper = crate::local_work::OrphanReaper::new(policy);
        let t0 = tokio::time::Instant::now();
        let make_batch = || {
            vec![
                dead_process(201, 100, 201, 11),
                dead_process(202, 100, 202, 12),
                dead_process(203, 100, 203, 13),
            ]
        };

        let s1 = reaper
            .process_scan(
                t0,
                100,
                100,
                crate::local_work::DirectDeadScan { dead_children: make_batch(), truncated: false },
                |_| false,
                |_| Ok(true),
            )
            .unwrap();
        assert_eq!(s1.candidates, 2);
        assert_eq!(s1.reaped, 0);
        assert_eq!(s1.remaining_dead, 3);
        assert!(!s1.warn);

        let s2 = reaper
            .process_scan(
                t0 + std::time::Duration::from_secs(30),
                100,
                100,
                crate::local_work::DirectDeadScan { dead_children: make_batch(), truncated: false },
                |_| false,
                |_| Ok(true),
            )
            .unwrap();
        assert_eq!(s2.candidates, 2);
        assert_eq!(s2.reaped, 0);
        assert!(!s2.warn);

        let s3 = reaper
            .process_scan(
                t0 + std::time::Duration::from_secs(60),
                100,
                100,
                crate::local_work::DirectDeadScan { dead_children: make_batch(), truncated: false },
                |_| false,
                |_| Ok(true),
            )
            .unwrap();
        assert_eq!(s3.reaped, 2);
        assert_eq!(s3.remaining_dead, 1);
        assert_eq!(s3.candidates, 1);
        assert!(!s3.warn);

        let own_group_leaks = || {
            vec![
                dead_process(301, 100, 100, 21),
                dead_process(302, 100, 100, 22),
                dead_process(303, 100, 100, 23),
            ]
        };
        for step in 1_u64..=3 {
            let report = reaper
                .process_scan(
                    t0 + std::time::Duration::from_secs(60 + step * 30),
                    100,
                    100,
                    crate::local_work::DirectDeadScan {
                        dead_children: own_group_leaks(),
                        truncated: false,
                    },
                    |_| false,
                    |_| Ok(true),
                )
                .unwrap();
            assert_eq!(report.reaped, 0);
            assert_eq!(report.remaining_dead, 3);
            assert_eq!(report.warn, step == 3);
        }

        let cleared = reaper
            .process_scan(
                t0 + std::time::Duration::from_secs(180),
                100,
                100,
                crate::local_work::DirectDeadScan { dead_children: Vec::new(), truncated: false },
                |_| false,
                |_| Ok(true),
            )
            .unwrap();
        assert!(!cleared.warn);
        assert_eq!(cleared.remaining_dead, 0);
    }

    #[tokio::test]
    async fn orphan_is_reaped_while_a_turn_is_held() {
        let work = crate::local_work::LocalWork::contain();
        assert!(work.contained);
        let turn = work.share().await;

        let orphan = spawn_dead_orphan().await.unwrap();
        let stat_path = std::path::PathBuf::from(format!("/proc/{}/stat", orphan.pid));
        assert!(stat_path.exists());

        work.reap_if_idle();
        assert!(stat_path.exists(), "reap_if_idle must not reap while a turn is held");

        let t0 = tokio::time::Instant::now();
        let first = work.scan_and_reap_orphans_at(t0).await.unwrap();
        assert_eq!(first.reaped, 0);
        assert!(stat_path.exists(), "first scan must only record the candidate");

        let too_soon =
            work.scan_and_reap_orphans_at(t0 + std::time::Duration::from_secs(30)).await.unwrap();
        assert_eq!(too_soon.reaped, 0);
        assert!(stat_path.exists(), "orphan younger than a minute must not be reaped yet");

        let reaped = work
            .scan_and_reap_orphans_at(t0 + crate::local_work::ORPHAN_MIN_DEAD_AGE)
            .await
            .unwrap();
        assert_eq!(reaped.reaped, 1);
        assert!(!stat_path.exists(), "orphan must be reaped while the turn is still held");

        drop(turn);
    }

    #[tokio::test]
    async fn tokio_child_awaited_late_keeps_its_real_exit_status() {
        let work = crate::local_work::LocalWork::contain();
        assert!(work.contained);
        let turn = work.share().await;
        let env = crate::secrets::WorkerRuntimeEnv::from_host_minimal().path;

        let mut same_group = tokio::process::Command::new("sh")
            .args(["-c", "exit 42"])
            .env("PATH", &env)
            .spawn()
            .unwrap();
        let same_group_pid = i32::try_from(same_group.id().unwrap()).unwrap();
        wait_for_zombie(same_group_pid).await;

        let mut tracked_guard = crate::local_work::TrackedChild::empty();
        let mut tracked_new_group = tokio::process::Command::new("sh")
            .args(["-c", "exit 43"])
            .env("PATH", &env)
            .process_group(0)
            .spawn()
            .unwrap();
        tracked_guard.track_child(&tracked_new_group);
        let tracked_pid = i32::try_from(tracked_new_group.id().unwrap()).unwrap();
        wait_for_zombie(tracked_pid).await;

        let mut untracked_new_group = tokio::process::Command::new("sh")
            .args(["-c", "exit 44"])
            .env("PATH", &env)
            .process_group(0)
            .spawn()
            .unwrap();
        let untracked_pid = i32::try_from(untracked_new_group.id().unwrap()).unwrap();
        wait_for_zombie(untracked_pid).await;

        let t0 = tokio::time::Instant::now();
        let first = work.scan_and_reap_orphans_at(t0).await.unwrap();
        assert_eq!(first.reaped, 0);

        let before_minute =
            work.scan_and_reap_orphans_at(t0 + std::time::Duration::from_secs(30)).await.unwrap();
        assert_eq!(before_minute.reaped, 0);
        assert_eq!(untracked_new_group.wait().await.unwrap().code(), Some(44));

        let past_minute =
            work.scan_and_reap_orphans_at(t0 + std::time::Duration::from_secs(120)).await.unwrap();
        assert_eq!(past_minute.reaped, 0);

        assert_eq!(same_group.wait().await.unwrap().code(), Some(42));
        assert_eq!(tracked_new_group.wait().await.unwrap().code(), Some(43));
        drop(tracked_guard);
        drop(turn);
    }

    #[tokio::test]
    async fn real_child_with_reused_pid_and_new_start_time_is_not_reaped() {
        let work = crate::local_work::LocalWork::contain();
        assert!(work.contained);
        let turn = work.share().await;
        let env = crate::secrets::WorkerRuntimeEnv::from_host_minimal().path;

        let mut child = tokio::process::Command::new("sh")
            .args(["-c", "exit 37"])
            .env("PATH", &env)
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = i32::try_from(child.id().unwrap()).unwrap();
        let actual = wait_for_zombie(pid).await;
        let t0 = tokio::time::Instant::now();

        let previous_start_time = if actual.start_time > 0 { actual.start_time - 1 } else { 1 };
        {
            let mut reaper = work.reaper.lock().await;
            reaper.candidates.insert(
                crate::local_work::ProcessIdentity { pid, start_time: previous_start_time },
                t0,
            );
        }

        let scan =
            work.scan_and_reap_orphans_at(t0 + std::time::Duration::from_secs(120)).await.unwrap();
        assert_eq!(scan.reaped, 0);
        assert_eq!(child.wait().await.unwrap().code(), Some(37));
        drop(turn);
    }

    #[tokio::test]
    async fn concurrent_scan_skips_while_one_is_in_flight_and_periodic_stops_on_shutdown() {
        let work = std::sync::Arc::new(crate::local_work::LocalWork::contain());
        assert!(work.contained);

        let held = work.reaper.lock().await;
        assert!(work.scan_and_reap_orphans_at(tokio::time::Instant::now()).await.is_none());
        drop(held);

        let shutdown = tokio_util::sync::CancellationToken::new();
        let task_work = std::sync::Arc::clone(&work);
        let task_shutdown = shutdown.clone();
        let task = tokio::spawn(async move {
            task_work
                .reap_orphans_at_interval(std::time::Duration::from_millis(20), task_shutdown)
                .await;
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        shutdown.cancel();
        tokio::time::timeout(std::time::Duration::from_secs(2), task).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn going_alone_waits_for_every_turn_and_holds_back_new_ones() {
        let work = crate::local_work::LocalWork::contain();
        let mut running = work.share().await;
        let mut first = work.share().await;
        let mut second = work.share().await;
        let soon = std::time::Duration::from_millis(50);

        {
            let mut waiting = std::pin::pin!(async {
                first.go_alone().await.unwrap();
                first
            });
            assert!(tokio::time::timeout(soon, &mut waiting).await.is_err());
            assert!(tokio::time::timeout(soon, work.share()).await.is_err());
            running.leave();
            assert!(tokio::time::timeout(soon, &mut waiting).await.is_err());
            let (mut alone, ()) = tokio::join!(waiting, async {
                tokio::task::yield_now().await;
                second.leave();
            });
            assert!(tokio::time::timeout(soon, work.share()).await.is_err());
            alone.clear().await.unwrap();
            alone.leave();
            drop(tokio::time::timeout(soon, work.share()).await.unwrap());
        }
        second.go_alone().await.unwrap();
    }

    #[tokio::test]
    async fn the_worker_hides_its_memory_and_environment_from_a_step() {
        let work = crate::local_work::LocalWork::contain();
        assert!(work.contained);
        let worker = std::process::id();
        let script = format!(
            "for file in environ mem; do head -c1 /proc/{worker}/$file && exit 1; done; exit 0"
        );
        let read = tokio::process::Command::new("sh")
            .args(["-c", &script])
            .env("PATH", crate::secrets::WorkerRuntimeEnv::from_host_minimal().path)
            .output()
            .await
            .unwrap();
        assert!(read.status.success(), "{read:?}");
        assert_eq!(read.stdout, b"");
    }
}
