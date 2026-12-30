pub const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
pub const RESUME_AFTER: std::time::Duration = std::time::Duration::from_mins(1);
pub const SETTLE_AFTER_SHED: std::time::Duration = std::time::Duration::from_secs(20);
pub const SHED_AFTER_CHECKS: u8 = 2;
pub(crate) const PERCENT_MAX: u32 = 100;
pub(crate) const LOAD_PERCENT_MAX: u32 = 10_000;

const _: () = assert!(!CHECK_EVERY.is_zero());
const _: () = assert!(CHECK_EVERY.as_secs() < SETTLE_AFTER_SHED.as_secs());
const _: () = assert!(SHED_AFTER_CHECKS > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Signal {
    MemoryAvailable,
    DiskUsed,
    CpuStall,
    MemoryStall,
    IoStall,
    Load,
}

impl Signal {
    pub const ALL: [Self; 6] = [
        Self::MemoryAvailable,
        Self::DiskUsed,
        Self::CpuStall,
        Self::MemoryStall,
        Self::IoStall,
        Self::Load,
    ];

    pub const LINUX: [Self; 4] =
        [Self::MemoryAvailable, Self::MemoryStall, Self::IoStall, Self::CpuStall];

    pub const MACOS: [Self; 3] = [Self::MemoryAvailable, Self::MemoryStall, Self::Load];

    #[must_use]
    pub const fn flag_name(self) -> &'static str {
        match self {
            Self::MemoryAvailable => "memory-available-mib",
            Self::DiskUsed => "disk-used-percent",
            Self::CpuStall => "cpu-stall-percent",
            Self::MemoryStall => "memory-stall-percent",
            Self::IoStall => "io-stall-percent",
            Self::Load => "load-percent",
        }
    }

    const fn kind(self) -> crate::proto::WorkerGateKind {
        match self {
            Self::MemoryAvailable | Self::MemoryStall => crate::proto::WorkerGateKind::Memory,
            Self::DiskUsed => crate::proto::WorkerGateKind::Disk,
            Self::CpuStall | Self::IoStall | Self::Load => crate::proto::WorkerGateKind::Pressure,
        }
    }

    const fn is_worse_when_low(self) -> bool {
        matches!(self, Self::MemoryAvailable)
    }

    const fn value_max(self) -> u32 {
        match self {
            Self::MemoryAvailable => crate::options::BUDGET_MEMORY_MIB_MAX,
            Self::Load => LOAD_PERCENT_MAX,
            Self::DiskUsed | Self::CpuStall | Self::MemoryStall | Self::IoStall => PERCENT_MAX,
        }
    }

    const fn resume_after(self) -> std::time::Duration {
        match self {
            Self::DiskUsed => std::time::Duration::ZERO,
            Self::MemoryAvailable
            | Self::CpuStall
            | Self::MemoryStall
            | Self::IoStall
            | Self::Load => RESUME_AFTER,
        }
    }

    fn describe(self, value: u32, limit: u32) -> String {
        match self {
            Self::MemoryAvailable => format!("{value} MiB of memory available, limit {limit} MiB"),
            Self::DiskUsed => format!("disk {value}% full, limit {limit}%"),
            Self::CpuStall => {
                format!("programs waited for the CPU {value}% of 10 s, limit {limit}%")
            },
            Self::MemoryStall => {
                format!("every task waited for memory {value}% of 10 s, limit {limit}%")
            },
            Self::IoStall => format!("every task waited for I/O {value}% of 10 s, limit {limit}%"),
            Self::Load => format!("load at {value}% of the cores, limit {limit}%"),
        }
    }

    fn describe_clear(self, clear: u32) -> String {
        let calm = RESUME_AFTER.as_secs();
        match self {
            Self::MemoryAvailable => format!("jobs again after {calm} s with {clear} MiB"),
            Self::DiskUsed => format!("jobs again below {clear}%"),
            Self::CpuStall | Self::MemoryStall | Self::IoStall | Self::Load => {
                format!("jobs again after {calm} s below {clear}%")
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    hold: u32,
    shed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Clear,
    Near,
    Hold,
    Shed,
}

impl Limits {
    #[must_use]
    pub fn try_new(signal: Signal, hold: u32, shed: u32) -> Option<Self> {
        let ordered = if signal.is_worse_when_low() { shed < hold } else { hold < shed };
        let in_range = hold > 0 && shed > 0 && hold.max(shed) <= signal.value_max();
        (ordered && in_range).then_some(Self { hold, shed })
    }

    #[must_use]
    pub const fn default_for(signal: Signal) -> Self {
        let (hold, shed) = match signal {
            Signal::MemoryAvailable => (4_096, 2_048),
            Signal::DiskUsed => (80, 85),
            Signal::CpuStall => (50, 80),
            Signal::MemoryStall => (5, 10),
            Signal::IoStall => (20, 40),
            Signal::Load => (150, 250),
        };
        Self { hold, shed }
    }

    #[must_use]
    pub const fn hold(self) -> u32 {
        self.hold
    }

    #[must_use]
    pub const fn shed(self) -> u32 {
        self.shed
    }

    #[must_use]
    pub fn clear(self, signal: Signal) -> u32 {
        match signal {
            Signal::MemoryAvailable => self.hold.saturating_add(self.hold / 4),
            Signal::DiskUsed => self.hold.saturating_sub(2).max(1),
            Signal::CpuStall | Signal::MemoryStall | Signal::IoStall | Signal::Load => {
                (self.hold - self.hold.div_ceil(5)).max(1)
            },
        }
    }

    fn level(self, signal: Signal, value: u32) -> Level {
        let reaches = |limit: u32| {
            if signal.is_worse_when_low() { value < limit } else { value >= limit }
        };
        if reaches(self.shed) {
            Level::Shed
        } else if reaches(self.hold) {
            Level::Hold
        } else if reaches(self.clear(signal)) {
            Level::Near
        } else {
            Level::Clear
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thresholds(std::collections::BTreeMap<Signal, Limits>);

impl Default for Thresholds {
    fn default() -> Self {
        Self(Signal::ALL.map(|signal| (signal, Limits::default_for(signal))).into())
    }
}

impl Thresholds {
    pub fn set(&mut self, signal: Signal, limits: Limits) {
        self.0.insert(signal, limits);
        assert_eq!(self.0.len(), Signal::ALL.len());
    }

    #[must_use]
    pub fn get(&self, signal: Signal) -> Limits {
        self.0
            .get(&signal)
            .copied()
            .unwrap_or_else(|| unreachable!("every signal has limits from the start"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub value: u32,
    pub path: Option<std::path::PathBuf>,
}

impl From<u32> for Reading {
    fn from(value: u32) -> Self {
        Self { value, path: None }
    }
}

impl Reading {
    fn veto(&self, signal: Signal, state: &str) -> crate::gate::GateVeto {
        let reason = self.path.as_ref().map_or_else(
            || state.to_owned(),
            |path| crate::gate::sanitize_reason(&format!("{state} ({})", path.display())),
        );
        crate::gate::GateVeto { kind: signal.kind(), reason }
    }
}

pub type Readings = std::collections::BTreeMap<Signal, Reading>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Hold {
    opened_with: u32,
    last: Reading,
    clear_since: Option<tokio::time::Instant>,
}

impl Hold {
    fn open(signal: Signal, limits: Limits, reading: &Reading) -> Self {
        tracing::info!(
            signal = signal.flag_name(),
            opened_with = reading.value,
            limit = limits.hold(),
            clear = limits.clear(signal),
            "a pressure hold opened"
        );
        Self { opened_with: reading.value, last: reading.clone(), clear_since: None }
    }

    fn end(self, signal: Signal, limits: Limits, reading: Option<&Reading>) {
        tracing::info!(
            signal = signal.flag_name(),
            opened_with = self.opened_with,
            now = reading.map(|reading| reading.value),
            limit = limits.hold(),
            clear = limits.clear(signal),
            "a pressure hold ended"
        );
    }

    fn veto(&self, signal: Signal, limits: Limits) -> crate::gate::GateVeto {
        let mut state = signal.describe(self.last.value, limits.hold());
        if limits.level(signal, self.last.value) < Level::Hold {
            state = format!("{state}, {}", signal.describe_clear(limits.clear(signal)));
        }
        self.last.veto(signal, &state)
    }
}

pub struct Watch {
    thresholds: Thresholds,
    holds: std::collections::BTreeMap<Signal, Hold>,
    shed_checks: u8,
    last_shed: Option<tokio::time::Instant>,
}

impl Watch {
    #[must_use]
    pub const fn new(thresholds: Thresholds) -> Self {
        let holds = std::collections::BTreeMap::new();
        Self { thresholds, holds, shed_checks: 0, last_shed: None }
    }

    #[must_use]
    pub fn hold(&self) -> Option<crate::gate::GateVeto> {
        self.holds
            .iter()
            .map(|(&signal, hold)| (signal, hold, self.thresholds.get(signal)))
            .max_by_key(|&(signal, hold, limits)| {
                (limits.level(signal, hold.last.value), std::cmp::Reverse(signal))
            })
            .map(|(signal, hold, limits)| hold.veto(signal, limits))
    }

    pub fn set_limits(&mut self, signal: Signal, limits: Limits) {
        self.thresholds.set(signal, limits);
    }

    fn follow(&mut self, now: tokio::time::Instant, signal: Signal, reading: Option<&Reading>) {
        let limits = self.thresholds.get(signal);
        let level = reading.map(|reading| limits.level(signal, reading.value));
        let mut open = match self.holds.entry(signal) {
            std::collections::btree_map::Entry::Occupied(open) => open,
            std::collections::btree_map::Entry::Vacant(free) => {
                if let Some(reading) = reading.filter(|_| level >= Some(Level::Hold)) {
                    free.insert(Hold::open(signal, limits, reading));
                }
                return;
            },
        };
        let hold = open.get_mut();
        if let Some(reading) = reading {
            hold.last = reading.clone();
        }
        let resume_after = match level {
            Some(Level::Near | Level::Hold | Level::Shed) => {
                hold.clear_since = None;
                return;
            },
            Some(Level::Clear) => signal.resume_after(),
            None => RESUME_AFTER,
        };
        let since = *hold.clear_since.get_or_insert(now);
        if now.saturating_duration_since(since) >= resume_after {
            open.remove().end(signal, limits, reading);
        }
    }

    pub fn see(
        &mut self,
        now: tokio::time::Instant,
        readings: &Readings,
        is_stopping_one: bool,
    ) -> Option<crate::gate::GateVeto> {
        for signal in Signal::ALL {
            self.follow(now, signal, readings.get(&signal));
        }
        let worst = readings
            .iter()
            .map(|(&signal, reading)| {
                (self.thresholds.get(signal).level(signal, reading.value), signal, reading)
            })
            .max_by_key(|&(level, signal, _)| (level, std::cmp::Reverse(signal)));
        let Some((Level::Shed, signal, reading)) = worst else {
            self.shed_checks = 0;
            return None;
        };
        self.shed_checks = self.shed_checks.saturating_add(1);
        let settled =
            self.last_shed.is_none_or(|at| now.saturating_duration_since(at) >= SETTLE_AFTER_SHED);
        if self.shed_checks < SHED_AFTER_CHECKS || !settled || is_stopping_one {
            return None;
        }
        assert!(
            self.holds.contains_key(&signal),
            "a worker that gives a job back takes no new one"
        );
        self.shed_checks = 0;
        self.last_shed = Some(now);
        let limit = self.thresholds.get(signal).shed();
        Some(reading.veto(signal, &signal.describe(reading.value, limit)))
    }
}

pub(crate) fn apply_hold(
    gate: &crate::gate::GateController,
    veto: Option<crate::gate::GateVeto>,
) -> bool {
    let reason = veto.as_ref().map(|veto| veto.reason.clone());
    let changed = gate.set_hold(veto);
    match reason {
        Some(reason) if changed => tracing::warn!(%reason, "taking no new jobs"),
        None if changed => tracing::info!("taking new jobs again"),
        Some(_) | None => {},
    }
    changed
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_signal_has_ordered_default_limits() {
        for signal in crate::pressure::Signal::ALL {
            let limits = crate::pressure::Limits::default_for(signal);
            let (hold, shed) = (limits.hold(), limits.shed());
            assert!(crate::pressure::Limits::try_new(signal, hold, shed).is_some());
            assert!(crate::pressure::Limits::try_new(signal, shed, hold).is_none());
            assert!(crate::pressure::Limits::try_new(signal, hold, hold).is_none());
            let clear = limits.clear(signal);
            assert!(if signal.is_worse_when_low() { clear > hold } else { clear < hold });
        }
    }

    #[test]
    fn a_reason_with_any_path_is_one_that_garimpo_accepts() {
        let path = format!("/state\ndir/{}", "\u{e9}".repeat(300));
        let reading = crate::pressure::Reading { value: 83, path: Some(path.into()) };
        let reason = reading.veto(crate::pressure::Signal::DiskUsed, "disk 83% full").reason;
        assert!(reason.starts_with("disk 83% full (/state dir/\u{e9}"), "{reason}");
        assert!(reason.len() <= 256, "{}", reason.len());
    }

    #[test]
    fn the_log_of_a_hold_that_ends_has_a_value_of_now_only_if_there_is_one() {
        use std::io::Read as _;
        let disk = crate::pressure::Signal::DiskUsed;
        let end_with = |readings: crate::pressure::Readings| {
            let (mut log, writer) = std::io::pipe().unwrap();
            let subscriber = crate::logging::subscriber(
                crate::logging::LogFormat::Json,
                tracing_subscriber::EnvFilter::new("info"),
                std::sync::Arc::new(writer),
            );
            tracing::subscriber::with_default(subscriber, || {
                let mut watch = crate::pressure::Watch::new(crate::pressure::Thresholds::default());
                let opened = tokio::time::Instant::now();
                watch.see(opened, &[(disk, 83.into())].into(), false);
                assert!(watch.hold().is_some());
                watch.see(opened, &readings, false);
                watch.see(opened + crate::pressure::RESUME_AFTER, &readings, false);
                assert_eq!(watch.hold(), None);
            });
            let mut text = String::new();
            log.read_to_string(&mut text).unwrap();
            let end: serde_json::Value =
                serde_json::from_str(text.lines().last().unwrap()).unwrap();
            assert_eq!(end["message"], "a pressure hold ended");
            assert_eq!(end["opened_with"], 83);
            end["now"].as_u64()
        };
        assert_eq!(end_with([(disk, 65.into())].into()), Some(65));
        assert_eq!(end_with(crate::pressure::Readings::new()), None);
    }

    #[test]
    fn the_strictest_limit_of_a_percentage_can_still_clear() {
        for signal in crate::pressure::Signal::ALL {
            if signal.is_worse_when_low() {
                continue;
            }
            for hold in 1..crate::pressure::PERCENT_MAX {
                let limits = crate::pressure::Limits::try_new(signal, hold, hold + 1).unwrap();
                assert_eq!(limits.level(signal, 0), crate::pressure::Level::Clear, "{signal:?}");
                assert_eq!(limits.level(signal, hold), crate::pressure::Level::Hold, "{signal:?}");
            }
        }
    }
}
