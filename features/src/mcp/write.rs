use seal::Open as _;
use seal::Seal as _;

pub const RUNS_PER_HOUR_DEFAULT: std::num::NonZeroU16 = std::num::NonZeroU16::new(10).unwrap();
const SCHEDULE_AUDIT_PAGES_MAX: usize = 16;

const _: () = assert!(SCHEDULE_AUDIT_PAGES_MAX > 0);

#[derive(Clone)]
pub struct WriteSettings {
    pub runs_per_hour: std::num::NonZeroU16,
    pub trigger: Option<TriggerSettings>,
}

#[derive(Clone)]
pub struct TriggerSettings {
    pub github: std::sync::Arc<dyn RefResolver>,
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
        }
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
        };
        database::queries::admin_logs::Method::new(database::queries::admin_logs::SERVICE, name)
            .unwrap_or_else(|_| unreachable!("static MCP admin log method"))
    }
}

fn schedule_write_methods() -> [database::queries::admin_logs::Method; 3] {
    [
        WriteTool::CreateSchedule.method(),
        WriteTool::BookSlot.method(),
        WriteTool::CancelSlot.method(),
    ]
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
    pub starts_at: time::OffsetDateTime,
    pub ends_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy)]
pub struct CancelSlotWrite {
    pub slot_public_id: database::types::Uuidv7,
}

pub enum WriteRequest {
    Trigger(crate::mcp::ProjectFilter, RequestedRef),
    Rerun(crate::mcp::JobLookup),
    Cancel(crate::mcp::RunLookup),
    Acknowledge(database::types::Uuidv7),
    CreateSchedule(Box<CreateScheduleWrite>),
    BookSlot(Box<BookSlotWrite>),
    CancelSlot(CancelSlotWrite),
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
    Conflict(crate::schedules::SlotConflict),
    NotFound(&'static str),
    Denied,
    Invalid,
    InvalidDetail(String),
    Exhausted,
    Refused(String),
}

impl WriteOutcome {
    fn code(&self) -> database::queries::admin_logs::Code {
        match self {
            Self::Applied(_)
            | Self::ScheduleCreated { .. }
            | Self::SlotBooked { .. }
            | Self::SlotCancelled { .. } => database::queries::admin_logs::Code::Ok,
            Self::Conflict(_) => database::queries::admin_logs::Code::AlreadyExists,
            Self::NotFound(_) => database::queries::admin_logs::Code::NotFound,
            Self::Denied => database::queries::admin_logs::Code::PermissionDenied,
            Self::Invalid | Self::InvalidDetail(_) => {
                database::queries::admin_logs::Code::InvalidArgument
            },
            Self::Exhausted => database::queries::admin_logs::Code::ResourceExhausted,
            Self::Refused(_) => database::queries::admin_logs::Code::FailedPrecondition,
        }
    }
}

#[derive(serde::Deserialize)]
struct AuditTokenRecord {
    token_id: Option<String>,
}

async fn budget_available(
    connection: &mut database::ReadConnection<'_>,
    cipher: &seal::Cipher,
    token_id: database::types::McpTokenId,
    token_public_id: database::types::Uuidv7,
    limit: std::num::NonZeroU16,
    exclude_log: Option<database::types::AdminLogId>,
) -> Result<bool, database::Error> {
    let limit_i64 = i64::from(limit.get());
    let mut used =
        database::queries::mcp_actions::run_action_budget_used(connection, token_id).await?;
    if used >= limit_i64 {
        return Ok(false);
    }
    let methods = schedule_write_methods();
    let expected_token = token_public_id.to_string();
    let mut after_id: Option<database::types::AdminLogId> = None;
    for _ in 0..SCHEDULE_AUDIT_PAGES_MAX {
        let page = database::queries::mcp_actions::list_recent_schedule_audit_bodies(
            connection,
            &methods,
            after_id,
            exclude_log,
        )
        .await?;
        let next_after = page.more_after().map(|row| row.id);
        for row in page.into_rows() {
            let Some(sealed) = row.body else {
                continue;
            };
            let Ok(plaintext) = cipher.open::<seal::AdminLog, Vec<u8>, _>(&*sealed) else {
                tracing::warn!(admin_log_id = *row.id, "failed to open MCP schedule audit log");
                continue;
            };
            let Ok(record) = serde_json::from_slice::<AuditTokenRecord>(&plaintext) else {
                tracing::warn!(admin_log_id = *row.id, "failed to parse MCP schedule audit log");
                continue;
            };
            if record.token_id.as_deref() == Some(expected_token.as_str()) {
                used += 1;
                if used >= limit_i64 {
                    return Ok(false);
                }
            }
        }
        let Some(cursor) = next_after else {
            return Ok(true);
        };
        after_id = Some(cursor);
    }
    tracing::warn!(
        token_public_id = %*token_public_id,
        "MCP schedule audit budget scan reached page limit; failing closed"
    );
    Ok(false)
}

enum Prepared {
    Trigger(Box<Resolved>),
    Rerun(crate::mcp::JobLookup),
    Cancel(crate::mcp::RunLookup),
    Acknowledge(database::types::Uuidv7),
}

struct Resolved {
    requested: RequestedRef,
    trusted_senders: crate::github::TrustedSenders,
    project: database::queries::ci_projects::Project,
    sha: database::types::Commit,
}

async fn resolve(
    pool: &database::Pool,
    cipher: &std::sync::Arc<seal::Cipher>,
    settings: &WriteSettings,
    filter: crate::mcp::ProjectFilter,
    requested: RequestedRef,
    token_id: database::types::McpTokenId,
    token_public_id: database::types::Uuidv7,
) -> Result<Result<Prepared, WriteOutcome>, database::Error> {
    let limit = settings.runs_per_hour;
    let cipher = std::sync::Arc::clone(cipher);
    let project = pool
        .read(async move |connection| {
            if !budget_available(connection, &cipher, token_id, token_public_id, limit, None)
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
    Ok(Ok(Prepared::Trigger(Box::new(Resolved {
        project,
        sha,
        requested,
        trusted_senders: config.trusted_senders.clone(),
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
        database::queries::ci_runs::RunTrigger::Manual { base_sha: None },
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
            if !database::queries::mcp_actions::rerun_enabled(connection, job).await? {
                return Ok(WriteOutcome::Refused(
                    "job not found or project or target disabled".to_owned(),
                ));
            }
            let (outcome, _) = crate::ci_runs::rerun_job_in_tx(connection, job).await?;
            Ok(match outcome {
                database::queries::ci_runs::RerunJobOutcome::Requeued { run, .. } => {
                    WriteOutcome::Applied(run.id)
                },
                database::queries::ci_runs::RerunJobOutcome::NotFound => {
                    WriteOutcome::Refused("job not found".to_owned())
                },
                database::queries::ci_runs::RerunJobOutcome::NotRerunnable => {
                    WriteOutcome::Refused("job is not rerunnable".to_owned())
                },
                database::queries::ci_runs::RerunJobOutcome::BlockedByDependency => {
                    WriteOutcome::Refused("job blocked by dependency".to_owned())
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
    }
}

enum ScheduleWriteAction {
    CreateSchedule(Box<CreateScheduleWrite>),
    BookSlot(Box<BookSlotWrite>),
    CancelSlot(CancelSlotWrite),
}

enum ScheduleGate {
    Proceed {
        log_id: database::types::AdminLogId,
        project_public_id: Option<database::types::Uuidv7>,
    },
    ShortCircuit(WriteOutcome),
}

async fn execute_schedule_write(
    pool: &database::Pool,
    cipher: &std::sync::Arc<seal::Cipher>,
    settings: &WriteSettings,
    token: &database::queries::mcp_tokens::AuthenticatedMcpToken,
    tool: WriteTool,
    body: seal::Ciphertext<database::queries::admin_logs::BodyClass>,
    actor: String,
    action: ScheduleWriteAction,
) -> Result<WriteOutcome, crate::admin_logs::Error> {
    let limit = settings.runs_per_hour;
    let token_id = token.id;
    let token_public_id = token.public_id;
    let cipher = std::sync::Arc::clone(cipher);
    let project_filter = match &action {
        ScheduleWriteAction::CreateSchedule(req) => Some(req.project.clone()),
        ScheduleWriteAction::BookSlot(req) => Some(req.project.clone()),
        ScheduleWriteAction::CancelSlot(_) => None,
    };
    let gate = pool
        .write(async move |connection| {
            let log = database::queries::admin_logs::create(
                connection,
                database::queries::admin_logs::NewLog {
                    admin_session_id: None,
                    method: tool.method(),
                    body: Some(&body),
                    commit: crate::admin_logs::COMMIT,
                    trace_id: None,
                },
            )
            .await?;
            if !database::queries::mcp_actions::active_writer(connection, token_id).await? {
                database::queries::admin_logs::answer(
                    connection,
                    log,
                    database::queries::admin_logs::Code::PermissionDenied,
                )
                .await?;
                return Ok(ScheduleGate::ShortCircuit(WriteOutcome::Denied));
            }
            if !budget_available(connection, &cipher, token_id, token_public_id, limit, Some(log))
                .await?
            {
                database::queries::admin_logs::answer(
                    connection,
                    log,
                    database::queries::admin_logs::Code::ResourceExhausted,
                )
                .await?;
                return Ok(ScheduleGate::ShortCircuit(WriteOutcome::Exhausted));
            }
            let project_public_id = match &project_filter {
                None => None,
                Some(filter) => {
                    let Some(found) =
                        crate::mcp::resolve_project_filter(connection, filter).await?
                    else {
                        database::queries::admin_logs::answer(
                            connection,
                            log,
                            database::queries::admin_logs::Code::NotFound,
                        )
                        .await?;
                        return Ok(ScheduleGate::ShortCircuit(WriteOutcome::NotFound(
                            "project not found",
                        )));
                    };
                    Some(found.public_id)
                },
            };
            Ok(ScheduleGate::Proceed { log_id: log, project_public_id })
        })
        .await
        .map_err(crate::admin_logs::Error::Database)?;

    let (log_id, project_public_id) = match gate {
        ScheduleGate::ShortCircuit(outcome) => return Ok(outcome),
        ScheduleGate::Proceed { log_id, project_public_id } => (log_id, project_public_id),
    };

    let result: Result<WriteOutcome, database::Error> = match action {
        ScheduleWriteAction::CreateSchedule(req) => {
            let project_public_id = project_public_id
                .unwrap_or_else(|| unreachable!("create_schedule resolves project_public_id"));
            crate::schedules::create_schedule(
                pool,
                crate::schedules::CreateScheduleRequest {
                    project_public_id,
                    kind: req.kind,
                    capacity_unit: req.capacity_unit,
                    days_of_week: req.days_of_week,
                    start_minute_of_day: req.start_minute_of_day,
                    time_zone: req.time_zone,
                    duration_seconds: req.duration_seconds,
                    enabled: req.enabled,
                },
            )
            .await
            .map(|outcome| match outcome {
                crate::schedules::CreateScheduleOutcome::Created {
                    schedule,
                    materialized_slots,
                } => WriteOutcome::ScheduleCreated {
                    schedule: Box::new(schedule),
                    materialized_slots,
                    actor,
                },
                crate::schedules::CreateScheduleOutcome::ProjectNotFound => {
                    WriteOutcome::NotFound("project not found")
                },
                crate::schedules::CreateScheduleOutcome::ProjectDisabled => {
                    WriteOutcome::Refused("project disabled".to_owned())
                },
                crate::schedules::CreateScheduleOutcome::InvalidTimeZone => {
                    WriteOutcome::InvalidDetail("time_zone: unknown IANA time zone".to_owned())
                },
                crate::schedules::CreateScheduleOutcome::Conflict(conflict) => {
                    WriteOutcome::Conflict(conflict)
                },
            })
        },
        ScheduleWriteAction::BookSlot(req) => {
            let project_public_id = project_public_id
                .unwrap_or_else(|| unreachable!("book_slot resolves project_public_id"));
            crate::schedules::book_slot(
                pool,
                crate::schedules::BookSlotRequest {
                    project_public_id,
                    kind: req.kind,
                    capacity_unit: req.capacity_unit,
                    starts_at: req.starts_at,
                    ends_at: req.ends_at,
                },
            )
            .await
            .map(|outcome| match outcome {
                crate::schedules::BookSlotOutcome::Booked(slot) => {
                    WriteOutcome::SlotBooked { slot, actor }
                },
                crate::schedules::BookSlotOutcome::ProjectNotFound => {
                    WriteOutcome::NotFound("project not found")
                },
                crate::schedules::BookSlotOutcome::ProjectDisabled => {
                    WriteOutcome::Refused("project disabled".to_owned())
                },
                crate::schedules::BookSlotOutcome::InvalidWindow(error) => {
                    WriteOutcome::InvalidDetail(error.to_string())
                },
                crate::schedules::BookSlotOutcome::WindowInPast => {
                    WriteOutcome::InvalidDetail("ends_at: slot window is in the past".to_owned())
                },
                crate::schedules::BookSlotOutcome::Conflict(conflict) => {
                    WriteOutcome::Conflict(conflict)
                },
            })
        },
        ScheduleWriteAction::CancelSlot(req) => {
            crate::schedules::cancel_slot(pool, req.slot_public_id).await.map(|outcome| {
                match outcome {
                    crate::schedules::CancelSlotOutcome::Cancelled(slot) => {
                        WriteOutcome::SlotCancelled { slot, actor }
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
                }
            })
        },
    };

    match result {
        Ok(outcome) => {
            let code = outcome.code();
            pool.write(async move |connection| {
                database::queries::admin_logs::answer(connection, log_id, code).await
            })
            .await
            .map_err(crate::admin_logs::Error::Database)?;
            Ok(outcome)
        },
        Err(error) => {
            if let Err(answer_error) = pool
                .write(async move |connection| {
                    database::queries::admin_logs::answer(
                        connection,
                        log_id,
                        database::queries::admin_logs::Code::Internal,
                    )
                    .await
                })
                .await
            {
                tracing::error!(
                    %answer_error,
                    admin_log_id = *log_id,
                    "failed to answer MCP schedule audit log after database error"
                );
            }
            Err(crate::admin_logs::Error::Database(error))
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
    let body = cipher.seal(body.as_bytes()).map_err(crate::admin_logs::Error::Seal)?;

    let allowed = token.scope.allows(database::types::mcp::McpTokenScope::Write);
    let prepared = if !allowed {
        Err(WriteOutcome::Denied)
    } else if oversized {
        Err(WriteOutcome::Invalid)
    } else {
        match request {
            WriteRequest::CreateSchedule(req) => {
                return execute_schedule_write(
                    pool,
                    cipher,
                    settings,
                    token,
                    tool,
                    body,
                    actor,
                    ScheduleWriteAction::CreateSchedule(req),
                )
                .await;
            },
            WriteRequest::BookSlot(req) => {
                return execute_schedule_write(
                    pool,
                    cipher,
                    settings,
                    token,
                    tool,
                    body,
                    actor,
                    ScheduleWriteAction::BookSlot(req),
                )
                .await;
            },
            WriteRequest::CancelSlot(req) => {
                return execute_schedule_write(
                    pool,
                    cipher,
                    settings,
                    token,
                    tool,
                    body,
                    actor,
                    ScheduleWriteAction::CancelSlot(req),
                )
                .await;
            },
            WriteRequest::Invalid(_, Some(detail)) => Err(WriteOutcome::InvalidDetail(detail)),
            WriteRequest::Invalid(_, None) => Err(WriteOutcome::Invalid),
            WriteRequest::Trigger(filter, requested) => {
                resolve(pool, cipher, settings, filter, requested, token.id, token.public_id)
                    .await
                    .map_err(crate::admin_logs::Error::Database)?
            },
            WriteRequest::Rerun(job) => Ok(Prepared::Rerun(job)),
            WriteRequest::Cancel(run) => Ok(Prepared::Cancel(run)),
            WriteRequest::Acknowledge(id) => Ok(Prepared::Acknowledge(id)),
        }
    };

    let limit = settings.runs_per_hour;
    let token_id = token.id;
    let token_public_id = token.public_id;
    let cipher = std::sync::Arc::clone(cipher);
    let (outcome, events) = pool
        .write(async move |connection| {
            let log = database::queries::admin_logs::create(
                connection,
                database::queries::admin_logs::NewLog {
                    admin_session_id: None,
                    method: tool.method(),
                    body: Some(&body),
                    commit: crate::admin_logs::COMMIT,
                    trace_id: None,
                },
            )
            .await?;
            let mut events = Vec::new();
            let outcome = if !database::queries::mcp_actions::active_writer(connection, token_id)
                .await?
            {
                WriteOutcome::Denied
            } else if matches!(prepared, Ok(Prepared::Trigger(_) | Prepared::Rerun(_)))
                && !budget_available(connection, &cipher, token_id, token_public_id, limit, None)
                    .await?
            {
                WriteOutcome::Exhausted
            } else {
                match &prepared {
                    Err(error) => error.clone(),
                    Ok(action) => apply(connection, action, &mut events).await?,
                }
            };
            database::queries::admin_logs::answer(connection, log, outcome.code()).await?;
            if let WriteOutcome::Applied(run) = outcome {
                database::queries::mcp_actions::record(connection, log, token_id, run, tool.name())
                    .await?;
            }
            Ok((outcome, events))
        })
        .await
        .map_err(crate::admin_logs::Error::Database)?;
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}
