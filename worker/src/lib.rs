pub mod batch;
pub mod client;
pub mod config;
pub mod logs;
pub mod nix;
pub mod pipeline;
pub mod secrets;
pub mod step;

#[expect(
    clippy::pedantic,
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "it is generated from proto/garimpo/v1, so there is nothing here to change"
)]
pub mod proto {
    tonic::include_proto!("garimpo.v1");
}

pub mod agent;
mod job;
pub mod options;
mod process;
mod upload;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
usage: garimpo-worker <command> [options]

commands:
  info                        show detected machine capabilities and nix system
  pair [options]              pair this machine with a garimpo server (--server, --token)
  run [options]               pair with garimpo, then lease and run jobs until SIGTERM
  run-fleet [options]         run the fleet worker daemon (--config, --poll-interval, --once)
  validate-config [path]      parse and validate a ci.toml file
  eval-nix <repo> [options]   stream ReportEvalJobs JSON for a flake repository
  run-local <repo> [options]  execute Nix checks and ci.toml steps locally
  run-batch [options]         execute a batch RunSpec via k8s, podman (--network=none), or local
  --version                   print garimpo-worker version
  --help                      show this help message

options (run):
  --server <url>              garimpo's gRPC endpoint, as http://garimpo:50051 (required)
  --name <name>               the name this worker pairs under (required)
  --state-dir <dir>           holds the credential (0600) and the job scratch dirs (required)
  --token-file <file>         a pairing token, exchanged once for the credential
  --github-token-file <file>  a token git sends to the --git-base-url host to clone
  --max-concurrency <n>       jobs run at once, 1..=256 (default: 1)
  --label <label>             a label to pair with (repeatable)
  --command <args>            what each job runs in its checkout, split on whitespace with
                              no shell (default: \"nix flake check -L\")
  --git-base-url <url>        clones <url>/<owner>/<repo>.git (default: https://github.com)
  --lease-ttl-secs <n>        each lease's life, renewed at a third of it (default: 30)
  --job-timeout-secs <n>      a job's time before it is killed as timed out (default: 10800)

options (eval-nix / run-local):
  --flake-ref <ref>           override flake reference (default: .)
  --system <nix-system>       override target Nix system
  --extra-output <attr>       evaluate an additional flake attribute (repeatable)
  --memory-ceiling-mib <mib>  Nix daemon memory ceiling in MiB (default: 8192)
  --nix-eval-jobs <bin>       path or name of nix-eval-jobs binary
  --nix-binary <bin>          path or name of nix binary (run-local)
  --branch <ref>              branch or ref name for when filters (run-local)
  --event <event>             trigger event: push|pull_request|tag|workflow_dispatch|schedule

options (run-batch):
  --backend <k8s|podman|local>  batch runner backend
  --spec <path>                 path to RunSpec JSON
  --data-dir <path>             persistent artifact/corpus data directory
  --namespace <ns>              Kubernetes namespace (--backend k8s)
  --node-name <node>            Kubernetes node name (--backend k8s)
  --pvc-name <pvc>              Kubernetes PVC name (--backend k8s)
  --podman-bin <path>           path to podman binary (--backend podman)";

const CLI_ARGS_MAX: usize = 64;

const _: () = assert!(matches!(VERSION.as_bytes(), [_, ..]));
const _: () = assert!(matches!(USAGE.as_bytes(), [_, ..]));
const _: () =
    assert!(NixSystem::from_rust_target(std::env::consts::ARCH, std::env::consts::OS).is_some());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairOptions {
    pub server: String,
    pub token: String,
    pub name: Option<String>,
    pub config: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonOptions {
    pub config: Option<std::path::PathBuf>,
    pub poll_interval_secs: u64,
    pub heartbeat_interval_secs: u64,
    pub once: bool,
}

impl Default for DaemonOptions {
    fn default() -> Self {
        Self { config: None, poll_interval_secs: 5, heartbeat_interval_secs: 20, once: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalNixArgs {
    pub repo_path: std::path::PathBuf,
    pub flake_ref: Option<String>,
    pub system: Option<NixSystem>,
    pub extra_outputs: Vec<crate::config::FlakeAttr>,
    pub memory_ceiling_mib: std::num::NonZeroU32,
    pub nix_eval_jobs_binary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLocalArgs {
    pub repo_path: std::path::PathBuf,
    pub flake_ref: Option<String>,
    pub system: Option<NixSystem>,
    pub branch: String,
    pub event: crate::config::TriggerEvent,
    pub extra_outputs: Vec<crate::config::FlakeAttr>,
    pub memory_ceiling_mib: std::num::NonZeroU32,
    pub nix_eval_jobs_binary: String,
    pub nix_binary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Info,
    Pair(PairOptions),
    RunFleet(DaemonOptions),
    ValidateConfig {
        path: std::path::PathBuf,
    },
    EvalNix(EvalNixArgs),
    RunLocal(RunLocalArgs),
    RunBatch {
        backend: crate::batch::BatchBackend,
        spec_path: std::path::PathBuf,
        data_dir: std::path::PathBuf,
    },
    Version,
    Help,
    Run(Box<crate::options::RunOptions>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageError {
    MissingCommand,
    NonUtf8Argument,
    UnknownCommand(String),
    UnexpectedArgument(String),
    MissingOptionValue(&'static str),
    MissingRequiredOption(&'static str),
    InvalidOptionValue { option: &'static str, value: String },
    InvalidOption(String),
    Run(crate::options::OptionError),
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingCommand => write!(f, "missing command\n\n{USAGE}"),
            Self::NonUtf8Argument => write!(f, "argument is not valid UTF-8\n\n{USAGE}"),
            Self::UnknownCommand(command) => write!(f, "unknown command: {command}\n\n{USAGE}"),
            Self::UnexpectedArgument(argument) => {
                write!(f, "unexpected argument: {argument}\n\n{USAGE}")
            },
            Self::MissingOptionValue(option) => {
                write!(f, "missing value for {option}\n\n{USAGE}")
            },
            Self::MissingRequiredOption(option) => {
                write!(f, "missing required option {option}\n\n{USAGE}")
            },
            Self::InvalidOptionValue { option, value } => {
                write!(f, "invalid value {value:?} for {option}\n\n{USAGE}")
            },
            Self::InvalidOption(message) => write!(f, "{message}\n\n{USAGE}"),
            Self::Run(error) => write!(f, "{error}\n\n{USAGE}"),
        }
    }
}

impl std::error::Error for UsageError {}

fn next_optional_utf8<I, S>(iter: &mut I) -> Result<Option<String>, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    match iter.next() {
        None => Ok(None),
        Some(value) => value
            .as_ref()
            .to_str()
            .map(|text| Some(text.to_owned()))
            .ok_or(UsageError::NonUtf8Argument),
    }
}

fn parse_pair<I, S>(iter: &mut I) -> Result<PairOptions, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut server = None;
    let mut token = None;
    let mut name = None;
    let mut config = None;

    while let Some(arg) = next_optional_utf8(iter)? {
        match arg.as_str() {
            "--server" => {
                let value = next_utf8(iter, "--server")?;
                server = Some(value);
            },
            "--token" => {
                let value = next_utf8(iter, "--token")?;
                token = Some(value);
            },
            "--name" => {
                let value = next_utf8(iter, "--name")?;
                name = Some(value);
            },
            "--config" => {
                let value = next_utf8(iter, "--config")?;
                config = Some(std::path::PathBuf::from(value));
            },
            _ => return Err(UsageError::UnexpectedArgument(arg)),
        }
    }

    let server = server.ok_or(UsageError::MissingRequiredOption("--server"))?;
    let token = token.ok_or(UsageError::MissingRequiredOption("--token"))?;
    Ok(PairOptions { server, token, name, config })
}

fn parse_run_fleet<I, S>(iter: &mut I) -> Result<DaemonOptions, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut options = DaemonOptions::default();

    while let Some(arg) = next_optional_utf8(iter)? {
        match arg.as_str() {
            "--config" => {
                let value = next_utf8(iter, "--config")?;
                options.config = Some(std::path::PathBuf::from(value));
            },
            "--poll-interval" => {
                let value = next_utf8(iter, "--poll-interval")?;
                let secs =
                    value.parse::<u64>().ok().filter(|&n| n > 0).ok_or(
                        UsageError::InvalidOptionValue { option: "--poll-interval", value },
                    )?;
                options.poll_interval_secs = secs;
            },
            "--heartbeat-interval" => {
                let value = next_utf8(iter, "--heartbeat-interval")?;
                let secs = value.parse::<u64>().ok().filter(|&n| n > 0).ok_or(
                    UsageError::InvalidOptionValue { option: "--heartbeat-interval", value },
                )?;
                options.heartbeat_interval_secs = secs;
            },
            "--once" => {
                options.once = true;
            },
            _ => return Err(UsageError::UnexpectedArgument(arg)),
        }
    }

    Ok(options)
}

impl Command {
    pub fn parse<I, S>(args: I) -> Result<Self, UsageError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let mut iter = args.into_iter();
        let Some(first) = iter.next() else {
            return Err(UsageError::MissingCommand);
        };
        let Some(first) = first.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        match first {
            "pair" => parse_pair(&mut iter).map(Self::Pair),
            "run-fleet" => parse_run_fleet(&mut iter).map(Self::RunFleet),
            "run" => parse_run(iter),
            "info" => {
                reject_extra(iter)?;
                Ok(Self::Info)
            },
            "--version" | "-V" | "version" => {
                reject_extra(iter)?;
                Ok(Self::Version)
            },
            "--help" | "-h" | "help" => {
                reject_extra(iter)?;
                Ok(Self::Help)
            },
            "validate-config" => parse_validate_config(iter),
            "eval-nix" => parse_eval_nix(iter),
            "run-local" => parse_run_local(iter),
            "run-batch" => parse_run_batch(iter),
            other => Err(UsageError::UnknownCommand(other.to_owned())),
        }
    }
}

fn reject_extra<I, S>(mut iter: I) -> Result<(), UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    if let Some(extra) = iter.next() {
        let Some(extra) = extra.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        return Err(UsageError::UnexpectedArgument(extra.to_owned()));
    }
    Ok(())
}

fn parse_run<I, S>(iter: I) -> Result<Command, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut rest = Vec::new();
    for argument in iter {
        let Some(argument) = argument.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        rest.push(argument.to_owned());
    }
    if rest.iter().any(|arg| {
        matches!(arg.as_str(), "--config" | "--poll-interval" | "--heartbeat-interval" | "--once")
    }) {
        return parse_run_fleet(&mut rest.into_iter()).map(Command::RunFleet);
    }
    let options = crate::options::RunOptions::parse(rest).map_err(UsageError::Run)?;
    Ok(Command::Run(Box::new(options)))
}

fn next_utf8<I, S>(iter: &mut I, option: &'static str) -> Result<String, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let Some(val) = iter.next() else {
        return Err(UsageError::MissingOptionValue(option));
    };
    let Some(val) = val.as_ref().to_str() else {
        return Err(UsageError::NonUtf8Argument);
    };
    Ok(val.to_owned())
}

fn parse_validate_config<I, S>(mut iter: I) -> Result<Command, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let path = match iter.next() {
        Some(arg) => {
            let Some(text) = arg.as_ref().to_str() else {
                return Err(UsageError::NonUtf8Argument);
            };
            std::path::PathBuf::from(text)
        },
        None => std::path::PathBuf::from(crate::config::CONFIG_FILE_NAME),
    };
    reject_extra(iter)?;
    Ok(Command::ValidateConfig { path })
}

const fn default_ceiling_mib() -> std::num::NonZeroU32 {
    crate::nix::HOMELAB_2_NIX_DAEMON_CEILING
}

fn parse_flake_ref_opt(option: &'static str, raw: String) -> Result<String, UsageError> {
    crate::nix::validate_flake_ref(&raw)
        .map_err(|_| UsageError::InvalidOptionValue { option, value: raw.clone() })?;
    Ok(raw)
}

fn parse_extra_output_opt(
    option: &'static str,
    raw: &str,
) -> Result<crate::config::FlakeAttr, UsageError> {
    crate::config::FlakeAttr::parse(raw)
        .map_err(|_| UsageError::InvalidOptionValue { option, value: raw.to_owned() })
}

fn parse_eval_nix<I, S>(mut iter: I) -> Result<Command, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut repo_path: Option<std::path::PathBuf> = None;
    let mut flake_ref = None;
    let mut system = None;
    let mut extra_outputs = Vec::new();
    let mut memory_ceiling_mib = default_ceiling_mib();
    let mut nix_eval_jobs_binary = "nix-eval-jobs".to_owned();

    while let Some(arg) = iter.next() {
        let Some(text) = arg.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        match text {
            "--flake-ref" => {
                let raw = next_utf8(&mut iter, "--flake-ref")?;
                flake_ref = Some(parse_flake_ref_opt("--flake-ref", raw)?);
            },
            "--system" => {
                let raw = next_utf8(&mut iter, "--system")?;
                system = Some(parse_nix_system_opt("--system", &raw)?);
            },
            "--extra-output" => {
                let raw = next_utf8(&mut iter, "--extra-output")?;
                extra_outputs.push(parse_extra_output_opt("--extra-output", &raw)?);
            },
            "--memory-ceiling-mib" => {
                let raw = next_utf8(&mut iter, "--memory-ceiling-mib")?;
                memory_ceiling_mib = parse_nonzero_u32_opt("--memory-ceiling-mib", &raw)?;
            },
            "--nix-eval-jobs" => {
                nix_eval_jobs_binary = next_utf8(&mut iter, "--nix-eval-jobs")?;
            },
            other if other.starts_with('-') => {
                return Err(UsageError::UnexpectedArgument(other.to_owned()));
            },
            other => {
                if repo_path.is_some() {
                    return Err(UsageError::UnexpectedArgument(other.to_owned()));
                }
                repo_path = Some(std::path::PathBuf::from(other));
            },
        }
    }

    let Some(repo_path) = repo_path else {
        return Err(UsageError::MissingOptionValue("<repo-path>"));
    };

    Ok(Command::EvalNix(EvalNixArgs {
        repo_path,
        flake_ref,
        system,
        extra_outputs,
        memory_ceiling_mib,
        nix_eval_jobs_binary,
    }))
}

fn parse_run_local<I, S>(mut iter: I) -> Result<Command, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut repo_path: Option<std::path::PathBuf> = None;
    let mut flake_ref = None;
    let mut system = None;
    let mut branch = "refs/heads/main".to_owned();
    let mut event = crate::config::TriggerEvent::Push;
    let mut extra_outputs = Vec::new();
    let mut memory_ceiling_mib = default_ceiling_mib();
    let mut nix_eval_jobs_binary = "nix-eval-jobs".to_owned();
    let mut nix_binary = "nix".to_owned();

    while let Some(arg) = iter.next() {
        let Some(text) = arg.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        match text {
            "--flake-ref" => {
                let raw = next_utf8(&mut iter, "--flake-ref")?;
                flake_ref = Some(parse_flake_ref_opt("--flake-ref", raw)?);
            },
            "--system" => {
                let raw = next_utf8(&mut iter, "--system")?;
                system = Some(parse_nix_system_opt("--system", &raw)?);
            },
            "--branch" => branch = next_utf8(&mut iter, "--branch")?,
            "--event" => {
                let raw = next_utf8(&mut iter, "--event")?;
                event = crate::config::TriggerEvent::parse(&raw)
                    .ok_or(UsageError::InvalidOptionValue { option: "--event", value: raw })?;
            },
            "--extra-output" => {
                let raw = next_utf8(&mut iter, "--extra-output")?;
                extra_outputs.push(parse_extra_output_opt("--extra-output", &raw)?);
            },
            "--memory-ceiling-mib" => {
                let raw = next_utf8(&mut iter, "--memory-ceiling-mib")?;
                memory_ceiling_mib = parse_nonzero_u32_opt("--memory-ceiling-mib", &raw)?;
            },
            "--nix-eval-jobs" => {
                nix_eval_jobs_binary = next_utf8(&mut iter, "--nix-eval-jobs")?;
            },
            "--nix-binary" => {
                nix_binary = next_utf8(&mut iter, "--nix-binary")?;
            },
            other if other.starts_with('-') => {
                return Err(UsageError::UnexpectedArgument(other.to_owned()));
            },
            other => {
                if repo_path.is_some() {
                    return Err(UsageError::UnexpectedArgument(other.to_owned()));
                }
                repo_path = Some(std::path::PathBuf::from(other));
            },
        }
    }

    let Some(repo_path) = repo_path else {
        return Err(UsageError::MissingOptionValue("<repo-path>"));
    };

    Ok(Command::RunLocal(RunLocalArgs {
        repo_path,
        flake_ref,
        system,
        branch,
        event,
        extra_outputs,
        memory_ceiling_mib,
        nix_eval_jobs_binary,
        nix_binary,
    }))
}

fn parse_nix_system_opt(option: &'static str, raw: &str) -> Result<NixSystem, UsageError> {
    NixSystem::from_nix_str(raw)
        .ok_or_else(|| UsageError::InvalidOptionValue { option, value: raw.to_owned() })
}

fn parse_nonzero_u32_opt(
    option: &'static str,
    raw: &str,
) -> Result<std::num::NonZeroU32, UsageError> {
    raw.parse::<std::num::NonZeroU32>()
        .map_err(|_| UsageError::InvalidOptionValue { option, value: raw.to_owned() })
}

fn set_unique_option<T>(slot: &mut Option<T>, flag: &str, value: T) -> Result<(), UsageError> {
    if slot.is_some() {
        return Err(UsageError::InvalidOption(format!("duplicate option: {flag}")));
    }
    *slot = Some(value);
    Ok(())
}

fn parse_run_batch<I, S>(mut iter: I) -> Result<Command, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut backend_kind: Option<String> = None;
    let mut spec_path: Option<std::path::PathBuf> = None;
    let mut data_dir: Option<std::path::PathBuf> = None;
    let mut podman_bin: Option<std::path::PathBuf> = None;
    let mut namespace: Option<String> = None;
    let mut node_name: Option<String> = None;
    let mut pvc_name: Option<String> = None;

    let mut seen_args = 0_usize;
    while let Some(arg) = iter.next() {
        seen_args = seen_args.saturating_add(1);
        if seen_args > CLI_ARGS_MAX {
            return Err(UsageError::InvalidOption(format!(
                "too many arguments (maximum {CLI_ARGS_MAX})"
            )));
        }
        let Some(flag) = arg.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        match flag {
            "--help" | "-h" => return Ok(Command::Help),
            "--backend" => {
                let value = next_utf8(&mut iter, "--backend")?;
                set_unique_option(&mut backend_kind, "--backend", value)?;
            },
            "--spec" => {
                let value = std::path::PathBuf::from(next_utf8(&mut iter, "--spec")?);
                set_unique_option(&mut spec_path, "--spec", value)?;
            },
            "--data-dir" => {
                let value = std::path::PathBuf::from(next_utf8(&mut iter, "--data-dir")?);
                set_unique_option(&mut data_dir, "--data-dir", value)?;
            },
            "--podman-bin" => {
                let value = std::path::PathBuf::from(next_utf8(&mut iter, "--podman-bin")?);
                set_unique_option(&mut podman_bin, "--podman-bin", value)?;
            },
            "--namespace" => {
                let value = next_utf8(&mut iter, "--namespace")?;
                set_unique_option(&mut namespace, "--namespace", value)?;
            },
            "--node-name" => {
                let value = next_utf8(&mut iter, "--node-name")?;
                set_unique_option(&mut node_name, "--node-name", value)?;
            },
            "--pvc-name" => {
                let value = next_utf8(&mut iter, "--pvc-name")?;
                set_unique_option(&mut pvc_name, "--pvc-name", value)?;
            },
            other => return Err(UsageError::UnexpectedArgument(other.to_owned())),
        }
    }

    let backend = match backend_kind.as_deref() {
        Some("k8s") => {
            if podman_bin.is_some() {
                return Err(UsageError::InvalidOption(
                    "--podman-bin is only valid with --backend podman".to_owned(),
                ));
            }
            crate::batch::BatchBackend::Kubernetes {
                namespace: namespace
                    .unwrap_or_else(|| runner::k8s_manifest::DEFAULT_NAMESPACE.to_owned()),
                node_name: node_name
                    .unwrap_or_else(|| runner::k8s_manifest::DEFAULT_NODE_NAME.to_owned()),
                pvc_name: pvc_name
                    .unwrap_or_else(|| runner::k8s_manifest::DEFAULT_PVC_NAME.to_owned()),
            }
        },
        Some("podman") => {
            if namespace.is_some() || node_name.is_some() || pvc_name.is_some() {
                return Err(UsageError::InvalidOption(
                    "--namespace, --node-name, and --pvc-name are only valid with --backend k8s"
                        .to_owned(),
                ));
            }
            crate::batch::BatchBackend::Podman {
                binary: podman_bin.unwrap_or_else(|| {
                    std::path::PathBuf::from(runner::podman::DEFAULT_PODMAN_BINARY)
                }),
            }
        },
        Some("local") => {
            if podman_bin.is_some()
                || namespace.is_some()
                || node_name.is_some()
                || pvc_name.is_some()
            {
                return Err(UsageError::InvalidOption(
                    "k8s/podman flags are not valid with --backend local".to_owned(),
                ));
            }
            crate::batch::BatchBackend::Local
        },
        Some(other) => {
            return Err(UsageError::InvalidOption(format!(
                "unknown --backend '{other}' (expected k8s, podman, or local)"
            )));
        },
        None => return Err(UsageError::InvalidOption("run-batch requires --backend".to_owned())),
    };
    let Some(spec_path) = spec_path else {
        return Err(UsageError::InvalidOption("run-batch requires --spec".to_owned()));
    };
    let Some(data_dir) = data_dir else {
        return Err(UsageError::InvalidOption("run-batch requires --data-dir".to_owned()));
    };
    Ok(Command::RunBatch { backend, spec_path, data_dir })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NixSystem {
    X86_64Linux,
    Aarch64Linux,
    I686Linux,
    X86_64Darwin,
    Aarch64Darwin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedTarget {
    arch: String,
    os: String,
}

impl std::fmt::Display for UnsupportedTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unsupported target: arch={}, os={}", self.arch, self.os)
    }
}

impl std::error::Error for UnsupportedTarget {}

impl NixSystem {
    #[must_use]
    pub const fn from_nix_str(raw: &str) -> Option<Self> {
        match raw.as_bytes() {
            b"x86_64-linux" => Some(Self::X86_64Linux),
            b"aarch64-linux" => Some(Self::Aarch64Linux),
            b"i686-linux" => Some(Self::I686Linux),
            b"x86_64-darwin" => Some(Self::X86_64Darwin),
            b"aarch64-darwin" => Some(Self::Aarch64Darwin),
            _ => None,
        }
    }

    #[must_use]
    pub const fn from_rust_target(rust_arch: &str, rust_os: &str) -> Option<Self> {
        match (rust_arch.as_bytes(), rust_os.as_bytes()) {
            (b"x86_64", b"linux") => Some(Self::X86_64Linux),
            (b"aarch64", b"linux") => Some(Self::Aarch64Linux),
            (b"x86", b"linux") => Some(Self::I686Linux),
            (b"x86_64", b"macos") => Some(Self::X86_64Darwin),
            (b"aarch64", b"macos") => Some(Self::Aarch64Darwin),
            _ => None,
        }
    }

    pub fn parse_rust_target(rust_arch: &str, rust_os: &str) -> Result<Self, UnsupportedTarget> {
        Self::from_rust_target(rust_arch, rust_os)
            .ok_or_else(|| UnsupportedTarget { arch: rust_arch.to_owned(), os: rust_os.to_owned() })
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X86_64Linux => "x86_64-linux",
            Self::Aarch64Linux => "aarch64-linux",
            Self::I686Linux => "i686-linux",
            Self::X86_64Darwin => "x86_64-darwin",
            Self::Aarch64Darwin => "aarch64-darwin",
        }
    }

    #[must_use]
    pub const fn rust_arch(self) -> &'static str {
        match self {
            Self::X86_64Linux | Self::X86_64Darwin => "x86_64",
            Self::Aarch64Linux | Self::Aarch64Darwin => "aarch64",
            Self::I686Linux => "x86",
        }
    }

    #[must_use]
    pub const fn rust_os(self) -> &'static str {
        match self {
            Self::X86_64Linux | Self::Aarch64Linux | Self::I686Linux => "linux",
            Self::X86_64Darwin | Self::Aarch64Darwin => "macos",
        }
    }
}

impl std::fmt::Display for NixSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug)]
pub enum DetectError {
    UnsupportedTarget(UnsupportedTarget),
    Parallelism(std::io::Error),
    CoreCountOverflow(usize),
}

impl std::fmt::Display for DetectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedTarget(error) => std::fmt::Display::fmt(error, f),
            Self::Parallelism(error) => write!(f, "failed to detect CPU cores: {error}"),
            Self::CoreCountOverflow(count) => write!(f, "CPU core count exceeds u32::MAX: {count}"),
        }
    }
}

impl std::error::Error for DetectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UnsupportedTarget(error) => Some(error),
            Self::Parallelism(error) => Some(error),
            Self::CoreCountOverflow(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostInfo {
    nix_system: NixSystem,
    cpu_cores: std::num::NonZeroU32,
}

impl HostInfo {
    pub fn detect() -> Result<Self, DetectError> {
        let nix_system = NixSystem::parse_rust_target(std::env::consts::ARCH, std::env::consts::OS)
            .map_err(DetectError::UnsupportedTarget)?;
        let parallelism = std::thread::available_parallelism().map_err(DetectError::Parallelism)?;
        let cpu_cores = std::num::NonZeroU32::try_from(parallelism)
            .map_err(|_| DetectError::CoreCountOverflow(parallelism.get()))?;
        Ok(Self { nix_system, cpu_cores })
    }

    #[must_use]
    pub const fn os(self) -> &'static str {
        self.nix_system.rust_os()
    }

    #[must_use]
    pub const fn arch(self) -> &'static str {
        self.nix_system.rust_arch()
    }

    #[must_use]
    pub const fn nix_system(self) -> NixSystem {
        self.nix_system
    }

    #[must_use]
    pub const fn cpu_cores(self) -> std::num::NonZeroU32 {
        self.cpu_cores
    }
}

#[derive(Debug)]
pub enum RunError {
    Detect(DetectError),
    Batch(crate::batch::BatchError),
    Serialize(serde_json::Error),
    Write(std::io::Error),
    Worker(client::WorkerError),
    Config(crate::config::ConfigError),
    Nix(crate::nix::NixError),
    Pipeline(crate::pipeline::PipelineError),
    Runtime(std::io::Error),
    PipelineFailed,
    Agent(crate::agent::Error),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Detect(error) => std::fmt::Display::fmt(error, f),
            Self::Batch(error) => std::fmt::Display::fmt(error, f),
            Self::Serialize(error) => write!(f, "failed to serialize batch report: {error}"),
            Self::Write(error) => std::fmt::Display::fmt(error, f),
            Self::Worker(error) => std::fmt::Display::fmt(error, f),
            Self::Config(error) => std::fmt::Display::fmt(error, f),
            Self::Nix(error) => std::fmt::Display::fmt(error, f),
            Self::Pipeline(error) => std::fmt::Display::fmt(error, f),
            Self::Runtime(error) => write!(f, "failed to initialize async runtime: {error}"),
            Self::PipelineFailed => f.write_str("one or more checks or steps failed"),
            Self::Agent(error) => std::fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for RunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Detect(error) => Some(error),
            Self::Batch(error) => Some(error),
            Self::Serialize(error) => Some(error),
            Self::Write(error) | Self::Runtime(error) => Some(error),
            Self::Worker(error) => Some(error),
            Self::Config(error) => Some(error),
            Self::Nix(error) => Some(error),
            Self::Pipeline(error) => Some(error),
            Self::PipelineFailed => None,
            Self::Agent(error) => Some(error),
        }
    }
}

pub fn run(command: &Command, out: &mut impl std::io::Write) -> Result<(), RunError> {
    match command {
        Command::Info => {
            let host = HostInfo::detect().map_err(RunError::Detect)?;
            writeln!(out, "version: {VERSION}").map_err(RunError::Write)?;
            writeln!(out, "os: {}", host.os()).map_err(RunError::Write)?;
            writeln!(out, "arch: {}", host.arch()).map_err(RunError::Write)?;
            writeln!(out, "nix_system: {}", host.nix_system()).map_err(RunError::Write)?;
            writeln!(out, "cpu_cores: {}", host.cpu_cores()).map_err(RunError::Write)?;
            out.flush().map_err(RunError::Write)?;
        },
        Command::ValidateConfig { path } => {
            let config =
                crate::config::CiConfig::load_from_file(path, false).map_err(RunError::Config)?;
            let order = config.topological_order().map_err(RunError::Config)?;
            writeln!(out, "nix.enabled: {}", config.nix.enabled).map_err(RunError::Write)?;
            writeln!(out, "steps: {}", config.steps.len()).map_err(RunError::Write)?;
            for index in order {
                writeln!(out, "  - {}", config.steps[index].name).map_err(RunError::Write)?;
            }
        },
        Command::EvalNix(args) => {
            let host = HostInfo::detect().map_err(RunError::Detect)?;
            let system = args.system.unwrap_or_else(|| host.nix_system());
            let mut config =
                load_or_zero_config(&args.repo_path, system, args.flake_ref.is_some())?;
            append_extra_outputs(&mut config.nix, &args.extra_outputs);

            let limits = crate::nix::EvalLimits::for_memory_ceiling(
                args.memory_ceiling_mib,
                host.cpu_cores(),
            )
            .map_err(RunError::Nix)?;
            let mut nix_cfg = crate::nix::NixExecutorConfig::new(
                limits,
                crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            );
            nix_cfg.nix_eval_jobs_binary.clone_from(&args.nix_eval_jobs_binary);

            let flake_ref = args.flake_ref.as_deref().unwrap_or(".");
            let reporter = crate::nix::MemoryEvalReporter::new();
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(RunError::Runtime)?;

            let eval_result = runtime
                .block_on(crate::nix::evaluate_flake(
                    &args.repo_path,
                    flake_ref,
                    &config.nix,
                    system,
                    &nix_cfg,
                    &reporter,
                ))
                .map_err(RunError::Nix)?;

            for report in reporter.reports() {
                let line = serde_json::to_string(&report).map_err(|error| {
                    RunError::Nix(crate::nix::NixError::ReporterFailed(error.to_string()))
                })?;
                writeln!(out, "{line}").map_err(RunError::Write)?;
            }
            for eval_error in &eval_result.eval_errors {
                writeln!(out, "EVAL_ERROR {}: {}", eval_error.flake_attr, eval_error.error)
                    .map_err(RunError::Write)?;
            }
            if !eval_result.eval_errors.is_empty() {
                return Err(RunError::PipelineFailed);
            }
        },
        Command::RunLocal(args) => {
            let host = HostInfo::detect().map_err(RunError::Detect)?;
            let system = args.system.unwrap_or_else(|| host.nix_system());
            let mut config =
                load_or_zero_config(&args.repo_path, system, args.flake_ref.is_some())?;
            append_extra_outputs(&mut config.nix, &args.extra_outputs);

            let limits = crate::nix::EvalLimits::for_memory_ceiling(
                args.memory_ceiling_mib,
                host.cpu_cores(),
            )
            .map_err(RunError::Nix)?;
            let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
            let mut nix_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env.clone());
            nix_cfg.nix_eval_jobs_binary.clone_from(&args.nix_eval_jobs_binary);
            nix_cfg.nix_binary.clone_from(&args.nix_binary);

            let mut step_cfg = crate::step::StepExecutorConfig::new(system, runtime_env);
            step_cfg.nix_binary.clone_from(&args.nix_binary);

            let pipeline_cfg = crate::pipeline::PipelineConfig {
                nix: nix_cfg,
                step: step_cfg,
                attic: None,
                flake_ref_override: args.flake_ref.clone(),
            };
            let context =
                crate::config::RunContext { event: args.event, ref_name: args.branch.clone() };
            let reporter = crate::nix::MemoryEvalReporter::new();
            let sink = crate::logs::MemoryLogSink::new();
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(RunError::Runtime)?;

            let outcome = runtime
                .block_on(crate::pipeline::run_pipeline(
                    &args.repo_path,
                    &config,
                    &context,
                    &pipeline_cfg,
                    &crate::secrets::SecretStore::new(),
                    &reporter,
                    &sink,
                ))
                .map_err(RunError::Pipeline)?;

            write_pipeline_report(out, &outcome)?;
            if !outcome.succeeded() {
                return Err(RunError::PipelineFailed);
            }
        },
        Command::RunBatch { backend, spec_path, data_dir } => {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(RunError::Runtime)?;
            let report = runtime
                .block_on(crate::batch::run_batch_command(backend, spec_path, data_dir))
                .map_err(RunError::Batch)?;
            let encoded = serde_json::to_string_pretty(&report).map_err(RunError::Serialize)?;
            writeln!(out, "{encoded}").map_err(RunError::Write)?;
        },
        Command::Version => {
            writeln!(out, "garimpo-worker {VERSION}").map_err(RunError::Write)?;
            out.flush().map_err(RunError::Write)?;
        },
        Command::Help => {
            writeln!(out, "{USAGE}").map_err(RunError::Write)?;
            out.flush().map_err(RunError::Write)?;
        },
        Command::Pair(options) => {
            let runtime = tokio::runtime::Runtime::new().map_err(RunError::Write)?;
            runtime.block_on(client::pair_machine(options, out)).map_err(RunError::Worker)?;
        },
        Command::RunFleet(options) => {
            let runtime = tokio::runtime::Runtime::new().map_err(RunError::Write)?;
            runtime.block_on(client::run_daemon(options, out)).map_err(RunError::Worker)?;
        },
        Command::Run(options) => {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(RunError::Runtime)?;
            runtime
                .block_on(crate::agent::serve(options.as_ref().clone()))
                .map_err(RunError::Agent)?;
        },
    }
    Ok(())
}

fn load_or_zero_config(
    repo_path: &std::path::Path,
    system: NixSystem,
    has_flake_override: bool,
) -> Result<crate::config::CiConfig, RunError> {
    match crate::config::CiConfig::load_from_repo(repo_path, system).map_err(RunError::Config)? {
        crate::config::ConfigLoadOutcome::FromFile(cfg)
        | crate::config::ConfigLoadOutcome::ZeroConfigFlake(cfg) => Ok(cfg),
        crate::config::ConfigLoadOutcome::NoConfig if has_flake_override => {
            Ok(crate::config::CiConfig::zero_config_flake(system))
        },
        crate::config::ConfigLoadOutcome::NoConfig => Ok(crate::config::CiConfig {
            nix: crate::config::NixConfig { enabled: false, ..crate::config::NixConfig::default() },
            steps: Vec::new(),
        }),
    }
}

fn append_extra_outputs(
    nix_cfg: &mut crate::config::NixConfig,
    extra_outputs: &[crate::config::FlakeAttr],
) {
    for attr in extra_outputs {
        if !nix_cfg.extra_outputs.contains(attr) {
            nix_cfg.extra_outputs.push(attr.clone());
        }
    }
}

fn write_pipeline_report(
    out: &mut impl std::io::Write,
    outcome: &crate::pipeline::PipelineOutcome,
) -> Result<(), RunError> {
    for eval_err in &outcome.nix_eval_errors {
        writeln!(out, "[FAIL] eval {} : {}", eval_err.flake_attr, eval_err.error)
            .map_err(RunError::Write)?;
    }
    for build in &outcome.nix_builds {
        let label = match build.status {
            crate::nix::NixBuildStatus::Succeeded { cached: true } => "PASS (cached)",
            crate::nix::NixBuildStatus::Succeeded { cached: false } => "PASS",
            crate::nix::NixBuildStatus::Failed { .. } => "FAIL",
            crate::nix::NixBuildStatus::TimedOut => "TIMEOUT",
        };
        writeln!(out, "[{label}] {} ({:.2}s)", build.flake_attr, build.duration.as_secs_f64())
            .map_err(RunError::Write)?;
        if !build.status.is_success() {
            writeln!(out, "{}", build.summary_markdown).map_err(RunError::Write)?;
        }
    }
    for step in &outcome.steps {
        let label = match &step.status {
            crate::step::StepStatus::Succeeded => "PASS",
            crate::step::StepStatus::Failed { .. } => "FAIL",
            crate::step::StepStatus::TimedOut => "TIMEOUT",
            crate::step::StepStatus::Skipped(_) => "SKIP",
        };
        writeln!(out, "[{label}] step {} ({:.2}s)", step.name, step.duration.as_secs_f64())
            .map_err(RunError::Write)?;
        if !step.status.is_success() && !step.status.is_skipped() {
            writeln!(out, "{}", step.summary_markdown).map_err(RunError::Write)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_known_commands() {
        assert_eq!(crate::Command::parse(["info"]), Ok(crate::Command::Info));
        assert_eq!(crate::Command::parse(["--version"]), Ok(crate::Command::Version));
        assert_eq!(crate::Command::parse(["-V"]), Ok(crate::Command::Version));
        assert_eq!(crate::Command::parse(["version"]), Ok(crate::Command::Version));
        assert_eq!(crate::Command::parse(["--help"]), Ok(crate::Command::Help));
        assert_eq!(crate::Command::parse(["-h"]), Ok(crate::Command::Help));
        assert_eq!(crate::Command::parse(["help"]), Ok(crate::Command::Help));
        assert_eq!(
            crate::Command::parse([
                "pair",
                "--server",
                "127.0.0.1:50051",
                "--token",
                "secret-token",
                "--name",
                "homelab-2",
            ]),
            Ok(crate::Command::Pair(crate::PairOptions {
                server: "127.0.0.1:50051".to_owned(),
                token: "secret-token".to_owned(),
                name: Some("homelab-2".to_owned()),
                config: None,
            }))
        );
        assert_eq!(
            crate::Command::parse(["run", "--once", "--poll-interval", "2"]),
            Ok(crate::Command::RunFleet(crate::DaemonOptions {
                config: None,
                poll_interval_secs: 2,
                heartbeat_interval_secs: 20,
                once: true,
            }))
        );
        assert_eq!(
            crate::Command::parse(["run-fleet", "--once", "--poll-interval", "2"]),
            Ok(crate::Command::RunFleet(crate::DaemonOptions {
                config: None,
                poll_interval_secs: 2,
                heartbeat_interval_secs: 20,
                once: true,
            }))
        );
        assert_eq!(
            crate::Command::parse(["validate-config", "ci.toml"]),
            Ok(crate::Command::ValidateConfig { path: std::path::PathBuf::from("ci.toml") })
        );
        assert!(matches!(
            crate::Command::parse([
                "eval-nix",
                "/tmp/repo",
                "--extra-output",
                "packages.x86_64-linux.default",
                "--memory-ceiling-mib",
                "8192",
            ]),
            Ok(crate::Command::EvalNix(args))
                if args.memory_ceiling_mib.get() == 8_192 && args.extra_outputs.len() == 1
        ));
        let run_local = crate::Command::parse([
            "run-local",
            "/tmp/repo",
            "--branch",
            "main",
            "--event",
            "push",
        ]);
        assert!(matches!(
            run_local,
            Ok(crate::Command::RunLocal(args))
                if args.branch == "main" && args.event == crate::config::TriggerEvent::Push
        ));
    }

    #[test]
    fn rejects_missing_unknown_empty_or_extra_arguments() {
        assert_eq!(
            crate::Command::parse::<[&str; 0], &str>([]),
            Err(crate::UsageError::MissingCommand)
        );
        assert_eq!(
            crate::Command::parse([""]),
            Err(crate::UsageError::UnknownCommand(String::new()))
        );
        assert_eq!(
            crate::Command::parse(["bogus"]),
            Err(crate::UsageError::UnknownCommand("bogus".to_owned()))
        );
        assert_eq!(
            crate::Command::parse(["info", "extra"]),
            Err(crate::UsageError::UnexpectedArgument("extra".to_owned()))
        );
        assert_eq!(
            crate::Command::parse(["pair", "--server", "127.0.0.1:50051"]),
            Err(crate::UsageError::MissingRequiredOption("--token"))
        );
        assert!(matches!(
            crate::Command::parse(["eval-nix", "/tmp/repo", "--extra-output", "#bad"]),
            Err(crate::UsageError::InvalidOptionValue { option: "--extra-output", .. })
        ));
        assert!(matches!(
            crate::Command::parse(["eval-nix", "/tmp/repo", "--flake-ref", ".#injected"]),
            Err(crate::UsageError::InvalidOptionValue { option: "--flake-ref", .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_utf8_arguments_without_panicking() {
        use std::os::unix::ffi::OsStrExt as _;

        let invalid = std::ffi::OsStr::from_bytes(&[0xff]);
        assert_eq!(crate::Command::parse([invalid]), Err(crate::UsageError::NonUtf8Argument));
        assert_eq!(
            crate::Command::parse([std::ffi::OsStr::new("info"), invalid]),
            Err(crate::UsageError::NonUtf8Argument)
        );
    }

    #[test]
    fn parses_supported_nix_systems_and_rejects_unknown_targets() {
        let cases = [
            ("x86_64", "linux", crate::NixSystem::X86_64Linux, "x86_64-linux"),
            ("aarch64", "linux", crate::NixSystem::Aarch64Linux, "aarch64-linux"),
            ("x86", "linux", crate::NixSystem::I686Linux, "i686-linux"),
            ("x86_64", "macos", crate::NixSystem::X86_64Darwin, "x86_64-darwin"),
            ("aarch64", "macos", crate::NixSystem::Aarch64Darwin, "aarch64-darwin"),
        ];
        for (arch, os, expected, text) in cases {
            let parsed = crate::NixSystem::parse_rust_target(arch, os).unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), text);
            assert_eq!(parsed.rust_arch(), arch);
            assert_eq!(parsed.rust_os(), os);
        }

        for (arch, os) in [("", ""), ("x86_64", ""), ("", "linux"), ("x86_64", "windows")] {
            assert!(
                crate::NixSystem::parse_rust_target(arch, os).is_err(),
                "expected rejection for ({arch:?}, {os:?})"
            );
        }
    }

    #[test]
    fn writes_expected_command_output() {
        let mut buf = Vec::new();
        assert!(crate::run(&crate::Command::Version, &mut buf).is_ok());
        assert_eq!(String::from_utf8_lossy(&buf), format!("garimpo-worker {}\n", crate::VERSION));

        buf.clear();
        assert!(crate::run(&crate::Command::Info, &mut buf).is_ok());
        let info = String::from_utf8_lossy(&buf);
        let host = crate::HostInfo::detect().unwrap();
        assert!(info.contains(&format!("os: {}\n", host.os())));
        assert!(info.contains(&format!("arch: {}\n", host.arch())));
        assert!(info.contains(&format!("nix_system: {}\n", host.nix_system())));
        assert!(info.contains(&format!("cpu_cores: {}\n", host.cpu_cores())));
    }
}
