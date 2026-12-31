#[cfg(target_os = "linux")]
const CLEAR_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(target_os = "linux")]
const CLEAR_RETRY_AFTER: std::time::Duration = std::time::Duration::from_millis(20);
#[cfg(target_os = "linux")]
const CLEAN_SCANS: u8 = 2;
#[cfg(target_os = "linux")]
const ORPHAN_SCAN_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(target_os = "linux")]
const ORPHAN_DEAD_AGE_MIN: std::time::Duration = std::time::Duration::from_secs(60);
#[cfg(target_os = "linux")]
const ORPHAN_PROC_SCAN_ENTRIES_MAX: usize = 65_536;
#[cfg(target_os = "linux")]
const ORPHAN_CANDIDATES_MAX: usize = 4_096;
#[cfg(target_os = "linux")]
const DEAD_CHILDREN_WARN_THRESHOLD: usize = 256;
#[cfg(target_os = "linux")]
const DEAD_CHILDREN_WARN_SCANS: u32 = 3;
#[cfg(target_os = "linux")]
const WAIT_EINTR_RETRIES_MAX: u8 = 8;

#[cfg(target_os = "linux")]
const _: () = assert!(CLEAR_RETRY_AFTER.as_millis() < CLEAR_WITHIN.as_millis());
#[cfg(target_os = "linux")]
const _: () = assert!(CLEAN_SCANS > 0);
#[cfg(target_os = "linux")]
const _: () = assert!(!ORPHAN_SCAN_INTERVAL.is_zero());
#[cfg(target_os = "linux")]
const _: () = assert!(ORPHAN_SCAN_INTERVAL.as_secs() <= ORPHAN_DEAD_AGE_MIN.as_secs());
#[cfg(target_os = "linux")]
const _: () = assert!(ORPHAN_DEAD_AGE_MIN.as_secs() >= 60);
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
#[cfg(target_os = "linux")]
const _: () = assert!(WAIT_EINTR_RETRIES_MAX > 0);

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

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct PositivePid(std::num::NonZeroI32);

#[cfg(target_os = "linux")]
impl PositivePid {
    const fn from_raw(raw: i32) -> Option<Self> {
        if raw > 0 {
            match std::num::NonZeroI32::new(raw) {
                Some(pid) => Some(Self(pid)),
                None => None,
            }
        } else {
            None
        }
    }

    fn from_u32(raw: u32) -> Option<Self> {
        i32::try_from(raw).ok().and_then(Self::from_raw)
    }

    const fn from_rustix(pid: rustix::process::Pid) -> Self {
        let raw = pid.as_raw_nonzero();
        assert!(raw.get() > 0, "os pid must be positive");
        Self(raw)
    }

    const fn as_raw(self) -> i32 {
        self.0.get()
    }

    fn as_rustix(self) -> rustix::process::Pid {
        let Some(pid) = rustix::process::Pid::from_raw(self.0.get()) else {
            unreachable!("PositivePid is always positive");
        };
        pid
    }
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
struct TrackedPid {
    pid: PositivePid,
}

#[cfg(target_os = "linux")]
impl Drop for TrackedPid {
    fn drop(&mut self) {
        unregister_tracked_child(self.pid);
    }
}

#[derive(Debug)]
pub(crate) struct TrackedChild {
    child: tokio::process::Child,
    #[cfg(target_os = "linux")]
    _tracked: TrackedPid,
}

impl TrackedChild {
    #[cfg(target_os = "linux")]
    pub(crate) fn spawn(command: &mut tokio::process::Command) -> std::io::Result<Self> {
        let spawn = spawn_gate().read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let child = command.spawn()?;
        let pid = child.id().and_then(PositivePid::from_u32);
        assert!(pid.is_some(), "newly spawned child must have a positive pid");
        let Some(pid) = pid else {
            unreachable!("asserted newly spawned child has a positive pid");
        };
        register_tracked_child(pid);
        drop(spawn);
        Ok(Self { child, _tracked: TrackedPid { pid } })
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn spawn(command: &mut tokio::process::Command) -> std::io::Result<Self> {
        let child = command.spawn()?;
        Ok(Self { child })
    }
}

impl std::ops::Deref for TrackedChild {
    type Target = tokio::process::Child;

    fn deref(&self) -> &Self::Target {
        &self.child
    }
}

impl std::ops::DerefMut for TrackedChild {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.child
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
            let entry_limit = reaper.policy.proc_entries_max;
            match reap_orphans_idle(&mut reaper) {
                Ok(report) => {
                    if report.reaped > 0 {
                        tracing::info!(
                            reaped = report.reaped,
                            reap_errors = report.reap_errors,
                            "reaped orphaned child processes while idle"
                        );
                    }
                    if report.truncated {
                        tracing::warn!(
                            entry_limit,
                            reaped = report.reaped,
                            "stopped idle /proc scan for orphaned child processes at entry bound"
                        );
                    }
                },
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
            Err(error) if error.is_panic() => {
                tracing::error!(%error, "orphan reaper blocking scan panicked");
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
fn spawn_gate() -> &'static std::sync::RwLock<()> {
    static SPAWN_GATE: std::sync::OnceLock<std::sync::RwLock<()>> = std::sync::OnceLock::new();
    SPAWN_GATE.get_or_init(|| std::sync::RwLock::new(()))
}

#[cfg(target_os = "linux")]
fn tracked_children()
-> &'static std::sync::Mutex<std::collections::BTreeMap<PositivePid, std::num::NonZeroUsize>> {
    static TRACKED: std::sync::OnceLock<
        std::sync::Mutex<std::collections::BTreeMap<PositivePid, std::num::NonZeroUsize>>,
    > = std::sync::OnceLock::new();
    TRACKED.get_or_init(|| std::sync::Mutex::new(std::collections::BTreeMap::new()))
}

#[cfg(target_os = "linux")]
fn register_tracked_child(pid: PositivePid) {
    let mut tracked = tracked_children().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match tracked.entry(pid) {
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            let next = entry.get().checked_add(1);
            assert!(next.is_some(), "tracked child reference count overflowed");
            if let Some(next) = next {
                *entry.get_mut() = next;
            }
        },
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(std::num::NonZeroUsize::MIN);
        },
    }
}

#[cfg(target_os = "linux")]
fn unregister_tracked_child(pid: PositivePid) {
    let mut tracked = tracked_children().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let entry = tracked.entry(pid);
    assert!(
        matches!(entry, std::collections::btree_map::Entry::Occupied(_)),
        "unregistered a child pid that was not tracked"
    );
    if let std::collections::btree_map::Entry::Occupied(mut entry) = entry {
        let count = entry.get().get();
        if count == 1 {
            entry.remove();
        } else {
            let Some(next) = std::num::NonZeroUsize::new(count - 1) else {
                unreachable!("count > 1 guarantees count - 1 is non-zero");
            };
            *entry.get_mut() = next;
        }
    }
}

#[cfg(target_os = "linux")]
fn is_tracked_child(pid: PositivePid) -> bool {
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
    pid: PositivePid,
    parent: i32,
    group: i32,
    start_time: u64,
    dead: bool,
}

#[cfg(target_os = "linux")]
impl Process {
    fn parse(stat: &str) -> Option<Self> {
        let (head, tail) = stat.rsplit_once(')')?;
        let pid = head.split_once(' ')?.0.parse().ok().and_then(PositivePid::from_raw)?;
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
    pid: PositivePid,
    start_time: u64,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DeadChild {
    id: ProcessIdentity,
    group: i32,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CandidateTiming {
    first_seen: tokio::time::Instant,
    last_seen: tokio::time::Instant,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy)]
struct ReaperPolicy {
    dead_age_min: std::time::Duration,
    candidates_max: usize,
    proc_entries_max: usize,
    warn_threshold: usize,
    warn_after_scans: u32,
}

#[cfg(target_os = "linux")]
impl ReaperPolicy {
    const DEFAULT: Self = Self {
        dead_age_min: ORPHAN_DEAD_AGE_MIN,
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
    reap_errors: usize,
    remaining_dead: usize,
    candidates: usize,
    warn: bool,
    truncated: bool,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IdleReapReport {
    reaped: usize,
    reap_errors: usize,
    truncated: bool,
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
struct DirectDeadScan {
    dead_children: Vec<DeadChild>,
    truncated: bool,
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
struct OrphanReaper {
    policy: ReaperPolicy,
    candidates: std::collections::BTreeMap<ProcessIdentity, CandidateTiming>,
    consecutive_high_dead_scans: u32,
}

#[cfg(target_os = "linux")]
impl OrphanReaper {
    fn new(policy: ReaperPolicy) -> Self {
        assert!(!policy.dead_age_min.is_zero(), "minimum dead age must be positive");
        assert!(policy.candidates_max > 0, "candidate bound must be positive");
        assert!(policy.proc_entries_max > 0, "proc scan bound must be positive");
        assert!(policy.warn_threshold > 0, "warn threshold must be positive");
        assert!(
            policy.warn_threshold <= policy.candidates_max,
            "warn threshold must not exceed candidate bound"
        );
        assert!(policy.warn_after_scans > 0, "warn scan count must be positive");
        Self {
            policy,
            candidates: std::collections::BTreeMap::new(),
            consecutive_high_dead_scans: 0,
        }
    }

    fn scan_and_reap(&mut self, now: tokio::time::Instant) -> std::io::Result<ScanReport> {
        let worker = PositivePid::from_rustix(rustix::process::getpid());
        let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
        let scan = scan_direct_dead_children(worker, self.policy.proc_entries_max)?;
        Ok(self.process_scan(now, own_group, scan, is_tracked_child, |id| {
            reap_verified_orphan(worker, own_group, id)
        }))
    }

    fn process_scan<T, R>(
        &mut self,
        now: tokio::time::Instant,
        own_group: i32,
        scan: DirectDeadScan,
        is_tracked: T,
        mut reap_candidate: R,
    ) -> ScanReport
    where
        T: Fn(PositivePid) -> bool,
        R: FnMut(ProcessIdentity) -> std::io::Result<bool>,
    {
        assert!(scan.dead_children.len() <= self.policy.proc_entries_max);
        assert!(self.candidates.len() <= self.policy.candidates_max);

        let total_dead = scan.dead_children.len();
        let mut eligible = std::collections::BTreeSet::new();
        let mut observed_pids = std::collections::BTreeSet::new();
        for child in scan.dead_children {
            observed_pids.insert(child.id.pid);
            if child.group != own_group && !is_tracked(child.id.pid) {
                eligible.insert(child.id);
            }
        }

        if scan.truncated {
            let max_unseen_age = self.policy.dead_age_min;
            self.candidates.retain(|id, timing| {
                if is_tracked(id.pid) {
                    return false;
                }
                if observed_pids.contains(&id.pid) {
                    return eligible.contains(id);
                }
                now.saturating_duration_since(timing.last_seen) < max_unseen_age
            });
        } else {
            self.candidates.retain(|id, _| eligible.contains(id));
        }

        let mut ready = Vec::new();
        let mut unseen = Vec::new();
        for id in eligible {
            if let Some(timing) = self.candidates.get_mut(&id) {
                timing.last_seen = now;
                if now.saturating_duration_since(timing.first_seen) >= self.policy.dead_age_min {
                    ready.push(id);
                }
            } else {
                unseen.push(id);
            }
        }

        let mut reaped = 0_usize;
        let mut reap_errors = 0_usize;
        for id in ready {
            if is_tracked(id.pid) {
                self.candidates.remove(&id);
                continue;
            }
            match reap_candidate(id) {
                Ok(true) => {
                    self.candidates.remove(&id);
                    reaped = reaped.saturating_add(1);
                },
                Ok(false) => {
                    self.candidates.remove(&id);
                },
                Err(error) => {
                    reap_errors = reap_errors.saturating_add(1);
                    tracing::warn!(
                        pid = id.pid.as_raw(),
                        start_time = id.start_time,
                        %error,
                        "could not reap an orphaned child process"
                    );
                },
            }
        }

        for id in unseen {
            if self.candidates.len() >= self.policy.candidates_max {
                break;
            }
            self.candidates.insert(id, CandidateTiming { first_seen: now, last_seen: now });
        }
        assert!(self.candidates.len() <= self.policy.candidates_max);
        assert!(reaped <= total_dead);

        let remaining_dead = total_dead.saturating_sub(reaped);
        assert!(remaining_dead <= total_dead);
        if remaining_dead > self.policy.warn_threshold {
            self.consecutive_high_dead_scans = self.consecutive_high_dead_scans.saturating_add(1);
        } else {
            self.consecutive_high_dead_scans = 0;
        }
        let warn = self.consecutive_high_dead_scans >= self.policy.warn_after_scans;
        if warn {
            assert!(remaining_dead > self.policy.warn_threshold);
        }

        ScanReport {
            reaped,
            reap_errors,
            remaining_dead,
            candidates: self.candidates.len(),
            warn,
            truncated: scan.truncated,
        }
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
            reap_errors = report.reap_errors,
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
            reap_errors = report.reap_errors,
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
        family.extend(related.iter().map(|process| process.pid.as_raw()));
        found.extend(related);
        others = rest;
    }
}

#[cfg(target_os = "linux")]
fn visit_proc_processes(
    root: &std::path::Path,
    entry_limit: Option<usize>,
    mut visit: impl FnMut(Process),
) -> std::io::Result<bool> {
    let mut scanned = 0_usize;
    for entry in std::fs::read_dir(root)? {
        if entry_limit.is_some_and(|limit| scanned >= limit) {
            return Ok(true);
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
        visit(process);
    }
    Ok(false)
}

#[cfg(target_os = "linux")]
fn descendants() -> std::io::Result<Vec<Process>> {
    let mut all = Vec::new();
    visit_proc_processes(std::path::Path::new("/proc"), None, |process| all.push(process))?;
    Ok(descendants_of(rustix::process::getpid().as_raw_nonzero().get(), all))
}

#[cfg(target_os = "linux")]
fn scan_direct_dead_children(
    worker: PositivePid,
    entry_limit: usize,
) -> std::io::Result<DirectDeadScan> {
    assert!(entry_limit > 0, "proc scan entry limit must be positive");
    let worker_raw = worker.as_raw();
    let mut dead_children = Vec::new();
    let truncated =
        visit_proc_processes(std::path::Path::new("/proc"), Some(entry_limit), |process| {
            if process.parent == worker_raw && process.dead {
                dead_children.push(DeadChild { id: process.identity(), group: process.group });
            }
        })?;
    assert!(dead_children.len() <= entry_limit);
    Ok(DirectDeadScan { dead_children, truncated })
}

#[cfg(target_os = "linux")]
fn read_proc_stat(pid: PositivePid) -> std::io::Result<Option<Process>> {
    let path = format!("/proc/{}/stat", pid.as_raw());
    let stat = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                || error.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error()) =>
        {
            return Ok(None);
        },
        Err(error) => return Err(error),
    };
    if stat.is_empty() {
        return Ok(None);
    }
    let stat = String::from_utf8_lossy(&stat);
    let process = Process::parse(&stat).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, format!("bad stat: {stat}"))
    })?;
    Ok(Some(process))
}

#[cfg(target_os = "linux")]
fn matches_reapable_orphan(
    worker: PositivePid,
    own_group: i32,
    id: ProcessIdentity,
) -> std::io::Result<bool> {
    let Some(current) = read_proc_stat(id.pid)? else {
        return Ok(false);
    };
    Ok(current.pid == id.pid
        && current.start_time == id.start_time
        && current.parent == worker.as_raw()
        && current.group != own_group
        && current.dead)
}

#[cfg(target_os = "linux")]
fn waitid_pidfd_nohang(pidfd: rustix::fd::BorrowedFd<'_>) -> std::io::Result<bool> {
    let options = rustix::process::WaitIdOptions::EXITED | rustix::process::WaitIdOptions::NOHANG;
    for _ in 0..WAIT_EINTR_RETRIES_MAX {
        match rustix::process::waitid(rustix::process::WaitId::PidFd(pidfd), options) {
            Ok(Some(_)) => return Ok(true),
            Ok(None) | Err(rustix::io::Errno::CHILD) => return Ok(false),
            Err(rustix::io::Errno::INTR) => {},
            Err(error) => return Err(error.into()),
        }
    }
    Err(std::io::Error::from(rustix::io::Errno::INTR))
}

#[cfg(target_os = "linux")]
fn waitpid_nohang(pid: PositivePid) -> std::io::Result<bool> {
    let raw_pid = pid.as_rustix();
    for _ in 0..WAIT_EINTR_RETRIES_MAX {
        match rustix::process::waitpid(Some(raw_pid), rustix::process::WaitOptions::NOHANG) {
            Ok(Some(_)) => return Ok(true),
            Ok(None) | Err(rustix::io::Errno::CHILD) => return Ok(false),
            Err(rustix::io::Errno::INTR) => {},
            Err(error) => return Err(error.into()),
        }
    }
    Err(std::io::Error::from(rustix::io::Errno::INTR))
}

#[cfg(target_os = "linux")]
fn reap_verified_orphan(
    worker: PositivePid,
    own_group: i32,
    id: ProcessIdentity,
) -> std::io::Result<bool> {
    use rustix::fd::AsFd as _;

    let spawn = spawn_gate().write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let result = if is_tracked_child(id.pid) {
        Ok(false)
    } else {
        match rustix::process::pidfd_open(id.pid.as_rustix(), rustix::process::PidfdFlags::empty())
        {
            Ok(pidfd) => {
                if matches_reapable_orphan(worker, own_group, id)? {
                    waitid_pidfd_nohang(pidfd.as_fd())
                } else {
                    Ok(false)
                }
            },
            Err(rustix::io::Errno::SRCH) => Ok(false),
            Err(rustix::io::Errno::NOSYS) => {
                if matches_reapable_orphan(worker, own_group, id)? {
                    waitpid_nohang(id.pid)
                } else {
                    Ok(false)
                }
            },
            Err(error) => Err(error.into()),
        }
    };
    drop(spawn);
    result
}

#[cfg(target_os = "linux")]
fn reap_orphans_idle(reaper: &mut OrphanReaper) -> std::io::Result<IdleReapReport> {
    let worker = PositivePid::from_rustix(rustix::process::getpid());
    let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
    let scan = scan_direct_dead_children(worker, reaper.policy.proc_entries_max)?;
    let mut reaped_count = 0_usize;
    let mut reap_errors = 0_usize;
    for child in scan.dead_children {
        if child.group != own_group && !is_tracked_child(child.id.pid) {
            match reap_verified_orphan(worker, own_group, child.id) {
                Ok(true) => {
                    reaper.candidates.remove(&child.id);
                    reaped_count = reaped_count.saturating_add(1);
                },
                Ok(false) => {
                    reaper.candidates.remove(&child.id);
                },
                Err(error) => {
                    reap_errors = reap_errors.saturating_add(1);
                    tracing::warn!(
                        pid = child.id.pid.as_raw(),
                        start_time = child.id.start_time,
                        %error,
                        "could not reap an orphaned child process while idle"
                    );
                },
            }
        }
    }
    Ok(IdleReapReport { reaped: reaped_count, reap_errors, truncated: scan.truncated })
}

#[cfg(target_os = "linux")]
fn reap_orphans() -> std::io::Result<()> {
    let worker = PositivePid::from_rustix(rustix::process::getpid());
    let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
    for process in descendants()? {
        if process.dead && process.parent == worker.as_raw() && process.group != own_group {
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
            .map(|process| process.pid.as_raw())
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
            for pid in alive.into_iter().filter_map(PositivePid::from_raw) {
                match rustix::process::kill_process(pid.as_rustix(), rustix::process::Signal::KILL)
                {
                    Ok(()) | Err(rustix::io::Errno::SRCH) => {},
                    Err(error) => {
                        let pid = pid.as_raw();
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
    fn pid(raw: i32) -> crate::local_work::PositivePid {
        let Some(pid) = crate::local_work::PositivePid::from_raw(raw) else {
            unreachable!("test helper requires positive pid, got {raw}");
        };
        pid
    }

    fn process(raw_pid: i32, parent: i32) -> crate::local_work::Process {
        crate::local_work::Process {
            pid: pid(raw_pid),
            parent,
            group: raw_pid,
            start_time: 10,
            dead: false,
        }
    }

    fn dead_child(raw_pid: i32, group: i32, start_time: u64) -> crate::local_work::DeadChild {
        crate::local_work::DeadChild {
            id: crate::local_work::ProcessIdentity { pid: pid(raw_pid), start_time },
            group,
        }
    }

    async fn wait_for_zombie(target_pid: i32) -> crate::local_work::Process {
        let stat_path = std::path::PathBuf::from(format!("/proc/{target_pid}/stat"));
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
                "process {target_pid} did not become a zombie in time"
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
        assert_eq!(
            (running.pid.as_raw(), running.parent, running.group, running.start_time),
            (42, 7, 9, 5)
        );
        assert!(!running.dead);
        assert!(parse(&stat("Z", 1)).dead);
        assert!(!parse(&stat("Z", 2)).dead, "a dead leader can leave threads running");
        assert_eq!(crate::local_work::Process::parse("42 (a"), None);
        assert_eq!(
            crate::local_work::Process::parse("42 (a) Z 7 9 9 0 -1 4 0 0 0 0 0 0 0 0 20 0 1 0"),
            None
        );
        assert_eq!(
            crate::local_work::Process::parse("0 (a) Z 7 9 9 0 -1 4 0 0 0 0 0 0 0 0 20 0 1 0 5 0"),
            None
        );
        assert_eq!(
            crate::local_work::Process::parse("-5 (a) Z 7 9 9 0 -1 4 0 0 0 0 0 0 0 0 20 0 1 0 5 0"),
            None
        );
    }

    #[test]
    fn finds_only_the_descendants_of_the_worker() {
        let all = vec![process(5, 4), process(4, 1), process(3, 2), process(9, 8), process(2, 1)];
        let mut found: Vec<i32> = crate::local_work::descendants_of(1, all)
            .into_iter()
            .map(|process| process.pid.as_raw())
            .collect();
        found.sort_unstable();
        assert_eq!(found, [2, 3, 4, 5]);
    }

    struct TempProcDir(std::path::PathBuf);

    impl TempProcDir {
        fn new(label: &str) -> std::io::Result<Self> {
            let path =
                std::env::temp_dir().join(format!("garimpo-proc-{label}-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path)?;
            Ok(Self(path))
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }

        fn write_stat(&self, entry: &str, bytes: &[u8]) -> std::io::Result<()> {
            let dir = self.0.join(entry);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("stat"), bytes)
        }
    }

    impl Drop for TempProcDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn stat_bytes(pid: i32, parent: i32, group: i32, state: &str, start_time: u64) -> Vec<u8> {
        let fields = "0 -1 4 0 0 0 0 0 0 0 0 20 0 1 0";
        format!("{pid} (proc) {state} {parent} {group} {group} {fields} {start_time} 0 0")
            .into_bytes()
    }

    #[test]
    fn visits_numeric_proc_entries_and_skips_missing_or_empty_stat_files() {
        let root = TempProcDir::new("filter").unwrap();
        root.write_stat("self", b"malformed").unwrap();
        std::fs::write(root.path().join("uptime"), b"123.45 67.89").unwrap();
        std::fs::create_dir_all(root.path().join("303")).unwrap();
        root.write_stat("404", b"").unwrap();
        root.write_stat("101", &stat_bytes(101, 1, 101, "S", 11)).unwrap();
        let mut non_utf8 =
            b"202 (bad\xffname) Z 1 202 202 0 -1 4 0 0 0 0 0 0 0 0 20 0 1 0 22 0 0".to_vec();
        non_utf8.push(b'\n');
        root.write_stat("202", &non_utf8).unwrap();

        let mut visited = Vec::new();
        let truncated = crate::local_work::visit_proc_processes(root.path(), None, |proc_info| {
            visited.push(proc_info);
        })
        .unwrap();
        assert!(!truncated);
        visited.sort_by_key(|proc_info| proc_info.pid);
        assert_eq!(
            visited,
            vec![
                crate::local_work::Process {
                    pid: pid(101),
                    parent: 1,
                    group: 101,
                    start_time: 11,
                    dead: false,
                },
                crate::local_work::Process {
                    pid: pid(202),
                    parent: 1,
                    group: 202,
                    start_time: 22,
                    dead: true,
                },
            ]
        );
    }

    #[test]
    fn returns_invalid_data_for_malformed_stat_file() {
        let root = TempProcDir::new("malformed").unwrap();
        root.write_stat("505", b"505 (broken").unwrap();

        let error = crate::local_work::visit_proc_processes(root.path(), None, |_| {}).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn truncates_when_entries_exceed_limit_including_non_numeric_entries() {
        let root = TempProcDir::new("limit").unwrap();
        root.write_stat("101", &stat_bytes(101, 1, 101, "S", 11)).unwrap();
        root.write_stat("202", &stat_bytes(202, 1, 202, "S", 22)).unwrap();
        root.write_stat("303", &stat_bytes(303, 1, 303, "S", 33)).unwrap();

        let mut exact = Vec::new();
        let truncated_exact =
            crate::local_work::visit_proc_processes(root.path(), Some(3), |proc_info| {
                exact.push(proc_info.pid.as_raw());
            })
            .unwrap();
        assert!(!truncated_exact);
        exact.sort_unstable();
        assert_eq!(exact, [101, 202, 303]);

        let mut bounded = Vec::new();
        let truncated_bounded =
            crate::local_work::visit_proc_processes(root.path(), Some(2), |proc_info| {
                bounded.push(proc_info.pid.as_raw());
            })
            .unwrap();
        assert!(truncated_bounded);
        assert_eq!(bounded.len(), 2);

        let non_numeric = TempProcDir::new("limit-non-numeric").unwrap();
        std::fs::create_dir_all(non_numeric.path().join("self")).unwrap();
        std::fs::write(non_numeric.path().join("cpuinfo"), b"processor : 0\n").unwrap();

        let mut visited_non_numeric = Vec::new();
        let truncated_non_numeric =
            crate::local_work::visit_proc_processes(non_numeric.path(), Some(1), |proc_info| {
                visited_non_numeric.push(proc_info.pid.as_raw());
            })
            .unwrap();
        assert!(truncated_non_numeric);
        assert_eq!(visited_non_numeric, Vec::<i32>::new());
    }

    #[test]
    fn pid_reused_between_scans_is_not_reaped() {
        let policy = crate::local_work::ReaperPolicy {
            dead_age_min: std::time::Duration::from_secs(60),
            candidates_max: 8,
            proc_entries_max: 64,
            warn_threshold: 4,
            warn_after_scans: 3,
        };
        let mut reaper = crate::local_work::OrphanReaper::new(policy);
        let t0 = tokio::time::Instant::now();
        let mut reaped_pids = Vec::new();

        let first = reaper.process_scan(
            t0,
            100,
            crate::local_work::DirectDeadScan {
                dead_children: vec![dead_child(4242, 4242, 1000)],
                truncated: false,
            },
            |_| false,
            |id| {
                reaped_pids.push(id.pid.as_raw());
                Ok(true)
            },
        );
        assert_eq!(first.reaped, 0);
        assert_eq!(first.candidates, 1);
        assert_eq!(reaped_pids, Vec::<i32>::new());

        let reused = reaper.process_scan(
            t0 + std::time::Duration::from_secs(61),
            100,
            crate::local_work::DirectDeadScan {
                dead_children: vec![dead_child(4242, 4242, 2000)],
                truncated: false,
            },
            |_| false,
            |id| {
                reaped_pids.push(id.pid.as_raw());
                Ok(true)
            },
        );
        assert_eq!(reused.reaped, 0);
        assert_eq!(reused.candidates, 1);
        assert_eq!(reaped_pids, Vec::<i32>::new());

        let aged = reaper.process_scan(
            t0 + std::time::Duration::from_secs(122),
            100,
            crate::local_work::DirectDeadScan {
                dead_children: vec![dead_child(4242, 4242, 2000)],
                truncated: false,
            },
            |_| false,
            |id| {
                reaped_pids.push(id.pid.as_raw());
                Ok(true)
            },
        );
        assert_eq!(aged.reaped, 1);
        assert_eq!(aged.candidates, 0);
        assert_eq!(reaped_pids, [4242]);
    }

    #[test]
    fn bounds_remembered_candidates_and_warns_only_when_dead_children_stay_high() {
        let policy = crate::local_work::ReaperPolicy {
            dead_age_min: std::time::Duration::from_secs(60),
            candidates_max: 2,
            proc_entries_max: 64,
            warn_threshold: 2,
            warn_after_scans: 3,
        };
        let mut reaper = crate::local_work::OrphanReaper::new(policy);
        let t0 = tokio::time::Instant::now();
        let make_batch =
            || vec![dead_child(201, 201, 11), dead_child(202, 202, 12), dead_child(203, 203, 13)];

        let s1 = reaper.process_scan(
            t0,
            100,
            crate::local_work::DirectDeadScan { dead_children: make_batch(), truncated: false },
            |_| false,
            |_| Ok(true),
        );
        assert_eq!(s1.candidates, 2);
        assert_eq!(s1.reaped, 0);
        assert_eq!(s1.remaining_dead, 3);
        assert!(!s1.warn);

        let s2 = reaper.process_scan(
            t0 + std::time::Duration::from_secs(30),
            100,
            crate::local_work::DirectDeadScan { dead_children: make_batch(), truncated: false },
            |_| false,
            |_| Ok(true),
        );
        assert_eq!(s2.candidates, 2);
        assert_eq!(s2.reaped, 0);
        assert!(!s2.warn);

        let s3 = reaper.process_scan(
            t0 + std::time::Duration::from_secs(60),
            100,
            crate::local_work::DirectDeadScan { dead_children: make_batch(), truncated: false },
            |_| false,
            |_| Ok(true),
        );
        assert_eq!(s3.reaped, 2);
        assert_eq!(s3.remaining_dead, 1);
        assert_eq!(s3.candidates, 1);
        assert!(!s3.warn);

        let own_group_leaks =
            || vec![dead_child(301, 100, 21), dead_child(302, 100, 22), dead_child(303, 100, 23)];
        for step in 1_u64..=3 {
            let report = reaper.process_scan(
                t0 + std::time::Duration::from_secs(60 + step * 30),
                100,
                crate::local_work::DirectDeadScan {
                    dead_children: own_group_leaks(),
                    truncated: false,
                },
                |_| false,
                |_| Ok(true),
            );
            assert_eq!(report.reaped, 0);
            assert_eq!(report.remaining_dead, 3);
            assert_eq!(report.warn, step == 3);
        }

        let cleared = reaper.process_scan(
            t0 + std::time::Duration::from_secs(180),
            100,
            crate::local_work::DirectDeadScan { dead_children: Vec::new(), truncated: false },
            |_| false,
            |_| Ok(true),
        );
        assert!(!cleared.warn);
        assert_eq!(cleared.remaining_dead, 0);
    }

    #[test]
    fn truncated_scans_evict_stale_candidates_so_reaper_keeps_making_progress() {
        let policy = crate::local_work::ReaperPolicy {
            dead_age_min: std::time::Duration::from_secs(60),
            candidates_max: 2,
            proc_entries_max: 64,
            warn_threshold: 2,
            warn_after_scans: 3,
        };
        let mut reaper = crate::local_work::OrphanReaper::new(policy);
        let t0 = tokio::time::Instant::now();

        let s1 = reaper.process_scan(
            t0,
            100,
            crate::local_work::DirectDeadScan {
                dead_children: vec![dead_child(401, 401, 1), dead_child(402, 402, 2)],
                truncated: true,
            },
            |_| false,
            |_| Ok(true),
        );
        assert_eq!(s1.candidates, 2);

        let s2 = reaper.process_scan(
            t0 + std::time::Duration::from_secs(30),
            100,
            crate::local_work::DirectDeadScan {
                dead_children: vec![dead_child(403, 403, 3)],
                truncated: true,
            },
            |_| false,
            |_| Ok(true),
        );
        assert_eq!(s2.candidates, 2);

        let s3 = reaper.process_scan(
            t0 + std::time::Duration::from_secs(60),
            100,
            crate::local_work::DirectDeadScan {
                dead_children: vec![dead_child(403, 403, 3)],
                truncated: true,
            },
            |_| false,
            |_| Ok(true),
        );
        assert_eq!(s3.candidates, 1);
        assert_eq!(s3.reaped, 0);

        let mut reaped_pids = Vec::new();
        let s4 = reaper.process_scan(
            t0 + std::time::Duration::from_secs(120),
            100,
            crate::local_work::DirectDeadScan {
                dead_children: vec![dead_child(403, 403, 3)],
                truncated: true,
            },
            |_| false,
            |id| {
                reaped_pids.push(id.pid.as_raw());
                Ok(true)
            },
        );
        assert_eq!(s4.reaped, 1);
        assert_eq!(s4.candidates, 0);
        assert_eq!(reaped_pids, [403]);
    }

    #[test]
    fn reap_error_on_one_orphan_does_not_abort_remaining_orphans() {
        let policy = crate::local_work::ReaperPolicy {
            dead_age_min: std::time::Duration::from_secs(60),
            candidates_max: 8,
            proc_entries_max: 64,
            warn_threshold: 4,
            warn_after_scans: 3,
        };
        let mut reaper = crate::local_work::OrphanReaper::new(policy);
        let t0 = tokio::time::Instant::now();
        let batch = || vec![dead_child(501, 501, 10), dead_child(502, 502, 20)];

        let first = reaper.process_scan(
            t0,
            100,
            crate::local_work::DirectDeadScan { dead_children: batch(), truncated: false },
            |_| false,
            |_| Ok(true),
        );
        assert_eq!(first.candidates, 2);

        let mut reaped_pids = Vec::new();
        let second = reaper.process_scan(
            t0 + std::time::Duration::from_secs(60),
            100,
            crate::local_work::DirectDeadScan { dead_children: batch(), truncated: false },
            |_| false,
            |id| {
                if id.pid.as_raw() == 501 {
                    Err(std::io::Error::other("transient reap failure"))
                } else {
                    reaped_pids.push(id.pid.as_raw());
                    Ok(true)
                }
            },
        );
        assert_eq!(second.reaped, 1);
        assert_eq!(second.reap_errors, 1);
        assert_eq!(second.remaining_dead, 1);
        assert_eq!(second.candidates, 1);
        assert_eq!(reaped_pids, [502]);

        let third = reaper.process_scan(
            t0 + std::time::Duration::from_secs(90),
            100,
            crate::local_work::DirectDeadScan {
                dead_children: vec![dead_child(501, 501, 10)],
                truncated: false,
            },
            |_| false,
            |id| {
                reaped_pids.push(id.pid.as_raw());
                Ok(true)
            },
        );
        assert_eq!(third.reaped, 1);
        assert_eq!(third.reap_errors, 0);
        assert_eq!(third.candidates, 0);
        assert_eq!(reaped_pids, [502, 501]);
    }

    #[tokio::test]
    async fn orphan_is_reaped_while_a_turn_is_held() {
        let work = crate::local_work::LocalWork::contain();
        assert!(work.contained);
        let turn = work.share().await;

        let orphan = spawn_dead_orphan().await.unwrap();
        let stat_path = std::path::PathBuf::from(format!("/proc/{}/stat", orphan.pid.as_raw()));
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
            .scan_and_reap_orphans_at(t0 + crate::local_work::ORPHAN_DEAD_AGE_MIN)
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

        let mut tracked_command = tokio::process::Command::new("sh");
        tracked_command.args(["-c", "exit 43"]).env("PATH", &env).process_group(0);
        let mut tracked_new_group =
            crate::local_work::TrackedChild::spawn(&mut tracked_command).unwrap();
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
        drop(tracked_new_group);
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
        let child_pid = i32::try_from(child.id().unwrap()).unwrap();
        let actual = wait_for_zombie(child_pid).await;
        let t0 = tokio::time::Instant::now();

        let previous_start_time = if actual.start_time > 0 { actual.start_time - 1 } else { 1 };
        let stale_id =
            crate::local_work::ProcessIdentity { pid: actual.pid, start_time: previous_start_time };
        {
            let mut reaper = work.reaper.lock().await;
            reaper.candidates.insert(
                stale_id,
                crate::local_work::CandidateTiming { first_seen: t0, last_seen: t0 },
            );
        }

        let worker = crate::local_work::PositivePid::from_rustix(rustix::process::getpid());
        let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
        assert!(!crate::local_work::reap_verified_orphan(worker, own_group, stale_id).unwrap());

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
