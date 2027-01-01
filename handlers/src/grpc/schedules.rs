pub(crate) struct Schedules {
    pub(crate) state: crate::state::AppState,
}

fn proto_batch_kind(kind: database::types::BatchKind) -> i32 {
    match kind {
        database::types::BatchKind::Fuzz => crate::proto::BatchKind::Fuzz.into(),
        database::types::BatchKind::Mutation => crate::proto::BatchKind::Mutation.into(),
    }
}

fn proto_slot_status(status: database::types::SlotStatus) -> i32 {
    match status {
        database::types::SlotStatus::Scheduled => crate::proto::SlotStatus::Scheduled.into(),
        database::types::SlotStatus::Active => crate::proto::SlotStatus::Active.into(),
        database::types::SlotStatus::Completed => crate::proto::SlotStatus::Completed.into(),
        database::types::SlotStatus::Cancelled => crate::proto::SlotStatus::Cancelled.into(),
        database::types::SlotStatus::Missed => crate::proto::SlotStatus::Missed.into(),
    }
}

fn proto_ci_schedule_readiness(readiness: features::ci_schedules::CiScheduleReadiness) -> i32 {
    match readiness {
        features::ci_schedules::CiScheduleReadiness::Ready => {
            crate::proto::CiScheduleReadiness::Ready.into()
        },
        features::ci_schedules::CiScheduleReadiness::Blocked(
            database::types::CiScheduleSkipReason::ProjectDisabled,
        ) => crate::proto::CiScheduleReadiness::ProjectDisabled.into(),
        features::ci_schedules::CiScheduleReadiness::Blocked(
            database::types::CiScheduleSkipReason::AppNotInstalled,
        ) => crate::proto::CiScheduleReadiness::AppNotInstalled.into(),
        features::ci_schedules::CiScheduleReadiness::Blocked(
            database::types::CiScheduleSkipReason::MissingBranchHead,
        ) => crate::proto::CiScheduleReadiness::MissingBranchHead.into(),
    }
}

fn proto_ci_schedule(view: &features::ci_schedules::CiScheduleView) -> crate::proto::CiSchedule {
    crate::proto::CiSchedule {
        public_id: view.schedule.public_id.to_string(),
        project_public_id: view.project_public_id.to_string(),
        project_slug: view.project_slug.clone().into_string(),
        name: view.schedule.name.as_deref().map(str::to_owned),
        cron_expression: (*view.schedule.cron_expression).to_owned(),
        ref_name: view.schedule.ref_name.as_str().to_owned(),
        time_zone: view.schedule.time_zone.as_str().to_owned(),
        next_run_at: view.next_run_at.map(crate::grpc::timestamp),
        last_fired_at: view.schedule.last_fired_minute.map(crate::grpc::timestamp),
        readiness: proto_ci_schedule_readiness(view.readiness),
        created_at: Some(crate::grpc::timestamp(view.schedule.created_at)),
        updated_at: Some(crate::grpc::timestamp(view.schedule.updated_at)),
        last_run: view.last_run.as_ref().map(|run| crate::proto::CiScheduleLastRun {
            scheduled_at: Some(crate::grpc::timestamp(run.scheduled_at)),
            run_id: *run.run_id,
            run_public_id: run.run_public_id.to_string(),
            state: crate::grpc::domain::proto_run_state(run.state),
        }),
    }
}

fn proto_ci_schedule_skip_reason(reason: database::types::CiScheduleSkipReason) -> i32 {
    match reason {
        database::types::CiScheduleSkipReason::ProjectDisabled => {
            crate::proto::CiScheduleSkipReason::ProjectDisabled.into()
        },
        database::types::CiScheduleSkipReason::AppNotInstalled => {
            crate::proto::CiScheduleSkipReason::AppNotInstalled.into()
        },
        database::types::CiScheduleSkipReason::MissingBranchHead => {
            crate::proto::CiScheduleSkipReason::MissingBranchHead.into()
        },
    }
}

fn proto_ci_schedule_occurrence(
    occurrence: &features::ci_schedules::CiScheduleOccurrence,
) -> crate::proto::CiScheduleOccurrence {
    let outcome = match &occurrence.outcome {
        features::ci_schedules::CiScheduleRunOutcome::Upcoming => {
            crate::proto::ci_schedule_occurrence::Outcome::Upcoming(())
        },
        features::ci_schedules::CiScheduleRunOutcome::Started(run) => {
            crate::proto::ci_schedule_occurrence::Outcome::Started(
                crate::proto::CiScheduleStarted {
                    run_id: *run.run_id,
                    run_public_id: run.run_public_id.to_string(),
                    state: crate::grpc::domain::proto_run_state(run.state),
                },
            )
        },
        features::ci_schedules::CiScheduleRunOutcome::Skipped(reason) => {
            crate::proto::ci_schedule_occurrence::Outcome::Skipped(proto_ci_schedule_skip_reason(
                *reason,
            ))
        },
        features::ci_schedules::CiScheduleRunOutcome::Missed => {
            crate::proto::ci_schedule_occurrence::Outcome::Missed(())
        },
    };
    crate::proto::CiScheduleOccurrence {
        scheduled_at: Some(crate::grpc::timestamp(occurrence.scheduled_at)),
        outcome: Some(outcome),
    }
}

fn proto_ci_schedule_runs(
    runs: &features::ci_schedules::CiScheduleRuns,
) -> crate::proto::CiScheduleRuns {
    let occurrences = match &runs.occurrences {
        features::ci_schedules::CiScheduleOccurrences::Each(occurrences) => {
            crate::proto::ci_schedule_runs::Occurrences::Each(crate::proto::CiScheduleOccurrences {
                occurrences: occurrences.iter().map(proto_ci_schedule_occurrence).collect(),
            })
        },
        features::ci_schedules::CiScheduleOccurrences::Hourly(hours) => {
            crate::proto::ci_schedule_runs::Occurrences::Hourly(crate::proto::CiScheduleHours {
                hours: hours
                    .iter()
                    .map(|hour| crate::proto::CiScheduleHour {
                        starts_at: Some(crate::grpc::timestamp(hour.starts_at)),
                        upcoming: hour.upcoming,
                        started: hour.started,
                        skipped: hour.skipped,
                        missed: hour.missed,
                    })
                    .collect(),
            })
        },
    };
    crate::proto::CiScheduleRuns {
        ci_schedule_public_id: runs.schedule_public_id.map(|id| id.to_string()),
        project_public_id: runs.project_public_id.to_string(),
        project_slug: runs.project_slug.clone().into_string(),
        name: runs.name.as_deref().map(str::to_owned),
        cron_expression: (*runs.spec.cron_expression).to_owned(),
        ref_name: runs.spec.ref_name.as_str().to_owned(),
        time_zone: runs.spec.time_zone.as_str().to_owned(),
        occurrences: Some(occurrences),
    }
}

const fn proto_days_of_week(mask: database::types::DaysOfWeekMask) -> crate::proto::DaysOfWeek {
    crate::proto::DaysOfWeek {
        monday: mask.contains(time::Weekday::Monday),
        tuesday: mask.contains(time::Weekday::Tuesday),
        wednesday: mask.contains(time::Weekday::Wednesday),
        thursday: mask.contains(time::Weekday::Thursday),
        friday: mask.contains(time::Weekday::Friday),
        saturday: mask.contains(time::Weekday::Saturday),
        sunday: mask.contains(time::Weekday::Sunday),
    }
}

fn proto_shard_coverage(
    coverage: &features::schedules::ShardCycleCoverage,
) -> crate::proto::ShardCycleCoverage {
    let shard_count = u32::try_from(coverage.shard_count.get())
        .unwrap_or_else(|_| unreachable!("MutationShardCount is positive and fits in u32"));
    let next_shard = u32::try_from(coverage.next_shard.get())
        .unwrap_or_else(|_| unreachable!("MutationShardIndex is non-negative and fits in u32"));
    let recent_slots_count = u32::from(coverage.recent_slots_count);
    assert!(next_shard < shard_count);
    assert!(recent_slots_count <= shard_count);
    assert!(coverage.covered_shards.len() <= usize::from(coverage.recent_slots_count));
    let covered_shards = coverage
        .covered_shards
        .iter()
        .map(|index| {
            let value = u32::try_from(index.get()).unwrap_or_else(|_| {
                unreachable!("MutationShardIndex is non-negative and fits in u32")
            });
            assert!(value < shard_count);
            value
        })
        .collect();
    crate::proto::ShardCycleCoverage { shard_count, next_shard, recent_slots_count, covered_shards }
}

fn proto_schedule_last_run(
    last_run: &database::queries::schedules::ScheduleLastRun,
) -> crate::proto::ScheduleLastRun {
    crate::proto::ScheduleLastRun {
        run_id: *last_run.run_id,
        run_public_id: last_run.run_public_id.to_string(),
        state: crate::grpc::domain::proto_run_state(last_run.lifecycle.state()),
        started_at: last_run.lifecycle.started_at().map(crate::grpc::timestamp),
        finished_at: last_run.lifecycle.finished_at().map(crate::grpc::timestamp),
        failure_reason: last_run.lifecycle.failure_reason().map(str::to_owned),
    }
}

fn proto_schedule(view: &features::schedules::ScheduleView) -> crate::proto::Schedule {
    let start_minute_of_day = u32::try_from(view.schedule.start_minute_of_day.get())
        .unwrap_or_else(|_| unreachable!("MinuteOfDay is non-negative and fits in u32"));
    let duration_seconds = u32::try_from(view.schedule.duration_seconds.get())
        .unwrap_or_else(|_| unreachable!("ScheduleDurationSeconds is positive and fits in u32"));
    let shard = view.schedule.mutation_shard();
    let shard_count = shard.map(|value| {
        u32::try_from(value.count().get())
            .unwrap_or_else(|_| unreachable!("MutationShardCount is positive and fits in u32"))
    });
    let next_shard = shard.map(|value| {
        u32::try_from(value.index().get())
            .unwrap_or_else(|_| unreachable!("MutationShardIndex is non-negative and fits in u32"))
    });
    crate::proto::Schedule {
        public_id: view.schedule.public_id.to_string(),
        project_public_id: view.project_public_id.to_string(),
        project_slug: view.project_slug.clone().into_string(),
        kind: proto_batch_kind(view.schedule.kind),
        capacity_unit: view.schedule.capacity_unit.clone().into_string(),
        days_of_week: Some(proto_days_of_week(view.schedule.days_of_week)),
        start_minute_of_day,
        time_zone: view.schedule.time_zone.clone().into_string(),
        duration_seconds,
        enabled: view.schedule.enabled,
        created_at: Some(crate::grpc::timestamp(view.schedule.created_at)),
        updated_at: Some(crate::grpc::timestamp(view.schedule.updated_at)),
        shard_count,
        next_shard,
        shard_coverage: view.shard_coverage.as_deref().map(proto_shard_coverage),
        last_run: view.last_run.as_deref().map(proto_schedule_last_run),
    }
}

fn proto_slot(view: &features::schedules::SlotView) -> crate::proto::Slot {
    let shard = view.slot.mutation_shard();
    let shard_index = shard.map(|value| {
        u32::try_from(value.index().get())
            .unwrap_or_else(|_| unreachable!("MutationShardIndex is non-negative and fits in u32"))
    });
    let shard_count = shard.map(|value| {
        u32::try_from(value.count().get())
            .unwrap_or_else(|_| unreachable!("MutationShardCount is positive and fits in u32"))
    });
    let run = view.run.as_ref();
    crate::proto::Slot {
        public_id: view.slot.public_id.to_string(),
        project_public_id: view.project_public_id.to_string(),
        project_slug: view.project_slug.clone().into_string(),
        schedule_public_id: view.schedule_public_id.map(|id| id.to_string()),
        schedule_date: view.slot.schedule_date.map(|date| date.to_string()),
        schedule_time_zone: view.schedule_time_zone.as_ref().map(|tz| tz.as_str().to_owned()),
        kind: proto_batch_kind(view.slot.kind),
        capacity_unit: view.slot.capacity_unit.clone().into_string(),
        starts_at: Some(crate::grpc::timestamp(view.slot.starts_at)),
        ends_at: Some(crate::grpc::timestamp(view.slot.ends_at)),
        status: proto_slot_status(view.slot.status),
        run_public_id: run.map(|run| run.public_id.to_string()),
        run_state: run.map(|run| crate::grpc::domain::proto_run_state(run.state)),
        has_crashed_job: run.is_some_and(|run| run.has_crashed_job),
        created_at: Some(crate::grpc::timestamp(view.slot.created_at)),
        updated_at: Some(crate::grpc::timestamp(view.slot.updated_at)),
        run_id: view.slot.run_id.map(|id| *id),
        shard_index,
        shard_count,
        failure_reason: run.and_then(|run| run.failure_reason.clone()),
    }
}

const fn parse_batch_kind(
    choice: &crate::grpc::whole::public::BatchKindChoice,
) -> database::types::BatchKind {
    match choice.kind {
        crate::grpc::whole::public::batch_kind_choice::Kind::Fuzz(()) => {
            database::types::BatchKind::Fuzz
        },
        crate::grpc::whole::public::batch_kind_choice::Kind::Mutation(()) => {
            database::types::BatchKind::Mutation
        },
    }
}

fn parse_days_of_week(
    days: &crate::grpc::whole::public::DaysOfWeek,
) -> Result<database::types::DaysOfWeekMask, tonic::Status> {
    let mut mask: i16 = 0;
    if days.monday {
        mask |= database::types::DaysOfWeekMask::MONDAY;
    }
    if days.tuesday {
        mask |= database::types::DaysOfWeekMask::TUESDAY;
    }
    if days.wednesday {
        mask |= database::types::DaysOfWeekMask::WEDNESDAY;
    }
    if days.thursday {
        mask |= database::types::DaysOfWeekMask::THURSDAY;
    }
    if days.friday {
        mask |= database::types::DaysOfWeekMask::FRIDAY;
    }
    if days.saturday {
        mask |= database::types::DaysOfWeekMask::SATURDAY;
    }
    if days.sunday {
        mask |= database::types::DaysOfWeekMask::SUNDAY;
    }
    database::types::DaysOfWeekMask::new(mask)
        .map_err(|error| tonic::Status::invalid_argument(format!("days_of_week: {error}")))
}

fn parse_minute_of_day(raw: u32) -> Result<database::types::MinuteOfDay, tonic::Status> {
    let narrow = i16::try_from(raw).map_err(|_| {
        tonic::Status::invalid_argument("start_minute_of_day: must be within 0..=1439")
    })?;
    database::types::MinuteOfDay::new(narrow)
        .map_err(|error| tonic::Status::invalid_argument(format!("start_minute_of_day: {error}")))
}

fn parse_duration_seconds(
    raw: u32,
) -> Result<database::types::ScheduleDurationSeconds, tonic::Status> {
    let narrow = i32::try_from(raw).map_err(|_| {
        tonic::Status::invalid_argument("duration_seconds: exceeds 24 hours maximum for a schedule")
    })?;
    database::types::ScheduleDurationSeconds::new(narrow)
        .map_err(|error| tonic::Status::invalid_argument(format!("duration_seconds: {error}")))
}

fn parse_shard_count(
    raw: Option<u32>,
) -> Result<Option<database::types::MutationShardCount>, tonic::Status> {
    raw.map(|value| {
        let narrow = i16::try_from(value)
            .map_err(|_| tonic::Status::invalid_argument("shard_count: must be within 1..=31"))?;
        database::types::MutationShardCount::new(narrow)
            .map_err(|error| tonic::Status::invalid_argument(format!("shard_count: {error}")))
    })
    .transpose()
}

fn parse_schedule_kind(
    kind: database::types::BatchKind,
    raw_shard_count: Option<u32>,
) -> Result<features::schedules::ScheduleKindRequest, tonic::Status> {
    let shard_count = parse_shard_count(raw_shard_count)?;
    match (kind, shard_count) {
        (database::types::BatchKind::Fuzz, None) => {
            Ok(features::schedules::ScheduleKindRequest::Fuzz)
        },
        (database::types::BatchKind::Fuzz, Some(_)) => Err(tonic::Status::invalid_argument(
            "shard_count: only supported for mutation schedules",
        )),
        (database::types::BatchKind::Mutation, shard_count) => {
            Ok(features::schedules::ScheduleKindRequest::Mutation { shard_count })
        },
    }
}

fn parse_capacity_unit(raw: &str) -> Result<database::types::CapacityUnitId, tonic::Status> {
    raw.parse::<database::types::CapacityUnitId>()
        .map_err(|error| tonic::Status::invalid_argument(format!("capacity_unit: {error}")))
}

fn parse_time_zone(raw: &str) -> Result<database::types::IanaTimeZone, tonic::Status> {
    raw.parse::<database::types::IanaTimeZone>()
        .map_err(|error| tonic::Status::invalid_argument(format!("time_zone: {error}")))
}

struct ScheduleFields<'a> {
    kind: database::types::BatchKind,
    capacity_unit: &'a str,
    days_of_week: &'a crate::grpc::whole::public::DaysOfWeek,
    start_minute_of_day: u32,
    time_zone: &'a str,
    duration_seconds: u32,
    enabled: bool,
    shard_count: Option<u32>,
}

#[derive(Clone, Copy)]
enum ScheduleTarget<'a> {
    Project { public_id: &'a str },
    Schedule { public_id: &'a str },
}

impl<'a> ScheduleTarget<'a> {
    const fn audit_method(self) -> database::queries::admin_logs::Method {
        match self {
            Self::Project { .. } => crate::grpc::audited::method!(Schedules, "CreateSchedule"),
            Self::Schedule { .. } => crate::grpc::audited::method!(Schedules, "UpdateSchedule"),
        }
    }

    const fn field(self) -> (&'static str, &'a str) {
        match self {
            Self::Project { public_id } => ("project_public_id", public_id),
            Self::Schedule { public_id } => ("public_id", public_id),
        }
    }
}

struct ParsedScheduleFields {
    kind: features::schedules::ScheduleKindRequest,
    capacity_unit: database::types::CapacityUnitId,
    days_of_week: database::types::DaysOfWeekMask,
    start_minute_of_day: database::types::MinuteOfDay,
    time_zone: database::types::IanaTimeZone,
    duration_seconds: database::types::ScheduleDurationSeconds,
}

fn schedule_audit_body(
    target: ScheduleTarget<'_>,
    fields: &ScheduleFields<'_>,
) -> serde_json::Value {
    let (target_key, target_public_id) = target.field();
    serde_json::json!({
        (target_key): target_public_id,
        "kind": fields.kind.as_str(),
        "capacity_unit": fields.capacity_unit,
        "days_of_week": {
            "monday": fields.days_of_week.monday,
            "tuesday": fields.days_of_week.tuesday,
            "wednesday": fields.days_of_week.wednesday,
            "thursday": fields.days_of_week.thursday,
            "friday": fields.days_of_week.friday,
            "saturday": fields.days_of_week.saturday,
            "sunday": fields.days_of_week.sunday,
        },
        "start_minute_of_day": fields.start_minute_of_day,
        "time_zone": fields.time_zone,
        "duration_seconds": fields.duration_seconds,
        "enabled": fields.enabled,
        "shard_count": fields.shard_count,
    })
}

fn parse_schedule_fields(
    fields: &ScheduleFields<'_>,
) -> Result<ParsedScheduleFields, tonic::Status> {
    let kind = parse_schedule_kind(fields.kind, fields.shard_count)?;
    let capacity_unit = parse_capacity_unit(fields.capacity_unit)?;
    let days_of_week = parse_days_of_week(fields.days_of_week)?;
    let start_minute_of_day = parse_minute_of_day(fields.start_minute_of_day)?;
    let time_zone = parse_time_zone(fields.time_zone)?;
    let duration_seconds = parse_duration_seconds(fields.duration_seconds)?;
    Ok(ParsedScheduleFields {
        kind,
        capacity_unit,
        days_of_week,
        start_minute_of_day,
        time_zone,
        duration_seconds,
    })
}

fn conflict_status(conflict: &features::schedules::SlotConflict) -> tonic::Status {
    tonic::Status::already_exists(conflict.to_string())
}

fn window_error_status(error: features::schedules::TimeWindowError) -> tonic::Status {
    tonic::Status::invalid_argument(error.to_string())
}

enum ScheduleWriteOutcome {
    Saved {
        schedule: features::schedules::ScheduleView,
        materialized_slots: Vec<features::schedules::SlotView>,
    },
    ProjectNotFound,
    NotFound,
    ProjectDisabled,
    InvalidTimeZone,
    TargetExceedsBatchLane(String),
    Conflict(features::schedules::SlotConflict),
}

impl From<features::schedules::CreateScheduleOutcome> for ScheduleWriteOutcome {
    fn from(outcome: features::schedules::CreateScheduleOutcome) -> Self {
        match outcome {
            features::schedules::CreateScheduleOutcome::Created {
                schedule,
                materialized_slots,
            } => Self::Saved { schedule, materialized_slots },
            features::schedules::CreateScheduleOutcome::ProjectNotFound => Self::ProjectNotFound,
            features::schedules::CreateScheduleOutcome::ProjectDisabled => Self::ProjectDisabled,
            features::schedules::CreateScheduleOutcome::InvalidTimeZone => Self::InvalidTimeZone,
            features::schedules::CreateScheduleOutcome::TargetExceedsBatchLane(reason) => {
                Self::TargetExceedsBatchLane(reason)
            },
            features::schedules::CreateScheduleOutcome::Conflict(conflict) => {
                Self::Conflict(conflict)
            },
        }
    }
}

impl From<features::schedules::UpdateScheduleOutcome> for ScheduleWriteOutcome {
    fn from(outcome: features::schedules::UpdateScheduleOutcome) -> Self {
        match outcome {
            features::schedules::UpdateScheduleOutcome::Updated {
                schedule,
                materialized_slots,
            } => Self::Saved { schedule, materialized_slots },
            features::schedules::UpdateScheduleOutcome::NotFound => Self::NotFound,
            features::schedules::UpdateScheduleOutcome::ProjectDisabled => Self::ProjectDisabled,
            features::schedules::UpdateScheduleOutcome::InvalidTimeZone => Self::InvalidTimeZone,
            features::schedules::UpdateScheduleOutcome::TargetExceedsBatchLane(reason) => {
                Self::TargetExceedsBatchLane(reason)
            },
            features::schedules::UpdateScheduleOutcome::Conflict(conflict) => {
                Self::Conflict(conflict)
            },
        }
    }
}

impl ScheduleWriteOutcome {
    fn into_proto(
        self,
    ) -> Result<(crate::proto::Schedule, Vec<crate::proto::Slot>), tonic::Status> {
        match self {
            Self::Saved { schedule, materialized_slots } => {
                Ok((proto_schedule(&schedule), materialized_slots.iter().map(proto_slot).collect()))
            },
            Self::ProjectNotFound => Err(tonic::Status::not_found("project not found")),
            Self::NotFound => Err(tonic::Status::not_found("schedule not found")),
            Self::ProjectDisabled => Err(tonic::Status::failed_precondition("project is disabled")),
            Self::InvalidTimeZone => {
                Err(tonic::Status::invalid_argument("time_zone: unknown IANA time zone"))
            },
            Self::TargetExceedsBatchLane(reason) => Err(tonic::Status::failed_precondition(reason)),
            Self::Conflict(conflict) => Err(conflict_status(&conflict)),
        }
    }
}

impl Schedules {
    async fn write_schedule<R>(
        &self,
        extensions: &tonic::codegen::http::Extensions,
        target: ScheduleTarget<'_>,
        fields: ScheduleFields<'_>,
        build_response: impl FnOnce(crate::proto::Schedule, Vec<crate::proto::Slot>) -> R,
    ) -> Result<tonic::Response<R>, tonic::Status> {
        let method = target.audit_method();
        let audit_body = schedule_audit_body(target, &fields);
        crate::grpc::audited::write(&self.state, extensions, method, &audit_body, || async {
            let (target_label, target_raw) = target.field();
            let target_id = crate::grpc::domain::parse_uuid(target_label, target_raw)?;
            let parsed = parse_schedule_fields(&fields)?;
            let outcome = match target {
                ScheduleTarget::Project { .. } => features::schedules::create_schedule(
                    &self.state.database,
                    features::schedules::CreateScheduleRequest {
                        project_public_id: target_id,
                        kind: parsed.kind,
                        capacity_unit: parsed.capacity_unit,
                        days_of_week: parsed.days_of_week,
                        start_minute_of_day: parsed.start_minute_of_day,
                        time_zone: parsed.time_zone,
                        duration_seconds: parsed.duration_seconds,
                        enabled: fields.enabled,
                    },
                )
                .await
                .map(ScheduleWriteOutcome::from),
                ScheduleTarget::Schedule { .. } => features::schedules::update_schedule(
                    &self.state.database,
                    features::schedules::UpdateScheduleRequest {
                        public_id: target_id,
                        kind: parsed.kind,
                        capacity_unit: parsed.capacity_unit,
                        days_of_week: parsed.days_of_week,
                        start_minute_of_day: parsed.start_minute_of_day,
                        time_zone: parsed.time_zone,
                        duration_seconds: parsed.duration_seconds,
                        enabled: fields.enabled,
                    },
                )
                .await
                .map(ScheduleWriteOutcome::from),
            }
            .map_err(|error| crate::grpc::database_status(&error))?;
            let (schedule, materialized_slots) = outcome.into_proto()?;
            Ok(build_response(schedule, materialized_slots))
        })
        .await
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::SchedulesService for Schedules {
    const LIST_SCHEDULES_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_SCHEDULE_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const CREATE_SCHEDULE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UPDATE_SCHEDULE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SET_SCHEDULE_ENABLED_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const LIST_SLOTS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_SLOT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const BOOK_SLOT_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UPDATE_SLOT_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const CANCEL_SLOT_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const START_SLOT_NOW_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const LIST_CI_SCHEDULES_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_CI_SCHEDULE_RUNS_TRANSACTIONS: database::Budget = database::Budget::of(1);

    async fn list_schedules(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListSchedulesRequest>,
    ) -> Result<tonic::Response<crate::proto::ListSchedulesResponse>, tonic::Status> {
        let req = request.into_inner();
        let project_public_id = req
            .project_public_id
            .as_deref()
            .map(|raw| crate::grpc::domain::parse_uuid("project_public_id", raw))
            .transpose()?;
        let limit = crate::grpc::domain::parse_limit(
            req.limit,
            database::queries::schedules::SCHEDULES_LIMIT_MAX,
        )?;
        let outcome = features::schedules::list_schedules(
            &self.state.database,
            project_public_id,
            req.include_disabled,
            limit,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::schedules::ListSchedulesOutcome::Listed(views) => {
                Ok(tonic::Response::new(crate::proto::ListSchedulesResponse {
                    schedules: views.iter().map(proto_schedule).collect(),
                }))
            },
            features::schedules::ListSchedulesOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn list_ci_schedules(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListCiSchedulesRequest>,
    ) -> Result<tonic::Response<crate::proto::ListCiSchedulesResponse>, tonic::Status> {
        let req = request.into_inner();
        let project_public_id = req
            .project_public_id
            .as_deref()
            .map(|raw| crate::grpc::domain::parse_uuid("project_public_id", raw))
            .transpose()?;
        let outcome =
            features::ci_schedules::list_ci_schedules(&self.state.database, project_public_id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::ci_schedules::ListCiSchedulesOutcome::Listed(views) => {
                Ok(tonic::Response::new(crate::proto::ListCiSchedulesResponse {
                    schedules: views.iter().map(proto_ci_schedule).collect(),
                }))
            },
            features::ci_schedules::ListCiSchedulesOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn list_ci_schedule_runs(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListCiScheduleRunsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListCiScheduleRunsResponse>, tonic::Status> {
        let req = request.into_inner();
        let range_start = crate::grpc::parse_timestamp("range_start", req.range_start)?;
        let range_end = crate::grpc::parse_timestamp("range_end", req.range_end)?;
        let window = features::ci_schedules::CiScheduleWindow::new(range_start, range_end)
            .map_err(|error| tonic::Status::invalid_argument(format!("range_end: {error}")))?;
        let project_public_id = req
            .project_public_id
            .as_deref()
            .map(|raw| crate::grpc::domain::parse_uuid("project_public_id", raw))
            .transpose()?;
        let outcome = features::ci_schedules::list_ci_schedule_runs(
            &self.state.database,
            project_public_id,
            window,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::ci_schedules::ListCiScheduleRunsOutcome::Listed(schedules) => {
                Ok(tonic::Response::new(crate::proto::ListCiScheduleRunsResponse {
                    schedules: schedules.iter().map(proto_ci_schedule_runs).collect(),
                }))
            },
            features::ci_schedules::ListCiScheduleRunsOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn get_schedule(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetScheduleRequest>,
    ) -> Result<tonic::Response<crate::proto::GetScheduleResponse>, tonic::Status> {
        let req = request.into_inner();
        let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
        let outcome = features::schedules::get_schedule(&self.state.database, public_id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::schedules::GetScheduleOutcome::Found(view) => {
                Ok(tonic::Response::new(crate::proto::GetScheduleResponse {
                    schedule: Some(proto_schedule(&view)),
                }))
            },
            features::schedules::GetScheduleOutcome::NotFound => {
                Err(tonic::Status::not_found("schedule not found"))
            },
        }
    }

    async fn create_schedule(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CreateScheduleRequest>,
    ) -> Result<tonic::Response<crate::proto::CreateScheduleResponse>, tonic::Status> {
        let (_, extensions, req) = request.into_parts();
        let fields = ScheduleFields {
            kind: parse_batch_kind(&req.kind),
            capacity_unit: &req.capacity_unit,
            days_of_week: &req.days_of_week,
            start_minute_of_day: req.start_minute_of_day,
            time_zone: &req.time_zone,
            duration_seconds: req.duration_seconds,
            enabled: req.enabled,
            shard_count: req.shard_count,
        };
        self.write_schedule(
            &extensions,
            ScheduleTarget::Project { public_id: &req.project_public_id },
            fields,
            |schedule, materialized_slots| crate::proto::CreateScheduleResponse {
                schedule: Some(schedule),
                materialized_slots,
            },
        )
        .await
    }

    async fn update_schedule(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpdateScheduleRequest>,
    ) -> Result<tonic::Response<crate::proto::UpdateScheduleResponse>, tonic::Status> {
        let (_, extensions, req) = request.into_parts();
        let fields = ScheduleFields {
            kind: parse_batch_kind(&req.kind),
            capacity_unit: &req.capacity_unit,
            days_of_week: &req.days_of_week,
            start_minute_of_day: req.start_minute_of_day,
            time_zone: &req.time_zone,
            duration_seconds: req.duration_seconds,
            enabled: req.enabled,
            shard_count: req.shard_count,
        };
        self.write_schedule(
            &extensions,
            ScheduleTarget::Schedule { public_id: &req.public_id },
            fields,
            |schedule, materialized_slots| crate::proto::UpdateScheduleResponse {
                schedule: Some(schedule),
                materialized_slots,
            },
        )
        .await
    }

    async fn set_schedule_enabled(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetScheduleEnabledRequest>,
    ) -> Result<tonic::Response<crate::proto::SetScheduleEnabledResponse>, tonic::Status> {
        let (_, extensions, req) = request.into_parts();
        let enabled = match req.switch {
            crate::grpc::whole::public::set_schedule_enabled_request::Switch::On(()) => true,
            crate::grpc::whole::public::set_schedule_enabled_request::Switch::Off(()) => false,
        };
        let audit_body = serde_json::json!({
            "public_id": req.public_id,
            "enabled": enabled,
        });
        crate::grpc::audited::write(
            &self.state,
            &extensions,
            crate::grpc::audited::method!(Schedules, "SetScheduleEnabled"),
            &audit_body,
            || async {
                let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
                let outcome = features::schedules::set_schedule_enabled(
                    &self.state.database,
                    public_id,
                    enabled,
                )
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::schedules::SetScheduleEnabledOutcome::Updated(view) => {
                        Ok(crate::proto::SetScheduleEnabledResponse {
                            schedule: Some(proto_schedule(&view)),
                        })
                    },
                    features::schedules::SetScheduleEnabledOutcome::NotFound => {
                        Err(tonic::Status::not_found("schedule not found"))
                    },
                    features::schedules::SetScheduleEnabledOutcome::ProjectDisabled => {
                        Err(tonic::Status::failed_precondition("project is disabled"))
                    },
                    features::schedules::SetScheduleEnabledOutcome::TargetExceedsBatchLane(
                        reason,
                    ) => Err(tonic::Status::failed_precondition(reason)),
                    features::schedules::SetScheduleEnabledOutcome::Conflict(conflict) => {
                        Err(conflict_status(&conflict))
                    },
                }
            },
        )
        .await
    }

    async fn list_slots(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListSlotsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListSlotsResponse>, tonic::Status> {
        let req = request.into_inner();
        let range_start = crate::grpc::parse_timestamp("range_start", req.range_start)?;
        let range_end = crate::grpc::parse_timestamp("range_end", req.range_end)?;
        let range = features::schedules::SlotRange::new(range_start, range_end)
            .map_err(|error| tonic::Status::invalid_argument(format!("range_end: {error}")))?;
        let project_public_id = req
            .project_public_id
            .as_deref()
            .map(|raw| crate::grpc::domain::parse_uuid("project_public_id", raw))
            .transpose()?;
        let capacity_unit = req.capacity_unit.as_deref().map(parse_capacity_unit).transpose()?;
        let limit = crate::grpc::domain::parse_limit(
            req.limit,
            database::queries::schedules::SLOTS_LIST_LIMIT_MAX,
        )?;
        let outcome = features::schedules::list_slots(
            &self.state.database,
            features::schedules::ListSlotsRequest {
                range,
                project_public_id,
                capacity_unit,
                exclude_cancelled: req.exclude_cancelled,
                limit,
            },
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::schedules::ListSlotsOutcome::Listed(views) => {
                Ok(tonic::Response::new(crate::proto::ListSlotsResponse {
                    slots: views.iter().map(proto_slot).collect(),
                }))
            },
            features::schedules::ListSlotsOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn get_slot(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetSlotRequest>,
    ) -> Result<tonic::Response<crate::proto::GetSlotResponse>, tonic::Status> {
        let req = request.into_inner();
        let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
        let outcome = features::schedules::get_slot(&self.state.database, public_id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::schedules::GetSlotOutcome::Found(detail) => {
                let project_public_id = detail.slot.project_public_id;
                let run = detail
                    .run
                    .as_deref()
                    .map(|row| crate::grpc::domain::proto_run(project_public_id, row));
                let jobs = detail.jobs.iter().map(crate::grpc::domain::proto_job).collect();
                Ok(tonic::Response::new(crate::proto::GetSlotResponse {
                    slot: Some(proto_slot(&detail.slot)),
                    schedule: detail.schedule.as_ref().map(proto_schedule),
                    run,
                    jobs,
                }))
            },
            features::schedules::GetSlotOutcome::NotFound => {
                Err(tonic::Status::not_found("slot not found"))
            },
        }
    }

    async fn book_slot(
        &self,
        request: tonic::Request<crate::grpc::whole::public::BookSlotRequest>,
    ) -> Result<tonic::Response<crate::proto::BookSlotResponse>, tonic::Status> {
        let (_, extensions, req) = request.into_parts();
        let kind = parse_batch_kind(&req.kind);
        let audit_body = serde_json::json!({
            "project_public_id": req.project_public_id,
            "kind": kind.as_str(),
            "capacity_unit": req.capacity_unit,
            "starts_at_seconds": req.starts_at.seconds,
            "ends_at_seconds": req.ends_at.seconds,
        });
        crate::grpc::audited::write(
            &self.state,
            &extensions,
            crate::grpc::audited::method!(Schedules, "BookSlot"),
            &audit_body,
            || async {
                let project_public_id =
                    crate::grpc::domain::parse_uuid("project_public_id", &req.project_public_id)?;
                let capacity_unit = parse_capacity_unit(&req.capacity_unit)?;
                let starts_at = crate::grpc::parse_timestamp("starts_at", req.starts_at)?;
                let ends_at = crate::grpc::parse_timestamp("ends_at", req.ends_at)?;
                let outcome = features::schedules::book_slot(
                    &self.state.database,
                    features::schedules::BookSlotRequest {
                        project_public_id,
                        kind,
                        capacity_unit,
                        starts_at,
                        ends_at,
                    },
                )
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::schedules::BookSlotOutcome::Booked(view) => {
                        Ok(crate::proto::BookSlotResponse { slot: Some(proto_slot(&view)) })
                    },
                    features::schedules::BookSlotOutcome::ProjectNotFound => {
                        Err(tonic::Status::not_found("project not found"))
                    },
                    features::schedules::BookSlotOutcome::ProjectDisabled => {
                        Err(tonic::Status::failed_precondition("project is disabled"))
                    },
                    features::schedules::BookSlotOutcome::InvalidWindow(error) => {
                        Err(window_error_status(error))
                    },
                    features::schedules::BookSlotOutcome::WindowInPast => {
                        Err(tonic::Status::invalid_argument("ends_at: slot window is in the past"))
                    },
                    features::schedules::BookSlotOutcome::TargetExceedsBatchLane(reason) => {
                        Err(tonic::Status::failed_precondition(reason))
                    },
                    features::schedules::BookSlotOutcome::Conflict(conflict) => {
                        Err(conflict_status(&conflict))
                    },
                }
            },
        )
        .await
    }

    async fn update_slot(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpdateSlotRequest>,
    ) -> Result<tonic::Response<crate::proto::UpdateSlotResponse>, tonic::Status> {
        let (_, extensions, req) = request.into_parts();
        let kind = parse_batch_kind(&req.kind);
        let audit_body = serde_json::json!({
            "public_id": req.public_id,
            "kind": kind.as_str(),
            "capacity_unit": req.capacity_unit,
            "starts_at_seconds": req.starts_at.seconds,
            "ends_at_seconds": req.ends_at.seconds,
        });
        crate::grpc::audited::write(
            &self.state,
            &extensions,
            crate::grpc::audited::method!(Schedules, "UpdateSlot"),
            &audit_body,
            || async {
                let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
                let capacity_unit = parse_capacity_unit(&req.capacity_unit)?;
                let starts_at = crate::grpc::parse_timestamp("starts_at", req.starts_at)?;
                let ends_at = crate::grpc::parse_timestamp("ends_at", req.ends_at)?;
                let outcome = features::schedules::update_slot(
                    &self.state.database,
                    features::schedules::UpdateSlotRequest {
                        public_id,
                        kind,
                        capacity_unit,
                        starts_at,
                        ends_at,
                    },
                )
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::schedules::UpdateSlotOutcome::Updated(view) => {
                        Ok(crate::proto::UpdateSlotResponse { slot: Some(proto_slot(&view)) })
                    },
                    features::schedules::UpdateSlotOutcome::NotFound => {
                        Err(tonic::Status::not_found("slot not found"))
                    },
                    features::schedules::UpdateSlotOutcome::NotScheduled(status) => {
                        Err(tonic::Status::failed_precondition(format!(
                            "slot cannot be edited while in status {}",
                            status.as_str(),
                        )))
                    },
                    features::schedules::UpdateSlotOutcome::InvalidWindow(error) => {
                        Err(window_error_status(error))
                    },
                    features::schedules::UpdateSlotOutcome::WindowInPast => {
                        Err(tonic::Status::invalid_argument("ends_at: slot window is in the past"))
                    },
                    features::schedules::UpdateSlotOutcome::TargetExceedsBatchLane(reason) => {
                        Err(tonic::Status::failed_precondition(reason))
                    },
                    features::schedules::UpdateSlotOutcome::Conflict(conflict) => {
                        Err(conflict_status(&conflict))
                    },
                }
            },
        )
        .await
    }

    async fn cancel_slot(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CancelSlotRequest>,
    ) -> Result<tonic::Response<crate::proto::CancelSlotResponse>, tonic::Status> {
        let (_, extensions, req) = request.into_parts();
        let audit_body = serde_json::json!({ "public_id": req.public_id });
        crate::grpc::audited::write(
            &self.state,
            &extensions,
            crate::grpc::audited::method!(Schedules, "CancelSlot"),
            &audit_body,
            || async {
                let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
                let outcome = features::schedules::cancel_slot(&self.state.database, public_id)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::schedules::CancelSlotOutcome::Cancelled(view) => {
                        Ok(crate::proto::CancelSlotResponse { slot: Some(proto_slot(&view)) })
                    },
                    features::schedules::CancelSlotOutcome::AlreadyTerminal(view) => {
                        Err(tonic::Status::failed_precondition(format!(
                            "slot is already terminal ({})",
                            view.slot.status.as_str(),
                        )))
                    },
                    features::schedules::CancelSlotOutcome::NotFound => {
                        Err(tonic::Status::not_found("slot not found"))
                    },
                }
            },
        )
        .await
    }

    async fn start_slot_now(
        &self,
        request: tonic::Request<crate::grpc::whole::public::StartSlotNowRequest>,
    ) -> Result<tonic::Response<crate::proto::StartSlotNowResponse>, tonic::Status> {
        let (_, extensions, req) = request.into_parts();
        let audit_body = serde_json::json!({ "public_id": req.public_id });
        crate::grpc::audited::write(
            &self.state,
            &extensions,
            crate::grpc::audited::method!(Schedules, "StartSlotNow"),
            &audit_body,
            || async {
                let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
                let outcome = features::schedules::start_slot_now(&self.state.database, public_id)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::schedules::StartSlotNowOutcome::Started { slot, run, jobs } => {
                        let project_public_id = slot.project_public_id;
                        Ok(crate::proto::StartSlotNowResponse {
                            slot: Some(proto_slot(&slot)),
                            run: Some(crate::grpc::domain::proto_run(project_public_id, &run)),
                            jobs: jobs.iter().map(crate::grpc::domain::proto_job).collect(),
                        })
                    },
                    features::schedules::StartSlotNowOutcome::NotFound => {
                        Err(tonic::Status::not_found("slot not found"))
                    },
                    features::schedules::StartSlotNowOutcome::NotScheduled(status) => {
                        Err(tonic::Status::failed_precondition(format!(
                            "slot cannot be started while in status {}",
                            status.as_str(),
                        )))
                    },
                    features::schedules::StartSlotNowOutcome::WindowEnded => {
                        Err(tonic::Status::failed_precondition("slot window has already ended"))
                    },
                    features::schedules::StartSlotNowOutcome::ProjectDisabled => {
                        Err(tonic::Status::failed_precondition("project is disabled"))
                    },
                    features::schedules::StartSlotNowOutcome::NoEnabledTargets => {
                        Err(tonic::Status::failed_precondition(
                            "project has no enabled targets for this batch kind",
                        ))
                    },
                    features::schedules::StartSlotNowOutcome::Conflict(conflict) => {
                        Err(conflict_status(&conflict))
                    },
                }
            },
        )
        .await
    }
}
