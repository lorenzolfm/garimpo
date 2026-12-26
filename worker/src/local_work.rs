#[cfg(target_os = "linux")]
const CLEAR_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(target_os = "linux")]
const CLEAR_RETRY_AFTER: std::time::Duration = std::time::Duration::from_millis(20);
#[cfg(target_os = "linux")]
const CLEAN_SCANS: u8 = 2;

#[cfg(target_os = "linux")]
const _: () = assert!(CLEAR_RETRY_AFTER.as_millis() < CLEAR_WITHIN.as_millis());
#[cfg(target_os = "linux")]
const _: () = assert!(CLEAN_SCANS > 0);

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
    contained: bool,
    hold: Hold,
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
        Self { lock: std::sync::Arc::default(), contained }
    }

    pub async fn share(&self) -> Turn {
        let guard = std::sync::Arc::clone(&self.lock).read_owned().await;
        Turn {
            lock: std::sync::Arc::clone(&self.lock),
            contained: self.contained,
            hold: Hold::Shared { _guard: guard },
        }
    }

    #[must_use]
    pub fn postpone(&self) -> Turn {
        Turn {
            lock: std::sync::Arc::clone(&self.lock),
            contained: self.contained,
            hold: Hold::Nothing,
        }
    }

    pub fn reap_if_idle(&self) {
        if self.contained
            && let Ok(_alone) = self.lock.try_write()
            && let Err(error) = reap_orphans()
        {
            tracing::warn!(%error, "could not reap the processes that jobs left");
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
        clear_processes().await
    }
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
        Some(Self { pid, parent, group, dead: matches!(state, "Z" | "X") && threads <= 1 })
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
        let stat = String::from_utf8_lossy(&stat);
        all.push(Process::parse(&stat).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, format!("bad stat: {stat}"))
        })?);
    }
    Ok(descendants_of(rustix::process::getpid().as_raw_nonzero().get(), all))
}

#[cfg(target_os = "linux")]
fn reap_orphans() -> std::io::Result<()> {
    let worker = rustix::process::getpid().as_raw_nonzero().get();
    let own_group = rustix::process::getpgrp().as_raw_nonzero().get();
    for process in descendants()? {
        if process.dead
            && process.parent == worker
            && process.group != own_group
            && let Some(pid) = rustix::process::Pid::from_raw(process.pid)
        {
            match rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG) {
                Ok(_) | Err(rustix::io::Errno::CHILD) => {},
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
#[expect(clippy::unnecessary_wraps, reason = "matches the signature on Linux")]
const fn reap_orphans() -> std::io::Result<()> {
    Ok(())
}

#[cfg(target_os = "linux")]
async fn clear_processes() -> Result<(), AloneError> {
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
                return reap_orphans().map_err(AloneError::Scan);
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
        crate::local_work::Process { pid, parent, group: pid, dead: false }
    }

    #[test]
    fn parses_stat_lines_with_hostile_names_and_dead_leaders() {
        let stat = |state: &str, threads: u32| {
            format!("42 (a) S 1 (b) {state} 7 9 9 0 -1 4 0 0 0 0 0 0 0 0 20 0 {threads} 0 5 0 0")
        };
        let parse = |text: &str| crate::local_work::Process::parse(text).unwrap();
        let running = parse(&stat("S", 1));
        assert_eq!((running.pid, running.parent, running.group), (42, 7, 9));
        assert!(!running.dead);
        assert!(parse(&stat("Z", 1)).dead);
        assert!(!parse(&stat("Z", 2)).dead, "a dead leader can leave threads running");
        assert_eq!(crate::local_work::Process::parse("42 (a"), None);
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
