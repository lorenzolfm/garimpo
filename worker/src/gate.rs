use tokio::io::AsyncReadExt as _;

pub const GATE_INTERVAL_DEFAULT: std::time::Duration = std::time::Duration::from_secs(15);
pub const GATE_INTERVAL_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const GATE_INTERVAL_MAX: std::time::Duration = std::time::Duration::from_hours(1);
pub const GATE_HYSTERESIS_DEFAULT: std::time::Duration = std::time::Duration::from_mins(10);
pub const GATE_HYSTERESIS_MAX: std::time::Duration = std::time::Duration::from_hours(24);
pub const REPLACEMENT_WAIT_MAX: std::time::Duration = std::time::Duration::from_mins(15);
const GATE_CMD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const GATE_OUTPUT_BYTES_MAX: usize = 4_096;
const GATE_DRAIN_BYTES_MAX: usize = 1_048_576;
const GATE_REASON_BYTES_MAX: usize = 256;

const _: () = assert!(!GATE_INTERVAL_MIN.is_zero());
const _: () = assert!(GATE_INTERVAL_MIN.as_secs() <= GATE_INTERVAL_DEFAULT.as_secs());
const _: () = assert!(GATE_INTERVAL_DEFAULT.as_secs() <= GATE_INTERVAL_MAX.as_secs());
const _: () = assert!(GATE_HYSTERESIS_DEFAULT.as_secs() <= GATE_HYSTERESIS_MAX.as_secs());
const _: () = assert!(!GATE_CMD_TIMEOUT.is_zero());
const _: () = assert!(!REPLACEMENT_WAIT_MAX.is_zero());
const _: () = assert!(REPLACEMENT_WAIT_MAX.as_secs().is_multiple_of(60));
const _: () = assert!(GATE_DRAIN_BYTES_MAX >= GATE_OUTPUT_BYTES_MAX);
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

struct GateCancelSlot {
    token: tokio_util::sync::CancellationToken,
    veto: std::sync::OnceLock<GateVeto>,
    parent: Option<GateCancelToken>,
}

#[derive(Clone)]
pub struct GateCancelToken {
    slot: std::sync::Arc<GateCancelSlot>,
}

impl GateCancelToken {
    fn new() -> Self {
        Self {
            slot: std::sync::Arc::new(GateCancelSlot {
                token: tokio_util::sync::CancellationToken::new(),
                veto: std::sync::OnceLock::new(),
                parent: None,
            }),
        }
    }

    #[must_use]
    pub(crate) fn for_one_job(&self) -> Self {
        Self {
            slot: std::sync::Arc::new(GateCancelSlot {
                token: self.slot.token.child_token(),
                veto: std::sync::OnceLock::new(),
                parent: Some(self.clone()),
            }),
        }
    }

    pub(crate) fn shed(&self, veto: GateVeto) {
        assert!(self.slot.parent.is_some(), "only the token of one job can be shed");
        if self.is_cancelled() {
            return;
        }
        self.cancel_with(veto);
    }

    #[must_use]
    pub(crate) fn is_shed(&self) -> bool {
        self.slot.parent.is_some() && self.slot.veto.get().is_some()
    }

    fn cancel_with(&self, veto: GateVeto) {
        if self.slot.veto.get().is_none() {
            let set = self.slot.veto.set(veto);
            assert!(set.is_ok(), "cancel_with is serialized under its owner's mutex");
        }
        self.slot.token.cancel();
        assert!(self.slot.token.is_cancelled());
        assert!(self.slot.veto.get().is_some());
    }

    #[must_use]
    pub fn token(&self) -> tokio_util::sync::CancellationToken {
        self.slot.token.clone()
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.slot.token.is_cancelled()
    }

    #[must_use]
    pub fn veto(&self) -> Option<GateVeto> {
        let own = self.slot.veto.get().cloned();
        own.or_else(|| self.slot.parent.as_ref().and_then(Self::veto))
    }
}

#[derive(Debug)]
enum GateState {
    Available,
    LeaseBlocked { veto: GateVeto, clear_since: Option<tokio::time::Instant> },
    Stopped { veto: GateVeto, clear_since: Option<tokio::time::Instant> },
}

struct Pause {
    veto: GateVeto,
    cancel: GateCancelToken,
}

struct Replacement {
    veto: GateVeto,
    until: tokio::time::Instant,
}

struct GateInner {
    state: GateState,
    active_cancel: GateCancelToken,
    pause: Option<Pause>,
    replacement: Option<Replacement>,
    hold: Option<GateVeto>,
}

impl GateInner {
    fn assert_invariants(&self) {
        let stopped = matches!(self.state, GateState::Stopped { .. });
        assert_eq!(stopped, self.active_cancel.is_cancelled());
        if stopped {
            assert!(self.active_cancel.veto().is_some());
        }
        if let Some(pause) = &self.pause {
            assert!(pause.cancel.is_cancelled());
        }
    }

    const fn checked_veto(&self) -> Option<&GateVeto> {
        match &self.state {
            GateState::Available => None,
            GateState::LeaseBlocked { veto, .. } | GateState::Stopped { veto, .. } => Some(veto),
        }
    }

    fn veto(&self) -> Option<&GateVeto> {
        let pause = self.pause.as_ref().map(|pause| &pause.veto);
        let replacement = self.replacement.as_ref().map(|replacement| &replacement.veto);
        pause.or_else(|| self.checked_veto()).or(replacement).or(self.hold.as_ref())
    }

    fn end_overdue_replacement(&mut self, now: tokio::time::Instant) {
        if self.replacement.as_ref().is_some_and(|replacement| replacement.until <= now) {
            self.replacement = None;
            tracing::warn!(
                waited_seconds = REPLACEMENT_WAIT_MAX.as_secs(),
                "no new worker replaced this one; taking jobs again"
            );
        }
    }
}

enum PowerGateCheck {
    MacosLive,
    #[cfg(test)]
    Custom(std::sync::Arc<dyn Fn() -> crate::macos_power::MacosPowerState + Send + Sync>),
}

impl PowerGateCheck {
    async fn check(&self) -> Option<GateVeto> {
        match self {
            Self::MacosLive => crate::macos_power::check_power_state().await.veto(),
            #[cfg(test)]
            Self::Custom(check) => check().veto(),
        }
    }
}

pub struct GateController {
    config: Option<GateConfig>,
    power_check: Option<PowerGateCheck>,
    inner: std::sync::Mutex<GateInner>,
    available_notify: tokio::sync::Notify,
}

impl GateController {
    #[must_use]
    pub fn new(config: Option<GateConfig>) -> Self {
        let power_check = cfg!(target_os = "macos").then_some(PowerGateCheck::MacosLive);
        Self::with_power_gate(config, power_check)
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_power_check(
        config: Option<GateConfig>,
        check: impl Fn() -> crate::macos_power::MacosPowerState + Send + Sync + 'static,
    ) -> Self {
        Self::with_power_gate(config, Some(PowerGateCheck::Custom(std::sync::Arc::new(check))))
    }

    fn with_power_gate(config: Option<GateConfig>, power_check: Option<PowerGateCheck>) -> Self {
        let inner = GateInner {
            state: GateState::Available,
            active_cancel: GateCancelToken::new(),
            pause: None,
            replacement: None,
            hold: None,
        };
        inner.assert_invariants();
        Self {
            config,
            power_check,
            inner: std::sync::Mutex::new(inner),
            available_notify: tokio::sync::Notify::new(),
        }
    }

    #[must_use]
    pub const fn is_configured(&self) -> bool {
        self.interval().is_some()
    }

    #[must_use]
    pub fn current_veto(&self) -> Option<GateVeto> {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.assert_invariants();
        guard.end_overdue_replacement(tokio::time::Instant::now());
        guard.veto().cloned()
    }

    fn has_checked_veto(&self) -> bool {
        let guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.checked_veto().is_some()
    }

    #[must_use]
    pub(crate) fn wait_for_replacement(&self, project: &str, step: &str) -> String {
        let minutes = REPLACEMENT_WAIT_MAX.as_secs() / 60;
        let reason = sanitize_reason(&format!(
            "step {step} of {project} replaces this worker, which takes no job until then, for \
             {minutes} minutes at most"
        ));
        tracing::info!(reason, "waiting for a new worker to replace this one");
        let veto = GateVeto { kind: crate::proto::WorkerGateKind::Custom, reason: reason.clone() };
        let until = tokio::time::Instant::now() + REPLACEMENT_WAIT_MAX;
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.assert_invariants();
        guard.replacement = Some(Replacement { veto, until });
        assert!(guard.veto().is_some());
        drop(guard);
        reason
    }

    pub(crate) fn set_hold(&self, hold: Option<GateVeto>) -> bool {
        let kind = hold.as_ref().map(|veto| veto.kind);
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let is_same_kind = guard.hold.as_ref().map(|veto| veto.kind) == kind;
        guard.hold = hold;
        if is_same_kind {
            return false;
        }
        let is_open = guard.veto().is_none();
        drop(guard);
        if is_open {
            self.available_notify.notify_waiters();
        }
        true
    }

    pub(crate) fn set_pause(&self, pause: Option<GateVeto>) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.assert_invariants();
        if guard.pause.as_ref().map(|current| &current.veto) == pause.as_ref() {
            return false;
        }
        match pause {
            Some(veto) => {
                let cancel = if matches!(guard.state, GateState::Stopped { .. }) {
                    let cancel = GateCancelToken::new();
                    cancel.cancel_with(veto.clone());
                    cancel
                } else {
                    guard.active_cancel.cancel_with(veto.clone());
                    std::mem::replace(&mut guard.active_cancel, GateCancelToken::new())
                };
                guard.pause = Some(Pause { veto, cancel });
            },
            None => guard.pause = None,
        }
        guard.assert_invariants();
        let is_open = guard.veto().is_none();
        drop(guard);
        if is_open {
            self.available_notify.notify_waiters();
        }
        true
    }

    #[must_use]
    pub fn is_vetoed(&self) -> bool {
        self.current_veto().is_some()
    }

    #[must_use]
    pub fn job_cancel_token(&self) -> GateCancelToken {
        let guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.assert_invariants();
        guard.pause.as_ref().map_or(&guard.active_cancel, |pause| &pause.cancel).clone()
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

    async fn lease_veto(&self) -> Option<GateVeto> {
        if let Some(power) = &self.power_check
            && let Some(veto) = power.check().await
        {
            return Some(veto);
        }
        let config = self.config.as_ref()?;
        run_gate_command(&config.command, GateMode::Lease)
            .await
            .err()
            .map(|(kind, reason)| GateVeto { kind, reason })
    }

    pub async fn check_initial(&self) {
        if let Some(veto) = self.lease_veto().await {
            self.record_lease_veto(veto);
        }
    }

    pub async fn check_before_lease(&self, heartbeat_wake: &tokio::sync::Notify) -> bool {
        if self.is_vetoed() {
            return false;
        }
        if let Some(veto) = self.lease_veto().await {
            if self.record_lease_veto(veto) {
                heartbeat_wake.notify_one();
            }
            return false;
        }
        !self.is_vetoed()
    }

    pub async fn poll_once(&self, has_active_jobs: bool) -> bool {
        if has_active_jobs {
            if let Some(config) = &self.config
                && let Err((kind, reason)) =
                    run_gate_command(&config.command, GateMode::Running).await
            {
                return self.record_stop_veto(kind, reason);
            }
            if !self.has_checked_veto() {
                return match &self.power_check {
                    Some(power) => {
                        power.check().await.is_some_and(|veto| self.record_lease_veto(veto))
                    },
                    None => false,
                };
            }
        }

        if let Some(veto) = self.lease_veto().await {
            return self.record_lease_veto(veto);
        }
        let hysteresis =
            self.config.as_ref().map_or(std::time::Duration::ZERO, |config| config.hysteresis);
        self.record_pass(hysteresis)
    }

    fn record_lease_veto(&self, veto: GateVeto) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.assert_invariants();
        let changed = match &mut guard.state {
            GateState::Available => {
                tracing::warn!(
                    kind = ?veto.kind,
                    reason = %veto.reason,
                    "availability gate vetoed; pausing job leases"
                );
                guard.state = GateState::LeaseBlocked { veto, clear_since: None };
                true
            },
            GateState::LeaseBlocked { veto: current, clear_since }
            | GateState::Stopped { veto: current, clear_since } => {
                *clear_since = None;
                let changed = *current != veto;
                if changed {
                    tracing::warn!(
                        kind = ?veto.kind,
                        reason = %veto.reason,
                        "availability gate veto reason updated"
                    );
                    *current = veto;
                }
                changed
            },
        };
        guard.assert_invariants();
        changed
    }

    fn record_stop_veto(&self, kind: crate::proto::WorkerGateKind, reason: String) -> bool {
        let veto = GateVeto { kind, reason };
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.assert_invariants();
        let changed = match &mut guard.state {
            GateState::Available => {
                tracing::warn!(
                    kind = ?veto.kind,
                    reason = %veto.reason,
                    "availability gate vetoed while running; stopping active jobs"
                );
                guard.state = GateState::Stopped { veto: veto.clone(), clear_since: None };
                guard.active_cancel.cancel_with(veto);
                true
            },
            GateState::LeaseBlocked { veto: current, .. } => {
                let changed = *current != veto;
                tracing::warn!(
                    kind = ?veto.kind,
                    reason = %veto.reason,
                    "availability gate escalated to running stop; stopping active jobs"
                );
                guard.state = GateState::Stopped { veto: veto.clone(), clear_since: None };
                guard.active_cancel.cancel_with(veto);
                changed
            },
            GateState::Stopped { veto: current, clear_since } => {
                *clear_since = None;
                let changed = *current != veto;
                if changed {
                    tracing::warn!(
                        kind = ?veto.kind,
                        reason = %veto.reason,
                        "availability gate veto reason updated"
                    );
                    *current = veto;
                }
                changed
            },
        };
        guard.assert_invariants();
        changed
    }

    fn record_pass(&self, hysteresis: std::time::Duration) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.assert_invariants();
        let now = tokio::time::Instant::now();
        match &mut guard.state {
            GateState::Available => false,
            GateState::LeaseBlocked { clear_since, .. }
            | GateState::Stopped { clear_since, .. } => {
                let started = *clear_since.get_or_insert(now);
                if now.saturating_duration_since(started) < hysteresis {
                    return false;
                }
                if guard.active_cancel.is_cancelled() {
                    guard.active_cancel = GateCancelToken::new();
                }
                guard.state = GateState::Available;
                guard.assert_invariants();
                drop(guard);
                tracing::info!("availability gate cleared; resuming job leases");
                self.available_notify.notify_waiters();
                true
            },
        }
    }

    #[must_use]
    pub const fn interval(&self) -> Option<std::time::Duration> {
        match &self.config {
            Some(config) => Some(config.interval),
            None if self.power_check.is_some() => Some(GATE_INTERVAL_DEFAULT),
            None => None,
        }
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
        "pressure" => Some(crate::proto::WorkerGateKind::Pressure),
        _ => None,
    }
}

fn infer_gate_kind(reason: &str) -> crate::proto::WorkerGateKind {
    let lower = reason.to_ascii_lowercase();
    if lower.contains("disk") || lower.contains("storage") {
        crate::proto::WorkerGateKind::Disk
    } else if lower.contains("inhibit") {
        crate::proto::WorkerGateKind::Inhibit
    } else if lower.contains("battery")
        || lower.contains("ac power")
        || lower.contains("dark wake")
        || lower.contains("sleeping")
        || lower.contains("power state")
    {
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

pub(crate) fn sanitize_reason(raw: &str) -> String {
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
    let mut drained = 0_usize;
    let mut buf = [0_u8; 512];
    while drained < GATE_DRAIN_BYTES_MAX {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                drained = drained.saturating_add(n);
                if out.len() < GATE_OUTPUT_BYTES_MAX {
                    let take = n.min(GATE_OUTPUT_BYTES_MAX - out.len());
                    out.extend_from_slice(&buf[..take]);
                }
            },
        }
    }
    assert!(out.len() <= GATE_OUTPUT_BYTES_MAX);
    out
}

fn abort_reader(reader: Option<tokio::task::JoinHandle<Vec<u8>>>) {
    if let Some(handle) = reader {
        handle.abort();
    }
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
            abort_reader(stdout_reader);
            abort_reader(stderr_reader);
            return Err((
                crate::proto::WorkerGateKind::Custom,
                sanitize_reason(&format!("availability gate wait failed: {error}")),
            ));
        },
        Err(_) => {
            if let Err(error) = child.kill().await {
                tracing::debug!(%error, "failed to kill timed-out availability gate command");
            }
            abort_reader(stdout_reader);
            abort_reader(stderr_reader);
            return Err((
                crate::proto::WorkerGateKind::Custom,
                "availability gate timed out".to_owned(),
            ));
        },
    };
    if status.success() {
        abort_reader(stdout_reader);
        abort_reader(stderr_reader);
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

    fn veto(kind: crate::proto::WorkerGateKind, reason: &str) -> crate::gate::GateVeto {
        crate::gate::GateVeto { kind, reason: reason.to_owned() }
    }

    #[test]
    fn a_pause_stops_every_job_and_ends_without_hysteresis() {
        let gate = crate::gate::GateController::new(None);
        let before = gate.job_cancel_token();
        let paused = veto(crate::proto::WorkerGateKind::Inhibit, "paused by the owner");
        assert!(gate.set_pause(Some(paused.clone())));
        assert!(!gate.set_pause(Some(paused.clone())));
        assert_eq!(before.veto(), Some(paused.clone()));
        assert_eq!(gate.current_veto(), Some(paused));
        assert!(gate.job_cancel_token().is_cancelled(), "a job leased as the pause began stops");
        assert!(gate.set_pause(None));
        assert_eq!(gate.current_veto(), None);
        assert!(!gate.job_cancel_token().is_cancelled());
    }

    #[test]
    fn a_hold_blocks_leases_and_stops_no_job() {
        let gate = crate::gate::GateController::new(None);
        let running = gate.job_cancel_token();
        assert!(gate.set_hold(Some(veto(crate::proto::WorkerGateKind::Memory, "memory low"))));
        assert!(gate.is_vetoed());
        assert!(!running.is_cancelled());
        assert!(gate.set_hold(None));
        assert!(!gate.is_vetoed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_worker_about_to_be_replaced_takes_no_job_until_the_wait_ends() {
        let gate = crate::gate::GateController::with_power_gate(None, None);
        let running = gate.job_cancel_token();
        let wake = tokio::sync::Notify::new();
        assert!(gate.check_before_lease(&wake).await);

        let reason = gate.wait_for_replacement("garimpo", "deploy");
        let waiting = gate.current_veto().unwrap();
        assert_eq!(waiting.kind, crate::proto::WorkerGateKind::Custom);
        assert_eq!(waiting.reason, reason);
        assert_eq!(
            reason,
            "step deploy of garimpo replaces this worker, which takes no job until then, for 15 \
             minutes at most"
        );
        assert!(!running.is_cancelled(), "the job of another slot goes on");

        let half = crate::gate::REPLACEMENT_WAIT_MAX / 2;
        tokio::time::advance(half).await;
        assert!(!gate.check_before_lease(&wake).await);
        tokio::time::advance(half).await;
        assert!(gate.check_before_lease(&wake).await, "no new worker came");
    }

    #[test]
    fn shedding_one_job_leaves_the_others_and_a_stop_reaches_them_all() {
        let gate = crate::gate::GateController::new(None);
        let (first, second) =
            (gate.job_cancel_token().for_one_job(), gate.job_cancel_token().for_one_job());
        let low = veto(crate::proto::WorkerGateKind::Memory, "memory low");
        first.shed(low.clone());
        assert!(first.is_shed());
        assert_eq!(first.veto(), Some(low));
        assert!(!second.is_cancelled());
        let paused = veto(crate::proto::WorkerGateKind::Inhibit, "paused by the owner");
        gate.set_pause(Some(paused.clone()));
        assert!(second.is_cancelled());
        assert!(!second.is_shed());
        assert_eq!(second.veto(), Some(paused));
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

        let controller = crate::gate::GateController::with_power_gate(
            Some(crate::gate::GateConfig {
                command: script.clone(),
                interval: std::time::Duration::from_millis(20),
                hysteresis: std::time::Duration::from_millis(80),
            }),
            None,
        );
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
        std::fs::write(&state_file, "lease_fail").unwrap();
        assert!(!controller.check_before_lease(&wake).await);
        assert!(controller.is_vetoed());
        assert!(
            !token.is_cancelled(),
            "lease-mode veto must not cancel already-running jobs below stop limit"
        );
        assert!(
            !controller.poll_once(true).await,
            "running mode passes while lease mode remains blocked"
        );
        assert!(!token.is_cancelled());

        std::fs::write(&state_file, "running_fail").unwrap();
        assert!(controller.poll_once(true).await);
        assert!(token.is_cancelled());
        let captured = token.veto().expect("cancelled job token must preserve triggering veto");
        assert_eq!(captured.kind, crate::proto::WorkerGateKind::Disk);
        assert_eq!(captured.reason, "root disk at 85%, limit 85%");
        assert_eq!(controller.current_veto().unwrap().reason, "root disk at 85%, limit 85%");

        std::fs::write(&state_file, "pass").unwrap();
        assert!(!controller.poll_once(false).await);
        tokio::time::sleep(std::time::Duration::from_millis(90)).await;
        assert!(controller.poll_once(false).await);
        assert!(!controller.is_vetoed());
        assert_eq!(
            token.veto(),
            Some(captured),
            "captured veto must remain available after gate clears"
        );
        assert!(!controller.job_cancel_token().is_cancelled());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn an_unavailable_initial_power_reading_blocks_only_new_leases() {
        let native = crate::gate::GateController::new(None);
        assert_eq!(native.is_configured(), cfg!(target_os = "macos"));
        let controller = crate::gate::GateController::with_power_check(None, || {
            crate::macos_power::MacosPowerState::Unknown
        });
        controller.check_initial().await;
        let veto = controller.current_veto().unwrap();
        assert_eq!(veto.kind, crate::proto::WorkerGateKind::Power);
        assert_eq!(veto.reason, "macOS power state unavailable");
        assert!(!controller.job_cancel_token().is_cancelled());
        assert!(!controller.check_before_lease(&tokio::sync::Notify::new()).await);
    }

    #[tokio::test]
    async fn power_gate_vetoes_dark_wake_with_power_kind_and_clears_on_full_wake() {
        let sleeping = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let sleeping_check = std::sync::Arc::clone(&sleeping);
        let controller = crate::gate::GateController::with_power_check(None, move || {
            if sleeping_check.load(std::sync::atomic::Ordering::SeqCst) {
                crate::macos_power::MacosPowerState::DarkWake
            } else {
                crate::macos_power::MacosPowerState::FullWake
            }
        });

        assert!(controller.is_configured());
        assert_eq!(controller.interval(), Some(crate::gate::GATE_INTERVAL_DEFAULT));
        let wake = tokio::sync::Notify::new();
        assert!(!controller.check_before_lease(&wake).await);
        assert!(controller.is_vetoed());

        let veto = controller.current_veto().expect("Dark Wake must surface a veto");
        assert_eq!(veto.kind, crate::proto::WorkerGateKind::Power);
        assert!(veto.reason.contains("Dark Wake"), "reason: {}", veto.reason);
        let proto = veto.to_proto();
        assert_eq!(proto.kind, i32::from(crate::proto::WorkerGateKind::Power));
        assert!(proto.reason.contains("Dark Wake"));

        sleeping.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(controller.poll_once(false).await);
        assert!(!controller.is_vetoed());
        assert!(controller.check_before_lease(&wake).await);

        let running = controller.job_cancel_token();
        sleeping.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(controller.poll_once(true).await);
        assert!(!running.is_cancelled());
        sleeping.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(controller.poll_once(true).await);
        assert!(!controller.is_vetoed());
        assert!(controller.set_pause(Some(veto)));
        assert!(running.is_cancelled(), "clearing a lease veto must preserve running job tokens");
    }
}
