use tokio::io::AsyncReadExt as _;

pub const GATE_INTERVAL_DEFAULT: std::time::Duration = std::time::Duration::from_secs(15);
pub const GATE_INTERVAL_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const GATE_INTERVAL_MAX: std::time::Duration = std::time::Duration::from_hours(1);
pub const GATE_HYSTERESIS_DEFAULT: std::time::Duration = std::time::Duration::from_mins(10);
pub const GATE_HYSTERESIS_MAX: std::time::Duration = std::time::Duration::from_hours(24);
const GATE_CMD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const GATE_OUTPUT_BYTES_MAX: usize = 4_096;
const GATE_REASON_BYTES_MAX: usize = 256;

const _: () = assert!(!GATE_INTERVAL_MIN.is_zero());
const _: () = assert!(GATE_INTERVAL_MIN.as_secs() <= GATE_INTERVAL_DEFAULT.as_secs());
const _: () = assert!(GATE_INTERVAL_DEFAULT.as_secs() <= GATE_INTERVAL_MAX.as_secs());
const _: () = assert!(GATE_HYSTERESIS_DEFAULT.as_secs() <= GATE_HYSTERESIS_MAX.as_secs());
const _: () = assert!(!GATE_CMD_TIMEOUT.is_zero());
const _: () = assert!(GATE_OUTPUT_BYTES_MAX >= GATE_REASON_BYTES_MAX);
const _: () = assert!(GATE_REASON_BYTES_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateConfig {
    pub command: std::path::PathBuf,
    pub interval: std::time::Duration,
    pub hysteresis: std::time::Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateMode {
    Lease,
    Running,
}

impl GateMode {
    #[must_use]
    pub const fn as_env_value(self) -> &'static str {
        match self {
            Self::Lease => "lease",
            Self::Running => "running",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateVeto {
    pub kind: crate::proto::WorkerGateKind,
    pub reason: String,
}

impl GateVeto {
    #[must_use]
    pub fn to_proto(&self) -> crate::proto::WorkerGateState {
        crate::proto::WorkerGateState {
            kind: i32::from(self.kind),
            reason: self.reason.clone(),
            since: None,
        }
    }
}

#[derive(Debug)]
enum GateState {
    Available,
    Vetoed {
        kind: crate::proto::WorkerGateKind,
        reason: String,
        clear_since: Option<tokio::time::Instant>,
    },
}

pub struct GateController {
    config: Option<GateConfig>,
    state: std::sync::Mutex<GateState>,
    active_job_cancel: std::sync::Mutex<tokio_util::sync::CancellationToken>,
    available_notify: tokio::sync::Notify,
}

impl GateController {
    #[must_use]
    pub fn new(config: Option<GateConfig>) -> Self {
        Self {
            config,
            state: std::sync::Mutex::new(GateState::Available),
            active_job_cancel: std::sync::Mutex::new(tokio_util::sync::CancellationToken::new()),
            available_notify: tokio::sync::Notify::new(),
        }
    }

    #[must_use]
    pub const fn is_configured(&self) -> bool {
        self.config.is_some()
    }

    #[must_use]
    pub fn current_veto(&self) -> Option<GateVeto> {
        let guard = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match &*guard {
            GateState::Available => None,
            GateState::Vetoed { kind, reason, .. } => {
                Some(GateVeto { kind: *kind, reason: reason.clone() })
            },
        }
    }

    #[must_use]
    pub fn is_vetoed(&self) -> bool {
        self.current_veto().is_some()
    }

    #[must_use]
    pub fn job_cancel_token(&self) -> tokio_util::sync::CancellationToken {
        self.active_job_cancel.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    pub async fn wait_until_available_or_shutdown(
        &self,
        shutdown: &tokio_util::sync::CancellationToken,
        fallback: std::time::Duration,
    ) {
        let notified = self.available_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !self.is_vetoed() || shutdown.is_cancelled() {
            return;
        }
        tokio::select! {
            biased;
            () = shutdown.cancelled() => {},
            () = notified => {},
            () = tokio::time::sleep(fallback) => {},
        }
    }

    pub async fn check_initial(&self) {
        let Some(config) = &self.config else {
            return;
        };
        if let Err((kind, reason)) = run_gate_command(&config.command, GateMode::Lease).await {
            self.record_veto(kind, reason);
        }
    }

    pub async fn check_before_lease(&self, heartbeat_wake: &tokio::sync::Notify) -> bool {
        let Some(config) = &self.config else {
            return true;
        };
        if self.is_vetoed() {
            return false;
        }
        match run_gate_command(&config.command, GateMode::Lease).await {
            Ok(()) => true,
            Err((kind, reason)) => {
                if self.record_veto(kind, reason) {
                    heartbeat_wake.notify_one();
                }
                false
            },
        }
    }

    pub async fn poll_once(&self, has_active_jobs: bool) -> bool {
        let Some(config) = &self.config else {
            return false;
        };
        let mode =
            if has_active_jobs && !self.is_vetoed() { GateMode::Running } else { GateMode::Lease };
        match run_gate_command(&config.command, mode).await {
            Ok(()) => self.record_pass(config.hysteresis),
            Err((kind, reason)) => self.record_veto(kind, reason),
        }
    }

    fn record_veto(&self, kind: crate::proto::WorkerGateKind, reason: String) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let changed = match &mut *guard {
            GateState::Available => {
                tracing::warn!(?kind, %reason, "availability gate vetoed; pausing job leases");
                *guard = GateState::Vetoed { kind, reason, clear_since: None };
                true
            },
            GateState::Vetoed { kind: current_kind, reason: current_reason, clear_since } => {
                *clear_since = None;
                let changed = *current_kind != kind || *current_reason != reason;
                if changed {
                    tracing::warn!(?kind, %reason, "availability gate veto reason updated");
                    *current_kind = kind;
                    *current_reason = reason;
                }
                changed
            },
        };
        drop(guard);
        self.active_job_cancel.lock().unwrap_or_else(std::sync::PoisonError::into_inner).cancel();
        changed
    }

    fn record_pass(&self, hysteresis: std::time::Duration) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = tokio::time::Instant::now();
        match &mut *guard {
            GateState::Available => false,
            GateState::Vetoed { clear_since, .. } => {
                let started = *clear_since.get_or_insert(now);
                if now.saturating_duration_since(started) < hysteresis {
                    return false;
                }
                *guard = GateState::Available;
                drop(guard);
                tracing::info!("availability gate cleared; resuming job leases");
                let mut cancel_guard = self
                    .active_job_cancel
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *cancel_guard = tokio_util::sync::CancellationToken::new();
                drop(cancel_guard);
                self.available_notify.notify_waiters();
                true
            },
        }
    }

    #[must_use]
    pub fn interval(&self) -> Option<std::time::Duration> {
        self.config.as_ref().map(|config| config.interval)
    }
}

fn parse_gate_kind_tag(tag: &str) -> Option<crate::proto::WorkerGateKind> {
    match tag {
        "disk" => Some(crate::proto::WorkerGateKind::Disk),
        "inhibit" => Some(crate::proto::WorkerGateKind::Inhibit),
        "power" => Some(crate::proto::WorkerGateKind::Power),
        "idle" => Some(crate::proto::WorkerGateKind::Idle),
        "time_window" => Some(crate::proto::WorkerGateKind::TimeWindow),
        "process" => Some(crate::proto::WorkerGateKind::Process),
        "gpu" => Some(crate::proto::WorkerGateKind::Gpu),
        "memory" => Some(crate::proto::WorkerGateKind::Memory),
        "conflict_unit" => Some(crate::proto::WorkerGateKind::ConflictUnit),
        "custom" => Some(crate::proto::WorkerGateKind::Custom),
        _ => None,
    }
}

fn infer_gate_kind(reason: &str) -> crate::proto::WorkerGateKind {
    let lower = reason.to_ascii_lowercase();
    if lower.contains("disk") || lower.contains("storage") {
        crate::proto::WorkerGateKind::Disk
    } else if lower.contains("inhibit") {
        crate::proto::WorkerGateKind::Inhibit
    } else if lower.contains("battery") || lower.contains("ac power") {
        crate::proto::WorkerGateKind::Power
    } else if lower.contains("idle") {
        crate::proto::WorkerGateKind::Idle
    } else if lower.contains("time window") {
        crate::proto::WorkerGateKind::TimeWindow
    } else if lower.contains("gpu") || lower.contains("nvidia") {
        crate::proto::WorkerGateKind::Gpu
    } else if lower.contains("memory") {
        crate::proto::WorkerGateKind::Memory
    } else {
        crate::proto::WorkerGateKind::Custom
    }
}

fn sanitize_reason(raw: &str) -> String {
    let cleaned: String = raw.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
    let trimmed = cleaned.trim();
    if trimmed.len() <= GATE_REASON_BYTES_MAX {
        return trimmed.to_owned();
    }
    let mut end = GATE_REASON_BYTES_MAX;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    trimmed[..end].trim_end().to_owned()
}

fn first_non_empty_line(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    text.lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_owned)
}

#[must_use]
pub fn parse_gate_output(
    exit_code: Option<i32>,
    stderr: &[u8],
    stdout: &[u8],
) -> (crate::proto::WorkerGateKind, String) {
    let line = first_non_empty_line(stderr).or_else(|| first_non_empty_line(stdout));
    if let Some(line) = line {
        if let Some((tag, rest)) = line.split_once('\t')
            && let Some(kind) = parse_gate_kind_tag(tag.trim())
        {
            let reason = sanitize_reason(rest);
            if !reason.is_empty() {
                return (kind, reason);
            }
        }
        let reason = sanitize_reason(&line);
        if !reason.is_empty() {
            let kind = infer_gate_kind(&reason);
            return (kind, reason);
        }
    }
    let fallback = match exit_code {
        Some(code) => format!("availability gate vetoed (exit {code})"),
        None => "availability gate vetoed".to_owned(),
    };
    (crate::proto::WorkerGateKind::Custom, fallback)
}

async fn read_bounded(mut reader: impl tokio::io::AsyncRead + Unpin) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0_u8; 512];
    while out.len() < GATE_OUTPUT_BYTES_MAX {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let take = n.min(GATE_OUTPUT_BYTES_MAX - out.len());
                out.extend_from_slice(&buf[..take]);
            },
        }
    }
    assert!(out.len() <= GATE_OUTPUT_BYTES_MAX);
    out
}

pub async fn run_gate_command(
    command: &std::path::Path,
    mode: GateMode,
) -> Result<(), (crate::proto::WorkerGateKind, String)> {
    let mut child = match tokio::process::Command::new(command)
        .env("GARIMPO_GATE_MODE", mode.as_env_value())
        .env("GARIMPO_GATE_STRUCTURED", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return Err((
                crate::proto::WorkerGateKind::Custom,
                sanitize_reason(&format!("availability gate failed to run: {error}")),
            ));
        },
    };
    let stdout_reader = child.stdout.take().map(|stdout| tokio::spawn(read_bounded(stdout)));
    let stderr_reader = child.stderr.take().map(|stderr| tokio::spawn(read_bounded(stderr)));
    let waited = tokio::time::timeout(GATE_CMD_TIMEOUT, child.wait()).await;
    let status = match waited {
        Ok(Ok(status)) => status,
        Ok(Err(error)) => {
            return Err((
                crate::proto::WorkerGateKind::Custom,
                sanitize_reason(&format!("availability gate wait failed: {error}")),
            ));
        },
        Err(_) => {
            drop(child.kill().await);
            return Err((
                crate::proto::WorkerGateKind::Custom,
                "availability gate timed out".to_owned(),
            ));
        },
    };
    if status.success() {
        return Ok(());
    }
    let stderr = match stderr_reader {
        Some(handle) => handle.await.unwrap_or_default(),
        None => Vec::new(),
    };
    let stdout = match stdout_reader {
        Some(handle) => handle.await.unwrap_or_default(),
        None => Vec::new(),
    };
    Err(parse_gate_output(status.code(), &stderr, &stdout))
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_structured_and_unstructured_gate_output() {
        let (kind, reason) =
            crate::gate::parse_gate_output(Some(1), b"disk\troot disk at 85%, limit 85%\n", b"");
        assert_eq!(kind, crate::proto::WorkerGateKind::Disk);
        assert_eq!(reason, "root disk at 85%, limit 85%");

        let (kind, reason) = crate::gate::parse_gate_output(
            Some(1),
            b"inhibit\tinhibit file present: /tmp/garimpo-worker.inhibit\n",
            b"",
        );
        assert_eq!(kind, crate::proto::WorkerGateKind::Inhibit);
        assert_eq!(reason, "inhibit file present: /tmp/garimpo-worker.inhibit");

        let (kind, reason) = crate::gate::parse_gate_output(Some(1), b"root disk at 90%\n", b"");
        assert_eq!(kind, crate::proto::WorkerGateKind::Disk);
        assert_eq!(reason, "root disk at 90%");

        let (kind, reason) = crate::gate::parse_gate_output(Some(2), b"", b"");
        assert_eq!(kind, crate::proto::WorkerGateKind::Custom);
        assert_eq!(reason, "availability gate vetoed (exit 2)");
    }

    #[tokio::test]
    async fn gate_controller_distinguishes_lease_and_running_modes_and_enforces_hysteresis() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("garimpo-gate-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("gate.sh");
        let state_file = dir.join("mode");
        std::fs::write(&state_file, "lease_fail").unwrap();
        std::fs::write(
            &script,
            format!(
                concat!(
                    "#!/bin/sh\n",
                    "set -eu\n",
                    "state=$(cat '{}')\n",
                    "if [ \"$state\" = lease_fail ] && [ \"$GARIMPO_GATE_MODE\" = lease ]; then\n",
                    "  printf 'disk\\troot disk at 84%%, lease limit 80%%\\n' >&2\n",
                    "  exit 1\n",
                    "fi\n",
                    "if [ \"$state\" = running_fail ] && ",
                    "[ \"$GARIMPO_GATE_MODE\" = running ]; then\n",
                    "  printf 'disk\\troot disk at 85%%, limit 85%%\\n' >&2\n",
                    "  exit 1\n",
                    "fi\n",
                    "exit 0\n",
                ),
                state_file.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let controller = crate::gate::GateController::new(Some(crate::gate::GateConfig {
            command: script.clone(),
            interval: std::time::Duration::from_millis(20),
            hysteresis: std::time::Duration::from_millis(80),
        }));
        let wake = tokio::sync::Notify::new();
        assert!(!controller.check_before_lease(&wake).await);
        let veto = controller.current_veto().unwrap();
        assert_eq!(veto.kind, crate::proto::WorkerGateKind::Disk);
        assert_eq!(veto.reason, "root disk at 84%, lease limit 80%");

        std::fs::write(&state_file, "pass").unwrap();
        assert!(!controller.poll_once(false).await);
        assert!(controller.is_vetoed());
        tokio::time::sleep(std::time::Duration::from_millis(90)).await;
        assert!(controller.poll_once(false).await);
        assert!(!controller.is_vetoed());

        let token = controller.job_cancel_token();
        assert!(!token.is_cancelled());
        std::fs::write(&state_file, "running_fail").unwrap();
        assert!(controller.poll_once(true).await);
        assert!(token.is_cancelled());
        assert_eq!(controller.current_veto().unwrap().reason, "root disk at 85%, limit 85%");

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
