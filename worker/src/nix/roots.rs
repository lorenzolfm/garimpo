use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const CLIENT_MAGIC: u64 = 0x390c_9deb;
const SERVER_MAGIC: u64 = 0x5452_eecb;
const SERVE_VERSION: u64 = 0x205;
const QUERY_VALID_PATHS: u64 = 1;

#[derive(Debug, Default, Clone)]
pub struct GcRoots(std::sync::Arc<tokio::sync::Mutex<Option<Session>>>);

impl GcRoots {
    pub(crate) fn same_session(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) async fn protect(
        &self,
        env: &crate::secrets::ScrubbedEnv,
        drv_path: &str,
        outputs: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), super::NixError> {
        let io_error = |error| super::NixError::Io(format!("nix-store --serve: {error}"));
        let mut guard = self.0.lock().await;
        let session = match guard.as_mut() {
            Some(session) => session,
            None => guard.insert(Session::open(env).await.map_err(io_error)?),
        };
        if !session.lock_path(drv_path).await.map_err(io_error)? {
            return Err(super::NixError::MissingDerivation(drv_path.to_owned()));
        }
        for path in outputs.values() {
            super::validate_store_path(path)?;
            session.lock_path(path).await.map_err(io_error)?;
        }
        Ok(())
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
    config: &mut super::NixExecutorConfig,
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
  cat "$TMPDIR/header"
  dd bs=1 count=$(( (size + 7) / 8 * 8 )) 2>/dev/null
done
"#,
    )?;
    std::fs::set_permissions(store, std::fs::Permissions::from_mode(0o755))?;
    config.runtime_env.path = format!("{}:{}", dir.display(), config.runtime_env.path);
    Ok(())
}
