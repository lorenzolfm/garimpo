use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const CLIENT_MAGIC: u64 = 0x390c_9deb;
const SERVER_MAGIC: u64 = 0x5452_eecb;
const SERVE_VERSION: u64 = 0x205;
const QUERY_VALID_PATHS: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtectedPaths {
    pub drv_present: bool,
    pub all_outputs_local: bool,
}

#[derive(Debug, Default, Clone)]
pub struct GcRoots(std::sync::Arc<tokio::sync::Mutex<Option<Session>>>);

impl GcRoots {
    pub(crate) async fn protect(
        &self,
        env: &crate::secrets::ScrubbedEnv,
        drv_path: &str,
        outputs: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), super::NixError> {
        let protected = self.protect_and_check(env, drv_path, outputs).await?;
        if !protected.drv_present {
            return Err(super::NixError::MissingDerivation(drv_path.to_owned()));
        }
        Ok(())
    }

    pub(crate) async fn protect_and_check(
        &self,
        env: &crate::secrets::ScrubbedEnv,
        drv_path: &str,
        outputs: &std::collections::BTreeMap<String, String>,
    ) -> Result<ProtectedPaths, super::NixError> {
        super::validate_store_path(drv_path)?;
        let io_error = |error: std::io::Error| super::NixError::RootSession(error.to_string());
        let mut guard = self.0.lock().await;
        let session = match guard.as_mut() {
            Some(session) => session,
            None => guard.insert(Session::open(env).await.map_err(io_error)?),
        };
        let drv_present = session.lock_path(drv_path).await.map_err(io_error)?;
        let mut all_outputs_local = !outputs.is_empty();
        for path in outputs.values() {
            super::validate_store_path(path)?;
            let valid = session.lock_path(path).await.map_err(io_error)?;
            all_outputs_local &= valid;
        }
        if outputs.is_empty() {
            assert!(!all_outputs_local);
        }
        Ok(ProtectedPaths { drv_present, all_outputs_local })
    }
}

pub const ROOTED_RUNS_MAX: usize = 64;
pub const ROOTED_RUNS_NORMAL_MAX: usize = 48;
pub const ROOTED_RUNS_LOW_MAX: usize = 16;

const _: () = assert!(ROOTED_RUNS_LOW_MAX > 0);
const _: () = assert!(ROOTED_RUNS_LOW_MAX < ROOTED_RUNS_NORMAL_MAX);
const _: () = assert!(ROOTED_RUNS_NORMAL_MAX < ROOTED_RUNS_MAX);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RootPriority {
    High,
    Normal,
    Low,
}

impl RootPriority {
    pub fn for_run(run: &crate::proto::Run) -> Result<Self, i32> {
        match crate::proto::RunPriority::try_from(run.priority) {
            Ok(crate::proto::RunPriority::High)
                if run.trigger_event() == crate::proto::RunTriggerEvent::PullRequest =>
            {
                Ok(Self::Normal)
            },
            Ok(crate::proto::RunPriority::High) => Ok(Self::High),
            Ok(crate::proto::RunPriority::Normal) => Ok(Self::Normal),
            Ok(crate::proto::RunPriority::Low) => Ok(Self::Low),
            Ok(crate::proto::RunPriority::Unspecified) | Err(_) => Err(run.priority),
        }
    }

    #[must_use]
    pub const fn limit(self) -> usize {
        match self {
            Self::High => ROOTED_RUNS_MAX,
            Self::Normal => ROOTED_RUNS_NORMAL_MAX,
            Self::Low => ROOTED_RUNS_LOW_MAX,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoRootCapacity;

pub struct RootedRuns {
    permits: std::sync::Arc<tokio::sync::Semaphore>,
    runs: std::collections::BTreeMap<i64, RootedRun>,
}

pub struct RootedRun {
    lease_id: i64,
    _roots: GcRoots,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

impl Default for RootedRuns {
    fn default() -> Self {
        Self {
            permits: std::sync::Arc::new(tokio::sync::Semaphore::new(ROOTED_RUNS_MAX)),
            runs: std::collections::BTreeMap::new(),
        }
    }
}

impl RootedRuns {
    #[must_use]
    pub fn in_use(&self) -> usize {
        let available = self.permits.available_permits();
        assert!(available <= ROOTED_RUNS_MAX);
        ROOTED_RUNS_MAX - available
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    #[must_use]
    pub fn has_capacity(&self) -> bool {
        self.can_reserve(RootPriority::High)
    }

    #[must_use]
    pub fn can_reserve(&self, priority: RootPriority) -> bool {
        self.in_use() < priority.limit()
    }

    pub fn reserve(
        &mut self,
        lease_id: i64,
        priority: RootPriority,
        roots: GcRoots,
    ) -> Result<RootedRun, NoRootCapacity> {
        assert!(lease_id > 0);
        assert!(self.runs.len() <= self.in_use());
        if !self.can_reserve(priority) {
            return Err(NoRootCapacity);
        }
        let permit = self.permits.clone().try_acquire_owned().map_err(|_| NoRootCapacity)?;
        assert!(self.in_use() <= ROOTED_RUNS_MAX);
        Ok(RootedRun { lease_id, _roots: roots, _permit: permit })
    }

    pub fn retain(&mut self, id: i64, run: RootedRun) {
        assert!(id > 0);
        assert!(run.lease_id > 0);
        if self.runs.get(&id).is_none_or(|current| current.lease_id < run.lease_id) {
            self.runs.insert(id, run);
        }
        assert!(self.runs.len() <= ROOTED_RUNS_MAX);
        assert!(self.runs.len() <= self.in_use());
    }

    #[must_use]
    pub fn snapshot(&self) -> std::collections::BTreeMap<i64, i64> {
        self.runs.iter().map(|(&id, run)| (id, run.lease_id)).collect()
    }

    pub fn release(&mut self, snapshot: &std::collections::BTreeMap<i64, i64>, ids: &[i64]) {
        for id in ids {
            if self.runs.get(id).is_some_and(|run| snapshot.get(id) == Some(&run.lease_id)) {
                self.runs.remove(id);
            }
        }
        assert!(self.runs.len() <= self.in_use());
    }
}

#[derive(Debug)]
struct Session {
    _child: tokio::process::Child,
    writer: tokio::process::ChildStdin,
    reader: tokio::process::ChildStdout,
}

impl Session {
    async fn open(env: &crate::secrets::ScrubbedEnv) -> std::io::Result<Self> {
        let mut child = tokio::process::Command::new("nix-store")
            .args(["--serve", "--write"])
            .env_clear()
            .envs(env.vars())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut writer = child.stdin.take().ok_or_else(|| std::io::Error::other("no stdin"))?;
        let mut reader = child.stdout.take().ok_or_else(|| std::io::Error::other("no stdout"))?;
        writer.write_u64_le(CLIENT_MAGIC).await?;
        writer.write_u64_le(SERVE_VERSION).await?;
        if reader.read_u64_le().await? != SERVER_MAGIC || reader.read_u64_le().await? >> 8 != 2 {
            return Err(std::io::Error::other("unexpected serve protocol handshake"));
        }
        Ok(Self { _child: child, writer, reader })
    }

    async fn lock_path(&mut self, path: &str) -> std::io::Result<bool> {
        let mut request = Vec::new();
        let lock = 1;
        let substitute = 0;
        let length = u64::try_from(path.len()).map_err(std::io::Error::other)?;
        for field in [QUERY_VALID_PATHS, lock, substitute, 1, length] {
            request.extend_from_slice(&field.to_le_bytes());
        }
        request.extend_from_slice(path.as_bytes());
        request.resize(request.len().next_multiple_of(8), 0);
        self.writer.write_all(&request).await?;
        match self.reader.read_u64_le().await? {
            0 => return Ok(false),
            1 => {
                let encoded = &request[4 * size_of::<u64>()..];
                let mut reply = vec![0; encoded.len()];
                self.reader.read_exact(&mut reply).await?;
                if reply == encoded {
                    return Ok(true);
                }
            },
            _ => {},
        }
        Err(std::io::Error::other("unexpected QueryValidPaths reply"))
    }
}

#[cfg(all(test, unix))]
pub(crate) fn install_fake_store(
    dir: &std::path::Path,
    runtime: &mut crate::secrets::WorkerRuntimeEnv,
) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    let store = dir.join("nix-store");
    std::fs::write(
        &store,
        r#"#!/bin/sh
set -eu
[ "$*" = "--serve --write" ]
dd bs=1 count=16 of=/dev/null 2>/dev/null
printf '\313\356\122\124\000\000\000\000\005\002\000\000\000\000\000\000'
while true; do
  dd bs=1 count=24 of=/dev/null 2>/dev/null
  dd bs=1 count=16 of="$TMPDIR/header" 2>/dev/null
  [ -s "$TMPDIR/header" ] || exit 0
  size=$(od -An -tu8 -j8 "$TMPDIR/header")
  dd bs=1 count=$(( (size + 7) / 8 * 8 )) of="$TMPDIR/path" 2>/dev/null
  if [ -f "${0%/*}/present-paths" ]; then
    queried=$(dd bs=1 count="$size" if="$TMPDIR/path" 2>/dev/null)
    if grep -Fxq -- "$queried" "${0%/*}/present-paths"; then
      cat "$TMPDIR/header" "$TMPDIR/path"
    else
      printf '\000\000\000\000\000\000\000\000'
    fi
  elif [ -f "${0%/*}/missing" ]; then
    printf '\000\000\000\000\000\000\000\000'
  else
    cat "$TMPDIR/header" "$TMPDIR/path"
  fi
done
"#,
    )?;
    std::fs::set_permissions(store, std::fs::Permissions::from_mode(0o755))?;
    runtime.path = format!("{}:{}", dir.display(), runtime.path);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn bounds_sessions_and_fences_delayed_reports_and_releases() {
        let mut runs = super::RootedRuns::default();
        let first = runs.reserve(1, super::RootPriority::High, super::GcRoots::default()).unwrap();
        let late = runs.reserve(2, super::RootPriority::High, super::GcRoots::default()).unwrap();
        runs.retain(1, first);
        let snapshot = runs.snapshot();
        let roots = super::GcRoots::default();
        let session = std::sync::Arc::downgrade(&roots.0);
        let replacement = runs.reserve(3, super::RootPriority::High, roots).unwrap();
        runs.retain(1, replacement);
        runs.retain(1, late);
        runs.release(&snapshot, &[1]);
        assert_eq!(runs.snapshot().get(&1), Some(&3));
        assert!(session.upgrade().is_some());

        for id in 2..=i64::try_from(super::ROOTED_RUNS_MAX).unwrap() {
            let run =
                runs.reserve(1, super::RootPriority::High, super::GcRoots::default()).unwrap();
            runs.retain(id, run);
        }
        assert!(!runs.has_capacity());
        assert_eq!(
            runs.reserve(1, super::RootPriority::High, super::GcRoots::default()).err(),
            Some(super::NoRootCapacity)
        );
        runs.release(&runs.snapshot(), &[1]);
        assert!(session.upgrade().is_none());
        assert!(runs.has_capacity());
    }

    #[test]
    fn reserves_roots_for_higher_priorities() {
        let mut runs = super::RootedRuns::default();
        let low_max = i64::try_from(super::ROOTED_RUNS_LOW_MAX).unwrap();
        let normal_max = i64::try_from(super::ROOTED_RUNS_NORMAL_MAX).unwrap();
        let total_max = i64::try_from(super::ROOTED_RUNS_MAX).unwrap();

        for id in 1..=low_max {
            assert!(runs.can_reserve(super::RootPriority::Low));
            let run = runs.reserve(1, super::RootPriority::Low, super::GcRoots::default()).unwrap();
            runs.retain(id, run);
        }
        assert!(!runs.can_reserve(super::RootPriority::Low));
        assert_eq!(
            runs.reserve(1, super::RootPriority::Low, super::GcRoots::default()).err(),
            Some(super::NoRootCapacity)
        );
        assert!(runs.can_reserve(super::RootPriority::Normal));
        assert!(runs.can_reserve(super::RootPriority::High));
        assert!(runs.has_capacity());

        for id in (low_max + 1)..=normal_max {
            let run =
                runs.reserve(1, super::RootPriority::Normal, super::GcRoots::default()).unwrap();
            runs.retain(id, run);
        }
        assert!(!runs.can_reserve(super::RootPriority::Low));
        assert!(!runs.can_reserve(super::RootPriority::Normal));
        assert_eq!(
            runs.reserve(1, super::RootPriority::Normal, super::GcRoots::default()).err(),
            Some(super::NoRootCapacity)
        );
        assert!(runs.can_reserve(super::RootPriority::High));
        assert!(runs.has_capacity());

        for id in (normal_max + 1)..=total_max {
            let run =
                runs.reserve(1, super::RootPriority::High, super::GcRoots::default()).unwrap();
            runs.retain(id, run);
        }
        assert!(!runs.has_capacity());
        assert!(!runs.can_reserve(super::RootPriority::High));
        assert_eq!(runs.in_use(), super::ROOTED_RUNS_MAX);

        let snapshot = runs.snapshot();
        runs.release(&snapshot, &[total_max]);
        assert!(runs.can_reserve(super::RootPriority::High));
        assert!(!runs.can_reserve(super::RootPriority::Normal));

        let release_high: Vec<i64> = ((normal_max + 1)..total_max).collect();
        runs.release(&snapshot, &release_high);
        assert!(runs.can_reserve(super::RootPriority::High));
        assert!(!runs.can_reserve(super::RootPriority::Normal));

        runs.release(&snapshot, &[normal_max]);
        assert!(runs.can_reserve(super::RootPriority::Normal));
        assert!(!runs.can_reserve(super::RootPriority::Low));

        let release_normal: Vec<i64> = ((low_max + 1)..normal_max).collect();
        runs.release(&snapshot, &release_normal);
        assert!(runs.can_reserve(super::RootPriority::Normal));
        assert!(!runs.can_reserve(super::RootPriority::Low));

        runs.release(&snapshot, &[1]);
        assert!(runs.can_reserve(super::RootPriority::Low));
    }

    #[test]
    fn a_run_takes_roots_by_its_priority_and_only_a_push_uses_the_reserved_ones() {
        let root_priority = |priority: i32, event: crate::proto::RunTriggerEvent| {
            super::RootPriority::for_run(&crate::proto::Run {
                priority,
                trigger_event: i32::from(event),
                ..crate::proto::Run::default()
            })
        };
        let push = crate::proto::RunTriggerEvent::Push;
        let pull_request = crate::proto::RunTriggerEvent::PullRequest;
        let high = i32::from(crate::proto::RunPriority::High);
        let normal = i32::from(crate::proto::RunPriority::Normal);
        let low = i32::from(crate::proto::RunPriority::Low);
        assert_eq!(root_priority(high, push), Ok(super::RootPriority::High));
        assert_eq!(root_priority(high, pull_request), Ok(super::RootPriority::Normal));
        assert_eq!(root_priority(normal, pull_request), Ok(super::RootPriority::Normal));
        assert_eq!(root_priority(low, pull_request), Ok(super::RootPriority::Low));
        for unknown in [i32::from(crate::proto::RunPriority::Unspecified), 99, -1] {
            assert_eq!(root_priority(unknown, push), Err(unknown));
        }
    }
}
