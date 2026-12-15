use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

pub const DEFAULT_SOCKET_PATH: &str = "/nix/var/nix/daemon-socket/socket";
pub const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const WORKER_MAGIC_1: u64 = 0x6e69_7863;
const WORKER_MAGIC_2: u64 = 0x6478_696f;
const HANDSHAKE_REPLY_BYTES: usize = 16;
const DETAIL_MAX_BYTES: usize = 512;
const UNAVAILABLE_WARN_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

const _: () = assert!(!PROBE_TIMEOUT.is_zero());
const _: () = assert!(HANDSHAKE_REPLY_BYTES == size_of::<u64>() * 2);
const _: () = assert!(DETAIL_MAX_BYTES > 0);
const _: () = assert!(!UNAVAILABLE_WARN_EVERY.is_zero());

#[derive(Debug)]
pub enum DaemonProbeError {
    Connect { path: std::path::PathBuf, source: std::io::Error },
    HandshakeIo { path: std::path::PathBuf, source: std::io::Error },
    TimedOut { path: std::path::PathBuf, timeout: std::time::Duration },
    InvalidMagic { path: std::path::PathBuf, magic: u64 },
    InvalidProtocolVersion { path: std::path::PathBuf },
}

impl std::fmt::Display for DaemonProbeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect { path, source } => {
                write!(formatter, "cannot connect to Nix daemon at {}: {source}", path.display())
            },
            Self::HandshakeIo { path, source } => {
                write!(formatter, "Nix daemon handshake failed at {}: {source}", path.display())
            },
            Self::TimedOut { path, timeout } => write!(
                formatter,
                "Nix daemon at {} did not answer within {}s",
                path.display(),
                timeout.as_secs()
            ),
            Self::InvalidMagic { path, magic } => write!(
                formatter,
                "Nix daemon at {} answered with unexpected magic 0x{magic:016x}",
                path.display()
            ),
            Self::InvalidProtocolVersion { path } => write!(
                formatter,
                "Nix daemon at {} answered with protocol version 0",
                path.display()
            ),
        }
    }
}

impl std::error::Error for DaemonProbeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Connect { source, .. } | Self::HandshakeIo { source, .. } => Some(source),
            Self::TimedOut { .. }
            | Self::InvalidMagic { .. }
            | Self::InvalidProtocolVersion { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonSocket {
    path: std::path::PathBuf,
}

impl DaemonSocket {
    #[must_use]
    pub fn from_path(path: std::path::PathBuf) -> Option<Self> {
        if !path.is_absolute() {
            return None;
        }
        Some(Self { path })
    }

    #[must_use]
    pub fn resolve_explicit_unix(nix_remote: Option<&str>) -> Option<Self> {
        let remote = nix_remote?.trim();
        let rest = remote.strip_prefix("unix://")?;
        let raw_path = rest.split('?').next().unwrap_or(rest);
        if raw_path.is_empty() {
            return None;
        }
        Self::from_path(std::path::PathBuf::from(raw_path))
    }

    #[must_use]
    pub fn resolve(nix_remote: Option<&str>) -> Option<Self> {
        match nix_remote.map(str::trim) {
            None | Some("" | "daemon") => {
                Self::from_path(std::path::PathBuf::from(DEFAULT_SOCKET_PATH))
            },
            Some(_) => Self::resolve_explicit_unix(nix_remote),
        }
    }

    #[must_use]
    pub fn for_worker(has_nix: bool, nix_remote: Option<&str>) -> Option<Self> {
        if let Some(explicit) = Self::resolve_explicit_unix(nix_remote) {
            return Some(explicit);
        }
        if has_nix { Self::resolve(nix_remote) } else { None }
    }

    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub async fn probe(&self) -> Result<(), DaemonProbeError> {
        self.probe_with_timeout(PROBE_TIMEOUT).await
    }

    pub async fn probe_with_timeout(
        &self,
        timeout: std::time::Duration,
    ) -> Result<(), DaemonProbeError> {
        assert!(!timeout.is_zero(), "Nix daemon probe timeout must be positive");
        let path = &self.path;
        let check =
            async {
                let mut stream = tokio::net::UnixStream::connect(path)
                    .await
                    .map_err(|source| DaemonProbeError::Connect { path: path.clone(), source })?;
                stream.write_all(&WORKER_MAGIC_1.to_le_bytes()).await.map_err(|source| {
                    DaemonProbeError::HandshakeIo { path: path.clone(), source }
                })?;
                stream.flush().await.map_err(|source| DaemonProbeError::HandshakeIo {
                    path: path.clone(),
                    source,
                })?;
                let mut reply = [0_u8; HANDSHAKE_REPLY_BYTES];
                stream.read_exact(&mut reply).await.map_err(|source| {
                    DaemonProbeError::HandshakeIo { path: path.clone(), source }
                })?;
                let magic_bytes: [u8; 8] = reply[..8]
                    .try_into()
                    .unwrap_or_else(|_| unreachable!("HANDSHAKE_REPLY_BYTES is 16"));
                let version_bytes: [u8; 8] = reply[8..16]
                    .try_into()
                    .unwrap_or_else(|_| unreachable!("HANDSHAKE_REPLY_BYTES is 16"));
                let magic = u64::from_le_bytes(magic_bytes);
                if magic != WORKER_MAGIC_2 {
                    return Err(DaemonProbeError::InvalidMagic { path: path.clone(), magic });
                }
                let version = u64::from_le_bytes(version_bytes);
                if version == 0 {
                    return Err(DaemonProbeError::InvalidProtocolVersion { path: path.clone() });
                }
                Ok(())
            };
        match tokio::time::timeout(timeout, check).await {
            Ok(result) => result,
            Err(_) => Err(DaemonProbeError::TimedOut { path: path.clone(), timeout }),
        }
    }
}

struct UnavailableState {
    reason: String,
    last_warned: tokio::time::Instant,
}

#[derive(Default)]
pub struct DaemonHealth {
    unavailable: std::sync::Mutex<Option<UnavailableState>>,
}

impl DaemonHealth {
    #[must_use]
    pub fn record_unavailable(&self, reason: &str, now: tokio::time::Instant) -> bool {
        let mut guard = self.unavailable.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match guard.as_mut() {
            Some(state)
                if state.reason == reason
                    && now.saturating_duration_since(state.last_warned)
                        < UNAVAILABLE_WARN_EVERY =>
            {
                false
            },
            Some(state) => {
                reason.clone_into(&mut state.reason);
                state.last_warned = now;
                true
            },
            None => {
                *guard = Some(UnavailableState { reason: reason.to_owned(), last_warned: now });
                true
            },
        }
    }

    #[must_use]
    pub fn record_available(&self) -> bool {
        let mut guard = self.unavailable.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.take().is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixDaemonFailure {
    Unreachable(String),
    Disconnected(String),
}

impl NixDaemonFailure {
    #[must_use]
    pub fn summary(&self, command: &str, elapsed: &str) -> String {
        match self {
            Self::Unreachable(detail) => format!(
                "Infrastructure failure: Nix daemon could not be reached during `{command}` after \
                 {elapsed}: {detail}"
            ),
            Self::Disconnected(detail) => format!(
                "Infrastructure failure: Nix daemon disconnected during `{command}` after \
                 {elapsed}: {detail}"
            ),
        }
    }
}

fn strip_nix_error_prefix(trimmed: &str) -> Option<&str> {
    trimmed.strip_prefix("error: ").or_else(|| trimmed.strip_prefix("error (ignored): "))
}

fn truncate_detail(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() <= DETAIL_MAX_BYTES {
        return trimmed.to_owned();
    }
    let end = crate::secrets::floor_char_boundary(trimmed, DETAIL_MAX_BYTES);
    assert!(end <= DETAIL_MAX_BYTES);
    trimmed[..end].to_owned()
}

#[must_use]
pub fn classify_stderr(stderr_tail: &[u8]) -> Option<NixDaemonFailure> {
    if stderr_tail.is_empty() {
        return None;
    }
    let decoded = String::from_utf8_lossy(stderr_tail);
    let cleaned = crate::secrets::strip_ansi(&decoded);
    for line in cleaned.lines().rev() {
        let trimmed = line.trim();
        if let Some(body) = strip_nix_error_prefix(trimmed) {
            let lower = body.to_ascii_lowercase();
            if lower.contains("cannot connect to socket at ") {
                return Some(NixDaemonFailure::Unreachable(truncate_detail(body)));
            }
            if lower.contains("nix daemon disconnected unexpectedly") {
                return Some(NixDaemonFailure::Disconnected(truncate_detail(body)));
            }
            if lower.contains("cannot open connection to remote store ")
                && (lower.contains("'daemon'")
                    || lower.contains("\"daemon\"")
                    || lower.contains("'unix://")
                    || lower.contains("\"unix://"))
            {
                return Some(NixDaemonFailure::Disconnected(truncate_detail(body)));
            }
        } else if trimmed.to_ascii_lowercase().contains("or the nix daemon may have crashed") {
            return Some(NixDaemonFailure::Disconnected(truncate_detail(trimmed)));
        }
    }
    None
}

#[must_use]
pub fn looks_like_daemon_ipc_io_error(stderr_tail: &[u8]) -> Option<String> {
    if stderr_tail.is_empty() {
        return None;
    }
    let decoded = String::from_utf8_lossy(stderr_tail);
    let cleaned = crate::secrets::strip_ansi(&decoded);
    for line in cleaned.lines().rev() {
        let trimmed = line.trim();
        let Some(body) = strip_nix_error_prefix(trimmed) else {
            continue;
        };
        let lower = body.to_ascii_lowercase();
        if lower.contains("broken pipe")
            || lower.contains("connection reset by peer")
            || lower.contains("unexpected end-of-file")
        {
            return Some(truncate_detail(body));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    #[test]
    fn resolves_nix_daemon_socket_paths_from_nix_remote() {
        let default = std::path::PathBuf::from(crate::nix_daemon::DEFAULT_SOCKET_PATH);
        assert_eq!(crate::nix_daemon::DaemonSocket::resolve(None).unwrap().path(), default);
        assert_eq!(crate::nix_daemon::DaemonSocket::resolve(Some("")).unwrap().path(), default);
        assert_eq!(
            crate::nix_daemon::DaemonSocket::resolve(Some("daemon")).unwrap().path(),
            default
        );
        assert_eq!(
            crate::nix_daemon::DaemonSocket::resolve(Some("unix:///tmp/nix.sock")).unwrap().path(),
            std::path::Path::new("/tmp/nix.sock")
        );
        assert_eq!(
            crate::nix_daemon::DaemonSocket::resolve(Some("unix:///tmp/nix.sock?store=/tmp/s"))
                .unwrap()
                .path(),
            std::path::Path::new("/tmp/nix.sock")
        );
        assert_eq!(crate::nix_daemon::DaemonSocket::resolve(Some("local")), None);
        assert_eq!(crate::nix_daemon::DaemonSocket::resolve(Some("unix://relative.sock")), None);

        assert_eq!(crate::nix_daemon::DaemonSocket::for_worker(false, Some("daemon")), None);
        assert_eq!(
            crate::nix_daemon::DaemonSocket::for_worker(false, Some("unix:///tmp/nix.sock"))
                .unwrap()
                .path(),
            std::path::Path::new("/tmp/nix.sock")
        );
        assert_eq!(crate::nix_daemon::DaemonSocket::for_worker(true, Some("local")), None);
        assert_eq!(
            crate::nix_daemon::DaemonSocket::for_worker(true, Some("daemon")).unwrap().path(),
            default
        );
    }

    #[tokio::test]
    async fn probes_missing_refused_bad_magic_and_healthy_nix_daemon_sockets() {
        let dir =
            std::env::temp_dir().join(format!("garimpo-nix-daemon-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock_path = dir.join("socket");
        let daemon = crate::nix_daemon::DaemonSocket::from_path(sock_path.clone()).unwrap();
        let short_timeout = std::time::Duration::from_millis(300);

        let missing = daemon.probe_with_timeout(short_timeout).await.unwrap_err();
        assert!(
            matches!(missing, crate::nix_daemon::DaemonProbeError::Connect { .. }),
            "{missing}"
        );

        {
            let stale = std::os::unix::net::UnixListener::bind(&sock_path).unwrap();
            drop(stale);
        }
        let refused = daemon.probe_with_timeout(short_timeout).await.unwrap_err();
        assert!(
            matches!(refused, crate::nix_daemon::DaemonProbeError::Connect { .. }),
            "{refused}"
        );
        assert!(refused.to_string().contains("Connection refused"), "{refused}");
        std::fs::remove_file(&sock_path).unwrap();

        let bad_listener = tokio::net::UnixListener::bind(&sock_path).unwrap();
        let bad_server = tokio::spawn(async move {
            let (mut conn, _) = bad_listener.accept().await.unwrap();
            let mut magic1 = [0_u8; 8];
            conn.read_exact(&mut magic1).await.unwrap();
            let mut reply = [0_u8; 16];
            reply[..8].copy_from_slice(&0xdead_beef_u64.to_le_bytes());
            reply[8..16].copy_from_slice(&0x0126_u64.to_le_bytes());
            conn.write_all(&reply).await.unwrap();
        });
        let bad_magic = daemon.probe_with_timeout(short_timeout).await.unwrap_err();
        assert!(
            matches!(bad_magic, crate::nix_daemon::DaemonProbeError::InvalidMagic { .. }),
            "{bad_magic}"
        );
        bad_server.await.unwrap();
        std::fs::remove_file(&sock_path).unwrap();

        let good_listener = tokio::net::UnixListener::bind(&sock_path).unwrap();
        let good_server = tokio::spawn(async move {
            let (mut conn, _) = good_listener.accept().await.unwrap();
            let mut magic1 = [0_u8; 8];
            conn.read_exact(&mut magic1).await.unwrap();
            assert_eq!(u64::from_le_bytes(magic1), crate::nix_daemon::WORKER_MAGIC_1);
            let mut reply = [0_u8; 16];
            reply[..8].copy_from_slice(&crate::nix_daemon::WORKER_MAGIC_2.to_le_bytes());
            reply[8..16].copy_from_slice(&0x0126_u64.to_le_bytes());
            conn.write_all(&reply).await.unwrap();
        });
        daemon.probe_with_timeout(short_timeout).await.unwrap();
        good_server.await.unwrap();

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn classifies_nix_daemon_failures_without_false_positives_on_build_errors() {
        let refused = concat!(
            "error: cannot connect to socket at ",
            "\"/nix/var/nix/daemon-socket/socket\": Connection refused",
        );
        assert!(matches!(
            crate::nix_daemon::classify_stderr(refused.as_bytes()),
            Some(crate::nix_daemon::NixDaemonFailure::Unreachable(_))
        ));

        let refused_ansi =
            b"\x1b[31;1merror:\x1b[0m cannot connect to socket at '/tmp/s': Connection refused\n";
        assert!(matches!(
            crate::nix_daemon::classify_stderr(refused_ansi),
            Some(crate::nix_daemon::NixDaemonFailure::Unreachable(_))
        ));

        let disconnected = b"error: Nix daemon disconnected unexpectedly (maybe it crashed?)\n";
        assert!(matches!(
            crate::nix_daemon::classify_stderr(disconnected),
            Some(crate::nix_daemon::NixDaemonFailure::Disconnected(_))
        ));

        let remote_open = concat!(
            "error: cannot open connection to remote store 'unix:///tmp/s': ",
            "error: read of 32768 bytes: Connection reset by peer\n",
        );
        assert!(matches!(
            crate::nix_daemon::classify_stderr(remote_open.as_bytes()),
            Some(crate::nix_daemon::NixDaemonFailure::Disconnected(_))
        ));

        let drv_failure = concat!(
            "garimpo-test> error: Nix daemon disconnected unexpectedly\n",
            "error: Cannot build '/nix/store/abc-check.drv'.\n",
            "       Reason: builder failed with exit code 1.\n",
            "       Last 1 log lines:\n",
            "       > error: cannot connect to socket at ",
            "\"/nix/var/nix/daemon-socket/socket\": Connection refused\n",
        );
        assert_eq!(crate::nix_daemon::classify_stderr(drv_failure.as_bytes()), None);
    }

    #[test]
    fn daemon_health_deduplicates_same_reason_and_reports_recovery() {
        let health = crate::nix_daemon::DaemonHealth::default();
        let start = tokio::time::Instant::now();
        assert!(health.record_unavailable("refused", start));
        assert!(!health.record_unavailable("refused", start + std::time::Duration::from_secs(5)));
        assert!(health.record_unavailable("timed out", start + std::time::Duration::from_secs(10)));
        assert!(health.record_unavailable(
            "timed out",
            start + crate::nix_daemon::UNAVAILABLE_WARN_EVERY + std::time::Duration::from_secs(15)
        ));
        assert!(health.record_available());
        assert!(!health.record_available());
    }

    #[tokio::test]
    async fn real_nix_client_stderr_on_refused_and_dropped_socket_is_classified() {
        let dir =
            std::env::temp_dir().join(format!("garimpo-nix-real-stderr-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock_path = dir.join("socket");
        let nix_remote = format!("unix://{}", sock_path.display());

        {
            let stale = std::os::unix::net::UnixListener::bind(&sock_path).unwrap();
            drop(stale);
        }
        let refused_out = tokio::process::Command::new("nix")
            .args(["--extra-experimental-features", "nix-command", "store", "info"])
            .env("HOME", &dir)
            .env("XDG_CACHE_HOME", &dir)
            .env("NIX_REMOTE", &nix_remote)
            .output()
            .await;
        if let Ok(output) = refused_out {
            assert!(!output.status.success());
            let classified = crate::nix_daemon::classify_stderr(&output.stderr);
            assert!(
                matches!(classified, Some(crate::nix_daemon::NixDaemonFailure::Unreachable(_))),
                "stderr was: {}",
                String::from_utf8_lossy(&output.stderr)
            );

            std::fs::remove_file(&sock_path).unwrap();
            let listener = tokio::net::UnixListener::bind(&sock_path).unwrap();
            let dropper = tokio::spawn(async move {
                if let Ok((conn, _)) = listener.accept().await {
                    drop(conn);
                }
            });
            let dropped_out = tokio::process::Command::new("nix")
                .args(["--extra-experimental-features", "nix-command", "store", "info"])
                .env("HOME", &dir)
                .env("XDG_CACHE_HOME", &dir)
                .env("NIX_REMOTE", &nix_remote)
                .output()
                .await
                .unwrap();
            dropper.await.unwrap();
            assert!(!dropped_out.status.success());
            let classified = crate::nix_daemon::classify_stderr(&dropped_out.stderr);
            assert!(
                matches!(classified, Some(crate::nix_daemon::NixDaemonFailure::Disconnected(_))),
                "stderr was: {}",
                String::from_utf8_lossy(&dropped_out.stderr)
            );
        }

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
