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
        run_public_id: view.run_public_id.map(|id| id.to_string()),
        run_state: view.run_state.map(crate::grpc::domain::proto_run_state),
        has_crashed_job: view.has_crashed_job,
        created_at: Some(crate::grpc::timestamp(view.slot.created_at)),
        updated_at: Some(crate::grpc::timestamp(view.slot.updated_at)),
        run_id: view.slot.run_id.map(|id| *id),
        shard_index,
        shard_count,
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

fn extract_bearer_token(
    metadata: &tonic::metadata::MetadataMap,
) -> Option<features::admin_sessions::Token> {
    metadata
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.strip_prefix(crate::grpc::admin::BEARER))
        .and_then(|token| features::admin_sessions::Token::from_text(token).ok())
}

fn conflict_status(conflict: &features::schedules::SlotConflict) -> tonic::Status {
    tonic::Status::already_exists(conflict.to_string())
}

fn window_error_status(error: features::schedules::TimeWindowError) -> tonic::Status {
    tonic::Status::invalid_argument(error.to_string())
}

fn schedule_method(rpc_name: &'static str) -> database::queries::admin_logs::Method {
    database::queries::admin_logs::Method::new(
        database::queries::admin_logs::SCHEDULES_SERVICE,
        rpc_name,
    )
    .unwrap_or_else(|error| unreachable!("static SchedulesService method is valid: {error}"))
}

fn serialize_audit_body(value: &serde_json::Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(value)
        .unwrap_or_else(|error| unreachable!("serde_json::Value serialization failed: {error}"));
    if bytes.len() <= features::admin_logs::BODY_BYTES_MAX {
        return bytes;
    }
    let summary = serde_json::json!({
        "truncated": true,
        "original_bytes": bytes.len(),
    });
    let summary_bytes = serde_json::to_vec(&summary)
        .unwrap_or_else(|error| unreachable!("truncated summary JSON failed: {error}"));
    assert!(summary_bytes.len() <= features::admin_logs::BODY_BYTES_MAX);
    summary_bytes
}

impl Schedules {
    async fn run_admin_write<R, F, Fut>(
        &self,
        metadata: &tonic::metadata::MetadataMap,
        rpc_name: &'static str,
        audit_body: &serde_json::Value,
        action: F,
    ) -> Result<tonic::Response<R>, tonic::Status>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<R, tonic::Status>>,
    {
        let token = extract_bearer_token(metadata);
        let body = serialize_audit_body(audit_body);
        let trace_id = telemetry::trace_id().and_then(database::queries::admin_logs::TraceId::new);
        let call = features::admin_logs::Call {
            token: token.as_ref(),
            method: schedule_method(rpc_name),
            body: &body,
            trace_id,
            commit: self.state.commit,
        };
        let (opened, auth) = features::admin_logs::open_authenticated(
            &self.state.database,
            &*self.state.cipher,
            call,
        )
        .await
        .map_err(crate::grpc::admin::log_error)?;

        let result = match auth {
            features::admin_sessions::AuthenticateOutcome::NoSession => {
                Err(tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION))
            },
            features::admin_sessions::AuthenticateOutcome::MustChangePassword => {
                Err(tonic::Status::permission_denied(crate::grpc::admin::MUST_CHANGE))
            },
            features::admin_sessions::AuthenticateOutcome::Full(_) => {
                action().await.map(tonic::Response::new)
            },
        };

        let code = crate::grpc::admin::logged_code(
            result.as_ref().map_or_else(tonic::Status::code, |_| tonic::Code::Ok),
        );
        if let Err(error) = features::admin_logs::answer(&self.state.database, opened, code).await {
            tracing::error!(
                %error,
                rpc = rpc_name,
                "schedule write ran and its audit log has no code"
            );
        }
        result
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
        let (metadata, _, req) = request.into_parts();
        let kind = parse_batch_kind(&req.kind);
        let audit_body = serde_json::json!({
            "project_public_id": req.project_public_id,
            "kind": kind.as_str(),
            "capacity_unit": req.capacity_unit,
            "days_of_week": {
                "monday": req.days_of_week.monday,
                "tuesday": req.days_of_week.tuesday,
                "wednesday": req.days_of_week.wednesday,
                "thursday": req.days_of_week.thursday,
                "friday": req.days_of_week.friday,
                "saturday": req.days_of_week.saturday,
                "sunday": req.days_of_week.sunday,
            },
            "start_minute_of_day": req.start_minute_of_day,
            "time_zone": req.time_zone,
            "duration_seconds": req.duration_seconds,
            "enabled": req.enabled,
            "shard_count": req.shard_count,
        });
        self.run_admin_write(&metadata, "CreateSchedule", &audit_body, || async {
            let project_public_id =
                crate::grpc::domain::parse_uuid("project_public_id", &req.project_public_id)?;
            let schedule_kind = parse_schedule_kind(kind, req.shard_count)?;
            let capacity_unit = parse_capacity_unit(&req.capacity_unit)?;
            let days_of_week = parse_days_of_week(&req.days_of_week)?;
            let start_minute_of_day = parse_minute_of_day(req.start_minute_of_day)?;
            let time_zone = parse_time_zone(&req.time_zone)?;
            let duration_seconds = parse_duration_seconds(req.duration_seconds)?;
            let outcome = features::schedules::create_schedule(
                &self.state.database,
                features::schedules::CreateScheduleRequest {
                    project_public_id,
                    kind: schedule_kind,
                    capacity_unit,
                    days_of_week,
                    start_minute_of_day,
                    time_zone,
                    duration_seconds,
                    enabled: req.enabled,
                },
            )
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::schedules::CreateScheduleOutcome::Created {
                    schedule,
                    materialized_slots,
                } => Ok(crate::proto::CreateScheduleResponse {
                    schedule: Some(proto_schedule(&schedule)),
                    materialized_slots: materialized_slots.iter().map(proto_slot).collect(),
                }),
                features::schedules::CreateScheduleOutcome::ProjectNotFound => {
                    Err(tonic::Status::not_found("project not found"))
                },
                features::schedules::CreateScheduleOutcome::ProjectDisabled => {
                    Err(tonic::Status::failed_precondition("project is disabled"))
                },
                features::schedules::CreateScheduleOutcome::InvalidTimeZone => {
                    Err(tonic::Status::invalid_argument("time_zone: unknown IANA time zone"))
                },
                features::schedules::CreateScheduleOutcome::TargetExceedsBatchLane(reason) => {
                    Err(tonic::Status::failed_precondition(reason))
                },
                features::schedules::CreateScheduleOutcome::Conflict(conflict) => {
                    Err(conflict_status(&conflict))
                },
            }
        })
        .await
    }

    async fn update_schedule(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpdateScheduleRequest>,
    ) -> Result<tonic::Response<crate::proto::UpdateScheduleResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let kind = parse_batch_kind(&req.kind);
        let audit_body = serde_json::json!({
            "public_id": req.public_id,
            "kind": kind.as_str(),
            "capacity_unit": req.capacity_unit,
            "days_of_week": {
                "monday": req.days_of_week.monday,
                "tuesday": req.days_of_week.tuesday,
                "wednesday": req.days_of_week.wednesday,
                "thursday": req.days_of_week.thursday,
                "friday": req.days_of_week.friday,
                "saturday": req.days_of_week.saturday,
                "sunday": req.days_of_week.sunday,
            },
            "start_minute_of_day": req.start_minute_of_day,
            "time_zone": req.time_zone,
            "duration_seconds": req.duration_seconds,
            "enabled": req.enabled,
            "shard_count": req.shard_count,
        });
        self.run_admin_write(&metadata, "UpdateSchedule", &audit_body, || async {
            let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
            let schedule_kind = parse_schedule_kind(kind, req.shard_count)?;
            let capacity_unit = parse_capacity_unit(&req.capacity_unit)?;
            let days_of_week = parse_days_of_week(&req.days_of_week)?;
            let start_minute_of_day = parse_minute_of_day(req.start_minute_of_day)?;
            let time_zone = parse_time_zone(&req.time_zone)?;
            let duration_seconds = parse_duration_seconds(req.duration_seconds)?;
            let outcome = features::schedules::update_schedule(
                &self.state.database,
                features::schedules::UpdateScheduleRequest {
                    public_id,
                    kind: schedule_kind,
                    capacity_unit,
                    days_of_week,
                    start_minute_of_day,
                    time_zone,
                    duration_seconds,
                    enabled: req.enabled,
                },
            )
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::schedules::UpdateScheduleOutcome::Updated {
                    schedule,
                    materialized_slots,
                } => Ok(crate::proto::UpdateScheduleResponse {
                    schedule: Some(proto_schedule(&schedule)),
                    materialized_slots: materialized_slots.iter().map(proto_slot).collect(),
                }),
                features::schedules::UpdateScheduleOutcome::NotFound => {
                    Err(tonic::Status::not_found("schedule not found"))
                },
                features::schedules::UpdateScheduleOutcome::ProjectDisabled => {
                    Err(tonic::Status::failed_precondition("project is disabled"))
                },
                features::schedules::UpdateScheduleOutcome::InvalidTimeZone => {
                    Err(tonic::Status::invalid_argument("time_zone: unknown IANA time zone"))
                },
                features::schedules::UpdateScheduleOutcome::TargetExceedsBatchLane(reason) => {
                    Err(tonic::Status::failed_precondition(reason))
                },
                features::schedules::UpdateScheduleOutcome::Conflict(conflict) => {
                    Err(conflict_status(&conflict))
                },
            }
        })
        .await
    }

    async fn set_schedule_enabled(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetScheduleEnabledRequest>,
    ) -> Result<tonic::Response<crate::proto::SetScheduleEnabledResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let enabled = match req.switch {
            crate::grpc::whole::public::set_schedule_enabled_request::Switch::On(()) => true,
            crate::grpc::whole::public::set_schedule_enabled_request::Switch::Off(()) => false,
        };
        let audit_body = serde_json::json!({
            "public_id": req.public_id,
            "enabled": enabled,
        });
        self.run_admin_write(&metadata, "SetScheduleEnabled", &audit_body, || async {
            let public_id = crate::grpc::domain::parse_uuid("public_id", &req.public_id)?;
            let outcome =
                features::schedules::set_schedule_enabled(&self.state.database, public_id, enabled)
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
                features::schedules::SetScheduleEnabledOutcome::TargetExceedsBatchLane(reason) => {
                    Err(tonic::Status::failed_precondition(reason))
                },
                features::schedules::SetScheduleEnabledOutcome::Conflict(conflict) => {
                    Err(conflict_status(&conflict))
                },
            }
        })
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
        let (metadata, _, req) = request.into_parts();
        let kind = parse_batch_kind(&req.kind);
        let audit_body = serde_json::json!({
            "project_public_id": req.project_public_id,
            "kind": kind.as_str(),
            "capacity_unit": req.capacity_unit,
            "starts_at_seconds": req.starts_at.seconds,
            "ends_at_seconds": req.ends_at.seconds,
        });
        self.run_admin_write(&metadata, "BookSlot", &audit_body, || async {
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
        })
        .await
    }

    async fn update_slot(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpdateSlotRequest>,
    ) -> Result<tonic::Response<crate::proto::UpdateSlotResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let kind = parse_batch_kind(&req.kind);
        let audit_body = serde_json::json!({
            "public_id": req.public_id,
            "kind": kind.as_str(),
            "capacity_unit": req.capacity_unit,
            "starts_at_seconds": req.starts_at.seconds,
            "ends_at_seconds": req.ends_at.seconds,
        });
        self.run_admin_write(&metadata, "UpdateSlot", &audit_body, || async {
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
        })
        .await
    }

    async fn cancel_slot(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CancelSlotRequest>,
    ) -> Result<tonic::Response<crate::proto::CancelSlotResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({ "public_id": req.public_id });
        self.run_admin_write(&metadata, "CancelSlot", &audit_body, || async {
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
        })
        .await
    }

    async fn start_slot_now(
        &self,
        request: tonic::Request<crate::grpc::whole::public::StartSlotNowRequest>,
    ) -> Result<tonic::Response<crate::proto::StartSlotNowResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({ "public_id": req.public_id });
        self.run_admin_write(&metadata, "StartSlotNow", &audit_body, || async {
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
        })
        .await
    }
}
