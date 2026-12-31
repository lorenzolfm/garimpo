use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::PgArrayExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const PAIRING_TOKEN_TTL_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const PAIRING_TOKEN_TTL_MAX: std::time::Duration = std::time::Duration::from_hours(24);
pub const WORKER_OFFLINE_AFTER_DEFAULT: std::time::Duration = std::time::Duration::from_secs(35);
pub const WORKER_HEADROOM_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(30);
pub const WORKER_HEADROOM_CORES_MILLICORES_MAX: i32 = 256_000;
pub const WORKER_HEADROOM_MEMORY_MIB_MAX: i32 = 16_777_216;
pub const WORKER_BUDGET_CORES_MILLICORES_MIN: i32 = 1_000;
pub const WORKER_BUDGET_CORES_MILLICORES_MAX: i32 = WORKER_HEADROOM_CORES_MILLICORES_MAX;
pub const WORKER_BUDGET_MEMORY_MIB_MIN: i32 = 256;
pub const WORKER_BUDGET_MEMORY_MIB_MAX: i32 = WORKER_HEADROOM_MEMORY_MIB_MAX;
pub const WORKER_BUDGET_MAX_JOBS_DEFAULT: i16 = 8;
pub const WORKER_BUDGET_MAX_JOBS_MAX: i16 = 32;
pub const WORKER_BUDGET_MEMORY_FLOOR_MIB_MIN: i32 = 256;
pub const WORKER_BUDGET_MEMORY_FLOOR_MIB_DEFAULT: i32 = 2_048;
pub const WORKER_BUDGET_MEMORY_FLOOR_MIB_MAX: i32 = WORKER_HEADROOM_MEMORY_MIB_MAX;
pub const WORKER_BUDGET_RESERVATION_AFTER_SKIPS: i16 = 4;
pub const NIX_DAEMON_MEMORY_LIMIT_MIB_MIN: i32 = 512;
pub const NIX_DAEMON_MEMORY_LIMIT_MIB_MAX: i32 = WORKER_HEADROOM_MEMORY_MIB_MAX;
pub const DISK_CLEAR_HEADROOM_MIB: i64 = 5 * 1024;
pub const WORKER_DISK_GATE_ALERT_AFTER_DEFAULT: std::time::Duration =
    std::time::Duration::from_mins(15);

const _: () = assert!(!WORKER_HEADROOM_MAX_AGE.is_zero());
const _: () = assert!(WORKER_HEADROOM_MAX_AGE.as_secs() <= WORKER_OFFLINE_AFTER_DEFAULT.as_secs());
const _: () = assert!(WORKER_HEADROOM_CORES_MILLICORES_MAX > 0);
const _: () = assert!(WORKER_HEADROOM_MEMORY_MIB_MAX > 0);
const _: () = assert!(WORKER_BUDGET_CORES_MILLICORES_MIN > 0);
const _: () = assert!(WORKER_BUDGET_CORES_MILLICORES_MIN <= WORKER_BUDGET_CORES_MILLICORES_MAX);
const _: () = assert!(WORKER_BUDGET_MEMORY_MIB_MIN > 0);
const _: () = assert!(WORKER_BUDGET_MEMORY_MIB_MIN <= WORKER_BUDGET_MEMORY_MIB_MAX);
const _: () = assert!(WORKER_BUDGET_MAX_JOBS_DEFAULT > 0);
const _: () = assert!(WORKER_BUDGET_MAX_JOBS_DEFAULT <= WORKER_BUDGET_MAX_JOBS_MAX);
const _: () = assert!(WORKER_BUDGET_MEMORY_FLOOR_MIB_MIN > 0);
const _: () = assert!(WORKER_BUDGET_MEMORY_FLOOR_MIB_MIN <= WORKER_BUDGET_MEMORY_FLOOR_MIB_DEFAULT);
const _: () = assert!(WORKER_BUDGET_MEMORY_FLOOR_MIB_DEFAULT <= WORKER_BUDGET_MEMORY_FLOOR_MIB_MAX);
const _: () = assert!(WORKER_BUDGET_RESERVATION_AFTER_SKIPS > 0);
const _: () = assert!(NIX_DAEMON_MEMORY_LIMIT_MIB_MIN / 2 >= WORKER_BUDGET_MEMORY_MIB_MIN);
const _: () = assert!(NIX_DAEMON_MEMORY_LIMIT_MIB_MIN < NIX_DAEMON_MEMORY_LIMIT_MIB_MAX);
const _: () = assert!(DISK_CLEAR_HEADROOM_MIB > 0);
const _: () = assert!(!WORKER_DISK_GATE_ALERT_AFTER_DEFAULT.is_zero());

#[must_use]
pub fn worker_default_slot_share(budget: u32, fixed_slots: u16) -> u32 {
    assert!(budget > 0, "worker budget dimension must be positive");
    assert!(fixed_slots > 0, "worker fixed_slots must be positive");
    let slots = u32::from(fixed_slots);
    let floor = budget / slots;
    let share = if floor > 0 && u64::from(floor) * u64::from(slots + 1) > u64::from(budget) {
        floor
    } else {
        budget.div_ceil(slots).max(1)
    };
    assert!(share > 0, "default slot share must be positive");
    assert!(
        u64::from(share) * u64::from(slots + 1) > u64::from(budget),
        "more than fixed_slots unknown jobs must never fit in budget"
    );
    share
}

fn budget_cores(raw: u32) -> Option<crate::types::PositiveInteger> {
    i32::try_from(raw)
        .ok()
        .filter(|v| {
            (WORKER_BUDGET_CORES_MILLICORES_MIN..=WORKER_BUDGET_CORES_MILLICORES_MAX).contains(v)
        })
        .and_then(|v| crate::types::PositiveInteger::try_from(v).ok())
}

fn budget_memory(raw: u32) -> Option<crate::types::PositiveInteger> {
    i32::try_from(raw)
        .ok()
        .filter(|v| (WORKER_BUDGET_MEMORY_MIB_MIN..=WORKER_BUDGET_MEMORY_MIB_MAX).contains(v))
        .and_then(|v| crate::types::PositiveInteger::try_from(v).ok())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerBudgetLimit {
    cores_millicores: crate::types::PositiveInteger,
    memory_mib: crate::types::PositiveInteger,
}

impl WorkerBudgetLimit {
    pub fn try_from_raw(
        cores_millicores: u32,
        memory_mib: u32,
    ) -> Result<Self, crate::types::ci::InvalidValue> {
        let cores_millicores = budget_cores(cores_millicores).ok_or_else(|| {
            crate::types::ci::InvalidValue::new(
                "budget limit cores_millicores must be in 1000..=256000",
            )
        })?;
        let memory_mib = budget_memory(memory_mib).ok_or_else(|| {
            crate::types::ci::InvalidValue::new("budget limit memory_mib must be in 256..=16777216")
        })?;
        Ok(Self { cores_millicores, memory_mib })
    }

    pub fn from_columns(
        worker_id: crate::types::WorkerId,
        cores_millicores: Option<crate::types::PositiveInteger>,
        memory_mib: Option<crate::types::PositiveInteger>,
    ) -> Result<Option<Self>, crate::Error> {
        let corrupt = |detail: &str| {
            crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("worker {} has an invalid budget limit: {detail}", *worker_id).into(),
            ))
        };
        let raw = |value: crate::types::PositiveInteger| {
            u32::try_from(*value).unwrap_or_else(|_| unreachable!("PositiveInteger is positive"))
        };
        match (cores_millicores, memory_mib) {
            (None, None) => Ok(None),
            (Some(cores), Some(memory)) => Self::try_from_raw(raw(cores), raw(memory))
                .map(Some)
                .map_err(|error| corrupt(&error.to_string())),
            _ => Err(corrupt("cores and memory must both be present or both be NULL")),
        }
    }

    #[must_use]
    pub fn holds(self, budget: WorkerBudget) -> bool {
        *budget.cores_millicores <= *self.cores_millicores && *budget.memory_mib <= *self.memory_mib
    }

    #[must_use]
    pub fn cores_millicores_u32(self) -> u32 {
        u32::try_from(*self.cores_millicores)
            .unwrap_or_else(|_| unreachable!("PositiveInteger is positive"))
    }

    #[must_use]
    pub fn memory_mib_u32(self) -> u32 {
        u32::try_from(*self.memory_mib)
            .unwrap_or_else(|_| unreachable!("PositiveInteger is positive"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NixDaemonMemory {
    limit_mib: std::num::NonZeroU32,
    room_mib: std::num::NonZeroU32,
}

impl NixDaemonMemory {
    pub fn from_columns(
        worker_id: crate::types::WorkerId,
        limit_mib: Option<crate::types::PositiveInteger>,
        room_mib: Option<crate::types::PositiveInteger>,
    ) -> Result<Option<Self>, crate::Error> {
        let raw = |value: crate::types::PositiveInteger| {
            u32::try_from(*value)
                .ok()
                .and_then(std::num::NonZeroU32::new)
                .unwrap_or_else(|| unreachable!("PositiveInteger is positive"))
        };
        match (limit_mib, room_mib) {
            (None, None) => Ok(None),
            (Some(limit), Some(room))
                if (NIX_DAEMON_MEMORY_LIMIT_MIB_MIN..=NIX_DAEMON_MEMORY_LIMIT_MIB_MAX)
                    .contains(&*limit)
                    && *room >= WORKER_BUDGET_MEMORY_MIB_MIN
                    && *room < *limit =>
            {
                Ok(Some(Self { limit_mib: raw(limit), room_mib: raw(room) }))
            },
            (limit, room) => Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                format!(
                    "worker {} has a Nix daemon memory limit of {limit:?} with a room of {room:?}",
                    *worker_id,
                )
                .into(),
            ))),
        }
    }

    #[must_use]
    pub const fn limit_mib(self) -> u32 {
        self.limit_mib.get()
    }

    #[must_use]
    pub const fn room_mib(self) -> u32 {
        self.room_mib.get()
    }

    #[must_use]
    pub fn default_slot_memory_mib(self, fixed_slots: crate::types::ci::MaxConcurrency) -> u32 {
        let slots = u16::try_from(fixed_slots.get())
            .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"));
        worker_default_slot_share(self.room_mib(), slots)
            .min(crate::queries::job_resources::DEFAULT_EXPECTED_MEMORY_MIB)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NixDaemonMemoryLimit(crate::types::PositiveInteger);

impl NixDaemonMemoryLimit {
    pub fn try_from_mib(raw: u32) -> Result<Self, crate::types::ci::InvalidValue> {
        i32::try_from(raw)
            .ok()
            .filter(|limit| {
                (NIX_DAEMON_MEMORY_LIMIT_MIB_MIN..=NIX_DAEMON_MEMORY_LIMIT_MIB_MAX).contains(limit)
            })
            .and_then(|limit| crate::types::PositiveInteger::try_from(limit).ok())
            .map(Self)
            .ok_or_else(|| {
                crate::types::ci::InvalidValue::new(
                    "Nix daemon memory limit_mib must be in 512..=16777216",
                )
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NixDaemonMemoryReport {
    Unlimited,
    Unreadable,
    Limited(NixDaemonMemoryLimit),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerBudget {
    cores_millicores: crate::types::PositiveInteger,
    memory_mib: crate::types::PositiveInteger,
    max_jobs: crate::types::PositiveSmallint,
    memory_floor_mib: crate::types::PositiveInteger,
}

impl WorkerBudget {
    pub fn try_from_raw(
        cores_millicores: u32,
        memory_mib: u32,
        max_jobs: Option<u16>,
        memory_floor_mib: Option<u32>,
    ) -> Result<Self, crate::types::ci::InvalidValue> {
        let cores = budget_cores(cores_millicores).ok_or_else(|| {
            crate::types::ci::InvalidValue::new("budget cores_millicores must be in 1000..=256000")
        })?;
        let memory = budget_memory(memory_mib).ok_or_else(|| {
            crate::types::ci::InvalidValue::new("budget memory_mib must be in 256..=16777216")
        })?;
        let max_jobs_raw = max_jobs
            .map_or(Some(WORKER_BUDGET_MAX_JOBS_DEFAULT), |v| i16::try_from(v).ok())
            .filter(|&v| (1..=WORKER_BUDGET_MAX_JOBS_MAX).contains(&v))
            .and_then(|v| crate::types::PositiveSmallint::try_from(v).ok())
            .ok_or_else(|| {
                crate::types::ci::InvalidValue::new("budget max_jobs must be in 1..=32")
            })?;
        let floor_raw = memory_floor_mib
            .map_or(Some(WORKER_BUDGET_MEMORY_FLOOR_MIB_DEFAULT), |v| i32::try_from(v).ok())
            .filter(|&v| {
                (WORKER_BUDGET_MEMORY_FLOOR_MIB_MIN..=WORKER_BUDGET_MEMORY_FLOOR_MIB_MAX)
                    .contains(&v)
            })
            .and_then(|v| crate::types::PositiveInteger::try_from(v).ok())
            .ok_or_else(|| {
                crate::types::ci::InvalidValue::new(
                    "budget memory_floor_mib must be in 256..=16777216",
                )
            })?;
        Ok(Self {
            cores_millicores: cores,
            memory_mib: memory,
            max_jobs: max_jobs_raw,
            memory_floor_mib: floor_raw,
        })
    }

    pub fn from_columns(
        worker_id: crate::types::WorkerId,
        cores_millicores: Option<crate::types::PositiveInteger>,
        memory_mib: Option<crate::types::PositiveInteger>,
        max_jobs: Option<crate::types::PositiveSmallint>,
        memory_floor_mib: Option<crate::types::PositiveInteger>,
    ) -> Result<Option<Self>, crate::Error> {
        let corrupt = |detail: &str| {
            crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("worker {} has invalid budget columns: {detail}", *worker_id).into(),
            ))
        };
        match (cores_millicores, memory_mib, max_jobs, memory_floor_mib) {
            (None, None, None, None) => Ok(None),
            (Some(cores), Some(mem), Some(jobs), Some(floor)) => {
                if !(WORKER_BUDGET_CORES_MILLICORES_MIN..=WORKER_BUDGET_CORES_MILLICORES_MAX)
                    .contains(&*cores)
                {
                    return Err(corrupt("budget_cores_millicores out of range"));
                }
                if !(WORKER_BUDGET_MEMORY_MIB_MIN..=WORKER_BUDGET_MEMORY_MIB_MAX).contains(&*mem) {
                    return Err(corrupt("budget_memory_mib out of range"));
                }
                if *jobs > WORKER_BUDGET_MAX_JOBS_MAX {
                    return Err(corrupt("budget_max_jobs out of range"));
                }
                if !(WORKER_BUDGET_MEMORY_FLOOR_MIB_MIN..=WORKER_BUDGET_MEMORY_FLOOR_MIB_MAX)
                    .contains(&*floor)
                {
                    return Err(corrupt("budget_memory_floor_mib out of range"));
                }
                Ok(Some(Self {
                    cores_millicores: cores,
                    memory_mib: mem,
                    max_jobs: jobs,
                    memory_floor_mib: floor,
                }))
            },
            _ => Err(corrupt("budget fields must all be present or all NULL")),
        }
    }

    #[must_use]
    pub fn within_nix_daemon(self, daemon: Option<NixDaemonMemory>) -> Self {
        let Some(daemon) = daemon else {
            return self;
        };
        let above_floor = daemon.limit_mib().saturating_sub(self.memory_floor_mib_u32());
        let memory_mib = i32::try_from(daemon.room_mib().min(above_floor))
            .unwrap_or_else(|_| unreachable!("a daemon's room is below its limit, which fits i32"))
            .max(WORKER_BUDGET_MEMORY_MIB_MIN)
            .min(*self.memory_mib);
        let memory_mib = crate::types::PositiveInteger::try_from(memory_mib)
            .unwrap_or_else(|_| unreachable!("a budget's memory is at least the minimum"));
        let within = Self { memory_mib, ..self };
        assert!(within.memory_mib_u32() <= daemon.room_mib());
        assert!(within.memory_mib_u32() <= self.memory_mib_u32());
        within
    }

    #[must_use]
    pub const fn cores_millicores(self) -> crate::types::PositiveInteger {
        self.cores_millicores
    }

    #[must_use]
    pub const fn memory_mib(self) -> crate::types::PositiveInteger {
        self.memory_mib
    }

    #[must_use]
    pub const fn max_jobs(self) -> crate::types::PositiveSmallint {
        self.max_jobs
    }

    #[must_use]
    pub const fn memory_floor_mib(self) -> crate::types::PositiveInteger {
        self.memory_floor_mib
    }

    #[must_use]
    pub fn cores_millicores_u32(self) -> u32 {
        u32::try_from(*self.cores_millicores)
            .unwrap_or_else(|_| unreachable!("PositiveInteger is positive"))
    }

    #[must_use]
    pub fn memory_mib_u32(self) -> u32 {
        u32::try_from(*self.memory_mib)
            .unwrap_or_else(|_| unreachable!("PositiveInteger is positive"))
    }

    #[must_use]
    pub fn max_jobs_u16(self) -> u16 {
        u16::try_from(*self.max_jobs)
            .unwrap_or_else(|_| unreachable!("PositiveSmallint is positive"))
    }

    #[must_use]
    pub fn memory_floor_mib_u32(self) -> u32 {
        u32::try_from(*self.memory_floor_mib)
            .unwrap_or_else(|_| unreachable!("PositiveInteger is positive"))
    }

    #[must_use]
    pub fn default_slot_memory_mib(self, fixed_slots: crate::types::ci::MaxConcurrency) -> u32 {
        let slots = u16::try_from(fixed_slots.get())
            .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"));
        worker_default_slot_share(self.memory_mib_u32(), slots)
    }

    #[must_use]
    pub fn default_slot_cores_millicores(
        self,
        fixed_slots: crate::types::ci::MaxConcurrency,
    ) -> u32 {
        let slots = u16::try_from(fixed_slots.get())
            .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"));
        worker_default_slot_share(self.cores_millicores_u32(), slots)
    }

    #[must_use]
    pub fn assigned_build_cores(self, expected_cores_millicores: u32) -> std::num::NonZeroU32 {
        assert!(expected_cores_millicores > 0, "expected cores must be positive");
        let budget_whole_cores = (self.cores_millicores_u32() / 1_000).max(1);
        let assigned = expected_cores_millicores.div_ceil(1_000).clamp(1, budget_whole_cores);
        assert!(assigned >= 1);
        assert!(assigned <= budget_whole_cores);
        std::num::NonZeroU32::new(assigned)
            .unwrap_or_else(|| unreachable!("clamped assigned cores is >= 1"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerBudgetReservation {
    pub job_id: crate::types::JobId,
    pub skips: crate::types::PositiveSmallint,
}

impl WorkerBudgetReservation {
    pub fn from_columns(
        worker_id: crate::types::WorkerId,
        job_id: Option<crate::types::JobId>,
        skips: Option<crate::types::PositiveSmallint>,
    ) -> Result<Option<Self>, crate::Error> {
        let corrupt = |detail: &str| {
            crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("worker {} has invalid budget reservation: {detail}", *worker_id).into(),
            ))
        };
        match (job_id, skips) {
            (None, None) => Ok(None),
            (Some(job_id), Some(skips)) => {
                if *skips > WORKER_BUDGET_RESERVATION_AFTER_SKIPS {
                    return Err(corrupt("budget_reserved_skips exceeds maximum"));
                }
                Ok(Some(Self { job_id, skips }))
            },
            _ => Err(corrupt("budget_reserved_job_id and budget_reserved_skips must be paired")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnerBudget {
    pub applies: crate::types::WorkerOwnerBudget,
    pub budget: WorkerBudget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerBudgetReport {
    Unsupported,
    Supported { limit: Option<WorkerBudgetLimit> },
    SetByOwner(OwnerBudget),
}

impl WorkerBudgetReport {
    const fn owner(self) -> Option<OwnerBudget> {
        match self {
            Self::SetByOwner(owner) => Some(owner),
            Self::Unsupported | Self::Supported { .. } => None,
        }
    }

    const fn limit(self) -> Option<WorkerBudgetLimit> {
        match self {
            Self::Supported { limit } => limit,
            Self::Unsupported | Self::SetByOwner(_) => None,
        }
    }

    const fn is_supported(self) -> bool {
        !matches!(self, Self::Unsupported)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerScheduling {
    FixedSlots { saved_budget: Option<WorkerBudget> },
    Budget { budget: WorkerBudget, reservation: Option<WorkerBudgetReservation> },
}

impl WorkerScheduling {
    #[must_use]
    pub const fn is_budget_enabled(self) -> bool {
        matches!(self, Self::Budget { .. })
    }

    #[must_use]
    pub const fn budget(self) -> Option<WorkerBudget> {
        match self {
            Self::FixedSlots { saved_budget } => saved_budget,
            Self::Budget { budget, .. } => Some(budget),
        }
    }

    #[must_use]
    pub const fn reservation(self) -> Option<WorkerBudgetReservation> {
        match self {
            Self::FixedSlots { .. } => None,
            Self::Budget { reservation, .. } => reservation,
        }
    }

    #[must_use]
    pub fn effective_build_concurrency(
        self,
        max_concurrency: crate::types::ci::MaxConcurrency,
        supports_budget_leasing: bool,
        has_fresh_budget_headroom: bool,
    ) -> u16 {
        let fixed = u16::try_from(max_concurrency.get())
            .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"));
        match self {
            Self::Budget { budget, .. } if supports_budget_leasing && has_fresh_budget_headroom => {
                budget.max_jobs_u16()
            },
            Self::FixedSlots { .. } | Self::Budget { .. } => fixed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerHeadroom {
    cores_free_millicores: Option<crate::types::NonNegativeInteger>,
    memory_available_mib: Option<crate::types::NonNegativeInteger>,
    root_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    nix_store_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    owner_active: Option<bool>,
}

impl WorkerHeadroom {
    #[must_use]
    pub const fn cores_free_millicores(self) -> Option<crate::types::NonNegativeInteger> {
        self.cores_free_millicores
    }

    #[must_use]
    pub const fn memory_available_mib(self) -> Option<crate::types::NonNegativeInteger> {
        self.memory_available_mib
    }

    #[must_use]
    pub const fn root_disk_free_mib(self) -> Option<crate::types::NonNegativeBigint> {
        self.root_disk_free_mib
    }

    #[must_use]
    pub const fn nix_store_disk_free_mib(self) -> Option<crate::types::NonNegativeBigint> {
        self.nix_store_disk_free_mib
    }

    #[must_use]
    pub const fn owner_active(self) -> Option<bool> {
        self.owner_active
    }

    pub fn try_from_raw(
        cores_free_millicores: Option<u32>,
        memory_available_mib: Option<u32>,
        root_disk_free_mib: Option<u64>,
        nix_store_disk_free_mib: Option<u64>,
        owner_active: Option<bool>,
    ) -> Result<Option<Self>, crate::types::ci::InvalidValue> {
        let cores_free_millicores = cores_free_millicores
            .map(|raw| {
                let value = i32::try_from(raw)
                    .ok()
                    .filter(|&v| v <= WORKER_HEADROOM_CORES_MILLICORES_MAX)
                    .ok_or_else(|| {
                        crate::types::ci::InvalidValue::new(
                            "cores_free_millicores must be in 0..=256000",
                        )
                    })?;
                crate::types::NonNegativeInteger::try_from(value).map_err(|_| {
                    crate::types::ci::InvalidValue::new("cores_free_millicores invalid")
                })
            })
            .transpose()?;
        let memory_available_mib = memory_available_mib
            .map(|raw| {
                let value = i32::try_from(raw)
                    .ok()
                    .filter(|&v| v <= WORKER_HEADROOM_MEMORY_MIB_MAX)
                    .ok_or_else(|| {
                        crate::types::ci::InvalidValue::new(
                            "memory_available_mib must be in 0..=16777216",
                        )
                    })?;
                crate::types::NonNegativeInteger::try_from(value).map_err(|_| {
                    crate::types::ci::InvalidValue::new("memory_available_mib invalid")
                })
            })
            .transpose()?;
        let root_disk_free_mib = root_disk_free_mib
            .map(|raw| {
                let value = i64::try_from(raw).map_err(|_| {
                    crate::types::ci::InvalidValue::new("root_disk_free_mib out of range")
                })?;
                crate::types::NonNegativeBigint::try_from(value)
                    .map_err(|_| crate::types::ci::InvalidValue::new("root_disk_free_mib invalid"))
            })
            .transpose()?;
        let nix_store_disk_free_mib = nix_store_disk_free_mib
            .map(|raw| {
                let value = i64::try_from(raw).map_err(|_| {
                    crate::types::ci::InvalidValue::new("nix_store_disk_free_mib out of range")
                })?;
                crate::types::NonNegativeBigint::try_from(value).map_err(|_| {
                    crate::types::ci::InvalidValue::new("nix_store_disk_free_mib invalid")
                })
            })
            .transpose()?;
        if cores_free_millicores.is_none()
            && memory_available_mib.is_none()
            && root_disk_free_mib.is_none()
            && nix_store_disk_free_mib.is_none()
            && owner_active.is_none()
        {
            return Ok(None);
        }
        Ok(Some(Self {
            cores_free_millicores,
            memory_available_mib,
            root_disk_free_mib,
            nix_store_disk_free_mib,
            owner_active,
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredWorkerHeadroom {
    pub headroom: WorkerHeadroom,
    pub reported_at: time::OffsetDateTime,
}

impl StoredWorkerHeadroom {
    pub fn from_columns(
        worker_id: crate::types::WorkerId,
        cores_free_millicores: Option<crate::types::NonNegativeInteger>,
        memory_available_mib: Option<crate::types::NonNegativeInteger>,
        root_disk_free_mib: Option<crate::types::NonNegativeBigint>,
        nix_store_disk_free_mib: Option<crate::types::NonNegativeBigint>,
        owner_active: Option<bool>,
        reported_at: Option<time::OffsetDateTime>,
    ) -> Result<Option<Self>, crate::Error> {
        let any_field = cores_free_millicores.is_some()
            || memory_available_mib.is_some()
            || root_disk_free_mib.is_some()
            || nix_store_disk_free_mib.is_some()
            || owner_active.is_some();
        if cores_free_millicores.is_some_and(|v| *v > WORKER_HEADROOM_CORES_MILLICORES_MAX)
            || memory_available_mib.is_some_and(|v| *v > WORKER_HEADROOM_MEMORY_MIB_MAX)
        {
            return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("worker {} has out-of-range headroom columns", *worker_id).into(),
            )));
        }
        match (reported_at, any_field) {
            (None, false) => Ok(None),
            (Some(reported_at), true) => Ok(Some(Self {
                headroom: WorkerHeadroom {
                    cores_free_millicores,
                    memory_available_mib,
                    root_disk_free_mib,
                    nix_store_disk_free_mib,
                    owner_active,
                },
                reported_at,
            })),
            _ => Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("worker {} has inconsistent headroom columns", *worker_id).into(),
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveWorkerHeadroom {
    Unknown,
    Stale { reported_at: time::OffsetDateTime, age_seconds: u64 },
    Fresh { headroom: WorkerHeadroom, reported_at: time::OffsetDateTime, age_seconds: u64 },
}

impl LiveWorkerHeadroom {
    #[must_use]
    pub fn resolve(
        status: crate::types::WorkerStatus,
        stored: Option<StoredWorkerHeadroom>,
        now: time::OffsetDateTime,
    ) -> Self {
        let Some(stored) = stored else {
            return Self::Unknown;
        };
        let delta = (now - stored.reported_at).max(time::Duration::ZERO);
        let age_seconds = u64::try_from(delta.whole_seconds()).unwrap_or(u64::MAX);
        let max_age = time::Duration::try_from(WORKER_HEADROOM_MAX_AGE)
            .unwrap_or_else(|_| unreachable!("WORKER_HEADROOM_MAX_AGE fits in time::Duration"));
        if matches!(
            status,
            crate::types::WorkerStatus::Offline | crate::types::WorkerStatus::Revoked
        ) || delta > max_age
        {
            Self::Stale { reported_at: stored.reported_at, age_seconds }
        } else {
            Self::Fresh { headroom: stored.headroom, reported_at: stored.reported_at, age_seconds }
        }
    }

    #[must_use]
    pub const fn fresh(self) -> Option<WorkerHeadroom> {
        match self {
            Self::Fresh { headroom, .. } => Some(headroom),
            Self::Unknown | Self::Stale { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerGateReport {
    pub kind: crate::types::WorkerGateKind,
    pub reason: crate::types::ci::GateReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerGateState {
    pub kind: crate::types::WorkerGateKind,
    pub reason: crate::types::ci::GateReason,
    pub since: time::OffsetDateTime,
    pub disk_alerted_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairingTokenTtl(std::time::Duration);

impl PairingTokenTtl {
    pub fn try_new(duration: std::time::Duration) -> Result<Self, crate::types::ci::InvalidValue> {
        if duration < PAIRING_TOKEN_TTL_MIN || duration > PAIRING_TOKEN_TTL_MAX {
            return Err(crate::types::ci::InvalidValue::new(
                "pairing token TTL must be in 1s..=24h",
            ));
        }
        if duration.subsec_nanos() % 1_000 != 0 {
            return Err(crate::types::ci::InvalidValue::new(
                "pairing token TTL must have microsecond precision",
            ));
        }
        Ok(Self(duration))
    }

    #[must_use]
    pub const fn get(self) -> std::time::Duration {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerHardware {
    pub cpu_cores: crate::types::PositiveInteger,
    pub memory_mib: crate::types::PositiveInteger,
    pub disk_free_mib: crate::types::NonNegativeBigint,
}

impl WorkerHardware {
    #[must_use]
    pub fn cores_millicores(self) -> u32 {
        u32::try_from(*self.cpu_cores)
            .unwrap_or_else(|_| unreachable!("PositiveInteger is positive"))
            .saturating_mul(1_000)
    }

    fn budget_refusal(self, budget: WorkerBudget) -> Option<String> {
        (*budget.memory_mib > *self.memory_mib).then(|| {
            format!(
                "a budget of {} MiB is larger than the {} MiB of memory in this worker's machine",
                *budget.memory_mib, *self.memory_mib,
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerLifecycle {
    Online { paused: bool, accepting_work: bool },
    Gated { paused: bool, gate: Box<WorkerGateState> },
    Offline { paused: bool },
    Draining { paused: bool },
    Revoked { paused: bool, revoked_at: time::OffsetDateTime },
}

impl WorkerLifecycle {
    #[must_use]
    pub const fn status(&self) -> crate::types::WorkerStatus {
        match self {
            Self::Online { .. } => crate::types::WorkerStatus::Online,
            Self::Gated { .. } => crate::types::WorkerStatus::Gated,
            Self::Offline { .. } => crate::types::WorkerStatus::Offline,
            Self::Draining { .. } => crate::types::WorkerStatus::Draining,
            Self::Revoked { .. } => crate::types::WorkerStatus::Revoked,
        }
    }

    #[must_use]
    pub const fn paused(&self) -> bool {
        match self {
            Self::Online { paused, .. }
            | Self::Gated { paused, .. }
            | Self::Offline { paused }
            | Self::Draining { paused }
            | Self::Revoked { paused, .. } => *paused,
        }
    }

    #[must_use]
    pub const fn accepting_work(&self) -> bool {
        match self {
            Self::Online { accepting_work, .. } => *accepting_work,
            Self::Gated { .. }
            | Self::Offline { .. }
            | Self::Draining { .. }
            | Self::Revoked { .. } => false,
        }
    }

    #[must_use]
    pub fn gate(&self) -> Option<&WorkerGateState> {
        match self {
            Self::Gated { gate, .. } => Some(gate.as_ref()),
            Self::Online { .. }
            | Self::Offline { .. }
            | Self::Draining { .. }
            | Self::Revoked { .. } => None,
        }
    }

    #[must_use]
    pub const fn is_schedulable(&self) -> bool {
        matches!(self, Self::Online { paused: false, accepting_work: true })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedCiSlots {
    slots: std::num::NonZeroU16,
    by: crate::types::JobName,
}

impl BlockedCiSlots {
    pub fn try_new(
        slots: u16,
        by: crate::types::JobName,
    ) -> Result<Self, crate::types::ci::InvalidValue> {
        let max_blocked = u16::try_from(crate::types::ci::WORKER_MAX_CONCURRENCY_MAX)
            .unwrap_or_else(|_| unreachable!("WORKER_MAX_CONCURRENCY_MAX fits in u16"))
            .saturating_sub(1);
        let Some(nonzero) = std::num::NonZeroU16::new(slots) else {
            return Err(crate::types::ci::InvalidValue::new(
                "blocked_ci_slots must be in 1..=255 when held",
            ));
        };
        if nonzero.get() > max_blocked {
            return Err(crate::types::ci::InvalidValue::new(
                "blocked_ci_slots must be in 1..=255 when held",
            ));
        }
        Ok(Self { slots: nonzero, by })
    }

    #[must_use]
    pub const fn slots(&self) -> std::num::NonZeroU16 {
        self.slots
    }

    #[must_use]
    pub const fn by(&self) -> &crate::types::JobName {
        &self.by
    }

    #[must_use]
    pub fn clamp_for_concurrency(
        &self,
        max_concurrency: crate::types::ci::MaxConcurrency,
    ) -> Option<Self> {
        let max_blocked = u16::try_from(max_concurrency.get())
            .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"))
            .saturating_sub(1);
        let bounded = self.slots.get().min(max_blocked);
        std::num::NonZeroU16::new(bounded).map(|slots| Self { slots, by: self.by.clone() })
    }
}

fn blocked_ci_slots_columns(
    blocked: Option<&BlockedCiSlots>,
) -> (Option<crate::types::PositiveSmallint>, Option<&crate::types::JobName>) {
    blocked.map_or((None, None), |hold| {
        let count = i16::try_from(hold.slots.get())
            .ok()
            .and_then(|value| crate::types::PositiveSmallint::try_from(value).ok())
            .unwrap_or_else(|| unreachable!("BlockedCiSlots fits in PositiveSmallint"));
        (Some(count), Some(&hold.by))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    pub id: crate::types::WorkerId,
    pub name: crate::types::WorkerName,
    pub lifecycle: WorkerLifecycle,
    pub target: crate::types::ci::WorkerTarget,
    pub hardware: Box<WorkerHardware>,
    pub headroom: Option<Box<StoredWorkerHeadroom>>,
    pub capabilities: crate::types::ci::WorkerCapabilities,
    pub labels: crate::types::ci::Labels,
    pub max_concurrency: crate::types::ci::MaxConcurrency,
    pub blocked_ci_slots: Option<Box<BlockedCiSlots>>,
    pub scheduling: Box<WorkerScheduling>,
    pub supports_budget_leasing: bool,
    pub owner_budget: Option<crate::types::WorkerOwnerBudget>,
    pub budget_limit: Option<WorkerBudgetLimit>,
    pub nix_daemon_memory: Option<NixDaemonMemory>,
    pub fallback: bool,
    pub code_rule: Box<crate::types::ci::CodeRule>,
    pub created_at: time::OffsetDateTime,
    pub last_heartbeat_at: time::OffsetDateTime,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Diesel projection of workers table capability and control columns"
)]
#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct WorkerRow {
    id: crate::types::WorkerId,
    name: crate::types::WorkerName,
    status: crate::types::WorkerStatus,
    os: crate::types::WorkerOs,
    arch: crate::types::WorkerArch,
    cpu_cores: crate::types::PositiveInteger,
    memory_mib: crate::types::PositiveInteger,
    disk_free_mib: crate::types::NonNegativeBigint,
    cap_nix: bool,
    cap_nix_eval_jobs: bool,
    cap_podman: bool,
    cap_docker: bool,
    cap_fuzz: Option<bool>,
    batch_max_cpu_millicores: Option<crate::types::PositiveInteger>,
    batch_max_memory_mib: Option<crate::types::PositiveInteger>,
    labels: crate::types::ci::Labels,
    max_concurrency: crate::types::ci::MaxConcurrency,
    blocked_ci_slots: Option<crate::types::PositiveSmallint>,
    blocked_ci_slots_by: Option<crate::types::JobName>,
    paused: bool,
    accepting_work: bool,
    fallback: Option<crate::types::Tautology>,
    created_at: time::OffsetDateTime,
    last_heartbeat_at: time::OffsetDateTime,
    revoked_at: Option<time::OffsetDateTime>,
    gate_kind: Option<crate::types::WorkerGateKind>,
    gate_reason: Option<crate::types::ci::GateReason>,
    gated_since: Option<time::OffsetDateTime>,
    disk_gate_alerted_at: Option<time::OffsetDateTime>,
    headroom_cores_free_millicores: Option<crate::types::NonNegativeInteger>,
    headroom_memory_available_mib: Option<crate::types::NonNegativeInteger>,
    headroom_root_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    headroom_nix_store_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    headroom_owner_active: Option<bool>,
    headroom_reported_at: Option<time::OffsetDateTime>,
    budget_leasing_enabled: Option<crate::types::Tautology>,
    supports_budget_leasing: Option<crate::types::Tautology>,
    budget_cores_millicores: Option<crate::types::PositiveInteger>,
    budget_memory_mib: Option<crate::types::PositiveInteger>,
    budget_max_jobs: Option<crate::types::PositiveSmallint>,
    budget_memory_floor_mib: Option<crate::types::PositiveInteger>,
    budget_reserved_job_id: Option<crate::types::JobId>,
    budget_reserved_skips: Option<crate::types::PositiveSmallint>,
    code_rule: crate::types::WorkerCodeRule,
    code_projects: Option<crate::types::ci::CodeProjects>,
    owner_budget: Option<crate::types::WorkerOwnerBudget>,
    budget_limit_cores_millicores: Option<crate::types::PositiveInteger>,
    budget_limit_memory_mib: Option<crate::types::PositiveInteger>,
    nix_daemon_memory_limit_mib: Option<crate::types::PositiveInteger>,
    nix_daemon_memory_room_mib: Option<crate::types::PositiveInteger>,
}

impl Worker {
    fn from_row(row: WorkerRow) -> Result<Self, crate::Error> {
        let WorkerRow {
            id,
            name,
            status,
            os,
            arch,
            cpu_cores,
            memory_mib,
            disk_free_mib,
            cap_nix,
            cap_nix_eval_jobs,
            cap_podman,
            cap_docker,
            cap_fuzz,
            batch_max_cpu_millicores,
            batch_max_memory_mib,
            labels,
            max_concurrency,
            blocked_ci_slots,
            blocked_ci_slots_by,
            paused,
            accepting_work,
            fallback,
            created_at,
            last_heartbeat_at,
            revoked_at,
            gate_kind,
            gate_reason,
            gated_since,
            disk_gate_alerted_at,
            headroom_cores_free_millicores,
            headroom_memory_available_mib,
            headroom_root_disk_free_mib,
            headroom_nix_store_disk_free_mib,
            headroom_owner_active,
            headroom_reported_at,
            budget_leasing_enabled,
            supports_budget_leasing,
            budget_cores_millicores,
            budget_memory_mib,
            budget_max_jobs,
            budget_memory_floor_mib,
            budget_reserved_job_id,
            budget_reserved_skips,
            code_rule,
            code_projects,
            owner_budget,
            budget_limit_cores_millicores,
            budget_limit_memory_mib,
            nix_daemon_memory_limit_mib,
            nix_daemon_memory_room_mib,
        } = row;
        let corrupt = |message: String| {
            crate::Error::Query(diesel::result::Error::DeserializationError(message.into()))
        };
        let target = crate::types::ci::WorkerTarget::from_parts(os, arch)
            .map_err(|error| corrupt(format!("worker {}: {error}", *id)))?;
        let nix = crate::types::ci::NixCapability::from_flags(cap_nix, cap_nix_eval_jobs)
            .map_err(|error| corrupt(format!("worker {}: {error}", *id)))?;
        let batch_lane = match (batch_max_cpu_millicores, batch_max_memory_mib) {
            (None, None) => None,
            (Some(max_cpu_millicores), Some(max_memory_mib)) => {
                Some(crate::types::ci::BatchLaneCapacity { max_cpu_millicores, max_memory_mib })
            },
            (cpu, mem) => {
                return Err(corrupt(format!(
                    "worker {} has unpaired batch_lane cpu={cpu:?} memory={mem:?}",
                    *id,
                )));
            },
        };
        let batch =
            crate::types::ci::BatchCapability::from_parts(cap_fuzz.unwrap_or(false), batch_lane)
                .map_err(|error| corrupt(format!("worker {}: {error}", *id)))?;
        let capabilities = crate::types::ci::WorkerCapabilities::new(nix, cap_podman, cap_docker)
            .with_batch(batch);
        let gate_clear = gate_kind.is_none()
            && gate_reason.is_none()
            && gated_since.is_none()
            && disk_gate_alerted_at.is_none();
        let lifecycle = match (status, accepting_work, revoked_at) {
            (crate::types::WorkerStatus::Online, accepting_work, None) if gate_clear => {
                WorkerLifecycle::Online { paused, accepting_work }
            },
            (crate::types::WorkerStatus::Gated, false, None) => {
                match (gate_kind, gate_reason, gated_since) {
                    (Some(kind), Some(reason), Some(since))
                        if disk_gate_alerted_at.is_none()
                            || kind == crate::types::WorkerGateKind::Disk =>
                    {
                        WorkerLifecycle::Gated {
                            paused,
                            gate: Box::new(WorkerGateState {
                                kind,
                                reason,
                                since,
                                disk_alerted_at: disk_gate_alerted_at,
                            }),
                        }
                    },
                    _ => {
                        return Err(corrupt(format!(
                            "worker {} has gated status with invalid gate columns",
                            *id,
                        )));
                    },
                }
            },
            (crate::types::WorkerStatus::Offline, false, None) if gate_clear => {
                WorkerLifecycle::Offline { paused }
            },
            (crate::types::WorkerStatus::Draining, false, None) if gate_clear => {
                WorkerLifecycle::Draining { paused }
            },
            (crate::types::WorkerStatus::Revoked, false, Some(revoked_at))
                if fallback.is_none() && gate_clear =>
            {
                WorkerLifecycle::Revoked { paused, revoked_at }
            },
            _ => {
                return Err(corrupt(format!(
                    "worker {} has inconsistent status={status:?} accepting={accepting_work} \
                     revoked_at={revoked_at:?} fallback={fallback:?}",
                    *id,
                )));
            },
        };
        let blocked_ci_slots = match (blocked_ci_slots, blocked_ci_slots_by) {
            (None, None) => None,
            (Some(count), Some(by)) => {
                let slots = u16::try_from(*count)
                    .unwrap_or_else(|_| unreachable!("PositiveSmallint is positive"));
                let hold = BlockedCiSlots::try_new(slots, by).map_err(|error| {
                    corrupt(format!("worker {} has invalid blocked_ci_slots: {error}", *id))
                })?;
                Some(hold)
            },
            (count, by) => {
                return Err(corrupt(format!(
                    "worker {} has blocked_ci_slots={count:?} without a matching holder {by:?}",
                    *id,
                )));
            },
        };
        let headroom = StoredWorkerHeadroom::from_columns(
            id,
            headroom_cores_free_millicores,
            headroom_memory_available_mib,
            headroom_root_disk_free_mib,
            headroom_nix_store_disk_free_mib,
            headroom_owner_active,
            headroom_reported_at,
        )?
        .map(Box::new);
        let stored_budget = WorkerBudget::from_columns(
            id,
            budget_cores_millicores,
            budget_memory_mib,
            budget_max_jobs,
            budget_memory_floor_mib,
        )?;
        let reservation = WorkerBudgetReservation::from_columns(
            id,
            budget_reserved_job_id,
            budget_reserved_skips,
        )?;
        let scheduling = match (budget_leasing_enabled, stored_budget, reservation) {
            (Some(_), Some(budget), reservation)
                if !labels.reserve_for_deploys()
                    && !matches!(lifecycle, WorkerLifecycle::Revoked { .. }) =>
            {
                WorkerScheduling::Budget { budget, reservation }
            },
            (None, saved_budget, None)
                if saved_budget.is_none() || !labels.reserve_for_deploys() =>
            {
                WorkerScheduling::FixedSlots { saved_budget }
            },
            _ => {
                return Err(corrupt(format!(
                    "worker {} has inconsistent budget leasing columns",
                    *id,
                )));
            },
        };
        let code_rule = crate::types::ci::CodeRule::from_columns(code_rule, code_projects)
            .map_err(|error| corrupt(format!("worker {}: {error}", *id)))?;
        if owner_budget.is_some() && scheduling.budget().is_none() {
            return Err(corrupt(format!("worker {} has an owner budget with no budget", *id)));
        }
        let budget_limit = WorkerBudgetLimit::from_columns(
            id,
            budget_limit_cores_millicores,
            budget_limit_memory_mib,
        )?;
        if let (Some(limit), WorkerScheduling::Budget { budget, .. }) = (budget_limit, scheduling)
            && !limit.holds(budget)
        {
            return Err(corrupt(format!("worker {} leases by a budget over its limit", *id)));
        }
        Ok(Self {
            id,
            name,
            lifecycle,
            target,
            hardware: Box::new(WorkerHardware { cpu_cores, memory_mib, disk_free_mib }),
            headroom,
            capabilities,
            labels,
            max_concurrency,
            blocked_ci_slots: blocked_ci_slots.map(Box::new),
            scheduling: Box::new(scheduling),
            supports_budget_leasing: supports_budget_leasing.is_some(),
            owner_budget,
            budget_limit,
            nix_daemon_memory: NixDaemonMemory::from_columns(
                id,
                nix_daemon_memory_limit_mib,
                nix_daemon_memory_room_mib,
            )?,
            fallback: fallback.is_some(),
            code_rule: Box::new(code_rule),
            created_at,
            last_heartbeat_at,
        })
    }

    fn budget_refusal(&self, budget: WorkerBudget) -> Option<String> {
        let Some(limit) = self.budget_limit else {
            return self.hardware.budget_refusal(budget);
        };
        (!limit.holds(budget)).then(|| {
            format!(
                "a budget of {}m and {} MiB is larger than the {}m and {} MiB that this worker's \
                 node can spare",
                *budget.cores_millicores,
                *budget.memory_mib,
                *limit.cores_millicores,
                *limit.memory_mib,
            )
        })
    }

    #[must_use]
    pub fn runs_oversized_jobs_alone(&self) -> bool {
        self.owner_budget != Some(crate::types::WorkerOwnerBudget::Present)
    }

    #[must_use]
    pub fn has_fresh_budget_headroom(&self, now: time::OffsetDateTime) -> bool {
        self.live_headroom(now).fresh().is_some_and(|headroom| {
            headroom.cores_free_millicores().is_some() && headroom.memory_available_mib().is_some()
        })
    }

    #[must_use]
    pub fn effective_build_concurrency(&self, now: time::OffsetDateTime) -> u16 {
        self.scheduling.effective_build_concurrency(
            self.max_concurrency,
            self.supports_budget_leasing,
            self.has_fresh_budget_headroom(now),
        )
    }

    #[must_use]
    pub fn live_headroom(&self, now: time::OffsetDateTime) -> LiveWorkerHeadroom {
        LiveWorkerHeadroom::resolve(self.lifecycle.status(), self.headroom.as_deref().copied(), now)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedPairingToken {
    pub id: crate::types::PairingTokenId,
    pub expires_at: time::OffsetDateTime,
}

pub async fn create_pairing_token(
    connection: &mut crate::WriteConnection<'_>,
    token_digest: &crate::types::ci::CiTokenDigest,
    labels: &crate::types::ci::Labels,
    code_rule: &crate::types::ci::CodeRule,
    machine_name: Option<&crate::types::WorkerName>,
    ttl: PairingTokenTtl,
) -> Result<CreatedPairingToken, crate::Error> {
    let now = connection.now();
    let expires_at = now.get() + ttl.get();
    let id: crate::types::PairingTokenId =
        diesel::insert_into(crate::schema::pairing_tokens::table)
            .values((
                crate::schema::pairing_tokens::token_sha256.eq(token_digest),
                crate::schema::pairing_tokens::labels.eq(labels),
                crate::schema::pairing_tokens::code_rule.eq(code_rule.kind()),
                crate::schema::pairing_tokens::code_projects.eq(code_rule.projects()),
                crate::schema::pairing_tokens::created_at.eq(now),
                crate::schema::pairing_tokens::expires_at.eq(expires_at),
                crate::schema::pairing_tokens::consumed_at.eq(None::<time::OffsetDateTime>),
                crate::schema::pairing_tokens::machine_name.eq(machine_name),
            ))
            .returning(crate::schema::pairing_tokens::id)
            .get_one(connection)
            .await?;
    Ok(CreatedPairingToken { id, expires_at })
}

#[derive(Debug, Clone)]
pub struct PairWorkerInput {
    pub pairing_token_digest: crate::types::ci::CiTokenDigest,
    pub worker_token_digest: crate::types::ci::CiTokenDigest,
    pub name: crate::types::WorkerName,
    pub target: crate::types::ci::WorkerTarget,
    pub hardware: WorkerHardware,
    pub capabilities: crate::types::ci::WorkerCapabilities,
    pub labels: crate::types::ci::Labels,
    pub max_concurrency: crate::types::ci::MaxConcurrency,
    pub accepting_work: bool,
    pub budget: Option<WorkerBudget>,
    pub supports_budget_leasing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum PairWorkerOutcome {
    Paired(Worker),
    InvalidToken,
    TokenExpired,
    TokenAlreadyConsumed,
    MachineMismatch,
    NameTaken,
    TooManyLabels,
    DeployBudgetUnsupported,
    BudgetRefused(String),
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::pairing_tokens)]
struct PairingTokenRow {
    id: crate::types::PairingTokenId,
    labels: crate::types::ci::Labels,
    expires_at: time::OffsetDateTime,
    consumed_at: Option<time::OffsetDateTime>,
    machine_name: Option<crate::types::WorkerName>,
    code_rule: crate::types::WorkerCodeRule,
    code_projects: Option<crate::types::ci::CodeProjects>,
}

fn map_worker_name_conflict(error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if info.constraint_name() == Some("workers_name_unique_active") => {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure,
                info,
            ))
        },
        other => other,
    }
}

pub async fn pair_worker(
    connection: &mut crate::WriteConnection<'_>,
    input: &PairWorkerInput,
) -> Result<PairWorkerOutcome, crate::Error> {
    let now = connection.now();
    let token: Option<PairingTokenRow> = crate::schema::pairing_tokens::table
        .filter(crate::schema::pairing_tokens::token_sha256.eq(&input.pairing_token_digest))
        .select(PairingTokenRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(token) = token else {
        return Ok(PairWorkerOutcome::InvalidToken);
    };
    if token.consumed_at.is_some() {
        return Ok(PairWorkerOutcome::TokenAlreadyConsumed);
    }
    if token.expires_at <= now.get() {
        return Ok(PairWorkerOutcome::TokenExpired);
    }
    if token.machine_name.as_ref().is_some_and(|expected| expected != &input.name) {
        return Ok(PairWorkerOutcome::MachineMismatch);
    }
    let Ok(merged_labels) = token.labels.merge_unique(&input.labels) else {
        return Ok(PairWorkerOutcome::TooManyLabels);
    };
    if merged_labels.reserve_for_deploys() && input.budget.is_some() {
        return Ok(PairWorkerOutcome::DeployBudgetUnsupported);
    }
    let refusal = input.budget.and_then(|budget| input.hardware.budget_refusal(budget));
    if let Some(refusal) = refusal {
        return Ok(PairWorkerOutcome::BudgetRefused(refusal));
    }

    let active_named: Option<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(&input.name))
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(crate::schema::workers::id)
        .load_at_most_one(connection)
        .await?;
    if active_named.is_some() {
        return Ok(PairWorkerOutcome::NameTaken);
    }

    let consumed = diesel::update(
        crate::schema::pairing_tokens::table
            .filter(crate::schema::pairing_tokens::id.eq(token.id))
            .filter(crate::schema::pairing_tokens::consumed_at.is_null())
            .filter(crate::schema::pairing_tokens::expires_at.gt(now)),
    )
    .set(crate::schema::pairing_tokens::consumed_at.eq(Some(now.get())))
    .execute_at_most_one(connection)
    .await?;
    if !consumed {
        return Ok(PairWorkerOutcome::TokenAlreadyConsumed);
    }

    let budget_enabled = input.budget.is_some().then_some(crate::types::Tautology);
    let supports_budget = (input.supports_budget_leasing || input.budget.is_some())
        .then_some(crate::types::Tautology);
    let (budget_cores, budget_mem, budget_max_jobs, budget_floor) =
        input.budget.map_or((None, None, None, None), |budget| {
            (
                Some(budget.cores_millicores()),
                Some(budget.memory_mib()),
                Some(budget.max_jobs()),
                Some(budget.memory_floor_mib()),
            )
        });
    let row: WorkerRow = diesel::insert_into(crate::schema::workers::table)
        .values((
            crate::schema::workers::name.eq(&input.name),
            crate::schema::workers::paired_from_token_id.eq(token.id),
            crate::schema::workers::token_sha256.eq(Some(&input.worker_token_digest)),
            crate::schema::workers::status.eq(crate::types::WorkerStatus::Online),
            crate::schema::workers::os.eq(input.target.os()),
            crate::schema::workers::arch.eq(input.target.arch()),
            crate::schema::workers::cpu_cores.eq(input.hardware.cpu_cores),
            crate::schema::workers::memory_mib.eq(input.hardware.memory_mib),
            crate::schema::workers::disk_free_mib.eq(input.hardware.disk_free_mib),
            crate::schema::workers::cap_nix.eq(input.capabilities.nix()),
            crate::schema::workers::cap_nix_eval_jobs.eq(input.capabilities.nix_eval_jobs()),
            crate::schema::workers::cap_podman.eq(input.capabilities.podman()),
            crate::schema::workers::cap_docker.eq(input.capabilities.docker()),
            crate::schema::workers::cap_fuzz.eq(Some(input.capabilities.fuzz())),
            crate::schema::workers::batch_max_cpu_millicores
                .eq(input.capabilities.batch_lane().map(|lane| lane.max_cpu_millicores)),
            crate::schema::workers::batch_max_memory_mib
                .eq(input.capabilities.batch_lane().map(|lane| lane.max_memory_mib)),
            crate::schema::workers::labels.eq(&merged_labels),
            crate::schema::workers::max_concurrency.eq(input.max_concurrency),
            crate::schema::workers::blocked_ci_slots.eq(None::<crate::types::PositiveSmallint>),
            crate::schema::workers::blocked_ci_slots_by.eq(None::<crate::types::JobName>),
            crate::schema::workers::paused.eq(false),
            crate::schema::workers::accepting_work.eq(input.accepting_work),
            crate::schema::workers::fallback.eq(None::<crate::types::Tautology>),
            crate::schema::workers::created_at.eq(now),
            crate::schema::workers::last_heartbeat_at.eq(now),
            crate::schema::workers::revoked_at.eq(None::<time::OffsetDateTime>),
            crate::schema::workers::gate_kind.eq(None::<crate::types::WorkerGateKind>),
            crate::schema::workers::gate_reason.eq(None::<crate::types::ci::GateReason>),
            crate::schema::workers::gated_since.eq(None::<time::OffsetDateTime>),
            crate::schema::workers::disk_gate_alerted_at.eq(None::<time::OffsetDateTime>),
            crate::schema::workers::budget_leasing_enabled.eq(budget_enabled),
            crate::schema::workers::supports_budget_leasing.eq(supports_budget),
            crate::schema::workers::budget_cores_millicores.eq(budget_cores),
            crate::schema::workers::budget_memory_mib.eq(budget_mem),
            crate::schema::workers::budget_max_jobs.eq(budget_max_jobs),
            crate::schema::workers::budget_memory_floor_mib.eq(budget_floor),
            crate::schema::workers::budget_reserved_job_id.eq(None::<crate::types::JobId>),
            crate::schema::workers::budget_reserved_skips
                .eq(None::<crate::types::PositiveSmallint>),
            crate::schema::workers::budget_limit_cores_millicores
                .eq(None::<crate::types::PositiveInteger>),
            crate::schema::workers::budget_limit_memory_mib
                .eq(None::<crate::types::PositiveInteger>),
            crate::schema::workers::code_rule.eq(token.code_rule),
            crate::schema::workers::code_projects.eq(token.code_projects.as_ref()),
        ))
        .returning(WorkerRow::as_select())
        .get_one(connection)
        .await
        .map_err(map_worker_name_conflict)?;
    Ok(PairWorkerOutcome::Paired(Worker::from_row(row)?))
}

pub async fn authenticate_worker(
    connection: &mut crate::ReadConnection<'_>,
    token_digest: &crate::types::ci::CiTokenDigest,
) -> Result<Option<Worker>, crate::Error> {
    let row: Option<WorkerRow> = crate::schema::workers::table
        .filter(crate::schema::workers::token_sha256.eq(Some(token_digest)))
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(WorkerRow::as_select())
        .load_at_most_one(connection)
        .await?;
    row.map(Worker::from_row).transpose()
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum HeartbeatOutcome {
    Recorded(Worker),
    NotFound,
    Revoked,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct WorkerHeartbeatRow {
    status: crate::types::WorkerStatus,
    max_concurrency: crate::types::ci::MaxConcurrency,
    gate_kind: Option<crate::types::WorkerGateKind>,
    gated_since: Option<time::OffsetDateTime>,
    disk_gate_alerted_at: Option<time::OffsetDateTime>,
    labels: crate::types::ci::Labels,
    budget_leasing_enabled: Option<crate::types::Tautology>,
    budget_cores_millicores: Option<crate::types::PositiveInteger>,
    budget_memory_mib: Option<crate::types::PositiveInteger>,
    budget_max_jobs: Option<crate::types::PositiveSmallint>,
    budget_memory_floor_mib: Option<crate::types::PositiveInteger>,
    budget_reserved_job_id: Option<crate::types::JobId>,
    budget_reserved_skips: Option<crate::types::PositiveSmallint>,
    build: Option<crate::types::WorkerBuild>,
    build_since: Option<time::OffsetDateTime>,
    nix_daemon_memory_limit_mib: Option<crate::types::PositiveInteger>,
}

#[cfg(feature = "testing")]
pub async fn heartbeat(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    hardware: WorkerHardware,
    capabilities: crate::types::ci::WorkerCapabilities,
    accepting_work: bool,
    blocked_ci_slots: Option<&BlockedCiSlots>,
) -> Result<HeartbeatOutcome, crate::Error> {
    heartbeat_with_gate_and_budget(
        connection,
        worker_id,
        hardware,
        capabilities,
        accepting_work,
        blocked_ci_slots,
        None,
        None,
        WorkerBudgetReport::Unsupported,
        NixDaemonMemoryReport::Unlimited,
        None,
    )
    .await
}

#[cfg(feature = "testing")]
#[expect(
    clippy::too_many_arguments,
    reason = "heartbeat updates worker state, gate, and headroom atomically"
)]
pub async fn heartbeat_with_gate(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    hardware: WorkerHardware,
    capabilities: crate::types::ci::WorkerCapabilities,
    accepting_work: bool,
    blocked_ci_slots: Option<&BlockedCiSlots>,
    gate: Option<&WorkerGateReport>,
    headroom: Option<&WorkerHeadroom>,
) -> Result<HeartbeatOutcome, crate::Error> {
    heartbeat_with_gate_and_budget(
        connection,
        worker_id,
        hardware,
        capabilities,
        accepting_work,
        blocked_ci_slots,
        gate,
        headroom,
        WorkerBudgetReport::Unsupported,
        NixDaemonMemoryReport::Unlimited,
        None,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "heartbeat updates worker state, gate, headroom, budget, and build atomically"
)]
pub async fn heartbeat_with_gate_and_budget(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    hardware: WorkerHardware,
    capabilities: crate::types::ci::WorkerCapabilities,
    accepting_work: bool,
    blocked_ci_slots: Option<&BlockedCiSlots>,
    gate: Option<&WorkerGateReport>,
    headroom: Option<&WorkerHeadroom>,
    budget_report: WorkerBudgetReport,
    nix_daemon_memory: NixDaemonMemoryReport,
    build: Option<&crate::types::WorkerBuild>,
) -> Result<HeartbeatOutcome, crate::Error> {
    let now = connection.now();
    let current: Option<WorkerHeartbeatRow> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(WorkerHeartbeatRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(current) = current else {
        return Ok(HeartbeatOutcome::NotFound);
    };
    let (next_status, next_accepting, next_kind, next_reason, next_since, next_alerted) =
        match current.status {
            crate::types::WorkerStatus::Online
            | crate::types::WorkerStatus::Offline
            | crate::types::WorkerStatus::Gated => match gate {
                Some(report) => {
                    let same_kind = current.status == crate::types::WorkerStatus::Gated
                        && current.gate_kind == Some(report.kind);
                    let since = if same_kind {
                        current.gated_since.unwrap_or_else(|| now.get())
                    } else {
                        now.get()
                    };
                    let alerted = if same_kind && report.kind == crate::types::WorkerGateKind::Disk
                    {
                        current.disk_gate_alerted_at
                    } else {
                        None
                    };
                    (
                        crate::types::WorkerStatus::Gated,
                        false,
                        Some(report.kind),
                        Some(&report.reason),
                        Some(since),
                        alerted,
                    )
                },
                None => {
                    (crate::types::WorkerStatus::Online, accepting_work, None, None, None, None)
                },
            },
            crate::types::WorkerStatus::Draining => {
                (crate::types::WorkerStatus::Draining, false, None, None, None, None)
            },
            crate::types::WorkerStatus::Revoked => return Ok(HeartbeatOutcome::Revoked),
        };
    let clamped_blocked =
        blocked_ci_slots.and_then(|hold| hold.clamp_for_concurrency(current.max_concurrency));
    let (blocked_count, blocked_by) = blocked_ci_slots_columns(clamped_blocked.as_ref());
    let (
        next_headroom_cores,
        next_headroom_mem,
        next_headroom_root_disk,
        next_headroom_nix_disk,
        next_headroom_owner,
        next_headroom_reported_at,
    ) = match headroom {
        Some(report) => (
            report.cores_free_millicores(),
            report.memory_available_mib(),
            report.root_disk_free_mib(),
            report.nix_store_disk_free_mib(),
            report.owner_active(),
            Some(now.get()),
        ),
        None => (None, None, None, None, None, None),
    };
    let stored_budget = WorkerBudget::from_columns(
        worker_id,
        current.budget_cores_millicores,
        current.budget_memory_mib,
        current.budget_max_jobs,
        current.budget_memory_floor_mib,
    )?;
    let owner = budget_report.owner().filter(|_| !current.labels.reserve_for_deploys());
    let next_budget = owner.map(|owner| owner.budget).or(stored_budget);
    let next_limit = budget_report.limit();
    let is_over_limit = matches!(
        (next_limit, next_budget),
        (Some(limit), Some(budget)) if !limit.holds(budget)
    );
    let was_enabled = current.budget_leasing_enabled.is_some();
    let next_budget_enabled =
        (was_enabled && !is_over_limit) || (owner.is_some() && stored_budget.is_none());
    assert!(!next_budget_enabled || next_budget.is_some());
    assert!(!next_budget_enabled || !is_over_limit);
    assert!(current.budget_reserved_job_id.is_none() || was_enabled);
    let next_reserved_job = current.budget_reserved_job_id.filter(|_| next_budget_enabled);
    let next_reserved_skips = current.budget_reserved_skips.filter(|_| next_budget_enabled);
    let next_build_since = match (build, current.build_since) {
        (None, _) => None,
        (Some(reported), Some(since)) if current.build.as_ref() == Some(reported) => Some(since),
        (Some(_), _) => Some(now.get()),
    };
    let next_nix_daemon_limit = match nix_daemon_memory {
        NixDaemonMemoryReport::Unlimited => None,
        NixDaemonMemoryReport::Unreadable => current.nix_daemon_memory_limit_mib,
        NixDaemonMemoryReport::Limited(NixDaemonMemoryLimit(limit)) => Some(limit),
    };
    let row: WorkerRow = diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq(worker_id))
            .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked)),
    )
    .set((
        crate::schema::workers::build.eq(build),
        crate::schema::workers::build_since.eq(next_build_since),
        crate::schema::workers::status.eq(next_status),
        crate::schema::workers::cpu_cores.eq(hardware.cpu_cores),
        crate::schema::workers::memory_mib.eq(hardware.memory_mib),
        crate::schema::workers::disk_free_mib.eq(hardware.disk_free_mib),
        crate::schema::workers::cap_nix.eq(capabilities.nix()),
        crate::schema::workers::cap_nix_eval_jobs.eq(capabilities.nix_eval_jobs()),
        crate::schema::workers::cap_podman.eq(capabilities.podman()),
        crate::schema::workers::cap_docker.eq(capabilities.docker()),
        crate::schema::workers::cap_fuzz.eq(Some(capabilities.fuzz())),
        crate::schema::workers::batch_max_cpu_millicores
            .eq(capabilities.batch_lane().map(|lane| lane.max_cpu_millicores)),
        crate::schema::workers::batch_max_memory_mib
            .eq(capabilities.batch_lane().map(|lane| lane.max_memory_mib)),
        crate::schema::workers::accepting_work.eq(next_accepting),
        crate::schema::workers::blocked_ci_slots.eq(blocked_count),
        crate::schema::workers::blocked_ci_slots_by.eq(blocked_by),
        crate::schema::workers::last_heartbeat_at.eq(now),
        crate::schema::workers::gate_kind.eq(next_kind),
        crate::schema::workers::gate_reason.eq(next_reason),
        crate::schema::workers::gated_since.eq(next_since),
        crate::schema::workers::disk_gate_alerted_at.eq(next_alerted),
        crate::schema::workers::headroom_cores_free_millicores.eq(next_headroom_cores),
        crate::schema::workers::headroom_memory_available_mib.eq(next_headroom_mem),
        crate::schema::workers::headroom_root_disk_free_mib.eq(next_headroom_root_disk),
        crate::schema::workers::headroom_nix_store_disk_free_mib.eq(next_headroom_nix_disk),
        crate::schema::workers::headroom_owner_active.eq(next_headroom_owner),
        crate::schema::workers::headroom_reported_at.eq(next_headroom_reported_at),
        crate::schema::workers::supports_budget_leasing
            .eq(budget_report.is_supported().then_some(crate::types::Tautology)),
        crate::schema::workers::owner_budget.eq(owner.map(|owner| owner.applies)),
        crate::schema::workers::budget_leasing_enabled
            .eq(next_budget_enabled.then_some(crate::types::Tautology)),
        crate::schema::workers::budget_cores_millicores
            .eq(next_budget.map(WorkerBudget::cores_millicores)),
        crate::schema::workers::budget_memory_mib.eq(next_budget.map(WorkerBudget::memory_mib)),
        crate::schema::workers::budget_max_jobs.eq(next_budget.map(WorkerBudget::max_jobs)),
        crate::schema::workers::budget_memory_floor_mib
            .eq(next_budget.map(WorkerBudget::memory_floor_mib)),
        crate::schema::workers::budget_reserved_job_id.eq(next_reserved_job),
        crate::schema::workers::budget_reserved_skips.eq(next_reserved_skips),
        crate::schema::workers::budget_limit_cores_millicores
            .eq(next_limit.map(|limit| limit.cores_millicores)),
        crate::schema::workers::budget_limit_memory_mib
            .eq(next_limit.map(|limit| limit.memory_mib)),
        crate::schema::workers::nix_daemon_memory_limit_mib.eq(next_nix_daemon_limit),
    ))
    .returning(WorkerRow::as_select())
    .get_one(connection)
    .await?;
    if next_status == crate::types::WorkerStatus::Online
        && let Some(threshold_raw) = (*hardware.disk_free_mib).checked_sub(DISK_CLEAR_HEADROOM_MIB)
        && let Ok(threshold) = crate::types::NonNegativeBigint::try_from(threshold_raw)
    {
        diesel::delete(
            crate::schema::job_worker_gate_releases::table
                .filter(crate::schema::job_worker_gate_releases::worker_id.eq(worker_id))
                .filter(
                    crate::schema::job_worker_gate_releases::gate_kind
                        .eq(crate::types::WorkerGateKind::Disk),
                )
                .filter(crate::schema::job_worker_gate_releases::held_at.is_not_null())
                .filter(crate::schema::job_worker_gate_releases::held_until.is_null())
                .filter(
                    crate::schema::job_worker_gate_releases::baseline_disk_free_mib
                        .le(Some(threshold)),
                ),
        )
        .execute_any(connection)
        .await?;
    }
    Ok(HeartbeatOutcome::Recorded(Worker::from_row(row)?))
}

pub async fn clear_blocked_ci_slots_if_no_active_batch(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<(), crate::Error> {
    let locked: Option<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(crate::schema::workers::id)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    if locked.is_none() {
        return Ok(());
    }
    let active_batch: Option<crate::types::JobId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::kind.eq_any(crate::types::JobKind::BATCH))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::JobState::Leased,
            crate::types::JobState::Running,
            crate::types::JobState::Stopping,
        ]))
        .select(crate::schema::jobs::id)
        .load_at_most_one(connection)
        .await?;
    if active_batch.is_some() {
        return Ok(());
    }
    diesel::update(crate::schema::workers::table.filter(crate::schema::workers::id.eq(worker_id)))
        .set((
            crate::schema::workers::blocked_ci_slots.eq(None::<crate::types::PositiveSmallint>),
            crate::schema::workers::blocked_ci_slots_by.eq(None::<crate::types::JobName>),
        ))
        .execute_exact(connection, 1)
        .await?;
    Ok(())
}

pub async fn list_workers(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<Worker>, crate::Error> {
    let rows: Vec<WorkerRow> = crate::schema::workers::table
        .select(WorkerRow::as_select())
        .order(crate::schema::workers::id.asc())
        .load_up_to(connection, limit)
        .await?;
    rows.into_iter().map(Worker::from_row).collect()
}

pub const ACTIVE_BATCH_WORKERS_MAX: u16 = 500;

const ACTIVE_BATCH_WORKERS_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(ACTIVE_BATCH_WORKERS_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBatchLaneWorker {
    pub name: crate::types::WorkerName,
    pub lane: crate::types::ci::BatchLaneCapacity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBatchFleet {
    pub lane_workers: Vec<ActiveBatchLaneWorker>,
    pub has_unreported_worker: bool,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct ActiveBatchLaneWorkerRow {
    name: crate::types::WorkerName,
    batch_max_cpu_millicores: Option<crate::types::PositiveInteger>,
    batch_max_memory_mib: Option<crate::types::PositiveInteger>,
}

pub async fn get_active_worker_by_name(
    connection: &mut crate::ReadConnection<'_>,
    name: &crate::types::WorkerName,
) -> Result<Option<Worker>, crate::Error> {
    let row: Option<WorkerRow> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(WorkerRow::as_select())
        .load_at_most_one(connection)
        .await?;
    row.map(Worker::from_row).transpose()
}

pub async fn list_active_batch_fleet(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<ActiveBatchFleet, crate::Error> {
    let rows: Vec<ActiveBatchLaneWorkerRow> = crate::schema::workers::table
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .filter(crate::schema::workers::cap_fuzz.eq(Some(true)))
        .order(crate::schema::workers::name.asc())
        .select(ActiveBatchLaneWorkerRow::as_select())
        .load_up_to(connection, ACTIVE_BATCH_WORKERS_MAX_NZ)
        .await?;
    let mut lane_workers = Vec::with_capacity(rows.len());
    let mut has_unreported_worker = rows.len() == usize::from(ACTIVE_BATCH_WORKERS_MAX);
    for row in rows {
        match (row.batch_max_cpu_millicores, row.batch_max_memory_mib) {
            (Some(max_cpu_millicores), Some(max_memory_mib)) => {
                lane_workers.push(ActiveBatchLaneWorker {
                    name: row.name,
                    lane: crate::types::ci::BatchLaneCapacity {
                        max_cpu_millicores,
                        max_memory_mib,
                    },
                });
            },
            (None, None) => {
                has_unreported_worker = true;
            },
            (cpu, mem) => {
                return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!(
                        "worker {} has unpaired batch_lane cpu={cpu:?} memory={mem:?}",
                        row.name.as_str(),
                    )
                    .into(),
                )));
            },
        }
    }
    Ok(ActiveBatchFleet { lane_workers, has_unreported_worker })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdleBatchWorker {
    pub id: crate::types::WorkerId,
    pub name: crate::types::WorkerName,
    pub arch: crate::types::WorkerArch,
    pub labels: crate::types::ci::Labels,
    pub cap_nix: bool,
    pub cap_nix_eval_jobs: bool,
    pub code_rule: crate::types::ci::CodeRule,
    pub lane: Option<crate::types::ci::BatchLaneCapacity>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct IdleBatchWorkerRow {
    id: crate::types::WorkerId,
    name: crate::types::WorkerName,
    arch: crate::types::WorkerArch,
    labels: crate::types::ci::Labels,
    cap_nix: bool,
    cap_nix_eval_jobs: bool,
    code_rule: crate::types::WorkerCodeRule,
    code_projects: Option<crate::types::ci::CodeProjects>,
    batch_max_cpu_millicores: Option<crate::types::PositiveInteger>,
    batch_max_memory_mib: Option<crate::types::PositiveInteger>,
}

pub async fn list_idle_batch_workers(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<IdleBatchWorker>, crate::Error> {
    let rows: Vec<IdleBatchWorkerRow> = crate::schema::workers::table
        .filter(crate::schema::workers::status.eq(crate::types::WorkerStatus::Online))
        .filter(crate::schema::workers::paused.eq(false))
        .filter(crate::schema::workers::accepting_work.eq(true))
        .filter(crate::schema::workers::cap_fuzz.eq(Some(true)))
        .filter(diesel::dsl::not(
            crate::schema::workers::labels.contains(vec![Some(crate::types::ci::DEPLOY_LABEL)]),
        ))
        .order(crate::schema::workers::name.asc())
        .select(IdleBatchWorkerRow::as_select())
        .load_up_to(connection, ACTIVE_BATCH_WORKERS_MAX_NZ)
        .await?;
    assert!(rows.len() <= usize::from(ACTIVE_BATCH_WORKERS_MAX));
    let mut workers = Vec::with_capacity(rows.len());
    for row in rows {
        assert!(!row.labels.reserve_for_deploys());
        let code_rule = crate::types::ci::CodeRule::from_columns(row.code_rule, row.code_projects)
            .map_err(|error| {
                crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!("worker {}: {error}", row.name.as_str()).into(),
                ))
            })?;
        let lane = match (row.batch_max_cpu_millicores, row.batch_max_memory_mib) {
            (Some(max_cpu_millicores), Some(max_memory_mib)) => {
                Some(crate::types::ci::BatchLaneCapacity { max_cpu_millicores, max_memory_mib })
            },
            (None, None) => None,
            (cpu, mem) => {
                return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!(
                        "worker {} has unpaired batch_lane cpu={cpu:?} memory={mem:?}",
                        row.name.as_str(),
                    )
                    .into(),
                )));
            },
        };
        workers.push(IdleBatchWorker {
            id: row.id,
            name: row.name,
            arch: row.arch,
            labels: row.labels,
            cap_nix: row.cap_nix,
            cap_nix_eval_jobs: row.cap_nix_eval_jobs,
            code_rule,
            lane,
        });
    }
    assert!(workers.len() <= usize::from(ACTIVE_BATCH_WORKERS_MAX));
    Ok(workers)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WorkerSchedulingUpdate {
    #[default]
    Keep,
    SetBudget {
        budget: WorkerBudget,
        enable: Option<bool>,
    },
    EnableBudget,
    SwitchToFixedSlots,
    ClearBudget,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkerUpdate {
    pub paused: Option<bool>,
    pub max_concurrency: Option<crate::types::ci::MaxConcurrency>,
    pub labels: Option<crate::types::ci::Labels>,
    pub drain: Option<bool>,
    pub fallback: Option<bool>,
    pub code_rule: Option<crate::types::ci::CodeRule>,
    pub scheduling: WorkerSchedulingUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpdateWorkerOutcome {
    Updated(Worker),
    InvalidScheduling(std::borrow::Cow<'static, str>),
    NotFound,
    Revoked,
}

pub async fn update_worker(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    patch: &WorkerUpdate,
) -> Result<UpdateWorkerOutcome, crate::Error> {
    let current: Option<WorkerRow> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(WorkerRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(current) = current else {
        return Ok(UpdateWorkerOutcome::NotFound);
    };
    let current = Worker::from_row(current)?;
    if matches!(current.lifecycle, WorkerLifecycle::Revoked { .. }) {
        return Ok(UpdateWorkerOutcome::Revoked);
    }
    let next_paused = patch.paused.unwrap_or_else(|| current.lifecycle.paused());
    let next_max_concurrency = patch.max_concurrency.unwrap_or(current.max_concurrency);
    let next_labels = patch.labels.as_ref().unwrap_or(&current.labels);
    let next_fallback =
        patch.fallback.unwrap_or(current.fallback).then_some(crate::types::Tautology);
    let next_code_rule = patch.code_rule.as_ref().unwrap_or(&*current.code_rule);
    let now = connection.now();
    let (next_status, next_accepting, keep_gate) = match (&current.lifecycle, patch.drain) {
        (_, Some(true)) => (crate::types::WorkerStatus::Draining, false, false),
        (WorkerLifecycle::Draining { .. }, Some(false)) => {
            let stale_cutoff = now.get() - WORKER_OFFLINE_AFTER_DEFAULT;
            let status = if current.last_heartbeat_at < stale_cutoff {
                crate::types::WorkerStatus::Offline
            } else {
                crate::types::WorkerStatus::Online
            };
            (status, false, false)
        },
        (WorkerLifecycle::Gated { .. }, _) => (crate::types::WorkerStatus::Gated, false, true),
        (lifecycle, _) => (lifecycle.status(), lifecycle.accepting_work(), false),
    };
    let (next_gate_kind, next_gate_reason, next_gated_since, next_disk_alerted) = if keep_gate {
        match current.lifecycle.gate() {
            Some(gate) => {
                (Some(gate.kind), Some(&gate.reason), Some(gate.since), gate.disk_alerted_at)
            },
            None => unreachable!("Gated lifecycle always carries WorkerGateState"),
        }
    } else {
        (None, None, None, None)
    };
    let next_blocked = current
        .blocked_ci_slots
        .as_ref()
        .and_then(|hold| hold.clamp_for_concurrency(next_max_concurrency));
    let (next_blocked_count, next_blocked_by) = blocked_ci_slots_columns(next_blocked.as_ref());
    if current.owner_budget.is_some()
        && matches!(
            patch.scheduling,
            WorkerSchedulingUpdate::SetBudget { .. } | WorkerSchedulingUpdate::ClearBudget
        )
    {
        return Ok(UpdateWorkerOutcome::InvalidScheduling(
            "this machine's owner sets its budgets in the worker's own configuration".into(),
        ));
    }
    let (next_budget_enabled, next_budget, keep_reservation) = match patch.scheduling {
        WorkerSchedulingUpdate::Keep => (
            current.scheduling.is_budget_enabled(),
            current.scheduling.budget(),
            current.scheduling.is_budget_enabled(),
        ),
        WorkerSchedulingUpdate::SetBudget { budget, enable } => {
            let enabled = enable.unwrap_or_else(|| current.scheduling.is_budget_enabled());
            (enabled, Some(budget), enabled && current.scheduling.is_budget_enabled())
        },
        WorkerSchedulingUpdate::EnableBudget => {
            let Some(existing) = current.scheduling.budget() else {
                return Ok(UpdateWorkerOutcome::InvalidScheduling(
                    "cannot enable budget leasing without a configured budget".into(),
                ));
            };
            (true, Some(existing), current.scheduling.is_budget_enabled())
        },
        WorkerSchedulingUpdate::SwitchToFixedSlots => (false, current.scheduling.budget(), false),
        WorkerSchedulingUpdate::ClearBudget => (false, None, false),
    };
    if next_labels.reserve_for_deploys() && (next_budget_enabled || next_budget.is_some()) {
        return Ok(UpdateWorkerOutcome::InvalidScheduling(
            "deploy workers cannot use budget leasing".into(),
        ));
    }
    let asks_for_budget = match patch.scheduling {
        WorkerSchedulingUpdate::SetBudget { .. } | WorkerSchedulingUpdate::EnableBudget => {
            next_budget.filter(|_| current.owner_budget.is_none())
        },
        WorkerSchedulingUpdate::Keep
        | WorkerSchedulingUpdate::SwitchToFixedSlots
        | WorkerSchedulingUpdate::ClearBudget => None,
    };
    if let Some(refusal) = asks_for_budget.and_then(|budget| current.budget_refusal(budget)) {
        return Ok(UpdateWorkerOutcome::InvalidScheduling(refusal.into()));
    }
    let (next_budget_cores, next_budget_mem, next_budget_max_jobs, next_budget_floor) = next_budget
        .map_or((None, None, None, None), |budget| {
            (
                Some(budget.cores_millicores()),
                Some(budget.memory_mib()),
                Some(budget.max_jobs()),
                Some(budget.memory_floor_mib()),
            )
        });
    let (next_reserved_job, next_reserved_skips) = if keep_reservation {
        match *current.scheduling {
            WorkerScheduling::Budget { reservation: Some(reservation), .. } => {
                (Some(reservation.job_id), Some(reservation.skips))
            },
            WorkerScheduling::Budget { reservation: None, .. }
            | WorkerScheduling::FixedSlots { .. } => (None, None),
        }
    } else {
        (None, None)
    };
    let row: WorkerRow = diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq(worker_id))
            .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked)),
    )
    .set((
        crate::schema::workers::status.eq(next_status),
        crate::schema::workers::paused.eq(next_paused),
        crate::schema::workers::accepting_work.eq(next_accepting),
        crate::schema::workers::max_concurrency.eq(next_max_concurrency),
        crate::schema::workers::blocked_ci_slots.eq(next_blocked_count),
        crate::schema::workers::blocked_ci_slots_by.eq(next_blocked_by),
        crate::schema::workers::labels.eq(next_labels),
        crate::schema::workers::fallback.eq(next_fallback),
        crate::schema::workers::gate_kind.eq(next_gate_kind),
        crate::schema::workers::gate_reason.eq(next_gate_reason),
        crate::schema::workers::gated_since.eq(next_gated_since),
        crate::schema::workers::disk_gate_alerted_at.eq(next_disk_alerted),
        crate::schema::workers::budget_leasing_enabled
            .eq(next_budget_enabled.then_some(crate::types::Tautology)),
        crate::schema::workers::budget_cores_millicores.eq(next_budget_cores),
        crate::schema::workers::budget_memory_mib.eq(next_budget_mem),
        crate::schema::workers::budget_max_jobs.eq(next_budget_max_jobs),
        crate::schema::workers::budget_memory_floor_mib.eq(next_budget_floor),
        crate::schema::workers::budget_reserved_job_id.eq(next_reserved_job),
        crate::schema::workers::budget_reserved_skips.eq(next_reserved_skips),
        crate::schema::workers::code_rule.eq(next_code_rule.kind()),
        crate::schema::workers::code_projects.eq(next_code_rule.projects()),
    ))
    .returning(WorkerRow::as_select())
    .get_one(connection)
    .await?;
    Ok(UpdateWorkerOutcome::Updated(Worker::from_row(row)?))
}

pub async fn update_worker_by_name(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::WorkerName,
    patch: &WorkerUpdate,
) -> Result<UpdateWorkerOutcome, crate::Error> {
    let active_id: Option<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(crate::schema::workers::id)
        .load_at_most_one(connection)
        .await?;
    if let Some(worker_id) = active_id {
        return update_worker(connection, worker_id, patch).await;
    }
    let revoked_any: Vec<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .select(crate::schema::workers::id)
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    if revoked_any.is_empty() {
        Ok(UpdateWorkerOutcome::NotFound)
    } else {
        Ok(UpdateWorkerOutcome::Revoked)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RevokeWorkerOutcome {
    Revoked(Worker),
    AlreadyRevoked,
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RevokeWorkerDetailedOutcome {
    Revoked {
        worker: Box<Worker>,
        requeued_jobs: Vec<(crate::types::RunId, crate::types::JobName)>,
        retried_attempts: Vec<crate::queries::retries::RetriedAttempt>,
        terminated_jobs: Vec<crate::queries::ci_runs::TerminatedJobRef>,
        terminated_runs: Vec<crate::queries::ci_runs::TerminatedRunRef>,
    },
    AlreadyRevoked,
    NotFound,
}

#[cfg(feature = "testing")]
pub async fn revoke_worker(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<RevokeWorkerOutcome, crate::Error> {
    Ok(match revoke_worker_detailed(connection, worker_id).await? {
        RevokeWorkerDetailedOutcome::Revoked { worker, .. } => {
            RevokeWorkerOutcome::Revoked(*worker)
        },
        RevokeWorkerDetailedOutcome::AlreadyRevoked => RevokeWorkerOutcome::AlreadyRevoked,
        RevokeWorkerDetailedOutcome::NotFound => RevokeWorkerOutcome::NotFound,
    })
}

pub async fn revoke_worker_detailed(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<RevokeWorkerDetailedOutcome, crate::Error> {
    let now = connection.now();
    let current: Option<crate::types::WorkerStatus> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(crate::schema::workers::status)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    match current {
        None => return Ok(RevokeWorkerDetailedOutcome::NotFound),
        Some(crate::types::WorkerStatus::Revoked) => {
            return Ok(RevokeWorkerDetailedOutcome::AlreadyRevoked);
        },
        Some(
            crate::types::WorkerStatus::Online
            | crate::types::WorkerStatus::Gated
            | crate::types::WorkerStatus::Offline
            | crate::types::WorkerStatus::Draining,
        ) => {},
    }
    let row: WorkerRow = diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq(worker_id))
            .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked)),
    )
    .set((
        crate::schema::workers::status.eq(crate::types::WorkerStatus::Revoked),
        crate::schema::workers::token_sha256.eq(None::<crate::types::ci::CiTokenDigest>),
        crate::schema::workers::accepting_work.eq(false),
        crate::schema::workers::blocked_ci_slots.eq(None::<crate::types::PositiveSmallint>),
        crate::schema::workers::blocked_ci_slots_by.eq(None::<crate::types::JobName>),
        crate::schema::workers::fallback.eq(None::<crate::types::Tautology>),
        crate::schema::workers::revoked_at.eq(Some(now.get())),
        crate::schema::workers::gate_kind.eq(None::<crate::types::WorkerGateKind>),
        crate::schema::workers::gate_reason.eq(None::<crate::types::ci::GateReason>),
        crate::schema::workers::gated_since.eq(None::<time::OffsetDateTime>),
        crate::schema::workers::disk_gate_alerted_at.eq(None::<time::OffsetDateTime>),
        crate::schema::workers::headroom_cores_free_millicores
            .eq(None::<crate::types::NonNegativeInteger>),
        crate::schema::workers::headroom_memory_available_mib
            .eq(None::<crate::types::NonNegativeInteger>),
        crate::schema::workers::headroom_root_disk_free_mib
            .eq(None::<crate::types::NonNegativeBigint>),
        crate::schema::workers::headroom_nix_store_disk_free_mib
            .eq(None::<crate::types::NonNegativeBigint>),
        crate::schema::workers::headroom_owner_active.eq(None::<bool>),
        crate::schema::workers::headroom_reported_at.eq(None::<time::OffsetDateTime>),
        crate::schema::workers::nix_daemon_memory_limit_mib
            .eq(None::<crate::types::PositiveInteger>),
        crate::schema::workers::budget_leasing_enabled.eq(None::<crate::types::Tautology>),
        crate::schema::workers::budget_reserved_job_id.eq(None::<crate::types::JobId>),
        crate::schema::workers::budget_reserved_skips.eq(None::<crate::types::PositiveSmallint>),
    ))
    .returning(WorkerRow::as_select())
    .get_one(connection)
    .await?;
    diesel::delete(
        crate::schema::job_worker_gate_releases::table
            .filter(crate::schema::job_worker_gate_releases::worker_id.eq(worker_id)),
    )
    .execute_any(connection)
    .await?;
    let released = crate::queries::ci_runs::release_worker_leases(connection, worker_id).await?;
    Ok(RevokeWorkerDetailedOutcome::Revoked {
        worker: Box::new(Worker::from_row(row)?),
        requeued_jobs: released.requeued,
        retried_attempts: released.retried,
        terminated_jobs: released.terminated,
        terminated_runs: released.terminated_runs,
    })
}

pub async fn revoke_worker_by_name_detailed(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::WorkerName,
) -> Result<RevokeWorkerDetailedOutcome, crate::Error> {
    let active_id: Option<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(crate::schema::workers::id)
        .load_at_most_one(connection)
        .await?;
    if let Some(worker_id) = active_id {
        return revoke_worker_detailed(connection, worker_id).await;
    }
    let revoked_any: Vec<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .select(crate::schema::workers::id)
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    if revoked_any.is_empty() {
        Ok(RevokeWorkerDetailedOutcome::NotFound)
    } else {
        Ok(RevokeWorkerDetailedOutcome::AlreadyRevoked)
    }
}

pub async fn mark_stale_workers_offline(
    connection: &mut crate::WriteConnection<'_>,
    offline_after: std::time::Duration,
    batch: std::num::NonZeroU16,
) -> Result<usize, crate::Error> {
    let cutoff = connection.now().get() - offline_after;
    let active_statuses = [crate::types::WorkerStatus::Online, crate::types::WorkerStatus::Gated];
    let ids: Vec<crate::types::WorkerId> = crate::schema::workers::table
        .select(crate::schema::workers::id)
        .filter(crate::schema::workers::status.eq_any(active_statuses))
        .filter(crate::schema::workers::last_heartbeat_at.lt(cutoff))
        .order(crate::schema::workers::last_heartbeat_at.asc())
        .for_update()
        .skip_locked()
        .load_page(connection, batch)
        .await?
        .into_rows();
    if ids.is_empty() {
        return Ok(0);
    }
    diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq_any(&ids))
            .filter(crate::schema::workers::status.eq_any(active_statuses)),
    )
    .set((
        crate::schema::workers::status.eq(crate::types::WorkerStatus::Offline),
        crate::schema::workers::accepting_work.eq(false),
        crate::schema::workers::blocked_ci_slots.eq(None::<crate::types::PositiveSmallint>),
        crate::schema::workers::blocked_ci_slots_by.eq(None::<crate::types::JobName>),
        crate::schema::workers::gate_kind.eq(None::<crate::types::WorkerGateKind>),
        crate::schema::workers::gate_reason.eq(None::<crate::types::ci::GateReason>),
        crate::schema::workers::gated_since.eq(None::<time::OffsetDateTime>),
        crate::schema::workers::disk_gate_alerted_at.eq(None::<time::OffsetDateTime>),
    ))
    .execute_exact(connection, ids.len())
    .await?;
    Ok(ids.len())
}

pub async fn list_non_revoked_workers(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<Worker>, crate::Error> {
    let rows: Vec<WorkerRow> = crate::schema::workers::table
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(WorkerRow::as_select())
        .order(crate::schema::workers::name.asc())
        .load_up_to(connection, ACTIVE_BATCH_WORKERS_MAX_NZ)
        .await?;
    rows.into_iter().map(Worker::from_row).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskGatedWorkerAlert {
    pub worker_id: crate::types::WorkerId,
    pub worker_name: crate::types::WorkerName,
    pub reason: crate::types::ci::GateReason,
    pub gated_since: time::OffsetDateTime,
    pub disk_free_mib: crate::types::NonNegativeBigint,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct DiskGatedWorkerRow {
    id: crate::types::WorkerId,
    name: crate::types::WorkerName,
    gate_reason: Option<crate::types::ci::GateReason>,
    gated_since: Option<time::OffsetDateTime>,
    disk_free_mib: crate::types::NonNegativeBigint,
}

pub async fn claim_workers_for_disk_gate_alert(
    connection: &mut crate::WriteConnection<'_>,
    gated_for: std::time::Duration,
    batch: std::num::NonZeroU16,
) -> Result<Vec<DiskGatedWorkerAlert>, crate::Error> {
    let now = connection.now();
    let cutoff = now.get() - gated_for;
    let ids: Vec<crate::types::WorkerId> = crate::schema::workers::table
        .select(crate::schema::workers::id)
        .filter(crate::schema::workers::status.eq(crate::types::WorkerStatus::Gated))
        .filter(crate::schema::workers::gate_kind.eq(Some(crate::types::WorkerGateKind::Disk)))
        .filter(crate::schema::workers::disk_gate_alerted_at.is_null())
        .filter(crate::schema::workers::gated_since.le(Some(cutoff)))
        .order((crate::schema::workers::gated_since.asc(), crate::schema::workers::id.asc()))
        .for_update()
        .skip_locked()
        .load_page(connection, batch)
        .await?
        .into_rows();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let count =
        u16::try_from(ids.len()).unwrap_or_else(|_| unreachable!("batch page size fits in u16"));
    let rows: Vec<DiskGatedWorkerRow> = diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq_any(&ids))
            .filter(crate::schema::workers::status.eq(crate::types::WorkerStatus::Gated))
            .filter(crate::schema::workers::gate_kind.eq(Some(crate::types::WorkerGateKind::Disk)))
            .filter(crate::schema::workers::disk_gate_alerted_at.is_null()),
    )
    .set(crate::schema::workers::disk_gate_alerted_at.eq(Some(now.get())))
    .returning(DiskGatedWorkerRow::as_select())
    .get_exact(connection, count)
    .await?;
    let mut alerts = Vec::with_capacity(rows.len());
    for row in rows {
        let (Some(reason), Some(gated_since)) = (row.gate_reason, row.gated_since) else {
            return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("disk-gated worker {} missing gate_reason or gated_since", *row.id).into(),
            )));
        };
        assert!(gated_since <= now.get());
        alerts.push(DiskGatedWorkerAlert {
            worker_id: row.id,
            worker_name: row.name,
            reason,
            gated_since,
            disk_free_mib: row.disk_free_mib,
        });
    }
    assert!(alerts.len() <= usize::from(batch.get()));
    Ok(alerts)
}

#[cfg(test)]
mod tests {
    #[test]
    fn worker_default_slot_share_matches_fixed_slot_capacity() {
        assert_eq!(crate::queries::ci_workers::worker_default_slot_share(12_288, 4), 3_072);
        assert_eq!(crate::queries::ci_workers::worker_default_slot_share(12_000, 4), 3_000);
        assert_eq!(crate::queries::ci_workers::worker_default_slot_share(10_000, 3), 3_333);
        assert_eq!(crate::queries::ci_workers::worker_default_slot_share(257, 256), 2);
    }

    #[test]
    fn worker_budget_validates_bounds_and_computes_assigned_cores() {
        assert!(
            crate::queries::ci_workers::WorkerBudget::try_from_raw(999, 4_096, None, None).is_err()
        );
        assert!(
            crate::queries::ci_workers::WorkerBudget::try_from_raw(4_000, 255, None, None).is_err()
        );
        assert!(
            crate::queries::ci_workers::WorkerBudget::try_from_raw(4_000, 4_096, Some(0), None)
                .is_err()
        );
        assert!(
            crate::queries::ci_workers::WorkerBudget::try_from_raw(4_000, 4_096, Some(33), None)
                .is_err()
        );
        assert!(
            crate::queries::ci_workers::WorkerBudget::try_from_raw(4_000, 4_096, None, Some(255))
                .is_err()
        );

        let budget =
            crate::queries::ci_workers::WorkerBudget::try_from_raw(12_000, 12_288, None, None)
                .unwrap();
        assert_eq!(budget.max_jobs_u16(), 8);
        assert_eq!(budget.memory_floor_mib_u32(), 2_048);
        assert_eq!(budget.assigned_build_cores(350).get(), 1);
        assert_eq!(budget.assigned_build_cores(1_000).get(), 1);
        assert_eq!(budget.assigned_build_cores(1_001).get(), 2);
        assert_eq!(budget.assigned_build_cores(3_000).get(), 3);
        assert_eq!(budget.assigned_build_cores(20_000).get(), 12);
    }
}
