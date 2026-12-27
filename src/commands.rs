use std::io::BufRead as _;
use std::io::Read as _;

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
usage: garimpo [command]

commands:
  serve                   run the server (default when no command is given)
  admin create            create an admin user (reads email from stdin)
  admin deactivate        deactivate an admin user (reads email from stdin)
  admin remove-passkeys   remove all passkeys for an admin user (reads email from stdin)
  admin mcp-token create  mint an MCP token (--name <agent> --scope read|write --ttl <=30d)
                          or --scope analyst --project <slug> --ttl <=24h, for one project
  admin mcp-token list    list MCP tokens
  admin mcp-token revoke  revoke an MCP token (--name <agent>)
  admin analyst create    make a pairing token for an analyst runner (--name <machine>)
  admin analyst list      list analyst runners
  admin analyst revoke    revoke an analyst runner (--name <machine>)
  admin loops apply       add the loops and context of a TOML file (reads it from stdin), and
                          change nothing that a project already has
  admin pairing-token create --machine <name> [--ttl <duration>] [--label <label>...]
                          [--accept <any-run | person-pushed | nothing>
                            | --accept-project <slug>...]
                          create a one-time worker pairing token (prints token on stdout)
  admin worker list       list paired workers
  admin worker update --machine <name> [--pause | --resume] [--drain]
                          [--fallback | --no-fallback] [--max-concurrency <n>]
                          [--budget-cores-millicores <n> --budget-memory-mib <n>
                            [--budget-max-jobs <n>] [--budget-memory-floor-mib <n>]]
                          [--budget | --fixed-slots | --clear-budget]
                          [--label <label>...]
                          [--accept <any-run | person-pushed | nothing>
                            | --accept-project <slug>...]
                          update worker pause, drain, fallback, budget, concurrency, labels,
                          or whose code the worker accepts (a new worker accepts nothing)
  admin worker revoke --machine <name>
                          revoke an active worker so it cannot lease jobs \
                          (frees name for re-pairing)
  admin insight create --project <slug> --metric <metric> --scope <scope> \
[--issue <n>] [--title <text>] [--action <text>] [--baseline-days <n>] \
[--window-days <n>] [--min-runs <n>] [--threshold <ratio>]
                          create a tracked CI performance insight from baseline runs
  admin insight list [--project <slug>]
                          list tracked insights
  admin cache import <cache> <path>...
                          import Nix store path closure(s) into a local binary cache
  admin cache public-key <cache>
                          print the Nix signing public key (<cache>:<base64>)
  admin cache upstream <cache> [--none | <public-key>...]
                          print or replace the keys of the upstream caches whose
                          signed paths workers do not upload
  admin cache machine add <name> <public-key>
                          let a machine publish the Nix builds its key signed
  admin cache machine list
                          list the machines that can or could publish builds
  admin cache machine revoke <name>
                          refuse a machine's uploads and stop serving its builds
  admin sentinel status   print whether Sentinel is paused, its last sweeps and what waits
  admin sentinel pause [--reason <text>]
                          stop Sentinel: no sweep, no suggestion and no write to GitHub
  admin sentinel resume   let Sentinel sweep again
  admin sentinel list     list the suggestions that wait for a person
  admin sentinel file <fingerprint>
                          file the finding's suggestion on GitHub
  sentinel sweep          print what one Sentinel sweep would suggest, and change nothing
  integrations check <directory>
                          validate the projects' integration files, print what the analyst may
                          read, and test the PromQL and LogQL queries on their fixtures
  integrations test <directory> --scratch-url-file <file>
                          also test the SQL queries on their fixtures, in transactions
                          that are rolled back in an empty scratch database
  --version               print garimpo version
  --help                  show this help message";

const _: () = assert!(matches!(VERSION.as_bytes(), [_, ..]));
const _: () = assert!(matches!(USAGE.as_bytes(), [_, ..]));

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Serve,
    Admin(AdminCommand),
    Sentinel(SentinelCommand),
    Integrations(IntegrationsCommand),
    Version,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SentinelCommand {
    Sweep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AdminSentinelCommand {
    Status,
    Pause { reason: database::types::NonEmptyText },
    Resume,
    List,
    File { fingerprint: database::types::sentinel::SentinelFingerprint },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IntegrationsCommand {
    pub(crate) directory: std::path::PathBuf,
    pub(crate) scratch_url_file: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PairingTokenCreateArgs {
    pub(crate) machine: database::types::WorkerName,
    pub(crate) ttl: database::queries::ci_workers::PairingTokenTtl,
    pub(crate) labels: database::types::ci::Labels,
    pub(crate) code_rule: database::types::ci::CodeRule,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PairingTokenCommand {
    Create(PairingTokenCreateArgs),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkerUpdateArgs {
    pub(crate) machine: database::types::WorkerName,
    pub(crate) patch: database::queries::ci_workers::WorkerUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkerCommand {
    List,
    Revoke { machine: database::types::WorkerName },
    Update(WorkerUpdateArgs),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InsightCreateArgs {
    pub(crate) project: database::types::ProjectSlug,
    pub(crate) target: database::types::insights::InsightTarget,
    pub(crate) title: database::types::insights::InsightTitle,
    pub(crate) action: database::types::insights::InsightAction,
    pub(crate) issue: Option<database::types::PositiveInteger>,
    pub(crate) baseline_days: features::insights::BaselineDays,
    pub(crate) threshold_ratio: database::types::insights::ThresholdRatio,
    pub(crate) reflect_window_days: database::types::insights::ReflectWindowDays,
    pub(crate) reflect_min_runs: database::types::insights::ReflectMinRuns,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InsightCommand {
    Create(InsightCreateArgs),
    List { project: Option<database::types::ProjectSlug> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CacheCommand {
    Import {
        cache: database::types::nix_cache::NixCacheName,
        paths: Vec<String>,
    },
    PublicKey {
        cache: database::types::nix_cache::NixCacheName,
    },
    Upstream {
        cache: database::types::nix_cache::NixCacheName,
        replace: Option<database::types::nix_cache::NixUpstreamKeys>,
    },
    Machine(CacheMachineCommand),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CacheMachineCommand {
    Add { name: database::types::WorkerName, key: database::types::nix_cache::NixMachineKey },
    List,
    Revoke { name: database::types::WorkerName },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AnalystCommand {
    Create { name: database::types::analyses::AnalystName },
    List,
    Revoke { name: database::types::analyses::AnalystName },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum McpTokenCommand {
    Create {
        name: database::types::mcp::McpTokenName,
        grant: database::types::mcp::McpTokenGrant<database::types::ProjectSlug>,
    },
    List,
    Revoke {
        name: database::types::mcp::McpTokenName,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmailAdminCommand {
    Create,
    Deactivate,
    RemovePasskeys,
}

impl EmailAdminCommand {
    const fn name(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Deactivate => "deactivate",
            Self::RemovePasskeys => "remove-passkeys",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AdminCommand {
    Create,
    Deactivate,
    RemovePasskeys,
    McpToken(McpTokenCommand),
    Analyst(AnalystCommand),
    LoopsApply,
    Sentinel(AdminSentinelCommand),
    PairingToken(PairingTokenCommand),
    Worker(WorkerCommand),
    Insight(InsightCommand),
    Cache(CacheCommand),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UsageError {
    NonUtf8Argument,
    UnknownCommand,
    MissingAdminSubcommand,
    UnknownAdminSubcommand,
    UnexpectedArgument,
    UnexpectedAdminArgument(EmailAdminCommand),
    MissingMcpTokenSubcommand,
    UnknownMcpTokenSubcommand,
    InvalidMcpTokenArguments(&'static str),
    MissingAnalystSubcommand,
    UnknownAnalystSubcommand,
    InvalidAnalystArguments(&'static str),
    InvalidLoopsArguments,
    InvalidAdminSentinelArguments(&'static str),
    MissingPairingTokenSubcommand,
    UnknownPairingTokenSubcommand,
    InvalidPairingTokenArgs(&'static str),
    MissingWorkerSubcommand,
    UnknownWorkerSubcommand,
    InvalidWorkerArgs(&'static str),
    MissingInsightSubcommand,
    UnknownInsightSubcommand,
    InvalidInsightArgs(&'static str),
    MissingCacheSubcommand,
    UnknownCacheSubcommand,
    InvalidCacheArgs(&'static str),
    MissingSentinelSubcommand,
    InvalidIntegrationsArgs,
    UnknownSentinelSubcommand,
    InvalidSentinelSweepArgs,
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonUtf8Argument => write!(f, "argument is not valid UTF-8\n\n{USAGE}"),
            Self::UnknownCommand => write!(f, "unknown command\n\n{USAGE}"),
            Self::MissingAdminSubcommand => write!(f, "missing admin subcommand\n\n{USAGE}"),
            Self::UnknownAdminSubcommand => write!(f, "unknown admin subcommand\n\n{USAGE}"),
            Self::UnexpectedArgument => {
                write!(f, "unexpected argument after the command\n\n{USAGE}")
            },
            Self::UnexpectedAdminArgument(admin) => write!(
                f,
                "unexpected argument for 'admin {}': pipe the email on stdin instead of passing \
                 it as a command-line argument\n\n{USAGE}",
                admin.name()
            ),
            Self::MissingMcpTokenSubcommand => {
                write!(f, "missing mcp-token subcommand\n\n{USAGE}")
            },
            Self::UnknownMcpTokenSubcommand => {
                write!(f, "unknown mcp-token subcommand\n\n{USAGE}")
            },
            Self::InvalidMcpTokenArguments(reason) | Self::InvalidAnalystArguments(reason) => {
                write!(f, "{reason}\n\n{USAGE}")
            },
            Self::InvalidAdminSentinelArguments(reason) => {
                write!(f, "invalid arguments for 'admin sentinel': {reason}\n\n{USAGE}")
            },
            Self::InvalidLoopsArguments => {
                write!(f, "expected 'admin loops apply', with the file on stdin\n\n{USAGE}")
            },
            Self::MissingAnalystSubcommand => write!(f, "missing analyst subcommand\n\n{USAGE}"),
            Self::UnknownAnalystSubcommand => write!(f, "unknown analyst subcommand\n\n{USAGE}"),
            Self::MissingPairingTokenSubcommand => {
                write!(f, "missing pairing-token subcommand\n\n{USAGE}")
            },
            Self::UnknownPairingTokenSubcommand => {
                write!(f, "unknown pairing-token subcommand\n\n{USAGE}")
            },
            Self::InvalidPairingTokenArgs(reason) => {
                write!(f, "invalid arguments for 'admin pairing-token create': {reason}\n\n{USAGE}")
            },
            Self::MissingWorkerSubcommand => write!(f, "missing worker subcommand\n\n{USAGE}"),
            Self::UnknownWorkerSubcommand => write!(f, "unknown worker subcommand\n\n{USAGE}"),
            Self::InvalidWorkerArgs(reason) => {
                write!(f, "invalid arguments for 'admin worker': {reason}\n\n{USAGE}")
            },
            Self::MissingInsightSubcommand => {
                write!(f, "missing insight subcommand\n\n{USAGE}")
            },
            Self::UnknownInsightSubcommand => {
                write!(f, "unknown insight subcommand\n\n{USAGE}")
            },
            Self::InvalidInsightArgs(reason) => {
                write!(f, "invalid arguments for 'admin insight': {reason}\n\n{USAGE}")
            },
            Self::MissingCacheSubcommand => write!(f, "missing cache subcommand\n\n{USAGE}"),
            Self::UnknownCacheSubcommand => write!(f, "unknown cache subcommand\n\n{USAGE}"),
            Self::InvalidCacheArgs(reason) => {
                write!(f, "invalid arguments for 'admin cache': {reason}\n\n{USAGE}")
            },
            Self::InvalidIntegrationsArgs => write!(
                f,
                "expected 'integrations check <directory>' or 'integrations test <directory> \
                 --scratch-url-file <file>'\n\n{USAGE}"
            ),
            Self::MissingSentinelSubcommand => {
                write!(f, "missing sentinel subcommand\n\n{USAGE}")
            },
            Self::UnknownSentinelSubcommand => {
                write!(f, "unknown sentinel subcommand\n\n{USAGE}")
            },
            Self::InvalidSentinelSweepArgs => {
                write!(f, "'sentinel sweep' takes no argument\n\n{USAGE}")
            },
        }
    }
}

impl std::error::Error for UsageError {}

fn next_mcp_flag_value<'a>(
    flag: &'a str,
    rest: &mut std::slice::Iter<'_, &'a str>,
    missing: &'static str,
) -> Result<&'a str, UsageError> {
    if let Some((_, inline)) = flag.split_once('=') {
        return Ok(inline);
    }
    rest.next().copied().ok_or(UsageError::InvalidMcpTokenArguments(missing))
}

fn parse_mcp_token_create(args: &[&str]) -> Result<McpTokenCommand, UsageError> {
    let mut name: Option<database::types::mcp::McpTokenName> = None;
    let mut scope: Option<database::types::mcp::McpTokenScope> = None;
    let mut ttl: Option<database::types::mcp::McpTokenTtl> = None;
    let mut project: Option<database::types::ProjectSlug> = None;
    let mut iter = args.iter();
    while let Some(&arg) = iter.next() {
        let flag = arg.split_once('=').map_or(arg, |(name, _)| name);
        match flag {
            "--name" => {
                if name.is_some() {
                    return Err(UsageError::InvalidMcpTokenArguments(
                        "duplicate --name flag for 'admin mcp-token create'",
                    ));
                }
                let raw = next_mcp_flag_value(
                    arg,
                    &mut iter,
                    "missing value for --name in 'admin mcp-token create'",
                )?;
                let parsed = raw.parse::<database::types::mcp::McpTokenName>().map_err(|_| {
                    UsageError::InvalidMcpTokenArguments(
                        "invalid --name: use lowercase alphanumeric words joined by '.', '_' or \
                         '-' (at most 64 bytes)",
                    )
                })?;
                name = Some(parsed);
            },
            "--scope" => {
                if scope.is_some() {
                    return Err(UsageError::InvalidMcpTokenArguments(
                        "duplicate --scope flag for 'admin mcp-token create'",
                    ));
                }
                let raw = next_mcp_flag_value(
                    arg,
                    &mut iter,
                    "missing value for --scope in 'admin mcp-token create'",
                )?;
                let parsed = raw.parse::<database::types::mcp::McpTokenScope>().map_err(|_| {
                    UsageError::InvalidMcpTokenArguments(
                        "invalid --scope: expected 'read', 'write' or 'analyst'",
                    )
                })?;
                scope = Some(parsed);
            },
            "--ttl" => {
                if ttl.is_some() {
                    return Err(UsageError::InvalidMcpTokenArguments(
                        "duplicate --ttl flag for 'admin mcp-token create'",
                    ));
                }
                let raw = next_mcp_flag_value(
                    arg,
                    &mut iter,
                    "missing value for --ttl in 'admin mcp-token create'",
                )?;
                let parsed = raw.parse::<database::types::mcp::McpTokenTtl>().map_err(|_| {
                    UsageError::InvalidMcpTokenArguments(
                        "invalid --ttl: expected 1s..=30d (e.g. 7d, 24h, 30m, 60s)",
                    )
                })?;
                ttl = Some(parsed);
            },
            "--project" => {
                if project.is_some() {
                    return Err(UsageError::InvalidMcpTokenArguments(
                        "duplicate --project flag for 'admin mcp-token create'",
                    ));
                }
                let raw = next_mcp_flag_value(
                    arg,
                    &mut iter,
                    "missing value for --project in 'admin mcp-token create'",
                )?;
                let parsed = raw.parse::<database::types::ProjectSlug>().map_err(|_| {
                    UsageError::InvalidMcpTokenArguments("invalid --project: expected a slug")
                })?;
                project = Some(parsed);
            },
            _ => {
                return Err(UsageError::InvalidMcpTokenArguments(
                    "unknown argument for 'admin mcp-token create'",
                ));
            },
        }
    }
    let name = name.ok_or(UsageError::InvalidMcpTokenArguments(
        "missing required --name for 'admin mcp-token create'",
    ))?;
    let scope = scope.ok_or(UsageError::InvalidMcpTokenArguments(
        "missing required --scope for 'admin mcp-token create'",
    ))?;
    Ok(McpTokenCommand::Create { name, grant: mcp_token_grant(scope, project, ttl)? })
}

fn mcp_token_grant(
    scope: database::types::mcp::McpTokenScope,
    project: Option<database::types::ProjectSlug>,
    ttl: Option<database::types::mcp::McpTokenTtl>,
) -> Result<database::types::mcp::McpTokenGrant<database::types::ProjectSlug>, UsageError> {
    let everywhere = ttl.unwrap_or(database::types::mcp::McpTokenTtl::DEFAULT);
    match (scope, project) {
        (database::types::mcp::McpTokenScope::Read, None) => {
            Ok(database::types::mcp::McpTokenGrant::Read { ttl: everywhere })
        },
        (database::types::mcp::McpTokenScope::Write, None) => {
            Ok(database::types::mcp::McpTokenGrant::Write { ttl: everywhere })
        },
        (
            database::types::mcp::McpTokenScope::Read | database::types::mcp::McpTokenScope::Write,
            Some(_),
        ) => Err(UsageError::InvalidMcpTokenArguments("--project goes only with --scope analyst")),
        (database::types::mcp::McpTokenScope::Analyst, None) => {
            Err(UsageError::InvalidMcpTokenArguments("--scope analyst needs a --project to read"))
        },
        (database::types::mcp::McpTokenScope::Analyst, Some(project)) => {
            let ttl = ttl
                .and_then(|ttl| database::types::mcp::AnalystTokenTtl::try_from(ttl).ok())
                .ok_or(UsageError::InvalidMcpTokenArguments(
                    "--scope analyst needs a --ttl in 1s..=24h (e.g. 30m, 4h)",
                ))?;
            Ok(database::types::mcp::McpTokenGrant::Analyst { project, ttl })
        },
    }
}

fn parse_mcp_token_revoke(args: &[&str]) -> Result<McpTokenCommand, UsageError> {
    let mut name: Option<database::types::mcp::McpTokenName> = None;
    let mut iter = args.iter();
    while let Some(&arg) = iter.next() {
        let flag = arg.split_once('=').map_or(arg, |(name, _)| name);
        if flag == "--name" {
            if name.is_some() {
                return Err(UsageError::InvalidMcpTokenArguments(
                    "duplicate --name flag for 'admin mcp-token revoke'",
                ));
            }
            let raw = next_mcp_flag_value(
                arg,
                &mut iter,
                "missing value for --name in 'admin mcp-token revoke'",
            )?;
            let parsed = raw.parse::<database::types::mcp::McpTokenName>().map_err(|_| {
                UsageError::InvalidMcpTokenArguments(
                    "invalid --name: use lowercase alphanumeric words joined by '.', '_' or '-' \
                     (at most 64 bytes)",
                )
            })?;
            name = Some(parsed);
        } else {
            return Err(UsageError::InvalidMcpTokenArguments(
                "unknown argument for 'admin mcp-token revoke'",
            ));
        }
    }
    let name = name.ok_or(UsageError::InvalidMcpTokenArguments(
        "missing required --name for 'admin mcp-token revoke'",
    ))?;
    Ok(McpTokenCommand::Revoke { name })
}

fn parse_analyst_name(args: &[&str]) -> Result<database::types::analyses::AnalystName, UsageError> {
    let raw = match args {
        ["--name", raw] => raw,
        [flag] => flag.strip_prefix("--name=").ok_or(UsageError::InvalidAnalystArguments(
            "expected --name <machine> for 'admin analyst'",
        ))?,
        _ => {
            return Err(UsageError::InvalidAnalystArguments(
                "expected --name <machine> for 'admin analyst'",
            ));
        },
    };
    raw.parse().map_err(|_| {
        UsageError::InvalidAnalystArguments(
            "invalid --name: expected lowercase letters, digits and single hyphens",
        )
    })
}

fn parse_analyst(args: &[&str]) -> Result<AnalystCommand, UsageError> {
    match args {
        [] => Err(UsageError::MissingAnalystSubcommand),
        ["create", rest @ ..] => Ok(AnalystCommand::Create { name: parse_analyst_name(rest)? }),
        ["list"] => Ok(AnalystCommand::List),
        ["list", _, ..] => {
            Err(UsageError::InvalidAnalystArguments("unexpected argument for 'admin analyst list'"))
        },
        ["revoke", rest @ ..] => Ok(AnalystCommand::Revoke { name: parse_analyst_name(rest)? }),
        [_, ..] => Err(UsageError::UnknownAnalystSubcommand),
    }
}

fn parse_mcp_token(args: &[&str]) -> Result<McpTokenCommand, UsageError> {
    match args {
        [] => Err(UsageError::MissingMcpTokenSubcommand),
        ["create", rest @ ..] => parse_mcp_token_create(rest),
        ["list"] => Ok(McpTokenCommand::List),
        ["list", _, ..] => Err(UsageError::InvalidMcpTokenArguments(
            "unexpected argument for 'admin mcp-token list'",
        )),
        ["revoke", rest @ ..] => parse_mcp_token_revoke(rest),
        [_, ..] => Err(UsageError::UnknownMcpTokenSubcommand),
    }
}

const TTL_TEXT_BYTES_MAX: usize = 32;

fn parse_ttl(raw: &str) -> Result<database::queries::ci_workers::PairingTokenTtl, &'static str> {
    if raw.is_empty() || raw.len() > TTL_TEXT_BYTES_MAX {
        return Err("--ttl must be a duration in 1s..=24h (e.g. 15m, 1h, 24h)");
    }
    let bytes = raw.as_bytes();
    let mut index = 0;
    let mut total_secs: u64 = 0;
    while index < bytes.len() {
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == start || index >= bytes.len() {
            return Err("--ttl must use s, m, or h units (e.g. 15m, 1h, 24h)");
        }
        let number: u64 = raw[start..index].parse().map_err(|_| "--ttl duration overflows")?;
        let unit_secs: u64 = match bytes[index] {
            b's' => 1,
            b'm' => 60,
            b'h' => 3_600,
            _ => return Err("--ttl must use s, m, or h units (e.g. 15m, 1h, 24h)"),
        };
        index += 1;
        let part = number.checked_mul(unit_secs).ok_or("--ttl duration overflows")?;
        total_secs = total_secs.checked_add(part).ok_or("--ttl duration overflows")?;
    }
    database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_secs(
        total_secs,
    ))
    .map_err(|_| "--ttl must be in 1s..=24h")
}

fn next_flag_value<'a>(flag: &'a str, rest: &'a [&'a str], index: &mut usize) -> Option<&'a str> {
    assert!(*index < rest.len());
    if let Some(value) = flag.split_once('=').map(|(_, value)| value) {
        return Some(value);
    }
    let value = rest.get(*index + 1).copied()?;
    *index += 1;
    Some(value)
}

fn parse_pairing_token_create(args: &[&str]) -> Result<PairingTokenCreateArgs, UsageError> {
    let mut machine: Option<&str> = None;
    let mut ttl_raw: Option<&str> = None;
    let mut labels_raw: Vec<String> = Vec::new();
    let mut code_rule = CodeRuleFlags::default();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        if arg == "--machine" || arg.starts_with("--machine=") {
            if machine.is_some() {
                return Err(UsageError::InvalidPairingTokenArgs("--machine specified twice"));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidPairingTokenArgs("--machine requires a value"))?;
            machine = Some(value);
        } else if arg == "--ttl" || arg.starts_with("--ttl=") {
            if ttl_raw.is_some() {
                return Err(UsageError::InvalidPairingTokenArgs("--ttl specified twice"));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidPairingTokenArgs("--ttl requires a value"))?;
            ttl_raw = Some(value);
        } else if arg == "--label" || arg.starts_with("--label=") {
            if labels_raw.len() >= database::types::ci::LABELS_COUNT_MAX {
                return Err(UsageError::InvalidPairingTokenArgs(
                    "--label must be valid unique labels, at most 32 entries",
                ));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidPairingTokenArgs("--label requires a value"))?;
            labels_raw.push(value.to_owned());
        } else if CodeRuleFlags::owns(arg) {
            code_rule.take(arg, args, &mut index).map_err(UsageError::InvalidPairingTokenArgs)?;
        } else {
            return Err(UsageError::InvalidPairingTokenArgs("unknown flag or positional argument"));
        }
        index += 1;
    }
    let machine_raw =
        machine.ok_or(UsageError::InvalidPairingTokenArgs("--machine <name> is required"))?;
    let machine = database::types::WorkerName::try_from(machine_raw.to_owned()).map_err(|_| {
        UsageError::InvalidPairingTokenArgs(
            "--machine must be lowercase alphanumeric words joined by '-', at most 64 bytes",
        )
    })?;
    let ttl = match ttl_raw {
        Some(raw) => parse_ttl(raw).map_err(UsageError::InvalidPairingTokenArgs)?,
        None => database::queries::ci_workers::PairingTokenTtl::try_new(
            features::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
        )
        .unwrap_or_else(|_| unreachable!("default pairing token TTL is valid")),
    };
    let labels = database::types::ci::Labels::parse(labels_raw).map_err(|_| {
        UsageError::InvalidPairingTokenArgs(
            "--label must be valid unique labels, at most 32 entries",
        )
    })?;
    let code_rule =
        code_rule.finish().map_err(UsageError::InvalidPairingTokenArgs)?.unwrap_or_default();
    Ok(PairingTokenCreateArgs { machine, ttl, labels, code_rule })
}

#[derive(Default)]
struct CodeRuleFlags {
    accept: Option<database::types::ci::CodeRule>,
    projects: Vec<String>,
}

impl CodeRuleFlags {
    fn owns(arg: &str) -> bool {
        arg == "--accept"
            || arg.starts_with("--accept=")
            || arg == "--accept-project"
            || arg.starts_with("--accept-project=")
    }

    fn take<'a>(
        &mut self,
        arg: &'a str,
        args: &[&'a str],
        index: &mut usize,
    ) -> Result<(), &'static str> {
        assert!(Self::owns(arg));
        if arg.starts_with("--accept-project") {
            let value =
                next_flag_value(arg, args, index).ok_or("--accept-project requires a value")?;
            if self.projects.len() >= database::types::ci::CODE_PROJECTS_COUNT_MAX {
                return Err("--accept-project can be given at most 64 times");
            }
            self.projects.push(value.to_owned());
            return Ok(());
        }
        if self.accept.is_some() {
            return Err("--accept specified twice");
        }
        let value = next_flag_value(arg, args, index).ok_or("--accept requires a value")?;
        self.accept = Some(match value {
            "any-run" => database::types::ci::CodeRule::AnyRun,
            "person-pushed" => database::types::ci::CodeRule::PersonPushed,
            "nothing" => database::types::ci::CodeRule::default(),
            _ => return Err("--accept must be any-run, person-pushed, or nothing"),
        });
        Ok(())
    }

    fn finish(self) -> Result<Option<database::types::ci::CodeRule>, &'static str> {
        if self.projects.is_empty() {
            return Ok(self.accept);
        }
        if self.accept.is_some() {
            return Err("--accept and --accept-project cannot be combined");
        }
        database::types::ci::CodeProjects::parse(self.projects)
            .map(|projects| Some(database::types::ci::CodeRule::NamedProjects(projects)))
            .map_err(|_| "--accept-project must be valid unique project slugs")
    }
}

fn parse_worker_revoke(args: &[&str]) -> Result<database::types::WorkerName, UsageError> {
    let mut machine: Option<&str> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        if arg == "--machine" || arg.starts_with("--machine=") {
            if machine.is_some() {
                return Err(UsageError::InvalidWorkerArgs("--machine specified twice"));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidWorkerArgs("--machine requires a value"))?;
            machine = Some(value);
        } else {
            return Err(UsageError::InvalidWorkerArgs("unknown flag or positional argument"));
        }
        index += 1;
    }
    let machine_raw =
        machine.ok_or(UsageError::InvalidWorkerArgs("--machine <name> is required"))?;
    database::types::WorkerName::try_from(machine_raw.to_owned()).map_err(|_| {
        UsageError::InvalidWorkerArgs(
            "--machine must be lowercase alphanumeric words joined by '-', at most 64 bytes",
        )
    })
}

fn parse_worker_update(args: &[&str]) -> Result<WorkerUpdateArgs, UsageError> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum BudgetModeFlag {
        Budget,
        FixedSlots,
        ClearBudget,
    }
    let mut machine: Option<&str> = None;
    let mut paused: Option<bool> = None;
    let mut drain: Option<bool> = None;
    let mut fallback: Option<bool> = None;
    let mut max_concurrency: Option<database::types::ci::MaxConcurrency> = None;
    let mut budget_cores_millicores: Option<u32> = None;
    let mut budget_memory_mib: Option<u32> = None;
    let mut budget_max_jobs: Option<u16> = None;
    let mut budget_memory_floor_mib: Option<u32> = None;
    let mut mode_flag: Option<BudgetModeFlag> = None;
    let mut labels_raw: Vec<String> = Vec::new();
    let mut code_rule = CodeRuleFlags::default();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        if arg == "--machine" || arg.starts_with("--machine=") {
            if machine.is_some() {
                return Err(UsageError::InvalidWorkerArgs("--machine specified twice"));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidWorkerArgs("--machine requires a value"))?;
            machine = Some(value);
        } else if arg == "--pause" {
            if paused == Some(true) {
                return Err(UsageError::InvalidWorkerArgs("--pause specified twice"));
            }
            if paused == Some(false) {
                return Err(UsageError::InvalidWorkerArgs(
                    "--pause and --resume cannot be combined",
                ));
            }
            paused = Some(true);
        } else if arg == "--resume" {
            if paused == Some(false) {
                return Err(UsageError::InvalidWorkerArgs("--resume specified twice"));
            }
            if paused == Some(true) {
                return Err(UsageError::InvalidWorkerArgs(
                    "--pause and --resume cannot be combined",
                ));
            }
            paused = Some(false);
        } else if arg == "--drain" {
            if drain.is_some() {
                return Err(UsageError::InvalidWorkerArgs("--drain specified twice"));
            }
            drain = Some(true);
        } else if arg == "--fallback" {
            if fallback == Some(true) {
                return Err(UsageError::InvalidWorkerArgs("--fallback specified twice"));
            }
            if fallback == Some(false) {
                return Err(UsageError::InvalidWorkerArgs(
                    "--fallback and --no-fallback cannot be combined",
                ));
            }
            fallback = Some(true);
        } else if arg == "--no-fallback" {
            if fallback == Some(false) {
                return Err(UsageError::InvalidWorkerArgs("--no-fallback specified twice"));
            }
            if fallback == Some(true) {
                return Err(UsageError::InvalidWorkerArgs(
                    "--fallback and --no-fallback cannot be combined",
                ));
            }
            fallback = Some(false);
        } else if arg == "--max-concurrency" || arg.starts_with("--max-concurrency=") {
            if max_concurrency.is_some() {
                return Err(UsageError::InvalidWorkerArgs("--max-concurrency specified twice"));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidWorkerArgs("--max-concurrency requires a value"))?;
            let slots = value
                .parse::<i16>()
                .ok()
                .and_then(|n| database::types::ci::MaxConcurrency::try_new(n).ok())
                .ok_or(UsageError::InvalidWorkerArgs(
                    "--max-concurrency must be an integer in 1..=256",
                ))?;
            max_concurrency = Some(slots);
        } else if arg == "--budget-cores-millicores"
            || arg.starts_with("--budget-cores-millicores=")
        {
            if budget_cores_millicores.is_some() {
                return Err(UsageError::InvalidWorkerArgs(
                    "--budget-cores-millicores specified twice",
                ));
            }
            let value = next_flag_value(arg, args, &mut index).ok_or(
                UsageError::InvalidWorkerArgs("--budget-cores-millicores requires a value"),
            )?;
            let millicores = value.parse::<u32>().map_err(|_| {
                UsageError::InvalidWorkerArgs(
                    "--budget-cores-millicores must be an integer in 1000..=256000",
                )
            })?;
            budget_cores_millicores = Some(millicores);
        } else if arg == "--budget-memory-mib" || arg.starts_with("--budget-memory-mib=") {
            if budget_memory_mib.is_some() {
                return Err(UsageError::InvalidWorkerArgs("--budget-memory-mib specified twice"));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidWorkerArgs("--budget-memory-mib requires a value"))?;
            let memory_mib = value.parse::<u32>().map_err(|_| {
                UsageError::InvalidWorkerArgs(
                    "--budget-memory-mib must be an integer in 256..=16777216",
                )
            })?;
            budget_memory_mib = Some(memory_mib);
        } else if arg == "--budget-max-jobs" || arg.starts_with("--budget-max-jobs=") {
            if budget_max_jobs.is_some() {
                return Err(UsageError::InvalidWorkerArgs("--budget-max-jobs specified twice"));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidWorkerArgs("--budget-max-jobs requires a value"))?;
            let max_jobs = value.parse::<u16>().map_err(|_| {
                UsageError::InvalidWorkerArgs("--budget-max-jobs must be an integer in 1..=32")
            })?;
            budget_max_jobs = Some(max_jobs);
        } else if arg == "--budget-memory-floor-mib"
            || arg.starts_with("--budget-memory-floor-mib=")
        {
            if budget_memory_floor_mib.is_some() {
                return Err(UsageError::InvalidWorkerArgs(
                    "--budget-memory-floor-mib specified twice",
                ));
            }
            let value = next_flag_value(arg, args, &mut index).ok_or(
                UsageError::InvalidWorkerArgs("--budget-memory-floor-mib requires a value"),
            )?;
            let floor_mib = value.parse::<u32>().map_err(|_| {
                UsageError::InvalidWorkerArgs(
                    "--budget-memory-floor-mib must be an integer in 256..=16777216",
                )
            })?;
            budget_memory_floor_mib = Some(floor_mib);
        } else if arg == "--budget" || arg == "--fixed-slots" || arg == "--clear-budget" {
            let flag = match arg {
                "--budget" => BudgetModeFlag::Budget,
                "--fixed-slots" => BudgetModeFlag::FixedSlots,
                _ => BudgetModeFlag::ClearBudget,
            };
            if mode_flag.is_some() {
                return Err(UsageError::InvalidWorkerArgs(
                    "--budget, --fixed-slots, and --clear-budget cannot be combined",
                ));
            }
            mode_flag = Some(flag);
        } else if arg == "--label" || arg.starts_with("--label=") {
            if labels_raw.len() >= database::types::ci::LABELS_COUNT_MAX {
                return Err(UsageError::InvalidWorkerArgs(
                    "--label must be valid unique labels, at most 32 entries",
                ));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidWorkerArgs("--label requires a value"))?;
            labels_raw.push(value.to_owned());
        } else if CodeRuleFlags::owns(arg) {
            code_rule.take(arg, args, &mut index).map_err(UsageError::InvalidWorkerArgs)?;
        } else {
            return Err(UsageError::InvalidWorkerArgs("unknown flag or positional argument"));
        }
        index += 1;
    }
    let machine_raw =
        machine.ok_or(UsageError::InvalidWorkerArgs("--machine <name> is required"))?;
    let machine = database::types::WorkerName::try_from(machine_raw).map_err(|_| {
        UsageError::InvalidWorkerArgs(
            "--machine must be lowercase alphanumeric words joined by '-', at most 64 bytes",
        )
    })?;
    let labels = if labels_raw.is_empty() {
        None
    } else {
        Some(database::types::ci::Labels::parse(labels_raw).map_err(|_| {
            UsageError::InvalidWorkerArgs("--label must be valid unique labels, at most 32 entries")
        })?)
    };
    let code_rule = code_rule.finish().map_err(UsageError::InvalidWorkerArgs)?;
    let any_budget_param = budget_cores_millicores.is_some()
        || budget_memory_mib.is_some()
        || budget_max_jobs.is_some()
        || budget_memory_floor_mib.is_some();
    let scheduling = if any_budget_param {
        if mode_flag == Some(BudgetModeFlag::ClearBudget) {
            return Err(UsageError::InvalidWorkerArgs(
                "--clear-budget cannot be combined with budget dimensions",
            ));
        }
        let (Some(cores), Some(memory)) = (budget_cores_millicores, budget_memory_mib) else {
            return Err(UsageError::InvalidWorkerArgs(
                "--budget-cores-millicores and --budget-memory-mib must be set together",
            ));
        };
        let budget = database::queries::ci_workers::WorkerBudget::try_from_raw(
            cores,
            memory,
            budget_max_jobs,
            budget_memory_floor_mib,
        )
        .map_err(|_| {
            UsageError::InvalidWorkerArgs(
                "budget values out of range (cores 1000..=256000, memory 256..=16777216, \
                 max_jobs 1..=32, floor 256..=16777216)",
            )
        })?;
        let enable = match mode_flag {
            Some(BudgetModeFlag::FixedSlots) => Some(false),
            Some(BudgetModeFlag::Budget) | None => Some(true),
            Some(BudgetModeFlag::ClearBudget) => {
                unreachable!("ClearBudget with budget dimensions rejected above")
            },
        };
        database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget { budget, enable }
    } else {
        match mode_flag {
            Some(BudgetModeFlag::Budget) => {
                database::queries::ci_workers::WorkerSchedulingUpdate::EnableBudget
            },
            Some(BudgetModeFlag::FixedSlots) => {
                database::queries::ci_workers::WorkerSchedulingUpdate::SwitchToFixedSlots
            },
            Some(BudgetModeFlag::ClearBudget) => {
                database::queries::ci_workers::WorkerSchedulingUpdate::ClearBudget
            },
            None => database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
        }
    };
    if paused.is_none()
        && drain.is_none()
        && fallback.is_none()
        && max_concurrency.is_none()
        && labels.is_none()
        && code_rule.is_none()
        && scheduling == database::queries::ci_workers::WorkerSchedulingUpdate::Keep
    {
        return Err(UsageError::InvalidWorkerArgs(
            "at least one of --pause, --resume, --drain, --fallback, --no-fallback, \
             --max-concurrency, --budget, --fixed-slots, --clear-budget, --label, --accept, \
             or --accept-project is required",
        ));
    }
    Ok(WorkerUpdateArgs {
        machine,
        patch: database::queries::ci_workers::WorkerUpdate {
            paused,
            max_concurrency,
            labels,
            drain,
            fallback,
            code_rule,
            scheduling,
        },
    })
}

fn parse_insight_create(args: &[&str]) -> Result<InsightCreateArgs, UsageError> {
    let mut project_raw: Option<&str> = None;
    let mut metric_raw: Option<&str> = None;
    let mut scope_raw: Option<&str> = None;
    let mut issue_raw: Option<&str> = None;
    let mut title_raw: Option<&str> = None;
    let mut action_raw: Option<&str> = None;
    let mut baseline_days_raw: Option<&str> = None;
    let mut window_days_raw: Option<&str> = None;
    let mut min_runs_raw: Option<&str> = None;
    let mut threshold_raw: Option<&str> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        let flag = arg.split_once('=').map_or(arg, |(name, _)| name);
        let target_slot: &mut Option<&str> = match flag {
            "--project" => &mut project_raw,
            "--metric" => &mut metric_raw,
            "--scope" => &mut scope_raw,
            "--issue" => &mut issue_raw,
            "--title" => &mut title_raw,
            "--action" => &mut action_raw,
            "--baseline-days" => &mut baseline_days_raw,
            "--window-days" => &mut window_days_raw,
            "--min-runs" => &mut min_runs_raw,
            "--threshold" => &mut threshold_raw,
            _ => return Err(UsageError::InvalidInsightArgs("unknown flag or positional argument")),
        };
        if target_slot.is_some() {
            return Err(UsageError::InvalidInsightArgs("duplicate flag"));
        }
        let value = next_flag_value(arg, args, &mut index)
            .ok_or(UsageError::InvalidInsightArgs("flag requires a value"))?;
        *target_slot = Some(value);
        index += 1;
    }
    let project = project_raw
        .ok_or(UsageError::InvalidInsightArgs("--project <slug> is required"))
        .and_then(|raw| {
            database::types::ProjectSlug::try_from(raw).map_err(|_| {
                UsageError::InvalidInsightArgs(
                    "--project must be lowercase alphanumeric words joined by '-'",
                )
            })
        })?;
    let metric = metric_raw
        .ok_or(UsageError::InvalidInsightArgs("--metric <metric> is required"))
        .and_then(|raw| {
            raw.parse::<database::types::insights::InsightMetric>().map_err(|_| {
                UsageError::InvalidInsightArgs(
                    "--metric must be one of run_duration_p50, run_duration_p95, \
                     job_duration_p50, job_duration_p95, queue_wait_p50, queue_wait_p95, \
                     worker_utilisation, failure_rate, infra_failure_rate, code_failure_rate, \
                     flaky_rate, mutation_cluster_survivors",
                )
            })
        })?;
    let scope = scope_raw
        .ok_or(UsageError::InvalidInsightArgs("--scope <scope> is required"))
        .and_then(|raw| {
            raw.parse::<database::types::insights::InsightScope>().map_err(|_| {
                UsageError::InvalidInsightArgs(
                    "--scope must be 'project', 'check:<name>', or 'machine:<name>'",
                )
            })
        })?;
    let target = database::types::insights::InsightTarget::try_new(metric, scope)
        .map_err(|_| UsageError::InvalidInsightArgs("--metric and --scope are not compatible"))?;
    let issue = match issue_raw {
        Some(raw) => {
            let trimmed = raw.strip_prefix('#').unwrap_or(raw);
            let parsed_i32: i32 = trimmed
                .parse()
                .map_err(|_| UsageError::InvalidInsightArgs("--issue must be a positive number"))?;
            let positive = database::types::PositiveInteger::try_from(parsed_i32)
                .map_err(|_| UsageError::InvalidInsightArgs("--issue must be a positive number"))?;
            Some(positive)
        },
        None => None,
    };
    let default_title = format!("Track {} on {}", target.metric(), target.scope());
    let title_text = title_raw.unwrap_or(&default_title);
    let title = database::types::insights::InsightTitle::parse(title_text.to_owned())
        .map_err(|_| UsageError::InvalidInsightArgs("--title must be 1..=200 printable bytes"))?;
    let default_action = format!("Improve {} for {}", target.metric(), target.scope());
    let action_text = action_raw.unwrap_or(&default_action);
    let action = database::types::insights::InsightAction::parse(action_text.to_owned())
        .map_err(|_| UsageError::InvalidInsightArgs("--action must be 1..=1024 printable bytes"))?;
    let baseline_days = match baseline_days_raw {
        Some(raw) => {
            let parsed: u16 = raw.parse().map_err(|_| {
                UsageError::InvalidInsightArgs("--baseline-days must be an integer in 1..=365")
            })?;
            features::insights::BaselineDays::try_new(parsed).map_err(|_| {
                UsageError::InvalidInsightArgs("--baseline-days must be an integer in 1..=365")
            })?
        },
        None => features::insights::BaselineDays::DEFAULT,
    };
    let reflect_window_days = match window_days_raw {
        Some(raw) => {
            let parsed: i16 = raw.parse().map_err(|_| {
                UsageError::InvalidInsightArgs("--window-days must be an integer in 1..=365")
            })?;
            database::types::insights::ReflectWindowDays::try_new(parsed).map_err(|_| {
                UsageError::InvalidInsightArgs("--window-days must be an integer in 1..=365")
            })?
        },
        None => database::types::insights::ReflectWindowDays::default_days(),
    };
    let reflect_min_runs = match min_runs_raw {
        Some(raw) => {
            let parsed: i32 = raw.parse().map_err(|_| {
                UsageError::InvalidInsightArgs("--min-runs must be an integer in 1..=100000")
            })?;
            database::types::insights::ReflectMinRuns::try_new(parsed).map_err(|_| {
                UsageError::InvalidInsightArgs("--min-runs must be an integer in 1..=100000")
            })?
        },
        None => database::types::insights::ReflectMinRuns::default_runs(),
    };
    let threshold_ratio = match threshold_raw {
        Some(raw) => {
            let parsed: f64 = raw.parse().map_err(|_| {
                UsageError::InvalidInsightArgs("--threshold must be a number in (0.0, 1.0]")
            })?;
            database::types::insights::ThresholdRatio::try_new(parsed).map_err(|_| {
                UsageError::InvalidInsightArgs("--threshold must be a number in (0.0, 1.0]")
            })?
        },
        None => database::types::insights::ThresholdRatio::DEFAULT,
    };
    Ok(InsightCreateArgs {
        project,
        target,
        title,
        action,
        issue,
        baseline_days,
        threshold_ratio,
        reflect_window_days,
        reflect_min_runs,
    })
}

fn parse_insight_list(args: &[&str]) -> Result<Option<database::types::ProjectSlug>, UsageError> {
    let mut project_raw: Option<&str> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index];
        if arg == "--project" || arg.starts_with("--project=") {
            if project_raw.is_some() {
                return Err(UsageError::InvalidInsightArgs("--project specified twice"));
            }
            let value = next_flag_value(arg, args, &mut index)
                .ok_or(UsageError::InvalidInsightArgs("--project requires a value"))?;
            project_raw = Some(value);
        } else {
            return Err(UsageError::InvalidInsightArgs("unknown flag or positional argument"));
        }
        index += 1;
    }
    match project_raw {
        Some(raw) => database::types::ProjectSlug::try_from(raw).map(Some).map_err(|_| {
            UsageError::InvalidInsightArgs(
                "--project must be lowercase alphanumeric words joined by '-'",
            )
        }),
        None => Ok(None),
    }
}

fn parse_insight(args: &[&str]) -> Result<InsightCommand, UsageError> {
    match args {
        [] => Err(UsageError::MissingInsightSubcommand),
        ["create", rest @ ..] => Ok(InsightCommand::Create(parse_insight_create(rest)?)),
        ["list", rest @ ..] => Ok(InsightCommand::List { project: parse_insight_list(rest)? }),
        [_, ..] => Err(UsageError::UnknownInsightSubcommand),
    }
}

fn parse_cache_import(args: &[&str]) -> Result<CacheCommand, UsageError> {
    let Some((&raw_cache, rest)) = args.split_first() else {
        return Err(UsageError::InvalidCacheArgs("usage: admin cache import <cache> <path>..."));
    };
    if rest.is_empty() {
        return Err(UsageError::InvalidCacheArgs(
            "at least one store path is required for 'admin cache import'",
        ));
    }
    if rest.len() > garimpo::cache::import::IMPORT_INPUT_PATHS_MAX {
        return Err(UsageError::InvalidCacheArgs(
            "too many paths for 'admin cache import' (at most 256)",
        ));
    }
    let cache = database::types::nix_cache::NixCacheName::parse(raw_cache).map_err(|_| {
        UsageError::InvalidCacheArgs(
            "invalid cache name: use lowercase alphanumeric words joined by '.', '_' or '-' \
             (at most 64 bytes)",
        )
    })?;
    let mut paths = Vec::with_capacity(rest.len());
    for &path in rest {
        if path.is_empty() || path.contains('\0') {
            return Err(UsageError::InvalidCacheArgs("store path must be non-empty without NUL"));
        }
        paths.push(path.to_owned());
    }
    Ok(CacheCommand::Import { cache, paths })
}

fn parse_cache_public_key(args: &[&str]) -> Result<CacheCommand, UsageError> {
    let [raw_cache] = args else {
        return Err(UsageError::InvalidCacheArgs("usage: admin cache public-key <cache>"));
    };
    let cache = database::types::nix_cache::NixCacheName::parse(*raw_cache).map_err(|_| {
        UsageError::InvalidCacheArgs(
            "invalid cache name: use lowercase alphanumeric words joined by '.', '_' or '-' \
             (at most 64 bytes)",
        )
    })?;
    Ok(CacheCommand::PublicKey { cache })
}

fn parse_cache_upstream(args: &[&str]) -> Result<CacheCommand, UsageError> {
    let [raw_cache, keys @ ..] = args else {
        return Err(UsageError::InvalidCacheArgs(
            "usage: admin cache upstream <cache> [--none | <public-key>...]",
        ));
    };
    let cache = database::types::nix_cache::NixCacheName::parse(*raw_cache).map_err(|_| {
        UsageError::InvalidCacheArgs(
            "invalid cache name: use lowercase alphanumeric words joined by '.', '_' or '-' \
             (at most 64 bytes)",
        )
    })?;
    let replace = match keys {
        [] => None,
        ["--none"] => Some(database::types::nix_cache::NixUpstreamKeys::empty()),
        keys => {
            Some(database::types::nix_cache::NixUpstreamKeys::parse(keys.iter().copied()).map_err(
                |_| {
                    UsageError::InvalidCacheArgs(
                        "upstream keys must be at most 8 <name>:<base64 Ed25519 key> with \
                         distinct names",
                    )
                },
            )?)
        },
    };
    if let Some(keys) = &replace
        && keys.as_slice().iter().any(|key| key.name() == cache.as_str())
    {
        return Err(UsageError::InvalidCacheArgs("a cache cannot be its own upstream"));
    }
    Ok(CacheCommand::Upstream { cache, replace })
}

fn parse_cache_machine(args: &[&str]) -> Result<CacheCommand, UsageError> {
    let parse_name = |name: &str| {
        name.parse::<database::types::WorkerName>()
            .map_err(|_| UsageError::InvalidCacheArgs("invalid machine name"))
    };
    let command = match args {
        ["add", name, key] => CacheMachineCommand::Add {
            name: parse_name(name)?,
            key: database::types::nix_cache::NixMachineKey::parse(*key).map_err(|_| {
                UsageError::InvalidCacheArgs(
                    "a machine's key must be one <name>:<base64 Ed25519 key>",
                )
            })?,
        },
        ["list"] => CacheMachineCommand::List,
        ["revoke", name] => CacheMachineCommand::Revoke { name: parse_name(name)? },
        _ => {
            return Err(UsageError::InvalidCacheArgs(
                "usage: admin cache machine add <name> <public-key> | list | revoke <name>",
            ));
        },
    };
    Ok(CacheCommand::Machine(command))
}

const PAUSE_REASON_DEFAULT: &str = "paused from the command line";

fn parse_admin_sentinel(args: &[&str]) -> Result<AdminSentinelCommand, UsageError> {
    let refused = UsageError::InvalidAdminSentinelArguments;
    let pause = |reason: &str| {
        let reason = reason.trim();
        let fits = reason.chars().count()
            <= features::sentinel::suggestions::PAUSE_REASON_CHARS_MAX
            && !reason.chars().any(char::is_control);
        database::types::NonEmptyText::try_from(reason.to_owned())
            .ok()
            .filter(|_| fits)
            .map(|reason| AdminSentinelCommand::Pause { reason })
            .ok_or(refused("the reason must be 1 to 256 characters on one line"))
    };
    match args {
        ["status"] => Ok(AdminSentinelCommand::Status),
        ["pause"] => pause(PAUSE_REASON_DEFAULT),
        ["pause", "--reason", reason] => pause(reason),
        ["resume"] => Ok(AdminSentinelCommand::Resume),
        ["list"] => Ok(AdminSentinelCommand::List),
        ["file", fingerprint] => {
            database::types::sentinel::SentinelFingerprint::parse((*fingerprint).to_owned())
                .map(|fingerprint| AdminSentinelCommand::File { fingerprint })
                .map_err(|_| refused("a fingerprint is 16 lowercase hexadecimal digits"))
        },
        _ => Err(refused("expected status, pause, resume, list or file <fingerprint>")),
    }
}

impl Command {
    pub(crate) fn parse(
        arguments: impl IntoIterator<Item = std::ffi::OsString>,
    ) -> Result<Self, UsageError> {
        let arguments: Vec<std::ffi::OsString> = arguments.into_iter().collect();
        let mut words = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let word = argument.into_string().map_err(|_| UsageError::NonUtf8Argument)?;
            words.push(word);
        }
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match words.as_slice() {
            [] => Ok(Self::Serve),
            ["admin"] => Err(UsageError::MissingAdminSubcommand),
            ["admin", "mcp-token", rest @ ..] => {
                Ok(Self::Admin(AdminCommand::McpToken(parse_mcp_token(rest)?)))
            },
            ["admin", "analyst", rest @ ..] => {
                Ok(Self::Admin(AdminCommand::Analyst(parse_analyst(rest)?)))
            },
            ["admin", "loops", "apply"] => Ok(Self::Admin(AdminCommand::LoopsApply)),
            ["admin", "sentinel", rest @ ..] => {
                Ok(Self::Admin(AdminCommand::Sentinel(parse_admin_sentinel(rest)?)))
            },
            ["admin", "loops", ..] => Err(UsageError::InvalidLoopsArguments),
            ["admin", "pairing-token"] => Err(UsageError::MissingPairingTokenSubcommand),
            ["admin", "pairing-token", "create", rest @ ..] => {
                let args = parse_pairing_token_create(rest)?;
                Ok(Self::Admin(AdminCommand::PairingToken(PairingTokenCommand::Create(args))))
            },
            ["admin", "pairing-token", _, ..] => Err(UsageError::UnknownPairingTokenSubcommand),
            ["admin", "worker"] => Err(UsageError::MissingWorkerSubcommand),
            ["admin", "worker", "list"] => {
                Ok(Self::Admin(AdminCommand::Worker(WorkerCommand::List)))
            },
            ["admin", "worker", "list", _, ..] => {
                Err(UsageError::InvalidWorkerArgs("unexpected argument for 'admin worker list'"))
            },
            ["admin", "worker", "revoke", rest @ ..] => {
                let machine = parse_worker_revoke(rest)?;
                Ok(Self::Admin(AdminCommand::Worker(WorkerCommand::Revoke { machine })))
            },
            ["admin", "worker", "update", rest @ ..] => {
                let args = parse_worker_update(rest)?;
                Ok(Self::Admin(AdminCommand::Worker(WorkerCommand::Update(args))))
            },
            ["admin", "worker", _, ..] => Err(UsageError::UnknownWorkerSubcommand),
            ["admin", "insight", rest @ ..] => {
                Ok(Self::Admin(AdminCommand::Insight(parse_insight(rest)?)))
            },
            ["admin", "cache"] => Err(UsageError::MissingCacheSubcommand),
            ["admin", "cache", "import", rest @ ..] => {
                Ok(Self::Admin(AdminCommand::Cache(parse_cache_import(rest)?)))
            },
            ["admin", "cache", "public-key", rest @ ..] => {
                Ok(Self::Admin(AdminCommand::Cache(parse_cache_public_key(rest)?)))
            },
            ["admin", "cache", "upstream", rest @ ..] => {
                Ok(Self::Admin(AdminCommand::Cache(parse_cache_upstream(rest)?)))
            },
            ["admin", "cache", "machine", rest @ ..] => {
                Ok(Self::Admin(AdminCommand::Cache(parse_cache_machine(rest)?)))
            },
            ["admin", "cache", _, ..] => Err(UsageError::UnknownCacheSubcommand),
            ["admin", subcommand, rest @ ..] => {
                let (admin, email_cmd) = match *subcommand {
                    "create" => (AdminCommand::Create, EmailAdminCommand::Create),
                    "deactivate" => (AdminCommand::Deactivate, EmailAdminCommand::Deactivate),
                    "remove-passkeys" => {
                        (AdminCommand::RemovePasskeys, EmailAdminCommand::RemovePasskeys)
                    },
                    _ => return Err(UsageError::UnknownAdminSubcommand),
                };
                match rest {
                    [] => Ok(Self::Admin(admin)),
                    [_, ..] => Err(UsageError::UnexpectedAdminArgument(email_cmd)),
                }
            },
            ["sentinel"] => Err(UsageError::MissingSentinelSubcommand),
            ["sentinel", "sweep"] => Ok(Self::Sentinel(SentinelCommand::Sweep)),
            ["sentinel", "sweep", ..] => Err(UsageError::InvalidSentinelSweepArgs),
            ["sentinel", _, ..] => Err(UsageError::UnknownSentinelSubcommand),
            ["integrations", "check", directory] if !directory.starts_with('-') => {
                Ok(Self::Integrations(IntegrationsCommand {
                    directory: directory.into(),
                    scratch_url_file: None,
                }))
            },
            ["integrations", "test", directory, "--scratch-url-file", file]
                if !directory.starts_with('-') =>
            {
                Ok(Self::Integrations(IntegrationsCommand {
                    directory: directory.into(),
                    scratch_url_file: Some(file.into()),
                }))
            },
            ["integrations", ..] => Err(UsageError::InvalidIntegrationsArgs),
            [command, rest @ ..] => {
                let command = match *command {
                    "serve" => Self::Serve,
                    "--version" | "-V" | "version" => Self::Version,
                    "--help" | "-h" | "help" => Self::Help,
                    _ => return Err(UsageError::UnknownCommand),
                };
                match rest {
                    [] => Ok(command),
                    [_, ..] => Err(UsageError::UnexpectedArgument),
                }
            },
        }
    }
}

pub(crate) fn write_usage(out: &mut impl std::io::Write) -> std::io::Result<()> {
    writeln!(out, "{USAGE}")?;
    out.flush()
}

pub(crate) fn write_version(out: &mut impl std::io::Write) -> std::io::Result<()> {
    writeln!(out, "garimpo {VERSION}")?;
    out.flush()
}

fn read_sentinel_config(path: &std::path::Path) -> Result<sentinel::config::Config, String> {
    let named =
        |error: &dyn std::fmt::Display| format!("SENTINEL_CONFIG={}: {error}", path.display());
    let text = garimpo::files::read_bounded(path, sentinel::config::CONFIG_BYTES_MAX)
        .map_err(|error| named(&error))?;
    sentinel::config::parse(&text).map_err(|error| named(&error))
}

pub(crate) fn build_configured_sentinel(
    settings: &crate::environment::SentinelSettings,
    console_url: Option<&sentinel::config::ConsoleUrl>,
) -> Result<garimpo::sentinel::service::Configured, String> {
    let mut config = read_sentinel_config(&settings.config)?;
    if let Some(url) = console_url {
        config = config.with_console_url(url.clone());
    }
    let mut tls = garimpo::github::client::SharedTls::new(settings.ca_cert_file.as_deref());
    let grafana = garimpo::sentinel::http::Client::new_with_tls(
        settings.grafana_url.clone(),
        &mut tls,
        garimpo::sentinel::http::Token::read(&settings.grafana_token_file)
            .map_err(|error| format!("GRAFANA_TOKEN_FILE: {error}"))?,
        garimpo::sentinel::grafana::ACCEPT,
    )
    .map_err(|error| error.to_string())?;
    let github = garimpo::sentinel::http::Client::new_with_tls(
        settings.github_api.clone(),
        &mut tls,
        garimpo::sentinel::http::Token::read(&settings.github_token_file)
            .map_err(|error| format!("GITHUB_TOKEN_FILE: {error}"))?,
        garimpo::sentinel::github::ACCEPT,
    )
    .map_err(|error| error.to_string())?
    .with_header("x-github-api-version", garimpo::sentinel::github::API_VERSION);
    let (grafana, github) = (
        garimpo::sentinel::grafana::Grafana::new(grafana),
        garimpo::sentinel::github::GitHub::new(github),
    );
    let mcp = match &settings.mcp {
        Some(mcp_settings) => {
            let client = garimpo::sentinel::http::Client::new_with_tls(
                mcp_settings.url.clone(),
                &mut tls,
                garimpo::sentinel::http::Token::read(&mcp_settings.token_file)
                    .map_err(|error| format!("GARIMPO_MCP_TOKEN_FILE: {error}"))?,
                garimpo::sentinel::mcp::ACCEPT,
            )
            .map_err(|error| error.to_string())?;
            Some(garimpo::sentinel::mcp::Mcp::new(client))
        },
        None => None,
    };
    let model = match &settings.model {
        Some(model_settings) => {
            let token = garimpo::sentinel::http::Token::read(&model_settings.api_key_file)
                .map_err(|error| format!("MODEL_API_KEY_FILE: {error}"))?;
            let built = garimpo::sentinel::model::Model::build_with_tls(
                model_settings.api_url.clone(),
                &mut tls,
                token,
                model_settings.provider,
                model_settings.model.clone(),
            )
            .map_err(|error| error.to_string())?;
            Some(built)
        },
        None => None,
    };
    Ok(garimpo::sentinel::service::Configured::new(
        std::sync::Arc::new(config),
        grafana,
        github,
        settings.github_login.clone(),
        mcp,
        model,
    ))
}

pub(crate) async fn sentinel_sweep(
    settings: crate::environment::SentinelSettings,
) -> Result<std::process::ExitCode, String> {
    let config = read_sentinel_config(&settings.config)?;
    let mut tls = garimpo::github::client::SharedTls::new(settings.ca_cert_file.as_deref());
    let grafana = garimpo::sentinel::http::Client::new_with_tls(
        settings.grafana_url,
        &mut tls,
        garimpo::sentinel::http::Token::read(&settings.grafana_token_file)
            .map_err(|error| format!("GRAFANA_TOKEN_FILE: {error}"))?,
        garimpo::sentinel::grafana::ACCEPT,
    )
    .map_err(|error| error.to_string())?;
    let github = garimpo::sentinel::http::Client::new_with_tls(
        settings.github_api,
        &mut tls,
        garimpo::sentinel::http::Token::read(&settings.github_token_file)
            .map_err(|error| format!("GITHUB_TOKEN_FILE: {error}"))?,
        garimpo::sentinel::github::ACCEPT,
    )
    .map_err(|error| error.to_string())?
    .with_header("x-github-api-version", garimpo::sentinel::github::API_VERSION);
    let (grafana, github) = (
        garimpo::sentinel::grafana::Grafana::new(grafana),
        garimpo::sentinel::github::GitHub::new(github),
    );
    let mcp = match settings.mcp {
        Some(mcp_settings) => {
            let client = garimpo::sentinel::http::Client::new_with_tls(
                mcp_settings.url,
                &mut tls,
                garimpo::sentinel::http::Token::read(&mcp_settings.token_file)
                    .map_err(|error| format!("GARIMPO_MCP_TOKEN_FILE: {error}"))?,
                garimpo::sentinel::mcp::ACCEPT,
            )
            .map_err(|error| error.to_string())?;
            Some(garimpo::sentinel::mcp::Mcp::new(client))
        },
        None => None,
    };
    let state_file = settings.model.as_ref().and_then(|model| model.state_file.clone());
    let model = match settings.model {
        Some(model_settings) => {
            let token = garimpo::sentinel::http::Token::read(&model_settings.api_key_file)
                .map_err(|error| format!("MODEL_API_KEY_FILE: {error}"))?;
            let built = garimpo::sentinel::model::Model::build_with_tls(
                model_settings.api_url,
                &mut tls,
                token,
                model_settings.provider,
                model_settings.model,
            )
            .map_err(|error| error.to_string())?;
            Some(built)
        },
        None => None,
    };
    #[expect(
        clippy::disallowed_methods,
        reason = "the CLI sweep takes one timestamp for all probes"
    )]
    let now = time::OffsetDateTime::now_utc();
    let mut budget =
        load_model_budget(state_file.as_deref(), config.policy().max_model_calls_per_day(), now)?;
    let used_before = budget.used(now);
    let database = if config.test_probes().is_empty() {
        None
    } else {
        let url = crate::environment::SentinelSettings::database_url()?;
        Some(database_runtime::Database::build(url.expose(), crate::databases::COMMAND))
    };
    let pool = database.as_ref().map(|(db, _)| db.pool());
    let clients = garimpo::sentinel::sweep::Clients {
        pool: pool.as_ref(),
        grafana: &grafana,
        github: &github,
        login: settings.github_login.as_deref(),
        mcp: mcp.as_ref(),
        model: model.as_ref(),
    };
    let mut out = std::io::stdout();
    let sweep_result = Box::pin(database::within(
        database::Budget::of(1),
        garimpo::sentinel::sweep::sweep(&config, &clients, &mut budget, now, &mut out),
    ))
    .await
    .map_err(|error| format!("sentinel sweep: {error}"));
    if let Some((_, closer)) = database {
        closer.close();
    }
    if let Some(path) = state_file.as_deref()
        && budget.used(now) > used_before
        && let Err(save_error) = save_model_budget(path, &budget, now)
    {
        return match sweep_result {
            Ok(_) => Err(save_error),
            Err(sweep_error) => {
                Err(format!("{sweep_error}; also failed to persist model budget: {save_error}"))
            },
        };
    }
    let outcome = sweep_result?;
    std::io::Write::flush(&mut out)
        .map_err(|error| format!("sentinel sweep: flushing output: {error}"))?;
    if outcome.clean() {
        return Ok(std::process::ExitCode::SUCCESS);
    }
    Ok(std::process::ExitCode::FAILURE)
}

fn validate_state_file_path(path: &std::path::Path) -> Result<(&std::path::Path, &str), String> {
    let file_name = path.file_name().and_then(std::ffi::OsStr::to_str).ok_or_else(|| {
        format!("SENTINEL_MODEL_STATE_FILE={}: invalid file name", path.display())
    })?;
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    if !parent.is_dir() {
        return Err(format!(
            "SENTINEL_MODEL_STATE_FILE={}: parent directory {} does not exist",
            path.display(),
            parent.display()
        ));
    }
    Ok((parent, file_name))
}

fn load_model_budget(
    path: Option<&std::path::Path>,
    limit: u32,
    now: time::OffsetDateTime,
) -> Result<sentinel::explain::CallBudget, String> {
    let Some(path) = path else {
        return Ok(sentinel::explain::CallBudget::new(limit));
    };
    validate_state_file_path(path)?;
    let text = match garimpo::files::read_bounded(path, sentinel::explain::STATE_FILE_BYTES_MAX) {
        Ok(text) => text,
        Err(garimpo::files::ReadBoundedError::Io(ref error))
            if error.kind() == std::io::ErrorKind::NotFound =>
        {
            return Ok(sentinel::explain::CallBudget::new(limit));
        },
        Err(error) => {
            return Err(format!("SENTINEL_MODEL_STATE_FILE={}: {error}", path.display()));
        },
    };
    sentinel::explain::CallBudget::from_json(limit, &text, now)
        .map_err(|error| format!("SENTINEL_MODEL_STATE_FILE={}: {error}", path.display()))
}

const STATE_TEMP_ATTEMPTS_MAX: u32 = 8;

fn save_model_budget(
    path: &std::path::Path,
    budget: &sentinel::explain::CallBudget,
    now: time::OffsetDateTime,
) -> Result<(), String> {
    let (parent, file_name) = validate_state_file_path(path)?;
    let json = budget.to_json(now);
    let pid = std::process::id();
    let nanos = now.unix_timestamp_nanos();
    let mut created: Option<(std::path::PathBuf, std::fs::File)> = None;
    for attempt in 0..STATE_TEMP_ATTEMPTS_MAX {
        let candidate = parent.join(format!(".{file_name}.tmp.{pid}.{nanos}.{attempt}"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(file) => {
                created = Some((candidate, file));
                break;
            },
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
            Err(error) => {
                return Err(format!("SENTINEL_MODEL_STATE_FILE={}: {error}", path.display()));
            },
        }
    }
    let Some((temp, mut file)) = created else {
        return Err(format!(
            "SENTINEL_MODEL_STATE_FILE={}: could not allocate temporary state file",
            path.display()
        ));
    };
    if let Err(error) =
        std::io::Write::write_all(&mut file, json.as_bytes()).and_then(|()| file.sync_all())
    {
        drop(file);
        drop(std::fs::remove_file(&temp));
        return Err(format!("SENTINEL_MODEL_STATE_FILE={}: {error}", path.display()));
    }
    drop(file);
    if let Err(error) = std::fs::rename(&temp, path) {
        drop(std::fs::remove_file(&temp));
        return Err(format!("SENTINEL_MODEL_STATE_FILE={}: {error}", path.display()));
    }
    Ok(())
}

pub(crate) fn load_integrations(
    directory: &std::path::Path,
) -> Result<features::integrations::Configs, String> {
    let loaded = garimpo::integrations::load(directory).map_err(|errors| {
        let reasons: Vec<String> = errors.iter().map(ToString::to_string).collect();
        format!("INTEGRATIONS_DIR: {}", reasons.join("; "))
    })?;
    let configs =
        features::integrations::Configs::new(loaded.into_iter().map(|loaded| loaded.config))
            .map_err(|error| format!("INTEGRATIONS_DIR: {error}"))?;
    for config in configs.iter() {
        tracing::info!(
            project = config.project(),
            saved_queries = config.queries().len(),
            "integrations configured"
        );
    }
    Ok(configs)
}

const SCRATCH_URL_BYTES_MAX: usize = 4_096;

fn scratch_database(
    file: &std::path::Path,
) -> Result<tokio_postgres::Config, Box<dyn std::error::Error>> {
    let url = garimpo::files::read_bounded(file, SCRATCH_URL_BYTES_MAX)
        .map_err(|error| format!("{}: {error}", file.display()))?;
    let config =
        url.trim().parse().map_err(|_| format!("{}: isn't a Postgres URL", file.display()))?;
    Ok(config)
}

pub(crate) async fn integrations(
    command: IntegrationsCommand,
    out: &mut impl std::io::Write,
) -> Result<std::process::ExitCode, Box<dyn std::error::Error>> {
    let IntegrationsCommand { directory, scratch_url_file } = command;
    let scratch = scratch_url_file.as_deref().map(scratch_database).transpose()?;
    let loaded = match garimpo::integrations::load(&directory) {
        Ok(loaded) => loaded,
        Err(errors) => return Ok(not_valid(out, &errors)?),
    };
    if loaded.is_empty() {
        writeln!(out, "{}: no project's .toml file", directory.display())?;
        return Ok(std::process::ExitCode::FAILURE);
    }
    let mut failures = 0_usize;
    for garimpo::integrations::Loaded { config, .. } in &loaded {
        writeln!(out, "{}: {}", config.project(), config.reads())?;
        for line in integrations::statement::lines(config) {
            writeln!(out, "  {line}")?;
        }
        let fixtures = match garimpo::integrations::fixtures::load(&directory, config) {
            Ok(Some(fixtures)) => fixtures,
            Ok(None) => continue,
            Err(errors) => return Ok(not_valid(out, &errors)?),
        };
        let tested =
            garimpo::integrations::fixtures::run(config, &fixtures, scratch.as_ref()).await;
        for garimpo::integrations::fixtures::Tested { query, when, result } in &tested {
            match result {
                Ok(()) => writeln!(out, "  ok: {query}: {when}")?,
                Err(reason) => {
                    failures += 1;
                    writeln!(out, "  FAILED: {query}: {when}: {reason}")?;
                },
            }
        }
        let skipped = fixtures.cases().len() - tested.len();
        if skipped > 0 {
            writeln!(out, "  not run: {skipped} SQL cases, which 'integrations test' runs")?;
        }
    }
    out.flush()?;
    Ok(if failures == 0 {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    })
}

fn not_valid(
    out: &mut impl std::io::Write,
    errors: &[garimpo::integrations::LoadError],
) -> std::io::Result<std::process::ExitCode> {
    for error in errors {
        writeln!(out, "{error}")?;
    }
    out.flush()?;
    Ok(std::process::ExitCode::FAILURE)
}

async fn with_command_database<F>(
    database_url: crate::environment::Secret<database_runtime::Url>,
    run: F,
) -> Result<(), String>
where
    F: AsyncFnOnce(
        &database_runtime::Database,
        &database_runtime::Sessions,
        &mut std::io::StdoutLock<'static>,
    ) -> Result<(), String>,
{
    let (database, close_pool) =
        database_runtime::Database::build(database_url.expose(), crate::databases::COMMAND);
    let (sessions, close_sessions) = database_runtime::Sessions::new(database_url.expose());
    drop(database_url);
    let mut out = std::io::stdout().lock();
    let result = run(&database, &sessions, &mut out).await;
    close_pool.close();
    close_sessions.close();
    result
}

const LOCK_TIMEOUT_ATTEMPTS_MAX: u16 = 5;

async fn retry_lock_timeouts<T>(
    transaction: impl AsyncFn() -> Result<T, database::Error>,
) -> Result<T, database::Error> {
    database::within(database::Budget::of(LOCK_TIMEOUT_ATTEMPTS_MAX), async {
        for _ in 1..LOCK_TIMEOUT_ATTEMPTS_MAX {
            match transaction().await {
                Err(error) if error.is_lock_timeout() => {},
                ended => return ended,
            }
        }
        transaction().await
    })
    .await
}

async fn ensure_no_pending_migrations(sessions: &database_runtime::Sessions) -> Result<(), String> {
    let pending = sessions.pending_migrations().await.map_err(|error| error.to_string())?;
    if !pending.is_empty() {
        return Err(format!(
            "the database has migrations to run, which the service's boot runs: {}",
            pending.join(", ")
        ));
    }
    Ok(())
}

pub(crate) async fn admin_create(settings: crate::environment::Settings) -> Result<(), String> {
    let email =
        read_email(std::io::stdin().lock()).map_err(|error| format!("admin create: {error}"))?;
    let crate::environment::Settings { database_url, cipher, indexes, .. } = settings;
    let host = kernel_host()?;
    let hasher = password::Hasher::new(std::num::NonZeroU8::MIN);
    with_command_database(database_url, async |database, sessions, out| {
        create(database, sessions, &hasher, &cipher, &indexes, &email, &host, out).await
    })
    .await
}

pub(crate) async fn admin_deactivate(settings: crate::environment::Settings) -> Result<(), String> {
    let email = read_email(std::io::stdin().lock())
        .map_err(|error| format!("admin deactivate: {error}"))?;
    let crate::environment::Settings { database_url, indexes, .. } = settings;
    with_command_database(database_url, async |database, sessions, out| {
        deactivate(database, sessions, &indexes, &email, out).await
    })
    .await
}

async fn deactivate(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    indexes: &blind_index::Indexes,
    email: &features::admins::Email,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let outcome = database::within(
        database::Budget::of(1),
        features::admin_sessions::deactivate(&pool, indexes, email),
    )
    .await;
    match outcome.map_err(|error| format!("admin deactivate: {error}"))? {
        features::admin_sessions::DeactivateOutcome::Deactivated => {
            writeln!(out, "deactivated, and every session of the admin ended")
                .and_then(|()| out.flush())
                .map_err(|error| format!("the admin was deactivated, and it wasn't shown: {error}"))
        },
        features::admin_sessions::DeactivateOutcome::NotFound => {
            Err("admin deactivate: no admin has that email".to_owned())
        },
        features::admin_sessions::DeactivateOutcome::AlreadyDeactivated => {
            Err("admin deactivate: the admin of that email is deactivated already".to_owned())
        },
    }
}

pub(crate) async fn admin_remove_passkeys(
    settings: crate::environment::Settings,
) -> Result<(), String> {
    let email = read_email(std::io::stdin().lock())
        .map_err(|error| format!("admin remove-passkeys: {error}"))?;
    let crate::environment::Settings { database_url, indexes, .. } = settings;
    let host = kernel_host()?;
    with_command_database(database_url, async |database, sessions, out| {
        remove_passkeys(database, sessions, &indexes, &email, &host, out).await
    })
    .await
}

async fn remove_passkeys(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    indexes: &blind_index::Indexes,
    email: &features::admins::Email,
    host: &database::queries::admin_users::Host,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let outcome = database::within(
        database::Budget::of(1),
        features::admin_passkeys::remove_all(&pool, indexes, email, host),
    );
    match outcome.await.map_err(|error| format!("admin remove-passkeys: {error}"))? {
        features::admin_passkeys::RemoveAllOutcome::Removed(removed) => {
            writeln!(out, "removed {removed} passkeys, and the admin's session ended")
                .and_then(|()| out.flush())
                .map_err(|error| format!("the passkeys were removed, and it wasn't shown: {error}"))
        },
        features::admin_passkeys::RemoveAllOutcome::NotFound => {
            Err("admin remove-passkeys: no admin has that email".to_owned())
        },
        features::admin_passkeys::RemoveAllOutcome::Deactivated => {
            Err("admin remove-passkeys: the admin of that email is deactivated".to_owned())
        },
        features::admin_passkeys::RemoveAllOutcome::NoPasskey => {
            Err("admin remove-passkeys: the admin of that email has no live passkey".to_owned())
        },
    }
}

pub(crate) async fn admin_pairing_token_create(
    settings: crate::environment::Settings,
    args: PairingTokenCreateArgs,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, .. } = settings;
    with_command_database(database_url, async |database, sessions, out| {
        let mut err = std::io::stderr().lock();
        pairing_token_create(database, sessions, &args, out, &mut err).await
    })
    .await
}

async fn pairing_token_create(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    args: &PairingTokenCreateArgs,
    out: &mut impl std::io::Write,
    err: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let issued = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            &pool,
            &args.labels,
            &args.code_rule,
            Some(args.machine.clone()),
            args.ttl,
        ),
    )
    .await
    .map_err(|error| format!("admin pairing-token create: {error}"))?;
    let length = issued.token.len() + 1;
    let mut line = zeroize::Zeroizing::new(String::with_capacity(length));
    line.push_str(&issued.token);
    line.push('\n');
    assert_eq!(line.len(), length);
    assert_eq!(line.capacity(), length);
    let shown = out.write_all(line.as_bytes()).and_then(|()| out.flush());
    drop(line);
    shown
        .map_err(|error| format!("the pairing token was created, and it wasn't shown: {error}"))?;
    drop(writeln!(
        err,
        "pairing token #{} for {} expires at {}",
        *issued.id,
        args.machine.as_str(),
        issued.expires_at
    ));
    drop(err.flush());
    Ok(())
}

pub(crate) async fn admin_worker_list(
    settings: crate::environment::Settings,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, .. } = settings;
    with_command_database(database_url, async |database, sessions, out| {
        worker_list(database, sessions, out).await
    })
    .await
}

async fn worker_list(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let limit = std::num::NonZeroU16::new(features::ci_workers::LIST_LIMIT_MAX)
        .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX is positive"));
    let workers =
        database::within(database::Budget::of(1), features::ci_workers::list_workers(&pool, limit))
            .await
            .map_err(|error| format!("admin worker list: {error}"))?;
    for worker in workers {
        let role = if worker.fallback { "\tfallback" } else { "" };
        let owner = worker
            .owner_budget
            .map_or_else(String::new, |applies| format!("\t{} budget", applies.as_str()));
        let limit = worker.budget_limit.map_or_else(String::new, |limit| {
            format!("\tbudget limit {}", budget_limit_text(limit))
        });
        let daemon = worker.nix_daemon_memory.map_or_else(String::new, |daemon| {
            format!("\tNix daemon {}MiB, builds {}MiB", daemon.limit_mib(), daemon.room_mib())
        });
        writeln!(
            out,
            "{}\t{}\t{}\t{}/{}\t{}\taccepts {}{role}{owner}{limit}{daemon}",
            *worker.id,
            worker.name.as_str(),
            worker.lifecycle.status().as_str(),
            worker.target.os().as_str(),
            worker.target.arch().as_str(),
            worker.last_heartbeat_at,
            worker.code_rule,
        )
        .map_err(|error| format!("admin worker list: {error}"))?;
    }
    out.flush().map_err(|error| format!("admin worker list: {error}"))
}

fn budget_limit_text(limit: database::queries::ci_workers::WorkerBudgetLimit) -> String {
    format!("{}m/{}MiB", limit.cores_millicores_u32(), limit.memory_mib_u32())
}

pub(crate) async fn admin_worker_revoke(
    settings: crate::environment::Settings,
    machine: database::types::WorkerName,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, .. } = settings;
    with_command_database(database_url, async |database, sessions, out| {
        worker_revoke(database, sessions, &machine, out).await
    })
    .await
}

async fn worker_revoke(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    machine: &database::types::WorkerName,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let outcome = retry_lock_timeouts(async || {
        features::ci_workers::revoke_worker_by_name(&pool, machine).await
    })
    .await
    .map_err(|error| format!("admin worker revoke: {error}"))?;
    match outcome {
        database::queries::ci_workers::RevokeWorkerOutcome::Revoked(worker) => {
            writeln!(out, "revoked worker {} (id {})", worker.name.as_str(), *worker.id)
                .and_then(|()| out.flush())
                .map_err(|error| format!("the worker was revoked, and it wasn't shown: {error}"))
        },
        database::queries::ci_workers::RevokeWorkerOutcome::AlreadyRevoked => {
            Err("admin worker revoke: worker is already revoked".to_owned())
        },
        database::queries::ci_workers::RevokeWorkerOutcome::NotFound => {
            Err("admin worker revoke: no worker has that machine name".to_owned())
        },
    }
}

pub(crate) async fn admin_worker_update(
    settings: crate::environment::Settings,
    args: WorkerUpdateArgs,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, .. } = settings;
    with_command_database(database_url, async |database, sessions, out| {
        worker_update(database, sessions, &args, out).await
    })
    .await
}

async fn worker_update(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    args: &WorkerUpdateArgs,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let outcome = retry_lock_timeouts(async || {
        features::ci_workers::update_worker_by_name(&pool, &args.machine, &args.patch).await
    })
    .await
    .map_err(|error| format!("admin worker update: {error}"))?;
    match outcome {
        database::queries::ci_workers::UpdateWorkerOutcome::Updated(worker) => {
            let labels: Vec<&str> =
                worker.labels.as_slice().iter().map(database::types::ci::Label::as_str).collect();
            let scheduling = match *worker.scheduling {
                database::queries::ci_workers::WorkerScheduling::FixedSlots {
                    saved_budget: None,
                } => "fixed_slots".to_owned(),
                database::queries::ci_workers::WorkerScheduling::FixedSlots {
                    saved_budget: Some(budget),
                } => format!(
                    "fixed_slots(saved_budget={}m/{}MiB/max={}/floor={}MiB)",
                    budget.cores_millicores_u32(),
                    budget.memory_mib_u32(),
                    budget.max_jobs_u16(),
                    budget.memory_floor_mib_u32(),
                ),
                database::queries::ci_workers::WorkerScheduling::Budget { budget, .. } => format!(
                    "budget({}m/{}MiB/max={}/floor={}MiB)",
                    budget.cores_millicores_u32(),
                    budget.memory_mib_u32(),
                    budget.max_jobs_u16(),
                    budget.memory_floor_mib_u32(),
                ),
            };
            writeln!(
                out,
                "updated worker {} (id {}, status={}, paused={}, fallback={}, max_concurrency={}, \
                 scheduling={}, budget_limit={}, labels={}, accepts={})",
                worker.name.as_str(),
                *worker.id,
                worker.lifecycle.status().as_str(),
                worker.lifecycle.paused(),
                worker.fallback,
                worker.max_concurrency.get(),
                scheduling,
                worker.budget_limit.map_or_else(|| "undeclared".to_owned(), budget_limit_text),
                labels.join(","),
                worker.code_rule,
            )
            .and_then(|()| out.flush())
            .map_err(|error| format!("the worker was updated, and it wasn't shown: {error}"))
        },
        database::queries::ci_workers::UpdateWorkerOutcome::InvalidScheduling(reason) => {
            Err(format!("admin worker update: {reason}"))
        },
        database::queries::ci_workers::UpdateWorkerOutcome::Revoked => {
            Err("admin worker update: cannot update a revoked worker".to_owned())
        },
        database::queries::ci_workers::UpdateWorkerOutcome::NotFound => {
            Err("admin worker update: no worker has that machine name".to_owned())
        },
    }
}

pub(crate) async fn admin_insight(
    settings: crate::environment::Settings,
    command: InsightCommand,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, .. } = settings;
    with_command_database(database_url, async move |database, sessions, out| match command {
        InsightCommand::Create(args) => insight_create(database, sessions, &args, out).await,
        InsightCommand::List { project } => {
            insight_list(database, sessions, project.as_ref(), out).await
        },
    })
    .await
}

async fn insight_create(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    args: &InsightCreateArgs,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let input = features::insights::CreateInsightInput {
        project_slug: args.project.clone(),
        target: args.target.clone(),
        title: args.title.clone(),
        action: args.action.clone(),
        github_issue_number: args.issue,
        baseline_days: args.baseline_days,
        threshold_ratio: args.threshold_ratio,
        reflect_window_days: args.reflect_window_days,
        reflect_min_runs: args.reflect_min_runs,
    };
    let outcome = database::within(
        database::Budget::of(1),
        features::insights::create_insight_for_project(&pool, &input),
    )
    .await
    .map_err(|error| format!("admin insight create: {error}"))?;
    match outcome {
        features::insights::CreateInsightOutcome::Created(insight) => {
            let issue_text = match insight.lifecycle.github_issue_number() {
                Some(number) => format!("#{}", *number),
                None => "-".to_owned(),
            };
            writeln!(
                out,
                "created insight #{} ({}) metric={} scope={} baseline={:.4} samples={} issue={}",
                *insight.id,
                insight.lifecycle.state(),
                insight.target.metric(),
                insight.target.scope(),
                insight.baseline_value.get(),
                *insight.baseline_sample_count,
                issue_text,
            )
            .and_then(|()| out.flush())
            .map_err(|error| format!("the insight was created, and it wasn't shown: {error}"))
        },
        features::insights::CreateInsightOutcome::ProjectNotFound => {
            Err(format!("admin insight create: no project has slug '{}'", args.project.as_str()))
        },
    }
}

async fn insight_list(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    project: Option<&database::types::ProjectSlug>,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let limit = database::queries::insights::LIST_LIMIT_MAX_NZ;
    let insights = match project {
        Some(slug) => {
            let outcome = database::within(
                database::Budget::of(1),
                features::insights::list_insights_for_project_slug(&pool, slug, limit),
            )
            .await
            .map_err(|error| format!("admin insight list: {error}"))?;
            match outcome {
                features::insights::ListProjectInsightsOutcome::Listed(items) => items,
                features::insights::ListProjectInsightsOutcome::ProjectNotFound => {
                    return Err(format!(
                        "admin insight list: no project has slug '{}'",
                        slug.as_str()
                    ));
                },
            }
        },
        None => database::within(
            database::Budget::of(1),
            features::insights::list_insights(&pool, None, limit),
        )
        .await
        .map_err(|error| format!("admin insight list: {error}"))?,
    };
    for insight in insights {
        let issue = match insight.lifecycle.github_issue_number() {
            Some(number) => format!("#{}", *number),
            None => "-".to_owned(),
        };
        let result = match insight.lifecycle.evaluation() {
            Some(eval) => format!("{:.4}", eval.result_value().get()),
            None => "-".to_owned(),
        };
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{:.4}\t{}\t{}",
            *insight.id,
            insight.lifecycle.state(),
            insight.target.metric(),
            insight.target.scope(),
            issue,
            insight.baseline_value.get(),
            result,
            insight.title.as_str(),
        )
        .map_err(|error| format!("admin insight list: {error}"))?;
    }
    out.flush().map_err(|error| format!("admin insight list: {error}"))
}
const NO_EMAIL: &str = "read no email from stdin";

fn read_email(input: impl std::io::BufRead) -> Result<features::admins::Email, String> {
    let line_bytes_max = features::admins::EMAIL_BYTES_MAX + 1;
    let limit = u64::try_from(line_bytes_max)
        .unwrap_or_else(|error| unreachable!("an email's line is a few bytes: {error}"));
    let mut line = Vec::with_capacity(line_bytes_max);
    input.take(limit).read_until(b'\n', &mut line).map_err(|error| format!("stdin: {error}"))?;
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    if line.is_empty() {
        return Err(NO_EMAIL.to_owned());
    }
    let refused = |error: features::admins::EmailError| format!("the email on stdin: {error}");
    let text = String::from_utf8(line)
        .map_err(|_| refused(features::admins::EmailError::NotPrintableAscii))?;
    features::admins::Email::try_from(text).map_err(refused)
}

const KERNEL_HOSTNAME: &str = "/proc/sys/kernel/hostname";

fn kernel_host() -> Result<database::queries::admin_users::Host, String> {
    let refused =
        |error: &dyn std::fmt::Display| format!("admin create: {KERNEL_HOSTNAME}: {error}");
    let read = std::fs::read_to_string(KERNEL_HOSTNAME).map_err(|error| refused(&error))?;
    let name = read.strip_suffix('\n').unwrap_or(&read);
    database::queries::admin_users::Host::try_from(name.to_owned()).map_err(|error| refused(&error))
}

async fn create(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    hasher: &password::Hasher,
    cipher: &seal::Cipher,
    indexes: &blind_index::Indexes,
    email: &features::admins::Email,
    host: &database::queries::admin_users::Host,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    crate::keys::check(database, cipher, indexes).await.map_err(|error| error.to_string())?;
    let pool = database.pool();
    let outcome = database::within(
        database::Budget::of(1),
        features::admins::prepare(&pool, hasher, cipher, indexes, email),
    )
    .await;
    let prepared = match outcome.map_err(|error| format!("admin create: {error}"))? {
        features::admins::PrepareOutcome::Prepared(prepared) => prepared,
        features::admins::PrepareOutcome::EmailTaken => {
            return Err(EMAIL_TAKEN.to_owned());
        },
    };
    let password = prepared.password().expose();
    let length = PASSWORD_LABEL.len() + password.len() + 1;
    let mut line = zeroize::Zeroizing::new(String::with_capacity(length));
    line.push_str(PASSWORD_LABEL);
    line.push_str(password);
    line.push('\n');
    assert_eq!(line.len(), length);
    assert_eq!(line.capacity(), length);
    let shown =
        out.flush().and_then(|()| out.write_all(line.as_bytes())).and_then(|()| out.flush());
    drop(line);
    shown.map_err(|error| {
        format!("admin create: no admin was made, as its password wasn't shown: {error}")
    })?;
    let outcome =
        database::within(database::Budget::of(1), features::admins::create(&pool, prepared, host))
            .await;
    let shown = "and the password shown is of no admin, unless a run again says the email is taken";
    match outcome.map_err(|error| format!("admin create: {error}, {shown}"))? {
        features::admins::CreateOutcome::Created(created) => {
            let features::admins::Created { public_id, created_at, may_grant } = created;
            let granted = if may_grant {
                features::admin_permissions::Permission::GRANT.method().to_string()
            } else {
                "nothing".to_owned()
            };
            writeln!(out, "public id: {}", *public_id)
                .and_then(|()| writeln!(out, "created at: {created_at}"))
                .and_then(|()| writeln!(out, "created on: {host}"))
                .and_then(|()| writeln!(out, "granted: {granted}"))
                .and_then(|()| out.flush())
                .map_err(|error| {
                    format!("the admin was made, and its public id not shown: {error}")
                })
        },
        features::admins::CreateOutcome::EmailTaken => {
            Err(format!("{EMAIL_TAKEN}, and the password shown is of no admin"))
        },
    }
}

const EMAIL_TAKEN: &str = "admin create: an admin has that email already";

const PASSWORD_LABEL: &str = "password: ";
const MCP_TOKEN_LABEL: &str = "token: ";
const MCP_TOKEN_NAME_TAKEN: &str = "admin mcp-token create: an active token has that name already";

pub(crate) async fn admin_sentinel(
    settings: crate::environment::Settings,
    command: AdminSentinelCommand,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, sentinel, .. } = settings;
    let config = sentinel.map(|sentinel| sentinel.config);
    with_command_database(database_url, async |database, sessions, out| {
        run_admin_sentinel(database, sessions, config.as_deref(), command, out).await
    })
    .await
}

async fn run_admin_sentinel(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    config: Option<&std::path::Path>,
    command: AdminSentinelCommand,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let failed = |error: &dyn std::fmt::Display| format!("admin sentinel: {error}");
    let budget = database::Budget::of(1);
    let text = match command {
        AdminSentinelCommand::Status => {
            let status = features::sentinel::suggestions::status(&pool);
            let status = database::within(budget, status).await.map_err(|error| failed(&error))?;
            sentinel_status_text(&status)
        },
        AdminSentinelCommand::Pause { reason } => {
            let paused = features::sentinel::suggestions::pause(&pool, reason);
            let control = database::within(budget, paused).await.map_err(|error| failed(&error))?;
            sentinel_pause_text(&control)
        },
        AdminSentinelCommand::Resume => {
            let resumed = features::sentinel::suggestions::resume(&pool);
            let control =
                database::within(budget, resumed).await.map_err(|error| failed(&error))?;
            sentinel_pause_text(&control)
        },
        AdminSentinelCommand::List => {
            let waiting = features::sentinel::suggestions::list_waiting(&pool);
            let waiting =
                database::within(budget, waiting).await.map_err(|error| failed(&error))?;
            waiting.iter().map(sentinel_suggestion_line).collect()
        },
        AdminSentinelCommand::File { fingerprint } => {
            let path = config.ok_or_else(|| failed(&"SENTINEL_CONFIG: not set"))?;
            let config = read_sentinel_config(path)?;
            let filing = features::sentinel::file_issue(
                &pool,
                std::sync::Arc::new(config),
                fingerprint,
                features::sentinel::suggestions::FilingRequest::WhateverWaits,
                None,
            );
            let outcome =
                Box::pin(database::within(budget, filing)).await.map_err(|error| failed(&error))?;
            sentinel_filed_text(&outcome).map_err(|reason| failed(&reason))?
        },
    };
    out.write_all(text.as_bytes()).and_then(|()| out.flush()).map_err(|error| failed(&error))
}

fn sentinel_pause_text(control: &database::queries::sentinel::SentinelControl) -> String {
    control.pause().map_or_else(
        || "running\n".to_owned(),
        |pause| format!("paused since {}: {}\n", pause.at, &**pause.reason),
    )
}

fn sentinel_status_text(status: &features::sentinel::suggestions::Status) -> String {
    let at = |at: Option<time::OffsetDateTime>| {
        at.map_or_else(|| "never".to_owned(), |at| at.to_string())
    };
    format!(
        "{}last sweep: {}\nlast sweep of the slow signals: {}\nwaiting suggestions: {}\n\
         suggested in the last hour: {}\nsuggested in the last day: {}\n\
         critical in the last hour: {}\ncritical in the last day: {}\n",
        sentinel_pause_text(&status.control),
        at(status.control.swept_at),
        at(status.control.slow_swept_at),
        status.waiting,
        status.suggested_last_hour.all,
        status.suggested_last_day.all,
        status.suggested_last_hour.critical,
        status.suggested_last_day.critical,
    )
}

fn sentinel_suggestion_line(suggestion: &features::sentinel::suggestions::Suggestion) -> String {
    let (repo, number) = suggestion.write.target();
    let issue = number.map_or_else(|| "new issue".to_owned(), |number| format!("#{number}"));
    let action = &suggestion.action;
    format!(
        "{}\t{}\t{repo}\t{issue}\t{}\n",
        action.fingerprint,
        action.kind.label(),
        action.created_at
    )
}

fn sentinel_filed_text(
    outcome: &features::sentinel::FileIssueOutcome,
) -> Result<String, &'static str> {
    match outcome {
        features::sentinel::FileIssueOutcome::Queued { action, .. } => {
            Ok(format!("queued action {} for GitHub\n", *action.id))
        },
        features::sentinel::FileIssueOutcome::AlreadyQueued { action, .. } => {
            Ok(format!("action {} was already queued for GitHub\n", *action.id))
        },
        features::sentinel::FileIssueOutcome::AlreadyOpen(_) => {
            Err("the finding has an open issue, and no suggestion waits")
        },
        features::sentinel::FileIssueOutcome::Muted(_) => Err("the finding is muted"),
        features::sentinel::FileIssueOutcome::Paused => {
            Err("Sentinel is paused: run 'admin sentinel resume' first")
        },
        features::sentinel::FileIssueOutcome::SuggestionChanged(_) => {
            Err("the suggestion no longer fits the finding, so it was withdrawn")
        },
        features::sentinel::FileIssueOutcome::StartedElsewhere(_) => {
            Err(features::inbox::problem::STARTED)
        },
        features::sentinel::FileIssueOutcome::CorruptEvidence(_) => {
            Err("the finding's stored evidence is invalid")
        },
        features::sentinel::FileIssueOutcome::NotFound => Err("no finding has that fingerprint"),
    }
}

pub(crate) async fn admin_loops_apply(
    settings: crate::environment::Settings,
) -> Result<(), String> {
    let projects = read_loops(std::io::stdin().lock())
        .map_err(|error| format!("admin loops apply: {error}"))?;
    let crate::environment::Settings { database_url, .. } = settings;
    with_command_database(database_url, async |database, sessions, out| {
        apply_loops(database, sessions, &projects, out).await
    })
    .await
}

fn read_loops(input: impl std::io::Read) -> Result<Vec<features::loops::setup::Project>, String> {
    let limit = u64::try_from(features::loops::setup::FILE_BYTES_MAX + 1)
        .unwrap_or_else(|error| unreachable!("a file of loops is 256 KiB: {error}"));
    let mut file = String::new();
    input.take(limit).read_to_string(&mut file).map_err(|error| format!("stdin: {error}"))?;
    features::loops::setup::parse(&file).map_err(|error| error.to_string())
}

async fn apply_loops(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    projects: &[features::loops::setup::Project],
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    let mut skipped = Vec::new();
    for project in projects {
        let slug = project.slug.as_str();
        let applying = features::loops::setup::apply(&pool, project);
        let outcome = database::within(database::Budget::of(1), applying)
            .await
            .map_err(|error| format!("admin loops apply: {slug}: {error}"))?;
        let applied = match outcome {
            features::loops::setup::ApplyOutcome::Applied(applied) => applied,
            features::loops::setup::ApplyOutcome::ProjectNotFound => {
                skipped.push(format!("no project has the slug '{slug}'"));
                continue;
            },
            features::loops::setup::ApplyOutcome::TooMany => {
                skipped.push(format!("'{slug}' would have more than 20 loops or context items"));
                continue;
            },
        };
        let lines = applied
            .added
            .iter()
            .map(|name| format!("{slug}: added {name}\n"))
            .chain(applied.kept.iter().map(|name| format!("{slug}: kept {name}\n")));
        out.write_all(lines.collect::<String>().as_bytes())
            .and_then(|()| out.flush())
            .map_err(|error| format!("admin loops apply: {error}"))?;
    }
    if skipped.is_empty() {
        return Ok(());
    }
    Err(format!("admin loops apply: skipped a project: {}", skipped.join("; ")))
}

pub(crate) async fn admin_analyst(
    settings: crate::environment::Settings,
    command: AnalystCommand,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, .. } = settings;
    let (database, close_pool) =
        database_runtime::Database::build(database_url.expose(), crate::databases::COMMAND);
    let (sessions, close_sessions) = database_runtime::Sessions::new(database_url.expose());
    drop(database_url);
    let mut out = std::io::stdout().lock();
    let result = run_analyst(&database, &sessions, command, &mut out).await;
    close_pool.close();
    close_sessions.close();
    result
}

fn rfc3339(at: time::OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|error| unreachable!("timestamp formats: {error}"))
}

async fn run_analyst(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    command: AnalystCommand,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    let pending = sessions.pending_migrations().await.map_err(|error| error.to_string())?;
    if !pending.is_empty() {
        return Err(format!(
            "the database has migrations to run, which the service's boot runs: {}",
            pending.join(", ")
        ));
    }
    let pool = database.pool();
    match command {
        AnalystCommand::Create { name } => {
            let enrolling = features::analyses::enrol(&pool, name);
            let outcome = database::within(database::Budget::of(1), enrolling)
                .await
                .map_err(|error| format!("admin analyst create: {error}"))?;
            let features::analyses::EnrolOutcome::Enrolled { analyst, pairing_token } = outcome
            else {
                return Err("admin analyst create: an analyst with that name is enrolled; revoke \
                            it first"
                    .to_owned());
            };
            out.write_all(b"pairing token: ")
                .and_then(|()| out.write_all(pairing_token.as_bytes()))
                .and_then(|()| writeln!(out, "\nname: {}", analyst.name.as_str()))
                .and_then(|()| out.flush())
                .map_err(|error| {
                    format!(
                        "admin analyst create: the pairing token wasn't shown, so revoke '{}' \
                         and create it again: {error}",
                        analyst.name.as_str()
                    )
                })
        },
        AnalystCommand::List => {
            let analysts =
                database::within(database::Budget::of(1), features::analyses::list_analysts(&pool))
                    .await
                    .map_err(|error| format!("admin analyst list: {error}"))?;
            for analyst in analysts {
                let state = match (analyst.revoked_at, analyst.paired_at) {
                    (Some(at), _) => format!("revoked ({})", rfc3339(at)),
                    (None, Some(_)) => "paired".to_owned(),
                    (None, None) => {
                        format!("unpaired (until {})", rfc3339(analyst.pairing_expires_at))
                    },
                };
                let seen = analyst.last_seen_at.map_or_else(|| "never".to_owned(), rfc3339);
                writeln!(out, "{} state={state} last_seen={seen}", analyst.name.as_str())
                    .map_err(|error| format!("admin analyst list: {error}"))?;
            }
            out.flush().map_err(|error| format!("admin analyst list: {error}"))
        },
        AnalystCommand::Revoke { name } => {
            let shown = name.as_str().to_owned();
            let outcome = database::within(
                database::Budget::of(1),
                features::analyses::revoke_analyst(&pool, name),
            )
            .await
            .map_err(|error| format!("admin analyst revoke: {error}"))?;
            match outcome {
                database::queries::analysts::RevokeAnalystOutcome::Revoked(_) => {
                    writeln!(out, "revoked analyst '{shown}'")
                        .and_then(|()| out.flush())
                        .map_err(|error| format!("admin analyst revoke: {error}"))
                },
                database::queries::analysts::RevokeAnalystOutcome::NotFound => {
                    Err(format!("admin analyst revoke: no analyst is named '{shown}'"))
                },
            }
        },
    }
}

pub(crate) async fn admin_mcp_token(
    settings: crate::environment::Settings,
    command: McpTokenCommand,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, .. } = settings;
    with_command_database(database_url, async move |database, sessions, out| {
        run_mcp_token(database, sessions, command, out).await
    })
    .await
}

async fn run_mcp_token(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    command: McpTokenCommand,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    match command {
        McpTokenCommand::Create { name, grant } => {
            let outcome = database::within(
                database::Budget::of(1),
                features::mcp_tokens::prepare(&pool, name, grant),
            )
            .await
            .map_err(|error| format!("admin mcp-token create: {error}"))?;
            let prepared = match outcome {
                features::mcp_tokens::PrepareOutcome::Prepared(prepared) => prepared,
                features::mcp_tokens::PrepareOutcome::NameTaken => {
                    return Err(MCP_TOKEN_NAME_TAKEN.to_owned());
                },
                features::mcp_tokens::PrepareOutcome::ProjectNotFound(slug) => {
                    return Err(format!(
                        "admin mcp-token create: no project has the slug '{}'",
                        slug.as_str()
                    ));
                },
            };
            let token_value = prepared.token();
            let length = MCP_TOKEN_LABEL.len() + token_value.len() + 1;
            let mut line = zeroize::Zeroizing::new(String::with_capacity(length));
            line.push_str(MCP_TOKEN_LABEL);
            line.push_str(token_value);
            line.push('\n');
            assert_eq!(line.len(), length);
            assert_eq!(line.capacity(), length);
            let shown = out
                .flush()
                .and_then(|()| out.write_all(line.as_bytes()))
                .and_then(|()| out.flush());
            drop(line);
            shown.map_err(|error| {
                format!(
                    "admin mcp-token create: no token was made, as its value wasn't shown: {error}"
                )
            })?;
            let created = database::within(
                database::Budget::of(1),
                features::mcp_tokens::create(&pool, prepared),
            )
            .await;
            let warning =
                "and the token shown is of no record unless a retry says the name is taken";
            match created.map_err(|error| format!("admin mcp-token create: {error}, {warning}"))? {
                features::mcp_tokens::CreateOutcome::Created(row) => {
                    let created_at = row
                        .created_at
                        .format(&time::format_description::well_known::Rfc3339)
                        .unwrap_or_else(|error| unreachable!("timestamp formats: {error}"));
                    let expires_at = row
                        .expires_at
                        .format(&time::format_description::well_known::Rfc3339)
                        .unwrap_or_else(|error| unreachable!("timestamp formats: {error}"));
                    writeln!(out, "public id: {}", *row.public_id)
                        .and_then(|()| writeln!(out, "name: {}", row.name))
                        .and_then(|()| writeln!(out, "scope: {}", row.scope))
                        .and_then(|()| writeln!(out, "created at: {created_at}"))
                        .and_then(|()| writeln!(out, "expires at: {expires_at}"))
                        .and_then(|()| out.flush())
                        .map_err(|error| {
                            format!("the token was made, and its metadata wasn't shown: {error}")
                        })
                },
                features::mcp_tokens::CreateOutcome::NameTaken => {
                    Err(format!("{MCP_TOKEN_NAME_TAKEN}, and the token shown is of no record"))
                },
            }
        },
        McpTokenCommand::List => {
            let limit = std::num::NonZeroU16::new(features::mcp_tokens::LIST_LIMIT_DEFAULT)
                .unwrap_or_else(|| unreachable!());
            let rows =
                database::within(database::Budget::of(1), features::mcp_tokens::list(&pool, limit))
                    .await
                    .map_err(|error| format!("admin mcp-token list: {error}"))?;
            for row in rows {
                let expires_at = row
                    .expires_at
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_else(|error| unreachable!("timestamp formats: {error}"));
                let state = match row.status {
                    database::queries::mcp_tokens::McpTokenStatus::Active => "active".to_owned(),
                    database::queries::mcp_tokens::McpTokenStatus::Expired => "expired".to_owned(),
                    database::queries::mcp_tokens::McpTokenStatus::Revoked { at } => {
                        let formatted = at
                            .format(&time::format_description::well_known::Rfc3339)
                            .unwrap_or_else(|error| unreachable!("timestamp formats: {error}"));
                        format!("revoked ({formatted})")
                    },
                };
                let project = row
                    .project_slug
                    .map_or_else(String::new, |slug| format!(" project={}", slug.as_str()));
                writeln!(
                    out,
                    "{} {} scope={}{project} expires_at={} state={}",
                    *row.public_id, row.name, row.scope, expires_at, state
                )
                .map_err(|error| format!("admin mcp-token list: {error}"))?;
            }
            out.flush().map_err(|error| format!("admin mcp-token list: {error}"))
        },
        McpTokenCommand::Revoke { name } => {
            let outcome = database::within(
                database::Budget::of(1),
                features::mcp_tokens::revoke_by_name(&pool, name),
            )
            .await
            .map_err(|error| format!("admin mcp-token revoke: {error}"))?;
            match outcome {
                features::mcp_tokens::RevokeOutcome::Revoked(row) => {
                    writeln!(out, "revoked mcp token '{}' ({})", row.name, *row.public_id)
                        .and_then(|()| out.flush())
                        .map_err(|error| {
                            format!("the token was revoked, and it wasn't shown: {error}")
                        })
                },
                features::mcp_tokens::RevokeOutcome::NotFound => {
                    Err("admin mcp-token revoke: no active token has that name".to_owned())
                },
            }
        },
    }
}

pub(crate) async fn admin_cache(
    settings: crate::environment::Settings,
    command: CacheCommand,
) -> Result<(), String> {
    let crate::environment::Settings { database_url, cipher, indexes, cache, .. } = settings;
    with_command_database(database_url, async move |database, sessions, out| {
        run_admin_cache(database, sessions, &cipher, &indexes, cache, command, out).await
    })
    .await
}

async fn run_admin_cache(
    database: &database_runtime::Database,
    sessions: &database_runtime::Sessions,
    cipher: &seal::Cipher,
    indexes: &blind_index::Indexes,
    cache_settings: Option<crate::environment::CacheSettings>,
    command: CacheCommand,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    ensure_no_pending_migrations(sessions).await?;
    let pool = database.pool();
    match command {
        CacheCommand::Import { cache, paths } => {
            let Some(crate::environment::CacheSettings { dir, signing_key_file, .. }) =
                cache_settings
            else {
                return Err("admin cache import: CACHE_DIR is required".to_owned());
            };
            crate::keys::check(database, cipher, indexes)
                .await
                .map_err(|error| error.to_string())?;
            let store = garimpo::cache::store::LocalNarStore::new(dir);
            let summary = Box::pin(garimpo::cache::import::import_closure(
                &pool,
                cipher,
                &store,
                &cache,
                &paths,
                signing_key_file.as_deref(),
            ))
            .await
            .map_err(|error| format!("admin cache import: {error}"))?;
            writeln!(out, "cache: {}", summary.cache_name)
                .and_then(|()| writeln!(out, "public_key: {}", summary.public_key))
                .and_then(|()| writeln!(out, "imported: {}", summary.imported))
                .and_then(|()| writeln!(out, "skipped: {}", summary.skipped))
                .and_then(|()| out.flush())
                .map_err(|error| format!("admin cache import: {error}"))
        },
        CacheCommand::PublicKey { cache } => {
            let outcome = database::within(
                database::Budget::of(1),
                features::nix_cache::get_public_key(&pool, &cache),
            )
            .await
            .map_err(|error| format!("admin cache public-key: {error}"))?;
            match outcome {
                features::nix_cache::PublicKeyOutcome::Found(public_key) => {
                    writeln!(out, "{public_key}")
                        .and_then(|()| out.flush())
                        .map_err(|error| format!("admin cache public-key: {error}"))
                },
                features::nix_cache::PublicKeyOutcome::NotFound => {
                    Err(format!("admin cache public-key: cache '{cache}' does not exist"))
                },
            }
        },
        CacheCommand::Upstream { cache, replace } => {
            let outcome = database::within(database::Budget::of(1), async {
                match replace {
                    Some(keys) => features::nix_cache::set_upstream_keys(&pool, &cache, keys).await,
                    None => features::nix_cache::get_upstream_keys(&pool, &cache).await,
                }
            })
            .await
            .map_err(|error| format!("admin cache upstream: {error}"))?;
            match outcome {
                features::nix_cache::UpstreamKeysOutcome::Found(keys) => keys
                    .as_slice()
                    .iter()
                    .try_for_each(|key| writeln!(out, "{key}"))
                    .and_then(|()| out.flush())
                    .map_err(|error| format!("admin cache upstream: {error}")),
                features::nix_cache::UpstreamKeysOutcome::NotFound => {
                    Err(format!("admin cache upstream: cache '{cache}' does not exist"))
                },
            }
        },
        CacheCommand::Machine(command) => run_admin_cache_machine(&pool, command, out).await,
    }
}

async fn run_admin_cache_machine(
    pool: &database::Pool,
    command: CacheMachineCommand,
    out: &mut impl std::io::Write,
) -> Result<(), String> {
    match command {
        CacheMachineCommand::Add { name, key } => {
            let outcome = database::within(
                database::Budget::of(1),
                features::nix_cache_machines::register(pool, name.clone(), key.clone()),
            )
            .await
            .map_err(|error| format!("admin cache machine add: {error}"))?;
            let refused = match outcome {
                features::nix_cache_machines::RegisterOutcome::Registered
                | features::nix_cache_machines::RegisterOutcome::AlreadyRegistered => {
                    return writeln!(out, "{} may publish builds signed by {key}", name.as_str())
                        .and_then(|()| out.flush())
                        .map_err(|error| format!("admin cache machine add: {error}"));
                },
                features::nix_cache_machines::RegisterOutcome::NameTaken => {
                    "that name has another key; revoke it first"
                },
                features::nix_cache_machines::RegisterOutcome::KeyNameTaken => {
                    "another machine's key has the same key name"
                },
                features::nix_cache_machines::RegisterOutcome::KeyAlreadyUsed => {
                    "that key was registered before; generate a new one"
                },
                features::nix_cache_machines::RegisterOutcome::Full => {
                    "too many machines were registered"
                },
            };
            Err(format!("admin cache machine add: {refused}"))
        },
        CacheMachineCommand::List => {
            let machines =
                database::within(database::Budget::of(1), features::nix_cache_machines::list(pool))
                    .await
                    .map_err(|error| format!("admin cache machine list: {error}"))?;
            machines
                .iter()
                .try_for_each(|machine| {
                    let state = machine.revoked_at.map_or_else(
                        || "active".to_owned(),
                        |at| format!("revoked ({})", rfc3339(at)),
                    );
                    writeln!(
                        out,
                        "{} state={state} key={}",
                        machine.name.as_str(),
                        machine.public_key
                    )
                })
                .and_then(|()| out.flush())
                .map_err(|error| format!("admin cache machine list: {error}"))
        },
        CacheMachineCommand::Revoke { name } => {
            let outcome = database::within(
                database::Budget::of(1),
                features::nix_cache_machines::revoke(pool, name.clone()),
            )
            .await
            .map_err(|error| format!("admin cache machine revoke: {error}"))?;
            if outcome == features::nix_cache_machines::RevokeOutcome::NotActive {
                return Err(format!(
                    "admin cache machine revoke: no active machine is named '{}'",
                    name.as_str()
                ));
            }
            writeln!(out, "revoked {}", name.as_str())
                .and_then(|()| out.flush())
                .map_err(|error| format!("admin cache machine revoke: {error}"))
        },
    }
}

#[cfg(test)]
mod tests {

    struct Closed;

    impl std::io::Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct Writes(Vec<Vec<u8>>);

    impl std::io::Write for Writes {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.push(bytes.to_vec());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    type Setup = (
        database::testing::TestDatabase,
        database_runtime::Database,
        database_runtime::Sessions,
        tokio_postgres::Client,
    );

    async fn setup() -> Setup {
        let test_database = database::testing::test_database().await;
        let (database, _close_pool) = database_runtime::Database::build(
            test_database.database_url(),
            crate::databases::COMMAND,
        );
        let (sessions, _close_sessions) =
            database_runtime::Sessions::new(test_database.database_url());
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        (test_database, database, sessions, client)
    }

    async fn create(
        database: &database_runtime::Database,
        sessions: &database_runtime::Sessions,
        out: &mut impl std::io::Write,
    ) -> Result<(), String> {
        let (cipher, indexes) = (seal::testing::cipher(), blind_index::testing::indexes());
        let email = features::admins::Email::try_from("admin@example.com".to_owned()).unwrap();
        let hasher = password::Hasher::new(std::num::NonZeroU8::MIN);
        let host =
            database::queries::admin_users::Host::try_from("garimpo-7d9f8b6c4-x2k8q".to_owned())
                .unwrap();
        crate::commands::create(database, sessions, &hasher, &cipher, &indexes, &email, &host, out)
            .await
    }

    async fn admins(client: &tokio_postgres::Client) -> i64 {
        client.query_one("SELECT count(*) FROM admin_users", &[]).await.unwrap().get(0)
    }

    #[tokio::test]
    async fn admin_create_makes_no_admin_where_its_password_isnt_shown() {
        let (_test_database, database, sessions, client) = setup().await;

        let refused = create(&database, &sessions, &mut Closed).await.unwrap_err();

        assert!(refused.contains("no admin was made, as its password wasn't shown"), "{refused}");
        assert_eq!(admins(&client).await, 0);
        let mut out = Writes(Vec::new());
        create(&database, &sessions, &mut out).await.unwrap();
        let first = String::from_utf8(out.0[0].clone()).unwrap();
        assert!(first.starts_with("password: ") && first.ends_with('\n'), "{first:?}");
        assert_eq!(first.lines().count(), 1, "{first:?}");
        let out = String::from_utf8(out.0.concat()).unwrap();
        let labels: Vec<_> = out.lines().filter_map(|line| line.split_once(": ")).collect();
        let labels: Vec<_> = labels.iter().map(|(label, _)| *label).collect();
        assert_eq!(
            labels,
            ["password", "public id", "created at", "created on", "granted"],
            "{out}"
        );
        assert!(out.contains("\ncreated on: garimpo-7d9f8b6c4-x2k8q\n"), "{out}");
        assert!(
            out.ends_with("\ngranted: /garimpo.admin.v1.AdminService/GrantPermission\n"),
            "{out}"
        );
        assert_eq!(admins(&client).await, 1);
    }

    #[tokio::test]
    async fn admin_sentinel_pauses_lists_and_files_only_what_a_person_names() {
        let (_test_database, database, sessions, client) = setup().await;
        let config = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join("sentinel-garimpo.toml");
        let run = async |command, config: Option<&std::path::Path>| {
            let mut out = Writes(Vec::new());
            crate::commands::run_admin_sentinel(&database, &sessions, config, command, &mut out)
                .await
                .map(|()| String::from_utf8(out.0.concat()).unwrap())
        };
        let file = || crate::commands::AdminSentinelCommand::File {
            fingerprint: "00000000000000ab".parse().unwrap(),
        };
        client
            .batch_execute(
                r#"INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity,
                     title, state, hold_reason, evidence_json, first_seen, last_seen,
                     absent_sweeps, updated_at)
                   VALUES ('00000000000000ab', 'errors', 'metric', 'garimpo', 'warning',
                     'Errors rise', 'held', 'suggested', '{}', now(), now(), 0, now());
                   INSERT INTO sentinel_actions
                     (fingerprint, kind, status, payload_json, created_at)
                   VALUES ('00000000000000ab', 'open', 'suggested',
                     '{"op": "open", "repo": "lorenzolfm/garimpo", "title": "Errors rise",
                       "body": "Errors rise", "labels": ["sentinel"], "audience": "public"}',
                     now());"#,
            )
            .await
            .unwrap();

        let listed = run(crate::commands::AdminSentinelCommand::List, None).await.unwrap();
        assert!(
            listed.starts_with("00000000000000ab\topen\tlorenzolfm/garimpo\tnew issue\t"),
            "{listed}"
        );
        assert_eq!(listed.lines().count(), 1, "{listed}");
        let reason = "noisy deploy".to_owned().try_into().unwrap();
        let pause = crate::commands::AdminSentinelCommand::Pause { reason };
        let paused = run(pause, None).await.unwrap();
        assert!(paused.starts_with("paused since "), "{paused}");
        assert!(paused.ends_with(": noisy deploy\n"), "{paused}");
        let status = run(crate::commands::AdminSentinelCommand::Status, None).await.unwrap();
        assert!(status.starts_with(&paused), "{status}");
        assert!(status.contains("\nlast sweep: never\n"), "{status}");
        assert!(status.contains("\nwaiting suggestions: 1\n"), "{status}");
        let refused = run(file(), Some(&config)).await.unwrap_err();
        assert!(refused.contains("Sentinel is paused"), "{refused}");
        let queued = "SELECT count(*) FROM outbox";
        assert_eq!(client.query_one(queued, &[]).await.unwrap().get::<_, i64>(0), 0);

        let resumed = run(crate::commands::AdminSentinelCommand::Resume, None).await.unwrap();
        assert_eq!(resumed, "running\n");
        let unset = run(file(), None).await.unwrap_err();
        assert_eq!(unset, "admin sentinel: SENTINEL_CONFIG: not set");
        let filed = run(file(), Some(&config)).await.unwrap();
        assert!(filed.starts_with("queued action "), "{filed}");
        assert_eq!(client.query_one(queued, &[]).await.unwrap().get::<_, i64>(0), 1);
        let again = run(file(), Some(&config)).await.unwrap();
        assert!(again.ends_with(" was already queued for GitHub\n"), "{again}");
        assert_eq!(client.query_one(queued, &[]).await.unwrap().get::<_, i64>(0), 1);
        let listed = run(crate::commands::AdminSentinelCommand::List, None).await.unwrap();
        assert_eq!(listed, "");
    }

    async fn deactivated(client: &tokio_postgres::Client) -> bool {
        let select = "SELECT deactivated_at IS NOT NULL FROM admin_users";
        client.query_one(select, &[]).await.unwrap().get(0)
    }

    #[tokio::test]
    async fn ensure_no_pending_migrations_allows_clean_database_and_refuses_pending() {
        let (_test_database, _database, sessions, client) = setup().await;

        crate::commands::ensure_no_pending_migrations(&sessions).await.unwrap();

        let delete_latest = "DELETE FROM __diesel_schema_migrations
                             WHERE version = (SELECT max(version) FROM __diesel_schema_migrations)
                             RETURNING version";
        let newest: String = client.query_one(delete_latest, &[]).await.unwrap().get(0);
        let single = crate::commands::ensure_no_pending_migrations(&sessions).await.unwrap_err();
        assert_eq!(
            single,
            format!("the database has migrations to run, which the service's boot runs: {newest}")
        );

        let previous: String = client.query_one(delete_latest, &[]).await.unwrap().get(0);
        let multiple = crate::commands::ensure_no_pending_migrations(&sessions).await.unwrap_err();
        assert_eq!(
            multiple,
            format!(
                "the database has migrations to run, which the service's boot runs: \
                 {previous}, {newest}"
            )
        );

        let restore = "INSERT INTO __diesel_schema_migrations (version) VALUES ($1)";
        client.execute(restore, &[&previous]).await.unwrap();
        client.execute(restore, &[&newest]).await.unwrap();
        crate::commands::ensure_no_pending_migrations(&sessions).await.unwrap();
    }

    #[tokio::test]
    async fn worker_update_and_revoke_wait_out_four_lock_timeouts_and_no_more() {
        let (_test_database, database, sessions, client) = setup().await;
        client
            .batch_execute(
                "INSERT INTO pairing_tokens (code_rule, token_sha256, labels, created_at,
                     expires_at, consumed_at)
                 VALUES ('any_run', decode(repeat('aa', 32), 'hex'), '{}', now(),
                     now() + interval '1 hour', now());
                 INSERT INTO workers (code_rule, name, paired_from_token_id, token_sha256, status,
                     os, arch, cpu_cores, memory_mib, disk_free_mib, cap_nix, cap_nix_eval_jobs,
                     cap_podman, cap_docker, labels, max_concurrency, paused, accepting_work,
                     created_at, last_heartbeat_at)
                 SELECT 'any_run', 'builder-1', id, decode(repeat('bb', 32), 'hex'), 'online',
                     'linux', 'x86_64', 4, 8192, 16384, true, true, false, false, '{}', 1, false,
                     true, now(), now()
                   FROM pairing_tokens;
                 CREATE SEQUENCE attempts;
                 CREATE FUNCTION time_out() RETURNS trigger LANGUAGE plpgsql AS $body$
                 BEGIN
                   IF nextval('attempts') <= TG_ARGV[0]::bigint THEN
                     RAISE EXCEPTION 'canceling statement due to lock timeout'
                       USING ERRCODE = '55P03';
                   END IF;
                   RETURN NEW;
                 END $body$;",
            )
            .await
            .unwrap();
        let time_out_first = async |timeouts: u16| {
            let trigger = format!(
                "ALTER SEQUENCE attempts RESTART;
                 CREATE OR REPLACE TRIGGER time_out BEFORE UPDATE ON workers FOR EACH ROW
                   EXECUTE FUNCTION time_out({timeouts});"
            );
            client.batch_execute(&trigger).await.unwrap();
        };
        let attempts = async || -> i64 {
            client.query_one("SELECT last_value FROM attempts", &[]).await.unwrap().get(0)
        };
        let machine: database::types::WorkerName = "builder-1".parse().unwrap();
        let args = crate::commands::WorkerUpdateArgs {
            machine: machine.clone(),
            patch: database::queries::ci_workers::WorkerUpdate {
                paused: Some(true),
                ..database::queries::ci_workers::WorkerUpdate::default()
            },
        };
        let update = async || {
            let mut out = Writes(Vec::new());
            crate::commands::worker_update(&database, &sessions, &args, &mut out)
                .await
                .map(|()| String::from_utf8(out.0.concat()).unwrap())
        };
        let revoke = async || {
            let mut out = Writes(Vec::new());
            crate::commands::worker_revoke(&database, &sessions, &machine, &mut out)
                .await
                .map(|()| String::from_utf8(out.0.concat()).unwrap())
        };

        time_out_first(5).await;
        let refused = update().await.unwrap_err();
        assert_eq!(refused, "admin worker update: canceling statement due to lock timeout");
        assert_eq!(attempts().await, 5);
        time_out_first(5).await;
        let refused = revoke().await.unwrap_err();
        assert_eq!(refused, "admin worker revoke: canceling statement due to lock timeout");
        assert_eq!(attempts().await, 5);

        time_out_first(4).await;
        let updated = update().await.unwrap();
        assert!(updated.starts_with("updated worker builder-1 "), "{updated}");
        assert!(updated.contains("paused=true"), "{updated}");
        time_out_first(4).await;
        let revoked = revoke().await.unwrap();
        assert!(revoked.starts_with("revoked worker builder-1 "), "{revoked}");
    }

    #[tokio::test]
    async fn admin_deactivate_refuses_migrations_to_run_and_says_where_it_wasnt_shown() {
        let (_test_database, database, sessions, client) = setup().await;
        create(&database, &sessions, &mut Writes(Vec::new())).await.unwrap();
        let indexes = blind_index::testing::indexes();
        let email = features::admins::Email::try_from("admin@example.com".to_owned()).unwrap();
        let latest = "DELETE FROM __diesel_schema_migrations
                      WHERE version = (SELECT max(version) FROM __diesel_schema_migrations)
                      RETURNING version";
        let version: String = client.query_one(latest, &[]).await.unwrap().get(0);

        let refused =
            crate::commands::deactivate(&database, &sessions, &indexes, &email, &mut Closed).await;

        let refused = refused.unwrap_err();
        assert!(refused.contains("the database has migrations to run"), "{refused}");
        assert!(refused.contains(&version), "{refused}");
        assert!(!deactivated(&client).await);
        let restore = "INSERT INTO __diesel_schema_migrations (version) VALUES ($1)";
        client.execute(restore, &[&version]).await.unwrap();
        let unshown =
            crate::commands::deactivate(&database, &sessions, &indexes, &email, &mut Closed).await;
        let unshown = unshown.unwrap_err();
        assert!(unshown.starts_with("the admin was deactivated, and it wasn't shown"), "{unshown}");
        assert!(deactivated(&client).await);
    }

    #[tokio::test]
    async fn admin_remove_passkeys_refuses_migrations_to_run_and_says_where_it_wasnt_shown() {
        let (_test_database, database, sessions, client) = setup().await;
        create(&database, &sessions, &mut Writes(Vec::new())).await.unwrap();
        let added = "INSERT INTO admin_user_auth_attempts (
                       admin_user_id, kind, method, outcome, client_address, at
                     ) SELECT id, 'add_passkey', 'password', 'succeeded', '203.0.113.7', now()
                       FROM admin_users;
                     INSERT INTO admin_user_passkeys (
                       admin_user_id, name, credential_id, public_key, counter, added_at,
                       added_by_attempt_id
                     ) SELECT id, 'Laptop', decode('0a0a', 'hex'), decode('a5', 'hex'), 0, now(),
                         (SELECT max(id) FROM admin_user_auth_attempts)
                       FROM admin_users";
        client.batch_execute(added).await.unwrap();
        let indexes = blind_index::testing::indexes();
        let email = features::admins::Email::try_from("admin@example.com".to_owned()).unwrap();
        let host =
            database::queries::admin_users::Host::try_from("garimpo-7d9f8b6c4-x2k8q".to_owned())
                .unwrap();
        let live = "SELECT count(*) FROM admin_user_passkeys WHERE removed_at IS NULL";
        let latest = "DELETE FROM __diesel_schema_migrations
                      WHERE version = (SELECT max(version) FROM __diesel_schema_migrations)
                      RETURNING version";
        let version: String = client.query_one(latest, &[]).await.unwrap().get(0);

        let mut closed = Closed;
        let refused = crate::commands::remove_passkeys(
            &database,
            &sessions,
            &indexes,
            &email,
            &host,
            &mut closed,
        );

        let refused = refused.await.unwrap_err();
        assert!(refused.contains("the database has migrations to run"), "{refused}");
        assert!(refused.contains(&version), "{refused}");
        assert_eq!(client.query_one(live, &[]).await.unwrap().get::<_, i64>(0), 1);
        let restore = "INSERT INTO __diesel_schema_migrations (version) VALUES ($1)";
        client.execute(restore, &[&version]).await.unwrap();
        let unshown = crate::commands::remove_passkeys(
            &database,
            &sessions,
            &indexes,
            &email,
            &host,
            &mut closed,
        );
        let unshown = unshown.await.unwrap_err();
        assert!(unshown.starts_with("the passkeys were removed, and it wasn't shown"), "{unshown}");
        assert_eq!(client.query_one(live, &[]).await.unwrap().get::<_, i64>(0), 0);
        let select = "SELECT removed_on_host::text FROM admin_user_passkeys";
        let on: String = client.query_one(select, &[]).await.unwrap().get(0);
        assert_eq!(on, "garimpo-7d9f8b6c4-x2k8q");
    }

    #[test]
    fn the_kernel_s_hostname_is_read_without_its_line_ending() {
        let read = std::fs::read_to_string(crate::commands::KERNEL_HOSTNAME).unwrap();

        let host = crate::commands::kernel_host().unwrap();

        assert_eq!(format!("{host}\n"), read);
    }

    fn parse(arguments: &[&str]) -> Result<crate::commands::Command, crate::commands::UsageError> {
        crate::commands::Command::parse(arguments.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn parses_known_commands_and_help_and_version_flags() {
        assert_eq!(parse(&[]), Ok(crate::commands::Command::Serve));
        assert_eq!(parse(&["serve"]), Ok(crate::commands::Command::Serve));
        assert_eq!(
            parse(&["admin", "create"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Create))
        );
        assert_eq!(
            parse(&["admin", "deactivate"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Deactivate))
        );
        assert_eq!(
            parse(&["admin", "remove-passkeys"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::RemovePasskeys))
        );
        for help in ["--help", "-h", "help"] {
            assert_eq!(parse(&[help]), Ok(crate::commands::Command::Help), "{help}");
        }
        for version in ["--version", "-V", "version"] {
            assert_eq!(parse(&[version]), Ok(crate::commands::Command::Version), "{version}");
        }
        assert_eq!(
            parse(&[
                "admin",
                "mcp-token",
                "create",
                "--name",
                "claude-desktop",
                "--scope",
                "read",
                "--ttl",
                "7d",
            ]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::McpToken(
                crate::commands::McpTokenCommand::Create {
                    name: "claude-desktop".parse().unwrap(),
                    grant: database::types::mcp::McpTokenGrant::Read { ttl: "7d".parse().unwrap() },
                },
            )))
        );
        assert_eq!(
            parse(&["admin", "mcp-token", "create", "--scope=write", "--name=lune"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::McpToken(
                crate::commands::McpTokenCommand::Create {
                    name: "lune".parse().unwrap(),
                    grant: database::types::mcp::McpTokenGrant::Write {
                        ttl: database::types::mcp::McpTokenTtl::DEFAULT,
                    },
                },
            )))
        );
        let analyst = ["admin", "mcp-token", "create", "--name", "elo-1", "--scope", "analyst"];
        let analyst = |rest: &[&'static str]| parse(&[&analyst[..], rest].concat());
        let hours: database::types::mcp::McpTokenTtl = "4h".parse().unwrap();
        assert_eq!(
            analyst(&["--project", "elo", "--ttl=4h"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::McpToken(
                crate::commands::McpTokenCommand::Create {
                    name: "elo-1".parse().unwrap(),
                    grant: database::types::mcp::McpTokenGrant::Analyst {
                        project: "elo".parse().unwrap(),
                        ttl: hours.try_into().unwrap(),
                    },
                },
            )))
        );
        for incomplete in [
            &[][..],
            &["--project", "elo"],
            &["--ttl", "4h"],
            &["--project", "elo", "--ttl", "25h"],
            &["--project", "No Slug", "--ttl", "4h"],
        ] {
            assert!(analyst(incomplete).is_err(), "{incomplete:?}");
        }
        assert_eq!(
            parse(&["admin", "mcp-token", "list"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::McpToken(
                crate::commands::McpTokenCommand::List,
            )))
        );
        assert_eq!(
            parse(&["admin", "mcp-token", "revoke", "--name", "lune"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::McpToken(
                crate::commands::McpTokenCommand::Revoke { name: "lune".parse().unwrap() },
            )))
        );
        for bad_mcp in [
            &["admin", "mcp-token"][..],
            &["admin", "mcp-token", "nope"],
            &["admin", "mcp-token", "create", "--name", "lune"],
            &["admin", "mcp-token", "create", "--scope", "read"],
            &["admin", "mcp-token", "create", "--name", "lune", "--scope", "admin"],
            &["admin", "mcp-token", "create", "--name", "lune", "--scope", "read", "--ttl", "31d"],
            &["admin", "mcp-token", "create", "--name", "lune", "--scope", "read", "--ttl", "0s"],
            &["admin", "mcp-token", "create", "--name", "BadName", "--scope", "read"],
            &["admin", "mcp-token", "create", "--name=lune", "--scope=read", "--project=elo"],
            &["admin", "mcp-token", "list", "extra"],
            &["admin", "mcp-token", "revoke"],
        ] {
            assert!(parse(bad_mcp).is_err(), "{bad_mcp:?}");
        }
    }

    #[tokio::test]
    async fn admin_mcp_token_create_makes_no_row_when_stdout_fails_and_revokes_cleanly() {
        let (_test_database, database, sessions, client) = setup().await;
        let create_cmd = crate::commands::McpTokenCommand::Create {
            name: "claude-desktop".parse().unwrap(),
            grant: database::types::mcp::McpTokenGrant::Read { ttl: "7d".parse().unwrap() },
        };

        let refused =
            crate::commands::run_mcp_token(&database, &sessions, create_cmd.clone(), &mut Closed)
                .await
                .unwrap_err();
        assert!(refused.contains("no token was made"), "{refused}");
        let count: i64 =
            client.query_one("SELECT count(*) FROM mcp_tokens", &[]).await.unwrap().get(0);
        assert_eq!(count, 0);

        let mut out = Writes(Vec::new());
        crate::commands::run_mcp_token(&database, &sessions, create_cmd, &mut out).await.unwrap();
        let output = String::from_utf8(out.0.concat()).unwrap();
        assert!(output.starts_with("token: gmcp_"), "{output}");
        assert!(output.contains("\nname: claude-desktop\n"), "{output}");
        assert!(output.contains("\nscope: read\n"), "{output}");

        let mut list_out = Writes(Vec::new());
        crate::commands::run_mcp_token(
            &database,
            &sessions,
            crate::commands::McpTokenCommand::List,
            &mut list_out,
        )
        .await
        .unwrap();
        let listed = String::from_utf8(list_out.0.concat()).unwrap();
        assert!(listed.contains("claude-desktop scope=read"), "{listed}");
        assert!(listed.contains("state=active"), "{listed}");

        client
            .execute(
                "INSERT INTO mcp_tokens (
                   public_id, name, scope, token_sha256, created_at, expires_at
                 ) VALUES (
                   '01900000-0000-7000-8000-0000000000ff'::uuidv7,
                   'expired-agent',
                   'read',
                   decode(repeat('ee', 32), 'hex'),
                   now() - INTERVAL '2 hours',
                   now() - INTERVAL '1 hour'
                 )",
                &[],
            )
            .await
            .unwrap();
        let mut list_with_expired = Writes(Vec::new());
        crate::commands::run_mcp_token(
            &database,
            &sessions,
            crate::commands::McpTokenCommand::List,
            &mut list_with_expired,
        )
        .await
        .unwrap();
        let listed_with_expired = String::from_utf8(list_with_expired.0.concat()).unwrap();
        assert!(
            listed_with_expired.contains("expired-agent scope=read")
                && listed_with_expired.contains("state=expired"),
            "{listed_with_expired}"
        );

        let mut revoke_out = Writes(Vec::new());
        crate::commands::run_mcp_token(
            &database,
            &sessions,
            crate::commands::McpTokenCommand::Revoke { name: "claude-desktop".parse().unwrap() },
            &mut revoke_out,
        )
        .await
        .unwrap();
        let revoked = String::from_utf8(revoke_out.0.concat()).unwrap();
        assert!(revoked.contains("revoked mcp token 'claude-desktop'"), "{revoked}");
    }

    #[test]
    fn admin_analyst_takes_a_name_to_create_and_revoke() {
        let analyst = |rest: &[&'static str]| parse(&[&["admin", "analyst"], rest].concat());
        let expected = |command| {
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Analyst(command)))
        };
        assert_eq!(
            analyst(&["create", "--name", "elo-1"]),
            expected(crate::commands::AnalystCommand::Create { name: "elo-1".parse().unwrap() })
        );
        assert_eq!(analyst(&["list"]), expected(crate::commands::AnalystCommand::List));
        assert_eq!(
            analyst(&["revoke", "--name=elo-1"]),
            expected(crate::commands::AnalystCommand::Revoke { name: "elo-1".parse().unwrap() })
        );
        for refused in [
            &[][..],
            &["nope"],
            &["create"],
            &["create", "--name"],
            &["create", "--name", "Bad Name"],
            &["list", "extra"],
            &["revoke", "--name", "a", "b"],
        ] {
            assert!(analyst(refused).is_err(), "{refused:?}");
        }
    }

    #[tokio::test]
    async fn admin_analyst_shows_a_pairing_token_once_and_keeps_only_its_digest() {
        let (_test_database, database, sessions, client) = setup().await;
        let name: database::types::analyses::AnalystName = "desk".parse().unwrap();
        let create = || crate::commands::AnalystCommand::Create { name: name.clone() };
        let mut out = Writes(Vec::new());
        crate::commands::run_analyst(&database, &sessions, create(), &mut out).await.unwrap();
        let shown = String::from_utf8(out.0.concat()).unwrap();
        let token = shown.strip_prefix("pairing token: ").unwrap().lines().next().unwrap();
        assert!(token.starts_with("gapr_"), "{shown}");
        let row: String =
            client.query_one("SELECT analysts::text FROM analysts", &[]).await.unwrap().get(0);
        assert!(!row.contains(token), "{row}");

        let mut again = Writes(Vec::new());
        let second = crate::commands::run_analyst(&database, &sessions, create(), &mut again).await;
        assert!(second.unwrap_err().contains("revoke it first"));
        assert_eq!(again.0.concat(), b"");

        let mut out = Writes(Vec::new());
        let list = crate::commands::AnalystCommand::List;
        crate::commands::run_analyst(&database, &sessions, list.clone(), &mut out).await.unwrap();
        let revoke = || crate::commands::AnalystCommand::Revoke { name: name.clone() };
        crate::commands::run_analyst(&database, &sessions, revoke(), &mut out).await.unwrap();
        let gone = crate::commands::run_analyst(&database, &sessions, revoke(), &mut out).await;
        assert!(gone.unwrap_err().contains("no analyst is named 'desk'"));
        crate::commands::run_analyst(&database, &sessions, list, &mut out).await.unwrap();
        let shown = String::from_utf8(out.0.concat()).unwrap();
        assert!(shown.contains("desk state=unpaired (until "), "{shown}");
        assert!(shown.contains("revoked analyst 'desk'\n"), "{shown}");
        assert!(shown.contains("desk state=revoked ("), "{shown}");
    }

    #[test]
    fn admin_loops_takes_only_apply() {
        assert_eq!(
            parse(&["admin", "loops", "apply"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::LoopsApply))
        );
        for refused in [&["admin", "loops"][..], &["admin", "loops", "apply", "loops.toml"]] {
            let error = parse(refused).unwrap_err();
            assert_eq!(error, crate::commands::UsageError::InvalidLoopsArguments);
        }
    }

    #[test]
    fn the_loops_of_the_public_projects_fit_their_templates() {
        let file = include_str!("../examples/loops/public.toml");
        let projects = crate::commands::read_loops(file.as_bytes()).unwrap();
        let slugs: Vec<&str> = projects.iter().map(|project| project.slug.as_str()).collect();
        assert_eq!(slugs, ["garimpo", "lune", "elo", "serialmint"]);
        assert!(projects.iter().all(|project| !project.loops.is_empty()));
        let too_long = "#".repeat(features::loops::setup::FILE_BYTES_MAX + 1);
        assert!(crate::commands::read_loops(too_long.as_bytes()).unwrap_err().contains("256 KiB"));
    }

    #[tokio::test]
    async fn admin_loops_apply_adds_what_is_missing_and_changes_nothing_else() {
        let (_test_database, database, sessions, client) = setup().await;
        let apply = async |file: &str| {
            let projects = crate::commands::read_loops(file.as_bytes()).unwrap();
            let mut out = Writes(Vec::new());
            let applied =
                crate::commands::apply_loops(&database, &sessions, &projects, &mut out).await;
            (applied, String::from_utf8(out.0.concat()).unwrap())
        };
        client
            .batch_execute(
                "INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
                     installation_id, default_branch, visibility, trusted_authors_only,
                     trusted_authors, allow_forks, default_labels, enabled, created_at, updated_at)
                 VALUES (uuidv7(), 'elo', 'acme', 'elo', 1, 1, 'main', 'private', false, '{}',
                     false, '{}', true, now(), now())",
            )
            .await
            .unwrap();
        let file = "[[projects]]
            slug = 'nothing'
            [[projects]]
            slug = 'elo'
            [[projects.context]]
            kind = 'note'
            title = 'Tone'
            body = 'Plain.'
            [[projects.loops]]
            template = 'ci-speed'";
        let (skipped, shown) = apply(file).await;
        let skipped = skipped.unwrap_err();
        assert!(skipped.ends_with("no project has the slug 'nothing'"), "{skipped}");
        assert_eq!(shown, "elo: added context 'Tone'\nelo: added loop 'CI speed'\n");

        client.execute("UPDATE loops SET runs_per_week_max = 7", &[]).await.unwrap();
        let more = format!("{file}\n[[projects.loops]]\ntemplate = 'code-health'");
        let (_, shown) = apply(&more).await;
        let kept = "elo: kept context 'Tone'\nelo: kept loop 'CI speed'\n";
        assert_eq!(shown, format!("elo: added loop 'Code health'\n{kept}"));
        let runs = "SELECT runs_per_week_max::int4 FROM loops WHERE name = 'CI speed'";
        assert_eq!(client.query_one(runs, &[]).await.unwrap().get::<_, i32>(0), 7);

        let repeated =
            "INSERT INTO project_context_items (public_id, project_id, kind, title, body,
                        created_at)
                    SELECT uuidv7(), id, 'note', 'Same title', 'Text.', now()
                      FROM projects, generate_series(1, 19) WHERE slug = 'elo'";
        assert_eq!(client.execute(repeated, &[]).await.unwrap(), 19);
        let (full, shown) = apply(&file.replace("'Tone'", "'Voice'")).await;
        assert!(full.unwrap_err().contains("more than 20"), "{shown}");
        assert_eq!(shown, "");
    }

    #[tokio::test]
    async fn admin_mcp_token_create_binds_an_analyst_token_to_a_project_that_exists() {
        let (_test_database, database, sessions, client) = setup().await;
        let create = |slug: &str| crate::commands::McpTokenCommand::Create {
            name: "elo-analyst".parse().unwrap(),
            grant: database::types::mcp::McpTokenGrant::Analyst {
                project: slug.parse().unwrap(),
                ttl: "4h".parse::<database::types::mcp::McpTokenTtl>().unwrap().try_into().unwrap(),
            },
        };

        let mut out = Writes(Vec::new());
        let refused =
            crate::commands::run_mcp_token(&database, &sessions, create("nothing"), &mut out)
                .await
                .unwrap_err();
        assert_eq!(refused, "admin mcp-token create: no project has the slug 'nothing'");
        assert_eq!(out.0.concat(), b"");

        client
            .execute(
                "INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
                   installation_id, default_branch, visibility, trusted_authors_only,
                   trusted_authors, allow_forks, default_labels, enabled, created_at, updated_at)
                 VALUES (uuidv7(), 'elo', 'acme', 'elo', 1, 1, 'main', 'private', false, '{}',
                   false, '{}', true, now(), now())",
                &[],
            )
            .await
            .unwrap();
        crate::commands::run_mcp_token(&database, &sessions, create("elo"), &mut out)
            .await
            .unwrap();
        let mut listed = Writes(Vec::new());
        crate::commands::run_mcp_token(
            &database,
            &sessions,
            crate::commands::McpTokenCommand::List,
            &mut listed,
        )
        .await
        .unwrap();
        let listed = String::from_utf8(listed.0.concat()).unwrap();
        assert!(listed.contains("elo-analyst scope=analyst"), "{listed}");
        assert!(listed.contains("project=elo"), "{listed}");
    }

    #[test]
    fn refuses_other_arguments_naming_what_was_wrong_without_echoing_them() {
        let email = "admin@example.com";
        let refused = [
            (&["admin"][..], crate::commands::UsageError::MissingAdminSubcommand),
            (&["admin", "delete"], crate::commands::UsageError::UnknownAdminSubcommand),
            (&["admin", "remove_passkeys"], crate::commands::UsageError::UnknownAdminSubcommand),
            (&["admin", "Deactivate"], crate::commands::UsageError::UnknownAdminSubcommand),
            (&["admin", email], crate::commands::UsageError::UnknownAdminSubcommand),
            (&["admin", email, "create"], crate::commands::UsageError::UnknownAdminSubcommand),
            (&["Admin", "create"], crate::commands::UsageError::UnknownCommand),
            (&[email], crate::commands::UsageError::UnknownCommand),
            (&["serve", email], crate::commands::UsageError::UnexpectedArgument),
            (&["--help", email], crate::commands::UsageError::UnexpectedArgument),
            (&["--version", email], crate::commands::UsageError::UnexpectedArgument),
            (
                &["admin", "create", email],
                crate::commands::UsageError::UnexpectedAdminArgument(
                    crate::commands::EmailAdminCommand::Create,
                ),
            ),
            (
                &["admin", "create", "a@b", "c@d"],
                crate::commands::UsageError::UnexpectedAdminArgument(
                    crate::commands::EmailAdminCommand::Create,
                ),
            ),
            (
                &["admin", "deactivate", email],
                crate::commands::UsageError::UnexpectedAdminArgument(
                    crate::commands::EmailAdminCommand::Deactivate,
                ),
            ),
            (
                &["admin", "remove-passkeys", email],
                crate::commands::UsageError::UnexpectedAdminArgument(
                    crate::commands::EmailAdminCommand::RemovePasskeys,
                ),
            ),
        ];
        for (arguments, expected) in refused {
            let error = parse(arguments).unwrap_err();
            assert_eq!(error, expected, "{arguments:?}");
            let message = error.to_string();
            assert!(message.ends_with(crate::commands::USAGE), "{message}");
            assert!(!message.contains(email), "{message}");
        }

        let admin_arguments = [
            (crate::commands::EmailAdminCommand::Create, "admin create"),
            (crate::commands::EmailAdminCommand::Deactivate, "admin deactivate"),
            (crate::commands::EmailAdminCommand::RemovePasskeys, "admin remove-passkeys"),
        ];
        for (admin, named) in admin_arguments {
            let message = crate::commands::UsageError::UnexpectedAdminArgument(admin).to_string();
            assert!(message.contains(&format!("'{named}'")), "{message}");
            assert!(message.contains("stdin"), "{message}");
        }
    }

    fn read_email(input: &[u8]) -> Result<String, String> {
        crate::commands::read_email(input).map(|email| email.as_str().to_owned())
    }

    #[test]
    fn the_email_is_the_first_line_of_stdin_without_its_line_ending() {
        let longest = format!("{}@b", "a".repeat(features::admins::EMAIL_BYTES_MAX - "@b".len()));
        for input in ["admin@example.com\n", "admin@example.com", "admin@example.com\nc@d\n"] {
            assert_eq!(read_email(input.as_bytes()), Ok("admin@example.com".to_owned()));
        }
        assert_eq!(read_email(format!("{longest}\n").as_bytes()), Ok(longest));
    }

    #[test]
    fn stdin_with_no_email_or_one_that_isnt_one_is_refused_without_it() {
        let longer =
            format!("{}@b", "a".repeat(features::admins::EMAIL_BYTES_MAX + 1 - "@b".len()));
        let refused = [
            (&b""[..], crate::commands::NO_EMAIL.to_owned()),
            (b"\n", crate::commands::NO_EMAIL.to_owned()),
            (
                b"someone at example.com\n",
                "an email is of printable ASCII, with no space".to_owned(),
            ),
            (b"admin@example.com\r\n", "an email is of printable ASCII, with no space".to_owned()),
            (
                b"admin\xff@example.com\n",
                "an email is of printable ASCII, with no space".to_owned(),
            ),
            (
                longer.as_bytes(),
                format!("an email is at most {} bytes", features::admins::EMAIL_BYTES_MAX),
            ),
        ];
        for (input, said) in refused {
            let refused = read_email(input).unwrap_err();
            assert!(refused.ends_with(&said), "{input:?}: {refused}");
            assert!(!refused.contains("example.com"), "{input:?}: {refused}");
        }
        let endless = "a".repeat(10 * features::admins::EMAIL_BYTES_MAX);
        let refused = read_email(endless.as_bytes()).unwrap_err();
        assert!(refused.ends_with("bytes"), "{refused}");
    }

    #[cfg(unix)]
    #[test]
    fn an_argument_that_isnt_utf_8_is_refused() {
        use std::os::unix::ffi::OsStringExt as _;

        let arguments =
            [std::ffi::OsString::from("admin"), std::ffi::OsString::from_vec(vec![0xff])];
        let error = crate::commands::Command::parse(arguments).unwrap_err();
        assert_eq!(error, crate::commands::UsageError::NonUtf8Argument);
        assert!(error.to_string().contains(crate::commands::USAGE));
    }

    #[test]
    fn parses_whose_code_a_worker_accepts() {
        let create = |flags: &[&str]| {
            let arguments = [&["admin", "pairing-token", "create", "--machine=nixos"], flags];
            match parse(&arguments.concat())? {
                crate::commands::Command::Admin(crate::commands::AdminCommand::PairingToken(
                    crate::commands::PairingTokenCommand::Create(args),
                )) => Ok::<_, crate::commands::UsageError>(args.code_rule),
                other => panic!("expected a pairing token, got {other:?}"),
            }
        };
        let update = |flags: &[&str]| {
            let arguments = [&["admin", "worker", "update", "--machine=nixos"], flags];
            match parse(&arguments.concat())? {
                crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                    crate::commands::WorkerCommand::Update(args),
                )) => Ok::<_, crate::commands::UsageError>(args.patch.code_rule),
                other => panic!("expected a worker update, got {other:?}"),
            }
        };
        let named = |slugs: &[&str]| {
            let slugs = slugs.iter().map(|&slug| slug.to_owned()).collect();
            database::types::ci::CodeRule::NamedProjects(
                database::types::ci::CodeProjects::parse(slugs).unwrap(),
            )
        };
        for (flags, rule) in [
            (&["--accept", "any-run"][..], database::types::ci::CodeRule::AnyRun),
            (&["--accept=person-pushed"][..], database::types::ci::CodeRule::PersonPushed),
            (&["--accept=nothing"][..], named(&[])),
            (&["--accept-project", "elo", "--accept-project=lune"][..], named(&["elo", "lune"])),
        ] {
            assert_eq!(create(flags), Ok(rule.clone()), "{flags:?}");
            assert_eq!(update(flags), Ok(Some(rule)), "{flags:?}");
        }
        assert_eq!(create(&[]), Ok(named(&[])));
        assert_eq!(update(&["--pause"]), Ok(None));
        for bad in [
            &["--accept"][..],
            &["--accept=everything"][..],
            &["--accept=nothing", "--accept=any-run"][..],
            &["--accept=any-run", "--accept-project=elo"][..],
            &["--accept-project"][..],
            &["--accept-project=Bad Slug"][..],
            &["--accept-project=elo", "--accept-project=elo"][..],
        ] {
            assert!(create(bad).is_err(), "{bad:?}");
            assert!(update(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn parses_pairing_token_and_worker_admin_commands() {
        let parsed = parse(&[
            "admin",
            "pairing-token",
            "create",
            "--machine",
            "homelab-2",
            "--ttl",
            "24h",
            "--label",
            "nix",
            "--label=homelab-2",
        ])
        .unwrap();
        assert_eq!(
            parsed,
            crate::commands::Command::Admin(crate::commands::AdminCommand::PairingToken(
                crate::commands::PairingTokenCommand::Create(
                    crate::commands::PairingTokenCreateArgs {
                        machine: database::types::WorkerName::try_from("homelab-2").unwrap(),
                        ttl: database::queries::ci_workers::PairingTokenTtl::try_new(
                            std::time::Duration::from_hours(24),
                        )
                        .unwrap(),
                        labels: database::types::ci::Labels::parse(vec![
                            "nix".to_owned(),
                            "homelab-2".to_owned(),
                        ])
                        .unwrap(),
                        code_rule: database::types::ci::CodeRule::default(),
                    }
                )
            ))
        );

        let default_ttl =
            parse(&["admin", "pairing-token", "create", "--machine=desktop"]).unwrap();
        assert_eq!(
            default_ttl,
            crate::commands::Command::Admin(crate::commands::AdminCommand::PairingToken(
                crate::commands::PairingTokenCommand::Create(
                    crate::commands::PairingTokenCreateArgs {
                        machine: database::types::WorkerName::try_from("desktop").unwrap(),
                        ttl: database::queries::ci_workers::PairingTokenTtl::try_new(
                            features::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
                        )
                        .unwrap(),
                        labels: database::types::ci::Labels::empty(),
                        code_rule: database::types::ci::CodeRule::default(),
                    }
                )
            ))
        );

        assert_eq!(
            parse(&["admin", "worker", "list"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                crate::commands::WorkerCommand::List
            )))
        );
        assert_eq!(
            parse(&["admin", "worker", "revoke", "--machine", "homelab-2"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                crate::commands::WorkerCommand::Revoke {
                    machine: database::types::WorkerName::try_from("homelab-2").unwrap(),
                }
            )))
        );
        assert_eq!(
            parse(&[
                "admin",
                "worker",
                "update",
                "--machine",
                "nixos",
                "--pause",
                "--drain",
                "--max-concurrency",
                "4",
                "--label",
                "workstation",
                "--label=nix",
            ]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                crate::commands::WorkerCommand::Update(crate::commands::WorkerUpdateArgs {
                    machine: database::types::WorkerName::try_from("nixos").unwrap(),
                    patch: database::queries::ci_workers::WorkerUpdate {
                        paused: Some(true),
                        max_concurrency: Some(
                            database::types::ci::MaxConcurrency::try_new(4).unwrap(),
                        ),
                        labels: Some(
                            database::types::ci::Labels::parse(vec![
                                "workstation".to_owned(),
                                "nix".to_owned(),
                            ])
                            .unwrap(),
                        ),
                        drain: Some(true),
                        fallback: None,
                        code_rule: None,
                        scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                    },
                }),
            )))
        );
        assert_eq!(
            parse(&["admin", "worker", "update", "--machine=nixos", "--resume"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                crate::commands::WorkerCommand::Update(crate::commands::WorkerUpdateArgs {
                    machine: database::types::WorkerName::try_from("nixos").unwrap(),
                    patch: database::queries::ci_workers::WorkerUpdate {
                        paused: Some(false),
                        max_concurrency: None,
                        labels: None,
                        drain: None,
                        fallback: None,
                        code_rule: None,
                        scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                    },
                }),
            )))
        );
        assert_eq!(
            parse(&["admin", "worker", "update", "--machine", "homelab-2", "--fallback"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                crate::commands::WorkerCommand::Update(crate::commands::WorkerUpdateArgs {
                    machine: database::types::WorkerName::try_from("homelab-2").unwrap(),
                    patch: database::queries::ci_workers::WorkerUpdate {
                        paused: None,
                        max_concurrency: None,
                        labels: None,
                        drain: None,
                        fallback: Some(true),
                        code_rule: None,
                        scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                    },
                }),
            )))
        );
        assert_eq!(
            parse(&["admin", "worker", "update", "--machine=homelab-2", "--no-fallback"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                crate::commands::WorkerCommand::Update(crate::commands::WorkerUpdateArgs {
                    machine: database::types::WorkerName::try_from("homelab-2").unwrap(),
                    patch: database::queries::ci_workers::WorkerUpdate {
                        paused: None,
                        max_concurrency: None,
                        labels: None,
                        drain: None,
                        fallback: Some(false),
                        code_rule: None,
                        scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                    },
                }),
            )))
        );
        assert_eq!(
            parse(&[
                "admin",
                "worker",
                "update",
                "--machine",
                "homelab-2",
                "--budget-cores-millicores",
                "12000",
                "--budget-memory-mib",
                "12288",
                "--budget-max-jobs",
                "8",
                "--budget-memory-floor-mib",
                "2048",
            ]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                crate::commands::WorkerCommand::Update(crate::commands::WorkerUpdateArgs {
                    machine: database::types::WorkerName::try_from("homelab-2").unwrap(),
                    patch: database::queries::ci_workers::WorkerUpdate {
                        paused: None,
                        max_concurrency: None,
                        labels: None,
                        drain: None,
                        fallback: None,
                        code_rule: None,
                        scheduling:
                            database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
                                budget: database::queries::ci_workers::WorkerBudget::try_from_raw(
                                    12_000,
                                    12_288,
                                    Some(8),
                                    Some(2_048),
                                )
                                .unwrap(),
                                enable: Some(true),
                            },
                    },
                }),
            )))
        );
        let fixed_slots = database::queries::ci_workers::WorkerSchedulingUpdate::SwitchToFixedSlots;
        assert_eq!(
            parse(&["admin", "worker", "update", "--machine=homelab-2", "--fixed-slots"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Worker(
                crate::commands::WorkerCommand::Update(crate::commands::WorkerUpdateArgs {
                    machine: database::types::WorkerName::try_from("homelab-2").unwrap(),
                    patch: database::queries::ci_workers::WorkerUpdate {
                        paused: None,
                        max_concurrency: None,
                        labels: None,
                        drain: None,
                        fallback: None,
                        code_rule: None,
                        scheduling: fixed_slots,
                    },
                }),
            )))
        );
        assert!(
            parse(&[
                "admin",
                "worker",
                "update",
                "--machine=homelab-2",
                "--budget",
                "--fixed-slots"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "admin",
                "worker",
                "update",
                "--machine=homelab-2",
                "--clear-budget",
                "--budget-cores-millicores=4000",
                "--budget-memory-mib=4096",
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "admin",
                "worker",
                "update",
                "--machine=homelab-2",
                "--budget-cores-millicores=4000",
            ])
            .is_err()
        );

        for bad in [
            &["admin", "pairing-token"][..],
            &["admin", "pairing-token", "delete"][..],
            &["admin", "pairing-token", "create"][..],
            &["admin", "pairing-token", "create", "--machine", "homelab-2", "--ttl", "25h"][..],
            &["admin", "pairing-token", "create", "--machine", "homelab-2", "--ttl", "0s"][..],
            &[
                "admin",
                "pairing-token",
                "create",
                "--machine",
                "homelab-2",
                "--ttl",
                "1s1s1s1s1s1s1s1s1s1s1s1s1s1s1s1s1s",
            ][..],
            &["admin", "pairing-token", "create", "--machine", "BAD_NAME"][..],
            &["admin", "worker"][..],
            &["admin", "worker", "delete"][..],
            &["admin", "worker", "list", "extra"][..],
            &["admin", "worker", "revoke"][..],
            &["admin", "worker", "revoke", "--machine", "BAD_NAME"][..],
            &["admin", "worker", "update"][..],
            &["admin", "worker", "update", "--machine", "nixos"][..],
            &["admin", "worker", "update", "--machine", "BAD_NAME", "--pause"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--pause", "--resume"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--pause", "--pause"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--drain", "--drain"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--fallback", "--fallback"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--no-fallback", "--no-fallback"]
                [..],
            &["admin", "worker", "update", "--machine", "nixos", "--fallback", "--no-fallback"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--max-concurrency", "0"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--max-concurrency", "257"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--max-concurrency", "abc"][..],
            &["admin", "worker", "update", "--machine", "nixos", "--label", "BAD LABEL"][..],
            &[
                "admin",
                "worker",
                "update",
                "--machine",
                "nixos",
                "--label",
                "nix",
                "--label",
                "nix",
            ][..],
            &["admin", "worker", "update", "--machine", "nixos", "--unknown"][..],
        ] {
            let error = parse(bad).unwrap_err();
            assert!(error.to_string().ends_with(crate::commands::USAGE), "{bad:?}: {error}");
        }
    }

    #[tokio::test]
    async fn pairing_token_create_binds_machine_and_worker_revoke_allows_repair() {
        let (_test_database, database, sessions, _client) = setup().await;
        let machine = database::types::WorkerName::try_from("homelab-2").unwrap();
        let args = crate::commands::PairingTokenCreateArgs {
            machine: machine.clone(),
            ttl: database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_hours(1),
            )
            .unwrap(),
            labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
            code_rule: database::types::ci::CodeRule::default(),
        };
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        crate::commands::pairing_token_create(
            &database,
            &sessions,
            &args,
            &mut stdout,
            &mut stderr,
        )
        .await
        .unwrap();
        let stdout_text = String::from_utf8(stdout).unwrap();
        assert!(stdout_text.ends_with('\n'), "{stdout_text:?}");
        assert_eq!(stdout_text.lines().count(), 1, "{stdout_text:?}");
        let token = stdout_text.trim().to_owned();
        assert_ne!(token, "");
        assert!(token.bytes().all(|byte| byte.is_ascii_graphic()), "{token:?}");
        let stderr_text = String::from_utf8(stderr).unwrap();
        assert!(stderr_text.contains("homelab-2"), "{stderr_text}");

        let pool = database.pool();
        let hardware = database::queries::ci_workers::WorkerHardware {
            cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
            memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
            disk_free_mib: database::types::NonNegativeBigint::try_from(1000).unwrap(),
        };
        let capabilities = database::types::ci::WorkerCapabilities::new(
            database::types::ci::NixCapability::Available { eval_jobs: false },
            false,
            false,
        );
        let max_concurrency = database::types::ci::MaxConcurrency::try_new(2).unwrap();

        let wrong_machine = database::within(
            database::Budget::of(1),
            features::ci_workers::pair_worker(
                &pool,
                &token,
                database::types::WorkerName::try_from("other-box").unwrap(),
                database::types::ci::WorkerTarget::X86_64Linux,
                hardware,
                capabilities,
                database::types::ci::Labels::empty(),
                max_concurrency,
                true,
            ),
        )
        .await
        .unwrap();
        assert!(matches!(wrong_machine, features::ci_workers::PairOutcome::MachineMismatch));

        let paired = database::within(
            database::Budget::of(1),
            features::ci_workers::pair_worker(
                &pool,
                &token,
                machine.clone(),
                database::types::ci::WorkerTarget::X86_64Linux,
                hardware,
                capabilities,
                database::types::ci::Labels::empty(),
                max_concurrency,
                true,
            ),
        )
        .await
        .unwrap();
        assert!(matches!(paired, features::ci_workers::PairOutcome::Paired { .. }));

        let mut list_out = Vec::new();
        crate::commands::worker_list(&database, &sessions, &mut list_out).await.unwrap();
        let listed = String::from_utf8(list_out).unwrap();
        assert!(listed.contains("\thomelab-2\tonline\tlinux/x86_64\t"), "{listed}");

        let mut revoke_out = Vec::new();
        crate::commands::worker_revoke(&database, &sessions, &machine, &mut revoke_out)
            .await
            .unwrap();
        let revoked_text = String::from_utf8(revoke_out).unwrap();
        assert!(revoked_text.starts_with("revoked worker homelab-2 "), "{revoked_text}");

        let repeat =
            crate::commands::worker_revoke(&database, &sessions, &machine, &mut Vec::new())
                .await
                .unwrap_err();
        assert!(repeat.contains("already revoked"), "{repeat}");

        let mut second_token_out = Vec::new();
        crate::commands::pairing_token_create(
            &database,
            &sessions,
            &args,
            &mut second_token_out,
            &mut Vec::new(),
        )
        .await
        .unwrap();
        let second_token = String::from_utf8(second_token_out).unwrap().trim().to_owned();
        let repaired = database::within(
            database::Budget::of(1),
            features::ci_workers::pair_worker(
                &pool,
                &second_token,
                machine,
                database::types::ci::WorkerTarget::X86_64Linux,
                hardware,
                capabilities,
                database::types::ci::Labels::empty(),
                max_concurrency,
                true,
            ),
        )
        .await
        .unwrap();
        assert!(matches!(repaired, features::ci_workers::PairOutcome::Paired { .. }));
    }

    #[tokio::test]
    async fn worker_update_updates_active_worker_and_rejects_unknown_or_revoked() {
        let (_test_database, database, sessions, _client) = setup().await;
        let machine = database::types::WorkerName::try_from("nixos").unwrap();
        let unknown = database::types::WorkerName::try_from("missing-box").unwrap();

        let unknown_err = crate::commands::worker_update(
            &database,
            &sessions,
            &crate::commands::WorkerUpdateArgs {
                machine: unknown,
                patch: database::queries::ci_workers::WorkerUpdate {
                    paused: Some(true),
                    max_concurrency: None,
                    labels: None,
                    drain: None,
                    fallback: None,
                    code_rule: None,
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                },
            },
            &mut Vec::new(),
        )
        .await
        .unwrap_err();
        assert!(unknown_err.contains("no worker has that machine name"), "{unknown_err}");

        let token_args = crate::commands::PairingTokenCreateArgs {
            machine: machine.clone(),
            ttl: database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_hours(1),
            )
            .unwrap(),
            labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
            code_rule: database::types::ci::CodeRule::default(),
        };
        let mut token_out = Vec::new();
        crate::commands::pairing_token_create(
            &database,
            &sessions,
            &token_args,
            &mut token_out,
            &mut Vec::new(),
        )
        .await
        .unwrap();
        let token = String::from_utf8(token_out).unwrap().trim().to_owned();

        let pool = database.pool();
        let hardware = database::queries::ci_workers::WorkerHardware {
            cpu_cores: database::types::PositiveInteger::try_from(12).unwrap(),
            memory_mib: database::types::PositiveInteger::try_from(32768).unwrap(),
            disk_free_mib: database::types::NonNegativeBigint::try_from(10000).unwrap(),
        };
        let capabilities = database::types::ci::WorkerCapabilities::new(
            database::types::ci::NixCapability::Available { eval_jobs: false },
            false,
            false,
        );
        let paired = database::within(
            database::Budget::of(1),
            features::ci_workers::pair_worker(
                &pool,
                &token,
                machine.clone(),
                database::types::ci::WorkerTarget::X86_64Linux,
                hardware,
                capabilities,
                database::types::ci::Labels::empty(),
                database::types::ci::MaxConcurrency::try_new(2).unwrap(),
                true,
            ),
        )
        .await
        .unwrap();
        assert!(matches!(paired, features::ci_workers::PairOutcome::Paired { .. }));

        let mut update_out = Vec::new();
        crate::commands::worker_update(
            &database,
            &sessions,
            &crate::commands::WorkerUpdateArgs {
                machine: machine.clone(),
                patch: database::queries::ci_workers::WorkerUpdate {
                    paused: Some(true),
                    max_concurrency: Some(database::types::ci::MaxConcurrency::try_new(4).unwrap()),
                    labels: Some(
                        database::types::ci::Labels::parse(vec![
                            "workstation".to_owned(),
                            "nix".to_owned(),
                        ])
                        .unwrap(),
                    ),
                    drain: Some(true),
                    fallback: Some(true),
                    code_rule: None,
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                },
            },
            &mut update_out,
        )
        .await
        .unwrap();
        let updated_text = String::from_utf8(update_out).unwrap();
        assert!(
            updated_text.contains(
                "status=draining, paused=true, fallback=true, max_concurrency=4, \
                 scheduling=fixed_slots, budget_limit=undeclared, labels=workstation,nix"
            ),
            "{updated_text}"
        );

        let mut list_out = Vec::new();
        crate::commands::worker_list(&database, &sessions, &mut list_out).await.unwrap();
        let listed = String::from_utf8(list_out).unwrap();
        assert!(listed.contains("\tnixos\tdraining\tlinux/x86_64\t"), "{listed}");
        assert!(listed.contains("\tfallback\n"), "{listed}");

        let mut cleared_out = Vec::new();
        crate::commands::worker_update(
            &database,
            &sessions,
            &crate::commands::WorkerUpdateArgs {
                machine: machine.clone(),
                patch: database::queries::ci_workers::WorkerUpdate {
                    paused: None,
                    max_concurrency: None,
                    labels: None,
                    drain: None,
                    fallback: Some(false),
                    code_rule: None,
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                },
            },
            &mut cleared_out,
        )
        .await
        .unwrap();
        let cleared_text = String::from_utf8(cleared_out).unwrap();
        assert!(cleared_text.contains("fallback=false"), "{cleared_text}");

        crate::commands::worker_revoke(&database, &sessions, &machine, &mut Vec::new())
            .await
            .unwrap();
        let revoked_err = crate::commands::worker_update(
            &database,
            &sessions,
            &crate::commands::WorkerUpdateArgs {
                machine,
                patch: database::queries::ci_workers::WorkerUpdate {
                    paused: Some(false),
                    max_concurrency: None,
                    labels: None,
                    drain: None,
                    fallback: None,
                    code_rule: None,
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                },
            },
            &mut Vec::new(),
        )
        .await
        .unwrap_err();
        assert!(revoked_err.contains("cannot update a revoked worker"), "{revoked_err}");
    }

    #[test]
    fn parses_the_sentinel_commands_and_refuses_the_rest() {
        assert_eq!(
            parse(&["sentinel", "sweep"]),
            Ok(crate::commands::Command::Sentinel(crate::commands::SentinelCommand::Sweep))
        );
        let admin = |args: &[&str]| match parse(args) {
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Sentinel(
                command,
            ))) => command,
            other => panic!("{args:?} parsed as {other:?}"),
        };
        assert_eq!(
            admin(&["admin", "sentinel", "status"]),
            crate::commands::AdminSentinelCommand::Status
        );
        assert_eq!(
            admin(&["admin", "sentinel", "pause", "--reason", " noisy deploy "]),
            crate::commands::AdminSentinelCommand::Pause {
                reason: "noisy deploy".to_owned().try_into().unwrap()
            }
        );
        assert_eq!(
            admin(&["admin", "sentinel", "pause"]),
            crate::commands::AdminSentinelCommand::Pause {
                reason: crate::commands::PAUSE_REASON_DEFAULT.to_owned().try_into().unwrap()
            }
        );
        assert_eq!(
            admin(&["admin", "sentinel", "resume"]),
            crate::commands::AdminSentinelCommand::Resume
        );
        assert_eq!(
            admin(&["admin", "sentinel", "list"]),
            crate::commands::AdminSentinelCommand::List
        );
        assert_eq!(
            admin(&["admin", "sentinel", "file", "00000000000000ab"]),
            crate::commands::AdminSentinelCommand::File {
                fingerprint: database::types::sentinel::SentinelFingerprint::parse(
                    "00000000000000ab".to_owned()
                )
                .unwrap()
            }
        );
        let long = "x".repeat(features::sentinel::suggestions::PAUSE_REASON_CHARS_MAX + 1);
        for args in [
            &["sentinel"][..],
            &["sentinel", "other"][..],
            &["sentinel", "sweep", "--act"][..],
            &["sentinel", "sweep", "--bodies"][..],
            &["admin", "sentinel"][..],
            &["admin", "sentinel", "stop"][..],
            &["admin", "sentinel", "status", "now"][..],
            &["admin", "sentinel", "pause", "--reason"][..],
            &["admin", "sentinel", "pause", "--reason", " "][..],
            &["admin", "sentinel", "pause", "--reason", "two\nlines"][..],
            &["admin", "sentinel", "pause", "--reason", &long][..],
            &["admin", "sentinel", "file"][..],
            &["admin", "sentinel", "file", "not-a-fingerprint"][..],
        ] {
            let error = parse(args).unwrap_err();
            assert!(error.to_string().ends_with(crate::commands::USAGE), "{args:?}: {error}");
        }
    }

    #[test]
    fn sentinel_config_read_is_bounded_and_reports_missing_files() {
        let directory = std::env::temp_dir().join(format!("garimpo-cmd-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let exact = directory.join("exact.toml");
        std::fs::write(&exact, "abcde").unwrap();
        assert_eq!(garimpo::files::read_bounded(&exact, 5).unwrap(), "abcde");
        let over = garimpo::files::read_bounded(&exact, 4).unwrap_err().to_string();
        assert_eq!(over, "over 4 bytes");
        let utf8 = directory.join("utf8.toml");
        std::fs::write(&utf8, "aaaé").unwrap();
        assert_eq!(garimpo::files::read_bounded(&utf8, 3).unwrap_err().to_string(), "over 3 bytes");
        assert!(garimpo::files::read_bounded(&directory.join("missing.toml"), 10).is_err());
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn model_budget_state_file_starts_empty_persists_atomically_and_fails_closed_on_corruption() {
        let directory =
            std::env::temp_dir().join(format!("garimpo-model-state-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let state = directory.join("calls.json");
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400);

        let mut loaded = crate::commands::load_model_budget(Some(&state), 2, now).unwrap();
        assert_eq!(loaded.used(now), 0);
        assert!(loaded.try_reserve(now));
        crate::commands::save_model_budget(&state, &loaded, now).unwrap();

        let reloaded = crate::commands::load_model_budget(Some(&state), 2, now).unwrap();
        assert_eq!(reloaded.used(now), 1);
        assert_eq!(reloaded.remaining(now), 1);

        std::fs::write(&state, "corrupt json").unwrap();
        let error = crate::commands::load_model_budget(Some(&state), 2, now).unwrap_err();
        assert!(error.starts_with("SENTINEL_MODEL_STATE_FILE="), "{error}");

        let missing_parent = directory.join("nonexistent-dir").join("calls.json");
        let parent_err =
            crate::commands::load_model_budget(Some(&missing_parent), 2, now).unwrap_err();
        assert!(parent_err.contains("parent directory"), "{parent_err}");

        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn parses_integrations_commands_and_refuses_bad_arguments() {
        let command = |scratch_url_file: Option<&str>| {
            Ok(crate::commands::Command::Integrations(crate::commands::IntegrationsCommand {
                directory: "examples".into(),
                scratch_url_file: scratch_url_file.map(Into::into),
            }))
        };
        assert_eq!(parse(&["integrations", "check", "examples"]), command(None));
        assert_eq!(
            parse(&["integrations", "test", "examples", "--scratch-url-file", "url"]),
            command(Some("url"))
        );
        for refused in [
            &["integrations"][..],
            &["integrations", "check"][..],
            &["integrations", "check", "--help"][..],
            &["integrations", "check", "examples", "more"][..],
            &["integrations", "test", "examples"][..],
            &["integrations", "test", "examples", "--scratch-url", "postgres://x"][..],
        ] {
            assert_eq!(
                parse(refused),
                Err(crate::commands::UsageError::InvalidIntegrationsArgs),
                "{refused:?}"
            );
        }
    }

    #[tokio::test]
    async fn integrations_are_described_and_their_saved_queries_tested() {
        let name = format!("garimpo-integrations-command-{}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        std::fs::create_dir_all(directory.join("fixtures")).unwrap();
        let test_database = database::testing::test_database().await;
        let url_file = directory.join("url");
        std::fs::write(&url_file, test_database.url()).unwrap();
        let config = include_str!("../examples/integrations/palheiro.toml");
        let fixtures = include_str!("../examples/integrations/fixtures/palheiro.toml");
        let run = async |config: &str, scratch_url_file: Option<&std::path::Path>| {
            std::fs::write(directory.join("palheiro.toml"), config).unwrap();
            std::fs::write(directory.join("fixtures/palheiro.toml"), fixtures).unwrap();
            let command = crate::commands::IntegrationsCommand {
                directory: directory.clone(),
                scratch_url_file: scratch_url_file.map(Into::into),
            };
            let mut out = Vec::new();
            let code = crate::commands::integrations(command, &mut out).await.unwrap();
            (code == std::process::ExitCode::SUCCESS, String::from_utf8(out).unwrap())
        };
        let (passed, said) = run(config, None).await;
        assert!(passed, "{said}");
        assert!(said.starts_with("palheiro: How many games start and finish"), "{said}");
        assert!(said.contains("  ok: panics: it panicked once\n"), "{said}");
        assert!(said.contains("not run: 5 SQL cases"), "{said}");
        let (passed, said) = run(config, Some(&url_file)).await;
        assert!(passed && !said.contains("not run"), "{said}");
        let (passed, said) =
            run(&config.replace("threshold = 250", "threshold = 999"), Some(&url_file)).await;
        assert!(!passed, "{said}");
        let expected = "  FAILED: slowest-queries: a frequent query is slow: stayed quiet";
        assert!(said.contains(expected), "{said}");
        let (passed, said) = run(&config.replace("[github]", "[gitlab]"), None).await;
        assert!(!passed && said.contains("palheiro.toml: invalid TOML: unknown field"), "{said}");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn parses_admin_insight_create_and_list_commands() {
        let parse = |args: &[&str]| {
            crate::commands::Command::parse(args.iter().map(std::ffi::OsString::from))
        };

        let created = parse(&[
            "admin",
            "insight",
            "create",
            "--project",
            "garimpo",
            "--metric",
            "job_duration_p95",
            "--scope",
            "check:nix-flake-check",
            "--issue",
            "42",
        ])
        .unwrap();
        let crate::commands::Command::Admin(crate::commands::AdminCommand::Insight(
            crate::commands::InsightCommand::Create(args),
        )) = created
        else {
            panic!("expected insight create command, got {created:?}");
        };
        assert_eq!(args.project.as_str(), "garimpo");
        assert_eq!(args.target.metric(), database::types::insights::InsightMetric::JobDurationP95);
        assert_eq!(args.target.scope().to_string(), "check:nix-flake-check");
        assert_eq!(args.issue.map(|n| *n), Some(42));
        assert_eq!(args.reflect_window_days.days(), 7);
        assert_eq!(args.reflect_min_runs.runs(), 50);

        let machine_cmd = parse(&[
            "admin",
            "insight",
            "create",
            "--project=garimpo",
            "--metric=worker_utilisation",
            "--scope=machine:homelab-2",
            "--issue=#99",
            "--title=Reduce worker saturation",
            "--action=Split heavy flake checks",
            "--window-days=14",
            "--min-runs=25",
            "--threshold=0.15",
            "--baseline-days=21",
        ])
        .unwrap();
        let crate::commands::Command::Admin(crate::commands::AdminCommand::Insight(
            crate::commands::InsightCommand::Create(args),
        )) = machine_cmd
        else {
            panic!("expected insight create command");
        };
        assert_eq!(args.target.scope().to_string(), "machine:homelab-2");
        assert_eq!(args.issue.map(|n| *n), Some(99));
        assert_eq!(args.title.as_str(), "Reduce worker saturation");
        assert_eq!(args.action.as_str(), "Split heavy flake checks");
        assert_eq!(args.baseline_days.days(), 21);
        assert_eq!(args.reflect_window_days.days(), 14);
        assert_eq!(args.reflect_min_runs.runs(), 25);

        let listed = parse(&["admin", "insight", "list", "--project", "garimpo"]).unwrap();
        assert!(matches!(
            listed,
            crate::commands::Command::Admin(crate::commands::AdminCommand::Insight(
                crate::commands::InsightCommand::List { project: Some(_) }
            ))
        ));
        let listed_all = parse(&["admin", "insight", "list"]).unwrap();
        assert!(matches!(
            listed_all,
            crate::commands::Command::Admin(crate::commands::AdminCommand::Insight(
                crate::commands::InsightCommand::List { project: None }
            ))
        ));

        for bad in [
            &["admin", "insight"][..],
            &["admin", "insight", "delete"][..],
            &["admin", "insight", "create", "--project", "garimpo"][..],
            &[
                "admin",
                "insight",
                "create",
                "--project",
                "garimpo",
                "--metric",
                "worker_utilisation",
                "--scope",
                "check:clippy",
            ][..],
            &[
                "admin",
                "insight",
                "create",
                "--project",
                "garimpo",
                "--metric",
                "run_duration_p95",
                "--scope",
                "machine:homelab-2",
            ][..],
            &[
                "admin",
                "insight",
                "create",
                "--project",
                "garimpo",
                "--metric",
                "flaky_rate",
                "--scope",
                "project",
                "--issue",
                "0",
            ][..],
        ] {
            let error = parse(bad).unwrap_err();
            assert!(error.to_string().ends_with(crate::commands::USAGE), "{bad:?}: {error}");
        }
    }

    #[test]
    fn parses_admin_cache_commands_and_rejects_bad_arguments() {
        let parse = |args: &[&str]| {
            crate::commands::Command::parse(args.iter().map(std::ffi::OsString::from))
        };
        assert_eq!(
            parse(&["admin", "cache", "import", "main", "/nix/store/a", "/nix/store/b"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Cache(
                crate::commands::CacheCommand::Import {
                    cache: "main".parse().unwrap(),
                    paths: vec!["/nix/store/a".to_owned(), "/nix/store/b".to_owned()],
                }
            )))
        );
        assert_eq!(
            parse(&["admin", "cache", "public-key", "main"]),
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Cache(
                crate::commands::CacheCommand::PublicKey { cache: "main".parse().unwrap() }
            )))
        );

        let key = "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY=";
        let upstream = |args: &[&str]| match parse(args) {
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Cache(
                crate::commands::CacheCommand::Upstream { cache, replace },
            ))) => {
                assert_eq!(cache.as_str(), "main");
                replace.map(|keys| keys.as_slice().iter().map(ToString::to_string).collect())
            },
            other => panic!("{other:?}"),
        };
        assert_eq!(upstream(&["admin", "cache", "upstream", "main"]), None);
        assert_eq!(
            upstream(&["admin", "cache", "upstream", "main", "--none"]),
            Some(Vec::<String>::new())
        );
        assert_eq!(
            upstream(&["admin", "cache", "upstream", "main", key]),
            Some(vec![key.to_owned()])
        );
        let machine = |words: &[&str]| match parse(words) {
            Ok(crate::commands::Command::Admin(crate::commands::AdminCommand::Cache(
                crate::commands::CacheCommand::Machine(command),
            ))) => command,
            other => panic!("unexpected command {other:?}"),
        };
        assert_eq!(
            machine(&["admin", "cache", "machine", "add", "desktop", key]),
            crate::commands::CacheMachineCommand::Add {
                name: "desktop".parse().unwrap(),
                key: database::types::nix_cache::NixMachineKey::parse(key).unwrap(),
            }
        );
        assert_eq!(
            machine(&["admin", "cache", "machine", "list"]),
            crate::commands::CacheMachineCommand::List
        );
        assert_eq!(
            machine(&["admin", "cache", "machine", "revoke", "desktop"]),
            crate::commands::CacheMachineCommand::Revoke { name: "desktop".parse().unwrap() }
        );
        let own = key.replace("cache.nixos.org-1", "main");
        for bad in [
            &["admin", "cache"][..],
            &["admin", "cache", "unknown"][..],
            &["admin", "cache", "import"][..],
            &["admin", "cache", "import", "main"][..],
            &["admin", "cache", "import", "BadCache", "/nix/store/a"][..],
            &["admin", "cache", "import", "main", ""][..],
            &["admin", "cache", "public-key"][..],
            &["admin", "cache", "public-key", "main", "extra"][..],
            &["admin", "cache", "public-key", "BadCache"][..],
            &["admin", "cache", "machine"][..],
            &["admin", "cache", "machine", "add", "desktop"][..],
            &["admin", "cache", "machine", "add", "Desk top", key][..],
            &["admin", "cache", "machine", "add", "desktop", "key"][..],
            &["admin", "cache", "machine", "list", "extra"][..],
            &["admin", "cache", "machine", "revoke"][..],
            &["admin", "cache", "upstream"][..],
            &["admin", "cache", "upstream", "BadCache"][..],
            &["admin", "cache", "upstream", "main", "--none", key][..],
            &["admin", "cache", "upstream", "main", key, key][..],
            &["admin", "cache", "upstream", "main", &key[..key.len() - 1]][..],
            &["admin", "cache", "upstream", "main", &own][..],
        ] {
            let error = parse(bad).unwrap_err();
            assert!(error.to_string().ends_with(crate::commands::USAGE), "{bad:?}: {error}");
        }
    }
}
