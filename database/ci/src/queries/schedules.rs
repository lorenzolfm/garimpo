use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const SCHEDULES_LIMIT_MAX: u16 = 256;
pub const SLOTS_LIST_LIMIT_MAX: u16 = 500;
pub const SLOT_TICK_LIMIT_MAX: u16 = 255;
pub const MATERIALIZE_DATES_MAX: usize = 64;
pub const DELETE_SCHEDULE_SLOTS_MAX: u16 = 256;

const _: () = assert!(SCHEDULES_LIMIT_MAX > 0);
const _: () = assert!(SLOTS_LIST_LIMIT_MAX > 0);
const _: () = assert!(SLOT_TICK_LIMIT_MAX > 0);
const _: () = assert!(SLOT_TICK_LIMIT_MAX <= SLOTS_LIST_LIMIT_MAX);
const _: () = assert!(SCHEDULES_LIMIT_MAX <= SLOTS_LIST_LIMIT_MAX);
const _: () =
    assert!(SLOT_TICK_LIMIT_MAX.checked_mul(crate::queries::runs::JOBS_PER_RUN_MAX).is_some());
const _: () = assert!(MATERIALIZE_DATES_MAX > 0);
const _: () = assert!(DELETE_SCHEDULE_SLOTS_MAX > 0);
const _: () = assert!(MATERIALIZE_DATES_MAX <= 256 && DELETE_SCHEDULE_SLOTS_MAX == 256);

const fn nonzero_u16(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

const SCHEDULES_LIMIT_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(SCHEDULES_LIMIT_MAX);
const SLOT_TICK_LIMIT_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(SLOT_TICK_LIMIT_MAX);
const DELETE_SCHEDULE_SLOTS_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(DELETE_SCHEDULE_SLOTS_MAX);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::schedules)]
pub struct ScheduleRow {
    pub id: crate::types::ScheduleId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub kind: crate::types::BatchKind,
    pub capacity_unit: crate::types::CapacityUnitId,
    pub days_of_week: crate::types::DaysOfWeekMask,
    pub start_minute_of_day: crate::types::MinuteOfDay,
    pub time_zone: crate::types::IanaTimeZone,
    pub duration_seconds: crate::types::ScheduleDurationSeconds,
    pub enabled: bool,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
    pub shard_count: Option<crate::types::MutationShardCount>,
    pub next_shard: Option<crate::types::MutationShardIndex>,
}

impl ScheduleRow {
    #[must_use]
    pub fn mutation_shard(&self) -> Option<crate::types::MutationShard> {
        match self.kind {
            crate::types::BatchKind::Fuzz => {
                assert!(self.shard_count.is_none());
                assert!(self.next_shard.is_none());
                None
            },
            crate::types::BatchKind::Mutation => {
                let (Some(next_shard), Some(shard_count)) = (self.next_shard, self.shard_count)
                else {
                    unreachable!("schedules_mutation_sharding requires shard_count and next_shard");
                };
                let shard = crate::types::MutationShard::new(next_shard, shard_count)
                    .unwrap_or_else(|_| {
                        unreachable!(
                            "schedules_mutation_sharding guarantees next_shard < shard_count"
                        )
                    });
                Some(shard)
            },
        }
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::slots)]
pub struct SlotRow {
    pub id: crate::types::SlotId,
    pub public_id: crate::types::Uuidv7,
    pub schedule_id: Option<crate::types::ScheduleId>,
    pub schedule_date: Option<time::Date>,
    pub project_id: crate::types::ProjectId,
    pub kind: crate::types::BatchKind,
    pub capacity_unit: crate::types::CapacityUnitId,
    pub starts_at: time::OffsetDateTime,
    pub ends_at: time::OffsetDateTime,
    pub status: crate::types::SlotStatus,
    pub run_id: Option<crate::types::RunId>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
    pub shard_index: Option<crate::types::MutationShardIndex>,
    pub shard_count: Option<crate::types::MutationShardCount>,
}

impl SlotRow {
    #[must_use]
    pub fn mutation_shard(&self) -> Option<crate::types::MutationShard> {
        match (self.shard_index, self.shard_count) {
            (None, None) => None,
            (Some(index), Some(count)) => {
                assert_eq!(self.kind, crate::types::BatchKind::Mutation);
                assert!(self.run_id.is_some());
                let shard = crate::types::MutationShard::new(index, count).unwrap_or_else(|_| {
                    unreachable!("slots_shard_consistent guarantees shard_index < shard_count")
                });
                Some(shard)
            },
            _ => unreachable!("slots_shard_consistent requires shard_index and shard_count pair"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleBatch {
    Fuzz,
    Mutation(crate::types::MutationShard),
}

impl ScheduleBatch {
    #[must_use]
    pub const fn kind(self) -> crate::types::BatchKind {
        match self {
            Self::Fuzz => crate::types::BatchKind::Fuzz,
            Self::Mutation(_) => crate::types::BatchKind::Mutation,
        }
    }

    #[must_use]
    pub const fn shard_count(self) -> Option<crate::types::MutationShardCount> {
        match self {
            Self::Fuzz => None,
            Self::Mutation(shard) => Some(shard.count()),
        }
    }

    #[must_use]
    pub const fn next_shard(self) -> Option<crate::types::MutationShardIndex> {
        match self {
            Self::Fuzz => None,
            Self::Mutation(shard) => Some(shard.index()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewSchedule {
    pub project_id: crate::types::ProjectId,
    pub batch: ScheduleBatch,
    pub capacity_unit: crate::types::CapacityUnitId,
    pub days_of_week: crate::types::DaysOfWeekMask,
    pub start_minute_of_day: crate::types::MinuteOfDay,
    pub time_zone: crate::types::IanaTimeZone,
    pub duration_seconds: crate::types::ScheduleDurationSeconds,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct UpdateScheduleInput {
    pub batch: ScheduleBatch,
    pub capacity_unit: crate::types::CapacityUnitId,
    pub days_of_week: crate::types::DaysOfWeekMask,
    pub start_minute_of_day: crate::types::MinuteOfDay,
    pub time_zone: crate::types::IanaTimeZone,
    pub duration_seconds: crate::types::ScheduleDurationSeconds,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotOrigin {
    AdHoc,
    Schedule { schedule_id: crate::types::ScheduleId, schedule_date: time::Date },
}

#[derive(Debug, Clone)]
pub struct NewSlot {
    pub origin: SlotOrigin,
    pub project_id: crate::types::ProjectId,
    pub kind: crate::types::BatchKind,
    pub capacity_unit: crate::types::CapacityUnitId,
    pub starts_at: time::OffsetDateTime,
    pub ends_at: time::OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct UpdateSlotInput {
    pub kind: crate::types::BatchKind,
    pub capacity_unit: crate::types::CapacityUnitId,
    pub starts_at: time::OffsetDateTime,
    pub ends_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GracefulStopOutcome {
    pub moved_to_stopping: usize,
    pub cancelled: usize,
    pub any_stopping: bool,
    pub run_concluded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForceKillOutcome {
    pub cancelled: usize,
    pub preempted_count: usize,
    pub preempted_jobs: Vec<crate::queries::runs::PreemptedJob>,
    pub run_concluded: bool,
}

#[must_use]
pub fn is_slots_conflict(error: &crate::Error) -> bool {
    matches!(
        error,
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::ExclusionViolation,
            info,
        )) if info.constraint_name() == Some("slots_no_overlap")
    ) || matches!(
        error,
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if info.constraint_name() == Some("slots_one_active_per_capacity_unit")
    )
}

pub async fn is_valid_time_zone(
    connection: &mut crate::ReadConnection<'_>,
    time_zone: &crate::types::IanaTimeZone,
) -> Result<bool, crate::Error> {
    diesel::select(database_schema::sql_functions::is_valid_iana_time_zone(time_zone.as_str()))
        .load_one(connection)
        .await
}

pub async fn local_date_in_time_zone(
    connection: &mut crate::ReadConnection<'_>,
    at: time::OffsetDateTime,
    time_zone: &crate::types::IanaTimeZone,
) -> Result<time::Date, crate::Error> {
    diesel::select(database_schema::sql_functions::local_date_in_time_zone(at, time_zone))
        .load_one(connection)
        .await
}

pub async fn schedule_starts_for_dates(
    connection: &mut crate::ReadConnection<'_>,
    dates: &[time::Date],
    start_minute: crate::types::MinuteOfDay,
    time_zone: &crate::types::IanaTimeZone,
) -> Result<Vec<time::OffsetDateTime>, crate::Error> {
    if dates.is_empty() {
        return Ok(Vec::new());
    }
    assert!(dates.len() <= MATERIALIZE_DATES_MAX);
    let result: Vec<time::OffsetDateTime> = diesel::select(
        database_schema::sql_functions::schedule_starts_for_dates(dates, start_minute, time_zone),
    )
    .load_one(connection)
    .await?;
    assert_eq!(result.len(), dates.len());
    Ok(result)
}

pub async fn insert_schedule(
    connection: &mut crate::WriteConnection<'_>,
    input: &NewSchedule,
) -> Result<ScheduleRow, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    let row = diesel::insert_into(crate::schema::schedules::table)
        .values((
            crate::schema::schedules::public_id.eq(public_id),
            crate::schema::schedules::project_id.eq(input.project_id),
            crate::schema::schedules::kind.eq(input.batch.kind()),
            crate::schema::schedules::capacity_unit.eq(&input.capacity_unit),
            crate::schema::schedules::days_of_week.eq(input.days_of_week),
            crate::schema::schedules::start_minute_of_day.eq(input.start_minute_of_day),
            crate::schema::schedules::time_zone.eq(&input.time_zone),
            crate::schema::schedules::duration_seconds.eq(input.duration_seconds),
            crate::schema::schedules::enabled.eq(input.enabled),
            crate::schema::schedules::created_at.eq(now),
            crate::schema::schedules::updated_at.eq(now),
            crate::schema::schedules::shard_count.eq(input.batch.shard_count()),
            crate::schema::schedules::next_shard.eq(input.batch.next_shard()),
        ))
        .returning(ScheduleRow::as_returning())
        .get_one(connection)
        .await?;
    assert_eq!(row.kind, input.batch.kind());
    assert_eq!(row.shard_count, input.batch.shard_count());
    assert_eq!(row.next_shard, input.batch.next_shard());
    Ok(row)
}

pub async fn update_schedule(
    connection: &mut crate::WriteConnection<'_>,
    schedule_id: crate::types::ScheduleId,
    input: &UpdateScheduleInput,
) -> Result<ScheduleRow, crate::Error> {
    let now = connection.now();
    let row = diesel::update(crate::schema::schedules::table.find(schedule_id))
        .set((
            crate::schema::schedules::kind.eq(input.batch.kind()),
            crate::schema::schedules::capacity_unit.eq(&input.capacity_unit),
            crate::schema::schedules::days_of_week.eq(input.days_of_week),
            crate::schema::schedules::start_minute_of_day.eq(input.start_minute_of_day),
            crate::schema::schedules::time_zone.eq(&input.time_zone),
            crate::schema::schedules::duration_seconds.eq(input.duration_seconds),
            crate::schema::schedules::enabled.eq(input.enabled),
            crate::schema::schedules::updated_at.eq(now),
            crate::schema::schedules::shard_count.eq(input.batch.shard_count()),
            crate::schema::schedules::next_shard.eq(input.batch.next_shard()),
        ))
        .returning(ScheduleRow::as_returning())
        .get_one(connection)
        .await?;
    assert_eq!(row.kind, input.batch.kind());
    assert_eq!(row.shard_count, input.batch.shard_count());
    assert_eq!(row.next_shard, input.batch.next_shard());
    Ok(row)
}

pub async fn advance_schedule_next_shard(
    connection: &mut crate::WriteConnection<'_>,
    schedule_id: crate::types::ScheduleId,
    current: crate::types::MutationShard,
) -> Result<ScheduleRow, crate::Error> {
    let now = connection.now();
    let next_shard = current.next_index();
    let row = diesel::update(
        crate::schema::schedules::table.filter(
            crate::schema::schedules::id
                .eq(schedule_id)
                .and(crate::schema::schedules::kind.eq(crate::types::BatchKind::Mutation))
                .and(crate::schema::schedules::shard_count.eq(Some(current.count())))
                .and(crate::schema::schedules::next_shard.eq(Some(current.index()))),
        ),
    )
    .set((
        crate::schema::schedules::next_shard.eq(Some(next_shard)),
        crate::schema::schedules::updated_at.eq(now),
    ))
    .returning(ScheduleRow::as_returning())
    .get_one(connection)
    .await?;
    assert_eq!(row.shard_count, Some(current.count()));
    assert_eq!(row.next_shard, Some(next_shard));
    Ok(row)
}

pub async fn set_schedule_enabled(
    connection: &mut crate::WriteConnection<'_>,
    schedule_id: crate::types::ScheduleId,
    enabled: bool,
) -> Result<ScheduleRow, crate::Error> {
    let now = connection.now();
    diesel::update(crate::schema::schedules::table.find(schedule_id))
        .set((
            crate::schema::schedules::enabled.eq(enabled),
            crate::schema::schedules::updated_at.eq(now),
        ))
        .returning(ScheduleRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn get_schedule_by_public_id(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<ScheduleRow>, crate::Error> {
    crate::schema::schedules::table
        .filter(crate::schema::schedules::public_id.eq(public_id))
        .select(ScheduleRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_schedule_by_id(
    connection: &mut crate::ReadConnection<'_>,
    schedule_id: crate::types::ScheduleId,
) -> Result<Option<ScheduleRow>, crate::Error> {
    crate::schema::schedules::table
        .find(schedule_id)
        .select(ScheduleRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_schedules(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    include_disabled: bool,
    limit: std::num::NonZeroU16,
) -> Result<Vec<ScheduleRow>, crate::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(SCHEDULES_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive values is positive"));
    let mut query = crate::schema::schedules::table
        .select(ScheduleRow::as_select())
        .order(crate::schema::schedules::id.asc())
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::schedules::project_id.eq(pid));
    }
    if !include_disabled {
        query = query.filter(crate::schema::schedules::enabled.eq(true));
    }
    query.load_up_to(connection, capped).await
}

pub async fn list_enabled_schedules(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<ScheduleRow>, crate::Error> {
    crate::schema::schedules::table
        .inner_join(crate::schema::projects::table)
        .filter(
            crate::schema::schedules::enabled
                .eq(true)
                .and(crate::schema::projects::enabled.eq(true)),
        )
        .order(crate::schema::schedules::id.asc())
        .select(ScheduleRow::as_select())
        .load_up_to(connection, SCHEDULES_LIMIT_MAX_NZ)
        .await
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::schedules)]
pub struct ScheduledLane {
    pub project_id: crate::types::ProjectId,
    pub kind: crate::types::BatchKind,
    pub capacity_unit: crate::types::CapacityUnitId,
}

const BATCH_KINDS: u16 = 2;
pub const LANE_PROJECTS_MAX: u16 =
    u16::MAX / (crate::queries::ci_workers::ACTIVE_BATCH_WORKERS_MAX * BATCH_KINDS);

pub async fn list_scheduled_lanes(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
    units: &[crate::types::CapacityUnitId],
) -> Result<Vec<ScheduledLane>, crate::Error> {
    assert!(project_ids.len() <= usize::from(LANE_PROJECTS_MAX));
    assert!(units.len() <= usize::from(crate::queries::ci_workers::ACTIVE_BATCH_WORKERS_MAX));
    let limit = u16::try_from(project_ids.len() * units.len() * usize::from(BATCH_KINDS))
        .unwrap_or_else(|_| unreachable!("project batch fits the lane query limit"));
    if limit == 0 {
        return Ok(Vec::new());
    }
    crate::schema::schedules::table
        .filter(crate::schema::schedules::project_id.eq_any(project_ids))
        .filter(crate::schema::schedules::enabled.eq(true))
        .filter(crate::schema::schedules::capacity_unit.eq_any(units))
        .select(ScheduledLane::as_select())
        .distinct()
        .order(crate::schema::schedules::capacity_unit.asc())
        .load_at_most(connection, limit)
        .await
}

pub const SCHEDULE_FAILURE_REASON_BYTES_MAX: usize = 1_024;

const _: () = assert!(SCHEDULE_FAILURE_REASON_BYTES_MAX > 0);
const _: () =
    assert!(SCHEDULE_FAILURE_REASON_BYTES_MAX <= crate::types::SUMMARY_MARKDOWN_BYTES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleLastRunLifecycle {
    Pending,
    Waiting {
        started_at: time::OffsetDateTime,
    },
    Running {
        started_at: time::OffsetDateTime,
    },
    Succeeded {
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
    },
    Failed {
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
        failure_reason: Option<String>,
    },
    Cancelled {
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        cancel_reason: Option<String>,
    },
}

impl ScheduleLastRunLifecycle {
    #[must_use]
    pub const fn state(&self) -> crate::types::RunState {
        match self {
            Self::Pending => crate::types::RunState::Pending,
            Self::Waiting { .. } => crate::types::RunState::Waiting,
            Self::Running { .. } => crate::types::RunState::Running,
            Self::Succeeded { .. } => crate::types::RunState::Succeeded,
            Self::Failed { .. } => crate::types::RunState::Failed,
            Self::Cancelled { .. } => crate::types::RunState::Cancelled,
        }
    }

    #[must_use]
    pub const fn started_at(&self) -> Option<time::OffsetDateTime> {
        match self {
            Self::Pending => None,
            Self::Waiting { started_at }
            | Self::Running { started_at }
            | Self::Succeeded { started_at, .. }
            | Self::Failed { started_at, .. } => Some(*started_at),
            Self::Cancelled { started_at, .. } => *started_at,
        }
    }

    #[must_use]
    pub const fn finished_at(&self) -> Option<time::OffsetDateTime> {
        match self {
            Self::Pending | Self::Waiting { .. } | Self::Running { .. } => None,
            Self::Succeeded { finished_at, .. }
            | Self::Failed { finished_at, .. }
            | Self::Cancelled { finished_at, .. } => Some(*finished_at),
        }
    }

    #[must_use]
    pub fn failure_reason(&self) -> Option<&str> {
        match self {
            Self::Failed { failure_reason: reason, .. }
            | Self::Cancelled { cancel_reason: reason, .. } => reason.as_deref(),
            Self::Pending
            | Self::Waiting { .. }
            | Self::Running { .. }
            | Self::Succeeded { .. } => None,
        }
    }

    fn from_run_row(
        run: &crate::queries::runs::RunRow,
        failure_reason: Option<String>,
    ) -> Result<Self, crate::Error> {
        match (run.state, run.started_at, run.finished_at) {
            (crate::types::RunState::Pending, None, None) => Ok(Self::Pending),
            (crate::types::RunState::Waiting, Some(started_at), None) => {
                Ok(Self::Waiting { started_at })
            },
            (crate::types::RunState::Running, Some(started_at), None) => {
                Ok(Self::Running { started_at })
            },
            (crate::types::RunState::Succeeded, Some(started_at), Some(finished_at)) => {
                Ok(Self::Succeeded { started_at, finished_at })
            },
            (crate::types::RunState::Failed, Some(started_at), Some(finished_at)) => {
                Ok(Self::Failed { started_at, finished_at, failure_reason })
            },
            (crate::types::RunState::Cancelled, started_at, Some(finished_at)) => {
                Ok(Self::Cancelled { started_at, finished_at, cancel_reason: failure_reason })
            },
            (state, started_at, finished_at) => {
                Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!(
                        "run {} violates runs_state: state={state:?} started_at={started_at:?} \
                         finished_at={finished_at:?}",
                        *run.id,
                    )
                    .into(),
                )))
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleLastRun {
    pub run_id: crate::types::RunId,
    pub run_public_id: crate::types::Uuidv7,
    pub lifecycle: ScheduleLastRunLifecycle,
}

fn extract_schedule_failure_reason(summary: &crate::types::SummaryMarkdown) -> Option<String> {
    let first_line = summary.as_str().lines().map(str::trim).find(|line| !line.is_empty())?;
    let bounded = &first_line[..first_line.floor_char_boundary(SCHEDULE_FAILURE_REASON_BYTES_MAX)];
    let trimmed = bounded.trim_end();
    if trimmed.is_empty() {
        return None;
    }
    assert!(trimmed.len() <= SCHEDULE_FAILURE_REASON_BYTES_MAX);
    Some(trimmed.to_owned())
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::slots)]
struct ScheduleLatestSlotRunRow {
    schedule_id: Option<crate::types::ScheduleId>,
    run_id: Option<crate::types::RunId>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct RunFailureJobRow {
    run_id: crate::types::RunId,
    name: crate::types::JobName,
    state: crate::types::JobState,
    summary_markdown: Option<crate::types::SummaryMarkdown>,
}

async fn load_failing_job_reasons(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<std::collections::BTreeMap<crate::types::RunId, String>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let count = u16::try_from(run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by SLOTS_LIST_LIMIT_MAX"));
    let failing_states = [
        crate::types::JobState::Failed,
        crate::types::JobState::WorkerLost,
        crate::types::JobState::TimedOut,
        crate::types::JobState::Crashed,
        crate::types::JobState::Preempted,
    ];
    let jobs: Vec<RunFailureJobRow> = crate::schema::jobs::table
        .filter(
            crate::schema::jobs::run_id
                .eq_any(run_ids)
                .and(crate::schema::jobs::state.eq_any(failing_states)),
        )
        .distinct_on(crate::schema::jobs::run_id)
        .order((crate::schema::jobs::run_id.asc(), crate::schema::jobs::id.asc()))
        .select(RunFailureJobRow::as_select())
        .load_at_most(connection, count)
        .await?;
    Ok(jobs
        .into_iter()
        .map(|job| {
            let reason = job
                .summary_markdown
                .as_ref()
                .and_then(extract_schedule_failure_reason)
                .unwrap_or_else(|| {
                    format!("{} ended as {}", job.name.as_str(), job.state.as_str())
                });
            (job.run_id, reason)
        })
        .collect())
}

async fn load_slot_end_reasons(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<std::collections::BTreeMap<crate::types::RunId, String>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let count = u16::try_from(run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by SLOTS_LIST_LIMIT_MAX"));
    let jobs: Vec<RunFailureJobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq_any(run_ids))
        .filter(
            crate::schema::jobs::state
                .eq_any([crate::types::JobState::Cancelled, crate::types::JobState::Preempted]),
        )
        .filter(crate::schema::jobs::summary_markdown.is_not_null())
        .distinct_on(crate::schema::jobs::run_id)
        .order((crate::schema::jobs::run_id.asc(), crate::schema::jobs::id.asc()))
        .select(RunFailureJobRow::as_select())
        .load_at_most(connection, count)
        .await?;
    Ok(jobs
        .into_iter()
        .filter_map(|job| {
            let summary = job.summary_markdown.as_ref()?;
            Some((job.run_id, extract_schedule_failure_reason(summary)?))
        })
        .collect())
}

pub async fn list_run_failure_reasons(
    connection: &mut crate::ReadConnection<'_>,
    runs: &std::collections::BTreeMap<crate::types::RunId, crate::queries::runs::RunRow>,
) -> Result<std::collections::BTreeMap<crate::types::RunId, String>, crate::Error> {
    assert!(runs.len() <= usize::from(SLOTS_LIST_LIMIT_MAX));
    let failed: Vec<crate::types::RunId> = runs
        .values()
        .filter(|run| run.state == crate::types::RunState::Failed)
        .map(|run| run.id)
        .collect();
    let mut reasons = load_failing_job_reasons(connection, &failed).await?;
    let without_failing_job: Vec<crate::types::RunId> = runs
        .values()
        .filter(|run| match run.state {
            crate::types::RunState::Failed => !reasons.contains_key(&run.id),
            crate::types::RunState::Cancelled => true,
            crate::types::RunState::Held
            | crate::types::RunState::Pending
            | crate::types::RunState::Waiting
            | crate::types::RunState::Running
            | crate::types::RunState::Succeeded => false,
        })
        .map(|run| run.id)
        .collect();
    reasons.extend(load_slot_end_reasons(connection, &without_failing_job).await?);
    assert!(reasons.len() <= runs.len());
    Ok(reasons)
}

pub async fn list_last_runs_for_schedules(
    connection: &mut crate::ReadConnection<'_>,
    ids: &[crate::types::ScheduleId],
) -> Result<std::collections::BTreeMap<crate::types::ScheduleId, ScheduleLastRun>, crate::Error> {
    if ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    assert!(ids.len() <= usize::from(SCHEDULES_LIMIT_MAX));
    let count =
        u16::try_from(ids.len()).unwrap_or_else(|_| unreachable!("bounded by SCHEDULES_LIMIT_MAX"));
    let schedule_opts: Vec<Option<crate::types::ScheduleId>> =
        ids.iter().copied().map(Some).collect();
    let latest_slots: Vec<ScheduleLatestSlotRunRow> = crate::schema::slots::table
        .filter(
            crate::schema::slots::schedule_id
                .eq_any(schedule_opts)
                .and(crate::schema::slots::run_id.is_not_null()),
        )
        .distinct_on(crate::schema::slots::schedule_id)
        .order((
            crate::schema::slots::schedule_id.asc(),
            crate::schema::slots::starts_at.desc(),
            crate::schema::slots::id.desc(),
        ))
        .select(ScheduleLatestSlotRunRow::as_select())
        .load_at_most(connection, count)
        .await?;
    if latest_slots.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let mut schedule_to_run = Vec::with_capacity(latest_slots.len());
    let mut unique_run_ids = std::collections::BTreeSet::new();
    for row in latest_slots {
        let (Some(schedule_id), Some(run_id)) = (row.schedule_id, row.run_id) else {
            unreachable!("filtered schedule_id = ANY(non-null) AND run_id IS NOT NULL");
        };
        unique_run_ids.insert(run_id);
        schedule_to_run.push((schedule_id, run_id));
    }
    let run_ids: Vec<crate::types::RunId> = unique_run_ids.into_iter().collect();
    let runs = list_runs_by_ids(connection, &run_ids).await?;
    let runs_by_id: std::collections::BTreeMap<crate::types::RunId, crate::queries::runs::RunRow> =
        runs.into_iter().map(|run| (run.id, run)).collect();
    let failure_reasons = list_run_failure_reasons(connection, &runs_by_id).await?;
    let mut result = std::collections::BTreeMap::new();
    for (schedule_id, run_id) in schedule_to_run {
        let Some(run) = runs_by_id.get(&run_id) else {
            unreachable!("slots.run_id references an existing run");
        };
        let lifecycle =
            ScheduleLastRunLifecycle::from_run_row(run, failure_reasons.get(&run_id).cloned())?;
        result.insert(
            schedule_id,
            ScheduleLastRun { run_id: run.id, run_public_id: run.public_id, lifecycle },
        );
    }
    assert!(result.len() <= ids.len());
    Ok(result)
}

pub async fn list_schedules_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    ids: &[crate::types::ScheduleId],
) -> Result<Vec<ScheduleRow>, crate::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(ids.len() <= usize::from(SLOTS_LIST_LIMIT_MAX));
    let count = u16::try_from(ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by SLOTS_LIST_LIMIT_MAX"));
    crate::schema::schedules::table
        .filter(crate::schema::schedules::id.eq_any(ids))
        .select(ScheduleRow::as_select())
        .load_at_most(connection, count)
        .await
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::schedules)]
struct ScheduleRecentShardsRow {
    id: crate::types::ScheduleId,
    #[diesel(
        select_expression = database_schema::sql_functions::recent_schedule_shards(
            crate::schema::schedules::id,
            crate::schema::schedules::shard_count,
        )
    )]
    recent_shards: Vec<i16>,
}

pub async fn list_recent_shards_for_schedules(
    connection: &mut crate::ReadConnection<'_>,
    ids: &[crate::types::ScheduleId],
) -> Result<
    std::collections::BTreeMap<crate::types::ScheduleId, Vec<crate::types::MutationShardIndex>>,
    crate::Error,
> {
    if ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    assert!(ids.len() <= usize::from(SCHEDULES_LIMIT_MAX));
    let count =
        u16::try_from(ids.len()).unwrap_or_else(|_| unreachable!("bounded by SCHEDULES_LIMIT_MAX"));
    let rows: Vec<ScheduleRecentShardsRow> = crate::schema::schedules::table
        .filter(
            crate::schema::schedules::id
                .eq_any(ids)
                .and(crate::schema::schedules::shard_count.is_not_null()),
        )
        .select(ScheduleRecentShardsRow::as_select())
        .load_at_most(connection, count)
        .await?;
    let max_recent = usize::try_from(crate::types::MUTATION_SHARD_COUNT_MAX)
        .unwrap_or_else(|_| unreachable!("MUTATION_SHARD_COUNT_MAX is positive"));
    let mut result = std::collections::BTreeMap::new();
    for row in rows {
        assert!(row.recent_shards.len() <= max_recent);
        let mut shards = Vec::with_capacity(row.recent_shards.len());
        for raw in row.recent_shards {
            let shard = crate::types::MutationShardIndex::new(raw)
                .unwrap_or_else(|_| unreachable!("stored shard_index satisfies domain bounds"));
            shards.push(shard);
        }
        result.insert(row.id, shards);
    }
    assert!(result.len() <= ids.len());
    Ok(result)
}

pub async fn delete_untouched_future_schedule_slots(
    connection: &mut crate::WriteConnection<'_>,
    schedule_id: crate::types::ScheduleId,
    after: time::OffsetDateTime,
) -> Result<usize, crate::Error> {
    let ids: Vec<crate::types::SlotId> = crate::schema::slots::table
        .filter(
            crate::schema::slots::schedule_id
                .eq(Some(schedule_id))
                .and(crate::schema::slots::status.eq(crate::types::SlotStatus::Scheduled))
                .and(crate::schema::slots::starts_at.gt(after)),
        )
        .order((crate::schema::slots::starts_at.asc(), crate::schema::slots::id.asc()))
        .select(crate::schema::slots::id)
        .load_up_to(connection, DELETE_SCHEDULE_SLOTS_MAX_NZ)
        .await?;
    if ids.is_empty() {
        return Ok(0);
    }
    diesel::delete(
        crate::schema::slots::table.filter(
            crate::schema::slots::id
                .eq_any(&ids)
                .and(crate::schema::slots::status.eq(crate::types::SlotStatus::Scheduled)),
        ),
    )
    .execute_at_most(connection, ids.len())
    .await
}

pub async fn insert_slot(
    connection: &mut crate::WriteConnection<'_>,
    input: &NewSlot,
) -> Result<SlotRow, crate::Error> {
    assert!(input.ends_at > input.starts_at);
    let (schedule_id, schedule_date) = match input.origin {
        SlotOrigin::AdHoc => (None, None),
        SlotOrigin::Schedule { schedule_id, schedule_date } => {
            (Some(schedule_id), Some(schedule_date))
        },
    };
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    diesel::insert_into(crate::schema::slots::table)
        .values((
            crate::schema::slots::public_id.eq(public_id),
            crate::schema::slots::schedule_id.eq(schedule_id),
            crate::schema::slots::schedule_date.eq(schedule_date),
            crate::schema::slots::project_id.eq(input.project_id),
            crate::schema::slots::kind.eq(input.kind),
            crate::schema::slots::capacity_unit.eq(&input.capacity_unit),
            crate::schema::slots::starts_at.eq(input.starts_at),
            crate::schema::slots::ends_at.eq(input.ends_at),
            crate::schema::slots::status.eq(crate::types::SlotStatus::Scheduled),
            crate::schema::slots::run_id.eq(Option::<crate::types::RunId>::None),
            crate::schema::slots::created_at.eq(now),
            crate::schema::slots::updated_at.eq(now),
            crate::schema::slots::shard_index.eq(Option::<crate::types::MutationShardIndex>::None),
            crate::schema::slots::shard_count.eq(Option::<crate::types::MutationShardCount>::None),
        ))
        .returning(SlotRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn get_slot_by_public_id(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<SlotRow>, crate::Error> {
    crate::schema::slots::table
        .filter(crate::schema::slots::public_id.eq(public_id))
        .select(SlotRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_slots_in_range(
    connection: &mut crate::ReadConnection<'_>,
    range_start: time::OffsetDateTime,
    range_end: time::OffsetDateTime,
    project_id: Option<crate::types::ProjectId>,
    capacity_unit: Option<&crate::types::CapacityUnitId>,
    exclude_cancelled: bool,
    limit: std::num::NonZeroU16,
) -> Result<Vec<SlotRow>, crate::Error> {
    assert!(range_end > range_start);
    let capped = std::num::NonZeroU16::new(limit.get().min(SLOTS_LIST_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive values is positive"));
    let mut query = crate::schema::slots::table
        .filter(
            crate::schema::slots::starts_at
                .lt(range_end)
                .and(crate::schema::slots::ends_at.gt(range_start)),
        )
        .order((
            crate::schema::slots::starts_at.asc(),
            crate::schema::slots::ends_at.asc(),
            crate::schema::slots::capacity_unit.asc(),
            crate::schema::slots::id.asc(),
        ))
        .select(SlotRow::as_select())
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::slots::project_id.eq(pid));
    }
    if let Some(unit) = capacity_unit {
        query = query.filter(crate::schema::slots::capacity_unit.eq(unit));
    }
    if exclude_cancelled {
        query = query.filter(crate::schema::slots::status.ne(crate::types::SlotStatus::Cancelled));
    }
    query.load_up_to(connection, capped).await
}

async fn list_schedule_dates(
    connection: &mut crate::ReadConnection<'_>,
    schedule_id: crate::types::ScheduleId,
    dates: &[time::Date],
    exclude_deletable_after: Option<time::OffsetDateTime>,
) -> Result<std::collections::BTreeSet<time::Date>, crate::Error> {
    if dates.is_empty() {
        return Ok(std::collections::BTreeSet::new());
    }
    assert!(dates.len() <= MATERIALIZE_DATES_MAX);
    let count = u16::try_from(dates.len())
        .unwrap_or_else(|_| unreachable!("bounded by MATERIALIZE_DATES_MAX"));
    let date_opts: Vec<Option<time::Date>> = dates.iter().copied().map(Some).collect();
    let mut query = crate::schema::slots::table
        .filter(
            crate::schema::slots::schedule_id
                .eq(Some(schedule_id))
                .and(crate::schema::slots::schedule_date.eq_any(date_opts)),
        )
        .select(crate::schema::slots::schedule_date)
        .into_boxed();
    if let Some(after) = exclude_deletable_after {
        query = query.filter(
            crate::schema::slots::status
                .ne(crate::types::SlotStatus::Scheduled)
                .or(crate::schema::slots::starts_at.le(after)),
        );
    }
    let rows: Vec<Option<time::Date>> = query.load_at_most(connection, count).await?;
    Ok(rows.into_iter().flatten().collect())
}

pub async fn list_existing_schedule_dates(
    connection: &mut crate::ReadConnection<'_>,
    schedule_id: crate::types::ScheduleId,
    dates: &[time::Date],
) -> Result<std::collections::BTreeSet<time::Date>, crate::Error> {
    list_schedule_dates(connection, schedule_id, dates, None).await
}

pub async fn list_non_deletable_schedule_dates(
    connection: &mut crate::ReadConnection<'_>,
    schedule_id: crate::types::ScheduleId,
    dates: &[time::Date],
    after: time::OffsetDateTime,
) -> Result<std::collections::BTreeSet<time::Date>, crate::Error> {
    list_schedule_dates(connection, schedule_id, dates, Some(after)).await
}

pub async fn find_first_overlapping_holding_slot(
    connection: &mut crate::ReadConnection<'_>,
    capacity_unit: &crate::types::CapacityUnitId,
    starts_at: time::OffsetDateTime,
    ends_at: time::OffsetDateTime,
    exclude_slot_id: Option<crate::types::SlotId>,
    exclude_deletable_schedule: Option<(crate::types::ScheduleId, time::OffsetDateTime)>,
) -> Result<Option<SlotRow>, crate::Error> {
    assert!(ends_at > starts_at);
    let holding = [
        crate::types::SlotStatus::Scheduled,
        crate::types::SlotStatus::Active,
        crate::types::SlotStatus::Completed,
    ];
    let mut query = crate::schema::slots::table
        .filter(
            crate::schema::slots::capacity_unit
                .eq(capacity_unit)
                .and(crate::schema::slots::status.eq_any(holding))
                .and(crate::schema::slots::starts_at.lt(ends_at))
                .and(crate::schema::slots::ends_at.gt(starts_at)),
        )
        .order((
            crate::schema::slots::starts_at.asc(),
            crate::schema::slots::ends_at.asc(),
            crate::schema::slots::id.asc(),
        ))
        .select(SlotRow::as_select())
        .into_boxed();
    if let Some(slot_id) = exclude_slot_id {
        query = query.filter(crate::schema::slots::id.ne(slot_id));
    }
    if let Some((schedule_id, after)) = exclude_deletable_schedule {
        query = query.filter(
            crate::schema::slots::schedule_id
                .is_null()
                .or(crate::schema::slots::schedule_id.ne(Some(schedule_id)))
                .or(crate::schema::slots::status.ne(crate::types::SlotStatus::Scheduled))
                .or(crate::schema::slots::starts_at.le(after)),
        );
    }
    Ok(query.load_up_to(connection, nonzero_u16(1)).await?.into_iter().next())
}

pub async fn list_active_slots(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<SlotRow>, crate::Error> {
    crate::schema::slots::table
        .filter(crate::schema::slots::status.eq(crate::types::SlotStatus::Active))
        .order((crate::schema::slots::starts_at.asc(), crate::schema::slots::id.asc()))
        .select(SlotRow::as_select())
        .load_up_to(connection, SLOT_TICK_LIMIT_MAX_NZ)
        .await
}

pub async fn get_active_slot_for_unit(
    connection: &mut crate::ReadConnection<'_>,
    capacity_unit: &crate::types::CapacityUnitId,
) -> Result<Option<SlotRow>, crate::Error> {
    crate::schema::slots::table
        .filter(
            crate::schema::slots::status
                .eq(crate::types::SlotStatus::Active)
                .and(crate::schema::slots::capacity_unit.eq(capacity_unit)),
        )
        .select(SlotRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_due_and_active_slots(
    connection: &mut crate::ReadConnection<'_>,
    due_before: time::OffsetDateTime,
) -> Result<Vec<SlotRow>, crate::Error> {
    crate::schema::slots::table
        .filter(
            crate::schema::slots::status.eq(crate::types::SlotStatus::Active).or(
                crate::schema::slots::status
                    .eq(crate::types::SlotStatus::Scheduled)
                    .and(crate::schema::slots::starts_at.le(due_before)),
            ),
        )
        .order((crate::schema::slots::starts_at.asc(), crate::schema::slots::id.asc()))
        .select(SlotRow::as_select())
        .load_up_to(connection, SLOT_TICK_LIMIT_MAX_NZ)
        .await
}

pub async fn mark_expired_scheduled_slots_missed(
    connection: &mut crate::WriteConnection<'_>,
) -> Result<usize, crate::Error> {
    let now = connection.now();
    let ids: Vec<crate::types::SlotId> = crate::schema::slots::table
        .filter(
            crate::schema::slots::status
                .eq(crate::types::SlotStatus::Scheduled)
                .and(crate::schema::slots::ends_at.le(now)),
        )
        .order((crate::schema::slots::ends_at.asc(), crate::schema::slots::id.asc()))
        .select(crate::schema::slots::id)
        .load_up_to(connection, SLOT_TICK_LIMIT_MAX_NZ)
        .await?;
    if ids.is_empty() {
        return Ok(0);
    }
    diesel::update(
        crate::schema::slots::table.filter(
            crate::schema::slots::id
                .eq_any(&ids)
                .and(crate::schema::slots::status.eq(crate::types::SlotStatus::Scheduled)),
        ),
    )
    .set((
        crate::schema::slots::status.eq(crate::types::SlotStatus::Missed),
        crate::schema::slots::updated_at.eq(now),
    ))
    .execute_at_most(connection, ids.len())
    .await
}

pub async fn update_scheduled_slot(
    connection: &mut crate::WriteConnection<'_>,
    slot_id: crate::types::SlotId,
    input: &UpdateSlotInput,
) -> Result<Option<SlotRow>, crate::Error> {
    assert!(input.ends_at > input.starts_at);
    let now = connection.now();
    diesel::update(
        crate::schema::slots::table.filter(
            crate::schema::slots::id
                .eq(slot_id)
                .and(crate::schema::slots::status.eq(crate::types::SlotStatus::Scheduled)),
        ),
    )
    .set((
        crate::schema::slots::kind.eq(input.kind),
        crate::schema::slots::capacity_unit.eq(&input.capacity_unit),
        crate::schema::slots::starts_at.eq(input.starts_at),
        crate::schema::slots::ends_at.eq(input.ends_at),
        crate::schema::slots::updated_at.eq(now),
    ))
    .returning(SlotRow::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn activate_slot(
    connection: &mut crate::WriteConnection<'_>,
    slot_id: crate::types::SlotId,
    run_id: crate::types::RunId,
    starts_at: time::OffsetDateTime,
    ends_at: time::OffsetDateTime,
    shard: Option<crate::types::MutationShard>,
) -> Result<SlotRow, crate::Error> {
    assert!(ends_at > starts_at);
    let now = connection.now();
    let shard_index = shard.map(crate::types::MutationShard::index);
    let shard_count = shard.map(crate::types::MutationShard::count);
    let row = diesel::update(
        crate::schema::slots::table.filter(
            crate::schema::slots::id
                .eq(slot_id)
                .and(crate::schema::slots::status.eq(crate::types::SlotStatus::Scheduled)),
        ),
    )
    .set((
        crate::schema::slots::starts_at.eq(starts_at),
        crate::schema::slots::ends_at.eq(ends_at),
        crate::schema::slots::status.eq(crate::types::SlotStatus::Active),
        crate::schema::slots::run_id.eq(Some(run_id)),
        crate::schema::slots::updated_at.eq(now),
        crate::schema::slots::shard_index.eq(shard_index),
        crate::schema::slots::shard_count.eq(shard_count),
    ))
    .returning(SlotRow::as_returning())
    .get_one(connection)
    .await?;
    assert_eq!(row.status, crate::types::SlotStatus::Active);
    assert_eq!(row.run_id, Some(run_id));
    assert_eq!(row.mutation_shard(), shard);
    Ok(row)
}

async fn transition_slot_status(
    connection: &mut crate::WriteConnection<'_>,
    slot_id: crate::types::SlotId,
    allowed_from: &[crate::types::SlotStatus],
    next_status: crate::types::SlotStatus,
) -> Result<Option<SlotRow>, crate::Error> {
    assert_ne!(allowed_from, []);
    assert!(allowed_from.iter().all(|status| !status.is_terminal()));
    assert!(next_status.is_terminal(), "activate_slot also sets the run and the window");
    let now = connection.now();
    diesel::update(crate::schema::slots::table.filter(
        crate::schema::slots::id.eq(slot_id).and(crate::schema::slots::status.eq_any(allowed_from)),
    ))
    .set((crate::schema::slots::status.eq(next_status), crate::schema::slots::updated_at.eq(now)))
    .returning(SlotRow::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn complete_slot(
    connection: &mut crate::WriteConnection<'_>,
    slot_id: crate::types::SlotId,
) -> Result<Option<SlotRow>, crate::Error> {
    transition_slot_status(
        connection,
        slot_id,
        &[crate::types::SlotStatus::Active],
        crate::types::SlotStatus::Completed,
    )
    .await
}

pub async fn cancel_slot(
    connection: &mut crate::WriteConnection<'_>,
    slot_id: crate::types::SlotId,
) -> Result<Option<SlotRow>, crate::Error> {
    transition_slot_status(
        connection,
        slot_id,
        &[crate::types::SlotStatus::Scheduled, crate::types::SlotStatus::Active],
        crate::types::SlotStatus::Cancelled,
    )
    .await
}

pub async fn mark_slot_missed(
    connection: &mut crate::WriteConnection<'_>,
    slot_id: crate::types::SlotId,
) -> Result<Option<SlotRow>, crate::Error> {
    transition_slot_status(
        connection,
        slot_id,
        &[crate::types::SlotStatus::Scheduled],
        crate::types::SlotStatus::Missed,
    )
    .await
}

pub async fn resolve_project_head_sha(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    ref_name: &crate::types::GitRefName,
) -> Result<Option<crate::types::Commit>, crate::Error> {
    let ref_head: Option<Option<crate::types::Commit>> = crate::schema::github_ref_heads::table
        .filter(
            crate::schema::github_ref_heads::project_id
                .eq(project_id)
                .and(crate::schema::github_ref_heads::ref_name.eq(&**ref_name)),
        )
        .select(crate::schema::github_ref_heads::head_sha)
        .load_at_most_one(connection)
        .await?;
    if let Some(Some(sha)) = ref_head {
        return Ok(Some(sha));
    }
    let recent_for_ref: Option<crate::types::Commit> = crate::schema::runs::table
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::runs::ref_name.eq(ref_name)),
        )
        .order(crate::schema::runs::id.desc())
        .select(crate::schema::runs::head_sha)
        .load_up_to(connection, nonzero_u16(1))
        .await?
        .into_iter()
        .next();
    if let Some(sha) = recent_for_ref {
        return Ok(Some(sha));
    }
    Ok(crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .order(crate::schema::runs::id.desc())
        .select(crate::schema::runs::head_sha)
        .load_up_to(connection, nonzero_u16(1))
        .await?
        .into_iter()
        .next())
}

pub async fn find_worker_arch_by_name(
    connection: &mut crate::ReadConnection<'_>,
    capacity_unit: &crate::types::CapacityUnitId,
) -> Result<Option<crate::types::WorkerArch>, crate::Error> {
    let Ok(worker_name) = capacity_unit.as_str().parse::<crate::types::WorkerName>() else {
        return Ok(None);
    };
    crate::schema::workers::table
        .filter(
            crate::schema::workers::name
                .eq(&worker_name)
                .and(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked)),
        )
        .order(crate::schema::workers::id.desc())
        .select(crate::schema::workers::arch)
        .load_up_to(connection, nonzero_u16(1))
        .await
        .map(|rows| rows.into_iter().next())
}

pub async fn list_runs_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<crate::queries::runs::RunRow>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(run_ids.len() <= usize::from(SLOTS_LIST_LIMIT_MAX));
    let count = u16::try_from(run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by SLOTS_LIST_LIMIT_MAX"));
    crate::schema::runs::table
        .filter(crate::schema::runs::id.eq_any(run_ids))
        .select(crate::queries::runs::RunRow::as_select())
        .load_at_most(connection, count)
        .await
}

pub async fn list_crashed_run_ids(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<std::collections::BTreeSet<crate::types::RunId>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(std::collections::BTreeSet::new());
    }
    assert!(run_ids.len() <= usize::from(SLOTS_LIST_LIMIT_MAX));
    let count = u16::try_from(run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by SLOTS_LIST_LIMIT_MAX"));
    let crashed: Vec<crate::types::RunId> = crate::schema::jobs::table
        .filter(
            crate::schema::jobs::run_id
                .eq_any(run_ids)
                .and(crate::schema::jobs::state.eq(crate::types::JobState::Crashed)),
        )
        .select(crate::schema::jobs::run_id)
        .distinct()
        .load_at_most(connection, count)
        .await?;
    Ok(crashed.into_iter().collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetLastRun {
    pub target_id: crate::types::TargetId,
    pub run_id: crate::types::RunId,
    pub elapsed_seconds: u32,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct TargetLastRunRow {
    target_id: Option<crate::types::TargetId>,
    run_id: crate::types::RunId,
    started_at: Option<time::OffsetDateTime>,
    finished_at: Option<time::OffsetDateTime>,
}

pub async fn list_latest_scheduled_fuzz_runs_for_targets(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    target_ids: &[crate::types::TargetId],
) -> Result<Vec<TargetLastRun>, crate::Error> {
    if target_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(target_ids.len() <= usize::from(crate::queries::runs::JOBS_PER_RUN_MAX));
    let count = u16::try_from(target_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by JOBS_PER_RUN_MAX"));
    let target_opts: Vec<Option<crate::types::TargetId>> =
        target_ids.iter().copied().map(Some).collect();
    let rows: Vec<TargetLastRunRow> = crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::runs::trigger_event.eq_any([
                    crate::types::RunTriggerEvent::Schedule,
                    crate::types::RunTriggerEvent::Idle,
                ]))
                .and(crate::schema::jobs::kind.eq(crate::types::JobKind::Fuzz))
                .and(crate::schema::jobs::target_id.eq_any(target_opts))
                .and(crate::schema::jobs::started_at.is_not_null())
                .and(crate::schema::jobs::finished_at.is_not_null()),
        )
        .distinct_on(crate::schema::jobs::target_id)
        .order((
            crate::schema::jobs::target_id.asc(),
            crate::schema::jobs::run_id.desc(),
            crate::schema::jobs::id.desc(),
        ))
        .select(TargetLastRunRow::as_select())
        .load_at_most(connection, count)
        .await?;
    let mut results = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(target_id) = row.target_id else {
            unreachable!("filtered jobs.target_id = ANY(non-null target_ids)");
        };
        let (Some(started_at), Some(finished_at)) = (row.started_at, row.finished_at) else {
            unreachable!("filtered started_at IS NOT NULL AND finished_at IS NOT NULL");
        };
        let elapsed_raw = (finished_at - started_at).whole_seconds().clamp(0, i64::from(u32::MAX));
        let elapsed_seconds =
            u32::try_from(elapsed_raw).unwrap_or_else(|_| unreachable!("clamped to 0..=u32::MAX"));
        results.push(TargetLastRun { target_id, run_id: row.run_id, elapsed_seconds });
    }
    assert!(results.len() <= target_ids.len());
    Ok(results)
}

pub async fn list_active_jobs_for_runs(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<crate::queries::runs::JobRow>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(run_ids.len() <= usize::from(SLOT_TICK_LIMIT_MAX));
    let active_states = [
        crate::types::JobState::Queued,
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    let limit = u16::try_from(run_ids.len() * usize::from(crate::queries::runs::JOBS_PER_RUN_MAX))
        .unwrap_or_else(|_| {
            unreachable!("compile-time assertion bounds SLOT_TICK_LIMIT_MAX * JOBS_PER_RUN_MAX")
        });
    crate::schema::jobs::table
        .filter(
            crate::schema::jobs::run_id
                .eq_any(run_ids)
                .and(crate::schema::jobs::state.eq_any(active_states)),
        )
        .order(crate::schema::jobs::id.asc())
        .select(crate::queries::runs::JobRow::as_select())
        .load_at_most(connection, limit)
        .await
}

pub const IDLE_SPEC_CAPACITY_UNIT_KEY: &str = "idle_capacity_unit";
pub const IDLE_WORKER_JOBS_LIMIT_MAX: u16 = 500;
pub const QUEUED_CI_JOBS_LIMIT_MAX: u16 = 256;

const _: () = assert!(IDLE_WORKER_JOBS_LIMIT_MAX > 0);
const _: () = assert!(QUEUED_CI_JOBS_LIMIT_MAX > 0);

const IDLE_WORKER_JOBS_LIMIT_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(IDLE_WORKER_JOBS_LIMIT_MAX);
const QUEUED_CI_JOBS_LIMIT_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(QUEUED_CI_JOBS_LIMIT_MAX);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveWorkerJob {
    pub worker_id: crate::types::WorkerId,
    pub run_id: crate::types::RunId,
    pub kind: crate::types::JobKind,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct ActiveWorkerJobDbRow {
    worker_id: Option<crate::types::WorkerId>,
    run_id: crate::types::RunId,
    kind: crate::types::JobKind,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs)]
pub struct QueuedCiJobRow {
    pub kind: crate::types::JobKind,
    pub required_arch: crate::types::WorkerArch,
    pub required_labels: crate::types::ci::Labels,
    #[diesel(select_expression = crate::schema::projects::slug)]
    pub project_slug: crate::types::ProjectSlug,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::workers)]
pub struct WorkerIdNameRow {
    pub id: crate::types::WorkerId,
    pub name: crate::types::WorkerName,
}

pub async fn list_active_idle_runs(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<crate::queries::runs::RunRow>, crate::Error> {
    let rows = crate::schema::runs::table
        .filter(
            crate::schema::runs::trigger_event
                .eq(crate::types::RunTriggerEvent::Idle)
                .and(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE)),
        )
        .order(crate::schema::runs::id.asc())
        .select(crate::queries::runs::RunRow::as_select())
        .load_up_to(connection, SLOT_TICK_LIMIT_MAX_NZ)
        .await?;
    assert!(rows.len() <= usize::from(SLOT_TICK_LIMIT_MAX));
    Ok(rows)
}

pub async fn list_active_worker_jobs_for_workers(
    connection: &mut crate::ReadConnection<'_>,
    worker_ids: &[crate::types::WorkerId],
) -> Result<Vec<ActiveWorkerJob>, crate::Error> {
    if worker_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(worker_ids.len() <= usize::from(crate::queries::ci_workers::ACTIVE_BATCH_WORKERS_MAX));
    let worker_opts: Vec<Option<crate::types::WorkerId>> =
        worker_ids.iter().copied().map(Some).collect();
    let active_states = [
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    let rows: Vec<ActiveWorkerJobDbRow> = crate::schema::jobs::table
        .filter(
            crate::schema::jobs::worker_id
                .eq_any(worker_opts)
                .and(crate::schema::jobs::state.eq_any(active_states)),
        )
        .order(crate::schema::jobs::id.asc())
        .select(ActiveWorkerJobDbRow::as_select())
        .load_up_to(connection, IDLE_WORKER_JOBS_LIMIT_MAX_NZ)
        .await?;
    assert!(rows.len() <= usize::from(IDLE_WORKER_JOBS_LIMIT_MAX));
    let mut jobs = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(worker_id) = row.worker_id else {
            unreachable!("filtered jobs.worker_id = ANY(non-null worker_ids)");
        };
        jobs.push(ActiveWorkerJob { worker_id, run_id: row.run_id, kind: row.kind });
    }
    Ok(jobs)
}

pub async fn list_queued_ci_jobs(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<QueuedCiJobRow>, crate::Error> {
    let now = connection.now().get();
    let rows = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(
            crate::schema::jobs::state
                .eq(crate::types::JobState::Queued)
                .and(crate::schema::jobs::kind.eq_any(crate::types::JobKind::CI))
                .and(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
                .and(crate::queries::ci_runs::job_ready(now))
                .and(crate::queries::ci_runs::declares_no_secrets()),
        )
        .order(crate::schema::jobs::id.asc())
        .select(QueuedCiJobRow::as_select())
        .load_up_to(connection, QUEUED_CI_JOBS_LIMIT_MAX_NZ)
        .await?;
    assert!(rows.len() <= usize::from(QUEUED_CI_JOBS_LIMIT_MAX));
    Ok(rows)
}

pub async fn is_commit_person_pushed(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    head_sha: &crate::types::Commit,
) -> Result<bool, crate::Error> {
    diesel::select(diesel::dsl::exists(
        crate::schema::commit_pushes::table.filter(
            crate::schema::commit_pushes::project_id
                .eq(project_id)
                .and(crate::schema::commit_pushes::head_sha.eq(head_sha))
                .and(crate::schema::commit_pushes::pusher.eq(crate::types::CommitPusher::Person)),
        ),
    ))
    .load_one(connection)
    .await
}

pub async fn list_worker_names_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    worker_ids: &[crate::types::WorkerId],
) -> Result<Vec<WorkerIdNameRow>, crate::Error> {
    if worker_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(worker_ids.len() <= usize::from(crate::queries::ci_workers::ACTIVE_BATCH_WORKERS_MAX));
    let count = u16::try_from(worker_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by ACTIVE_BATCH_WORKERS_MAX"));
    let rows = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq_any(worker_ids))
        .select(WorkerIdNameRow::as_select())
        .load_at_most(connection, count)
        .await?;
    assert!(rows.len() <= worker_ids.len());
    Ok(rows)
}

pub async fn notify_run_changed(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<(), crate::Error> {
    let payload = format!("run {}", *run_id);
    crate::listen::notify(connection, crate::listen::Channel::Watch, &payload).await
}

fn slot_end_summary(
    attempt: crate::types::NonNegativeSmallint,
    reason: &str,
) -> crate::types::SummaryMarkdown {
    let ended = if *attempt > 0 { "finished" } else { "started" };
    let mut text = format!("Not {ended} before its slot ended: {reason}");
    text.truncate(text.floor_char_boundary(SCHEDULE_FAILURE_REASON_BYTES_MAX));
    crate::types::SummaryMarkdown::try_from(text)
        .unwrap_or_else(|error| unreachable!("the text is bounded and not empty: {error}"))
}

type SlotEndSummaries =
    std::collections::BTreeMap<crate::types::JobId, crate::types::SummaryMarkdown>;

async fn load_slot_end_summaries(
    connection: &mut crate::ReadConnection<'_>,
    jobs: &[crate::queries::runs::JobRow],
) -> Result<SlotEndSummaries, crate::Error> {
    let mut targets = Vec::new();
    for job in jobs {
        targets.extend(job.to_wait_target()?);
    }
    let reasons = crate::queries::ci_runs::load_job_wait_reasons(connection, &targets).await?;
    Ok(jobs
        .iter()
        .filter(|job| job.state == crate::types::JobState::Queued)
        .map(|job| {
            let reason = reasons.get(&job.id).map_or("no worker took it", String::as_str);
            (job.id, slot_end_summary(job.attempt, reason))
        })
        .collect())
}

async fn load_slot_end_jobs(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<(Vec<crate::queries::runs::JobRow>, SlotEndSummaries), crate::Error> {
    let jobs = crate::queries::runs::list_jobs_for_run(connection, run_id).await?;
    let summaries = load_slot_end_summaries(connection, &jobs).await?;
    Ok((jobs, summaries))
}

async fn cancel_slot_end_job(
    connection: &mut crate::WriteConnection<'_>,
    job: &crate::queries::runs::JobRow,
    summary: Option<&crate::types::SummaryMarkdown>,
) -> Result<usize, crate::Error> {
    assert!(
        matches!(job.state, crate::types::JobState::Queued | crate::types::JobState::Leased),
        "a started job stops or is preempted",
    );
    let now = connection.now();
    diesel::update(
        crate::schema::jobs::table.filter(
            crate::schema::jobs::id
                .eq(job.id)
                .and(crate::schema::jobs::lease_id.eq(job.lease_id))
                .and(crate::schema::jobs::state.eq(job.state)),
        ),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
        crate::schema::jobs::summary_markdown.eq(summary),
        crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::lease_expires_at.eq(Option::<time::OffsetDateTime>::None),
        crate::schema::jobs::finished_at.eq(Some(now)),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .execute_at_most(connection, 1)
    .await
}

pub async fn request_graceful_stop_for_run(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    grace_period: std::time::Duration,
) -> Result<GracefulStopOutcome, crate::Error> {
    assert!(!grace_period.is_zero(), "grace_period must be positive");
    let grace = time::Duration::try_from(grace_period)
        .unwrap_or_else(|_| unreachable!("bounded grace_period fits in time::Duration"));
    let (jobs, summaries) = load_slot_end_jobs(connection, run_id).await?;

    let mut cancelled = 0_usize;
    let mut moved_to_stopping = 0_usize;
    let mut any_stopping = false;

    for job in jobs {
        match job.state {
            crate::types::JobState::Queued | crate::types::JobState::Leased => {
                let updated = cancel_slot_end_job(connection, &job, summaries.get(&job.id)).await?;
                cancelled = cancelled.saturating_add(updated);
            },
            crate::types::JobState::Running => {
                if crate::queries::runs::transition_running_job_to_stopping(connection, &job, grace)
                    .await?
                {
                    moved_to_stopping = moved_to_stopping.saturating_add(1);
                    any_stopping = true;
                }
            },
            crate::types::JobState::Stopping => {
                any_stopping = true;
            },
            crate::types::JobState::Succeeded
            | crate::types::JobState::Failed
            | crate::types::JobState::Cancelled
            | crate::types::JobState::TimedOut
            | crate::types::JobState::WorkerLost
            | crate::types::JobState::Crashed
            | crate::types::JobState::Incomplete
            | crate::types::JobState::Preempted => {},
        }
    }

    let run_concluded = if any_stopping {
        if moved_to_stopping > 0 || cancelled > 0 {
            notify_run_changed(connection, run_id).await?;
        }
        false
    } else {
        reconcile_terminal_run(connection, run_id, crate::types::RunCancelReason::Timeout).await?
    };

    Ok(GracefulStopOutcome { moved_to_stopping, cancelled, any_stopping, run_concluded })
}

pub async fn force_kill_run_for_slot(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<ForceKillOutcome, crate::Error> {
    let now = connection.now();
    let (jobs, summaries) = load_slot_end_jobs(connection, run_id).await?;

    let mut cancelled = 0_usize;
    let mut preempted_count = 0_usize;
    let mut preempted_jobs = Vec::new();

    for job in jobs {
        match job.state {
            crate::types::JobState::Queued => {
                let updated = cancel_slot_end_job(connection, &job, summaries.get(&job.id)).await?;
                cancelled = cancelled.saturating_add(updated);
            },
            crate::types::JobState::Leased
            | crate::types::JobState::Running
            | crate::types::JobState::Stopping => {
                if crate::queries::runs::preempt_batch_job(connection, &job).await? {
                    preempted_count = preempted_count.saturating_add(1);
                    if let (Some(worker_id), Some(started_at)) = (job.worker_id, job.started_at) {
                        preempted_jobs.push(crate::queries::runs::PreemptedJob {
                            run_id: job.run_id,
                            name: job.name,
                            worker_id,
                            started_at,
                            finished_at: now.get(),
                        });
                    }
                }
            },
            crate::types::JobState::Succeeded
            | crate::types::JobState::Failed
            | crate::types::JobState::Cancelled
            | crate::types::JobState::TimedOut
            | crate::types::JobState::WorkerLost
            | crate::types::JobState::Crashed
            | crate::types::JobState::Incomplete
            | crate::types::JobState::Preempted => {},
        }
    }

    assert!(preempted_jobs.len() <= preempted_count);
    let run_concluded =
        reconcile_terminal_run(connection, run_id, crate::types::RunCancelReason::Timeout).await?;
    Ok(ForceKillOutcome { cancelled, preempted_count, preempted_jobs, run_concluded })
}

async fn reconcile_terminal_run(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    pending_cancel_reason: crate::types::RunCancelReason,
) -> Result<bool, crate::Error> {
    let Some(run) = crate::schema::runs::table
        .find(run_id)
        .select(crate::queries::runs::RunRow::as_select())
        .load_at_most_one(connection)
        .await?
    else {
        return Ok(false);
    };

    let conclusion = match run.state {
        crate::types::RunState::Held | crate::types::RunState::Pending => {
            crate::queries::runs::RunConclusion::Cancelled(pending_cancel_reason)
        },
        crate::types::RunState::Waiting | crate::types::RunState::Running => {
            let jobs = crate::schema::jobs::table
                .filter(crate::schema::jobs::run_id.eq(run.id))
                .select(crate::queries::ci_runs::JobReconcileRow::as_select())
                .load_at_most(connection, crate::queries::runs::JOBS_PER_RUN_MAX)
                .await?;
            let Some(final_state) =
                crate::queries::ci_runs::terminal_run_state(run.trigger_event, &jobs)
            else {
                return Ok(false);
            };
            match final_state {
                crate::types::RunState::Succeeded => crate::queries::runs::RunConclusion::Succeeded,
                crate::types::RunState::Failed => crate::queries::runs::RunConclusion::Failed,
                crate::types::RunState::Held
                | crate::types::RunState::Pending
                | crate::types::RunState::Waiting
                | crate::types::RunState::Running
                | crate::types::RunState::Cancelled => {
                    unreachable!("terminal_run_state returns only Succeeded or Failed")
                },
            }
        },
        crate::types::RunState::Succeeded
        | crate::types::RunState::Failed
        | crate::types::RunState::Cancelled => return Ok(false),
    };
    let concluded =
        crate::queries::runs::conclude_run_versioned(connection, &run, conclusion).await?;
    if concluded {
        notify_run_changed(connection, run.id).await?;
    }
    Ok(concluded)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_slot_end_summary_stays_bounded_when_many_workers_explain_the_wait() {
        let attempt = |raw: i16| crate::types::NonNegativeSmallint::try_from(raw).unwrap();
        assert_eq!(
            super::slot_end_summary(attempt(0), "desktop is draining").as_str(),
            "Not started before its slot ended: desktop is draining",
        );
        let reasons = "é: veto; ".repeat(crate::types::SUMMARY_MARKDOWN_BYTES_MAX);
        let summary = super::slot_end_summary(attempt(1), &reasons);
        assert!(summary.as_str().starts_with("Not finished before its slot ended: é: veto; "));
        assert!(summary.as_str().len() <= super::SCHEDULE_FAILURE_REASON_BYTES_MAX);
    }

    #[test]
    fn extract_schedule_failure_reason_takes_bounded_first_non_empty_line() {
        let multi = crate::types::SummaryMarkdown::try_from(
            "\n  first failure line  \nsecond line\nthird line".to_owned(),
        )
        .unwrap();
        assert_eq!(
            super::extract_schedule_failure_reason(&multi).as_deref(),
            Some("first failure line"),
        );

        let long = crate::types::SummaryMarkdown::try_from("é".repeat(2_000)).unwrap();
        let extracted = super::extract_schedule_failure_reason(&long).unwrap();
        assert!(extracted.len() <= super::SCHEDULE_FAILURE_REASON_BYTES_MAX);
        assert_ne!(extracted, "");

        let blank = crate::types::SummaryMarkdown::try_from("   \n  \t  ".to_owned()).unwrap();
        assert_eq!(super::extract_schedule_failure_reason(&blank), None);
    }
}
