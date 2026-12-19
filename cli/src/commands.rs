const DEFAULT_EVAL_JOB_NAME: &str = "eval";
const DEFAULT_ACTOR: &str = "garimpo-cli";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Success,
    RunFailed,
    Interrupted,
}

#[derive(Debug)]
pub enum CliError {
    Config(crate::config::ConfigError),
    Client(crate::client::ClientError),
    Rpc { rpc: &'static str, status: tonic::Status },
    ProjectNotFound(String),
    ReadJobsFile(std::path::PathBuf, std::io::Error),
    ParseJobsFile(std::path::PathBuf, String),
    StreamEndedBeforeTerminal(i64),
    Io(std::io::Error),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(error) => std::fmt::Display::fmt(error, f),
            Self::Client(error) => std::fmt::Display::fmt(error, f),
            Self::Rpc { rpc, status } => {
                write!(f, "{rpc} failed ({}): {}", status.code(), status.message())
            },
            Self::ProjectNotFound(slug) => {
                write!(f, "project {slug:?} not found on server")
            },
            Self::ReadJobsFile(path, error) => {
                write!(f, "failed to read jobs file {}: {error}", path.display())
            },
            Self::ParseJobsFile(path, error) => {
                write!(f, "invalid jobs file {}: {error}", path.display())
            },
            Self::StreamEndedBeforeTerminal(run_id) => {
                write!(f, "watch stream for run #{run_id} ended before reaching a terminal state")
            },
            Self::Io(error) => write!(f, "I/O error: {error}"),
        }
    }
}

impl std::error::Error for CliError {}

impl From<crate::config::ConfigError> for CliError {
    fn from(error: crate::config::ConfigError) -> Self {
        Self::Config(error)
    }
}

impl From<crate::client::ClientError> for CliError {
    fn from(error: crate::client::ClientError) -> Self {
        Self::Client(error)
    }
}

impl From<std::io::Error> for CliError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct JobInputJson {
    name: String,
    kind: String,
    #[serde(default)]
    depends_on: Vec<String>,
    required_arch: String,
    #[serde(default)]
    required_labels: Vec<String>,
    #[serde(default = "default_spec_json")]
    spec_json: String,
    max_attempts: Option<u32>,
}

fn default_spec_json() -> String {
    "{}".to_owned()
}

pub async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        match terminate.as_mut() {
            Some(sigterm) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {},
                    _ = sigterm.recv() => {},
                }
            },
            None => {
                drop(tokio::signal::ctrl_c().await);
            },
        }
    }
    #[cfg(not(unix))]
    {
        drop(tokio::signal::ctrl_c().await);
    }
}

pub async fn execute_with_shutdown<F>(
    global: &crate::args::GlobalOptions,
    command: &crate::args::RunCommand,
    env: &crate::config::EnvVars,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    shutdown: F,
) -> Result<RunOutcome, CliError>
where
    F: std::future::Future<Output = ()>,
{
    let connection = crate::config::resolve_connection(global, env)?;
    let mut client = crate::client::connect(&connection).await?;
    let json = global.json;

    match command {
        crate::args::RunCommand::List(args) => execute_list(&mut client, args, json, stdout).await,
        crate::args::RunCommand::View(args) => execute_view(&mut client, args, json, stdout).await,
        crate::args::RunCommand::Watch(args) => {
            execute_watch(&mut client, args, json, stdout, shutdown).await
        },
        crate::args::RunCommand::Logs(args) => {
            execute_logs(&mut client, args, json, stdout, stderr, shutdown).await
        },
        crate::args::RunCommand::Trigger(args) => {
            execute_trigger(&mut client, args, env, json, stdout).await
        },
        crate::args::RunCommand::Cancel(args) => {
            execute_cancel(&mut client, args, json, stdout).await
        },
        crate::args::RunCommand::Rerun(args) => {
            execute_rerun(&mut client, args, json, stdout).await
        },
        crate::args::RunCommand::RerunJob(args) => {
            execute_rerun_job(&mut client, args, json, stdout).await
        },
    }
}

async fn resolve_project_by_slug(
    client: &mut crate::client::ControlClient,
    slug: &str,
) -> Result<crate::proto::Project, CliError> {
    let response = client
        .list_projects(crate::proto::ListProjectsRequest { limit: None })
        .await
        .map_err(|status| CliError::Rpc { rpc: "ListProjects", status })?
        .into_inner();
    response
        .projects
        .into_iter()
        .find(|project| project.slug == slug)
        .ok_or_else(|| CliError::ProjectNotFound(slug.to_owned()))
}

async fn execute_list(
    client: &mut crate::client::ControlClient,
    args: &crate::args::ListRunsArgs,
    json: bool,
    stdout: &mut dyn std::io::Write,
) -> Result<RunOutcome, CliError> {
    let project_id = match args.project.as_ref() {
        Some(crate::args::ProjectSelector::Id(id)) => Some(*id),
        Some(crate::args::ProjectSelector::Slug(slug)) => {
            Some(resolve_project_by_slug(client, slug).await?.id)
        },
        None => None,
    };
    let request = crate::proto::ListRunsRequest {
        project_id,
        limit: args.limit,
        before_id: args.before_id,
        state: args.state.map(|state| i32::from(state.to_proto())),
        ref_name: args.ref_name.clone(),
        trigger_event: args.trigger_event.map(|event| i32::from(event.to_proto())),
        actor: args.actor.clone(),
        head_sha: args.head_sha.clone(),
    };
    let response = client
        .list_runs(request)
        .await
        .map_err(|status| CliError::Rpc { rpc: "ListRuns", status })?
        .into_inner();
    crate::output::write_run_list(stdout, &response, json)?;
    Ok(RunOutcome::Success)
}

async fn execute_view(
    client: &mut crate::client::ControlClient,
    args: &crate::args::ViewRunArgs,
    json: bool,
    stdout: &mut dyn std::io::Write,
) -> Result<RunOutcome, CliError> {
    let response = client
        .get_run(crate::proto::GetRunRequest { run_id: args.run_id })
        .await
        .map_err(|status| CliError::Rpc { rpc: "GetRun", status })?
        .into_inner();
    crate::output::write_run_view(stdout, &response, json)?;
    Ok(RunOutcome::Success)
}

async fn execute_watch<F>(
    client: &mut crate::client::ControlClient,
    args: &crate::args::WatchRunArgs,
    json: bool,
    stdout: &mut dyn std::io::Write,
    shutdown: F,
) -> Result<RunOutcome, CliError>
where
    F: std::future::Future<Output = ()>,
{
    let mut stream = client
        .watch_run(crate::proto::WatchRunRequest { run_id: args.run_id })
        .await
        .map_err(|status| CliError::Rpc { rpc: "WatchRun", status })?
        .into_inner();

    let mut shutdown = std::pin::pin!(shutdown);
    let mut last_state = None;

    loop {
        let next = tokio::select! {
            biased;
            () = &mut shutdown => return Ok(RunOutcome::Interrupted),
            message = stream.message() => message,
        };
        match next {
            Ok(Some(event)) => {
                if let Some(run) = event.run.as_ref() {
                    last_state = crate::proto::RunState::try_from(run.state).ok();
                }
                crate::output::write_watch_event(stdout, &event, json)?;
                if matches!(
                    last_state,
                    Some(
                        crate::proto::RunState::Succeeded
                            | crate::proto::RunState::Failed
                            | crate::proto::RunState::Cancelled
                    )
                ) {
                    break;
                }
            },
            Ok(None) => break,
            Err(status) => return Err(CliError::Rpc { rpc: "WatchRun", status }),
        }
    }

    match last_state {
        Some(crate::proto::RunState::Succeeded) => Ok(RunOutcome::Success),
        Some(crate::proto::RunState::Failed | crate::proto::RunState::Cancelled) => {
            Ok(RunOutcome::RunFailed)
        },
        _ => Err(CliError::StreamEndedBeforeTerminal(args.run_id)),
    }
}

async fn execute_logs<F>(
    client: &mut crate::client::ControlClient,
    args: &crate::args::LogsArgs,
    json: bool,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    shutdown: F,
) -> Result<RunOutcome, CliError>
where
    F: std::future::Future<Output = ()>,
{
    let mut stream = client
        .stream_job_logs(crate::proto::StreamJobLogsRequest {
            job_id: args.job_id,
            after_seq: args.after_seq,
            follow: args.follow,
        })
        .await
        .map_err(|status| CliError::Rpc { rpc: "StreamJobLogs", status })?
        .into_inner();

    let mut shutdown = std::pin::pin!(shutdown);

    loop {
        let next = tokio::select! {
            biased;
            () = &mut shutdown => return Ok(RunOutcome::Interrupted),
            message = stream.message() => message,
        };
        match next {
            Ok(Some(event)) => {
                if let Some(chunk) = event.chunk.as_ref() {
                    crate::output::write_log_chunk(stdout, stderr, chunk, json)?;
                }
            },
            Ok(None) => break,
            Err(status) => return Err(CliError::Rpc { rpc: "StreamJobLogs", status }),
        }
    }

    Ok(RunOutcome::Success)
}

async fn execute_trigger(
    client: &mut crate::client::ControlClient,
    args: &crate::args::TriggerRunArgs,
    env: &crate::config::EnvVars,
    json: bool,
    stdout: &mut dyn std::io::Write,
) -> Result<RunOutcome, CliError> {
    let (project_id, default_labels) = match &args.project {
        crate::args::ProjectSelector::Id(id) => (*id, Vec::new()),
        crate::args::ProjectSelector::Slug(slug) => {
            let project = resolve_project_by_slug(client, slug).await?;
            (project.id, project.default_labels)
        },
    };

    let trigger = match args.event {
        crate::args::TriggerKind::Manual => {
            crate::proto::trigger_run_request::Trigger::Manual(crate::proto::ManualTriggerInput {
                base_sha: args.base_sha.clone(),
            })
        },
        crate::args::TriggerKind::Push => {
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: args.base_sha.clone(),
            })
        },
        crate::args::TriggerKind::PullRequest => {
            crate::proto::trigger_run_request::Trigger::PullRequest(
                crate::proto::PullRequestTriggerInput {
                    pr_number: args.pr_number.unwrap_or(0),
                    base_sha: args.base_sha.clone().unwrap_or_default(),
                },
            )
        },
        crate::args::TriggerKind::Schedule => crate::proto::trigger_run_request::Trigger::Schedule(
            crate::proto::ScheduleTriggerInput { base_sha: args.base_sha.clone() },
        ),
    };

    let jobs = match args.jobs_file.as_deref() {
        Some(path) => parse_jobs_file(path)?,
        None => vec![crate::proto::NewJobInput {
            name: DEFAULT_EVAL_JOB_NAME.to_owned(),
            kind: Some(crate::proto::JobKindInput {
                kind: Some(crate::proto::job_kind_input::Kind::NixEval(())),
            }),
            depends_on: Vec::new(),
            required_arch: Some(crate::proto::WorkerArchInput {
                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
            }),
            required_labels: default_labels,
            spec_json: "{}".to_owned(),
            max_attempts: Some(1),
        }],
    };

    let actor =
        args.actor.clone().or_else(|| env.user.clone()).unwrap_or_else(|| DEFAULT_ACTOR.to_owned());

    let response = client
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id,
            trigger: Some(trigger),
            ref_name: args.ref_name.clone(),
            head_sha: args.head_sha.clone(),
            actor,
            jobs,
        })
        .await
        .map_err(|status| CliError::Rpc { rpc: "TriggerRun", status })?
        .into_inner();

    crate::output::write_run_mutation(
        stdout,
        "run triggered",
        response.run.as_ref(),
        &response.jobs,
        json,
    )?;
    Ok(RunOutcome::Success)
}

fn parse_jobs_file(path: &std::path::Path) -> Result<Vec<crate::proto::NewJobInput>, CliError> {
    let raw = std::fs::read_to_string(path)
        .map_err(|error| CliError::ReadJobsFile(path.to_path_buf(), error))?;
    let parsed: Vec<JobInputJson> = serde_json::from_str(&raw)
        .map_err(|error| CliError::ParseJobsFile(path.to_path_buf(), error.to_string()))?;

    let mut jobs = Vec::with_capacity(parsed.len());
    for item in parsed {
        let kind = match item.kind.as_str() {
            "nix_eval" => crate::proto::job_kind_input::Kind::NixEval(()),
            "nix_build" => crate::proto::job_kind_input::Kind::NixBuild(()),
            "step" => crate::proto::job_kind_input::Kind::Step(()),
            "mutation" => crate::proto::job_kind_input::Kind::Mutation(()),
            other => {
                return Err(CliError::ParseJobsFile(
                    path.to_path_buf(),
                    format!("unknown job kind {other:?}"),
                ));
            },
        };
        let arch = match item.required_arch.as_str() {
            "x86_64" => crate::proto::worker_arch_input::Arch::X8664(()),
            "aarch64" => crate::proto::worker_arch_input::Arch::Aarch64(()),
            "i686" => crate::proto::worker_arch_input::Arch::I686(()),
            other => {
                return Err(CliError::ParseJobsFile(
                    path.to_path_buf(),
                    format!("unknown required_arch {other:?}"),
                ));
            },
        };
        jobs.push(crate::proto::NewJobInput {
            name: item.name,
            kind: Some(crate::proto::JobKindInput { kind: Some(kind) }),
            depends_on: item.depends_on,
            required_arch: Some(crate::proto::WorkerArchInput { arch: Some(arch) }),
            required_labels: item.required_labels,
            spec_json: item.spec_json,
            max_attempts: item.max_attempts,
        });
    }
    Ok(jobs)
}

async fn execute_cancel(
    client: &mut crate::client::ControlClient,
    args: &crate::args::CancelRunArgs,
    json: bool,
    stdout: &mut dyn std::io::Write,
) -> Result<RunOutcome, CliError> {
    let response = client
        .cancel_run(crate::proto::CancelRunRequest {
            run_id: args.run_id,
            reason: Some(args.reason.to_proto()),
        })
        .await
        .map_err(|status| CliError::Rpc { rpc: "CancelRun", status })?
        .into_inner();
    crate::output::write_run_mutation(
        stdout,
        "run cancelled",
        response.run.as_ref(),
        &response.jobs,
        json,
    )?;
    Ok(RunOutcome::Success)
}

async fn execute_rerun(
    client: &mut crate::client::ControlClient,
    args: &crate::args::RerunRunArgs,
    json: bool,
    stdout: &mut dyn std::io::Write,
) -> Result<RunOutcome, CliError> {
    let response = client
        .rerun_run(crate::proto::RerunRunRequest {
            run_id: args.run_id,
            mode: i32::from(args.mode.to_proto()),
        })
        .await
        .map_err(|status| CliError::Rpc { rpc: "RerunRun", status })?
        .into_inner();
    crate::output::write_run_mutation(
        stdout,
        "run requeued",
        response.run.as_ref(),
        &response.jobs,
        json,
    )?;
    Ok(RunOutcome::Success)
}

async fn execute_rerun_job(
    client: &mut crate::client::ControlClient,
    args: &crate::args::RerunJobArgs,
    json: bool,
    stdout: &mut dyn std::io::Write,
) -> Result<RunOutcome, CliError> {
    let response = client
        .rerun_job(crate::proto::RerunJobRequest { job_id: args.job_id })
        .await
        .map_err(|status| CliError::Rpc { rpc: "RerunJob", status })?
        .into_inner();
    crate::output::write_rerun_job(stdout, &response, json)?;
    Ok(RunOutcome::Success)
}
