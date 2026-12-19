use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const CLIENT_MAGIC: u64 = 0x390c_9deb;
const SERVER_MAGIC: u64 = 0x5452_eecb;
const SERVE_VERSION: u64 = 0x205;
const QUERY_VALID_PATHS: u64 = 1;

#[derive(Debug, Default, Clone)]
pub struct GcRoots(std::sync::Arc<tokio::sync::Mutex<Option<Session>>>);

impl GcRoots {
    pub(crate) async fn protect(
        &self,
        env: &crate::secrets::ScrubbedEnv,
        drv_path: &str,
        outputs: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), super::NixError> {
        let io_error = |error: std::io::Error| super::NixError::RootSession(error.to_string());
        let mut guard = self.0.lock().await;
        let session = match guard.as_mut() {
            Some(session) => session,
            None => guard.insert(Session::open(env).await.map_err(io_error)?),
        };
        let present = session.lock_path(drv_path).await.map_err(io_error)?;
        for path in outputs.values() {
            super::validate_store_path(path)?;
            session.lock_path(path).await.map_err(io_error)?;
        }
        if !present {
            return Err(super::NixError::MissingDerivation(drv_path.to_owned()));
        }
        Ok(())
    }
}

const ROOTED_RUNS_MAX: usize = 64;

pub(crate) struct RootedRuns {
    permits: std::sync::Arc<tokio::sync::Semaphore>,
    runs: std::collections::BTreeMap<i64, RootedRun>,
}

pub(crate) struct RootedRun {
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
    pub(crate) fn has_capacity(&self) -> bool {
        self.permits.available_permits() > 0
    }

    pub(crate) fn reserve(
        &self,
        lease_id: i64,
        roots: GcRoots,
    ) -> Result<RootedRun, tokio::sync::TryAcquireError> {
        let permit = self.permits.clone().try_acquire_owned()?;
        Ok(RootedRun { lease_id, _roots: roots, _permit: permit })
    }

    pub(crate) fn retain(&mut self, id: i64, run: RootedRun) {
        if self.runs.get(&id).is_none_or(|current| current.lease_id < run.lease_id) {
            self.runs.insert(id, run);
        }
    }

    pub(crate) fn snapshot(&self) -> std::collections::BTreeMap<i64, i64> {
        self.runs.iter().map(|(&id, run)| (id, run.lease_id)).collect()
    }

    pub(crate) fn release(&mut self, snapshot: &std::collections::BTreeMap<i64, i64>, ids: &[i64]) {
        for id in ids {
            if self.runs.get(id).is_some_and(|run| snapshot.get(id) == Some(&run.lease_id)) {
                self.runs.remove(id);
            }
        }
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
  if [ -f "${0%/*}/missing" ]; then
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
        let first = runs.reserve(1, super::GcRoots::default()).unwrap();
        let late = runs.reserve(2, super::GcRoots::default()).unwrap();
        runs.retain(1, first);
        let snapshot = runs.snapshot();
        let roots = super::GcRoots::default();
        let session = std::sync::Arc::downgrade(&roots.0);
        let replacement = runs.reserve(3, roots).unwrap();
        runs.retain(1, replacement);
        runs.retain(1, late);
        runs.release(&snapshot, &[1]);
        assert_eq!(runs.snapshot().get(&1), Some(&3));
        assert!(session.upgrade().is_some());

        for id in 2..=i64::try_from(super::ROOTED_RUNS_MAX).unwrap() {
            let run = runs.reserve(1, super::GcRoots::default()).unwrap();
            runs.retain(id, run);
        }
        assert!(!runs.has_capacity());
        assert!(runs.reserve(1, super::GcRoots::default()).is_err());
        runs.release(&runs.snapshot(), &[1]);
        assert!(session.upgrade().is_none());
        assert!(runs.has_capacity());
    }
}
