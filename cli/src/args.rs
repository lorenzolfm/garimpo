pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const USAGE: &str = "\
usage: garimpo-cli [global-options] <command> [options]

commands:
  run list [options]          list remote CI runs
  run view <run-id>           inspect a run and its jobs
  run watch <run-id>          stream live run updates until completion
  run logs <job-id> [options] stream job logs (stdout, stderr, system)
  run trigger [options]       trigger a new remote CI run
  run cancel <run-id> [opts]  cancel an active run
  run rerun <run-id> [opts]   rerun failed jobs or all jobs of a terminal run
  run rerun-job <job-id>      rerun a single job
  --version                   print garimpo-cli version
  --help                      show this help message

global options:
  --server <url>              ControlService gRPC URL (or GARIMPO_SERVER)
  --profile <name>            named profile from config file (or GARIMPO_PROFILE)
  --config <path>             path to TOML config file (or GARIMPO_CONFIG)
  --token-file <path>         file holding bearer token (or GARIMPO_TOKEN)
  --json                      emit machine-readable JSON on stdout

options (run list):
  --project <slug>            filter by project slug (resolved via ListProjects)
  --project-id <id>           filter by numeric project ID
  --state <state>             pending|running|succeeded|failed|cancelled
  --ref <ref>                 filter by git ref name
  --event <event>             push|pull_request|manual|schedule|idle
  --actor <actor>             filter by actor login
  --sha <sha>                 filter by head commit SHA
  --limit <n>                 maximum number of runs to return
  --before-id <id>            cursor run ID for pagination

options (run logs):
  --follow, -f                keep streaming until the job finishes
  --timestamps                show worker receipt times in UTC
  --after-seq <seq>           resume streaming after log sequence number

options (run trigger):
  --project <slug>            target project slug (resolved via ListProjects)
  --project-id <id>           target numeric project ID
  --ref <ref>                 git ref name (required, e.g. refs/heads/main)
  --sha <sha>                 40-character head commit SHA (required)
  --actor <actor>             actor login (default: $USER or garimpo-cli)
  --event <event>             manual|push|pull_request|schedule (default: manual)
  --base-sha <sha>            base commit SHA (required for pull_request)
  --pr-number <n>             pull request number (required for pull_request)
  --jobs-file <path>          JSON file with NewJobInput array (default: nix_eval job)

options (run cancel):
  --reason <reason>           user_requested|superseded|timeout|untrusted
                              (default: user_requested)

options (run rerun):
  --failed-only               rerun only failed jobs (default)
  --all                       rerun all jobs in the run";

const CLI_ARGS_MAX: usize = 256;

const _: () = assert!(matches!(VERSION.as_bytes(), [_, ..]));
const _: () = assert!(matches!(USAGE.as_bytes(), [_, ..]));

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GlobalOptions {
    pub server: Option<String>,
    pub profile: Option<String>,
    pub config: Option<std::path::PathBuf>,
    pub token_file: Option<std::path::PathBuf>,
    pub json: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Version,
    Help,
    Run { global: GlobalOptions, command: Box<RunCommand> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunCommand {
    List(ListRunsArgs),
    View(ViewRunArgs),
    Watch(WatchRunArgs),
    Logs(LogsArgs),
    Trigger(TriggerRunArgs),
    Cancel(CancelRunArgs),
    Rerun(RerunRunArgs),
    RerunJob(RerunJobArgs),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectSelector {
    Slug(String),
    Id(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStateFilter {
    Held,
    Pending,
    Waiting,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl RunStateFilter {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "held" => Some(Self::Held),
            "pending" => Some(Self::Pending),
            "waiting" => Some(Self::Waiting),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_proto(self) -> crate::proto::RunState {
        match self {
            Self::Held => crate::proto::RunState::Held,
            Self::Pending => crate::proto::RunState::Pending,
            Self::Waiting => crate::proto::RunState::Waiting,
            Self::Running => crate::proto::RunState::Running,
            Self::Succeeded => crate::proto::RunState::Succeeded,
            Self::Failed => crate::proto::RunState::Failed,
            Self::Cancelled => crate::proto::RunState::Cancelled,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerEventFilter {
    Push,
    PullRequest,
    Manual,
    Schedule,
    Idle,
}

impl TriggerEventFilter {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "push" => Some(Self::Push),
            "pull_request" => Some(Self::PullRequest),
            "manual" => Some(Self::Manual),
            "schedule" => Some(Self::Schedule),
            "idle" => Some(Self::Idle),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_proto(self) -> crate::proto::RunTriggerEvent {
        match self {
            Self::Push => crate::proto::RunTriggerEvent::Push,
            Self::PullRequest => crate::proto::RunTriggerEvent::PullRequest,
            Self::Manual => crate::proto::RunTriggerEvent::Manual,
            Self::Schedule => crate::proto::RunTriggerEvent::Schedule,
            Self::Idle => crate::proto::RunTriggerEvent::Idle,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TriggerKind {
    Manual,
    Push,
    PullRequest,
    Schedule,
}

impl TriggerKind {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "push" => Some(Self::Push),
            "pull_request" => Some(Self::PullRequest),
            "schedule" => Some(Self::Schedule),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelReasonArg {
    UserRequested,
    Superseded,
    Timeout,
    Untrusted,
}

impl CancelReasonArg {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user_requested" => Some(Self::UserRequested),
            "superseded" => Some(Self::Superseded),
            "timeout" => Some(Self::Timeout),
            "untrusted" => Some(Self::Untrusted),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_proto(self) -> crate::proto::cancel_run_request::Reason {
        match self {
            Self::UserRequested => crate::proto::cancel_run_request::Reason::UserRequested(()),
            Self::Superseded => crate::proto::cancel_run_request::Reason::Superseded(()),
            Self::Timeout => crate::proto::cancel_run_request::Reason::Timeout(()),
            Self::Untrusted => crate::proto::cancel_run_request::Reason::Untrusted(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RerunModeArg {
    FailedOnly,
    All,
}

impl RerunModeArg {
    #[must_use]
    pub const fn to_proto(self) -> crate::proto::RerunRunMode {
        match self {
            Self::FailedOnly => crate::proto::RerunRunMode::FailedOnly,
            Self::All => crate::proto::RerunRunMode::All,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ListRunsArgs {
    pub project: Option<ProjectSelector>,
    pub state: Option<RunStateFilter>,
    pub ref_name: Option<String>,
    pub trigger_event: Option<TriggerEventFilter>,
    pub actor: Option<String>,
    pub head_sha: Option<String>,
    pub limit: Option<u32>,
    pub before_id: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewRunArgs {
    pub run_id: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchRunArgs {
    pub run_id: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogsArgs {
    pub job_id: i64,
    pub follow: bool,
    pub after_seq: Option<i64>,
    pub timestamps: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TriggerRunArgs {
    pub project: ProjectSelector,
    pub ref_name: String,
    pub head_sha: String,
    pub actor: Option<String>,
    pub trigger: crate::proto::trigger_run_request::Trigger,
    pub jobs_file: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelRunArgs {
    pub run_id: i64,
    pub reason: CancelReasonArg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RerunRunArgs {
    pub run_id: i64,
    pub mode: RerunModeArg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RerunJobArgs {
    pub job_id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageError {
    MissingCommand,
    TooManyArguments,
    NonUtf8Argument,
    UnknownCommand(String),
    UnknownSubcommand(String),
    MissingSubcommand,
    UnexpectedArgument(String),
    MissingPositional(&'static str),
    MissingOption(&'static str),
    MissingOptionValue(&'static str),
    InvalidOptionValue { option: &'static str, value: String },
    ConflictingOptions(&'static str),
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingCommand => write!(f, "missing command\n\n{USAGE}"),
            Self::TooManyArguments => write!(f, "too many arguments (max {CLI_ARGS_MAX})"),
            Self::NonUtf8Argument => write!(f, "argument is not valid UTF-8\n\n{USAGE}"),
            Self::UnknownCommand(cmd) => write!(f, "unknown command: {cmd}\n\n{USAGE}"),
            Self::UnknownSubcommand(cmd) => {
                write!(f, "unknown run subcommand: {cmd}\n\n{USAGE}")
            },
            Self::MissingSubcommand => write!(f, "missing run subcommand\n\n{USAGE}"),
            Self::UnexpectedArgument(arg) => write!(f, "unexpected argument: {arg}\n\n{USAGE}"),
            Self::MissingPositional(name) => write!(f, "missing required {name}\n\n{USAGE}"),
            Self::MissingOption(opt) => write!(f, "missing required option {opt}\n\n{USAGE}"),
            Self::MissingOptionValue(opt) => write!(f, "missing value for {opt}\n\n{USAGE}"),
            Self::InvalidOptionValue { option, value } => {
                write!(f, "invalid value {value:?} for {option}\n\n{USAGE}")
            },
            Self::ConflictingOptions(msg) => write!(f, "{msg}\n\n{USAGE}"),
        }
    }
}

impl std::error::Error for UsageError {}

impl Command {
    pub fn parse<I, S>(args: I) -> Result<Self, UsageError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let mut collected = Vec::new();
        for arg in args {
            if collected.len() >= CLI_ARGS_MAX {
                return Err(UsageError::TooManyArguments);
            }
            let Some(text) = arg.as_ref().to_str() else {
                return Err(UsageError::NonUtf8Argument);
            };
            collected.push(text.to_owned());
        }

        let mut iter = collected.into_iter().peekable();
        let mut global = GlobalOptions::default();

        loop {
            let Some(next) = iter.peek() else {
                return Err(UsageError::MissingCommand);
            };
            if is_help_flag(next) {
                return Ok(Self::Help);
            }
            if is_version_flag(next) {
                return Ok(Self::Version);
            }
            if next.starts_with('-') {
                let Some(flag) = iter.next() else {
                    return Err(UsageError::MissingCommand);
                };
                if !parse_global_flag(&mut global, &flag, &mut iter)? {
                    return Err(UsageError::UnexpectedArgument(flag));
                }
                continue;
            }
            break;
        }

        let Some(command) = iter.next() else {
            return Err(UsageError::MissingCommand);
        };

        match command.as_str() {
            "help" => Ok(Self::Help),
            "version" => Ok(Self::Version),
            "run" => parse_run_group(global, &mut iter),
            other => Err(UsageError::UnknownCommand(other.to_owned())),
        }
    }
}

fn is_help_flag(arg: &str) -> bool {
    matches!(arg, "--help" | "-h")
}

fn is_version_flag(arg: &str) -> bool {
    matches!(arg, "--version" | "-V")
}

fn split_flag(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (arg, None),
    }
}

fn take_value(
    option: &'static str,
    inline: Option<&str>,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<String, UsageError> {
    if let Some(value) = inline {
        if value.is_empty() {
            return Err(UsageError::MissingOptionValue(option));
        }
        return Ok(value.to_owned());
    }
    match iter.next() {
        Some(value) if !value.is_empty() && !value.starts_with('-') => Ok(value),
        _ => Err(UsageError::MissingOptionValue(option)),
    }
}

fn parse_global_flag(
    global: &mut GlobalOptions,
    raw: &str,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<bool, UsageError> {
    let (name, inline) = split_flag(raw);
    match name {
        "--server" => {
            global.server = Some(take_value("--server", inline, iter)?);
            Ok(true)
        },
        "--profile" => {
            global.profile = Some(take_value("--profile", inline, iter)?);
            Ok(true)
        },
        "--config" => {
            global.config = Some(std::path::PathBuf::from(take_value("--config", inline, iter)?));
            Ok(true)
        },
        "--token-file" => {
            global.token_file =
                Some(std::path::PathBuf::from(take_value("--token-file", inline, iter)?));
            Ok(true)
        },
        "--json" => {
            if inline.is_some() {
                return Err(UsageError::UnexpectedArgument(raw.to_owned()));
            }
            global.json = true;
            Ok(true)
        },
        _ => Ok(false),
    }
}

fn parse_run_group(
    mut global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    loop {
        let Some(next) = iter.peek() else {
            return Err(UsageError::MissingSubcommand);
        };
        if is_help_flag(next) {
            return Ok(Command::Help);
        }
        if next.starts_with('-') {
            let Some(flag) = iter.next() else {
                return Err(UsageError::MissingSubcommand);
            };
            if !parse_global_flag(&mut global, &flag, iter)? {
                return Err(UsageError::UnexpectedArgument(flag));
            }
            continue;
        }
        break;
    }

    let Some(subcommand) = iter.next() else {
        return Err(UsageError::MissingSubcommand);
    };

    match subcommand.as_str() {
        "help" => Ok(Command::Help),
        "list" => parse_run_list(global, iter),
        "view" => parse_run_view(global, iter),
        "watch" => parse_run_watch(global, iter),
        "logs" => parse_run_logs(global, iter),
        "trigger" => parse_run_trigger(global, iter),
        "cancel" => parse_run_cancel(global, iter),
        "rerun" => parse_run_rerun(global, iter),
        "rerun-job" => parse_run_rerun_job(global, iter),
        other => Err(UsageError::UnknownSubcommand(other.to_owned())),
    }
}

fn parse_positive_i64(option: &'static str, raw: &str) -> Result<i64, UsageError> {
    match raw.parse::<i64>() {
        Ok(value) if value > 0 => Ok(value),
        _ => Err(UsageError::InvalidOptionValue { option, value: raw.to_owned() }),
    }
}

fn parse_non_negative_i64(option: &'static str, raw: &str) -> Result<i64, UsageError> {
    match raw.parse::<i64>() {
        Ok(value) if value >= 0 => Ok(value),
        _ => Err(UsageError::InvalidOptionValue { option, value: raw.to_owned() }),
    }
}

fn parse_positive_u32(option: &'static str, raw: &str) -> Result<u32, UsageError> {
    match raw.parse::<u32>() {
        Ok(value) if value > 0 => Ok(value),
        _ => Err(UsageError::InvalidOptionValue { option, value: raw.to_owned() }),
    }
}

fn set_project_selector(
    slot: &mut Option<ProjectSelector>,
    selector: ProjectSelector,
) -> Result<(), UsageError> {
    if slot.is_some() {
        return Err(UsageError::ConflictingOptions(
            "specify at most one of --project or --project-id",
        ));
    }
    *slot = Some(selector);
    Ok(())
}

fn parse_run_list(
    mut global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    let mut args = ListRunsArgs::default();
    while let Some(raw) = iter.next() {
        if is_help_flag(&raw) {
            return Ok(Command::Help);
        }
        if parse_global_flag(&mut global, &raw, iter)? {
            continue;
        }
        let (name, inline) = split_flag(&raw);
        match name {
            "--project" => {
                let slug = take_value("--project", inline, iter)?;
                set_project_selector(&mut args.project, ProjectSelector::Slug(slug))?;
            },
            "--project-id" => {
                let val = take_value("--project-id", inline, iter)?;
                let id = parse_positive_i64("--project-id", &val)?;
                set_project_selector(&mut args.project, ProjectSelector::Id(id))?;
            },
            "--state" => {
                let val = take_value("--state", inline, iter)?;
                let parsed = RunStateFilter::parse(&val)
                    .ok_or(UsageError::InvalidOptionValue { option: "--state", value: val })?;
                args.state = Some(parsed);
            },
            "--ref" => {
                args.ref_name = Some(take_value("--ref", inline, iter)?);
            },
            "--event" | "--trigger-event" => {
                let val = take_value("--event", inline, iter)?;
                let parsed = TriggerEventFilter::parse(&val)
                    .ok_or(UsageError::InvalidOptionValue { option: "--event", value: val })?;
                args.trigger_event = Some(parsed);
            },
            "--actor" => {
                args.actor = Some(take_value("--actor", inline, iter)?);
            },
            "--sha" => {
                args.head_sha = Some(take_value("--sha", inline, iter)?);
            },
            "--limit" => {
                let val = take_value("--limit", inline, iter)?;
                args.limit = Some(parse_positive_u32("--limit", &val)?);
            },
            "--before-id" => {
                let val = take_value("--before-id", inline, iter)?;
                args.before_id = Some(parse_positive_i64("--before-id", &val)?);
            },
            _ => return Err(UsageError::UnexpectedArgument(raw)),
        }
    }
    Ok(Command::Run { global, command: Box::new(RunCommand::List(args)) })
}

fn parse_single_id_command(
    mut global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
    id_name: &'static str,
) -> Result<Option<(GlobalOptions, i64)>, UsageError> {
    let mut id = None;
    while let Some(raw) = iter.next() {
        if is_help_flag(&raw) {
            return Ok(None);
        }
        if parse_global_flag(&mut global, &raw, iter)? {
            continue;
        }
        if raw.starts_with('-') {
            return Err(UsageError::UnexpectedArgument(raw));
        }
        if id.is_some() {
            return Err(UsageError::UnexpectedArgument(raw));
        }
        id = Some(parse_positive_i64(id_name, &raw)?);
    }
    let Some(parsed_id) = id else {
        return Err(UsageError::MissingPositional(id_name));
    };
    Ok(Some((global, parsed_id)))
}

fn parse_run_view(
    global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    let Some((global, run_id)) = parse_single_id_command(global, iter, "<run-id>")? else {
        return Ok(Command::Help);
    };
    Ok(Command::Run { global, command: Box::new(RunCommand::View(ViewRunArgs { run_id })) })
}

fn parse_run_watch(
    global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    let Some((global, run_id)) = parse_single_id_command(global, iter, "<run-id>")? else {
        return Ok(Command::Help);
    };
    Ok(Command::Run { global, command: Box::new(RunCommand::Watch(WatchRunArgs { run_id })) })
}

fn parse_run_logs(
    mut global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    let mut job_id = None;
    let mut follow = false;
    let mut after_seq = None;
    let mut timestamps = false;

    while let Some(raw) = iter.next() {
        if is_help_flag(&raw) {
            return Ok(Command::Help);
        }
        if parse_global_flag(&mut global, &raw, iter)? {
            continue;
        }
        let (name, inline) = split_flag(&raw);
        match name {
            "--follow" | "-f" => {
                if inline.is_some() {
                    return Err(UsageError::UnexpectedArgument(raw));
                }
                follow = true;
            },
            "--timestamps" if inline.is_none() => timestamps = true,
            "--after-seq" => {
                let val = take_value("--after-seq", inline, iter)?;
                after_seq = Some(parse_non_negative_i64("--after-seq", &val)?);
            },
            _ if raw.starts_with('-') => return Err(UsageError::UnexpectedArgument(raw)),
            _ => {
                if job_id.is_some() {
                    return Err(UsageError::UnexpectedArgument(raw));
                }
                job_id = Some(parse_positive_i64("<job-id>", &raw)?);
            },
        }
    }

    let Some(job_id) = job_id else {
        return Err(UsageError::MissingPositional("<job-id>"));
    };
    Ok(Command::Run {
        global,
        command: Box::new(RunCommand::Logs(LogsArgs { job_id, follow, after_seq, timestamps })),
    })
}

fn parse_run_trigger(
    mut global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    let mut project = None;
    let mut ref_name = None;
    let mut head_sha = None;
    let mut actor = None;
    let mut event = TriggerKind::Manual;
    let mut base_sha = None;
    let mut pr_number = None;
    let mut jobs_file = None;

    while let Some(raw) = iter.next() {
        if is_help_flag(&raw) {
            return Ok(Command::Help);
        }
        if parse_global_flag(&mut global, &raw, iter)? {
            continue;
        }
        let (name, inline) = split_flag(&raw);
        match name {
            "--project" => {
                let slug = take_value("--project", inline, iter)?;
                set_project_selector(&mut project, ProjectSelector::Slug(slug))?;
            },
            "--project-id" => {
                let val = take_value("--project-id", inline, iter)?;
                let id = parse_positive_i64("--project-id", &val)?;
                set_project_selector(&mut project, ProjectSelector::Id(id))?;
            },
            "--ref" => {
                ref_name = Some(take_value("--ref", inline, iter)?);
            },
            "--sha" => {
                head_sha = Some(take_value("--sha", inline, iter)?);
            },
            "--actor" => {
                actor = Some(take_value("--actor", inline, iter)?);
            },
            "--event" => {
                let val = take_value("--event", inline, iter)?;
                event = TriggerKind::parse(&val)
                    .ok_or(UsageError::InvalidOptionValue { option: "--event", value: val })?;
            },
            "--base-sha" => {
                base_sha = Some(take_value("--base-sha", inline, iter)?);
            },
            "--pr-number" => {
                let val = take_value("--pr-number", inline, iter)?;
                let number = parse_positive_u32("--pr-number", &val)?;
                if i32::try_from(number).is_err() {
                    return Err(UsageError::InvalidOptionValue {
                        option: "--pr-number",
                        value: val,
                    });
                }
                pr_number = Some(number);
            },
            "--jobs-file" => {
                jobs_file =
                    Some(std::path::PathBuf::from(take_value("--jobs-file", inline, iter)?));
            },
            _ => return Err(UsageError::UnexpectedArgument(raw)),
        }
    }

    let Some(project) = project else {
        return Err(UsageError::MissingOption("--project or --project-id"));
    };
    let Some(ref_name) = ref_name else {
        return Err(UsageError::MissingOption("--ref"));
    };
    let Some(head_sha) = head_sha else {
        return Err(UsageError::MissingOption("--sha"));
    };
    if event != TriggerKind::PullRequest && pr_number.is_some() {
        return Err(UsageError::ConflictingOptions("--pr-number requires --event pull_request"));
    }
    let trigger = match event {
        TriggerKind::Manual => {
            crate::proto::trigger_run_request::Trigger::Manual(crate::proto::ManualTriggerInput {
                base_sha,
                inputs: std::collections::HashMap::new(),
            })
        },
        TriggerKind::Push => {
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha,
            })
        },
        TriggerKind::Schedule => crate::proto::trigger_run_request::Trigger::Schedule(
            crate::proto::ScheduleTriggerInput { base_sha },
        ),
        TriggerKind::PullRequest => crate::proto::trigger_run_request::Trigger::PullRequest(
            crate::proto::PullRequestTriggerInput {
                pr_number: pr_number.ok_or(UsageError::MissingOption("--pr-number"))?,
                base_sha: base_sha.ok_or(UsageError::MissingOption("--base-sha"))?,
            },
        ),
    };

    Ok(Command::Run {
        global,
        command: Box::new(RunCommand::Trigger(TriggerRunArgs {
            project,
            ref_name,
            head_sha,
            actor,
            trigger,
            jobs_file,
        })),
    })
}

fn parse_run_cancel(
    mut global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    let mut run_id = None;
    let mut reason = CancelReasonArg::UserRequested;

    while let Some(raw) = iter.next() {
        if is_help_flag(&raw) {
            return Ok(Command::Help);
        }
        if parse_global_flag(&mut global, &raw, iter)? {
            continue;
        }
        let (name, inline) = split_flag(&raw);
        match name {
            "--reason" => {
                let val = take_value("--reason", inline, iter)?;
                reason = CancelReasonArg::parse(&val)
                    .ok_or(UsageError::InvalidOptionValue { option: "--reason", value: val })?;
            },
            _ if raw.starts_with('-') => return Err(UsageError::UnexpectedArgument(raw)),
            _ => {
                if run_id.is_some() {
                    return Err(UsageError::UnexpectedArgument(raw));
                }
                run_id = Some(parse_positive_i64("<run-id>", &raw)?);
            },
        }
    }

    let Some(run_id) = run_id else {
        return Err(UsageError::MissingPositional("<run-id>"));
    };
    Ok(Command::Run {
        global,
        command: Box::new(RunCommand::Cancel(CancelRunArgs { run_id, reason })),
    })
}

fn parse_run_rerun(
    mut global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    let mut run_id = None;
    let mut failed_only = false;
    let mut all = false;

    while let Some(raw) = iter.next() {
        if is_help_flag(&raw) {
            return Ok(Command::Help);
        }
        if parse_global_flag(&mut global, &raw, iter)? {
            continue;
        }
        let (name, inline) = split_flag(&raw);
        match name {
            "--failed-only" => {
                if inline.is_some() {
                    return Err(UsageError::UnexpectedArgument(raw));
                }
                failed_only = true;
            },
            "--all" => {
                if inline.is_some() {
                    return Err(UsageError::UnexpectedArgument(raw));
                }
                all = true;
            },
            _ if raw.starts_with('-') => return Err(UsageError::UnexpectedArgument(raw)),
            _ => {
                if run_id.is_some() {
                    return Err(UsageError::UnexpectedArgument(raw));
                }
                run_id = Some(parse_positive_i64("<run-id>", &raw)?);
            },
        }
    }

    if failed_only && all {
        return Err(UsageError::ConflictingOptions("cannot pass both --failed-only and --all"));
    }
    let Some(run_id) = run_id else {
        return Err(UsageError::MissingPositional("<run-id>"));
    };
    let mode = if all { RerunModeArg::All } else { RerunModeArg::FailedOnly };
    Ok(Command::Run { global, command: Box::new(RunCommand::Rerun(RerunRunArgs { run_id, mode })) })
}

fn parse_run_rerun_job(
    global: GlobalOptions,
    iter: &mut std::iter::Peekable<std::vec::IntoIter<String>>,
) -> Result<Command, UsageError> {
    let Some((global, job_id)) = parse_single_id_command(global, iter, "<job-id>")? else {
        return Ok(Command::Help);
    };
    Ok(Command::Run { global, command: Box::new(RunCommand::RerunJob(RerunJobArgs { job_id })) })
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_global_flags_before_and_after_subcommand() {
        let cmd = crate::args::Command::parse([
            "--server",
            "http://127.0.0.1:50051",
            "run",
            "list",
            "--project",
            "garimpo",
            "--state=failed",
            "--limit",
            "25",
            "--before-id",
            "99",
            "--json",
        ])
        .unwrap();
        let crate::args::Command::Run { global, command } = cmd else {
            panic!("expected Run command");
        };
        assert_eq!(global.server.as_deref(), Some("http://127.0.0.1:50051"));
        assert!(global.json);
        let crate::args::RunCommand::List(list) = *command else {
            panic!("expected List command");
        };
        assert_eq!(list.project, Some(crate::args::ProjectSelector::Slug("garimpo".to_owned())));
        assert_eq!(list.state, Some(crate::args::RunStateFilter::Failed));
        assert_eq!(list.limit, Some(25));
        assert_eq!(list.before_id, Some(99));
    }

    #[test]
    fn rejects_conflicting_rerun_flags() {
        let err = crate::args::Command::parse(["run", "rerun", "42", "--failed-only", "--all"])
            .unwrap_err();
        assert!(matches!(err, crate::args::UsageError::ConflictingOptions(_)));
    }

    #[test]
    fn parses_logs_follow_and_after_seq() {
        let cmd = crate::args::Command::parse([
            "run",
            "logs",
            "7",
            "--timestamps",
            "--follow",
            "--after-seq",
            "0",
        ])
        .unwrap();
        let crate::args::Command::Run { command, .. } = cmd else {
            panic!("expected Logs command");
        };
        let crate::args::RunCommand::Logs(logs) = *command else {
            panic!("expected Logs command");
        };
        assert_eq!(logs.job_id, 7);
        assert!(logs.follow);
        assert!(logs.timestamps);
        assert_eq!(logs.after_seq, Some(0));
    }

    #[test]
    fn requires_pr_fields_for_pull_request_trigger() {
        let err = crate::args::Command::parse([
            "run",
            "trigger",
            "--project",
            "demo",
            "--ref",
            "refs/pull/5/head",
            "--sha",
            "0123456789abcdef0123456789abcdef01234567",
            "--event",
            "pull_request",
        ])
        .unwrap_err();
        assert!(matches!(err, crate::args::UsageError::MissingOption("--pr-number")));
    }

    #[test]
    fn rejects_misplaced_pr_numbers_and_missing_flag_values() {
        let trigger = [
            "run",
            "trigger",
            "--project-id",
            "7",
            "--ref",
            "main",
            "--sha",
            "0123456789abcdef0123456789abcdef01234567",
        ];
        assert!(super::Command::parse(trigger.into_iter().chain(["--pr-number", "7"])).is_err());
        assert!(super::Command::parse(["run", "list", "--actor", "--json"]).is_err());
        let pr = trigger.into_iter().chain([
            "--event",
            "pull_request",
            "--base-sha",
            "0123456789abcdef0123456789abcdef01234567",
            "--pr-number",
        ]);
        assert!(super::Command::parse(pr.clone().chain(["2147483648"])).is_err());
        assert!(super::Command::parse(pr.chain(["2147483647"])).is_ok());
    }
}
