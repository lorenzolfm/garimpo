pub const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
pub const RESUME_AFTER: std::time::Duration = std::time::Duration::from_mins(1);
pub const SETTLE_AFTER_SHED: std::time::Duration = std::time::Duration::from_secs(20);
pub const SHED_AFTER_CHECKS: u8 = 2;
const PERCENT_MAX: u32 = 100;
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

pub type Readings = std::collections::BTreeMap<Signal, u32>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Held {
    veto: crate::gate::GateVeto,
    signal: Signal,
    clear_since: Option<tokio::time::Instant>,
}

pub struct Watch {
    thresholds: Thresholds,
    held: Option<Held>,
    shed_checks: u8,
    last_shed: Option<tokio::time::Instant>,
}

impl Watch {
    #[must_use]
    pub const fn new(thresholds: Thresholds) -> Self {
        Self { thresholds, held: None, shed_checks: 0, last_shed: None }
    }

    #[must_use]
    pub fn hold(&self) -> Option<crate::gate::GateVeto> {
        self.held.as_ref().map(|held| held.veto.clone())
    }

    pub fn set_limits(&mut self, signal: Signal, limits: Limits) {
        self.thresholds.set(signal, limits);
    }

    pub fn see(
        &mut self,
        now: tokio::time::Instant,
        readings: &Readings,
        is_stopping_one: bool,
    ) -> Option<crate::gate::GateVeto> {
        let worst = readings
            .iter()
            .map(|(&signal, &value)| {
                (self.thresholds.get(signal).level(signal, value), signal, value)
            })
            .max_by_key(|&(level, signal, _)| (level, std::cmp::Reverse(signal)));
        let Some((level, signal, value)) = worst else {
            self.held = None;
            self.shed_checks = 0;
            return None;
        };
        let limits = self.thresholds.get(signal);
        match (level, &mut self.held) {
            (Level::Hold | Level::Shed, Some(held)) if held.signal == signal => {
                held.clear_since = None;
            },
            (Level::Hold | Level::Shed, held) => {
                let reason = signal.describe(value, limits.hold());
                *held = Some(Held {
                    veto: crate::gate::GateVeto { kind: signal.kind(), reason },
                    signal,
                    clear_since: None,
                });
            },
            (Level::Near, Some(held)) => held.clear_since = None,
            (Level::Clear, Some(held)) => {
                let since = *held.clear_since.get_or_insert(now);
                if now.saturating_duration_since(since) >= RESUME_AFTER {
                    self.held = None;
                }
            },
            (Level::Clear | Level::Near, None) => {},
        }
        if level != Level::Shed {
            self.shed_checks = 0;
            return None;
        }
        self.shed_checks = self.shed_checks.saturating_add(1);
        let settled =
            self.last_shed.is_none_or(|at| now.saturating_duration_since(at) >= SETTLE_AFTER_SHED);
        if self.shed_checks < SHED_AFTER_CHECKS || !settled || is_stopping_one {
            return None;
        }
        assert!(self.held.is_some(), "a worker that gives a job back takes no new one");
        self.shed_checks = 0;
        self.last_shed = Some(now);
        let reason = signal.describe(value, limits.shed());
        Some(crate::gate::GateVeto { kind: signal.kind(), reason })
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
