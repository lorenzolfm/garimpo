use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

pub const DEFAULT_SOCKET_PATH: &str = "/nix/var/nix/daemon-socket/socket";
pub const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const WORKER_MAGIC_1: u64 = 0x6e69_7863;
const WORKER_MAGIC_2: u64 = 0x6478_696f;
const HANDSHAKE_REPLY_BYTES: usize = 16;
const DETAIL_MAX_BYTES: usize = 512;
const ANSWER_HOLDS_FOR: std::time::Duration = std::time::Duration::from_secs(1);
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
            Self::TimedOut { path, timeout } => {
                if timeout.subsec_millis() == 0 && timeout.as_secs() > 0 {
                    write!(
                        formatter,
                        "Nix daemon at {} did not answer within {}s",
                        path.display(),
                        timeout.as_secs()
                    )
                } else {
                    write!(
                        formatter,
                        "Nix daemon at {} did not answer within {}ms",
                        path.display(),
                        timeout.as_millis()
                    )
                }
            },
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
            None | Some("") => Self::from_path(std::path::PathBuf::from(DEFAULT_SOCKET_PATH)),
            Some(remote) if remote == "daemon" || remote.starts_with("daemon?") => {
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
        assert!(self.path.is_absolute(), "Nix daemon socket path must be absolute");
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
    answered_at: std::sync::Mutex<Option<tokio::time::Instant>>,
}

impl DaemonHealth {
    #[must_use]
    pub fn record_unavailable(&self, reason: &str, now: tokio::time::Instant) -> bool {
        assert!(!reason.is_empty(), "Nix daemon unavailable reason must not be empty");
        *self.answered_at.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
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
    pub fn answered_recently(&self, now: tokio::time::Instant) -> bool {
        let answered = *self.answered_at.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        answered.is_some_and(|at| now.saturating_duration_since(at) < ANSWER_HOLDS_FOR)
    }

    #[must_use]
    pub fn record_available(&self, now: tokio::time::Instant) -> bool {
        *self.answered_at.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(now);
        let mut guard = self.unavailable.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.take().is_some()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OomKills {
    before: Option<u64>,
}

impl OomKills {
    #[must_use]
    pub fn watch(proc_root: &std::path::Path) -> Self {
        Self { before: count_oom_kills(proc_root) }
    }

    #[must_use]
    pub fn happened(self, proc_root: &std::path::Path) -> bool {
        self.before.zip(count_oom_kills(proc_root)).is_some_and(|(before, after)| after > before)
    }
}

fn count_oom_kills(proc_root: &std::path::Path) -> Option<u64> {
    std::fs::read_to_string(proc_root.join("vmstat"))
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("oom_kill "))
        .and_then(|count| count.trim().parse().ok())
}

fn gib_text(mib: u32) -> String {
    let tenths = (u64::from(mib) * 10 + 512) / 1_024;
    if tenths % 10 == 0 {
        format!("{} GiB", tenths / 10)
    } else {
        format!("{}.{} GiB", tenths / 10, tenths % 10)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixDaemonFailure {
    Unreachable(String),
    Disconnected(String),
    OutOfMemory { worker: String, limit_mib: Option<u32> },
}

impl NixDaemonFailure {
    #[must_use]
    pub fn summary(&self, command: &str, elapsed: &str) -> String {
        assert!(!command.is_empty(), "command must not be empty");
        assert!(!elapsed.is_empty(), "elapsed must not be empty");
        let raw = match self {
            Self::Unreachable(detail) => format!(
                "Infrastructure failure: Nix daemon could not be reached during `{command}` after \
                 {elapsed}: {detail}"
            ),
            Self::Disconnected(detail) => format!(
                "Infrastructure failure: Nix daemon disconnected during `{command}` after \
                 {elapsed}: {detail}"
            ),
            Self::OutOfMemory { worker, limit_mib } => {
                let limit = limit_mib
                    .map_or_else(String::new, |limit| format!(" (limit {})", gib_text(limit)));
                format!(
                    "Infrastructure failure: out of memory on {worker}{limit}. The kernel killed \
                     the Nix daemon during `{command}` after {elapsed}."
                )
            },
        };
        let sanitized = if raw.contains('\0') { raw.replace('\0', "") } else { raw };
        let summary = if sanitized.len() <= crate::secrets::CHECK_RUN_MAX_BYTES {
            sanitized
        } else {
            let end = crate::secrets::floor_char_boundary(
                &sanitized,
                crate::secrets::CHECK_RUN_MAX_BYTES,
            );
            sanitized[..end].to_owned()
        };
        assert_ne!(summary, "");
        assert!(!summary.contains('\0'));
        assert!(summary.len() <= crate::secrets::CHECK_RUN_MAX_BYTES);
        summary
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StderrClassification {
    Definite(NixDaemonFailure),
    PossibleIpcIoError(String),
    None,
}

fn strip_nix_error_prefix(trimmed: &str) -> Option<&str> {
    trimmed.strip_prefix("error: ").or_else(|| trimmed.strip_prefix("error (ignored): "))
}

fn is_derivation_log_line(trimmed: &str) -> bool {
    if trimmed.starts_with('>') {
        return true;
    }
    trimmed
        .split_once("> ")
        .is_some_and(|(prefix, _)| !prefix.is_empty() && !prefix.chars().any(char::is_whitespace))
}

fn sanitize_detail(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(DETAIL_MAX_BYTES));
    for ch in raw.trim().chars() {
        let mapped = match ch {
            '\t' | '\r' => Some(' '),
            ch if ch.is_control() => None,
            ch => Some(ch),
        };
        let Some(mapped) = mapped else {
            continue;
        };
        if cleaned.len() + mapped.len_utf8() > DETAIL_MAX_BYTES {
            break;
        }
        cleaned.push(mapped);
    }
    let trimmed = cleaned.trim().to_owned();
    assert!(!trimmed.contains('\0'));
    assert!(trimmed.len() <= DETAIL_MAX_BYTES);
    trimmed
}

#[must_use]
pub fn classify_stderr_outcome(stderr_tail: &[u8]) -> StderrClassification {
    if stderr_tail.is_empty() {
        return StderrClassification::None;
    }
    let decoded = String::from_utf8_lossy(stderr_tail);
    let cleaned = crate::secrets::strip_ansi(&decoded);
    let mut possible_ipc_error: Option<String> = None;
    for line in cleaned.lines().rev() {
        let trimmed = line.trim();
        if let Some(body) = strip_nix_error_prefix(trimmed) {
            let lower = body.to_ascii_lowercase();
            if lower.contains("cannot connect to socket at ") {
                return StderrClassification::Definite(NixDaemonFailure::Unreachable(
                    sanitize_detail(body),
                ));
            }
            if lower.contains("nix daemon disconnected unexpectedly") {
                return StderrClassification::Definite(NixDaemonFailure::Disconnected(
                    sanitize_detail(body),
                ));
            }
            if lower.contains("cannot open connection to remote store ")
                && (lower.contains("'daemon'")
                    || lower.contains("\"daemon\"")
                    || lower.contains("'unix://")
                    || lower.contains("\"unix://"))
            {
                return StderrClassification::Definite(NixDaemonFailure::Disconnected(
                    sanitize_detail(body),
                ));
            }
            if possible_ipc_error.is_none()
                && (lower.contains("broken pipe")
                    || lower.contains("connection reset by peer")
                    || lower.contains("unexpected end-of-file"))
            {
                possible_ipc_error = Some(sanitize_detail(body));
            }
        } else if !is_derivation_log_line(trimmed)
            && trimmed.to_ascii_lowercase().contains("or the nix daemon may have crashed")
        {
            return StderrClassification::Definite(NixDaemonFailure::Disconnected(
                sanitize_detail(trimmed),
            ));
        }
    }
    match possible_ipc_error {
        Some(detail) => StderrClassification::PossibleIpcIoError(detail),
        None => StderrClassification::None,
    }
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
            crate::nix_daemon::DaemonSocket::resolve(Some("daemon?trusted=1")).unwrap().path(),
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

    fn temp_socket_dir(label: &str) -> std::path::PathBuf {
        let id = uuid::Uuid::new_v4().as_simple().to_string();
        let suffix = &id[..10];
        let dir = std::env::temp_dir().join(format!("nd-{label}-{suffix}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn probes_missing_refused_bad_magic_and_healthy_nix_daemon_sockets() {
        let dir = temp_socket_dir("p");
        let sock_path = dir.join("s");
        let daemon = crate::nix_daemon::DaemonSocket::from_path(sock_path.clone()).unwrap();
        let short_timeout = std::time::Duration::from_millis(300);

        let missing = daemon.probe_with_timeout(short_timeout).await.unwrap_err();
        assert!(
            matches!(
                missing,
                crate::nix_daemon::DaemonProbeError::Connect { ref source, .. }
                    if source.kind() == std::io::ErrorKind::NotFound
            ),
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
        std::fs::remove_file(&sock_path).unwrap();

        let zero_ver_listener = tokio::net::UnixListener::bind(&sock_path).unwrap();
        let zero_ver_server = tokio::spawn(async move {
            let (mut conn, _) = zero_ver_listener.accept().await.unwrap();
            let mut magic1 = [0_u8; 8];
            conn.read_exact(&mut magic1).await.unwrap();
            let mut reply = [0_u8; 16];
            reply[..8].copy_from_slice(&crate::nix_daemon::WORKER_MAGIC_2.to_le_bytes());
            conn.write_all(&reply).await.unwrap();
        });
        let zero_ver = daemon.probe_with_timeout(short_timeout).await.unwrap_err();
        assert!(
            matches!(zero_ver, crate::nix_daemon::DaemonProbeError::InvalidProtocolVersion { .. }),
            "{zero_ver}"
        );
        zero_ver_server.await.unwrap();
        std::fs::remove_file(&sock_path).unwrap();

        let eof_listener = tokio::net::UnixListener::bind(&sock_path).unwrap();
        let eof_server = tokio::spawn(async move {
            let (conn, _) = eof_listener.accept().await.unwrap();
            drop(conn);
        });
        let eof = daemon.probe_with_timeout(short_timeout).await.unwrap_err();
        assert!(matches!(eof, crate::nix_daemon::DaemonProbeError::HandshakeIo { .. }), "{eof}");
        eof_server.await.unwrap();
        std::fs::remove_file(&sock_path).unwrap();

        let stall_listener = tokio::net::UnixListener::bind(&sock_path).unwrap();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let stall_server = tokio::spawn(async move {
            let (_conn, _) = stall_listener.accept().await.unwrap();
            drop(release_rx.await);
        });
        let timed_out =
            daemon.probe_with_timeout(std::time::Duration::from_millis(50)).await.unwrap_err();
        assert!(
            matches!(timed_out, crate::nix_daemon::DaemonProbeError::TimedOut { .. }),
            "{timed_out}"
        );
        assert!(timed_out.to_string().contains("50ms"), "{timed_out}");
        release_tx.send(()).unwrap();
        stall_server.await.unwrap();

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_oom_kill_counts_only_while_somebody_watches() {
        let proc_root =
            std::env::temp_dir().join(format!("garimpo-vmstat-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&proc_root).unwrap();
        let kills = |count: u64| {
            let vmstat = format!("nr_free_pages 5\noom_kill {count}\noom_kill_disable 9\n");
            std::fs::write(proc_root.join("vmstat"), vmstat).unwrap();
        };
        let unreadable = crate::nix_daemon::OomKills::watch(&proc_root);
        kills(12);
        assert!(!unreadable.happened(&proc_root), "nobody knows how many there were before");
        let watch = crate::nix_daemon::OomKills::watch(&proc_root);
        assert!(!watch.happened(&proc_root), "the 12 kills are older than the watch");
        kills(13);
        assert!(watch.happened(&proc_root));
        std::fs::remove_file(proc_root.join("vmstat")).unwrap();
        assert!(!watch.happened(&proc_root));
        std::fs::remove_dir_all(&proc_root).unwrap();
    }

    #[test]
    fn a_daemon_that_ran_out_of_memory_says_so_with_the_worker_and_its_limit() {
        let summary = |limit_mib| {
            crate::nix_daemon::NixDaemonFailure::OutOfMemory {
                worker: "homelab-2".to_owned(),
                limit_mib,
            }
            .summary("nix build .#checks.x86_64-linux.test", "3m 59s")
        };
        assert_eq!(
            summary(Some(10_240)),
            "Infrastructure failure: out of memory on homelab-2 (limit 10 GiB). The kernel killed \
             the Nix daemon during `nix build .#checks.x86_64-linux.test` after 3m 59s."
        );
        assert!(summary(Some(1_536)).contains("on homelab-2 (limit 1.5 GiB)."));
        assert!(summary(Some(512)).contains("on homelab-2 (limit 0.5 GiB)."));
        assert!(summary(None).contains("out of memory on homelab-2. The kernel"));
    }

    #[test]
    fn classifies_nix_daemon_failures_without_false_positives_on_build_errors() {
        let refused = concat!(
            "error: cannot connect to socket at ",
            "\"/nix/var/nix/daemon-socket/socket\": Connection refused",
        );
        assert!(matches!(
            crate::nix_daemon::classify_stderr_outcome(refused.as_bytes()),
            crate::nix_daemon::StderrClassification::Definite(
                crate::nix_daemon::NixDaemonFailure::Unreachable(_)
            )
        ));

        let refused_ansi =
            b"\x1b[31;1merror:\x1b[0m cannot connect to socket at '/tmp/s': Connection refused\n";
        assert!(matches!(
            crate::nix_daemon::classify_stderr_outcome(refused_ansi),
            crate::nix_daemon::StderrClassification::Definite(
                crate::nix_daemon::NixDaemonFailure::Unreachable(_)
            )
        ));

        let disconnected = b"error: Nix daemon disconnected unexpectedly (maybe it crashed?)\n";
        assert!(matches!(
            crate::nix_daemon::classify_stderr_outcome(disconnected),
            crate::nix_daemon::StderrClassification::Definite(
                crate::nix_daemon::NixDaemonFailure::Disconnected(_)
            )
        ));

        let remote_open = concat!(
            "error: cannot open connection to remote store 'unix:///tmp/s': ",
            "error: read of 32768 bytes: Connection reset by peer\n",
        );
        assert!(matches!(
            crate::nix_daemon::classify_stderr_outcome(remote_open.as_bytes()),
            crate::nix_daemon::StderrClassification::Definite(
                crate::nix_daemon::NixDaemonFailure::Disconnected(_)
            )
        ));

        let drv_failure = concat!(
            "garimpo-test> error: Nix daemon disconnected unexpectedly\n",
            "garimpo-test> unexpected EOF, or the Nix daemon may have crashed\n",
            "error: Cannot build '/nix/store/abc-check.drv'.\n",
            "       Reason: builder failed with exit code 1.\n",
            "       Last 2 log lines:\n",
            "       > error: cannot connect to socket at ",
            "\"/nix/var/nix/daemon-socket/socket\": Connection refused\n",
            "       > or the Nix daemon may have crashed\n",
        );
        assert_eq!(
            crate::nix_daemon::classify_stderr_outcome(drv_failure.as_bytes()),
            crate::nix_daemon::StderrClassification::None
        );

        let daemon_crashed_note =
            b"       or the Nix daemon may have crashed while processing request\n";
        assert!(matches!(
            crate::nix_daemon::classify_stderr_outcome(daemon_crashed_note),
            crate::nix_daemon::StderrClassification::Definite(
                crate::nix_daemon::NixDaemonFailure::Disconnected(_)
            )
        ));

        let nul_and_ctrl = b"error: cannot connect to socket at \"/tmp/s\0\x07\": \rrefused\n";
        let crate::nix_daemon::StderrClassification::Definite(failure) =
            crate::nix_daemon::classify_stderr_outcome(nul_and_ctrl)
        else {
            panic!("expected definite nix daemon failure");
        };
        let summary = failure.summary("nix flake check -L", "0.2s");
        assert!(!summary.contains('\0'), "{summary:?}");
        assert!(!summary.contains('\x07'), "{summary:?}");
        assert!(!summary.contains('\r'), "{summary:?}");
        assert!(summary.contains("cannot connect to socket at"), "{summary}");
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
        assert!(!health.answered_recently(start));
        assert!(health.record_available(start));
        assert!(!health.record_available(start));
        assert!(health.answered_recently(start));
        assert!(!health.answered_recently(start + crate::nix_daemon::ANSWER_HOLDS_FOR));
        assert!(health.record_unavailable("refused", start));
        assert!(!health.answered_recently(start));
    }

    #[tokio::test]
    async fn real_nix_client_stderr_on_refused_and_dropped_socket_is_classified() {
        let dir = temp_socket_dir("r");
        let sock_path = dir.join("s");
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
            let classified = crate::nix_daemon::classify_stderr_outcome(&output.stderr);
            assert!(
                matches!(
                    classified,
                    crate::nix_daemon::StderrClassification::Definite(
                        crate::nix_daemon::NixDaemonFailure::Unreachable(_)
                    )
                ),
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
            let classified = crate::nix_daemon::classify_stderr_outcome(&dropped_out.stderr);
            assert!(
                matches!(
                    classified,
                    crate::nix_daemon::StderrClassification::Definite(
                        crate::nix_daemon::NixDaemonFailure::Disconnected(_)
                    )
                ),
                "stderr was: {}",
                String::from_utf8_lossy(&dropped_out.stderr)
            );
        }

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
