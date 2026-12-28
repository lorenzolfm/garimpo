use seal::Seal as _;

pub const RUNS_PER_HOUR_DEFAULT: std::num::NonZeroU16 = std::num::NonZeroU16::new(10).unwrap();

#[derive(Clone)]
pub struct WriteSettings {
    pub runs_per_hour: std::num::NonZeroU16,
    pub trigger: Option<TriggerSettings>,
    pub commit: crate::admin_logs::RunningCommit,
}

#[derive(Clone)]
pub struct TriggerSettings {
    pub github: std::sync::Arc<dyn RefResolver>,
    pub repo_file_fetcher: Option<std::sync::Arc<dyn crate::github::RepoFileFetcher>>,
    pub trusted_senders: crate::github::TrustedSenders,
}

pub enum RequestedRef {
    Branch(database::types::GitRefName),
    Sha(database::types::Commit),
}

pub trait RefResolver: Send + Sync {
    fn resolve<'a>(
        &'a self,
        project: &'a database::queries::ci_projects::Project,
        requested: &'a RequestedRef,
    ) -> std::pin::Pin<Box<dyn Future<Output = Option<database::types::Commit>> + Send + 'a>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteTool {
    TriggerRun,
    RerunJob,
    CancelRun,
    AcknowledgeCrash,
    CreateSchedule,
    BookSlot,
    CancelSlot,
    SetScheduleEnabled,
    SetProjectObservability,
    UpsertProjectProbe,
    DeleteProjectProbe,
}

impl WriteTool {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::TriggerRun => "trigger_run",
            Self::RerunJob => "rerun_job",
            Self::CancelRun => "cancel_run",
            Self::AcknowledgeCrash => "acknowledge_crash",
            Self::CreateSchedule => "create_schedule",
            Self::BookSlot => "book_slot",
            Self::CancelSlot => "cancel_slot",
            Self::SetScheduleEnabled => "set_schedule_enabled",
            Self::SetProjectObservability => "set_project_observability",
            Self::UpsertProjectProbe => "upsert_project_probe",
            Self::DeleteProjectProbe => "delete_project_probe",
        }
    }

    const fn schedule_tool(self) -> Option<database::types::mcp::McpScheduleTool> {
        match self {
            Self::CreateSchedule => Some(database::types::mcp::McpScheduleTool::CreateSchedule),
            Self::BookSlot => Some(database::types::mcp::McpScheduleTool::BookSlot),
            Self::CancelSlot => Some(database::types::mcp::McpScheduleTool::CancelSlot),
            Self::SetScheduleEnabled => {
                Some(database::types::mcp::McpScheduleTool::SetScheduleEnabled)
            },
            Self::TriggerRun
            | Self::RerunJob
            | Self::CancelRun
            | Self::AcknowledgeCrash
            | Self::SetProjectObservability
            | Self::UpsertProjectProbe
            | Self::DeleteProjectProbe => None,
        }
    }

    const fn observability_tool(self) -> Option<database::types::mcp::McpObservabilityTool> {
        match self {
            Self::SetProjectObservability => {
                Some(database::types::mcp::McpObservabilityTool::SetProjectObservability)
            },
            Self::UpsertProjectProbe => {
                Some(database::types::mcp::McpObservabilityTool::UpsertProjectProbe)
            },
            Self::DeleteProjectProbe => {
                Some(database::types::mcp::McpObservabilityTool::DeleteProjectProbe)
            },
            Self::TriggerRun
            | Self::RerunJob
            | Self::CancelRun
            | Self::AcknowledgeCrash
            | Self::CreateSchedule
            | Self::BookSlot
            | Self::CancelSlot
            | Self::SetScheduleEnabled => None,
        }
    }

    const fn consumes_budget(self) -> bool {
        matches!(
            self,
            Self::TriggerRun
                | Self::RerunJob
                | Self::CreateSchedule
                | Self::BookSlot
                | Self::CancelSlot
                | Self::SetScheduleEnabled
                | Self::SetProjectObservability
                | Self::UpsertProjectProbe
                | Self::DeleteProjectProbe
        )
    }

    fn method(self) -> database::queries::admin_logs::Method {
        let name = match self {
            Self::TriggerRun => "McpTriggerRun",
            Self::RerunJob => "McpRerunJob",
            Self::CancelRun => "McpCancelRun",
            Self::AcknowledgeCrash => "McpAcknowledgeCrash",
            Self::CreateSchedule => "McpCreateSchedule",
            Self::BookSlot => "McpBookSlot",
            Self::CancelSlot => "McpCancelSlot",
            Self::SetScheduleEnabled => "McpSetScheduleEnabled",
            Self::SetProjectObservability => "McpSetProjectObservability",
            Self::UpsertProjectProbe => "McpUpsertProjectProbe",
            Self::DeleteProjectProbe => "McpDeleteProjectProbe",
        };
        database::queries::admin_logs::Method::new(database::queries::admin_logs::SERVICE, name)
            .unwrap_or_else(|_| unreachable!("static MCP admin log method"))
    }
}

#[derive(Debug, Clone)]
pub struct CreateScheduleWrite {
    pub project: crate::mcp::ProjectFilter,
    pub kind: database::types::BatchKind,
    pub capacity_unit: database::types::CapacityUnitId,
    pub days_of_week: database::types::DaysOfWeekMask,
    pub start_minute_of_day: database::types::MinuteOfDay,
    pub time_zone: database::types::IanaTimeZone,
    pub duration_seconds: database::types::ScheduleDurationSeconds,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct BookSlotWrite {
    pub project: crate::mcp::ProjectFilter,
    pub kind: database::types::BatchKind,
    pub capacity_unit: database::types::CapacityUnitId,
    pub window: scheduler::TimeWindow,
}

#[derive(Debug, Clone, Copy)]
pub struct CancelSlotWrite {
    pub slot_public_id: database::types::Uuidv7,
}

#[derive(Debug, Clone, Copy)]
pub struct SetScheduleEnabledWrite {
    pub public_id: database::types::Uuidv7,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct SetProjectObservabilityWrite {
    pub project: crate::mcp::ProjectFilter,
    pub request: crate::observability::SetProjectObservabilityRequest,
}

#[derive(Debug, Clone)]
pub struct UpsertProjectProbeWrite {
    pub project: crate::mcp::ProjectFilter,
    pub request: crate::observability::UpsertProjectProbeRequest,
}

#[derive(Debug, Clone)]
pub struct DeleteProjectProbeWrite {
    pub project: crate::mcp::ProjectFilter,
    pub probe: crate::observability::ProbeLookup,
}

pub enum WriteRequest {
    Trigger(crate::mcp::ProjectFilter, RequestedRef, std::collections::BTreeMap<String, String>),
    Rerun(crate::mcp::JobLookup),
    Cancel(crate::mcp::RunLookup),
    Acknowledge(database::types::Uuidv7),
    CreateSchedule(Box<CreateScheduleWrite>),
    BookSlot(Box<BookSlotWrite>),
    CancelSlot(CancelSlotWrite),
    SetScheduleEnabled(SetScheduleEnabledWrite),
    SetProjectObservability(Box<SetProjectObservabilityWrite>),
    UpsertProjectProbe(Box<UpsertProjectProbeWrite>),
    DeleteProjectProbe(Box<DeleteProjectProbeWrite>),
    Invalid(WriteTool, Option<String>),
}

impl WriteRequest {
    fn tool(&self) -> WriteTool {
        match self {
            Self::Trigger(..) => WriteTool::TriggerRun,
            Self::Rerun(_) => WriteTool::RerunJob,
            Self::Cancel(_) => WriteTool::CancelRun,
            Self::Acknowledge(_) => WriteTool::AcknowledgeCrash,
            Self::CreateSchedule(_) => WriteTool::CreateSchedule,
            Self::BookSlot(_) => WriteTool::BookSlot,
            Self::CancelSlot(_) => WriteTool::CancelSlot,
            Self::SetScheduleEnabled(_) => WriteTool::SetScheduleEnabled,
            Self::SetProjectObservability(_) => WriteTool::SetProjectObservability,
            Self::UpsertProjectProbe(_) => WriteTool::UpsertProjectProbe,
            Self::DeleteProjectProbe(_) => WriteTool::DeleteProjectProbe,
            Self::Invalid(tool, _) => *tool,
        }
    }
}

#[derive(Clone, Debug)]
#[must_use]
pub enum WriteOutcome {
    Applied(database::types::RunId),
    ScheduleCreated {
        schedule: Box<crate::schedules::ScheduleView>,
        materialized_slots: Vec<crate::schedules::SlotView>,
        actor: String,
    },
    SlotBooked {
        slot: Box<crate::schedules::SlotView>,
        actor: String,
    },
    SlotCancelled {
        slot: Box<crate::schedules::SlotView>,
        actor: String,
    },
    ScheduleToggled {
        schedule: Box<crate::schedules::ScheduleView>,
        removed_future_slots_count: usize,
        materialized_slots_count: usize,
        actor: String,
    },
    ObservabilitySaved {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        observability: Box<database::queries::observability::ProjectObservabilityRow>,
        effective_loki_selector: String,
        actor: String,
    },
    ProbeUpserted {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        probe: Box<database::queries::observability::ProjectProbeWithFeed>,
        created: bool,
        actor: String,
    },
    ProbeDeleted {
        project_public_id: database::types::Uuidv7,
        project_slug: database::types::ProjectSlug,
        probe: Box<database::queries::observability::ProjectProbeWithFeed>,
        actor: String,
    },
    Conflict(crate::schedules::SlotConflict),
    NotFound(&'static str),
    Denied,
    Invalid(Option<String>),
    Exhausted,
    Refused(String),
}

impl WriteOutcome {
    fn code(&self) -> database::queries::admin_logs::Code {
        match self {
            Self::Applied(_)
            | Self::ScheduleCreated { .. }
            | Self::SlotBooked { .. }
            | Self::SlotCancelled { .. }
            | Self::ScheduleToggled { .. }
            | Self::ObservabilitySaved { .. }
            | Self::ProbeUpserted { .. }
            | Self::ProbeDeleted { .. } => database::queries::admin_logs::Code::Ok,
            Self::Conflict(_) => database::queries::admin_logs::Code::AlreadyExists,
            Self::NotFound(_) => database::queries::admin_logs::Code::NotFound,
            Self::Denied => database::queries::admin_logs::Code::PermissionDenied,
            Self::Invalid(_) => database::queries::admin_logs::Code::InvalidArgument,
            Self::Exhausted => database::queries::admin_logs::Code::ResourceExhausted,
            Self::Refused(_) => database::queries::admin_logs::Code::FailedPrecondition,
        }
    }
}

enum Prepared {
    Trigger(Box<Resolved>),
    Rerun(crate::mcp::JobLookup),
    Cancel(crate::mcp::RunLookup),
    Acknowledge(database::types::Uuidv7),
    CreateSchedule(Box<CreateScheduleWrite>),
    BookSlot(Box<BookSlotWrite>),
    CancelSlot(CancelSlotWrite),
    SetScheduleEnabled(SetScheduleEnabledWrite),
    SetProjectObservability(Box<SetProjectObservabilityWrite>),
    UpsertProjectProbe(Box<UpsertProjectProbeWrite>),
    DeleteProjectProbe(Box<DeleteProjectProbeWrite>),
}

impl Prepared {
    fn conflict_capacity_unit(&self) -> Option<database::types::CapacityUnitId> {
        match self {
            Self::CreateSchedule(request) => Some(request.capacity_unit.clone()),
            Self::BookSlot(request) => Some(request.capacity_unit.clone()),
            Self::Trigger(_)
            | Self::Rerun(_)
            | Self::Cancel(_)
            | Self::Acknowledge(_)
            | Self::CancelSlot(_)
            | Self::SetScheduleEnabled(_)
            | Self::SetProjectObservability(_)
            | Self::UpsertProjectProbe(_)
            | Self::DeleteProjectProbe(_) => None,
        }
    }
}

struct Resolved {
    requested: RequestedRef,
    trusted_senders: crate::github::TrustedSenders,
    project: database::queries::ci_projects::Project,
    sha: database::types::Commit,
    dispatch: Dispatch,
}

enum Dispatch {
    WithoutInputs(Result<database::types::ci::RunInputs, WriteOutcome>),
    WithInputs(database::types::ci::RunInputs),
}

async fn dispatch_inputs(
    config: &TriggerSettings,
    project: &database::queries::ci_projects::Project,
    sha: database::types::Commit,
    inputs: std::collections::BTreeMap<String, String>,
) -> Result<database::types::ci::RunInputs, WriteOutcome> {
    let resolved = if let Some(fetcher) = &config.repo_file_fetcher {
        let fetched = fetcher
            .fetch_repo_file(
                &project.github_owner,
                &project.github_repo,
                project.installation_id,
                crate::github::CI_CONFIG_PATH,
                sha.as_str(),
                crate::github::REPO_CONFIG_BYTES_MAX,
            )
            .await;
        let specs = match fetched {
            Ok(crate::github::RepoFileOutcome::Found(content)) => {
                project_config::parse_ci_toml_dispatch_inputs(&content).map_err(|error| {
                    WriteOutcome::Invalid(Some(format!("invalid ci.toml inputs: {error}")))
                })?
            },
            Ok(crate::github::RepoFileOutcome::NotFound) => {
                project_config::DispatchInputSpecs::default()
            },
            Err(error) => {
                return Err(WriteOutcome::Refused(format!("failed to fetch ci.toml: {error}")));
            },
        };
        project_config::resolve_dispatch_inputs(&specs, &inputs)
            .map_err(|error| WriteOutcome::Invalid(Some(error.to_string())))?
    } else {
        inputs
    };
    database::types::ci::RunInputs::try_new(resolved)
        .map_err(|error| WriteOutcome::Invalid(Some(error.to_string())))
}

async fn resolve(
    pool: &database::Pool,
    settings: &WriteSettings,
    filter: crate::mcp::ProjectFilter,
    requested: RequestedRef,
    inputs: std::collections::BTreeMap<String, String>,
    token_id: database::types::McpTokenId,
) -> Result<Result<Prepared, WriteOutcome>, database::Error> {
    let limit = settings.runs_per_hour;
    if let Err(error) = project_config::validate_raw_dispatch_input_values(&inputs) {
        return Ok(Err(WriteOutcome::Invalid(Some(error.to_string()))));
    }
    let project = pool
        .read(async move |connection| {
            if !database::queries::mcp_actions::budget_available(connection, token_id, limit)
                .await?
            {
                return Ok(Err(WriteOutcome::Exhausted));
            }
            let Some(row) = crate::mcp::resolve_project_filter(connection, &filter).await? else {
                return Ok(Err(WriteOutcome::Refused("project not found".to_owned())));
            };
            if !row.enabled {
                return Ok(Err(WriteOutcome::Refused("project disabled".to_owned())));
            }
            Ok(Ok(database::queries::ci_projects::get_project(connection, row.id).await?))
        })
        .await?;
    let project = match project {
        Ok(project) => project,
        Err(error) => return Ok(Err(error)),
    };
    let Some(config) = &settings.trigger else {
        return Ok(Err(WriteOutcome::Refused(
            "GitHub App and webhook must be configured".to_owned(),
        )));
    };
    let Some(sha) = config.github.resolve(&project, &requested).await else {
        return Ok(Err(WriteOutcome::Refused(
            "cannot verify this ref in the GitHub repository".to_owned(),
        )));
    };
    let without_inputs = inputs.is_empty();
    let resolved = dispatch_inputs(config, &project, sha, inputs).await;
    let dispatch = if without_inputs {
        Dispatch::WithoutInputs(resolved)
    } else {
        match resolved {
            Ok(inputs) => Dispatch::WithInputs(inputs),
            Err(refusal) => return Ok(Err(refusal)),
        }
    };
    Ok(Ok(Prepared::Trigger(Box::new(Resolved {
        project,
        sha,
        requested,
        trusted_senders: config.trusted_senders.clone(),
        dispatch,
    }))))
}

async fn trigger(
    connection: &mut database::WriteConnection<'_>,
    resolved: &Resolved,
) -> Result<WriteOutcome, database::Error> {
    let requested = &resolved.requested;
    let project = &resolved.project;
    let current =
        database::queries::ci_projects::find_project_by_id(connection, project.id).await?;
    if current.as_ref() != Some(project) || !project.enabled {
        return Ok(WriteOutcome::Refused("project changed during GitHub verification".to_owned()));
    }
    let Some(repo) = project.github_repo_id else {
        return Ok(WriteOutcome::Refused("missing GitHub repository identity".to_owned()));
    };
    let branch = match requested {
        RequestedRef::Branch(name) => Some(name),
        RequestedRef::Sha(sha) if *sha == resolved.sha => None,
        RequestedRef::Sha(_) => return Ok(WriteOutcome::Refused("GitHub SHA mismatch".to_owned())),
    };
    let inputs = match &resolved.dispatch {
        Dispatch::WithInputs(inputs) => inputs,
        Dispatch::WithoutInputs(inputs) => {
            if let Some(released) =
                crate::ci_runs::release_run_for_commit_in_tx(connection, project.id, resolved.sha)
                    .await?
            {
                return Ok(WriteOutcome::Applied(released.run.id));
            }
            match inputs {
                Ok(inputs) => inputs,
                Err(refusal) => return Ok(refusal.clone()),
            }
        },
    };
    let trusted = crate::github::effective_trusted(project, &resolved.trusted_senders);
    if !database::queries::mcp_actions::has_trusted_push(
        connection,
        repo,
        resolved.sha,
        branch,
        &trusted,
    )
    .await?
    {
        return Ok(WriteOutcome::Refused(
            "no trusted push for this ref in the project repository".to_owned(),
        ));
    }
    let ref_name = match requested {
        RequestedRef::Branch(name) => name.clone(),
        RequestedRef::Sha(sha) => format!("refs/commits/{sha}")
            .parse()
            .unwrap_or_else(|_| unreachable!("a commit SHA forms a valid ref")),
    };
    let input = crate::github::ci_input(
        project,
        database::queries::ci_runs::RunTrigger::Manual { base_sha: None, inputs: inputs.clone() },
        ref_name,
        resolved.sha,
        "garimpo-mcp".parse().unwrap_or_else(|_| unreachable!("valid MCP actor")),
    );
    Ok(match database::queries::ci_runs::create_run(connection, &input).await? {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => {
            WriteOutcome::Applied(created.run.id)
        },
        _ => WriteOutcome::Refused("project cannot start this run".to_owned()),
    })
}

async fn apply(
    connection: &mut database::WriteConnection<'_>,
    request: &Prepared,
    actor: &str,
    events: &mut Vec<crate::metrics::TerminalJobEvent>,
) -> Result<WriteOutcome, database::Error> {
    match request {
        Prepared::Trigger(resolved) => trigger(connection, resolved).await,
        Prepared::Rerun(lookup) => {
            let job = match lookup {
                crate::mcp::JobLookup::Id(id) => *id,
                crate::mcp::JobLookup::PublicId(id) => {
                    let Some(job) =
                        database::queries::mcp_read::get_job_identity_by_public_id(connection, *id)
                            .await?
                    else {
                        return Ok(WriteOutcome::Refused("job not found".to_owned()));
                    };
                    job.id
                },
            };
            let (outcome, _) = crate::ci_runs::rerun_job_in_tx(connection, job).await?;
            Ok(match outcome {
                database::queries::ci_runs::RerunJobOutcome::Requeued { run, .. } => {
                    WriteOutcome::Applied(run.id)
                },
                database::queries::ci_runs::RerunJobOutcome::NotFound
                | database::queries::ci_runs::RerunJobOutcome::Disabled => {
                    WriteOutcome::Refused("job not found or project or target disabled".to_owned())
                },
                database::queries::ci_runs::RerunJobOutcome::NotRerunnable => {
                    WriteOutcome::Refused("job is not rerunnable".to_owned())
                },
                database::queries::ci_runs::RerunJobOutcome::BlockedByDependency => {
                    WriteOutcome::Refused("job blocked by dependency".to_owned())
                },
                database::queries::ci_runs::RerunJobOutcome::ActiveDependent => {
                    WriteOutcome::Refused("dependent job is still active".to_owned())
                },
                database::queries::ci_runs::RerunJobOutcome::MaxAttemptsReached => {
                    WriteOutcome::Refused("job reached maximum attempts".to_owned())
                },
            })
        },
        Prepared::Cancel(lookup) => {
            let id = match lookup {
                crate::mcp::RunLookup::Id(id) => *id,
                crate::mcp::RunLookup::PublicId(id) => {
                    let Some(run) =
                        database::queries::runs::get_run_by_public_id(connection, *id).await?
                    else {
                        return Ok(WriteOutcome::Refused("run not found".to_owned()));
                    };
                    run.id
                },
            };
            let (outcome, _, terminal) = crate::ci_runs::cancel_run_in_tx(
                connection,
                id,
                database::types::RunCancelReason::UserRequested,
            )
            .await?;
            *events = terminal;
            Ok(match outcome {
                database::queries::ci_runs::CancelRunOutcome::Cancelled(_) => {
                    WriteOutcome::Applied(id)
                },
                database::queries::ci_runs::CancelRunOutcome::AlreadyTerminal => {
                    WriteOutcome::Refused("run already terminal".to_owned())
                },
                database::queries::ci_runs::CancelRunOutcome::NotFound => {
                    WriteOutcome::Refused("run not found".to_owned())
                },
            })
        },
        Prepared::Acknowledge(id) => {
            let Some(run) = database::queries::runs::acknowledge_new_crash(connection, *id).await?
            else {
                return Ok(WriteOutcome::Refused(
                    "crash not found or already acknowledged".to_owned(),
                ));
            };
            Ok(WriteOutcome::Applied(run))
        },
        Prepared::CreateSchedule(req) => {
            let Some(project) =
                crate::mcp::resolve_project_filter(connection, &req.project).await?
            else {
                return Ok(WriteOutcome::NotFound("project not found"));
            };
            let kind = match req.kind {
                database::types::BatchKind::Fuzz => crate::schedules::ScheduleKindRequest::Fuzz,
                database::types::BatchKind::Mutation => {
                    crate::schedules::ScheduleKindRequest::Mutation { shard_count: None }
                },
            };
            let outcome = crate::schedules::create_schedule_in_tx(
                connection,
                &crate::schedules::CreateScheduleRequest {
                    project_public_id: project.public_id,
                    kind,
                    capacity_unit: req.capacity_unit.clone(),
                    days_of_week: req.days_of_week,
                    start_minute_of_day: req.start_minute_of_day,
                    time_zone: req.time_zone.clone(),
                    duration_seconds: req.duration_seconds,
                    enabled: req.enabled,
                },
            )
            .await?;
            Ok(match outcome {
                crate::schedules::CreateScheduleOutcome::Created {
                    schedule,
                    materialized_slots,
                } => WriteOutcome::ScheduleCreated {
                    schedule: Box::new(schedule),
                    materialized_slots,
                    actor: actor.to_owned(),
                },
                crate::schedules::CreateScheduleOutcome::ProjectNotFound => {
                    WriteOutcome::NotFound("project not found")
                },
                crate::schedules::CreateScheduleOutcome::ProjectDisabled => {
                    WriteOutcome::Refused("project disabled".to_owned())
                },
                crate::schedules::CreateScheduleOutcome::InvalidTimeZone => {
                    WriteOutcome::Invalid(Some("time_zone: unknown IANA time zone".to_owned()))
                },
                crate::schedules::CreateScheduleOutcome::TargetExceedsBatchLane(reason) => {
                    WriteOutcome::Refused(reason)
                },
                crate::schedules::CreateScheduleOutcome::Conflict(conflict) => {
                    WriteOutcome::Conflict(conflict)
                },
            })
        },
        Prepared::BookSlot(req) => {
            let Some(project) =
                crate::mcp::resolve_project_filter(connection, &req.project).await?
            else {
                return Ok(WriteOutcome::NotFound("project not found"));
            };
            let outcome = crate::schedules::book_slot_in_tx(
                connection,
                project.public_id,
                req.kind,
                &req.capacity_unit,
                req.window,
            )
            .await?;
            Ok(match outcome {
                crate::schedules::BookSlotOutcome::Booked(slot) => {
                    WriteOutcome::SlotBooked { slot, actor: actor.to_owned() }
                },
                crate::schedules::BookSlotOutcome::ProjectNotFound => {
                    WriteOutcome::NotFound("project not found")
                },
                crate::schedules::BookSlotOutcome::ProjectDisabled => {
                    WriteOutcome::Refused("project disabled".to_owned())
                },
                crate::schedules::BookSlotOutcome::InvalidWindow(_) => {
                    unreachable!("BookSlotWrite holds a validated TimeWindow")
                },
                crate::schedules::BookSlotOutcome::WindowInPast => {
                    WriteOutcome::Invalid(Some("ends_at: slot window is in the past".to_owned()))
                },
                crate::schedules::BookSlotOutcome::TargetExceedsBatchLane(reason) => {
                    WriteOutcome::Refused(reason)
                },
                crate::schedules::BookSlotOutcome::Conflict(conflict) => {
                    WriteOutcome::Conflict(conflict)
                },
            })
        },
        Prepared::CancelSlot(req) => {
            let (outcome, terminal) =
                crate::schedules::cancel_slot_in_tx(connection, req.slot_public_id).await?;
            *events = terminal;
            Ok(match outcome {
                crate::schedules::CancelSlotOutcome::Cancelled(slot) => {
                    WriteOutcome::SlotCancelled { slot, actor: actor.to_owned() }
                },
                crate::schedules::CancelSlotOutcome::AlreadyTerminal(slot) => {
                    WriteOutcome::Refused(format!(
                        "slot is already terminal ({})",
                        slot.slot.status.as_str()
                    ))
                },
                crate::schedules::CancelSlotOutcome::NotFound => {
                    WriteOutcome::NotFound("slot not found")
                },
            })
        },
        Prepared::SetScheduleEnabled(req) => {
            let outcome = crate::schedules::set_schedule_enabled_in_tx(
                connection,
                req.public_id,
                req.enabled,
            )
            .await?;
            Ok(match outcome {
                crate::schedules::SetScheduleEnabledTxOutcome::Updated {
                    schedule,
                    removed_future_slots_count,
                    materialized_slots_count,
                } => WriteOutcome::ScheduleToggled {
                    schedule,
                    removed_future_slots_count,
                    materialized_slots_count,
                    actor: actor.to_owned(),
                },
                crate::schedules::SetScheduleEnabledTxOutcome::NotFound => {
                    WriteOutcome::NotFound("schedule not found")
                },
                crate::schedules::SetScheduleEnabledTxOutcome::ProjectDisabled => {
                    WriteOutcome::Refused("project disabled".to_owned())
                },
                crate::schedules::SetScheduleEnabledTxOutcome::TargetExceedsBatchLane(reason) => {
                    WriteOutcome::Refused(reason)
                },
                crate::schedules::SetScheduleEnabledTxOutcome::Conflict(conflict) => {
                    WriteOutcome::Conflict(conflict)
                },
            })
        },
        Prepared::SetProjectObservability(req) => {
            let Some(project) =
                crate::mcp::resolve_project_filter(connection, &req.project).await?
            else {
                return Ok(WriteOutcome::NotFound("project not found"));
            };
            let observability = crate::observability::set_project_observability_in_tx(
                connection,
                project.id,
                &req.request,
            )
            .await?;
            let effective_loki_selector =
                crate::observability::effective_loki_selector(&observability);
            Ok(WriteOutcome::ObservabilitySaved {
                project_public_id: project.public_id,
                project_slug: project.slug,
                observability: Box::new(observability),
                effective_loki_selector,
                actor: actor.to_owned(),
            })
        },
        Prepared::UpsertProjectProbe(req) => {
            let Some(project) =
                crate::mcp::resolve_project_filter(connection, &req.project).await?
            else {
                return Ok(WriteOutcome::NotFound("project not found"));
            };
            let outcome = match crate::observability::upsert_project_probe_in_tx(
                connection,
                project.id,
                &req.request,
            )
            .await
            {
                Ok(outcome) => outcome,
                Err(error) if database::queries::observability::is_probe_name_conflict(&error) => {
                    crate::observability::UpsertProbeTxOutcome::NameConflict
                },
                Err(error) if database::queries::observability::is_probe_limit_exceeded(&error) => {
                    crate::observability::UpsertProbeTxOutcome::TooManyProbes
                },
                Err(error) => return Err(error),
            };
            Ok(match outcome {
                crate::observability::UpsertProbeTxOutcome::Saved { probe, created } => {
                    WriteOutcome::ProbeUpserted {
                        project_public_id: project.public_id,
                        project_slug: project.slug,
                        probe,
                        created,
                        actor: actor.to_owned(),
                    }
                },
                crate::observability::UpsertProbeTxOutcome::ProbeNotFound => {
                    WriteOutcome::NotFound("probe not found")
                },
                crate::observability::UpsertProbeTxOutcome::NameConflict => {
                    WriteOutcome::Refused("a probe with that name already exists".to_owned())
                },
                crate::observability::UpsertProbeTxOutcome::TooManyProbes => {
                    WriteOutcome::Refused(format!(
                        "project reached maximum of {} observability probes",
                        database::types::observability::PROJECT_PROBES_MAX
                    ))
                },
                crate::observability::UpsertProbeTxOutcome::UnusableFeed(unusable) => {
                    WriteOutcome::Refused(unusable.to_string())
                },
            })
        },
        Prepared::DeleteProjectProbe(req) => {
            let Some(project) =
                crate::mcp::resolve_project_filter(connection, &req.project).await?
            else {
                return Ok(WriteOutcome::NotFound("project not found"));
            };
            let outcome = crate::observability::delete_project_probe_in_tx(
                connection, project.id, &req.probe,
            )
            .await?;
            Ok(match outcome {
                crate::observability::DeleteProbeTxOutcome::Deleted(probe) => {
                    WriteOutcome::ProbeDeleted {
                        project_public_id: project.public_id,
                        project_slug: project.slug,
                        probe,
                        actor: actor.to_owned(),
                    }
                },
                crate::observability::DeleteProbeTxOutcome::NotFound => {
                    WriteOutcome::NotFound("probe not found")
                },
            })
        },
    }
}

pub async fn execute_write(
    pool: &database::Pool,
    cipher: &std::sync::Arc<seal::Cipher>,
    settings: &WriteSettings,
    token: &database::queries::mcp_tokens::AuthenticatedMcpToken,
    request: WriteRequest,
    arguments: &serde_json::Value,
) -> Result<WriteOutcome, crate::admin_logs::Error> {
    let tool = request.tool();
    let actor = format!("mcp:{}", token.name.as_str());
    let audit = |arguments: Option<&serde_json::Value>| {
        serde_json::json!({
            "actor": actor,
            "token_name": token.name.as_str(),
            "token_id": token.public_id.to_string(),
            "tool": tool.name(),
            "arguments": arguments,
            "arguments_omitted": arguments.is_none(),
        })
        .to_string()
    };
    let body = audit(Some(arguments));
    let oversized = body.len() > crate::admin_logs::BODY_BYTES_MAX;
    let body = if oversized { audit(None) } else { body };
    assert!(body.len() <= crate::admin_logs::BODY_BYTES_MAX);
    let body =
        std::sync::Arc::new(cipher.seal(body.as_bytes()).map_err(crate::admin_logs::Error::Seal)?);

    let allowed = token.scope.writes();
    let prepared = if !allowed {
        Err(WriteOutcome::Denied)
    } else if oversized {
        Err(WriteOutcome::Invalid(None))
    } else {
        match request {
            WriteRequest::Invalid(_, detail) => Err(WriteOutcome::Invalid(detail)),
            WriteRequest::Trigger(filter, requested, inputs) => {
                resolve(pool, settings, filter, requested, inputs, token.id)
                    .await
                    .map_err(crate::admin_logs::Error::Database)?
            },
            WriteRequest::Rerun(job) => Ok(Prepared::Rerun(job)),
            WriteRequest::Cancel(run) => Ok(Prepared::Cancel(run)),
            WriteRequest::Acknowledge(id) => Ok(Prepared::Acknowledge(id)),
            WriteRequest::CreateSchedule(req) => Ok(Prepared::CreateSchedule(req)),
            WriteRequest::BookSlot(req) => Ok(Prepared::BookSlot(req)),
            WriteRequest::CancelSlot(req) => Ok(Prepared::CancelSlot(req)),
            WriteRequest::SetScheduleEnabled(req) => Ok(Prepared::SetScheduleEnabled(req)),
            WriteRequest::SetProjectObservability(req) => {
                Ok(Prepared::SetProjectObservability(req))
            },
            WriteRequest::UpsertProjectProbe(req) => Ok(Prepared::UpsertProjectProbe(req)),
            WriteRequest::DeleteProjectProbe(req) => Ok(Prepared::DeleteProjectProbe(req)),
        }
    };

    let limit = settings.runs_per_hour;
    let commit = settings.commit.commit();
    let token_id = token.id;
    let conflict_unit = prepared.as_ref().ok().and_then(Prepared::conflict_capacity_unit);
    let write_body = std::sync::Arc::clone(&body);
    let result = pool
        .write(async move |connection| {
            let log = database::queries::admin_logs::create(
                connection,
                database::queries::admin_logs::NewLog {
                    admin_session_id: None,
                    method: tool.method(),
                    body: Some(&write_body),
                    commit,
                    trace_id: None,
                },
            )
            .await?;
            let mut events = Vec::new();
            let outcome = if !database::queries::mcp_actions::active_writer(connection, token_id)
                .await?
            {
                WriteOutcome::Denied
            } else if prepared.is_ok()
                && tool.consumes_budget()
                && !database::queries::mcp_actions::budget_available(connection, token_id, limit)
                    .await?
            {
                WriteOutcome::Exhausted
            } else {
                match &prepared {
                    Err(error) => error.clone(),
                    Ok(action) => apply(connection, action, &actor, &mut events).await?,
                }
            };
            database::queries::admin_logs::answer(connection, log, outcome.code()).await?;
            match &outcome {
                WriteOutcome::Applied(run) => {
                    database::queries::mcp_actions::record(
                        connection,
                        log,
                        token_id,
                        *run,
                        tool.name(),
                    )
                    .await?;
                },
                WriteOutcome::ScheduleCreated { .. }
                | WriteOutcome::SlotBooked { .. }
                | WriteOutcome::SlotCancelled { .. }
                | WriteOutcome::ScheduleToggled { .. } => {
                    let Some(schedule_tool) = tool.schedule_tool() else {
                        unreachable!("schedule write outcome always has a schedule tool");
                    };
                    database::queries::mcp_actions::record_schedule(
                        connection,
                        log,
                        token_id,
                        schedule_tool,
                    )
                    .await?;
                },
                WriteOutcome::ObservabilitySaved { .. }
                | WriteOutcome::ProbeUpserted { .. }
                | WriteOutcome::ProbeDeleted { .. } => {
                    let Some(obs_tool) = tool.observability_tool() else {
                        unreachable!(
                            "observability write outcome always has an observability tool"
                        );
                    };
                    database::queries::mcp_actions::record_observability(
                        connection, log, token_id, obs_tool,
                    )
                    .await?;
                },
                WriteOutcome::Conflict(_)
                | WriteOutcome::NotFound(_)
                | WriteOutcome::Denied
                | WriteOutcome::Invalid(_)
                | WriteOutcome::Exhausted
                | WriteOutcome::Refused(_) => {},
            }
            Ok((outcome, events))
        })
        .await;

    match result {
        Ok((outcome, events)) => {
            crate::metrics::record_terminal_events(&events);
            Ok(outcome)
        },
        Err(error) if database::queries::schedules::is_slots_conflict(&error) => {
            let outcome = WriteOutcome::Conflict(crate::schedules::conflict_without_details(
                conflict_unit.as_ref(),
            ));
            let code = outcome.code();
            pool.write(async move |connection| {
                let log = database::queries::admin_logs::create(
                    connection,
                    database::queries::admin_logs::NewLog {
                        admin_session_id: None,
                        method: tool.method(),
                        body: Some(&body),
                        commit,
                        trace_id: None,
                    },
                )
                .await?;
                database::queries::admin_logs::answer(connection, log, code).await
            })
            .await
            .map_err(crate::admin_logs::Error::Database)?;
            Ok(outcome)
        },
        Err(error) => Err(crate::admin_logs::Error::Database(error)),
    }
}
