use seal::Seal as _;

pub const RUNS_PER_HOUR_DEFAULT: std::num::NonZeroU16 = std::num::NonZeroU16::new(10).unwrap();

#[derive(Clone)]
pub struct WriteSettings {
    pub runs_per_hour: std::num::NonZeroU16,
    pub github: Option<std::sync::Arc<dyn RefResolver>>,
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
}

impl WriteTool {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::TriggerRun => "trigger_run",
            Self::RerunJob => "rerun_job",
            Self::CancelRun => "cancel_run",
            Self::AcknowledgeCrash => "acknowledge_crash",
        }
    }

    fn method(self) -> database::queries::admin_logs::Method {
        let name = match self {
            Self::TriggerRun => "McpTriggerRun",
            Self::RerunJob => "McpRerunJob",
            Self::CancelRun => "McpCancelRun",
            Self::AcknowledgeCrash => "McpAcknowledgeCrash",
        };
        database::queries::admin_logs::Method::new(database::queries::admin_logs::SERVICE, name)
            .unwrap_or_else(|_| unreachable!("static MCP admin log method"))
    }
}

pub enum WriteRequest {
    Trigger(crate::mcp::ProjectFilter, RequestedRef),
    Rerun(crate::mcp::JobLookup),
    Cancel(crate::mcp::RunLookup),
    Acknowledge(database::types::Uuidv7),
    Invalid(WriteTool),
}

impl WriteRequest {
    fn tool(&self) -> WriteTool {
        match self {
            Self::Trigger(..) => WriteTool::TriggerRun,
            Self::Rerun(_) => WriteTool::RerunJob,
            Self::Cancel(_) => WriteTool::CancelRun,
            Self::Acknowledge(_) => WriteTool::AcknowledgeCrash,
            Self::Invalid(tool) => *tool,
        }
    }
}

#[derive(Clone, Copy)]
#[must_use]
pub enum WriteOutcome {
    Applied(database::types::RunId),
    Denied,
    Invalid,
    Exhausted,
    Refused(&'static str),
}

impl WriteOutcome {
    fn code(&self) -> database::queries::admin_logs::Code {
        match self {
            Self::Applied(_) => database::queries::admin_logs::Code::Ok,
            Self::Denied => database::queries::admin_logs::Code::PermissionDenied,
            Self::Invalid => database::queries::admin_logs::Code::InvalidArgument,
            Self::Exhausted => database::queries::admin_logs::Code::ResourceExhausted,
            Self::Refused(_) => database::queries::admin_logs::Code::FailedPrecondition,
        }
    }
}

struct Resolved {
    project: database::queries::ci_projects::Project,
    sha: database::types::Commit,
}

async fn resolve(
    pool: &database::Pool,
    settings: &WriteSettings,
    filter: &crate::mcp::ProjectFilter,
    requested: &RequestedRef,
    token: database::types::McpTokenId,
) -> Result<Result<Resolved, WriteOutcome>, database::Error> {
    let filter = filter.clone();
    let limit = settings.runs_per_hour;
    let project = pool
        .read(async move |connection| {
            if !database::queries::mcp_actions::budget_available(connection, token, limit).await? {
                return Ok(Err(WriteOutcome::Exhausted));
            }
            let Some(row) = crate::mcp::resolve_project_filter(connection, &filter).await? else {
                return Ok(Err(WriteOutcome::Refused("project not found")));
            };
            if !row.enabled {
                return Ok(Err(WriteOutcome::Refused("project disabled")));
            }
            Ok(Ok(database::queries::ci_projects::get_project(connection, row.id).await?))
        })
        .await?;
    let project = match project {
        Ok(project) => project,
        Err(error) => return Ok(Err(error)),
    };
    let Some(github) = &settings.github else {
        return Ok(Err(WriteOutcome::Refused("GitHub App is not configured")));
    };
    let Some(sha) = github.resolve(&project, requested).await else {
        return Ok(Err(WriteOutcome::Refused("cannot verify this ref in the GitHub repository")));
    };
    Ok(Ok(Resolved { project, sha }))
}

async fn trigger(
    connection: &mut database::WriteConnection<'_>,
    resolved: &Resolved,
    requested: &RequestedRef,
    settings: &WriteSettings,
) -> Result<WriteOutcome, database::Error> {
    let project = &resolved.project;
    let current =
        database::queries::ci_projects::find_project_by_id(connection, project.id).await?;
    if current.as_ref() != Some(project) || !project.enabled {
        return Ok(WriteOutcome::Refused("project changed during GitHub verification"));
    }
    let Some(repo) = project.github_repo_id else {
        return Ok(WriteOutcome::Refused("missing GitHub repository identity"));
    };
    let branch = match requested {
        RequestedRef::Branch(name) => Some(name),
        RequestedRef::Sha(sha) if *sha == resolved.sha => None,
        RequestedRef::Sha(_) => return Ok(WriteOutcome::Refused("GitHub SHA mismatch")),
    };
    let push = database::queries::mcp_actions::trusted_push(connection, repo, resolved.sha, branch)
        .await?;
    let trusted = crate::github::effective_trusted(project, &settings.trusted_senders);
    let Some(push) = push.filter(|push| {
        trusted.iter().any(|login| login.eq_ignore_ascii_case(push.sender.as_str()))
    }) else {
        return Ok(WriteOutcome::Refused("no trusted push for this ref in the project repository"));
    };
    let ref_name = match requested {
        RequestedRef::Branch(_) => push.ref_name,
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
        _ => WriteOutcome::Refused("project cannot start this run"),
    })
}

async fn apply(
    connection: &mut database::WriteConnection<'_>,
    request: &WriteRequest,
    resolved: Option<&Resolved>,
    settings: &WriteSettings,
    events: &mut Vec<crate::metrics::TerminalJobEvent>,
) -> Result<WriteOutcome, database::Error> {
    match request {
        WriteRequest::Invalid(_) => Ok(WriteOutcome::Invalid),
        WriteRequest::Trigger(_, requested) => {
            let Some(resolved) = resolved else {
                return Ok(WriteOutcome::Refused("GitHub ref was not verified"));
            };
            trigger(connection, resolved, requested, settings).await
        },
        WriteRequest::Rerun(lookup) => {
            let job = match lookup {
                crate::mcp::JobLookup::Id(id) => *id,
                crate::mcp::JobLookup::PublicId(id) => {
                    let Some(job) =
                        database::queries::mcp_read::get_job_identity_by_public_id(connection, *id)
                            .await?
                    else {
                        return Ok(WriteOutcome::Refused("job not found"));
                    };
                    job.id
                },
            };
            let (outcome, _) = crate::ci_runs::rerun_job_in_tx(connection, job).await?;
            Ok(match outcome {
                database::queries::ci_runs::RerunJobOutcome::Requeued { run, .. } => {
                    WriteOutcome::Applied(run.id)
                },
                database::queries::ci_runs::RerunJobOutcome::NotFound => {
                    WriteOutcome::Refused("job not found")
                },
                database::queries::ci_runs::RerunJobOutcome::NotRerunnable => {
                    WriteOutcome::Refused("job is not rerunnable")
                },
                database::queries::ci_runs::RerunJobOutcome::BlockedByDependency => {
                    WriteOutcome::Refused("job blocked by dependency")
                },
                database::queries::ci_runs::RerunJobOutcome::MaxAttemptsReached => {
                    WriteOutcome::Refused("job reached maximum attempts")
                },
            })
        },
        WriteRequest::Cancel(lookup) => {
            let id = match lookup {
                crate::mcp::RunLookup::Id(id) => *id,
                crate::mcp::RunLookup::PublicId(id) => {
                    let Some(run) =
                        database::queries::runs::get_run_by_public_id(connection, *id).await?
                    else {
                        return Ok(WriteOutcome::Refused("run not found"));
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
                    WriteOutcome::Refused("run already terminal")
                },
                database::queries::ci_runs::CancelRunOutcome::NotFound => {
                    WriteOutcome::Refused("run not found")
                },
            })
        },
        WriteRequest::Acknowledge(id) => {
            let Some((_, job, _)) =
                database::queries::fuzz::get_artifact_project_and_job(connection, *id).await?
            else {
                return Ok(WriteOutcome::Refused("crash not found"));
            };
            drop(database::queries::runs::acknowledge_crash(connection, *id).await?);
            Ok(WriteOutcome::Applied(job.run_id))
        },
    }
}

pub async fn execute_write(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    settings: &WriteSettings,
    token: &database::queries::mcp_tokens::AuthenticatedMcpToken,
    request: WriteRequest,
    arguments: &serde_json::Value,
) -> Result<WriteOutcome, crate::admin_logs::Error> {
    let tool = request.tool();
    let body = serde_json::json!({
        "token_name": token.name.as_str(),
        "token_id": token.public_id.to_string(),
        "tool": tool.name(),
        "arguments": arguments,
    })
    .to_string();
    if body.len() > crate::admin_logs::BODY_BYTES_MAX {
        return Ok(if token.scope.allows(database::types::mcp::McpTokenScope::Write) {
            WriteOutcome::Invalid
        } else {
            WriteOutcome::Denied
        });
    }
    let body = cipher.seal(body.as_bytes()).map_err(crate::admin_logs::Error::Seal)?;
    let prepared = if !token.scope.allows(database::types::mcp::McpTokenScope::Write) {
        Err(WriteOutcome::Denied)
    } else if let WriteRequest::Trigger(filter, requested) = &request {
        resolve(pool, settings, filter, requested, token.id)
            .await
            .map_err(crate::admin_logs::Error::Database)?
            .map(Some)
    } else {
        Ok(None)
    };

    let settings = settings.clone();
    let token_id = token.id;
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
            let outcome =
                if !database::queries::mcp_actions::active_writer(connection, token_id).await? {
                    WriteOutcome::Denied
                } else if matches!(request, WriteRequest::Trigger(..) | WriteRequest::Rerun(_))
                    && !database::queries::mcp_actions::budget_available(
                        connection,
                        token_id,
                        settings.runs_per_hour,
                    )
                    .await?
                {
                    WriteOutcome::Exhausted
                } else {
                    match &prepared {
                        Err(error) => *error,
                        Ok(resolved) => {
                            apply(connection, &request, resolved.as_ref(), &settings, &mut events)
                                .await?
                        },
                    }
                };
            if let WriteOutcome::Applied(run) = outcome {
                database::queries::mcp_actions::record(connection, log, token_id, run, tool.name())
                    .await?;
            }
            database::queries::admin_logs::answer(connection, log, outcome.code()).await?;
            Ok((outcome, events))
        })
        .await
        .map_err(crate::admin_logs::Error::Database)?;
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}
