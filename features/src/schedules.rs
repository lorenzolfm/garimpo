pub use scheduler::TimeWindow;
pub use scheduler::TimeWindowError;

pub const MATERIALIZE_HORIZON_DAYS: usize = 35;
pub const LIST_SLOTS_RANGE_MAX: time::Duration = time::Duration::days(90);
pub const SCHEDULED_ACTOR: &str = "garimpo[bot]";
const NULL_COMMIT_HEX: &str = "0000000000000000000000000000000000000000";
const IDLE_WINDOW_MAX_SECONDS: u32 = 3_600;
const IDLE_PROJECTS_SCAN_PAGES_MAX: usize = 20;
const IDLE_SPEC_WINDOW_STARTS_KEY: &str = "idle_window_starts_at";
const IDLE_SPEC_WINDOW_ENDS_KEY: &str = "idle_window_ends_at";

const _: () = assert!(MATERIALIZE_HORIZON_DAYS > 0);
const _: () = assert!(IDLE_WINDOW_MAX_SECONDS > 0);
const _: () = assert!(IDLE_PROJECTS_SCAN_PAGES_MAX > 0);
const _: () = assert!(database::queries::schedules::SLOT_TICK_LIMIT_MAX <= 255);
const _: () = assert!(scheduler::ACTIVE_RUNS_MAX >= 510);
const _: () =
    assert!(MATERIALIZE_HORIZON_DAYS + 2 <= database::queries::schedules::MATERIALIZE_DATES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShardCycleCoverage {
    pub shard_count: database::types::MutationShardCount,
    pub next_shard: database::types::MutationShardIndex,
    pub recent_slots_count: u16,
    pub covered_shards: Vec<database::types::MutationShardIndex>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleView {
    pub schedule: database::queries::schedules::ScheduleRow,
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub shard_coverage: Option<Box<ShardCycleCoverage>>,
    pub last_run: Option<Box<database::queries::schedules::ScheduleLastRun>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotRunView {
    pub public_id: database::types::Uuidv7,
    pub state: database::types::RunState,
    pub has_crashed_job: bool,
    pub failure_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotView {
    pub slot: database::queries::schedules::SlotRow,
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub schedule_public_id: Option<database::types::Uuidv7>,
    pub schedule_time_zone: Option<database::types::IanaTimeZone>,
    pub run: Option<SlotRunView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotDetail {
    pub slot: SlotView,
    pub schedule: Option<ScheduleView>,
    pub run: Option<Box<database::queries::runs::RunRow>>,
    pub jobs: Vec<database::queries::runs::JobRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictingSlot {
    pub public_id: Option<database::types::Uuidv7>,
    pub window: scheduler::TimeWindow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotConflict {
    pub capacity_unit: Option<database::types::CapacityUnitId>,
    pub conflicting_slot: Option<ConflictingSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotRangeError {
    NonPositive,
    ExceedsMax,
}

impl std::fmt::Display for SlotRangeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonPositive => {
                formatter.write_str("range_end must be strictly after range_start")
            },
            Self::ExceedsMax => formatter.write_str("date range must not exceed 90 days"),
        }
    }
}

impl std::error::Error for SlotRangeError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotRange {
    start: time::OffsetDateTime,
    end: time::OffsetDateTime,
}

impl SlotRange {
    pub fn new(
        start: time::OffsetDateTime,
        end: time::OffsetDateTime,
    ) -> Result<Self, SlotRangeError> {
        if end <= start {
            return Err(SlotRangeError::NonPositive);
        }
        if end - start > LIST_SLOTS_RANGE_MAX {
            return Err(SlotRangeError::ExceedsMax);
        }
        assert!(end > start);
        assert!(end - start <= LIST_SLOTS_RANGE_MAX);
        Ok(Self { start, end })
    }

    #[must_use]
    pub const fn start(self) -> time::OffsetDateTime {
        self.start
    }

    #[must_use]
    pub const fn end(self) -> time::OffsetDateTime {
        self.end
    }
}

impl std::fmt::Display for SlotConflict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.capacity_unit {
            Some(unit) => {
                let name = unit.as_str();
                write!(formatter, "capacity unit {name} already has an overlapping slot")
            },
            None => write!(formatter, "capacity unit already has an overlapping slot"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleKindRequest {
    Fuzz,
    Mutation { shard_count: Option<database::types::MutationShardCount> },
}

#[derive(Debug, Clone)]
pub struct CreateScheduleRequest {
    pub project_public_id: database::types::Uuidv7,
    pub kind: ScheduleKindRequest,
    pub capacity_unit: database::types::CapacityUnitId,
    pub days_of_week: database::types::DaysOfWeekMask,
    pub start_minute_of_day: database::types::MinuteOfDay,
    pub time_zone: database::types::IanaTimeZone,
    pub duration_seconds: database::types::ScheduleDurationSeconds,
    pub enabled: bool,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateScheduleOutcome {
    Created { schedule: ScheduleView, materialized_slots: Vec<SlotView> },
    ProjectNotFound,
    ProjectDisabled,
    InvalidTimeZone,
    TargetExceedsBatchLane(String),
    Conflict(SlotConflict),
}

#[derive(Debug, Clone)]
pub struct UpdateScheduleRequest {
    pub public_id: database::types::Uuidv7,
    pub kind: ScheduleKindRequest,
    pub capacity_unit: database::types::CapacityUnitId,
    pub days_of_week: database::types::DaysOfWeekMask,
    pub start_minute_of_day: database::types::MinuteOfDay,
    pub time_zone: database::types::IanaTimeZone,
    pub duration_seconds: database::types::ScheduleDurationSeconds,
    pub enabled: bool,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateScheduleOutcome {
    Updated { schedule: ScheduleView, materialized_slots: Vec<SlotView> },
    NotFound,
    ProjectDisabled,
    InvalidTimeZone,
    TargetExceedsBatchLane(String),
    Conflict(SlotConflict),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetScheduleEnabledOutcome {
    Updated(ScheduleView),
    NotFound,
    ProjectDisabled,
    TargetExceedsBatchLane(String),
    Conflict(SlotConflict),
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleToggleSlots {
    Enabled { materialized_count: u16 },
    Disabled { removed_future_count: u16 },
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SetScheduleEnabledTxOutcome {
    Updated { schedule: Box<ScheduleView>, slots: ScheduleToggleSlots },
    NotFound,
    ProjectDisabled,
    TargetExceedsBatchLane(String),
    Conflict(SlotConflict),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListSchedulesOutcome {
    Listed(Vec<ScheduleView>),
    ProjectNotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetScheduleOutcome {
    Found(ScheduleView),
    NotFound,
}

#[derive(Debug, Clone)]
pub struct ListSlotsRequest {
    pub range: SlotRange,
    pub project_public_id: Option<database::types::Uuidv7>,
    pub capacity_unit: Option<database::types::CapacityUnitId>,
    pub exclude_cancelled: bool,
    pub limit: std::num::NonZeroU16,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListSlotsOutcome {
    Listed(Vec<SlotView>),
    ProjectNotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetSlotOutcome {
    Found(Box<SlotDetail>),
    NotFound,
}

#[derive(Debug, Clone)]
pub struct BookSlotRequest {
    pub project_public_id: database::types::Uuidv7,
    pub kind: database::types::BatchKind,
    pub capacity_unit: database::types::CapacityUnitId,
    pub starts_at: time::OffsetDateTime,
    pub ends_at: time::OffsetDateTime,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookSlotOutcome {
    Booked(Box<SlotView>),
    ProjectNotFound,
    ProjectDisabled,
    InvalidWindow(scheduler::TimeWindowError),
    WindowInPast,
    TargetExceedsBatchLane(String),
    Conflict(SlotConflict),
}

#[derive(Debug, Clone)]
pub struct UpdateSlotRequest {
    pub public_id: database::types::Uuidv7,
    pub kind: database::types::BatchKind,
    pub capacity_unit: database::types::CapacityUnitId,
    pub starts_at: time::OffsetDateTime,
    pub ends_at: time::OffsetDateTime,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateSlotOutcome {
    Updated(Box<SlotView>),
    NotFound,
    NotScheduled(database::types::SlotStatus),
    InvalidWindow(scheduler::TimeWindowError),
    WindowInPast,
    TargetExceedsBatchLane(String),
    Conflict(SlotConflict),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelSlotOutcome {
    Cancelled(Box<SlotView>),
    AlreadyTerminal(Box<SlotView>),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartSlotNowOutcome {
    Started {
        slot: Box<SlotView>,
        run: Box<database::queries::runs::RunRow>,
        jobs: Vec<database::queries::runs::JobRow>,
    },
    NotFound,
    NotScheduled(database::types::SlotStatus),
    WindowEnded,
    ProjectDisabled,
    NoEnabledTargets,
    Conflict(SlotConflict),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ScheduleTickOutcome {
    pub(crate) materialized: usize,
    pub(crate) slots_started: usize,
    pub(crate) idle_started: usize,
    pub(crate) slots_completed: usize,
    pub(crate) slots_missed: usize,
    pub(crate) moved_to_stopping: usize,
    pub(crate) preempted: usize,
    pub(crate) preempted_jobs: Vec<database::queries::runs::PreemptedJob>,
}

const fn to_scheduler_kind(kind: database::types::BatchKind) -> scheduler::TestKind {
    match kind {
        database::types::BatchKind::Fuzz => scheduler::TestKind::Fuzz,
        database::types::BatchKind::Mutation => scheduler::TestKind::Mutation,
    }
}

fn to_scheduler_unit(unit: &database::types::CapacityUnitId) -> scheduler::CapacityUnitId {
    scheduler::CapacityUnitId::new(unit.as_str().to_owned())
        .unwrap_or_else(|error| unreachable!("validated CapacityUnitId always converts: {error}"))
}

fn to_scheduler_slot(row: &database::queries::schedules::SlotRow) -> scheduler::BookedSlot {
    let window = scheduler::TimeWindow::new(row.starts_at, row.ends_at)
        .unwrap_or_else(|error| unreachable!("stored slot window is valid: {error}"));
    let status = match row.status {
        database::types::SlotStatus::Scheduled => scheduler::SlotStatus::Scheduled,
        database::types::SlotStatus::Active => scheduler::SlotStatus::Active,
        database::types::SlotStatus::Completed => scheduler::SlotStatus::Completed,
        database::types::SlotStatus::Cancelled | database::types::SlotStatus::Missed => {
            scheduler::SlotStatus::Cancelled
        },
    };
    scheduler::BookedSlot {
        id: scheduler::SlotId::new(*row.id),
        capacity_unit_id: to_scheduler_unit(&row.capacity_unit),
        project_id: scheduler::ProjectId::new(*row.project_id),
        kind: to_scheduler_kind(row.kind),
        window,
        status,
    }
}

fn conflict_from_scheduler(
    capacity_unit: &database::types::CapacityUnitId,
    conflict: &scheduler::BookingConflict,
    rows: &[database::queries::schedules::SlotRow],
) -> SlotConflict {
    let matched = rows.iter().find(|row| *row.id == conflict.conflicting_slot_id.get());
    SlotConflict {
        capacity_unit: Some(capacity_unit.clone()),
        conflicting_slot: Some(ConflictingSlot {
            public_id: matched.map(|row| row.public_id),
            window: conflict.conflicting_window,
        }),
    }
}

pub(crate) fn conflict_without_details(
    capacity_unit: Option<&database::types::CapacityUnitId>,
) -> SlotConflict {
    SlotConflict { capacity_unit: capacity_unit.cloned(), conflicting_slot: None }
}

fn build_candidate_dates(
    today: time::Date,
    days_of_week: database::types::DaysOfWeekMask,
    horizon_days: usize,
) -> Vec<time::Date> {
    let total_days = horizon_days + 2;
    let mut dates = Vec::with_capacity(total_days);
    let mut cursor = today.previous_day().unwrap_or(today);
    for _ in 0..total_days {
        if days_of_week.contains(cursor.weekday()) {
            dates.push(cursor);
        }
        let Some(next) = cursor.next_day() else {
            break;
        };
        cursor = next;
    }
    assert!(dates.len() <= database::queries::schedules::MATERIALIZE_DATES_MAX);
    dates
}

struct PlannedOccurrence {
    schedule_date: time::Date,
    starts_at: time::OffsetDateTime,
    ends_at: time::OffsetDateTime,
}

async fn plan_schedule_occurrences_for_dates(
    connection: &mut database::ReadConnection<'_>,
    now: time::OffsetDateTime,
    candidate_dates: &[time::Date],
    start_minute_of_day: database::types::MinuteOfDay,
    time_zone: &database::types::IanaTimeZone,
    duration_seconds: database::types::ScheduleDurationSeconds,
    existing_dates: &std::collections::BTreeSet<time::Date>,
) -> Result<Vec<PlannedOccurrence>, database::Error> {
    assert!(candidate_dates.len() <= database::queries::schedules::MATERIALIZE_DATES_MAX);
    let missing_dates: Vec<time::Date> =
        candidate_dates.iter().copied().filter(|date| !existing_dates.contains(date)).collect();
    if missing_dates.is_empty() {
        return Ok(Vec::new());
    }
    let starts = database::queries::schedules::schedule_starts_for_dates(
        connection,
        &missing_dates,
        start_minute_of_day,
        time_zone,
    )
    .await?;
    assert_eq!(starts.len(), missing_dates.len());
    let duration = duration_seconds.as_duration();
    let mut planned = Vec::with_capacity(missing_dates.len());
    for (schedule_date, starts_at) in missing_dates.into_iter().zip(starts) {
        let ends_at = starts_at + duration;
        if ends_at > now {
            planned.push(PlannedOccurrence { schedule_date, starts_at, ends_at });
        }
    }
    Ok(planned)
}

async fn check_planned_occurrences_conflicts(
    connection: &mut database::ReadConnection<'_>,
    capacity_unit: &database::types::CapacityUnitId,
    planned: &[PlannedOccurrence],
    exclude_deletable_schedule: Option<(database::types::ScheduleId, time::OffsetDateTime)>,
) -> Result<Result<(), SlotConflict>, database::Error> {
    assert!(planned.len() <= database::queries::schedules::MATERIALIZE_DATES_MAX);
    let mut booked: Vec<scheduler::BookedSlot> = Vec::with_capacity(planned.len() + 1);
    let sched_unit = to_scheduler_unit(capacity_unit);
    for (index, item) in planned.iter().enumerate() {
        let existing_conflict = database::queries::schedules::find_first_overlapping_holding_slot(
            connection,
            capacity_unit,
            item.starts_at,
            item.ends_at,
            None,
            exclude_deletable_schedule,
        )
        .await?;
        let existing_rows: Vec<database::queries::schedules::SlotRow> =
            existing_conflict.into_iter().collect();
        let mut check_slots = booked.clone();
        check_slots.extend(existing_rows.iter().map(to_scheduler_slot));
        let window = scheduler::TimeWindow::new(item.starts_at, item.ends_at)
            .unwrap_or_else(|error| unreachable!("planned schedule window is valid: {error}"));
        let candidate = scheduler::BookingCandidate::new(sched_unit.clone(), window);
        if let Err(conflict) = scheduler::can_book(&check_slots, &candidate) {
            return Ok(Err(conflict_from_scheduler(capacity_unit, &conflict, &existing_rows)));
        }
        let synthetic_id = -(i64::try_from(index)
            .unwrap_or_else(|_| unreachable!("bounded by MATERIALIZE_DATES_MAX"))
            + 1);
        booked.push(scheduler::BookedSlot {
            id: scheduler::SlotId::new(synthetic_id),
            capacity_unit_id: sched_unit.clone(),
            project_id: scheduler::ProjectId::new(0),
            kind: scheduler::TestKind::Fuzz,
            window,
            status: scheduler::SlotStatus::Scheduled,
        });
    }
    Ok(Ok(()))
}

async fn enrich_slot_views(
    connection: &mut database::ReadConnection<'_>,
    slots: Vec<database::queries::schedules::SlotRow>,
) -> Result<Vec<SlotView>, database::Error> {
    if slots.is_empty() {
        return Ok(Vec::new());
    }
    let project_ids: Vec<database::types::ProjectId> = slots
        .iter()
        .map(|slot| slot.project_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let projects: std::collections::BTreeMap<
        database::types::ProjectId,
        database::queries::projects::ProjectSummaryRow,
    > = database::queries::projects::get_summaries_by_ids(connection, &project_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();

    let schedule_ids: Vec<database::types::ScheduleId> = slots
        .iter()
        .filter_map(|slot| slot.schedule_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let schedules: std::collections::BTreeMap<
        database::types::ScheduleId,
        database::queries::schedules::ScheduleRow,
    > = database::queries::schedules::list_schedules_by_ids(connection, &schedule_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();

    let run_ids: Vec<database::types::RunId> = slots
        .iter()
        .filter_map(|slot| slot.run_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let runs: std::collections::BTreeMap<database::types::RunId, database::queries::runs::RunRow> =
        database::queries::schedules::list_runs_by_ids(connection, &run_ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect();
    let crashed_runs =
        database::queries::schedules::list_crashed_run_ids(connection, &run_ids).await?;
    let mut failure_reasons =
        database::queries::schedules::list_run_failure_reasons(connection, &runs).await?;

    let mut views = Vec::with_capacity(slots.len());
    for slot in slots {
        let Some(project) = projects.get(&slot.project_id) else {
            unreachable!("slots.project_id references an existing project");
        };
        let (schedule_public_id, schedule_time_zone) = match slot.schedule_id {
            Some(schedule_id) => {
                let Some(schedule) = schedules.get(&schedule_id) else {
                    unreachable!("slots.schedule_id references an existing schedule");
                };
                (Some(schedule.public_id), Some(schedule.time_zone.clone()))
            },
            None => (None, None),
        };
        let run = slot.run_id.map(|run_id| {
            let Some(run) = runs.get(&run_id) else {
                unreachable!("slots.run_id references an existing run");
            };
            SlotRunView {
                public_id: run.public_id,
                state: run.state,
                has_crashed_job: crashed_runs.contains(&run_id),
                failure_reason: failure_reasons.remove(&run_id),
            }
        });
        views.push(SlotView {
            slot,
            project_public_id: project.public_id,
            project_slug: project.slug.clone(),
            schedule_public_id,
            schedule_time_zone,
            run,
        });
    }
    Ok(views)
}

fn build_shard_coverage(
    schedule: &database::queries::schedules::ScheduleRow,
    recent_shards: &[database::types::MutationShardIndex],
) -> Option<Box<ShardCycleCoverage>> {
    let shard = schedule.mutation_shard()?;
    let shard_count = shard.count();
    let next_shard = shard.index();
    let max_slots = usize::try_from(shard_count.get())
        .unwrap_or_else(|_| unreachable!("MutationShardCount is positive"));
    assert!(recent_shards.len() <= max_slots);
    for &index in recent_shards {
        assert!(index.get() < shard_count.get());
    }
    let recent_slots_count = u16::try_from(recent_shards.len())
        .unwrap_or_else(|_| unreachable!("bounded by MUTATION_SHARD_COUNT_MAX"));
    let covered_shards: Vec<database::types::MutationShardIndex> = recent_shards
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    assert!(covered_shards.len() <= usize::from(recent_slots_count));
    assert!(usize::from(recent_slots_count) <= max_slots);
    Some(Box::new(ShardCycleCoverage {
        shard_count,
        next_shard,
        recent_slots_count,
        covered_shards,
    }))
}

async fn enrich_schedule_views(
    connection: &mut database::ReadConnection<'_>,
    schedules: Vec<database::queries::schedules::ScheduleRow>,
) -> Result<Vec<ScheduleView>, database::Error> {
    if schedules.is_empty() {
        return Ok(Vec::new());
    }
    let project_ids: Vec<database::types::ProjectId> = schedules
        .iter()
        .map(|item| item.project_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let projects: std::collections::BTreeMap<
        database::types::ProjectId,
        database::queries::projects::ProjectSummaryRow,
    > = database::queries::projects::get_summaries_by_ids(connection, &project_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let mutation_schedule_ids: Vec<database::types::ScheduleId> = schedules
        .iter()
        .filter(|item| item.mutation_shard().is_some())
        .map(|item| item.id)
        .collect();
    let recent_by_schedule = database::queries::schedules::list_recent_shards_for_schedules(
        connection,
        &mutation_schedule_ids,
    )
    .await?;
    let all_schedule_ids: Vec<database::types::ScheduleId> =
        schedules.iter().map(|item| item.id).collect();
    let mut last_runs =
        database::queries::schedules::list_last_runs_for_schedules(connection, &all_schedule_ids)
            .await?;
    let mut views = Vec::with_capacity(schedules.len());
    for schedule in schedules {
        let Some(project) = projects.get(&schedule.project_id) else {
            unreachable!("schedules.project_id references an existing project");
        };
        let recent = recent_by_schedule.get(&schedule.id).map_or(&[][..], Vec::as_slice);
        let shard_coverage = build_shard_coverage(&schedule, recent);
        let last_run = last_runs.remove(&schedule.id).map(Box::new);
        views.push(ScheduleView {
            schedule,
            project_public_id: project.public_id,
            project_slug: project.slug.clone(),
            shard_coverage,
            last_run,
        });
    }
    Ok(views)
}

pub async fn list_schedules(
    pool: &database::Pool,
    project_public_id: Option<database::types::Uuidv7>,
    include_disabled: bool,
    limit: std::num::NonZeroU16,
) -> Result<ListSchedulesOutcome, database::Error> {
    pool.read(async move |connection| {
        let filter_project = match project_public_id {
            None => None,
            Some(public_id) => {
                let Some(project) =
                    database::queries::projects::get_by_public_id(connection, public_id).await?
                else {
                    return Ok(ListSchedulesOutcome::ProjectNotFound);
                };
                Some(project)
            },
        };
        let rows = database::queries::schedules::list_schedules(
            connection,
            filter_project.as_ref().map(|project| project.id),
            include_disabled,
            limit,
        )
        .await?;
        let views = enrich_schedule_views(connection, rows).await?;
        Ok(ListSchedulesOutcome::Listed(views))
    })
    .await
}

pub async fn get_schedule(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<GetScheduleOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(row) =
            database::queries::schedules::get_schedule_by_public_id(connection, public_id).await?
        else {
            return Ok(GetScheduleOutcome::NotFound);
        };
        let mut views = enrich_schedule_views(connection, vec![row]).await?;
        let view = views.pop().unwrap_or_else(|| unreachable!("one row produces one view"));
        Ok(GetScheduleOutcome::Found(view))
    })
    .await
}

pub(crate) async fn create_schedule_in_tx(
    connection: &mut database::WriteConnection<'_>,
    request: &CreateScheduleRequest,
) -> Result<CreateScheduleOutcome, database::Error> {
    let batch = match request.kind {
        ScheduleKindRequest::Fuzz => database::queries::schedules::ScheduleBatch::Fuzz,
        ScheduleKindRequest::Mutation { shard_count } => {
            let count = shard_count.unwrap_or(database::types::MutationShardCount::DEFAULT);
            database::queries::schedules::ScheduleBatch::Mutation(
                database::types::MutationShard::initial(count),
            )
        },
    };
    let now = connection.now().get();
    let Some(project) =
        database::queries::projects::get_by_public_id(connection, request.project_public_id)
            .await?
    else {
        return Ok(CreateScheduleOutcome::ProjectNotFound);
    };
    if !project.enabled {
        return Ok(CreateScheduleOutcome::ProjectDisabled);
    }
    if !database::queries::schedules::is_valid_time_zone(connection, &request.time_zone).await? {
        return Ok(CreateScheduleOutcome::InvalidTimeZone);
    }
    if let Some(reason) = crate::batch::check_targets_fit_capacity_unit(
        connection,
        project.id,
        batch.kind(),
        &request.capacity_unit,
    )
    .await?
    {
        return Ok(CreateScheduleOutcome::TargetExceedsBatchLane(reason));
    }

    let planned = if request.enabled {
        let today = database::queries::schedules::local_date_in_time_zone(
            connection,
            now,
            &request.time_zone,
        )
        .await?;
        let candidate_dates =
            build_candidate_dates(today, request.days_of_week, MATERIALIZE_HORIZON_DAYS);
        let empty_dates = std::collections::BTreeSet::new();
        let planned = plan_schedule_occurrences_for_dates(
            connection,
            now,
            &candidate_dates,
            request.start_minute_of_day,
            &request.time_zone,
            request.duration_seconds,
            &empty_dates,
        )
        .await?;
        if let Err(conflict) =
            check_planned_occurrences_conflicts(connection, &request.capacity_unit, &planned, None)
                .await?
        {
            return Ok(CreateScheduleOutcome::Conflict(conflict));
        }
        planned
    } else {
        Vec::new()
    };

    let new_schedule = database::queries::schedules::NewSchedule {
        project_id: project.id,
        batch,
        capacity_unit: request.capacity_unit.clone(),
        days_of_week: request.days_of_week,
        start_minute_of_day: request.start_minute_of_day,
        time_zone: request.time_zone.clone(),
        duration_seconds: request.duration_seconds,
        enabled: request.enabled,
    };
    let schedule = database::queries::schedules::insert_schedule(connection, &new_schedule).await?;
    let mut materialized = Vec::with_capacity(planned.len());
    for occurrence in planned {
        let slot = database::queries::schedules::insert_slot(
            connection,
            &database::queries::schedules::NewSlot {
                origin: database::queries::schedules::SlotOrigin::Schedule {
                    schedule_id: schedule.id,
                    schedule_date: occurrence.schedule_date,
                },
                project_id: project.id,
                kind: schedule.kind,
                capacity_unit: schedule.capacity_unit.clone(),
                starts_at: occurrence.starts_at,
                ends_at: occurrence.ends_at,
            },
        )
        .await?;
        materialized.push(slot);
    }
    let materialized_slots = enrich_slot_views(connection, materialized).await?;
    let shard_coverage = build_shard_coverage(&schedule, &[]);
    Ok(CreateScheduleOutcome::Created {
        schedule: ScheduleView {
            schedule,
            project_public_id: project.public_id,
            project_slug: project.slug,
            shard_coverage,
            last_run: None,
        },
        materialized_slots,
    })
}

pub async fn create_schedule(
    pool: &database::Pool,
    request: CreateScheduleRequest,
) -> Result<CreateScheduleOutcome, database::Error> {
    let capacity_unit_for_err = request.capacity_unit.clone();
    let result =
        pool.write(async move |connection| create_schedule_in_tx(connection, &request).await).await;
    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) if database::queries::schedules::is_slots_conflict(&error) => Ok(
            CreateScheduleOutcome::Conflict(conflict_without_details(Some(&capacity_unit_for_err))),
        ),
        Err(error) => Err(error),
    }
}

pub async fn update_schedule(
    pool: &database::Pool,
    request: UpdateScheduleRequest,
) -> Result<UpdateScheduleOutcome, database::Error> {
    let capacity_unit_for_err = request.capacity_unit.clone();
    let result = pool
        .write(async move |connection| {
            let now = connection.now().get();
            let Some(existing_schedule) = database::queries::schedules::get_schedule_by_public_id(
                connection,
                request.public_id,
            )
            .await?
            else {
                return Ok(UpdateScheduleOutcome::NotFound);
            };
            if !database::queries::schedules::is_valid_time_zone(connection, &request.time_zone)
                .await?
            {
                return Ok(UpdateScheduleOutcome::InvalidTimeZone);
            }

            let Some(project) =
                database::queries::projects::get_by_id(connection, existing_schedule.project_id)
                    .await?
            else {
                unreachable!("schedules.project_id references an existing project");
            };
            if request.enabled {
                if !project.enabled {
                    return Ok(UpdateScheduleOutcome::ProjectDisabled);
                }
                let next_kind = match request.kind {
                    ScheduleKindRequest::Fuzz => database::types::BatchKind::Fuzz,
                    ScheduleKindRequest::Mutation { .. } => database::types::BatchKind::Mutation,
                };
                if let Some(reason) = crate::batch::check_targets_fit_capacity_unit(
                    connection,
                    project.id,
                    next_kind,
                    &request.capacity_unit,
                )
                .await?
                {
                    return Ok(UpdateScheduleOutcome::TargetExceedsBatchLane(reason));
                }
            }

            let planned = if request.enabled {
                let today = database::queries::schedules::local_date_in_time_zone(
                    connection,
                    now,
                    &request.time_zone,
                )
                .await?;
                let candidate_dates =
                    build_candidate_dates(today, request.days_of_week, MATERIALIZE_HORIZON_DAYS);
                let kept_dates = database::queries::schedules::list_non_deletable_schedule_dates(
                    connection,
                    existing_schedule.id,
                    &candidate_dates,
                    now,
                )
                .await?;
                let planned = plan_schedule_occurrences_for_dates(
                    connection,
                    now,
                    &candidate_dates,
                    request.start_minute_of_day,
                    &request.time_zone,
                    request.duration_seconds,
                    &kept_dates,
                )
                .await?;
                if let Err(conflict) = check_planned_occurrences_conflicts(
                    connection,
                    &request.capacity_unit,
                    &planned,
                    Some((existing_schedule.id, now)),
                )
                .await?
                {
                    return Ok(UpdateScheduleOutcome::Conflict(conflict));
                }
                planned
            } else {
                Vec::new()
            };

            let deleted = database::queries::schedules::delete_untouched_future_schedule_slots(
                connection,
                existing_schedule.id,
                now,
            )
            .await?;
            tracing::debug!(
                schedule_id = *existing_schedule.id,
                deleted,
                "removed untouched future schedule slots before schedule update",
            );

            let batch = match request.kind {
                ScheduleKindRequest::Fuzz => database::queries::schedules::ScheduleBatch::Fuzz,
                ScheduleKindRequest::Mutation { shard_count } => {
                    let existing_shard = existing_schedule.mutation_shard();
                    let next_state = match (existing_shard, shard_count) {
                        (Some(existing), None) => existing,
                        (Some(existing), Some(requested)) if existing.count() == requested => {
                            existing
                        },
                        (_, requested) => database::types::MutationShard::initial(
                            requested.unwrap_or(database::types::MutationShardCount::DEFAULT),
                        ),
                    };
                    database::queries::schedules::ScheduleBatch::Mutation(next_state)
                },
            };

            let updated_schedule = database::queries::schedules::update_schedule(
                connection,
                existing_schedule.id,
                &database::queries::schedules::UpdateScheduleInput {
                    batch,
                    capacity_unit: request.capacity_unit.clone(),
                    days_of_week: request.days_of_week,
                    start_minute_of_day: request.start_minute_of_day,
                    time_zone: request.time_zone.clone(),
                    duration_seconds: request.duration_seconds,
                    enabled: request.enabled,
                },
            )
            .await?;

            let mut materialized = Vec::with_capacity(planned.len());
            for occurrence in planned {
                let slot = database::queries::schedules::insert_slot(
                    connection,
                    &database::queries::schedules::NewSlot {
                        origin: database::queries::schedules::SlotOrigin::Schedule {
                            schedule_id: updated_schedule.id,
                            schedule_date: occurrence.schedule_date,
                        },
                        project_id: project.id,
                        kind: updated_schedule.kind,
                        capacity_unit: updated_schedule.capacity_unit.clone(),
                        starts_at: occurrence.starts_at,
                        ends_at: occurrence.ends_at,
                    },
                )
                .await?;
                materialized.push(slot);
            }
            let materialized_slots = enrich_slot_views(connection, materialized).await?;
            let mut schedule_views =
                enrich_schedule_views(connection, vec![updated_schedule]).await?;
            let schedule = schedule_views
                .pop()
                .unwrap_or_else(|| unreachable!("one schedule row produces one view"));
            Ok(UpdateScheduleOutcome::Updated { schedule, materialized_slots })
        })
        .await;
    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) if database::queries::schedules::is_slots_conflict(&error) => Ok(
            UpdateScheduleOutcome::Conflict(conflict_without_details(Some(&capacity_unit_for_err))),
        ),
        Err(error) => Err(error),
    }
}

pub(crate) async fn set_schedule_enabled_in_tx(
    connection: &mut database::WriteConnection<'_>,
    public_id: database::types::Uuidv7,
    enabled: bool,
) -> Result<SetScheduleEnabledTxOutcome, database::Error> {
    let now = connection.now().get();
    let Some(existing) =
        database::queries::schedules::get_schedule_by_public_id(connection, public_id).await?
    else {
        return Ok(SetScheduleEnabledTxOutcome::NotFound);
    };
    let Some(project) =
        database::queries::projects::get_by_id(connection, existing.project_id).await?
    else {
        unreachable!("schedules.project_id references an existing project");
    };

    let (updated, slots) = if enabled {
        if !project.enabled {
            return Ok(SetScheduleEnabledTxOutcome::ProjectDisabled);
        }
        if let Some(reason) = crate::batch::check_targets_fit_capacity_unit(
            connection,
            project.id,
            existing.kind,
            &existing.capacity_unit,
        )
        .await?
        {
            return Ok(SetScheduleEnabledTxOutcome::TargetExceedsBatchLane(reason));
        }

        let today = database::queries::schedules::local_date_in_time_zone(
            connection,
            now,
            &existing.time_zone,
        )
        .await?;
        let candidate_dates =
            build_candidate_dates(today, existing.days_of_week, MATERIALIZE_HORIZON_DAYS);
        let existing_dates = database::queries::schedules::list_existing_schedule_dates(
            connection,
            existing.id,
            &candidate_dates,
        )
        .await?;
        let planned = plan_schedule_occurrences_for_dates(
            connection,
            now,
            &candidate_dates,
            existing.start_minute_of_day,
            &existing.time_zone,
            existing.duration_seconds,
            &existing_dates,
        )
        .await?;
        if let Err(conflict) =
            check_planned_occurrences_conflicts(connection, &existing.capacity_unit, &planned, None)
                .await?
        {
            return Ok(SetScheduleEnabledTxOutcome::Conflict(conflict));
        }
        assert!(planned.len() <= database::queries::schedules::MATERIALIZE_DATES_MAX);
        let materialized_count = u16::try_from(planned.len())
            .unwrap_or_else(|_| unreachable!("bounded by MATERIALIZE_DATES_MAX"));

        let updated =
            database::queries::schedules::set_schedule_enabled(connection, existing.id, true)
                .await?;
        assert_eq!(updated.id, existing.id);
        assert!(updated.enabled);
        for occurrence in planned {
            drop(
                database::queries::schedules::insert_slot(
                    connection,
                    &database::queries::schedules::NewSlot {
                        origin: database::queries::schedules::SlotOrigin::Schedule {
                            schedule_id: updated.id,
                            schedule_date: occurrence.schedule_date,
                        },
                        project_id: project.id,
                        kind: updated.kind,
                        capacity_unit: updated.capacity_unit.clone(),
                        starts_at: occurrence.starts_at,
                        ends_at: occurrence.ends_at,
                    },
                )
                .await?,
            );
        }
        (updated, ScheduleToggleSlots::Enabled { materialized_count })
    } else {
        let deleted = database::queries::schedules::delete_untouched_future_schedule_slots(
            connection,
            existing.id,
            now,
        )
        .await?;
        assert!(deleted <= usize::from(database::queries::schedules::DELETE_SCHEDULE_SLOTS_MAX));
        let removed_future_count = u16::try_from(deleted)
            .unwrap_or_else(|_| unreachable!("bounded by DELETE_SCHEDULE_SLOTS_MAX"));
        tracing::debug!(
            schedule_id = *existing.id,
            deleted,
            "removed untouched future schedule slots while disabling schedule",
        );
        let updated =
            database::queries::schedules::set_schedule_enabled(connection, existing.id, false)
                .await?;
        assert_eq!(updated.id, existing.id);
        assert!(!updated.enabled);
        (updated, ScheduleToggleSlots::Disabled { removed_future_count })
    };

    let mut schedule_views = enrich_schedule_views(connection, vec![updated]).await?;
    let view =
        schedule_views.pop().unwrap_or_else(|| unreachable!("one schedule row produces one view"));
    assert_eq!(view.schedule.enabled, enabled);
    Ok(SetScheduleEnabledTxOutcome::Updated { schedule: Box::new(view), slots })
}

pub async fn set_schedule_enabled(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    enabled: bool,
) -> Result<SetScheduleEnabledOutcome, database::Error> {
    let result = pool
        .write(async move |connection| {
            set_schedule_enabled_in_tx(connection, public_id, enabled).await
        })
        .await;
    match result {
        Ok(SetScheduleEnabledTxOutcome::Updated { schedule, .. }) => {
            Ok(SetScheduleEnabledOutcome::Updated(*schedule))
        },
        Ok(SetScheduleEnabledTxOutcome::NotFound) => Ok(SetScheduleEnabledOutcome::NotFound),
        Ok(SetScheduleEnabledTxOutcome::ProjectDisabled) => {
            Ok(SetScheduleEnabledOutcome::ProjectDisabled)
        },
        Ok(SetScheduleEnabledTxOutcome::TargetExceedsBatchLane(reason)) => {
            Ok(SetScheduleEnabledOutcome::TargetExceedsBatchLane(reason))
        },
        Ok(SetScheduleEnabledTxOutcome::Conflict(conflict)) => {
            Ok(SetScheduleEnabledOutcome::Conflict(conflict))
        },
        Err(error) if database::queries::schedules::is_slots_conflict(&error) => {
            Ok(SetScheduleEnabledOutcome::Conflict(conflict_without_details(None)))
        },
        Err(error) => Err(error),
    }
}

pub async fn list_slots(
    pool: &database::Pool,
    request: ListSlotsRequest,
) -> Result<ListSlotsOutcome, database::Error> {
    pool.read(async move |connection| {
        let filter_project = match request.project_public_id {
            None => None,
            Some(public_id) => {
                let Some(project) =
                    database::queries::projects::get_by_public_id(connection, public_id).await?
                else {
                    return Ok(ListSlotsOutcome::ProjectNotFound);
                };
                Some(project)
            },
        };
        let rows = database::queries::schedules::list_slots_in_range(
            connection,
            request.range.start(),
            request.range.end(),
            filter_project.as_ref().map(|project| project.id),
            request.capacity_unit.as_ref(),
            request.exclude_cancelled,
            request.limit,
        )
        .await?;
        let views = enrich_slot_views(connection, rows).await?;
        Ok(ListSlotsOutcome::Listed(views))
    })
    .await
}

pub async fn get_slot(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<GetSlotOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(slot_row) =
            database::queries::schedules::get_slot_by_public_id(connection, public_id).await?
        else {
            return Ok(GetSlotOutcome::NotFound);
        };
        let schedule_id = slot_row.schedule_id;
        let run_id = slot_row.run_id;
        let mut views = enrich_slot_views(connection, vec![slot_row]).await?;
        let slot = views.pop().unwrap_or_else(|| unreachable!("one slot produces one view"));
        let schedule = match schedule_id {
            Some(id) => {
                let row = database::queries::schedules::get_schedule_by_id(connection, id)
                    .await?
                    .unwrap_or_else(|| unreachable!("slots.schedule_id references schedule"));
                let mut sched_views = enrich_schedule_views(connection, vec![row]).await?;
                sched_views.pop()
            },
            None => None,
        };
        let (run, jobs) = match run_id {
            Some(id) => {
                let mut runs =
                    database::queries::schedules::list_runs_by_ids(connection, &[id]).await?;
                let run = runs.pop().map(Box::new);
                let jobs = database::queries::runs::list_jobs_for_run(connection, id).await?;
                (run, jobs)
            },
            None => (None, Vec::new()),
        };
        Ok(GetSlotOutcome::Found(Box::new(SlotDetail { slot, schedule, run, jobs })))
    })
    .await
}

pub(crate) async fn book_slot_in_tx(
    connection: &mut database::WriteConnection<'_>,
    project_public_id: database::types::Uuidv7,
    kind: database::types::BatchKind,
    capacity_unit: &database::types::CapacityUnitId,
    window: scheduler::TimeWindow,
) -> Result<BookSlotOutcome, database::Error> {
    let now = connection.now().get();
    if window.ends_at() <= now {
        return Ok(BookSlotOutcome::WindowInPast);
    }
    let Some(project) =
        database::queries::projects::get_by_public_id(connection, project_public_id).await?
    else {
        return Ok(BookSlotOutcome::ProjectNotFound);
    };
    if !project.enabled {
        return Ok(BookSlotOutcome::ProjectDisabled);
    }
    if let Some(reason) =
        crate::batch::check_targets_fit_capacity_unit(connection, project.id, kind, capacity_unit)
            .await?
    {
        return Ok(BookSlotOutcome::TargetExceedsBatchLane(reason));
    }
    let existing: Vec<database::queries::schedules::SlotRow> =
        database::queries::schedules::find_first_overlapping_holding_slot(
            connection,
            capacity_unit,
            window.starts_at(),
            window.ends_at(),
            None,
            None,
        )
        .await?
        .into_iter()
        .collect();
    let booked: Vec<scheduler::BookedSlot> = existing.iter().map(to_scheduler_slot).collect();
    let candidate = scheduler::BookingCandidate::new(to_scheduler_unit(capacity_unit), window);
    if let Err(conflict) = scheduler::can_book(&booked, &candidate) {
        return Ok(BookSlotOutcome::Conflict(conflict_from_scheduler(
            capacity_unit,
            &conflict,
            &existing,
        )));
    }
    let slot = database::queries::schedules::insert_slot(
        connection,
        &database::queries::schedules::NewSlot {
            origin: database::queries::schedules::SlotOrigin::AdHoc,
            project_id: project.id,
            kind,
            capacity_unit: capacity_unit.clone(),
            starts_at: window.starts_at(),
            ends_at: window.ends_at(),
        },
    )
    .await?;
    let mut views = enrich_slot_views(connection, vec![slot]).await?;
    let view = views.pop().unwrap_or_else(|| unreachable!("one slot produces one view"));
    Ok(BookSlotOutcome::Booked(Box::new(view)))
}

pub async fn book_slot(
    pool: &database::Pool,
    request: BookSlotRequest,
) -> Result<BookSlotOutcome, database::Error> {
    let window = match scheduler::TimeWindow::new(request.starts_at, request.ends_at) {
        Ok(window) => window,
        Err(error) => return Ok(BookSlotOutcome::InvalidWindow(error)),
    };
    let capacity_unit_for_err = request.capacity_unit.clone();
    let result = pool
        .write(async move |connection| {
            book_slot_in_tx(
                connection,
                request.project_public_id,
                request.kind,
                &request.capacity_unit,
                window,
            )
            .await
        })
        .await;
    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) if database::queries::schedules::is_slots_conflict(&error) => {
            Ok(BookSlotOutcome::Conflict(conflict_without_details(Some(&capacity_unit_for_err))))
        },
        Err(error) => Err(error),
    }
}

pub async fn update_slot(
    pool: &database::Pool,
    request: UpdateSlotRequest,
) -> Result<UpdateSlotOutcome, database::Error> {
    let window = match scheduler::TimeWindow::new(request.starts_at, request.ends_at) {
        Ok(window) => window,
        Err(error) => return Ok(UpdateSlotOutcome::InvalidWindow(error)),
    };
    let capacity_unit_for_err = request.capacity_unit.clone();
    let result = pool
        .write(async move |connection| {
            let now = connection.now().get();
            if window.ends_at() <= now {
                return Ok(UpdateSlotOutcome::WindowInPast);
            }
            let Some(existing_slot) =
                database::queries::schedules::get_slot_by_public_id(connection, request.public_id)
                    .await?
            else {
                return Ok(UpdateSlotOutcome::NotFound);
            };
            if existing_slot.status != database::types::SlotStatus::Scheduled {
                return Ok(UpdateSlotOutcome::NotScheduled(existing_slot.status));
            }
            if let Some(reason) = crate::batch::check_targets_fit_capacity_unit(
                connection,
                existing_slot.project_id,
                request.kind,
                &request.capacity_unit,
            )
            .await?
            {
                return Ok(UpdateSlotOutcome::TargetExceedsBatchLane(reason));
            }
            let overlapping: Vec<database::queries::schedules::SlotRow> =
                database::queries::schedules::find_first_overlapping_holding_slot(
                    connection,
                    &request.capacity_unit,
                    window.starts_at(),
                    window.ends_at(),
                    Some(existing_slot.id),
                    None,
                )
                .await?
                .into_iter()
                .collect();
            let booked: Vec<scheduler::BookedSlot> =
                overlapping.iter().map(to_scheduler_slot).collect();
            let candidate =
                scheduler::BookingCandidate::new(to_scheduler_unit(&request.capacity_unit), window);
            if let Err(conflict) = scheduler::can_book(&booked, &candidate) {
                return Ok(UpdateSlotOutcome::Conflict(conflict_from_scheduler(
                    &request.capacity_unit,
                    &conflict,
                    &overlapping,
                )));
            }
            let Some(updated) = database::queries::schedules::update_scheduled_slot(
                connection,
                existing_slot.id,
                &database::queries::schedules::UpdateSlotInput {
                    kind: request.kind,
                    capacity_unit: request.capacity_unit.clone(),
                    starts_at: window.starts_at(),
                    ends_at: window.ends_at(),
                },
            )
            .await?
            else {
                unreachable!("scheduled slot read in serializable write always updates");
            };
            let mut views = enrich_slot_views(connection, vec![updated]).await?;
            let view = views.pop().unwrap_or_else(|| unreachable!("one slot produces one view"));
            Ok(UpdateSlotOutcome::Updated(Box::new(view)))
        })
        .await;
    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) if database::queries::schedules::is_slots_conflict(&error) => {
            Ok(UpdateSlotOutcome::Conflict(conflict_without_details(Some(&capacity_unit_for_err))))
        },
        Err(error) => Err(error),
    }
}

pub(crate) async fn cancel_slot_in_tx(
    connection: &mut database::WriteConnection<'_>,
    public_id: database::types::Uuidv7,
) -> Result<(CancelSlotOutcome, Vec<crate::metrics::TerminalJobEvent>), database::Error> {
    let Some(existing) =
        database::queries::schedules::get_slot_by_public_id(connection, public_id).await?
    else {
        return Ok((CancelSlotOutcome::NotFound, Vec::new()));
    };
    match existing.status {
        database::types::SlotStatus::Cancelled => {
            let mut views = enrich_slot_views(connection, vec![existing]).await?;
            let view = views.pop().unwrap_or_else(|| unreachable!());
            return Ok((CancelSlotOutcome::Cancelled(Box::new(view)), Vec::new()));
        },
        database::types::SlotStatus::Completed | database::types::SlotStatus::Missed => {
            let mut views = enrich_slot_views(connection, vec![existing]).await?;
            let view = views.pop().unwrap_or_else(|| unreachable!());
            return Ok((CancelSlotOutcome::AlreadyTerminal(Box::new(view)), Vec::new()));
        },
        database::types::SlotStatus::Scheduled => {},
        database::types::SlotStatus::Active => {
            if let Some(run_id) = existing.run_id {
                let runs =
                    database::queries::schedules::list_runs_by_ids(connection, &[run_id]).await?;
                let run_terminal = runs.first().is_some_and(|run| {
                    matches!(
                        run.state,
                        database::types::RunState::Succeeded
                            | database::types::RunState::Failed
                            | database::types::RunState::Cancelled
                    )
                });
                if run_terminal {
                    let completed =
                        complete_slot_and_advance_shard(connection, &existing, runs[0].state)
                            .await?
                            .unwrap_or_else(|| unreachable!());
                    let mut views = enrich_slot_views(connection, vec![completed]).await?;
                    let view = views.pop().unwrap_or_else(|| unreachable!());
                    return Ok((CancelSlotOutcome::AlreadyTerminal(Box::new(view)), Vec::new()));
                }
            }
        },
    }

    let Some(cancelled_slot) =
        database::queries::schedules::cancel_slot(connection, existing.id).await?
    else {
        unreachable!("non-terminal slot in serializable write always cancels");
    };

    let mut events = Vec::new();
    if let Some(run_id) = cancelled_slot.run_id {
        let mut runs =
            database::queries::schedules::list_runs_by_ids(connection, &[run_id]).await?;
        if let Some(run) = runs.pop()
            && let database::queries::runs::CancelRunResult::Cancelled {
                run, newly_cancelled, ..
            } = database::queries::runs::cancel_run(
                connection,
                run.public_id,
                database::types::RunCancelReason::UserRequested,
            )
            .await?
        {
            let lookups: Vec<crate::metrics::TerminalJobLookup> = newly_cancelled
                .iter()
                .map(|job| {
                    let Some(finished_at) = job.finished_at else {
                        unreachable!("cancelled job has finished_at");
                    };
                    let worker = job.worker_id.map(|worker_id| {
                        database::queries::ci_runs::TerminatedJobWorker {
                            worker_id,
                            started_at: job.started_at,
                        }
                    });
                    crate::metrics::TerminalJobLookup {
                        check_name: job.name.clone(),
                        state: database::types::TerminalJobState::Cancelled,
                        failure_cause: None,
                        retried: None,
                        worker,
                        finished_at,
                    }
                })
                .collect();
            database::queries::schedules::notify_run_changed(connection, run.id).await?;
            if !newly_cancelled.is_empty() {
                crate::notifications::enqueue_run_notifications(connection, run.id, run.project_id)
                    .await?;
            }
            events = crate::metrics::resolve_project_terminal_events(
                connection,
                run.project_id,
                &lookups,
            )
            .await?;
        }
    }

    let mut views = enrich_slot_views(connection, vec![cancelled_slot]).await?;
    let view = views.pop().unwrap_or_else(|| unreachable!());
    Ok((CancelSlotOutcome::Cancelled(Box::new(view)), events))
}

pub async fn cancel_slot(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<CancelSlotOutcome, database::Error> {
    let (outcome, events) =
        pool.write(async move |connection| cancel_slot_in_tx(connection, public_id).await).await?;
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}

#[must_use]
pub fn resolve_ref_name(
    project: &database::queries::projects::ProjectRow,
) -> database::types::GitRefName {
    let raw = if project.default_branch.starts_with("refs/") {
        (*project.default_branch).to_owned()
    } else {
        format!("refs/heads/{}", &*project.default_branch)
    };
    raw.parse::<database::types::GitRefName>().unwrap_or_else(|error| {
        tracing::warn!(
            project = %*project.slug,
            default_branch = &*project.default_branch,
            %error,
            "project default_branch is not a valid git ref; falling back to refs/heads/main",
        );
        "refs/heads/main"
            .parse::<database::types::GitRefName>()
            .unwrap_or_else(|_| unreachable!("refs/heads/main is a valid git ref"))
    })
}

fn scope_has_shard_flag(scope: &[String]) -> bool {
    scope
        .iter()
        .take_while(|arg| arg.as_str() != "--")
        .any(|arg| arg == "--shard" || arg.starts_with("--shard="))
}

fn target_supports_sharding(
    target: &database::queries::projects::TargetRow,
    project: Option<&project_config::ProjectConfig>,
) -> bool {
    let Some(project) = project else {
        return true;
    };
    project.mutation_targets().iter().find(|item| item.name() == &*target.name).is_none_or(
        |config| {
            config.tool() == project_config::MutationTool::CargoMutants
                && !scope_has_shard_flag(config.scope())
        },
    )
}

fn target_overrun_policy(
    target: &database::queries::projects::TargetRow,
    project: Option<&project_config::ProjectConfig>,
) -> Option<project_config::OverrunPolicy> {
    if target.kind != database::types::JobKind::Mutation {
        return None;
    }
    project?
        .mutation_targets()
        .iter()
        .find(|item| item.name() == &*target.name)
        .map(project_config::MutationTarget::default_overrun_policy)
}

enum StartSlotTxOutcome {
    Started {
        slot: Box<database::queries::schedules::SlotRow>,
        run: Box<database::queries::runs::RunRow>,
        jobs: Vec<database::queries::runs::JobRow>,
    },
    ProjectDisabled,
    NoEnabledTargets,
    WindowEnded,
}

async fn start_slot_run_in_tx(
    connection: &mut database::WriteConnection<'_>,
    slot: &database::queries::schedules::SlotRow,
    starts_at: time::OffsetDateTime,
    ends_at: time::OffsetDateTime,
) -> Result<StartSlotTxOutcome, database::Error> {
    let now = connection.now().get();
    let window = scheduler::TimeWindow::new(starts_at, ends_at)
        .unwrap_or_else(|error| unreachable!("validated slot window: {error}"));
    let remaining_seconds = window.remaining_seconds_at(now);
    if remaining_seconds == 0 {
        return Ok(StartSlotTxOutcome::WindowEnded);
    }

    let Some(project) = database::queries::projects::get_by_id(connection, slot.project_id).await?
    else {
        unreachable!("slots.project_id references an existing project");
    };
    if !project.enabled {
        return Ok(StartSlotTxOutcome::ProjectDisabled);
    }

    let job_kind = slot.kind.into_job_kind();
    let all_targets =
        database::queries::projects::list_targets_for_project(connection, project.id).await?;
    let enabled_targets: Vec<&database::queries::projects::TargetRow> =
        all_targets.iter().filter(|target| target.enabled && target.kind == job_kind).collect();
    if enabled_targets.is_empty() {
        return Ok(StartSlotTxOutcome::NoEnabledTargets);
    }
    assert!(enabled_targets.len() <= usize::from(database::queries::runs::JOBS_PER_RUN_MAX));

    let target_by_id: std::collections::BTreeMap<
        scheduler::TargetId,
        &database::queries::projects::TargetRow,
    > = enabled_targets
        .iter()
        .map(|target| (scheduler::TargetId::new(*target.id), *target))
        .collect();
    let scheduled_targets: Vec<(scheduler::TargetId, Option<u32>)> = match slot.kind {
        database::types::BatchKind::Fuzz => {
            let db_target_ids: Vec<database::types::TargetId> =
                enabled_targets.iter().map(|target| target.id).collect();
            let latest_runs =
                database::queries::schedules::list_latest_scheduled_fuzz_runs_for_targets(
                    connection,
                    project.id,
                    &db_target_ids,
                )
                .await?;
            let latest_by_target: std::collections::BTreeMap<
                database::types::TargetId,
                database::queries::schedules::TargetLastRun,
            > = latest_runs.into_iter().map(|entry| (entry.target_id, entry)).collect();
            let history: Vec<scheduler::FuzzTargetHistory> = target_by_id
                .values()
                .map(|target| {
                    let prior = latest_by_target.get(&target.id);
                    scheduler::FuzzTargetHistory {
                        target_id: scheduler::TargetId::new(*target.id),
                        last_run_id: prior.map(|entry| scheduler::RunId::new(*entry.run_id)),
                        last_elapsed_seconds: prior.map_or(0, |entry| entry.elapsed_seconds),
                    }
                })
                .collect();
            scheduler::order_fuzz_targets_for_slot(&history)
                .into_iter()
                .map(|target_id| (target_id, None))
                .collect()
        },
        database::types::BatchKind::Mutation => {
            let target_ids: Vec<scheduler::TargetId> = target_by_id.keys().copied().collect();
            scheduler::allocate_fuzz_slices(remaining_seconds, &target_ids)
                .into_iter()
                .map(|(target_id, slice_seconds)| (target_id, Some(slice_seconds.max(1))))
                .collect()
        },
    };
    assert_eq!(scheduled_targets.len(), enabled_targets.len());

    let parsed_config = parse_stored_project_config(&project, "starting scheduled slot");

    let ref_name = resolve_ref_name(&project);
    let head_sha =
        database::queries::schedules::resolve_project_head_sha(connection, project.id, &ref_name)
            .await?
            .unwrap_or_else(|| {
                NULL_COMMIT_HEX
                    .parse::<database::types::Commit>()
                    .unwrap_or_else(|_| unreachable!("null OID is 40 lowercase hex digits"))
            });
    let actor = SCHEDULED_ACTOR
        .parse::<database::types::GithubActor>()
        .unwrap_or_else(|_| unreachable!("static actor is valid"));
    let slot_worker_arch =
        database::queries::schedules::find_worker_arch_by_name(connection, &slot.capacity_unit)
            .await?;
    let required_arch = slot_worker_arch.unwrap_or(database::types::WorkerArch::X86_64);
    let required_labels: Vec<String> = if slot_worker_arch.is_some() {
        Vec::new()
    } else {
        project.default_labels.iter().flatten().cloned().collect()
    };
    let max_attempts = database::types::PositiveSmallint::try_from(1_i16)
        .unwrap_or_else(|_| unreachable!("1 is positive"));

    let assigned_shard = if slot.kind == database::types::BatchKind::Mutation
        && let Some(schedule_id) = slot.schedule_id
    {
        let Some(schedule) =
            database::queries::schedules::get_schedule_by_id(connection, schedule_id).await?
        else {
            unreachable!("slots.schedule_id references an existing schedule");
        };
        schedule.mutation_shard()
    } else {
        None
    };

    let run = database::queries::runs::insert_run(
        connection,
        &database::queries::runs::NewRun {
            project_id: project.id,
            trigger_event: database::types::RunTriggerEvent::Schedule,
            ref_name,
            head_sha,
            base_sha: None,
            pr_number: None,
            actor,
        },
    )
    .await?;

    let mut new_jobs = Vec::with_capacity(scheduled_targets.len());
    for (sched_target_id, slice_seconds) in scheduled_targets {
        let Some(target) = target_by_id.get(&sched_target_id) else {
            unreachable!("scheduled_targets contains only input target IDs");
        };
        let raw_name = format!("{}:{}", slot.kind.as_str(), &*target.name);
        let name = raw_name
            .parse::<database::types::JobName>()
            .unwrap_or_else(|_| unreachable!("kind:target_name is always a valid job_name"));
        let (mut base, budget_mode) = match slice_seconds {
            Some(duration_seconds) => (
                serde_json::json!({ "duration_seconds": duration_seconds }),
                crate::runs::BatchSpecBudget::DefaultFromTarget,
            ),
            None => (serde_json::json!({}), crate::runs::BatchSpecBudget::DeferredToLease),
        };
        if let Some(shard) = assigned_shard
            && target_supports_sharding(target, parsed_config.as_ref())
        {
            base["shard_index"] = serde_json::json!(shard.index().get());
            base["shard_count"] = serde_json::json!(shard.count().get());
        }
        if let Some(policy) = target_overrun_policy(target, parsed_config.as_ref()) {
            base["overrun_policy"] = serde_json::json!(policy);
        }
        let spec_json =
            crate::runs::enrich_batch_spec(&base, target, parsed_config.as_ref(), budget_mode);
        new_jobs.push(database::queries::runs::NewJob {
            run_id: run.id,
            target_id: Some(target.id),
            name,
            kind: job_kind,
            depends_on: Vec::new(),
            required_arch,
            required_labels: required_labels.clone(),
            spec_json,
            max_attempts,
        });
    }

    let jobs = database::queries::runs::insert_jobs(connection, &new_jobs).await?;
    let active_slot = database::queries::schedules::activate_slot(
        connection,
        slot.id,
        run.id,
        starts_at,
        ends_at,
        assigned_shard,
    )
    .await?;
    database::queries::schedules::notify_run_changed(connection, run.id).await?;
    Ok(StartSlotTxOutcome::Started { slot: Box::new(active_slot), run: Box::new(run), jobs })
}

pub async fn start_slot_now(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<StartSlotNowOutcome, database::Error> {
    let result = pool
        .write(async move |connection| {
            let now = connection.now().get();
            let Some(slot) =
                database::queries::schedules::get_slot_by_public_id(connection, public_id).await?
            else {
                return Ok(StartSlotNowOutcome::NotFound);
            };
            if slot.status != database::types::SlotStatus::Scheduled {
                return Ok(StartSlotNowOutcome::NotScheduled(slot.status));
            }
            if slot.ends_at <= now {
                return Ok(StartSlotNowOutcome::WindowEnded);
            }

            if let Some(active) = database::queries::schedules::get_active_slot_for_unit(
                connection,
                &slot.capacity_unit,
            )
            .await?
            {
                let Some(run_id) = active.run_id else {
                    unreachable!("active slot always has run_id");
                };
                let runs =
                    database::queries::schedules::list_runs_by_ids(connection, &[run_id]).await?;
                let Some(run) = runs.first() else {
                    unreachable!("slots.run_id references an existing run");
                };
                let run_terminal = matches!(
                    run.state,
                    database::types::RunState::Succeeded
                        | database::types::RunState::Failed
                        | database::types::RunState::Cancelled
                );
                if run_terminal {
                    let completed =
                        complete_slot_and_advance_shard(connection, &active, run.state).await?;
                    assert!(completed.is_some());
                } else {
                    let active_window =
                        scheduler::TimeWindow::new(active.starts_at, active.ends_at)
                            .unwrap_or_else(|error| {
                                unreachable!("stored slot window is valid: {error}")
                            });
                    return Ok(StartSlotNowOutcome::Conflict(SlotConflict {
                        capacity_unit: Some(slot.capacity_unit.clone()),
                        conflicting_slot: Some(ConflictingSlot {
                            public_id: Some(active.public_id),
                            window: active_window,
                        }),
                    }));
                }
            }

            let (new_starts_at, new_ends_at) = if slot.starts_at <= now {
                (slot.starts_at, slot.ends_at)
            } else {
                let duration = slot.ends_at - slot.starts_at;
                (now, now + duration)
            };

            let window = scheduler::TimeWindow::new(new_starts_at, new_ends_at)
                .unwrap_or_else(|error| unreachable!("shifted slot window is valid: {error}"));
            let overlapping: Vec<database::queries::schedules::SlotRow> =
                database::queries::schedules::find_first_overlapping_holding_slot(
                    connection,
                    &slot.capacity_unit,
                    window.starts_at(),
                    window.ends_at(),
                    Some(slot.id),
                    None,
                )
                .await?
                .into_iter()
                .collect();
            let booked: Vec<scheduler::BookedSlot> =
                overlapping.iter().map(to_scheduler_slot).collect();
            let candidate =
                scheduler::BookingCandidate::new(to_scheduler_unit(&slot.capacity_unit), window);
            if let Err(conflict) = scheduler::can_book(&booked, &candidate) {
                return Ok(StartSlotNowOutcome::Conflict(conflict_from_scheduler(
                    &slot.capacity_unit,
                    &conflict,
                    &overlapping,
                )));
            }

            match start_slot_run_in_tx(connection, &slot, new_starts_at, new_ends_at).await? {
                StartSlotTxOutcome::Started { slot: active_slot, run, jobs } => {
                    let mut views = enrich_slot_views(connection, vec![*active_slot]).await?;
                    let view =
                        views.pop().unwrap_or_else(|| unreachable!("one slot produces one view"));
                    Ok(StartSlotNowOutcome::Started { slot: Box::new(view), run, jobs })
                },
                StartSlotTxOutcome::ProjectDisabled => Ok(StartSlotNowOutcome::ProjectDisabled),
                StartSlotTxOutcome::NoEnabledTargets => Ok(StartSlotNowOutcome::NoEnabledTargets),
                StartSlotTxOutcome::WindowEnded => Ok(StartSlotNowOutcome::WindowEnded),
            }
        })
        .await;
    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) if database::queries::schedules::is_slots_conflict(&error) => {
            Ok(StartSlotNowOutcome::Conflict(conflict_without_details(None)))
        },
        Err(error) => Err(error),
    }
}

async fn materialize_enabled_schedules_in_tx(
    connection: &mut database::WriteConnection<'_>,
) -> Result<usize, database::Error> {
    let now = connection.now().get();
    let schedules = database::queries::schedules::list_enabled_schedules(connection).await?;
    let mut created_total = 0_usize;
    for schedule in schedules {
        let today = database::queries::schedules::local_date_in_time_zone(
            connection,
            now,
            &schedule.time_zone,
        )
        .await?;
        let candidate_dates =
            build_candidate_dates(today, schedule.days_of_week, MATERIALIZE_HORIZON_DAYS);
        let existing_dates = database::queries::schedules::list_existing_schedule_dates(
            connection,
            schedule.id,
            &candidate_dates,
        )
        .await?;
        let planned = plan_schedule_occurrences_for_dates(
            connection,
            now,
            &candidate_dates,
            schedule.start_minute_of_day,
            &schedule.time_zone,
            schedule.duration_seconds,
            &existing_dates,
        )
        .await?;
        let mut booked: Vec<scheduler::BookedSlot> = Vec::with_capacity(planned.len() + 1);
        let sched_unit = to_scheduler_unit(&schedule.capacity_unit);
        for occurrence in planned {
            let existing = database::queries::schedules::find_first_overlapping_holding_slot(
                connection,
                &schedule.capacity_unit,
                occurrence.starts_at,
                occurrence.ends_at,
                None,
                None,
            )
            .await?;
            let mut check_slots = booked.clone();
            if let Some(row) = existing.as_ref() {
                check_slots.push(to_scheduler_slot(row));
            }
            let window = scheduler::TimeWindow::new(occurrence.starts_at, occurrence.ends_at)
                .unwrap_or_else(|error| unreachable!("planned schedule window is valid: {error}"));
            let candidate = scheduler::BookingCandidate::new(sched_unit.clone(), window);
            if let Err(conflict) = scheduler::can_book(&check_slots, &candidate) {
                tracing::warn!(
                    schedule_id = *schedule.id,
                    schedule_date = %occurrence.schedule_date,
                    %conflict,
                    "skipping schedule occurrence that overlaps an existing slot",
                );
                continue;
            }
            let inserted = database::queries::schedules::insert_slot(
                connection,
                &database::queries::schedules::NewSlot {
                    origin: database::queries::schedules::SlotOrigin::Schedule {
                        schedule_id: schedule.id,
                        schedule_date: occurrence.schedule_date,
                    },
                    project_id: schedule.project_id,
                    kind: schedule.kind,
                    capacity_unit: schedule.capacity_unit.clone(),
                    starts_at: occurrence.starts_at,
                    ends_at: occurrence.ends_at,
                },
            )
            .await?;
            booked.push(to_scheduler_slot(&inserted));
            created_total = created_total.saturating_add(1);
        }
    }
    Ok(created_total)
}

fn job_overrun_policy(job: &database::queries::runs::JobRow) -> scheduler::OverrunPolicy {
    if job.kind != database::types::JobKind::Mutation {
        return scheduler::OverrunPolicy::KillAtEnd;
    }
    let declared = job.spec_json.get("overrun_policy").and_then(|value| {
        <project_config::OverrunPolicy as serde::Deserialize>::deserialize(value).ok()
    });
    match declared {
        Some(project_config::OverrunPolicy::AllowOverrun) => scheduler::OverrunPolicy::AllowOverrun,
        Some(
            project_config::OverrunPolicy::KillAtEnd | project_config::OverrunPolicy::PushNext,
        )
        | None => scheduler::OverrunPolicy::KillAtEnd,
    }
}

fn run_overrun_policy(
    slot_kind: database::types::BatchKind,
    active_jobs: Option<&[&database::queries::runs::JobRow]>,
) -> scheduler::OverrunPolicy {
    if slot_kind != database::types::BatchKind::Mutation {
        return scheduler::OverrunPolicy::KillAtEnd;
    }
    let Some(jobs) = active_jobs else {
        return scheduler::OverrunPolicy::KillAtEnd;
    };
    let any_started = jobs.iter().any(|job| {
        matches!(
            job.state,
            database::types::JobState::Running | database::types::JobState::Stopping
        )
    });
    if any_started
        && jobs.iter().all(|job| job_overrun_policy(job) == scheduler::OverrunPolicy::AllowOverrun)
    {
        scheduler::OverrunPolicy::AllowOverrun
    } else {
        scheduler::OverrunPolicy::KillAtEnd
    }
}

struct IdleResolvedHead {
    ref_name: database::types::GitRefName,
    head_sha: database::types::Commit,
    person_pushed: bool,
}

struct IdleProjectCatalog {
    project: database::queries::projects::ProjectRow,
    parsed_config: project_config::ProjectConfig,
    idle_targets: Vec<database::queries::projects::TargetRow>,
    latest_by_target: std::collections::BTreeMap<
        database::types::TargetId,
        database::queries::schedules::TargetLastRun,
    >,
    project_last_run_id: Option<scheduler::RunId>,
    resolved_head: Option<IdleResolvedHead>,
}

struct IdleWorkerChoice {
    project_index: usize,
    target_index: usize,
    target_in_flight: bool,
    project_in_flight: bool,
    best_last_run_id: Option<scheduler::RunId>,
    best_elapsed_seconds: u32,
}

fn worker_name_to_scheduler_unit(name: &database::types::WorkerName) -> scheduler::CapacityUnitId {
    scheduler::CapacityUnitId::new(name.as_str().to_owned()).unwrap_or_else(|error| {
        unreachable!("validated WorkerName always converts to CapacityUnitId: {error}")
    })
}

fn parse_stored_project_config(
    project: &database::queries::projects::ProjectRow,
    context: &str,
) -> Option<project_config::ProjectConfig> {
    assert_ne!(context, "");
    project.config_override_toml.as_ref().or(project.synced_config_toml.as_ref()).and_then(|toml| {
        match project_config::parse(toml) {
            Ok(config) => Some(config),
            Err(error) => {
                tracing::warn!(
                    project = %*project.slug,
                    %error,
                    context,
                    "stored project config failed to parse",
                );
                None
            },
        }
    })
}

fn queued_ci_job_matches_worker(
    job: &database::queries::schedules::QueuedCiJobRow,
    worker: &database::queries::ci_workers::IdleBatchWorker,
) -> bool {
    assert!(!job.kind.is_batch());
    assert!(!worker.labels.reserve_for_deploys());
    if job.required_arch != worker.arch {
        return false;
    }
    let capability_ok = match job.kind {
        database::types::JobKind::NixEval => worker.cap_nix_eval_jobs,
        database::types::JobKind::NixBuild => worker.cap_nix,
        database::types::JobKind::Step => true,
        database::types::JobKind::Fuzz | database::types::JobKind::Mutation => {
            unreachable!("list_queued_ci_jobs filters JobKind::CI")
        },
    };
    if !capability_ok {
        return false;
    }
    if !worker.labels.contains_all(&job.required_labels) {
        return false;
    }
    worker.code_rule.accepts(&job.project_slug, database::types::CommitPusher::Person, None)
}

fn worker_accepts_idle_catalog(
    worker: &database::queries::ci_workers::IdleBatchWorker,
    catalog: &IdleProjectCatalog,
) -> bool {
    assert!(!worker.labels.reserve_for_deploys());
    let pusher = match worker.code_rule {
        database::types::ci::CodeRule::PersonPushed => {
            let Some(resolved) = catalog.resolved_head.as_ref() else {
                unreachable!("PersonPushed workers require pre-resolved catalog heads");
            };
            if resolved.person_pushed {
                database::types::CommitPusher::Person
            } else {
                database::types::CommitPusher::Unknown
            }
        },
        database::types::ci::CodeRule::AnyRun | database::types::ci::CodeRule::NamedProjects(_) => {
            database::types::CommitPusher::Unknown
        },
    };
    worker.code_rule.accepts(&catalog.project.slug, pusher, None)
}

fn target_fits_worker_lane(
    target: &database::queries::projects::TargetRow,
    lane: Option<database::types::ci::BatchLaneCapacity>,
) -> bool {
    assert_eq!(target.kind, database::types::JobKind::Fuzz);
    lane.is_none_or(|cap| {
        *target.cpu_millicores <= *cap.max_cpu_millicores
            && *target.memory_mib <= *cap.max_memory_mib
    })
}

fn extract_idle_run_metadata(
    run: &database::queries::runs::RunRow,
    jobs: Option<&[&database::queries::runs::JobRow]>,
    worker_names: &std::collections::BTreeMap<
        database::types::WorkerId,
        database::types::WorkerName,
    >,
    grace_period: scheduler::GracePeriod,
) -> Option<(scheduler::CapacityUnitId, scheduler::TimeWindow)> {
    assert_eq!(run.trigger_event, database::types::RunTriggerEvent::Idle);
    let first_job = jobs.and_then(|list| list.first().copied())?;
    let spec = first_job.spec_json.as_object();

    let unit_from_worker = first_job
        .worker_id
        .and_then(|worker_id| worker_names.get(&worker_id))
        .map(worker_name_to_scheduler_unit);
    let unit_from_spec = spec
        .and_then(|obj| obj.get(database::queries::schedules::IDLE_SPEC_CAPACITY_UNIT_KEY))
        .and_then(serde_json::Value::as_str)
        .and_then(|raw| scheduler::CapacityUnitId::new(raw.to_owned()).ok());
    let unit = unit_from_worker.or(unit_from_spec)?;

    let window_from_spec = spec.and_then(|obj| {
        let start_ts = obj.get(IDLE_SPEC_WINDOW_STARTS_KEY)?.as_i64()?;
        let end_ts = obj.get(IDLE_SPEC_WINDOW_ENDS_KEY)?.as_i64()?;
        let starts_at = time::OffsetDateTime::from_unix_timestamp(start_ts).ok()?;
        let ends_at = time::OffsetDateTime::from_unix_timestamp(end_ts).ok()?;
        scheduler::TimeWindow::new(starts_at, ends_at).ok()
    });
    let window = window_from_spec.or_else(|| {
        let duration_secs = spec
            .and_then(|obj| obj.get("duration_seconds"))
            .and_then(serde_json::Value::as_u64)
            .and_then(|secs| u32::try_from(secs).ok())
            .unwrap_or(IDLE_WINDOW_MAX_SECONDS)
            .min(IDLE_WINDOW_MAX_SECONDS);
        let starts_at = run.created_at;
        let ends_at = starts_at
            + time::Duration::seconds(i64::from(duration_secs.max(1)))
            + grace_period.as_duration();
        scheduler::TimeWindow::new(starts_at, ends_at).ok()
    })?;

    Some((unit, window))
}

fn worker_has_immediate_booked_slot(
    unit: &scheduler::CapacityUnitId,
    booked_slots: &[scheduler::BookedSlot],
    now: time::OffsetDateTime,
    grace_period: scheduler::GracePeriod,
) -> bool {
    let grace = grace_period.as_duration();
    booked_slots.iter().any(|slot| {
        slot.status == scheduler::SlotStatus::Scheduled
            && slot.capacity_unit_id == *unit
            && slot.window.ends_at() > now
            && slot.window.starts_at().checked_sub(grace).is_none_or(|stop_at| now >= stop_at)
    })
}

type IdleSelectionMap =
    std::collections::BTreeMap<(scheduler::CapacityUnitId, scheduler::ProjectId), (usize, usize)>;

fn build_idle_candidates(
    now: time::OffsetDateTime,
    grace_period: scheduler::GracePeriod,
    booked_slots: &[scheduler::BookedSlot],
    free_idle_workers: &[(
        scheduler::CapacityUnitId,
        &database::queries::ci_workers::IdleBatchWorker,
    )],
    catalogs: &[IdleProjectCatalog],
    initial_in_flight_targets: &std::collections::BTreeSet<database::types::TargetId>,
    initial_in_flight_projects: &std::collections::BTreeSet<database::types::ProjectId>,
) -> (Vec<scheduler::IdleCandidate>, IdleSelectionMap) {
    let mut in_flight_targets = initial_in_flight_targets.clone();
    let mut in_flight_projects = initial_in_flight_projects.clone();
    let mut idle_candidates = Vec::new();
    let mut idle_selection = std::collections::BTreeMap::new();

    for (unit, worker) in free_idle_workers {
        let mut choices: Vec<IdleWorkerChoice> = Vec::new();
        for (project_index, catalog) in catalogs.iter().enumerate() {
            if !worker_accepts_idle_catalog(worker, catalog) {
                continue;
            }
            let fitting: Vec<(usize, &database::queries::projects::TargetRow)> = catalog
                .idle_targets
                .iter()
                .enumerate()
                .filter(|(_, target)| target_fits_worker_lane(target, worker.lane))
                .collect();
            if fitting.is_empty() {
                continue;
            }
            let unclaimed: Vec<(usize, &database::queries::projects::TargetRow)> = fitting
                .iter()
                .copied()
                .filter(|(_, target)| !in_flight_targets.contains(&target.id))
                .collect();
            let pool = if unclaimed.is_empty() { &fitting } else { &unclaimed };
            let history: Vec<scheduler::FuzzTargetHistory> = pool
                .iter()
                .map(|(_, target)| {
                    let prior = catalog.latest_by_target.get(&target.id);
                    scheduler::FuzzTargetHistory {
                        target_id: scheduler::TargetId::new(*target.id),
                        last_run_id: prior.map(|entry| scheduler::RunId::new(*entry.run_id)),
                        last_elapsed_seconds: prior.map_or(0, |entry| entry.elapsed_seconds),
                    }
                })
                .collect();
            let ordered = scheduler::order_fuzz_targets_for_slot(&history);
            let Some(&best_target_id) = ordered.first() else {
                continue;
            };
            let Some(&(target_index, best_target)) = pool
                .iter()
                .find(|(_, target)| scheduler::TargetId::new(*target.id) == best_target_id)
            else {
                unreachable!("order_fuzz_targets_for_slot returns only input target IDs");
            };
            let prior = catalog.latest_by_target.get(&best_target.id);
            choices.push(IdleWorkerChoice {
                project_index,
                target_index,
                target_in_flight: in_flight_targets.contains(&best_target.id),
                project_in_flight: in_flight_projects.contains(&catalog.project.id),
                best_last_run_id: prior.map(|entry| scheduler::RunId::new(*entry.run_id)),
                best_elapsed_seconds: prior.map_or(0, |entry| entry.elapsed_seconds),
            });
        }
        choices.sort_by_key(|choice| {
            let catalog = &catalogs[choice.project_index];
            (
                choice.target_in_flight,
                choice.project_in_flight,
                catalog.project_last_run_id,
                choice.best_last_run_id,
                choice.best_elapsed_seconds,
                *catalog.project.id,
            )
        });
        if let Some(top) = choices.first()
            && !worker_has_immediate_booked_slot(unit, booked_slots, now, grace_period)
        {
            let top_catalog = &catalogs[top.project_index];
            let top_target = &top_catalog.idle_targets[top.target_index];
            in_flight_projects.insert(top_catalog.project.id);
            in_flight_targets.insert(top_target.id);
        }
        let choice_count = choices.len();
        for (rank, choice) in choices.into_iter().enumerate() {
            if idle_candidates.len() >= scheduler::IDLE_CANDIDATES_MAX {
                break;
            }
            let catalog = &catalogs[choice.project_index];
            let target = &catalog.idle_targets[choice.target_index];
            let target_seconds = u32::try_from(*target.default_duration_seconds)
                .unwrap_or(IDLE_WINDOW_MAX_SECONDS)
                .clamp(1, IDLE_WINDOW_MAX_SECONDS);
            let ends_at = now
                + time::Duration::seconds(i64::from(target_seconds))
                + grace_period.as_duration();
            let Ok(window) = scheduler::TimeWindow::new(now, ends_at) else {
                continue;
            };
            let priority = u32::try_from(choice_count.saturating_sub(rank)).unwrap_or(1).max(1);
            let project_id = scheduler::ProjectId::new(*catalog.project.id);
            idle_selection
                .insert((unit.clone(), project_id), (choice.project_index, choice.target_index));
            idle_candidates.push(scheduler::IdleCandidate {
                capacity_unit_id: unit.clone(),
                project_id,
                window,
                priority,
            });
        }
    }

    assert!(idle_candidates.len() <= scheduler::IDLE_CANDIDATES_MAX);
    (idle_candidates, idle_selection)
}

async fn load_enabled_projects_in_tx(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Vec<database::queries::projects::ProjectRow>, database::Error> {
    let limit = std::num::NonZeroU16::new(database::queries::projects::LIST_LIMIT_MAX)
        .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX is positive"));
    let mut projects = Vec::new();
    let mut after: Option<i64> = None;
    for _ in 0..IDLE_PROJECTS_SCAN_PAGES_MAX {
        let page =
            database::queries::projects::list_projects(connection, false, after, limit).await?;
        let next_after = page.more_after().map(|project| *project.id);
        projects.extend(page.into_rows());
        let Some(cursor) = next_after else {
            after = None;
            break;
        };
        after = Some(cursor);
    }
    if after.is_some() {
        tracing::warn!(
            scanned = projects.len(),
            pages_max = IDLE_PROJECTS_SCAN_PAGES_MAX,
            "idle project discovery reached page limit; remaining projects were skipped",
        );
    }
    assert!(
        projects.len()
            <= IDLE_PROJECTS_SCAN_PAGES_MAX
                * usize::from(database::queries::projects::LIST_LIMIT_MAX)
    );
    Ok(projects)
}

async fn build_idle_project_catalogs(
    connection: &mut database::ReadConnection<'_>,
    resolve_person_pushed: bool,
) -> Result<Vec<IdleProjectCatalog>, database::Error> {
    let projects = load_enabled_projects_in_tx(connection).await?;
    let mut catalogs = Vec::new();
    for project in projects {
        let Some(parsed_config) = parse_stored_project_config(&project, "idle candidate discovery")
        else {
            continue;
        };
        let idle_names: std::collections::BTreeSet<&str> = parsed_config
            .fuzz_targets()
            .iter()
            .filter(|target| target.idle_eligible())
            .map(project_config::FuzzTarget::name)
            .collect();
        if idle_names.is_empty() {
            continue;
        }
        let all_targets =
            database::queries::projects::list_targets_for_project(connection, project.id).await?;
        let idle_targets: Vec<database::queries::projects::TargetRow> = all_targets
            .into_iter()
            .filter(|target| {
                target.enabled
                    && target.kind == database::types::JobKind::Fuzz
                    && idle_names.contains(&*target.name)
            })
            .collect();
        if idle_targets.is_empty() {
            continue;
        }
        let target_ids: Vec<database::types::TargetId> =
            idle_targets.iter().map(|target| target.id).collect();
        let latest_runs =
            database::queries::schedules::list_latest_scheduled_fuzz_runs_for_targets(
                connection,
                project.id,
                &target_ids,
            )
            .await?;
        let project_last_run_id =
            latest_runs.iter().map(|entry| scheduler::RunId::new(*entry.run_id)).max();
        let latest_by_target =
            latest_runs.into_iter().map(|entry| (entry.target_id, entry)).collect();
        let resolved_head = if resolve_person_pushed {
            let ref_name = resolve_ref_name(&project);
            let head_sha = database::queries::schedules::resolve_project_head_sha(
                connection, project.id, &ref_name,
            )
            .await?
            .unwrap_or_else(|| {
                NULL_COMMIT_HEX
                    .parse::<database::types::Commit>()
                    .unwrap_or_else(|_| unreachable!("null OID is 40 lowercase hex digits"))
            });
            let person_pushed = database::queries::schedules::is_commit_person_pushed(
                connection, project.id, &head_sha,
            )
            .await?;
            Some(IdleResolvedHead { ref_name, head_sha, person_pushed })
        } else {
            None
        };
        catalogs.push(IdleProjectCatalog {
            project,
            parsed_config,
            idle_targets,
            latest_by_target,
            project_last_run_id,
            resolved_head,
        });
    }
    Ok(catalogs)
}

async fn start_idle_run_in_tx(
    connection: &mut database::WriteConnection<'_>,
    catalog: &IdleProjectCatalog,
    target: &database::queries::projects::TargetRow,
    worker: &database::queries::ci_workers::IdleBatchWorker,
    capacity_unit_id: &scheduler::CapacityUnitId,
    window: scheduler::TimeWindow,
    grace_seconds: u32,
) -> Result<bool, database::Error> {
    assert!(target.enabled);
    assert_eq!(target.kind, database::types::JobKind::Fuzz);
    assert_eq!(worker.name.as_str(), capacity_unit_id.as_str());
    assert!(target_fits_worker_lane(target, worker.lane));
    let now = connection.now().get();
    let remaining_seconds = window.remaining_seconds_at(now);
    if remaining_seconds == 0 {
        return Ok(false);
    }
    let duration_seconds =
        remaining_seconds.saturating_sub(grace_seconds).clamp(1, IDLE_WINDOW_MAX_SECONDS);
    assert!(duration_seconds >= 1);
    assert!(duration_seconds <= IDLE_WINDOW_MAX_SECONDS);
    let (ref_name, head_sha) = if let Some(resolved) = catalog.resolved_head.as_ref() {
        (resolved.ref_name.clone(), resolved.head_sha)
    } else {
        let ref_name = resolve_ref_name(&catalog.project);
        let head_sha = database::queries::schedules::resolve_project_head_sha(
            connection,
            catalog.project.id,
            &ref_name,
        )
        .await?
        .unwrap_or_else(|| {
            NULL_COMMIT_HEX
                .parse::<database::types::Commit>()
                .unwrap_or_else(|_| unreachable!("null OID is 40 lowercase hex digits"))
        });
        (ref_name, head_sha)
    };
    let actor = SCHEDULED_ACTOR
        .parse::<database::types::GithubActor>()
        .unwrap_or_else(|_| unreachable!("static actor is valid"));
    let max_attempts = database::types::PositiveSmallint::try_from(1_i16)
        .unwrap_or_else(|_| unreachable!("1 is positive"));

    let run = database::queries::runs::insert_run(
        connection,
        &database::queries::runs::NewRun {
            project_id: catalog.project.id,
            trigger_event: database::types::RunTriggerEvent::Idle,
            ref_name,
            head_sha,
            base_sha: None,
            pr_number: None,
            actor,
        },
    )
    .await?;

    let raw_name = format!("fuzz:{}", &*target.name);
    let name = raw_name
        .parse::<database::types::JobName>()
        .unwrap_or_else(|_| unreachable!("fuzz:target_name is always a valid job_name"));
    let base = serde_json::json!({
        "duration_seconds": duration_seconds,
        database::queries::schedules::IDLE_SPEC_CAPACITY_UNIT_KEY: capacity_unit_id.as_str(),
        IDLE_SPEC_WINDOW_STARTS_KEY: window.starts_at().unix_timestamp(),
        IDLE_SPEC_WINDOW_ENDS_KEY: window.ends_at().unix_timestamp(),
    });
    let spec_json = crate::runs::enrich_batch_spec(
        &base,
        target,
        Some(&catalog.parsed_config),
        crate::runs::BatchSpecBudget::DefaultFromTarget,
    );
    let new_job = database::queries::runs::NewJob {
        run_id: run.id,
        target_id: Some(target.id),
        name,
        kind: database::types::JobKind::Fuzz,
        depends_on: Vec::new(),
        required_arch: worker.arch,
        required_labels: Vec::new(),
        spec_json,
        max_attempts,
    };
    let inserted = database::queries::runs::insert_jobs(connection, &[new_job]).await?;
    assert_eq!(inserted.len(), 1);
    database::queries::schedules::notify_run_changed(connection, run.id).await?;
    Ok(true)
}

pub(crate) async fn tick_schedules_in_tx(
    connection: &mut database::WriteConnection<'_>,
    grace_period: scheduler::GracePeriod,
) -> Result<ScheduleTickOutcome, database::Error> {
    let now = connection.now().get();
    let grace_secs = u64::try_from(grace_period.as_duration().whole_seconds())
        .unwrap_or_else(|_| unreachable!("GracePeriod duration is non-negative"));
    let grace_secs_u32 = u32::try_from(grace_secs)
        .unwrap_or_else(|_| unreachable!("GRACE_PERIOD_MAX fits in u32 seconds"));
    let grace_std = std::time::Duration::from_secs(grace_secs.max(1));

    let mut summary = ScheduleTickOutcome {
        materialized: materialize_enabled_schedules_in_tx(connection).await?,
        ..ScheduleTickOutcome::default()
    };

    let active_slots = database::queries::schedules::list_active_slots(connection).await?;
    let active_run_ids: Vec<database::types::RunId> =
        active_slots.iter().filter_map(|slot| slot.run_id).collect();
    let active_runs_map: std::collections::BTreeMap<
        database::types::RunId,
        database::queries::runs::RunRow,
    > = database::queries::schedules::list_runs_by_ids(connection, &active_run_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();

    for slot in &active_slots {
        let Some(run_id) = slot.run_id else {
            unreachable!("active slot always has run_id");
        };
        let Some(run) = active_runs_map.get(&run_id) else {
            unreachable!("slots.run_id references an existing run");
        };
        if matches!(
            run.state,
            database::types::RunState::Succeeded
                | database::types::RunState::Failed
                | database::types::RunState::Cancelled
        ) && complete_slot_and_advance_shard(connection, slot, run.state).await?.is_some()
        {
            summary.slots_completed = summary.slots_completed.saturating_add(1);
        }
    }

    let missed =
        database::queries::schedules::mark_expired_scheduled_slots_missed(connection).await?;
    summary.slots_missed = summary.slots_missed.saturating_add(missed);

    let lookahead =
        time::Duration::seconds(i64::from(IDLE_WINDOW_MAX_SECONDS)) + grace_period.as_duration();
    let due_before = now + lookahead;
    let slots =
        database::queries::schedules::list_due_and_active_slots(connection, due_before).await?;

    let mut slots_by_id = std::collections::BTreeMap::new();
    let mut slot_by_run_id = std::collections::BTreeMap::new();
    let mut still_active_run_ids = Vec::new();
    let mut booked_slots = Vec::with_capacity(slots.len());

    for slot in slots {
        booked_slots.push(to_scheduler_slot(&slot));
        if slot.status == database::types::SlotStatus::Active
            && let Some(run_id) = slot.run_id
        {
            still_active_run_ids.push(run_id);
            slot_by_run_id.insert(run_id, slot.id);
        }
        slots_by_id.insert(slot.id, slot);
    }

    let still_active_runs: std::collections::BTreeMap<
        database::types::RunId,
        database::queries::runs::RunRow,
    > = database::queries::schedules::list_runs_by_ids(connection, &still_active_run_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let active_jobs =
        database::queries::schedules::list_active_jobs_for_runs(connection, &still_active_run_ids)
            .await?;
    let mut jobs_by_run: std::collections::BTreeMap<
        database::types::RunId,
        Vec<&database::queries::runs::JobRow>,
    > = std::collections::BTreeMap::new();
    for job in &active_jobs {
        jobs_by_run.entry(job.run_id).or_default().push(job);
    }

    let active_idle_runs = database::queries::schedules::list_active_idle_runs(connection).await?;
    let active_idle_run_ids: Vec<database::types::RunId> =
        active_idle_runs.iter().map(|run| run.id).collect();
    let active_idle_jobs =
        database::queries::schedules::list_active_jobs_for_runs(connection, &active_idle_run_ids)
            .await?;
    let mut idle_jobs_by_run: std::collections::BTreeMap<
        database::types::RunId,
        Vec<&database::queries::runs::JobRow>,
    > = std::collections::BTreeMap::new();
    let mut idle_worker_ids = std::collections::BTreeSet::new();
    for job in &active_idle_jobs {
        idle_jobs_by_run.entry(job.run_id).or_default().push(job);
        if let Some(worker_id) = job.worker_id {
            idle_worker_ids.insert(worker_id);
        }
    }
    let idle_worker_id_list: Vec<database::types::WorkerId> = idle_worker_ids.into_iter().collect();
    let mut idle_worker_names: std::collections::BTreeMap<
        database::types::WorkerId,
        database::types::WorkerName,
    > = std::collections::BTreeMap::new();
    for chunk in idle_worker_id_list
        .chunks(usize::from(database::queries::ci_workers::ACTIVE_BATCH_WORKERS_MAX))
    {
        for row in database::queries::schedules::list_worker_names_by_ids(connection, chunk).await?
        {
            idle_worker_names.insert(row.id, row.name);
        }
    }

    let idle_workers = database::queries::ci_workers::list_idle_batch_workers(connection).await?;
    let online_worker_ids: Vec<database::types::WorkerId> =
        idle_workers.iter().map(|worker| worker.id).collect();
    let worker_active_jobs = database::queries::schedules::list_active_worker_jobs_for_workers(
        connection,
        &online_worker_ids,
    )
    .await?;
    let queued_ci_jobs = if idle_workers.is_empty() {
        Vec::new()
    } else {
        database::queries::schedules::list_queued_ci_jobs(connection).await?
    };

    let mut worker_ci_active: std::collections::BTreeSet<database::types::WorkerId> =
        std::collections::BTreeSet::new();
    let mut worker_batch_runs: std::collections::BTreeMap<
        database::types::WorkerId,
        Vec<database::types::RunId>,
    > = std::collections::BTreeMap::new();
    for job in &worker_active_jobs {
        if job.kind.is_batch() {
            worker_batch_runs.entry(job.worker_id).or_default().push(job.run_id);
        } else {
            worker_ci_active.insert(job.worker_id);
        }
    }

    let mut workers_by_unit: std::collections::BTreeMap<
        scheduler::CapacityUnitId,
        &database::queries::ci_workers::IdleBatchWorker,
    > = std::collections::BTreeMap::new();
    let mut worker_has_ci_pressure: std::collections::BTreeSet<database::types::WorkerId> =
        std::collections::BTreeSet::new();
    for worker in &idle_workers {
        let has_pressure = worker_ci_active.contains(&worker.id)
            || queued_ci_jobs.iter().any(|job| queued_ci_job_matches_worker(job, worker));
        if has_pressure {
            worker_has_ci_pressure.insert(worker.id);
        }
        let unit = worker_name_to_scheduler_unit(&worker.name);
        workers_by_unit.insert(unit, worker);
    }

    let mut active_runs = Vec::with_capacity(still_active_run_ids.len() + active_idle_runs.len());
    let mut seen_units = std::collections::BTreeSet::new();
    for run_id in still_active_run_ids {
        let Some(&slot_id) = slot_by_run_id.get(&run_id) else {
            unreachable!("every still_active_run_id was recorded in slot_by_run_id");
        };
        let Some(slot) = slots_by_id.get(&slot_id) else {
            unreachable!("every slot_id in slot_by_run_id exists in slots_by_id");
        };
        let Some(run) = still_active_runs.get(&run_id) else {
            unreachable!("slots.run_id references an existing run");
        };
        let unit = to_scheduler_unit(&slot.capacity_unit);
        assert!(
            seen_units.insert(unit.clone()),
            "slots_one_active_per_capacity_unit forbids two active slots on the same unit",
        );
        let window = scheduler::TimeWindow::new(slot.starts_at, slot.ends_at)
            .unwrap_or_else(|error| unreachable!("stored slot window is valid: {error}"));
        let overrun_policy =
            run_overrun_policy(slot.kind, jobs_by_run.get(&run_id).map(Vec::as_slice));
        let all_active_stopping = jobs_by_run.get(&run_id).is_some_and(|jobs| {
            !jobs.is_empty()
                && jobs.iter().all(|job| job.state == database::types::JobState::Stopping)
        });
        let earliest_stopping = if all_active_stopping
            && (overrun_policy == scheduler::OverrunPolicy::AllowOverrun
                || now >= window.graceful_stop_at(grace_period))
        {
            jobs_by_run
                .get(&run_id)
                .and_then(|jobs| jobs.iter().filter_map(|job| job.stopping_at).min())
        } else {
            None
        };
        let state = if let Some(started_at) = earliest_stopping {
            let reason = match overrun_policy {
                scheduler::OverrunPolicy::KillAtEnd => scheduler::StopReason::SlotEnding,
                scheduler::OverrunPolicy::AllowOverrun => {
                    scheduler::StopReason::BookedSlotPreemption
                },
            };
            scheduler::ActiveRunState::Stopping { started_at, reason }
        } else if run.state.is_started() {
            scheduler::ActiveRunState::Running { preemption_requested: false }
        } else {
            scheduler::ActiveRunState::Scheduled { preemption_requested: false }
        };
        active_runs.push(scheduler::ActiveRun {
            id: scheduler::RunId::new(*run_id),
            capacity_unit_id: unit,
            project_id: scheduler::ProjectId::new(*slot.project_id),
            origin: scheduler::RunOrigin::Booked {
                slot_id: scheduler::SlotId::new(*slot.id),
                kind: to_scheduler_kind(slot.kind),
            },
            window,
            state,
            overrun_policy,
        });
    }

    let mut force_kill_idle_run_ids = Vec::new();
    let mut in_flight_targets = std::collections::BTreeSet::new();
    let mut in_flight_projects = std::collections::BTreeSet::new();
    for job in &active_jobs {
        if let Some(target_id) = job.target_id {
            in_flight_targets.insert(target_id);
        }
    }
    for run in still_active_runs.values() {
        in_flight_projects.insert(run.project_id);
    }

    for run in &active_idle_runs {
        let jobs_slice = idle_jobs_by_run.get(&run.id).map(Vec::as_slice);
        let Some((unit, window)) =
            extract_idle_run_metadata(run, jobs_slice, &idle_worker_names, grace_period)
        else {
            tracing::warn!(
                run_id = *run.id,
                active_job_count = jobs_slice.map_or(0, <[&database::queries::runs::JobRow]>::len),
                "reconciling orphaned active idle run with missing unit or window metadata",
            );
            force_kill_idle_run_ids.push(run.id);
            continue;
        };
        if !seen_units.insert(unit.clone()) {
            force_kill_idle_run_ids.push(run.id);
            continue;
        }
        in_flight_projects.insert(run.project_id);
        if let Some(jobs) = jobs_slice {
            for job in jobs {
                if let Some(target_id) = job.target_id {
                    in_flight_targets.insert(target_id);
                }
            }
        }
        let preemption_requested = match workers_by_unit.get(&unit) {
            None => true,
            Some(worker) => {
                let other_batch_active = worker_batch_runs
                    .get(&worker.id)
                    .is_some_and(|runs| runs.iter().any(|&other| other != run.id));
                worker_has_ci_pressure.contains(&worker.id) || other_batch_active
            },
        };
        let all_active_stopping = jobs_slice.is_some_and(|jobs| {
            !jobs.is_empty()
                && jobs.iter().all(|job| job.state == database::types::JobState::Stopping)
        });
        let earliest_stopping = if all_active_stopping {
            jobs_slice.and_then(|jobs| jobs.iter().filter_map(|job| job.stopping_at).min())
        } else {
            None
        };
        let state = if let Some(started_at) = earliest_stopping {
            let reason = if preemption_requested {
                scheduler::StopReason::ManualPreemption
            } else if now >= window.graceful_stop_at(grace_period) {
                scheduler::StopReason::SlotEnding
            } else {
                scheduler::StopReason::BookedSlotPreemption
            };
            scheduler::ActiveRunState::Stopping { started_at, reason }
        } else if run.state.is_started() {
            scheduler::ActiveRunState::Running { preemption_requested }
        } else {
            scheduler::ActiveRunState::Scheduled { preemption_requested }
        };
        active_runs.push(scheduler::ActiveRun {
            id: scheduler::RunId::new(*run.id),
            capacity_unit_id: unit,
            project_id: scheduler::ProjectId::new(*run.project_id),
            origin: scheduler::RunOrigin::Idle,
            window,
            state,
            overrun_policy: scheduler::OverrunPolicy::KillAtEnd,
        });
    }
    assert!(active_runs.len() <= scheduler::ACTIVE_RUNS_MAX);

    let free_idle_workers: Vec<(
        scheduler::CapacityUnitId,
        &database::queries::ci_workers::IdleBatchWorker,
    )> = workers_by_unit
        .iter()
        .filter(|(unit, worker)| {
            !seen_units.contains(*unit)
                && !worker_has_ci_pressure.contains(&worker.id)
                && worker_batch_runs.get(&worker.id).is_none_or(Vec::is_empty)
        })
        .map(|(unit, worker)| (unit.clone(), *worker))
        .collect();

    let need_person_pushed = free_idle_workers
        .iter()
        .any(|(_, worker)| matches!(worker.code_rule, database::types::ci::CodeRule::PersonPushed));
    let catalogs = if free_idle_workers.is_empty() {
        Vec::new()
    } else {
        build_idle_project_catalogs(connection, need_person_pushed).await?
    };

    let (idle_candidates, idle_selection) = build_idle_candidates(
        now,
        grace_period,
        &booked_slots,
        &free_idle_workers,
        &catalogs,
        &in_flight_targets,
        &in_flight_projects,
    );

    let mut concluded_run_ids = Vec::new();
    for run_id in force_kill_idle_run_ids {
        let outcome =
            database::queries::schedules::force_kill_run_for_slot(connection, run_id).await?;
        if outcome.run_concluded {
            concluded_run_ids.push(run_id);
        }
        summary.preempted = summary.preempted.saturating_add(outcome.preempted_count);
        summary.preempted_jobs.extend(outcome.preempted_jobs);
    }

    if booked_slots.is_empty() && active_runs.is_empty() && idle_candidates.is_empty() {
        crate::notifications::enqueue_runs_notifications(connection, &concluded_run_ids).await?;
        return Ok(summary);
    }

    let actions = scheduler::plan_tick_with_idle(
        now,
        grace_period,
        &booked_slots,
        &active_runs,
        &idle_candidates,
    );

    for action in actions {
        match action {
            scheduler::ScheduleAction::StartSlot(sched_slot_id) => {
                let slot_id = database::types::SlotId::try_from(sched_slot_id.get())
                    .unwrap_or_else(|_| unreachable!("plan_tick returns input SlotIds"));
                let Some(slot) = slots_by_id.get(&slot_id) else {
                    unreachable!("plan_tick returns only slots present in booked_slots");
                };
                match start_slot_run_in_tx(connection, slot, slot.starts_at, slot.ends_at).await? {
                    StartSlotTxOutcome::Started { .. } => {
                        summary.slots_started = summary.slots_started.saturating_add(1);
                    },
                    StartSlotTxOutcome::ProjectDisabled
                    | StartSlotTxOutcome::NoEnabledTargets
                    | StartSlotTxOutcome::WindowEnded => {
                        tracing::warn!(
                            slot_id = *slot.id,
                            project_id = *slot.project_id,
                            kind = slot.kind.as_str(),
                            "marking due slot missed because project is disabled or has no \
                             enabled targets",
                        );
                        if database::queries::schedules::mark_slot_missed(connection, slot.id)
                            .await?
                            .is_some()
                        {
                            summary.slots_missed = summary.slots_missed.saturating_add(1);
                        }
                    },
                }
            },
            scheduler::ScheduleAction::RequestGracefulStop { run_id: sched_run_id, .. } => {
                let run_id = database::types::RunId::try_from(sched_run_id.get())
                    .unwrap_or_else(|_| unreachable!("plan_tick returns input RunIds"));
                let outcome = database::queries::schedules::request_graceful_stop_for_run(
                    connection, run_id, grace_std,
                )
                .await?;
                if outcome.run_concluded {
                    concluded_run_ids.push(run_id);
                }
                summary.moved_to_stopping =
                    summary.moved_to_stopping.saturating_add(outcome.moved_to_stopping);
                if !outcome.any_stopping
                    && let Some(&slot_id) = slot_by_run_id.get(&run_id)
                    && database::queries::schedules::complete_slot(connection, slot_id)
                        .await?
                        .is_some()
                {
                    summary.slots_completed = summary.slots_completed.saturating_add(1);
                }
            },
            scheduler::ScheduleAction::ForceKill { run_id: sched_run_id, .. } => {
                let run_id = database::types::RunId::try_from(sched_run_id.get())
                    .unwrap_or_else(|_| unreachable!("plan_tick returns input RunIds"));
                let outcome =
                    database::queries::schedules::force_kill_run_for_slot(connection, run_id)
                        .await?;
                if outcome.run_concluded {
                    concluded_run_ids.push(run_id);
                }
                summary.preempted = summary.preempted.saturating_add(outcome.preempted_count);
                summary.preempted_jobs.extend(outcome.preempted_jobs);
                if let Some(&slot_id) = slot_by_run_id.get(&run_id)
                    && database::queries::schedules::complete_slot(connection, slot_id)
                        .await?
                        .is_some()
                {
                    summary.slots_completed = summary.slots_completed.saturating_add(1);
                }
            },
            scheduler::ScheduleAction::StartIdle { capacity_unit_id, project_id, window } => {
                let Some(&(project_index, target_index)) =
                    idle_selection.get(&(capacity_unit_id.clone(), project_id))
                else {
                    unreachable!("plan_tick_with_idle returns only input idle candidates");
                };
                let Some(&worker) = workers_by_unit.get(&capacity_unit_id) else {
                    unreachable!("every idle candidate belongs to an online batch worker");
                };
                let catalog = &catalogs[project_index];
                let target = &catalog.idle_targets[target_index];
                if start_idle_run_in_tx(
                    connection,
                    catalog,
                    target,
                    worker,
                    &capacity_unit_id,
                    window,
                    grace_secs_u32,
                )
                .await?
                {
                    summary.idle_started = summary.idle_started.saturating_add(1);
                }
            },
        }
    }

    crate::notifications::enqueue_runs_notifications(connection, &concluded_run_ids).await?;

    Ok(summary)
}

async fn complete_slot_and_advance_shard(
    connection: &mut database::WriteConnection<'_>,
    slot: &database::queries::schedules::SlotRow,
    run_state: database::types::RunState,
) -> Result<Option<database::queries::schedules::SlotRow>, database::Error> {
    let Some(completed) = database::queries::schedules::complete_slot(connection, slot.id).await?
    else {
        return Ok(None);
    };
    if run_state == database::types::RunState::Succeeded
        && completed.kind == database::types::BatchKind::Mutation
        && let Some(schedule_id) = completed.schedule_id
        && let Some(shard) = completed.mutation_shard()
        && let Some(run_id) = completed.run_id
    {
        let jobs = database::queries::runs::list_jobs_for_run(connection, run_id).await?;
        let all_clean = !jobs.is_empty()
            && jobs.iter().all(|job| job.state == database::types::JobState::Succeeded);
        if all_clean
            && let Some(schedule) =
                database::queries::schedules::get_schedule_by_id(connection, schedule_id).await?
            && schedule.mutation_shard() == Some(shard)
        {
            let advanced = database::queries::schedules::advance_schedule_next_shard(
                connection,
                schedule.id,
                shard,
            )
            .await?;
            assert_eq!(advanced.next_shard, Some(shard.next_index()));
            assert_eq!(advanced.shard_count, Some(shard.count()));
        }
    }
    Ok(Some(completed))
}

#[cfg(test)]
mod tests {
    const WAIT: database::WaitTimeout =
        database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();

    fn utc(
        year: i32,
        month: time::Month,
        day: u8,
        hour: u8,
        min: u8,
        sec: u8,
    ) -> time::OffsetDateTime {
        time::Date::from_calendar_date(year, month, day)
            .unwrap()
            .with_hms(hour, min, sec)
            .unwrap()
            .assume_utc()
    }

    struct Harness {
        test_database: database::testing::TestDatabase,
        pool: database::Pool,
        clock: std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
        client: tokio_postgres::Client,
        project_public_id: database::types::Uuidv7,
    }

    impl Harness {
        async fn new(initial: time::OffsetDateTime) -> Self {
            let test_database = database::testing::test_database().await;
            let clock = std::sync::Arc::new(std::sync::Mutex::new(initial));
            let pool = Self::build_pool(test_database.url(), &clock);
            let (client, connection) =
                tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(connection);

            let crate::projects::UpsertProjectOutcome::Upserted(project) = crate::projects::upsert(
                &pool,
                database::queries::projects::UpsertProject {
                    slug: "sched-fuzz".parse().unwrap(),
                    github_owner: "lorenzolfm".parse().unwrap(),
                    github_repo: "sched-fuzz".parse().unwrap(),
                    github_repo_id: database::types::PositiveBigint::try_from(254).unwrap(),
                    installation_id: database::types::PositiveBigint::try_from(42).unwrap(),
                    default_branch: database::types::NonEmptyText::try_from("main".to_owned())
                        .unwrap(),
                    visibility: database::types::ProjectVisibility::Public,
                    trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                    default_labels: Vec::new(),
                    config_override_toml: None,
                    enabled: true,
                },
            )
            .await
            .unwrap() else {
                panic!("expected upserted project");
            };

            let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024

[[fuzz_targets]]
name = "beta"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_beta"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024

[[fuzz_targets]]
name = "gamma"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_gamma"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024
"#;
            let synced =
                crate::projects::sync_config(&pool, project.slug.clone(), toml).await.unwrap();
            let crate::projects::SyncProjectConfigOutcome::Synced { targets, .. } = synced else {
                panic!("expected synced project config");
            };
            let gamma = targets.iter().find(|target| &*target.name == "gamma").unwrap();
            let disabled =
                crate::projects::set_target_enabled(&pool, gamma.public_id, false).await.unwrap();
            assert!(matches!(disabled, crate::projects::SetTargetEnabledOutcome::Updated { .. }));

            Self { test_database, pool, clock, client, project_public_id: project.public_id }
        }

        fn build_pool(
            url: &str,
            clock: &std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
        ) -> database::Pool {
            let read = std::sync::Arc::clone(clock);
            database::testing::pool_with_clock(
                url,
                std::num::NonZeroU16::new(4).unwrap(),
                WAIT,
                std::sync::Arc::new(move || *read.lock().unwrap()),
            )
            .unwrap()
        }

        fn set_now(&self, now: time::OffsetDateTime) {
            *self.clock.lock().unwrap() = now;
        }

        fn simulate_server_restart(&mut self) {
            self.pool = Self::build_pool(self.test_database.url(), &self.clock);
        }

        async fn tick(&self) -> crate::batch::BatchTickSummary {
            crate::batch::tick_batch_scheduler(&self.pool).await.unwrap()
        }
    }

    #[tokio::test]
    async fn nightly_sao_paulo_schedule_starts_splits_budget_and_stops_across_restart() {
        let mut harness = Harness::new(utc(2026, time::Month::December, 17, 2, 30, 0)).await;
        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Fuzz,
                capacity_unit: "worker-sp".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(1, 0).unwrap(),
                time_zone: "America/Sao_Paulo".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(14_400).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created { materialized_slots, .. } = created
        else {
            panic!("expected schedule creation, got {created:?}");
        };
        let first_night = &materialized_slots[0];
        assert_eq!(first_night.slot.starts_at, utc(2026, time::Month::December, 17, 4, 0, 0));
        assert_eq!(first_night.slot.ends_at, utc(2026, time::Month::December, 17, 8, 0, 0));
        assert_eq!(first_night.slot.status, database::types::SlotStatus::Scheduled);

        harness.set_now(utc(2026, time::Month::December, 17, 3, 59, 0));
        let before = harness.tick().await;
        assert_eq!(before.slots_started, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 4, 0, 0));
        let started = harness.tick().await;
        assert_eq!(started.slots_started, 1);

        let detail = match crate::schedules::get_slot(&harness.pool, first_night.slot.public_id)
            .await
            .unwrap()
        {
            crate::schedules::GetSlotOutcome::Found(detail) => detail,
            crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
        };
        assert_eq!(detail.slot.slot.status, database::types::SlotStatus::Active);
        let run = detail.run.expect("active slot must link to run");
        assert_eq!(detail.jobs.len(), 2);
        let mut names: Vec<&str> = detail.jobs.iter().map(|job| &*job.name).collect();
        names.sort_unstable();
        assert_eq!(names, vec!["fuzz:alpha", "fuzz:beta"]);
        for job in &detail.jobs {
            assert!(job.spec_json.get("duration_seconds").is_none());
        }

        harness.simulate_server_restart();

        harness.set_now(utc(2026, time::Month::December, 17, 6, 0, 0));
        let mid = harness.tick().await;
        assert_eq!(mid.slots_started, 0);
        assert_eq!(mid.slots_completed, 0);

        let token = crate::ci_workers::create_pairing_token(
            &harness.pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                crate::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let paired = crate::ci_workers::pair_worker(
            &harness.pool,
            &token.token,
            database::types::WorkerName::try_from("worker-sp".to_owned()).unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(10_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Absent,
                true,
                false,
            )
            .with_fuzz(true),
            database::types::ci::Labels::empty(),
            database::types::ci::MaxConcurrency::try_new(1).unwrap(),
            true,
        )
        .await
        .unwrap();
        let crate::ci_workers::PairOutcome::Paired { worker, .. } = paired else {
            panic!("expected worker paired");
        };

        harness
            .client
            .batch_execute(&format!(
                "UPDATE runs
                 SET state = 'running',
                     version = version + 1,
                     started_at = '2026-12-17 04:01:00+00',
                     updated_at = '2026-12-17 04:01:00+00'
                 WHERE id = {};
                 UPDATE jobs
                 SET state = 'leased',
                     worker_id = {},
                     lease_id = 1,
                     lease_expires_at = '2026-12-17 08:05:00+00',
                     attempt = 1,
                     updated_at = '2026-12-17 04:00:30+00'
                 WHERE id = {};
                 UPDATE jobs
                 SET state = 'running',
                     started_at = '2026-12-17 04:01:00+00',
                     updated_at = '2026-12-17 04:01:00+00'
                 WHERE id = {};",
                *run.id, *worker.id, *detail.jobs[0].id, *detail.jobs[0].id
            ))
            .await
            .unwrap();

        harness.set_now(utc(2026, time::Month::December, 17, 7, 59, 30));
        let grace = harness.tick().await;
        assert_eq!(grace.moved_to_stopping, 1);
        assert_eq!(grace.slots_completed, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 8, 0, 0));
        let ended = harness.tick().await;
        assert_eq!(ended.slots_completed, 1);
        assert_eq!(ended.preempted, 1);

        let after_end = match crate::schedules::get_slot(&harness.pool, first_night.slot.public_id)
            .await
            .unwrap()
        {
            crate::schedules::GetSlotOutcome::Found(detail) => detail,
            crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
        };
        assert_eq!(after_end.slot.slot.status, database::types::SlotStatus::Completed);
        assert_eq!(after_end.run.unwrap().state, database::types::RunState::Failed);
        let states: std::collections::BTreeSet<database::types::JobState> =
            after_end.jobs.iter().map(|job| job.state).collect();
        assert_eq!(
            states,
            std::collections::BTreeSet::from([
                database::types::JobState::Preempted,
                database::types::JobState::Cancelled,
            ]),
        );
    }

    #[tokio::test]
    async fn downtime_starts_open_slot_late_with_remaining_time_and_marks_ended_slot_missed() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 3, 0, 0)).await;
        let first = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-down".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 6, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(first_slot) = first else {
            panic!("expected first slot booked");
        };

        let second = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-down".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 7, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 10, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(second_slot) = second else {
            panic!("expected second slot booked");
        };

        harness.set_now(utc(2026, time::Month::December, 17, 8, 0, 0));
        let tick = harness.tick().await;
        assert_eq!(tick.slots_missed, 1);
        assert_eq!(tick.slots_started, 1);

        let first_detail =
            match crate::schedules::get_slot(&harness.pool, first_slot.slot.public_id)
                .await
                .unwrap()
            {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("first slot missing"),
            };
        assert_eq!(first_detail.slot.slot.status, database::types::SlotStatus::Missed);
        assert!(first_detail.run.is_none());

        let second_detail =
            match crate::schedules::get_slot(&harness.pool, second_slot.slot.public_id)
                .await
                .unwrap()
            {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("second slot missing"),
            };
        assert_eq!(second_detail.slot.slot.status, database::types::SlotStatus::Active);
        assert_eq!(second_detail.jobs.len(), 2);
        for job in &second_detail.jobs {
            assert!(job.spec_json.get("duration_seconds").is_none());
        }

        harness.set_now(utc(2026, time::Month::December, 17, 8, 5, 0));
        let again = harness.tick().await;
        assert_eq!(again.slots_started, 0);
        assert_eq!(again.slots_missed, 0);
    }

    #[tokio::test]
    async fn cancelling_one_night_keeps_other_nights_and_survives_pause_resume_and_ticks() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 2, 0, 0)).await;
        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Fuzz,
                capacity_unit: "unit-cancel".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(1, 0).unwrap(),
                time_zone: "America/Sao_Paulo".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(14_400).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created { schedule, materialized_slots } =
            created
        else {
            panic!("expected schedule created");
        };
        assert!(materialized_slots.len() >= 3);
        let night1 = &materialized_slots[0];
        let night2 = &materialized_slots[1];
        let night3 = &materialized_slots[2];

        let cancelled =
            crate::schedules::cancel_slot(&harness.pool, night2.slot.public_id).await.unwrap();
        assert!(matches!(cancelled, crate::schedules::CancelSlotOutcome::Cancelled(_)));

        let tick = harness.tick().await;
        assert_eq!(tick.slots_started, 0);
        let listed = crate::schedules::list_slots(
            &harness.pool,
            crate::schedules::ListSlotsRequest {
                range: crate::schedules::SlotRange::new(
                    utc(2026, time::Month::December, 17, 0, 0, 0),
                    utc(2026, time::Month::December, 20, 0, 0, 0),
                )
                .unwrap(),
                project_public_id: Some(harness.project_public_id),
                capacity_unit: Some("unit-cancel".parse().unwrap()),
                exclude_cancelled: false,
                limit: std::num::NonZeroU16::new(20).unwrap(),
            },
        )
        .await
        .unwrap();
        let crate::schedules::ListSlotsOutcome::Listed(slots) = listed else {
            panic!("expected slots listed");
        };
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0].slot.public_id, night1.slot.public_id);
        assert_eq!(slots[0].slot.status, database::types::SlotStatus::Scheduled);
        assert_eq!(slots[1].slot.public_id, night2.slot.public_id);
        assert_eq!(slots[1].slot.status, database::types::SlotStatus::Cancelled);
        assert_eq!(slots[2].slot.public_id, night3.slot.public_id);
        assert_eq!(slots[2].slot.status, database::types::SlotStatus::Scheduled);

        let paused = crate::schedules::set_schedule_enabled(
            &harness.pool,
            schedule.schedule.public_id,
            false,
        )
        .await
        .unwrap();
        assert!(matches!(paused, crate::schedules::SetScheduleEnabledOutcome::Updated(_)));

        let resumed = crate::schedules::set_schedule_enabled(
            &harness.pool,
            schedule.schedule.public_id,
            true,
        )
        .await
        .unwrap();
        assert!(matches!(resumed, crate::schedules::SetScheduleEnabledOutcome::Updated(_)));

        let after_resume = crate::schedules::list_slots(
            &harness.pool,
            crate::schedules::ListSlotsRequest {
                range: crate::schedules::SlotRange::new(
                    utc(2026, time::Month::December, 17, 0, 0, 0),
                    utc(2026, time::Month::December, 20, 0, 0, 0),
                )
                .unwrap(),
                project_public_id: Some(harness.project_public_id),
                capacity_unit: Some("unit-cancel".parse().unwrap()),
                exclude_cancelled: false,
                limit: std::num::NonZeroU16::new(20).unwrap(),
            },
        )
        .await
        .unwrap();
        let crate::schedules::ListSlotsOutcome::Listed(after_slots) = after_resume else {
            panic!("expected slots listed");
        };
        assert_eq!(after_slots.len(), 3);
        assert_eq!(after_slots[0].slot.status, database::types::SlotStatus::Scheduled);
        assert_eq!(after_slots[1].slot.status, database::types::SlotStatus::Cancelled);
        assert_eq!(after_slots[2].slot.status, database::types::SlotStatus::Scheduled);
    }

    #[tokio::test]
    async fn start_slot_now_runs_immediately_and_refuses_busy_unit() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 2, 0, 0)).await;
        let first = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-now".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 8, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(first_slot) = first else {
            panic!("expected first slot booked");
        };
        let second = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-now".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 9, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 11, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(second_slot) = second else {
            panic!("expected second slot booked");
        };

        let started = crate::schedules::start_slot_now(&harness.pool, first_slot.slot.public_id)
            .await
            .unwrap();
        let crate::schedules::StartSlotNowOutcome::Started { slot, jobs, .. } = started else {
            panic!("expected start now to succeed, got {started:?}");
        };
        assert_eq!(slot.slot.status, database::types::SlotStatus::Active);
        assert_eq!(slot.slot.starts_at, utc(2026, time::Month::December, 17, 2, 0, 0));
        assert_eq!(slot.slot.ends_at, utc(2026, time::Month::December, 17, 6, 0, 0));
        assert_eq!(jobs.len(), 2);

        let blocked = crate::schedules::start_slot_now(&harness.pool, second_slot.slot.public_id)
            .await
            .unwrap();
        assert!(matches!(blocked, crate::schedules::StartSlotNowOutcome::Conflict(_)));
    }

    #[tokio::test]
    async fn cancel_slot_cancels_active_run_and_completes_already_finished_run() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 4, 0, 0)).await;
        let first = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-c1".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 6, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(first_slot) = first else {
            panic!("expected first slot booked");
        };
        let second = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-c2".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 6, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(second_slot) = second else {
            panic!("expected second slot booked");
        };

        let tick = harness.tick().await;
        assert_eq!(tick.slots_started, 2);

        let cancelled =
            crate::schedules::cancel_slot(&harness.pool, first_slot.slot.public_id).await.unwrap();
        let crate::schedules::CancelSlotOutcome::Cancelled(view) = cancelled else {
            panic!("expected active slot cancelled, got {cancelled:?}");
        };
        assert_eq!(view.slot.status, database::types::SlotStatus::Cancelled);
        assert_eq!(view.run.unwrap().state, database::types::RunState::Cancelled);

        let second_detail =
            match crate::schedules::get_slot(&harness.pool, second_slot.slot.public_id)
                .await
                .unwrap()
            {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("second slot missing"),
            };
        let second_run = second_detail.run.unwrap();
        harness
            .client
            .batch_execute(&format!(
                "UPDATE runs
                 SET state = 'running',
                     version = version + 1,
                     started_at = '2026-12-17 04:01:00+00',
                     updated_at = '2026-12-17 04:01:00+00'
                 WHERE id = {};
                 UPDATE runs
                 SET state = 'succeeded',
                     version = version + 1,
                     finished_at = '2026-12-17 04:02:00+00',
                     updated_at = '2026-12-17 04:02:00+00'
                 WHERE id = {};",
                *second_run.id, *second_run.id
            ))
            .await
            .unwrap();

        harness.set_now(utc(2026, time::Month::December, 17, 4, 3, 0));
        let already_done =
            crate::schedules::cancel_slot(&harness.pool, second_slot.slot.public_id).await.unwrap();
        let crate::schedules::CancelSlotOutcome::AlreadyTerminal(done_view) = already_done else {
            panic!("expected completed slot as AlreadyTerminal, got {already_done:?}");
        };
        assert_eq!(done_view.slot.status, database::types::SlotStatus::Completed);
    }

    #[tokio::test]
    async fn mid_slot_single_job_lease_timeout_keeps_sibling_queued_jobs_alive() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 4, 0, 0)).await;
        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-mid".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 8, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(slot) = booked else {
            panic!("expected slot booked");
        };
        let started = harness.tick().await;
        assert_eq!(started.slots_started, 1);

        let detail =
            match crate::schedules::get_slot(&harness.pool, slot.slot.public_id).await.unwrap() {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
            };
        let run = detail.run.unwrap();

        let token = crate::ci_workers::create_pairing_token(
            &harness.pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                crate::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let paired = crate::ci_workers::pair_worker(
            &harness.pool,
            &token.token,
            database::types::WorkerName::try_from("unit-mid".to_owned()).unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(10_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Absent,
                true,
                false,
            )
            .with_fuzz(true),
            database::types::ci::Labels::empty(),
            database::types::ci::MaxConcurrency::try_new(1).unwrap(),
            true,
        )
        .await
        .unwrap();
        let crate::ci_workers::PairOutcome::Paired { worker, .. } = paired else {
            panic!("expected worker paired");
        };

        harness
            .client
            .batch_execute(&format!(
                "UPDATE runs
                 SET state = 'running',
                     version = version + 1,
                     started_at = '2026-12-17 04:01:00+00',
                     updated_at = '2026-12-17 04:01:00+00'
                 WHERE id = {};
                 UPDATE jobs
                 SET state = 'leased',
                     worker_id = {},
                     lease_id = 1,
                     lease_expires_at = '2026-12-17 05:00:00+00',
                     attempt = 1,
                     updated_at = '2026-12-17 04:00:30+00'
                 WHERE id = {};
                 UPDATE jobs
                 SET state = 'running',
                     started_at = '2026-12-17 04:01:00+00',
                     updated_at = '2026-12-17 04:01:00+00'
                 WHERE id = {};",
                *run.id, *worker.id, *detail.jobs[0].id, *detail.jobs[0].id
            ))
            .await
            .unwrap();

        harness.set_now(utc(2026, time::Month::December, 17, 5, 0, 0));
        let stop_one = harness.tick().await;
        assert_eq!(stop_one.moved_to_stopping, 1);

        harness.set_now(utc(2026, time::Month::December, 17, 5, 0, 30));
        let preempt_one = harness.tick().await;
        assert_eq!(preempt_one.preempted, 1);
        assert_eq!(preempt_one.slots_completed, 0);

        let after =
            match crate::schedules::get_slot(&harness.pool, slot.slot.public_id).await.unwrap() {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
            };
        assert_eq!(after.slot.slot.status, database::types::SlotStatus::Active);
        assert_eq!(after.jobs[0].state, database::types::JobState::Preempted);
        assert_eq!(after.jobs[1].state, database::types::JobState::Queued);
    }

    #[tokio::test]
    async fn update_slot_update_schedule_and_mutation_schedule_work_end_to_end() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 2, 0, 0)).await;
        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024

[[mutation_targets]]
name = "mut-core"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
tool = "cargo_mutants"
package = "core"
scope = ["src/lib.rs"]
default_duration_seconds = 1800
default_overrun_policy = "kill_at_end"
cpu_millicores = 2000
memory_mib = 4096
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        let first = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-edit".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 10, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 12, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(first_slot) = first else {
            panic!("expected first slot booked");
        };
        let second = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-edit".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 13, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 15, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(_) = second else {
            panic!("expected second slot booked");
        };

        let conflict = crate::schedules::update_slot(
            &harness.pool,
            crate::schedules::UpdateSlotRequest {
                public_id: first_slot.slot.public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-edit".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 12, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 14, 0, 0),
            },
        )
        .await
        .unwrap();
        assert!(matches!(conflict, crate::schedules::UpdateSlotOutcome::Conflict(_)));

        let moved = crate::schedules::update_slot(
            &harness.pool,
            crate::schedules::UpdateSlotRequest {
                public_id: first_slot.slot.public_id,
                kind: database::types::BatchKind::Mutation,
                capacity_unit: "unit-edit".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 15, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 17, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::UpdateSlotOutcome::Updated(moved_slot) = moved else {
            panic!("expected updated slot, got {moved:?}");
        };
        assert_eq!(moved_slot.slot.kind, database::types::BatchKind::Mutation);

        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation { shard_count: None },
                capacity_unit: "unit-mut".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(3, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created { schedule, materialized_slots } =
            created
        else {
            panic!("expected mutation schedule created");
        };
        let night2 = materialized_slots[1].slot.public_id;
        let cancelled = crate::schedules::cancel_slot(&harness.pool, night2).await.unwrap();
        assert!(matches!(cancelled, crate::schedules::CancelSlotOutcome::Cancelled(_)));

        let updated = crate::schedules::update_schedule(
            &harness.pool,
            crate::schedules::UpdateScheduleRequest {
                public_id: schedule.schedule.public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation { shard_count: None },
                capacity_unit: "unit-mut".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(4, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::UpdateScheduleOutcome::Updated { materialized_slots: next, .. } =
            updated
        else {
            panic!("expected updated schedule, got {updated:?}");
        };
        assert_eq!(next[0].slot.starts_at, utc(2026, time::Month::December, 17, 4, 0, 0));

        harness.set_now(utc(2026, time::Month::December, 17, 4, 0, 0));
        let ticked = harness.tick().await;
        assert_eq!(ticked.slots_started, 1);

        let detail = match crate::schedules::get_slot(&harness.pool, next[0].slot.public_id)
            .await
            .unwrap()
        {
            crate::schedules::GetSlotOutcome::Found(detail) => detail,
            crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
        };
        assert_eq!(detail.jobs.len(), 1);
        assert_eq!(detail.jobs[0].kind, database::types::JobKind::Mutation);
        assert_eq!(&*detail.jobs[0].name, "mutation:mut-core");
        assert_eq!(detail.jobs[0].spec_json["duration_seconds"], 3600);
        assert_eq!(detail.jobs[0].spec_json["package"], "core");
    }

    #[tokio::test]
    async fn disabled_project_blocks_enabling_schedule_and_skips_tick_materialization() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 2, 0, 0)).await;
        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Fuzz,
                capacity_unit: "unit-disabled".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(5, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created { schedule, .. } = created else {
            panic!("expected schedule created");
        };

        let disabled_project =
            crate::projects::set_project_enabled(&harness.pool, harness.project_public_id, false)
                .await
                .unwrap();
        assert!(matches!(disabled_project, crate::projects::SetProjectEnabledOutcome::Updated(_)));

        let paused = crate::schedules::set_schedule_enabled(
            &harness.pool,
            schedule.schedule.public_id,
            false,
        )
        .await
        .unwrap();
        assert!(matches!(paused, crate::schedules::SetScheduleEnabledOutcome::Updated(_)));

        let reenable = crate::schedules::set_schedule_enabled(
            &harness.pool,
            schedule.schedule.public_id,
            true,
        )
        .await
        .unwrap();
        assert_eq!(reenable, crate::schedules::SetScheduleEnabledOutcome::ProjectDisabled);

        let update_enabled = crate::schedules::update_schedule(
            &harness.pool,
            crate::schedules::UpdateScheduleRequest {
                public_id: schedule.schedule.public_id,
                kind: crate::schedules::ScheduleKindRequest::Fuzz,
                capacity_unit: "unit-disabled".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(6, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(update_enabled, crate::schedules::UpdateScheduleOutcome::ProjectDisabled);

        harness.client.batch_execute("UPDATE schedules SET enabled = TRUE").await.unwrap();
        harness.set_now(utc(2026, time::Month::December, 20, 2, 0, 0));
        let ticked = harness.tick().await;
        assert_eq!(ticked.materialized, 0);
    }

    async fn sync_mutation_config(harness: &Harness) {
        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024

[[mutation_targets]]
name = "mut-core"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
tool = "cargo_mutants"
package = "core"
scope = ["--jobs", "2"]
default_duration_seconds = 3600
default_overrun_policy = "kill_at_end"
cpu_millicores = 2000
memory_mib = 4096
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));
    }

    #[tokio::test]
    async fn mutation_schedule_rotates_shards_across_full_cycle_and_wraps_cleanly() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_mutation_config(&harness).await;

        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation { shard_count: None },
                capacity_unit: "unit-shard-cycle".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(2, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(7200).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created { schedule, materialized_slots } =
            created
        else {
            panic!("expected mutation schedule created, got {created:?}");
        };
        assert_eq!(
            schedule.schedule.shard_count,
            Some(database::types::MutationShardCount::DEFAULT),
        );
        assert_eq!(schedule.schedule.next_shard, Some(database::types::MutationShardIndex::ZERO));
        let initial_coverage = schedule.shard_coverage.expect("mutation schedule has coverage");
        assert_eq!(initial_coverage.shard_count.get(), 7);
        assert_eq!(initial_coverage.next_shard.get(), 0);
        assert_eq!(initial_coverage.recent_slots_count, 0);
        assert_eq!(initial_coverage.covered_shards, Vec::new());
        assert!(materialized_slots.len() >= 8);
        assert!(
            materialized_slots
                .iter()
                .all(|slot| slot.slot.shard_index.is_none() && slot.slot.shard_count.is_none())
        );

        let worker_id = pair_fuzz_worker(&harness.pool, "unit-mut-shard", 2).await;
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(600))
                .unwrap();
        let mut observed_shards = Vec::new();
        for night in 0_i16..8_i16 {
            let slot_public_id = materialized_slots[usize::try_from(night).unwrap()].slot.public_id;
            let day = u8::try_from(17 + night).unwrap();
            harness.set_now(utc(2026, time::Month::December, day, 2, 0, 0));
            let started = harness.tick().await;
            assert_eq!(started.slots_started, 1);

            let detail =
                match crate::schedules::get_slot(&harness.pool, slot_public_id).await.unwrap() {
                    crate::schedules::GetSlotOutcome::Found(detail) => detail,
                    crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
                };
            let expected_shard = night % 7;
            assert_eq!(
                detail.slot.slot.shard_index.map(database::types::MutationShardIndex::get),
                Some(expected_shard),
            );
            assert_eq!(
                detail.slot.slot.shard_count.map(database::types::MutationShardCount::get),
                Some(7),
            );
            assert_eq!(detail.jobs.len(), 1);
            assert_eq!(detail.jobs[0].spec_json["shard_index"], expected_shard);
            assert_eq!(detail.jobs[0].spec_json["shard_count"], 7);
            observed_shards.push(expected_shard);

            let while_active =
                match crate::schedules::get_schedule(&harness.pool, schedule.schedule.public_id)
                    .await
                    .unwrap()
                {
                    crate::schedules::GetScheduleOutcome::Found(view) => view,
                    crate::schedules::GetScheduleOutcome::NotFound => panic!("schedule missing"),
                };
            assert_eq!(
                while_active.schedule.next_shard.map(database::types::MutationShardIndex::get),
                Some(expected_shard),
            );

            let leased = harness
                .pool
                .write(async move |connection| {
                    database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
                })
                .await
                .unwrap();
            let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = leased else {
                panic!("expected mutation job leased, got {leased:?}");
            };
            mark_running_and_complete(
                &harness.pool,
                &harness.clock,
                worker_id,
                &leased,
                60,
                database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
            )
            .await;

            harness.set_now(utc(2026, time::Month::December, day, 4, 0, 0));
            let ended = harness.tick().await;
            assert_eq!(ended.slots_completed, 1);

            let expected_next = (expected_shard + 1) % 7;
            let current =
                match crate::schedules::get_schedule(&harness.pool, schedule.schedule.public_id)
                    .await
                    .unwrap()
                {
                    crate::schedules::GetScheduleOutcome::Found(view) => view,
                    crate::schedules::GetScheduleOutcome::NotFound => panic!("schedule missing"),
                };
            assert_eq!(
                current.schedule.next_shard.map(database::types::MutationShardIndex::get),
                Some(expected_next),
            );
            let coverage = current.shard_coverage.expect("mutation schedule coverage");
            let expected_recent = u16::try_from((night + 1).min(7)).unwrap();
            assert_eq!(coverage.recent_slots_count, expected_recent);
            assert_eq!(coverage.covered_shards.len(), usize::from(expected_recent));
        }

        assert_eq!(observed_shards, vec![0, 1, 2, 3, 4, 5, 6, 0]);
        let final_schedule =
            match crate::schedules::get_schedule(&harness.pool, schedule.schedule.public_id)
                .await
                .unwrap()
            {
                crate::schedules::GetScheduleOutcome::Found(view) => view,
                crate::schedules::GetScheduleOutcome::NotFound => panic!("schedule missing"),
            };
        let final_coverage = final_schedule.shard_coverage.expect("final coverage");
        let covered: Vec<i16> = final_coverage
            .covered_shards
            .iter()
            .copied()
            .map(database::types::MutationShardIndex::get)
            .collect();
        assert_eq!(covered, vec![0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(final_coverage.next_shard.get(), 1);
    }

    #[tokio::test]
    async fn mutation_sharding_keeps_next_shard_on_failed_worker_lost_incomplete_and_missed_slots()
    {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_mutation_config(&harness).await;

        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation {
                    shard_count: Some(database::types::MutationShardCount::new(4).unwrap()),
                },
                capacity_unit: "unit-mut-retry".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(2, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created { schedule, .. } = created else {
            panic!("expected mutation schedule created");
        };
        let worker_id = pair_fuzz_worker(&harness.pool, "unit-mut-retry", 2).await;
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(600))
                .unwrap();

        let next_shard = async || -> Option<i16> {
            match crate::schedules::get_schedule(&harness.pool, schedule.schedule.public_id)
                .await
                .unwrap()
            {
                crate::schedules::GetScheduleOutcome::Found(view) => {
                    view.schedule.next_shard.map(database::types::MutationShardIndex::get)
                },
                crate::schedules::GetScheduleOutcome::NotFound => panic!("schedule missing"),
            }
        };

        for (day, completion) in [
            (
                17_u8,
                database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
            ),
            (
                18_u8,
                database::queries::ci_runs::JobCompletion::InfraFailed { summary_markdown: None },
            ),
            (
                19_u8,
                database::queries::ci_runs::JobCompletion::Incomplete { summary_markdown: None },
            ),
        ] {
            harness.set_now(utc(2026, time::Month::December, day, 2, 0, 0));
            assert_eq!(harness.tick().await.slots_started, 1);
            let leased = harness
                .pool
                .write(async move |connection| {
                    database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
                })
                .await
                .unwrap();
            let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = leased else {
                panic!("expected mutation job leased");
            };
            assert_eq!(leased.job.spec_json.as_value()["shard_index"], 0);
            mark_running_and_complete(
                &harness.pool,
                &harness.clock,
                worker_id,
                &leased,
                60,
                completion,
            )
            .await;
            harness.set_now(utc(2026, time::Month::December, day, 3, 0, 0));
            assert_eq!(harness.tick().await.slots_completed, 1);
            assert_eq!(next_shard().await, Some(0));
        }

        harness.set_now(utc(2026, time::Month::December, 20, 3, 5, 0));
        assert_eq!(harness.tick().await.slots_missed, 1);
        assert_eq!(next_shard().await, Some(0));

        harness.set_now(utc(2026, time::Month::December, 21, 2, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);
        let leased = harness
            .pool
            .write(async move |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
            })
            .await
            .unwrap();
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = leased else {
            panic!("expected mutation job leased");
        };
        assert_eq!(leased.job.spec_json.as_value()["shard_index"], 0);
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &leased,
            60,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;
        harness.set_now(utc(2026, time::Month::December, 21, 3, 0, 0));
        assert_eq!(harness.tick().await.slots_completed, 1);
        assert_eq!(next_shard().await, Some(1));
    }

    #[tokio::test]
    async fn mutation_sharding_handles_kill_at_end_cancel_edits_and_leaves_fuzz_unaffected() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_mutation_config(&harness).await;

        let fuzz_ok = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Fuzz,
                capacity_unit: "unit-fuzz-noshard".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(2, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created {
            schedule: fuzz_sched,
            materialized_slots: fuzz_slots,
        } = fuzz_ok
        else {
            panic!("expected fuzz schedule created");
        };
        assert!(fuzz_sched.schedule.shard_count.is_none());
        assert!(fuzz_sched.schedule.next_shard.is_none());
        assert!(fuzz_sched.shard_coverage.is_none());

        let mut_created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation {
                    shard_count: Some(database::types::MutationShardCount::new(3).unwrap()),
                },
                capacity_unit: "unit-mut-edge".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(2, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created {
            schedule: mut_sched,
            materialized_slots: mut_slots,
        } = mut_created
        else {
            panic!("expected mutation schedule created");
        };

        let cancelled_night2 =
            crate::schedules::cancel_slot(&harness.pool, mut_slots[1].slot.public_id)
                .await
                .unwrap();
        assert!(matches!(cancelled_night2, crate::schedules::CancelSlotOutcome::Cancelled(_)));

        harness.set_now(utc(2026, time::Month::December, 17, 2, 0, 0));
        let ticked = harness.tick().await;
        assert_eq!(ticked.slots_started, 2);

        let fuzz_detail =
            match crate::schedules::get_slot(&harness.pool, fuzz_slots[0].slot.public_id)
                .await
                .unwrap()
            {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("fuzz slot missing"),
            };
        assert!(fuzz_detail.slot.slot.shard_index.is_none());
        assert!(fuzz_detail.slot.slot.shard_count.is_none());
        assert!(fuzz_detail.jobs[0].spec_json.get("shard_index").is_none());
        assert!(fuzz_detail.jobs[0].spec_json.get("shard_count").is_none());

        let mut_detail =
            match crate::schedules::get_slot(&harness.pool, mut_slots[0].slot.public_id)
                .await
                .unwrap()
            {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("mut slot missing"),
            };
        assert_eq!(
            mut_detail.slot.slot.shard_index.map(database::types::MutationShardIndex::get),
            Some(0),
        );
        assert_eq!(
            mut_detail.slot.slot.shard_count.map(database::types::MutationShardCount::get),
            Some(3),
        );

        let worker_id = pair_fuzz_worker(&harness.pool, "unit-mut-edge", 2).await;
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(600))
                .unwrap();
        let mut completed_mut = false;
        for _ in 0..2 {
            let leased = harness
                .pool
                .write(async move |connection| {
                    database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
                })
                .await
                .unwrap();
            let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = leased else {
                break;
            };
            if leased.job.kind == database::types::JobKind::Mutation {
                completed_mut = true;
            }
            mark_running_and_complete(
                &harness.pool,
                &harness.clock,
                worker_id,
                &leased,
                60,
                database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
            )
            .await;
        }
        assert!(completed_mut);

        harness.set_now(utc(2026, time::Month::December, 17, 3, 0, 0));
        let ended = harness.tick().await;
        assert_eq!(ended.slots_completed, 2);

        let kept_cursor = crate::schedules::update_schedule(
            &harness.pool,
            crate::schedules::UpdateScheduleRequest {
                public_id: mut_sched.schedule.public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation {
                    shard_count: Some(database::types::MutationShardCount::new(3).unwrap()),
                },
                capacity_unit: "unit-mut-edge".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(5, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::UpdateScheduleOutcome::Updated {
            schedule: after_time_edit,
            materialized_slots: next_slots,
        } = kept_cursor
        else {
            panic!("expected schedule updated");
        };
        assert_eq!(
            after_time_edit.schedule.next_shard.map(database::types::MutationShardIndex::get),
            Some(1),
        );

        let night3 = next_slots
            .iter()
            .find(|slot| {
                slot.slot.schedule_date
                    == Some(
                        time::Date::from_calendar_date(2026, time::Month::December, 19).unwrap(),
                    )
            })
            .expect("night 3 slot present");
        harness.set_now(utc(2026, time::Month::December, 19, 5, 0, 0));
        let started_night3 =
            crate::schedules::start_slot_now(&harness.pool, night3.slot.public_id).await.unwrap();
        let crate::schedules::StartSlotNowOutcome::Started { slot: started_slot, .. } =
            started_night3
        else {
            panic!("expected night 3 started");
        };
        assert_eq!(
            started_slot.slot.shard_index.map(database::types::MutationShardIndex::get),
            Some(1),
        );
        assert_eq!(
            started_slot.slot.shard_count.map(database::types::MutationShardCount::get),
            Some(3),
        );

        let changed_count = crate::schedules::update_schedule(
            &harness.pool,
            crate::schedules::UpdateScheduleRequest {
                public_id: mut_sched.schedule.public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation {
                    shard_count: Some(database::types::MutationShardCount::new(5).unwrap()),
                },
                capacity_unit: "unit-mut-edge".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(5, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::UpdateScheduleOutcome::Updated { schedule: resized, .. } =
            changed_count
        else {
            panic!("expected resized schedule");
        };
        assert_eq!(
            resized.schedule.shard_count.map(database::types::MutationShardCount::get),
            Some(5),
        );
        assert_eq!(
            resized.schedule.next_shard.map(database::types::MutationShardIndex::get),
            Some(0),
        );

        let ad_hoc = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Mutation,
                capacity_unit: "unit-adhoc-mut".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 19, 5, 0, 0),
                ends_at: utc(2026, time::Month::December, 19, 6, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(ad_hoc_slot) = ad_hoc else {
            panic!("expected ad-hoc slot booked");
        };
        let ad_hoc_started =
            crate::schedules::start_slot_now(&harness.pool, ad_hoc_slot.slot.public_id)
                .await
                .unwrap();
        let crate::schedules::StartSlotNowOutcome::Started { slot: ad_hoc_active, jobs, .. } =
            ad_hoc_started
        else {
            panic!("expected ad-hoc slot started");
        };
        assert!(ad_hoc_active.slot.shard_index.is_none());
        assert!(ad_hoc_active.slot.shard_count.is_none());
        assert!(jobs[0].spec_json.get("shard_index").is_none());
    }

    #[tokio::test]
    async fn explicit_scope_shard_omits_metadata_and_previous_job_isolates_shards() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        harness
            .client
            .batch_execute(
                "INSERT INTO pairing_tokens (
                   code_rule, token_sha256, labels, created_at, expires_at, consumed_at
                 ) VALUES (
                   'any_run', decode(repeat('44', 32), 'hex'),
                   ARRAY[]::text[],
                   '2026-12-16 00:00:00+00',
                   '2026-12-16 01:00:00+00',
                   '2026-12-16 00:05:00+00'
                 );
                 INSERT INTO workers (
                   code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores,
                   memory_mib, disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman,
                   cap_docker, labels, max_concurrency, paused, accepting_work,
                   created_at, last_heartbeat_at, revoked_at
                 )
                 SELECT
                   'any_run', 'worker-shard-test', id, decode(repeat('55', 32), 'hex'),
                   'online', 'linux',
                   'x86_64', 8, 16384, 102400, TRUE, TRUE, TRUE, FALSE, ARRAY[]::text[],
                   4, FALSE, TRUE, '2026-12-16 00:05:00+00', '2026-12-16 00:05:00+00', NULL
                 FROM pairing_tokens WHERE consumed_at IS NOT NULL;",
            )
            .await
            .unwrap();
        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[mutation_targets]]
name = "mut-rotated"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
tool = "cargo_mutants"
package = "core"
scope = ["--jobs", "2"]
default_duration_seconds = 3600
default_overrun_policy = "kill_at_end"
cpu_millicores = 2000
memory_mib = 4096

[[mutation_targets]]
name = "mut-pinned"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
tool = "cargo_mutants"
package = "pinned"
scope = ["--shard", "1/4", "--jobs", "2"]
default_duration_seconds = 3600
default_overrun_policy = "kill_at_end"
cpu_millicores = 2000
memory_mib = 4096
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation {
                    shard_count: Some(database::types::MutationShardCount::new(2).unwrap()),
                },
                capacity_unit: "unit-explicit-scope".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(2, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created { materialized_slots, .. } = created
        else {
            panic!("expected schedule created");
        };

        let mut rotated_jobs = Vec::new();
        for (night, materialized) in materialized_slots.iter().enumerate().take(3) {
            let slot_id = materialized.slot.public_id;
            let day = u8::try_from(17 + night).unwrap();
            harness.set_now(utc(2026, time::Month::December, day, 2, 0, 0));
            let started = harness.tick().await;
            assert_eq!(started.slots_started, 1);

            let detail = match crate::schedules::get_slot(&harness.pool, slot_id).await.unwrap() {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
            };
            let rotated = detail
                .jobs
                .iter()
                .find(|job| &*job.name == "mutation:mut-rotated")
                .expect("mut-rotated job present")
                .clone();
            let pinned = detail
                .jobs
                .iter()
                .find(|job| &*job.name == "mutation:mut-pinned")
                .expect("mut-pinned job present");
            assert_eq!(rotated.spec_json["shard_index"], night % 2);
            assert_eq!(rotated.spec_json["shard_count"], 2);
            assert!(pinned.spec_json.get("shard_index").is_none());
            assert!(pinned.spec_json.get("shard_count").is_none());
            rotated_jobs.push(rotated);

            let run_id = *detail.run.unwrap().id;
            harness
                .client
                .batch_execute(&format!(
                    "UPDATE jobs
                     SET state = 'leased',
                         attempt = 1,
                         worker_id = (SELECT id FROM workers WHERE name = 'worker-shard-test'),
                         lease_id = 1,
                         lease_expires_at = '2026-12-{day:02} 02:05:00+00',
                         updated_at = '2026-12-{day:02} 02:01:00+00'
                     WHERE run_id = {run_id};
                     UPDATE jobs
                     SET state = 'running',
                         started_at = '2026-12-{day:02} 02:02:00+00',
                         updated_at = '2026-12-{day:02} 02:02:00+00'
                     WHERE run_id = {run_id};
                     UPDATE jobs
                     SET state = 'succeeded',
                         lease_expires_at = NULL,
                         finished_at = '2026-12-{day:02} 02:30:00+00',
                         exit_code = 0,
                         updated_at = '2026-12-{day:02} 02:30:00+00'
                     WHERE run_id = {run_id};",
                ))
                .await
                .unwrap();
            harness.set_now(utc(2026, time::Month::December, day, 3, 0, 0));
            let ended = harness.tick().await;
            assert_eq!(ended.slots_completed, 1);
        }

        let ad_hoc = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Mutation,
                capacity_unit: "unit-explicit-scope".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 20, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 20, 5, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(ad_hoc_slot) = ad_hoc else {
            panic!("expected ad-hoc slot booked");
        };
        harness.set_now(utc(2026, time::Month::December, 20, 4, 0, 0));
        let ad_hoc_started =
            crate::schedules::start_slot_now(&harness.pool, ad_hoc_slot.slot.public_id)
                .await
                .unwrap();
        let crate::schedules::StartSlotNowOutcome::Started { jobs: ad_hoc_jobs, .. } =
            ad_hoc_started
        else {
            panic!("expected ad-hoc slot started");
        };
        let ad_hoc_rotated = ad_hoc_jobs
            .into_iter()
            .find(|job| &*job.name == "mutation:mut-rotated")
            .expect("ad-hoc mut-rotated job");

        let project_id = rotated_jobs[0].id;
        assert!(*project_id > 0);
        let project_row = harness
            .pool
            .read(async move |connection| {
                database::queries::projects::get_by_public_id(connection, harness.project_public_id)
                    .await
            })
            .await
            .unwrap()
            .unwrap();
        let job_0 = rotated_jobs[0].clone();
        let job_1 = rotated_jobs[1].clone();
        let job_2 = rotated_jobs[2].clone();
        let latest = harness
            .pool
            .read(async move |connection| {
                database::queries::runs::latest_completed_mutation_jobs(connection, project_row.id)
                    .await
            })
            .await
            .unwrap()
            .into_rows();
        assert_eq!(latest.len(), 3);
        assert!(!latest.iter().any(|job| job.id == job_0.id));
        assert!(latest.iter().any(|job| job.id == job_1.id));
        assert!(latest.iter().any(|job| job.id == job_2.id));
        let pinned = latest.iter().find(|job| &*job.name == "mutation:mut-pinned").unwrap();
        let wrong_target = harness
            .client
            .execute(
                "INSERT INTO mutation_survivors (target_id, job_id, survivors)
                 VALUES ($1, $2, '[]')",
                &[&*pinned.target_id.unwrap(), &*job_2.id],
            )
            .await
            .unwrap_err();
        assert_eq!(
            wrong_target.as_db_error().unwrap().constraint(),
            Some("mutation_survivors_job")
        );
        let (prev_for_1, prev_for_2, prev_for_ad_hoc) = harness
            .pool
            .read(async move |connection| {
                let p1 = database::queries::runs::previous_mutation_job(
                    connection,
                    project_row.id,
                    &job_1,
                )
                .await?;
                let p2 = database::queries::runs::previous_mutation_job(
                    connection,
                    project_row.id,
                    &job_2,
                )
                .await?;
                let p_adhoc = database::queries::runs::previous_mutation_job(
                    connection,
                    project_row.id,
                    &ad_hoc_rotated,
                )
                .await?;
                Ok((p1, p2, p_adhoc))
            })
            .await
            .unwrap();
        assert_eq!(prev_for_1, None);
        assert_eq!(prev_for_2.map(|row| row.id), Some(job_0.id));
        assert_eq!(prev_for_ad_hoc, None);
    }

    async fn sync_allow_overrun_mutation_config(harness: &Harness) {
        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 60
cpu_millicores = 1000
memory_mib = 1024

[[mutation_targets]]
name = "mut-overrun"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
tool = "cargo_mutants"
package = "core"
scope = ["--jobs", "2"]
default_duration_seconds = 3600
default_overrun_policy = "allow_overrun"
cpu_millicores = 2000
memory_mib = 4096
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));
    }

    #[tokio::test]
    async fn allow_overrun_mutation_continues_past_window_and_preempts_for_booked_slot() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_allow_overrun_mutation_config(&harness).await;

        let token = crate::ci_workers::create_pairing_token(
            &harness.pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                crate::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let paired = crate::ci_workers::pair_worker(
            &harness.pool,
            &token.token,
            database::types::WorkerName::try_from("worker-overrun".to_owned()).unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(10_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Absent,
                true,
                false,
            )
            .with_fuzz(true),
            database::types::ci::Labels::empty(),
            database::types::ci::MaxConcurrency::try_new(1).unwrap(),
            true,
        )
        .await
        .unwrap();
        let crate::ci_workers::PairOutcome::Paired { worker, .. } = paired else {
            panic!("expected worker paired");
        };

        let booked_mut = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Mutation,
                capacity_unit: "unit-overrun".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 2, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 3, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(mut_slot) = booked_mut else {
            panic!("expected mutation slot booked");
        };

        harness.set_now(utc(2026, time::Month::December, 17, 2, 0, 0));
        let started = harness.tick().await;
        assert_eq!(started.slots_started, 1);

        let detail =
            match crate::schedules::get_slot(&harness.pool, mut_slot.slot.public_id).await.unwrap()
            {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
            };
        assert_eq!(detail.jobs.len(), 1);
        assert_eq!(detail.jobs[0].spec_json["overrun_policy"], "allow_overrun");
        let run = detail.run.expect("active slot links to run");

        harness
            .client
            .batch_execute(&format!(
                "UPDATE runs
                 SET state = 'running',
                     version = version + 1,
                     started_at = '2026-12-17 02:01:00+00',
                     updated_at = '2026-12-17 02:01:00+00'
                 WHERE id = {};
                 UPDATE jobs
                 SET state = 'leased',
                     worker_id = {},
                     lease_id = 1,
                     lease_expires_at = '2026-12-17 06:00:00+00',
                     attempt = 1,
                     updated_at = '2026-12-17 02:00:30+00'
                 WHERE id = {};
                 UPDATE jobs
                 SET state = 'running',
                     started_at = '2026-12-17 02:01:00+00',
                     updated_at = '2026-12-17 02:01:00+00'
                 WHERE id = {};",
                *run.id, *worker.id, *detail.jobs[0].id, *detail.jobs[0].id,
            ))
            .await
            .unwrap();

        harness.set_now(utc(2026, time::Month::December, 17, 2, 59, 30));
        let at_grace = harness.tick().await;
        assert_eq!(at_grace.moved_to_stopping, 0);
        assert_eq!(at_grace.preempted, 0);
        assert_eq!(at_grace.slots_completed, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 3, 0, 0));
        let at_end = harness.tick().await;
        assert_eq!(at_end.moved_to_stopping, 0);
        assert_eq!(at_end.preempted, 0);
        assert_eq!(at_end.slots_completed, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 3, 30, 0));
        let overrunning = harness.tick().await;
        assert_eq!(overrunning.moved_to_stopping, 0);
        assert_eq!(overrunning.preempted, 0);
        assert_eq!(overrunning.slots_completed, 0);

        let other_unit = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-other".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 3, 31, 0),
                ends_at: utc(2026, time::Month::December, 17, 4, 31, 0),
            },
        )
        .await
        .unwrap();
        assert!(matches!(other_unit, crate::schedules::BookSlotOutcome::Booked(_)));

        harness.set_now(utc(2026, time::Month::December, 17, 3, 31, 0));
        let other_started = harness.tick().await;
        assert_eq!(other_started.slots_started, 1);
        assert_eq!(other_started.moved_to_stopping, 0);
        assert_eq!(other_started.preempted, 0);

        let next_same_unit = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-overrun".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 5, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(next_slot) = next_same_unit else {
            panic!("expected next slot on same unit booked");
        };

        harness.set_now(utc(2026, time::Month::December, 17, 3, 59, 29));
        let before_preempt = harness.tick().await;
        assert_eq!(before_preempt.moved_to_stopping, 0);
        assert_eq!(before_preempt.preempted, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 3, 59, 30));
        let preempt_grace = harness.tick().await;
        assert_eq!(preempt_grace.moved_to_stopping, 1);
        assert_eq!(preempt_grace.preempted, 0);
        assert_eq!(preempt_grace.slots_completed, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 3, 59, 45));
        let mid_grace = harness.tick().await;
        assert_eq!(mid_grace.moved_to_stopping, 0);
        assert_eq!(mid_grace.preempted, 0);
        assert_eq!(mid_grace.slots_completed, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 4, 0, 0));
        let force_killed = harness.tick().await;
        assert_eq!(force_killed.preempted, 1);
        assert_eq!(force_killed.slots_completed, 1);

        let next_tick = harness.tick().await;
        assert_eq!(next_tick.slots_started, 1);
        let next_detail = match crate::schedules::get_slot(&harness.pool, next_slot.slot.public_id)
            .await
            .unwrap()
        {
            crate::schedules::GetSlotOutcome::Found(detail) => detail,
            crate::schedules::GetSlotOutcome::NotFound => panic!("next slot missing"),
        };
        assert_eq!(next_detail.slot.slot.status, database::types::SlotStatus::Active);
    }

    #[tokio::test]
    async fn allow_overrun_run_with_only_queued_jobs_stops_at_grace_mark() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_allow_overrun_mutation_config(&harness).await;

        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Mutation,
                capacity_unit: "unit-queued".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 2, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 3, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(slot) = booked else {
            panic!("expected mutation slot booked");
        };

        harness.set_now(utc(2026, time::Month::December, 17, 2, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        let detail =
            match crate::schedules::get_slot(&harness.pool, slot.slot.public_id).await.unwrap() {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
            };
        assert_eq!(detail.jobs[0].spec_json["overrun_policy"], "allow_overrun");
        assert_eq!(detail.jobs[0].state, database::types::JobState::Queued);
        let run = detail.run.expect("active slot links to run");

        harness
            .client
            .batch_execute(&format!(
                "UPDATE runs
                 SET state = 'running',
                     version = version + 1,
                     started_at = '2026-12-17 02:01:00+00',
                     updated_at = '2026-12-17 02:01:00+00'
                 WHERE id = {};",
                *run.id,
            ))
            .await
            .unwrap();

        harness.set_now(utc(2026, time::Month::December, 17, 2, 59, 29));
        assert_eq!(harness.tick().await.slots_completed, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 2, 59, 30));
        let at_grace = harness.tick().await;
        assert_eq!(at_grace.moved_to_stopping, 0);
        assert_eq!(at_grace.slots_completed, 1);
    }

    #[tokio::test]
    async fn kill_at_end_mutation_still_stops_at_grace_and_force_kills_at_window_end() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_mutation_config(&harness).await;

        let token = crate::ci_workers::create_pairing_token(
            &harness.pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                crate::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let paired = crate::ci_workers::pair_worker(
            &harness.pool,
            &token.token,
            database::types::WorkerName::try_from("worker-kill".to_owned()).unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(10_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Absent,
                true,
                false,
            )
            .with_fuzz(true),
            database::types::ci::Labels::empty(),
            database::types::ci::MaxConcurrency::try_new(1).unwrap(),
            true,
        )
        .await
        .unwrap();
        let crate::ci_workers::PairOutcome::Paired { worker, .. } = paired else {
            panic!("expected worker paired");
        };

        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Mutation,
                capacity_unit: "unit-kill".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 17, 2, 0, 0),
                ends_at: utc(2026, time::Month::December, 17, 3, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(slot) = booked else {
            panic!("expected mutation slot booked");
        };

        harness.set_now(utc(2026, time::Month::December, 17, 2, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        let detail =
            match crate::schedules::get_slot(&harness.pool, slot.slot.public_id).await.unwrap() {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
            };
        assert_eq!(detail.jobs[0].spec_json["overrun_policy"], "kill_at_end");
        let run = detail.run.expect("active slot links to run");

        harness
            .client
            .batch_execute(&format!(
                "UPDATE runs
                 SET state = 'running',
                     version = version + 1,
                     started_at = '2026-12-17 02:01:00+00',
                     updated_at = '2026-12-17 02:01:00+00'
                 WHERE id = {};
                 UPDATE jobs
                 SET state = 'leased',
                     worker_id = {},
                     lease_id = 1,
                     lease_expires_at = '2026-12-17 04:00:00+00',
                     attempt = 1,
                     updated_at = '2026-12-17 02:00:30+00'
                 WHERE id = {};
                 UPDATE jobs
                 SET state = 'running',
                     started_at = '2026-12-17 02:01:00+00',
                     updated_at = '2026-12-17 02:01:00+00'
                 WHERE id = {};",
                *run.id, *worker.id, *detail.jobs[0].id, *detail.jobs[0].id,
            ))
            .await
            .unwrap();

        harness.set_now(utc(2026, time::Month::December, 17, 2, 59, 30));
        let at_grace = harness.tick().await;
        assert_eq!(at_grace.moved_to_stopping, 1);
        assert_eq!(at_grace.preempted, 0);

        harness.set_now(utc(2026, time::Month::December, 17, 3, 0, 0));
        let at_end = harness.tick().await;
        assert_eq!(at_end.preempted, 1);
        assert_eq!(at_end.slots_completed, 1);
    }

    async fn pair_fuzz_worker(
        pool: &database::Pool,
        name: &str,
        max_concurrency: i16,
    ) -> database::types::WorkerId {
        let token = crate::ci_workers::create_pairing_token(
            pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                crate::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let paired = crate::ci_workers::pair_worker(
            pool,
            &token.token,
            database::types::WorkerName::try_from(name.to_owned()).unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(10_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Absent,
                true,
                false,
            )
            .with_fuzz(true),
            database::types::ci::Labels::empty(),
            database::types::ci::MaxConcurrency::try_new(max_concurrency).unwrap(),
            true,
        )
        .await
        .unwrap();
        let crate::ci_workers::PairOutcome::Paired { worker, .. } = paired else {
            panic!("expected worker paired");
        };
        worker.id
    }

    async fn lease_fuzz_job(
        pool: &database::Pool,
        worker_id: database::types::WorkerId,
    ) -> database::queries::ci_runs::LeaseJobOutcome {
        let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
            .unwrap();
        pool.write(async move |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
        })
        .await
        .unwrap()
    }

    async fn lease_with_budget(
        pool: &database::Pool,
        worker_id: database::types::WorkerId,
    ) -> database::queries::ci_runs::LeaseJobOutcome {
        let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
            .unwrap();
        pool.write(async move |connection| {
            database::queries::ci_runs::lease_next_job_in_lane(
                connection,
                worker_id,
                ttl,
                database::queries::ci_runs::LeaseRequestLane::Build,
            )
            .await
        })
        .await
        .unwrap()
    }

    async fn owner_heartbeat(
        pool: &database::Pool,
        worker_id: database::types::WorkerId,
        applies: database::types::WorkerOwnerBudget,
        (cores, memory_gib): (u32, u32),
        gate: Option<&database::queries::ci_workers::WorkerGateReport>,
    ) {
        let budget = database::queries::ci_workers::WorkerBudget::try_from_raw(
            cores * 1_000,
            memory_gib * 1_024,
            Some(2),
            Some(256),
        )
        .unwrap();
        let headroom = database::queries::ci_workers::WorkerHeadroom::try_from_raw(
            Some(30_000),
            Some(50_000),
            None,
            None,
            Some(false),
        )
        .unwrap();
        let hardware = database::queries::ci_workers::WorkerHardware {
            cpu_cores: database::types::PositiveInteger::try_from(32).unwrap(),
            memory_mib: database::types::PositiveInteger::try_from(61_824).unwrap(),
            disk_free_mib: database::types::NonNegativeBigint::try_from(250_000).unwrap(),
        };
        let capabilities = database::types::ci::WorkerCapabilities::new(
            database::types::ci::NixCapability::Absent,
            true,
            false,
        )
        .with_fuzz(true);
        let report = database::queries::ci_workers::WorkerBudgetReport::SetByOwner(
            database::queries::ci_workers::OwnerBudget { applies, budget },
        );
        let recorded = pool
            .write(async |connection| {
                database::queries::ci_workers::heartbeat_with_gate_and_budget(
                    connection,
                    worker_id,
                    hardware,
                    capabilities,
                    gate.is_none(),
                    None,
                    gate,
                    headroom.as_ref(),
                    report,
                    database::queries::ci_workers::NixDaemonMemoryReport::Unlimited,
                    None,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(recorded, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));
    }

    async fn nightly_mutation_on(
        harness: &Harness,
        worker: &str,
    ) -> database::queries::schedules::SlotRow {
        harness
            .client
            .batch_execute("UPDATE projects SET default_labels = '{homelab-2}'")
            .await
            .unwrap();
        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Mutation { shard_count: None },
                capacity_unit: worker.parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(2, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(3_600).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        let crate::schedules::CreateScheduleOutcome::Created { materialized_slots, .. } = created
        else {
            panic!("expected schedule creation, got {created:?}");
        };
        harness.set_now(utc(2026, time::Month::December, 17, 2, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);
        materialized_slots.into_iter().next().unwrap().slot
    }

    async fn last_run(
        harness: &Harness,
        slot: &database::queries::schedules::SlotRow,
    ) -> database::queries::schedules::ScheduleLastRunLifecycle {
        let schedule = slot.schedule_id.unwrap();
        let mut runs = harness
            .pool
            .read(async |connection| {
                database::queries::schedules::list_last_runs_for_schedules(connection, &[schedule])
                    .await
            })
            .await
            .unwrap();
        runs.remove(&schedule).unwrap().lifecycle
    }

    #[tokio::test]
    async fn a_slot_waits_for_the_machine_it_names_and_says_that_it_was_off() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_allow_overrun_mutation_config(&harness).await;
        pair_fuzz_worker(&harness.pool, "desktop", 4).await;
        let server = pair_fuzz_worker(&harness.pool, "server", 4).await;
        let slot = nightly_mutation_on(&harness, "desktop").await;

        assert!(matches!(
            lease_fuzz_job(&harness.pool, server).await,
            database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob,
        ));

        harness.set_now(utc(2026, time::Month::December, 17, 2, 59, 30));
        let stale = harness
            .pool
            .write(async |connection| {
                database::queries::ci_workers::mark_stale_workers_offline(
                    connection,
                    std::time::Duration::from_secs(120),
                    std::num::NonZeroU16::new(8).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(stale, 2);
        assert_eq!(harness.tick().await.slots_completed, 1);
        let lifecycle = last_run(&harness, &slot).await;
        assert_eq!(lifecycle.state(), database::types::RunState::Cancelled);
        assert_eq!(
            lifecycle.failure_reason(),
            Some(
                "Not started before its slot ended: desktop is offline since \
                 2026-12-17 01:00 UTC"
            ),
        );
        let readings = harness.pool.read(crate::delivery::read).await.unwrap();
        let failing: Vec<f64> = readings
            .iter()
            .filter(|reading| reading.metric == crate::delivery::SCHEDULE_FAILING_SLOTS)
            .map(|reading| reading.value)
            .collect();
        assert_eq!(failing, [1.0]);
    }

    #[tokio::test]
    async fn a_batch_job_waits_for_the_budget_that_the_owner_leaves_it() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_allow_overrun_mutation_config(&harness).await;
        let desktop = pair_fuzz_worker(&harness.pool, "desktop", 4).await;
        let slot = nightly_mutation_on(&harness, "desktop").await;

        let present = database::types::WorkerOwnerBudget::Present;
        owner_heartbeat(&harness.pool, desktop, present, (8, 3), None).await;
        assert!(matches!(
            lease_with_budget(&harness.pool, desktop).await,
            database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob,
        ));

        let away = database::types::WorkerOwnerBudget::Away;
        owner_heartbeat(&harness.pool, desktop, away, (24, 40), None).await;
        let leased = lease_with_budget(&harness.pool, desktop).await;
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = leased else {
            panic!("the away budget holds the run, got {leased:?}");
        };
        let size = leased.budget_footprint.unwrap();
        assert_eq!((*size.expected_memory_mib, *size.expected_cores_millicores), (4_096, 2_000));

        harness.set_now(utc(2026, time::Month::December, 17, 2, 30, 0));
        let expired = harness
            .pool
            .write(async |connection| {
                database::queries::ci_runs::expire_stale_leases_detailed(
                    connection,
                    std::num::NonZeroU16::new(8).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(expired.total(), 1);
        assert_eq!(
            last_run(&harness, &slot).await.failure_reason(),
            Some(
                "`desktop` did not report this run's results; it last reported at \
                 2026-12-17 02:00 UTC."
            ),
        );
    }

    #[tokio::test]
    async fn a_slot_says_that_the_owners_budget_was_too_small() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_allow_overrun_mutation_config(&harness).await;
        let desktop = pair_fuzz_worker(&harness.pool, "desktop", 4).await;
        let slot = nightly_mutation_on(&harness, "desktop").await;
        harness.set_now(utc(2026, time::Month::December, 17, 2, 59, 30));
        let present = database::types::WorkerOwnerBudget::Present;
        owner_heartbeat(&harness.pool, desktop, present, (8, 3), None).await;
        assert_eq!(harness.tick().await.slots_completed, 1);
        assert_eq!(
            last_run(&harness, &slot).await.failure_reason(),
            Some(
                "Not started before its slot ended: desktop: its budget with its owner present \
                 is below 4.0 GiB and 2.0 cores"
            ),
        );
    }

    #[tokio::test]
    async fn a_slot_says_what_the_owners_machine_was_busy_with() {
        let harness = Harness::new(utc(2026, time::Month::December, 17, 1, 0, 0)).await;
        sync_allow_overrun_mutation_config(&harness).await;
        let desktop = pair_fuzz_worker(&harness.pool, "desktop", 4).await;
        let slot = nightly_mutation_on(&harness, "desktop").await;
        harness.set_now(utc(2026, time::Month::December, 17, 2, 59, 30));
        let gate = database::queries::ci_workers::WorkerGateReport {
            kind: database::types::WorkerGateKind::Process,
            reason: database::types::ci::GateReason::parse("veto process active").unwrap(),
        };
        let away = database::types::WorkerOwnerBudget::Away;
        owner_heartbeat(&harness.pool, desktop, away, (24, 40), Some(&gate)).await;
        assert!(matches!(
            lease_with_budget(&harness.pool, desktop).await,
            database::queries::ci_runs::LeaseJobOutcome::WorkerNotEligible,
        ));
        assert_eq!(harness.tick().await.slots_completed, 1);
        let lifecycle = last_run(&harness, &slot).await;
        assert_eq!(lifecycle.state(), database::types::RunState::Cancelled);
        assert_eq!(
            lifecycle.failure_reason(),
            Some("Not started before its slot ended: waiting for desktop: veto process active"),
        );
    }

    async fn mark_running_and_complete(
        pool: &database::Pool,
        clock: &std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
        worker_id: database::types::WorkerId,
        leased: &database::queries::ci_runs::LeasedJob,
        elapsed_seconds: i64,
        outcome: database::queries::ci_runs::JobCompletion,
    ) {
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(600))
                .unwrap();
        let job_id = leased.job.id;
        let lease_id = leased.lease_id;
        let renewed = pool
            .write(async move |connection| {
                database::queries::ci_runs::renew_lease(
                    connection, worker_id, job_id, lease_id, ttl, true,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

        *clock.lock().unwrap() += time::Duration::seconds(elapsed_seconds);

        let completed = pool
            .write(async move |connection| {
                database::queries::ci_runs::complete_job_with_summary(
                    connection, worker_id, job_id, lease_id, &outcome, None, None, None, None,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(
            completed,
            database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
        ));
    }

    #[tokio::test]
    async fn scheduled_fuzz_budgets_at_lease_time_with_overhead_delays_and_crash_redistribution() {
        let harness = Harness::new(utc(2026, time::Month::December, 18, 3, 55, 0)).await;
        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "t1"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t1"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t2"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t2"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t3"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t3"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t4"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t4"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        let worker_id = pair_fuzz_worker(&harness.pool, "unit-budget", 1).await;
        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-budget".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 18, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 18, 4, 20, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(slot) = booked else {
            panic!("expected slot booked");
        };

        harness.set_now(utc(2026, time::Month::December, 18, 4, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        let before_lease =
            match crate::schedules::get_slot(&harness.pool, slot.slot.public_id).await.unwrap() {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
            };
        assert_eq!(before_lease.jobs.len(), 4);
        for job in &before_lease.jobs {
            assert!(job.spec_json.get("duration_seconds").is_none());
        }

        harness.set_now(utc(2026, time::Month::December, 18, 4, 2, 0));
        let database::queries::ci_runs::LeaseJobOutcome::Leased(first) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected first fuzz job leased");
        };
        assert_eq!(first.job.name.as_str(), "fuzz:t1");
        assert_eq!(first.job.spec_json.as_value()["duration_seconds"], 237);

        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &first,
            30,
            database::queries::ci_runs::JobCompletion::Crashed {
                exit_code: Some(77),
                summary_markdown: None,
            },
        )
        .await;

        let database::queries::ci_runs::LeaseJobOutcome::Leased(second) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected second fuzz job leased");
        };
        assert_eq!(second.job.name.as_str(), "fuzz:t2");
        assert_eq!(second.job.spec_json.as_value()["duration_seconds"], 315);

        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &second,
            315 + 15,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;

        let database::queries::ci_runs::LeaseJobOutcome::Leased(third) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected third fuzz job leased");
        };
        assert_eq!(third.job.name.as_str(), "fuzz:t3");
        assert_eq!(third.job.spec_json.as_value()["duration_seconds"], 320);

        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &third,
            320 + 20,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;

        let database::queries::ci_runs::LeaseJobOutcome::Leased(fourth) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected fourth fuzz job leased");
        };
        assert_eq!(fourth.job.name.as_str(), "fuzz:t4");
        assert_eq!(fourth.job.spec_json.as_value()["duration_seconds"], 325);

        let finish_time = *harness.clock.lock().unwrap()
            + time::Duration::seconds(325 + i64::from(scheduler::DEFAULT_FUZZ_OVERHEAD_SECONDS));
        assert!(finish_time <= utc(2026, time::Month::December, 18, 4, 19, 30));

        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &fourth,
            325 + 15,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;
        assert_eq!(harness.tick().await.slots_completed, 1);
    }

    #[tokio::test]
    async fn released_scheduled_fuzz_job_re_leases_first_with_remaining_window_budget() {
        let harness = Harness::new(utc(2026, time::Month::December, 18, 3, 55, 0)).await;
        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "t1"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t1"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t2"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t2"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t3"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t3"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));
        let worker_id = pair_fuzz_worker(&harness.pool, "unit-release", 1).await;
        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-release".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 18, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 18, 6, 0, 0),
            },
        )
        .await
        .unwrap();
        assert!(matches!(booked, crate::schedules::BookSlotOutcome::Booked(_)));

        harness.set_now(utc(2026, time::Month::December, 18, 4, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        harness.set_now(utc(2026, time::Month::December, 18, 5, 25, 0));
        let database::queries::ci_runs::LeaseJobOutcome::Leased(first) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected t1 leased");
        };
        assert_eq!(first.job.name.as_str(), "fuzz:t1");
        assert_eq!(first.job.spec_json.as_value()["duration_seconds"], 665);

        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(600))
                .unwrap();
        let first_id = first.job.id;
        let first_lease_id = first.lease_id;
        let renewed = harness
            .pool
            .write(async move |connection| {
                database::queries::ci_runs::renew_lease(
                    connection,
                    worker_id,
                    first_id,
                    first_lease_id,
                    ttl,
                    true,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

        harness.set_now(utc(2026, time::Month::December, 18, 5, 29, 0));
        let released = harness
            .pool
            .write(async move |connection| {
                database::queries::ci_runs::release_lease(
                    connection,
                    worker_id,
                    first_id,
                    first_lease_id,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(
            released,
            database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { .. }
        ));

        harness.set_now(utc(2026, time::Month::December, 18, 5, 30, 0));
        let database::queries::ci_runs::LeaseJobOutcome::Leased(second_lease) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected released job t1 re-leased immediately");
        };
        assert_eq!(second_lease.job.id, first_id);
        assert_eq!(second_lease.job.name.as_str(), "fuzz:t1");
        assert_eq!(*second_lease.job.attempt, 2);
        assert_eq!(second_lease.job.spec_json.as_value()["duration_seconds"], 565);
    }

    #[tokio::test]
    async fn short_window_rotates_skipped_and_least_run_fuzz_targets_across_nights() {
        let harness = Harness::new(utc(2026, time::Month::December, 18, 2, 0, 0)).await;
        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "t1"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t1"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t2"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t2"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t3"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t3"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t4"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t4"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));
        let worker_id = pair_fuzz_worker(&harness.pool, "unit-rotate", 1).await;

        let created = crate::schedules::create_schedule(
            &harness.pool,
            crate::schedules::CreateScheduleRequest {
                project_public_id: harness.project_public_id,
                kind: crate::schedules::ScheduleKindRequest::Fuzz,
                capacity_unit: "unit-rotate".parse().unwrap(),
                days_of_week: database::types::DaysOfWeekMask::EVERY_DAY,
                start_minute_of_day: database::types::MinuteOfDay::from_hour_minute(4, 0).unwrap(),
                time_zone: "UTC".parse().unwrap(),
                duration_seconds: database::types::ScheduleDurationSeconds::new(100).unwrap(),
                enabled: true,
            },
        )
        .await
        .unwrap();
        assert!(matches!(created, crate::schedules::CreateScheduleOutcome::Created { .. }));

        harness.set_now(utc(2026, time::Month::December, 18, 4, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(n1_first) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("night 1 first target");
        };
        assert_eq!(n1_first.job.name.as_str(), "fuzz:t1");
        assert_eq!(n1_first.job.spec_json.as_value()["duration_seconds"], 10);
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &n1_first,
            35,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;

        let database::queries::ci_runs::LeaseJobOutcome::Leased(n1_second) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("night 1 second target");
        };
        assert_eq!(n1_second.job.name.as_str(), "fuzz:t2");
        assert_eq!(n1_second.job.spec_json.as_value()["duration_seconds"], 10);
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &n1_second,
            15,
            database::queries::ci_runs::JobCompletion::Crashed {
                exit_code: Some(77),
                summary_markdown: None,
            },
        )
        .await;

        assert_eq!(
            lease_fuzz_job(&harness.pool, worker_id).await,
            database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob
        );

        harness.set_now(utc(2026, time::Month::December, 18, 4, 1, 40));
        assert_eq!(harness.tick().await.slots_completed, 1);

        harness.set_now(utc(2026, time::Month::December, 19, 4, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(n2_first) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("night 2 first target");
        };
        assert_eq!(n2_first.job.name.as_str(), "fuzz:t3");
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &n2_first,
            35,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;

        let database::queries::ci_runs::LeaseJobOutcome::Leased(n2_second) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("night 2 second target");
        };
        assert_eq!(n2_second.job.name.as_str(), "fuzz:t4");
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &n2_second,
            35,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;

        harness.set_now(utc(2026, time::Month::December, 19, 4, 1, 40));
        assert_eq!(harness.tick().await.slots_completed, 1);

        harness.set_now(utc(2026, time::Month::December, 20, 4, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(n3_first) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("night 3 first target");
        };
        assert_eq!(n3_first.job.name.as_str(), "fuzz:t2");
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &n3_first,
            35,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;

        let database::queries::ci_runs::LeaseJobOutcome::Leased(n3_second) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("night 3 second target");
        };
        assert_eq!(n3_second.job.name.as_str(), "fuzz:t1");
    }

    #[tokio::test]
    async fn rerun_of_never_leased_scheduled_fuzz_job_after_slot_end_uses_target_default() {
        let harness = Harness::new(utc(2026, time::Month::December, 18, 3, 55, 0)).await;
        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "t1"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t1"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 60

[[fuzz_targets]]
name = "t2"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/bin/t2"
cpu_millicores = 1000
memory_mib = 1024
default_duration_seconds = 45
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));
        let worker_id = pair_fuzz_worker(&harness.pool, "unit-rerun", 1).await;
        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-rerun".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 18, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 18, 4, 1, 40),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(slot) = booked else {
            panic!("expected slot booked");
        };

        harness.set_now(utc(2026, time::Month::December, 18, 4, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(first) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected t1 leased");
        };
        assert_eq!(first.job.name.as_str(), "fuzz:t1");
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &first,
            60,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;
        assert_eq!(
            lease_fuzz_job(&harness.pool, worker_id).await,
            database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob
        );

        harness.set_now(utc(2026, time::Month::December, 18, 4, 1, 40));
        assert_eq!(harness.tick().await.slots_completed, 1);

        let detail =
            match crate::schedules::get_slot(&harness.pool, slot.slot.public_id).await.unwrap() {
                crate::schedules::GetSlotOutcome::Found(detail) => detail,
                crate::schedules::GetSlotOutcome::NotFound => panic!("slot missing"),
            };
        let Some(never_leased) = detail.jobs.iter().find(|job| job.name.as_str() == "fuzz:t2")
        else {
            panic!("fuzz:t2 job missing");
        };
        assert!(never_leased.state.ended_without_success());
        assert!(never_leased.spec_json.get("duration_seconds").is_none());

        let rerun = crate::ci_runs::rerun_job(&harness.pool, never_leased.id).await.unwrap();
        assert!(matches!(rerun, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));

        let database::queries::ci_runs::LeaseJobOutcome::Leased(rerun_lease) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected rerun t2 leased");
        };
        assert_eq!(rerun_lease.job.id, never_leased.id);
        assert_eq!(rerun_lease.job.spec_json.as_value()["duration_seconds"], 45);
    }

    #[tokio::test]
    async fn saturated_ci_slots_do_not_starve_dedicated_batch_slot_while_ci_keeps_priority() {
        let harness = Harness::new(utc(2026, time::Month::December, 18, 3, 55, 0)).await;
        let worker_id = pair_fuzz_worker(&harness.pool, "unit-batch-gap", 1).await;

        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-batch-gap".parse().unwrap(),
                starts_at: utc(2026, time::Month::December, 18, 4, 0, 0),
                ends_at: utc(2026, time::Month::December, 18, 6, 0, 0),
            },
        )
        .await
        .unwrap();
        assert!(matches!(booked, crate::schedules::BookSlotOutcome::Booked(_)));

        harness.set_now(utc(2026, time::Month::December, 18, 4, 0, 0));
        assert_eq!(harness.tick().await.slots_started, 1);

        let project = harness
            .pool
            .read(async |connection| {
                database::queries::projects::get_by_public_id(connection, harness.project_public_id)
                    .await
            })
            .await
            .unwrap()
            .unwrap();
        harness
            .pool
            .write(async move |connection| {
                let run = database::queries::runs::insert_run(
                    connection,
                    &database::queries::runs::NewRun {
                        project_id: project.id,
                        trigger_event: database::types::RunTriggerEvent::Manual,
                        ref_name: "refs/heads/main".parse().unwrap(),
                        head_sha: "1".repeat(40).parse().unwrap(),
                        base_sha: None,
                        pr_number: None,
                        actor: "lorenzolfm".parse().unwrap(),
                    },
                )
                .await?;
                let ci_jobs = vec![
                    database::queries::runs::NewJob {
                        run_id: run.id,
                        target_id: None,
                        name: "ci-1".parse().unwrap(),
                        kind: database::types::JobKind::Step,
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    },
                    database::queries::runs::NewJob {
                        run_id: run.id,
                        target_id: None,
                        name: "ci-2".parse().unwrap(),
                        kind: database::types::JobKind::Step,
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    },
                ];
                database::queries::runs::insert_jobs(connection, &ci_jobs).await
            })
            .await
            .unwrap();

        let database::queries::ci_runs::LeaseJobOutcome::Leased(first) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("CI job must lease first while CI slot is free");
        };
        assert_eq!(first.job.name.as_str(), "ci-1");

        let database::queries::ci_runs::LeaseJobOutcome::Leased(second) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("free batch slot must lease fuzz job even while CI job ci-2 is queued");
        };
        assert_eq!(second.job.kind, database::types::JobKind::Fuzz);
        assert!(second.job.spec_json.as_value()["duration_seconds"].as_u64().unwrap() > 0);

        assert_eq!(
            lease_fuzz_job(&harness.pool, worker_id).await,
            database::queries::ci_runs::LeaseJobOutcome::AtCapacity
        );
    }

    async fn run_fuzz_slot(
        harness: &Harness,
        worker_id: database::types::WorkerId,
        starts_at: time::OffsetDateTime,
        first_job: database::queries::ci_runs::JobCompletion,
    ) -> (database::types::Uuidv7, database::types::JobName) {
        let ends_at = starts_at + time::Duration::hours(1);
        harness.set_now(starts_at);
        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "unit-reason".parse().unwrap(),
                starts_at,
                ends_at,
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(view) = booked else {
            panic!("expected slot booked, got {booked:?}");
        };
        assert_eq!(view.run, None);
        assert_eq!(harness.tick().await.slots_started, 1);
        let leased = lease_fuzz_job(&harness.pool, worker_id).await;
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = leased else {
            panic!("expected the first fuzz job leased, got {leased:?}");
        };
        mark_running_and_complete(&harness.pool, &harness.clock, worker_id, &leased, 1, first_job)
            .await;
        harness.set_now(ends_at - time::Duration::seconds(30));
        assert_eq!(harness.tick().await.slots_completed, 1);
        (view.slot.public_id, leased.job.name)
    }

    #[tokio::test]
    async fn each_slot_keeps_the_failure_reason_of_its_own_run() {
        let day = |hour| utc(2026, time::Month::December, 18, hour, 0, 0);
        let harness = Harness::new(day(1)).await;
        let worker_id = pair_fuzz_worker(&harness.pool, "unit-reason", 1).await;
        let failed = |summary: Option<&str>| database::queries::ci_runs::JobCompletion::Failed {
            exit_code: std::num::NonZeroI32::new(1),
            summary_markdown: summary
                .map(|text| database::types::SummaryMarkdown::try_from(text.to_owned()).unwrap()),
        };

        let refusal = failed(Some("\n  batch admission denied on unit-reason  \nsecond line"));
        let (refused, _) = run_fuzz_slot(&harness, worker_id, day(1), refusal).await;
        let (unexplained, unexplained_job) =
            run_fuzz_slot(&harness, worker_id, day(3), failed(None)).await;
        let succeeded =
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
        let (unfinished, _) = run_fuzz_slot(&harness, worker_id, day(5), succeeded).await;

        let listed = crate::schedules::list_slots(
            &harness.pool,
            crate::schedules::ListSlotsRequest {
                range: crate::schedules::SlotRange::new(day(0), day(7)).unwrap(),
                project_public_id: Some(harness.project_public_id),
                capacity_unit: Some("unit-reason".parse().unwrap()),
                exclude_cancelled: false,
                limit: std::num::NonZeroU16::new(10).unwrap(),
            },
        )
        .await
        .unwrap();
        let crate::schedules::ListSlotsOutcome::Listed(views) = listed else {
            panic!("expected slots listed, got {listed:?}");
        };
        assert_eq!(views.len(), 3);
        for view in views {
            let found =
                crate::schedules::get_slot(&harness.pool, view.slot.public_id).await.unwrap();
            let crate::schedules::GetSlotOutcome::Found(detail) = found else {
                panic!("expected slot found, got {found:?}");
            };
            assert_eq!(detail.slot, view);
            let run = view.run.unwrap();
            assert_eq!(run.state, database::types::RunState::Failed);
            let reason = run.failure_reason.unwrap();
            if view.slot.public_id == refused {
                assert_eq!(reason, "batch admission denied on unit-reason");
            } else if view.slot.public_id == unexplained {
                assert_eq!(reason, format!("{} ended as failed", unexplained_job.as_str()));
            } else {
                assert_eq!(view.slot.public_id, unfinished);
                assert!(reason.starts_with("Not started before its slot ended: "), "{reason}");
            }
        }
    }

    async fn upsert_idle_project(
        pool: &database::Pool,
        slug: &str,
        repo_id: i64,
        toml: &str,
    ) -> database::queries::projects::ProjectRow {
        let crate::projects::UpsertProjectOutcome::Upserted(project) = crate::projects::upsert(
            pool,
            database::queries::projects::UpsertProject {
                slug: slug.parse().unwrap(),
                github_owner: "lorenzolfm".parse().unwrap(),
                github_repo: slug.parse().unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(42).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ProjectVisibility::Public,
                trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
            },
        )
        .await
        .unwrap() else {
            panic!("expected upserted project {slug}");
        };
        let synced = crate::projects::sync_config(pool, project.slug.clone(), toml).await.unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));
        *project
    }

    #[tokio::test]
    async fn idle_fuzzing_rotates_fairly_across_projects_and_skips_ineligible_targets() {
        let base = utc(2026, time::Month::December, 19, 10, 0, 0);
        let harness = Harness::new(base).await;
        let worker_id = pair_fuzz_worker(&harness.pool, "homelab-2", 2).await;

        let first_toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 120
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true

[[fuzz_targets]]
name = "beta"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_beta"
default_duration_seconds = 120
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true

[[fuzz_targets]]
name = "gamma"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_gamma"
default_duration_seconds = 120
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = false
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), first_toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        let second_toml = r#"
[project]
slug = "idle-second"
repo_url = "https://github.com/lorenzolfm/idle-second"
default_branch = "main"

[[fuzz_targets]]
name = "delta"
image = "ghcr.io/lorenzolfm/idle-second:latest"
binary = "/usr/local/bin/fuzz_delta"
default_duration_seconds = 120
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true
"#;
        let second_project =
            upsert_idle_project(&harness.pool, "idle-second", 255, second_toml).await;

        let mut seen: Vec<(i64, String)> = Vec::new();
        for step in 0..4_i64 {
            harness.set_now(base + time::Duration::minutes(step * 10));
            let tick = harness.tick().await;
            assert_eq!(tick.idle_started, 1);

            let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) =
                lease_fuzz_job(&harness.pool, worker_id).await
            else {
                panic!("expected idle fuzz job leased on step {step}");
            };
            assert_eq!(leased.job.kind, database::types::JobKind::Fuzz);
            assert_ne!(leased.job.name.as_str(), "fuzz:gamma");

            let run_row = harness
                .client
                .query_one(
                    "SELECT project_id, trigger_event::text FROM runs WHERE id = $1",
                    &[&*leased.job.run_id],
                )
                .await
                .unwrap();
            let project_id: i64 = run_row.get(0);
            let trigger_event: String = run_row.get(1);
            assert_eq!(trigger_event, "idle");
            seen.push((project_id, leased.job.name.as_str().to_owned()));

            mark_running_and_complete(
                &harness.pool,
                &harness.clock,
                worker_id,
                &leased,
                30,
                database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
            )
            .await;
        }

        let first_two_projects: std::collections::BTreeSet<i64> =
            seen.iter().take(2).map(|(pid, _)| *pid).collect();
        assert_eq!(first_two_projects.len(), 2);
        assert!(first_two_projects.contains(&*second_project.id));

        let first_proj_targets: std::collections::BTreeSet<&str> = seen
            .iter()
            .filter(|(pid, _)| *pid != *second_project.id)
            .map(|(_, name)| name.as_str())
            .collect();
        assert_eq!(
            first_proj_targets,
            std::collections::BTreeSet::from(["fuzz:alpha", "fuzz:beta"]),
        );
    }

    #[tokio::test]
    async fn idle_fuzzing_preempts_30s_before_booked_slot_and_hands_off_cleanly() {
        let day = |hour, min, sec| utc(2026, time::Month::December, 19, hour, min, sec);
        let harness = Harness::new(day(3, 30, 0)).await;
        let worker_id = pair_fuzz_worker(&harness.pool, "homelab-2", 2).await;

        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 3600
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        let booked = crate::schedules::book_slot(
            &harness.pool,
            crate::schedules::BookSlotRequest {
                project_public_id: harness.project_public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "homelab-2".parse().unwrap(),
                starts_at: day(4, 0, 0),
                ends_at: day(5, 0, 0),
            },
        )
        .await
        .unwrap();
        let crate::schedules::BookSlotOutcome::Booked(slot_view) = booked else {
            panic!("expected booked slot");
        };

        let idle_tick = harness.tick().await;
        assert_eq!(idle_tick.idle_started, 1);
        assert_eq!(idle_tick.slots_started, 0);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected idle fuzz job leased");
        };
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(3600))
                .unwrap();
        let job_id = leased.job.id;
        let lease_id = leased.lease_id;
        let renewed = harness
            .pool
            .write(async move |connection| {
                database::queries::ci_runs::renew_lease(
                    connection, worker_id, job_id, lease_id, ttl, true,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

        harness.set_now(day(3, 59, 30));
        let grace_tick = harness.tick().await;
        assert_eq!(grace_tick.moved_to_stopping, 1);
        assert_eq!(grace_tick.slots_started, 0);
        assert_eq!(grace_tick.idle_started, 0);

        let job_state: String = harness
            .client
            .query_one("SELECT state::text FROM jobs WHERE id = $1", &[&*leased.job.id])
            .await
            .unwrap()
            .get(0);
        assert_eq!(job_state, "stopping");

        harness.set_now(day(4, 0, 0));
        let handoff_tick = harness.tick().await;
        assert_eq!(handoff_tick.preempted, 1);
        assert_eq!(handoff_tick.slots_started, 0);
        assert_eq!(handoff_tick.idle_started, 0);

        let idle_job_state: String = harness
            .client
            .query_one("SELECT state::text FROM jobs WHERE id = $1", &[&*leased.job.id])
            .await
            .unwrap()
            .get(0);
        assert_eq!(idle_job_state, "preempted");

        let booked_start_tick = harness.tick().await;
        assert_eq!(booked_start_tick.slots_started, 1);
        assert_eq!(booked_start_tick.idle_started, 0);

        let crate::schedules::GetSlotOutcome::Found(detail) =
            crate::schedules::get_slot(&harness.pool, slot_view.slot.public_id).await.unwrap()
        else {
            panic!("booked slot missing");
        };
        assert_eq!(detail.slot.slot.status, database::types::SlotStatus::Active);
    }

    #[tokio::test]
    async fn early_booked_slot_completion_hands_off_to_idle_run_trimmed_to_next_slot() {
        let day = |hour, min, sec| utc(2026, time::Month::December, 19, hour, min, sec);
        let harness = Harness::new(day(4, 0, 0)).await;
        let worker_id = pair_fuzz_worker(&harness.pool, "homelab-2", 2).await;

        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 3600
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        for (start_h, start_m, end_h, end_m) in [(4, 0, 5, 0), (5, 30, 6, 30)] {
            let booked = crate::schedules::book_slot(
                &harness.pool,
                crate::schedules::BookSlotRequest {
                    project_public_id: harness.project_public_id,
                    kind: database::types::BatchKind::Fuzz,
                    capacity_unit: "homelab-2".parse().unwrap(),
                    starts_at: day(start_h, start_m, 0),
                    ends_at: day(end_h, end_m, 0),
                },
            )
            .await
            .unwrap();
            assert!(matches!(booked, crate::schedules::BookSlotOutcome::Booked(_)));
        }

        let start_tick = harness.tick().await;
        assert_eq!(start_tick.slots_started, 1);
        assert_eq!(start_tick.idle_started, 0);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(first_job) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected booked slot job leased");
        };
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            worker_id,
            &first_job,
            60,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;

        harness.set_now(day(4, 15, 0));
        let handoff = harness.tick().await;
        assert_eq!(handoff.slots_completed, 1);
        assert_eq!(handoff.idle_started, 1);

        let idle_job_row = harness
            .client
            .query_one(
                "SELECT j.spec_json::text
                 FROM jobs j
                 INNER JOIN runs r ON r.id = j.run_id
                 WHERE r.trigger_event = 'idle'
                 ORDER BY r.id DESC
                 LIMIT 1",
                &[],
            )
            .await
            .unwrap();
        let spec_text: String = idle_job_row.get(0);
        let spec: serde_json::Value = serde_json::from_str(&spec_text).unwrap();
        let idle_ends_at = spec["idle_window_ends_at"].as_i64().unwrap();
        assert!(idle_ends_at <= day(5, 30, 0).unix_timestamp());
    }

    #[tokio::test]
    async fn idle_fuzzing_yields_under_ci_pressure_and_respects_worker_batch_lane() {
        let base = utc(2026, time::Month::December, 19, 12, 0, 0);
        let harness = Harness::new(base).await;
        let worker_id = pair_fuzz_worker(&harness.pool, "homelab-2", 2).await;

        let toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        let project = harness
            .pool
            .read(async |connection| {
                database::queries::projects::get_by_public_id(connection, harness.project_public_id)
                    .await
            })
            .await
            .unwrap()
            .unwrap();

        let ci_run_id = harness
            .pool
            .write(async move |connection| {
                let run = database::queries::runs::insert_run(
                    connection,
                    &database::queries::runs::NewRun {
                        project_id: project.id,
                        trigger_event: database::types::RunTriggerEvent::Manual,
                        ref_name: "refs/heads/main".parse().unwrap(),
                        head_sha: "2".repeat(40).parse().unwrap(),
                        base_sha: None,
                        pr_number: None,
                        actor: "lorenzolfm".parse().unwrap(),
                    },
                )
                .await?;
                database::queries::runs::insert_jobs(
                    connection,
                    &[database::queries::runs::NewJob {
                        run_id: run.id,
                        target_id: None,
                        name: "ci-pressure".parse().unwrap(),
                        kind: database::types::JobKind::Step,
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    }],
                )
                .await?;
                Ok(run.id)
            })
            .await
            .unwrap();

        let under_ci = harness.tick().await;
        assert_eq!(under_ci.idle_started, 0);

        harness
            .pool
            .write(async move |connection| {
                database::queries::schedules::force_kill_run_for_slot(connection, ci_run_id).await
            })
            .await
            .unwrap();

        let started = harness.tick().await;
        assert_eq!(started.idle_started, 1);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(idle_lease) =
            lease_fuzz_job(&harness.pool, worker_id).await
        else {
            panic!("expected idle job leased");
        };
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(3600))
                .unwrap();
        let idle_job_id = idle_lease.job.id;
        let idle_lease_id = idle_lease.lease_id;
        let renewed = harness
            .pool
            .write(async move |connection| {
                database::queries::ci_runs::renew_lease(
                    connection,
                    worker_id,
                    idle_job_id,
                    idle_lease_id,
                    ttl,
                    true,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

        let project_id = project.id;
        let ci_run_2 = harness
            .pool
            .write(async move |connection| {
                let run = database::queries::runs::insert_run(
                    connection,
                    &database::queries::runs::NewRun {
                        project_id,
                        trigger_event: database::types::RunTriggerEvent::Manual,
                        ref_name: "refs/heads/main".parse().unwrap(),
                        head_sha: "3".repeat(40).parse().unwrap(),
                        base_sha: None,
                        pr_number: None,
                        actor: "lorenzolfm".parse().unwrap(),
                    },
                )
                .await?;
                database::queries::runs::insert_jobs(
                    connection,
                    &[database::queries::runs::NewJob {
                        run_id: run.id,
                        target_id: None,
                        name: "ci-preempt".parse().unwrap(),
                        kind: database::types::JobKind::Step,
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    }],
                )
                .await?;
                Ok(run.id)
            })
            .await
            .unwrap();

        let preempt_tick = harness.tick().await;
        assert_eq!(preempt_tick.moved_to_stopping, 1);

        let idle_run_id = idle_lease.job.run_id;
        harness
            .pool
            .write(async move |connection| {
                database::queries::schedules::force_kill_run_for_slot(connection, idle_run_id)
                    .await?;
                database::queries::schedules::force_kill_run_for_slot(connection, ci_run_2).await
            })
            .await
            .unwrap();
        harness
            .client
            .batch_execute(&format!(
                "UPDATE workers
                 SET batch_max_cpu_millicores = 500,
                     batch_max_memory_mib = 512
                 WHERE id = {};",
                *worker_id
            ))
            .await
            .unwrap();

        let too_small = harness.tick().await;
        assert_eq!(too_small.idle_started, 0);
    }

    #[tokio::test]
    async fn idle_fuzzing_pins_jobs_to_planned_worker_and_spreads_targets_across_free_workers() {
        let base = utc(2026, time::Month::December, 19, 14, 0, 0);
        let harness = Harness::new(base).await;
        let big_id = pair_fuzz_worker(&harness.pool, "homelab-big", 2).await;
        let small_id = pair_fuzz_worker(&harness.pool, "homelab-small", 2).await;
        harness
            .client
            .batch_execute(&format!(
                "UPDATE workers SET batch_max_cpu_millicores = 2000, batch_max_memory_mib = 2048
                 WHERE id = {};
                 UPDATE workers SET batch_max_cpu_millicores = 500, batch_max_memory_mib = 512
                 WHERE id = {};",
                *big_id, *small_id
            ))
            .await
            .unwrap();

        let big_toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "big_target"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_big"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), big_toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        let first_tick = harness.tick().await;
        assert_eq!(first_tick.idle_started, 1);

        let steal_attempt = lease_fuzz_job(&harness.pool, small_id).await;
        assert!(
            matches!(steal_attempt, database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob),
            "smaller worker must not steal an idle job pinned to homelab-big",
        );

        let database::queries::ci_runs::LeaseJobOutcome::Leased(big_lease) =
            lease_fuzz_job(&harness.pool, big_id).await
        else {
            panic!("planned worker homelab-big must lease its pinned idle job");
        };
        assert_eq!(big_lease.job.name.as_str(), "fuzz:big_target");
        mark_running_and_complete(
            &harness.pool,
            &harness.clock,
            big_id,
            &big_lease,
            30,
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        )
        .await;

        let second_toml = r#"
[project]
slug = "idle-second"
repo_url = "https://github.com/lorenzolfm/idle-second"
default_branch = "main"

[[fuzz_targets]]
name = "small_target"
image = "ghcr.io/lorenzolfm/idle-second:latest"
binary = "/usr/local/bin/fuzz_small"
default_duration_seconds = 1800
cpu_millicores = 400
memory_mib = 256
idle_eligible = true
"#;
        let _second_project =
            upsert_idle_project(&harness.pool, "idle-second", 266, second_toml).await;
        harness
            .client
            .batch_execute(&format!(
                "UPDATE workers SET batch_max_cpu_millicores = 2000, batch_max_memory_mib = 2048
                 WHERE id = {};",
                *small_id
            ))
            .await
            .unwrap();

        harness.set_now(base + time::Duration::minutes(10));
        let spread_tick = harness.tick().await;
        assert_eq!(spread_tick.idle_started, 2);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(lease_a) =
            lease_fuzz_job(&harness.pool, big_id).await
        else {
            panic!("expected idle job leased by homelab-big");
        };
        let database::queries::ci_runs::LeaseJobOutcome::Leased(lease_b) =
            lease_fuzz_job(&harness.pool, small_id).await
        else {
            panic!("expected idle job leased by homelab-small");
        };
        let names = std::collections::BTreeSet::from([
            lease_a.job.name.as_str(),
            lease_b.job.name.as_str(),
        ]);
        assert_eq!(
            names,
            std::collections::BTreeSet::from(["fuzz:big_target", "fuzz:small_target"])
        );
    }

    #[tokio::test]
    async fn idle_fuzzing_never_picks_a_workstation() {
        let harness = Harness::new(utc(2026, time::Month::December, 19, 14, 0, 0)).await;
        let worker_id = pair_fuzz_worker(&harness.pool, "desktop", 1).await;
        let config = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_parser"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), config)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        for owner_budget in ["away", "present", "suspended"] {
            harness
                .client
                .batch_execute(&format!(
                    "UPDATE workers SET supports_budget_leasing = TRUE,
                         budget_leasing_enabled = TRUE, budget_cores_millicores = 4000,
                         budget_memory_mib = 8192, budget_memory_floor_mib = 2048,
                         budget_max_jobs = 4,
                         owner_budget = '{owner_budget}'
                     WHERE id = {};",
                    *worker_id
                ))
                .await
                .unwrap();
            assert_eq!(harness.tick().await.idle_started, 0, "{owner_budget}");
        }

        harness
            .client
            .batch_execute(&format!(
                "UPDATE workers SET owner_budget = NULL WHERE id = {};",
                *worker_id
            ))
            .await
            .unwrap();
        assert_eq!(harness.tick().await.idle_started, 1);
    }

    #[tokio::test]
    async fn idle_fuzzing_ignores_held_ci_runs_and_respects_worker_code_rule() {
        let base = utc(2026, time::Month::December, 19, 16, 0, 0);
        let harness = Harness::new(base).await;

        let scoped_rule = database::types::ci::CodeRule::NamedProjects(
            database::types::ci::CodeProjects::parse(vec!["sched-fuzz".to_owned()]).unwrap(),
        );
        let scoped_token = crate::ci_workers::create_pairing_token(
            &harness.pool,
            &database::types::ci::Labels::empty(),
            &scoped_rule,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                crate::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let crate::ci_workers::PairOutcome::Paired { worker: scoped_worker, .. } =
            crate::ci_workers::pair_worker(
                &harness.pool,
                &scoped_token.token,
                database::types::WorkerName::try_from("scoped-box".to_owned()).unwrap(),
                database::types::ci::WorkerTarget::X86_64Linux,
                database::queries::ci_workers::WorkerHardware {
                    cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                    memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                    disk_free_mib: database::types::NonNegativeBigint::try_from(10_000).unwrap(),
                },
                database::types::ci::WorkerCapabilities::new(
                    database::types::ci::NixCapability::Absent,
                    true,
                    false,
                )
                .with_fuzz(true),
                database::types::ci::Labels::empty(),
                database::types::ci::MaxConcurrency::try_new(2).unwrap(),
                true,
            )
            .await
            .unwrap()
        else {
            panic!("expected scoped-box paired");
        };

        let deploy_labels = database::types::ci::Labels::parse(vec!["deploy".to_owned()]).unwrap();
        let deploy_token = crate::ci_workers::create_pairing_token(
            &harness.pool,
            &deploy_labels,
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                crate::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let crate::ci_workers::PairOutcome::Paired { .. } = crate::ci_workers::pair_worker(
            &harness.pool,
            &deploy_token.token,
            database::types::WorkerName::try_from("deploy-box".to_owned()).unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(10_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Absent,
                true,
                false,
            )
            .with_fuzz(true),
            deploy_labels,
            database::types::ci::MaxConcurrency::try_new(2).unwrap(),
            true,
        )
        .await
        .unwrap() else {
            panic!("expected deploy-box paired");
        };

        let other_toml = r#"
[project]
slug = "idle-other"
repo_url = "https://github.com/lorenzolfm/idle-other"
default_branch = "main"

[[fuzz_targets]]
name = "delta"
image = "ghcr.io/lorenzolfm/idle-other:latest"
binary = "/usr/local/bin/fuzz_delta"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true
"#;
        let other_project = upsert_idle_project(&harness.pool, "idle-other", 277, other_toml).await;

        let main_toml = r#"
[project]
slug = "sched-fuzz"
repo_url = "https://github.com/lorenzolfm/sched-fuzz"
default_branch = "main"

[[fuzz_targets]]
name = "alpha"
image = "ghcr.io/lorenzolfm/sched-fuzz:latest"
binary = "/usr/local/bin/fuzz_alpha"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
idle_eligible = true
"#;
        let synced =
            crate::projects::sync_config(&harness.pool, "sched-fuzz".parse().unwrap(), main_toml)
                .await
                .unwrap();
        assert!(matches!(synced, crate::projects::SyncProjectConfigOutcome::Synced { .. }));

        let sched_project = harness
            .pool
            .read(async |connection| {
                database::queries::projects::get_by_public_id(connection, harness.project_public_id)
                    .await
            })
            .await
            .unwrap()
            .unwrap();

        let sched_project_id = sched_project.id;
        let other_project_id = other_project.id;
        harness
            .client
            .batch_execute(&format!(
                "UPDATE projects SET hold_bot_pull_requests = TRUE WHERE id = {};",
                *sched_project_id
            ))
            .await
            .unwrap();
        harness
            .pool
            .write(async move |connection| {
                let held = database::queries::ci_runs::create_webhook_run(
                    connection,
                    &database::queries::ci_runs::CreateRunInput {
                        project_id: sched_project_id,
                        trigger: database::queries::ci_runs::RunTrigger::PullRequest {
                            base_sha: "3".repeat(40).parse().unwrap(),
                            pr_number: database::types::PositiveInteger::try_from(1).unwrap(),
                            sender_is_bot: Some(true),
                        },
                        ref_name: "refs/pull/1/head".parse().unwrap(),
                        head_sha: "4".repeat(40).parse().unwrap(),
                        actor: "dependabot".parse().unwrap(),
                        jobs: vec![database::queries::ci_runs::NewJobSpec {
                            name: "held-pr-check".parse().unwrap(),
                            kind: database::types::JobKind::Step,
                            depends_on: database::types::ci::JobDependencies::empty(),
                            required_arch: database::types::WorkerArch::X86_64,
                            required_labels: database::types::ci::Labels::empty(),
                            spec_json: database::types::ci::JobSpecJson::try_new(
                                serde_json::json!({}),
                            )
                            .unwrap(),
                            max_attempts: database::types::ci::MaxAttempts::try_new(1).unwrap(),
                            reuse_key: None,
                        }],
                    },
                )
                .await?;
                let database::queries::ci_runs::CreateWebhookRunOutcome::Created(held_run) = held
                else {
                    panic!("expected held PR run created");
                };
                assert_eq!(held_run.run.lifecycle, database::queries::ci_runs::RunLifecycle::Held);

                let other_ci = database::queries::runs::insert_run(
                    connection,
                    &database::queries::runs::NewRun {
                        project_id: other_project_id,
                        trigger_event: database::types::RunTriggerEvent::Manual,
                        ref_name: "refs/heads/main".parse().unwrap(),
                        head_sha: "5".repeat(40).parse().unwrap(),
                        base_sha: None,
                        pr_number: None,
                        actor: "lorenzolfm".parse().unwrap(),
                    },
                )
                .await?;
                database::queries::runs::insert_jobs(
                    connection,
                    &[database::queries::runs::NewJob {
                        run_id: other_ci.id,
                        target_id: None,
                        name: "other-project-ci".parse().unwrap(),
                        kind: database::types::JobKind::Step,
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    }],
                )
                .await?;
                Ok(())
            })
            .await
            .unwrap();

        let tick = harness.tick().await;
        assert_eq!(tick.idle_started, 1);

        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) =
            lease_fuzz_job(&harness.pool, scoped_worker.id).await
        else {
            panic!("scoped-box must lease the idle fuzz job for sched-fuzz");
        };
        assert_eq!(leased.job.name.as_str(), "fuzz:alpha");
    }
}
