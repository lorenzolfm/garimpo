pub mod annotations;
pub mod batch;
pub mod changed_files;
pub mod check_conditions;
pub mod config;
pub mod daemon_observer;
pub mod deploy_gates;
pub mod gate;
pub mod headroom;
pub mod init;
pub mod junit;
pub mod local_work;
pub mod logging;
pub mod logs;
pub mod mutation_diff;
pub mod nix;
pub mod nix_gc;
pub mod path_glob;
pub mod pipeline;
mod reuse_key;
pub mod secrets;
pub mod step;
pub mod step_artifacts;
pub mod step_summary;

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
pub mod cache_push;
mod flake_inputs;
mod job;
pub mod machines;
pub mod network_fetch;
pub mod nix_daemon;
pub mod node;
pub mod options;
mod prepare;
pub mod pressure;
mod process;
pub mod publish;
pub mod resources;
pub mod slots;
pub mod upload;
pub mod workstation;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD: Option<&str> = option_env!("GARIMPO_WORKER_BUILD");

const _: () = assert!(build_is_well_formed(BUILD));

const fn build_is_well_formed(build: Option<&str>) -> bool {
    let Some(build) = build else {
        return true;
    };
    let mut bytes = build.as_bytes();
    if bytes.len() < 8 || bytes.len() > 64 {
        return false;
    }
    while let [first, rest @ ..] = bytes {
        if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
            return false;
        }
        bytes = rest;
    }
    true
}

#[must_use]
pub fn proto_duration(duration: std::time::Duration) -> prost_types::Duration {
    let result = prost_types::Duration {
        seconds: i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
        nanos: i32::try_from(duration.subsec_nanos())
            .unwrap_or_else(|_| unreachable!("subsec_nanos < 1_000_000_000 fits in i32")),
    };
    assert!(result.seconds >= 0, "proto_duration seconds must be non-negative");
    assert!(result.nanos >= 0, "proto_duration nanos must be non-negative");
    assert!(result.nanos < 1_000_000_000, "proto_duration nanos must be < 1_000_000_000");
    result
}

const USAGE: &str = "\
usage: garimpo-worker <command> [options]

commands:
  info                        show detected machine capabilities and nix system
  init [dir] [options]        scaffold a starter ci.toml (and optional garimpo.toml)
  run [options]               pair with garimpo, then lease and run jobs until SIGTERM
  validate-config [path]      parse and validate a ci.toml or garimpo.toml file
  eval-nix <repo> [options]   stream ReportEvalJobs JSON for a flake repository
  run-local <repo> [options]  execute Nix checks and ci.toml steps locally
  publish [options] [<installable>...]
                              upload Nix builds this machine's daemon signed, for CI to use
  run-batch [options]         execute a batch RunSpec via k8s, podman (--network=none), or local
  observe-nix-daemon [options]
                              serve read-only Nix daemon headroom and build sizes on a Unix socket
  --version                   print garimpo-worker version
  --help                      show this help message

options (run):
  --server <url>              garimpo's gRPC endpoint, as http://garimpo:50051 (required)
  --name <name>               the name this worker pairs under (required)
  --state-dir <dir>           holds the credential (0600) and the job scratch dirs (required)
  --token-file <file>         a pairing token, exchanged once for the credential
  --github-token-file <file>  a token git sends to the --git-base-url host to clone when
                              a lease carries no clone token from garimpo's GitHub App
  --max-concurrency <n>       jobs run at once, 1..=256 (default: 1)
  --label <label>             a label to pair with (repeatable)
  --command <args>            what each job runs in its checkout, split on whitespace with
                              no shell (default: \"nix flake check -L\")
  --git-base-url <url>        clones <url>/<owner>/<repo>.git (default: https://github.com)
  --lease-ttl-secs <n>        each lease's life, renewed every 10 s or at a third of it if
                              that is sooner (default: 180)
  --job-timeout-secs <n>      a job's time before it is killed as timed out (default: 10800)
  --nix-binary <bin>          path or name of nix binary (default: nix)
  --nix-eval-jobs <bin>       path or name of nix-eval-jobs binary (default: nix-eval-jobs)
  --memory-ceiling-mib <mib>  Nix daemon memory ceiling in MiB for eval (default: 8192)
  --ci-slot-memory-mib <mib>  memory per CI slot in MiB for batch slot weight (default: 2048)
  --batch-backend <backend>   batch runner backend: k8s, podman, or local (enables fuzz jobs)
  --batch-data-dir <dir>      persistent corpus/crash data directory
                              (default: <state-dir>/batch-data)
  --batch-namespace <ns>      Kubernetes namespace (--batch-backend k8s)
  --batch-node-name <node>    Kubernetes node name (--batch-backend k8s, default: --name)
  --batch-pvc-name <pvc>      Kubernetes PVC name (--batch-backend k8s)
  --batch-image-pull-secret <secret>
                              Kubernetes Secret job pods pull private images with
                              (--batch-backend k8s, repeatable)
  --batch-max-cpu-millicores <m>
                              batch lane CPU cap in millicores (default: 6000)
  --batch-max-memory-mib <mib>
                              batch lane memory cap in MiB (default: 8192)
  --podman-bin <path>         path to podman binary (--batch-backend podman)
  --gate-cmd <path>           executable availability gate hook (exit 0 = available)
  --gate-interval-secs <n>    availability gate poll interval in seconds (default: 15)
  --hysteresis-secs <n>       cooldown seconds after a gate veto clears (default: 600)
  --nix-gc-trigger-disk-percent <n>
                              disk usage percent that triggers Nix store GC (2..=99)
  --nix-gc-target-disk-percent <n>
                              disk usage percent targeted by Nix store GC (1..<trigger>)
  --nix-daemon-cgroup <path>  cgroup v2 directory of nix-daemon for headroom and build sizing
  --nix-daemon-observer <path>
                              Unix socket of observe-nix-daemon for cross-pod headroom and sizing
  --owner-active-cmd <path>   executable owner-activity probe (0 = active, 1 = away)
  --budget-cores-millicores <m>
                              cores for builds leased by size instead of by slot (when pairing)
  --budget-memory-mib <mib>   memory for builds leased by size (when pairing)
  --budget-max-jobs <n>       builds at once within the budget, 1..=32 (default: 8)
  --budget-memory-floor-mib <mib>
                              available memory below which no build starts (default: 2048)
  --budget-limit-cores-millicores <m>
                              the largest budget an operator can set: what the node can
                              allocate minus the requests of the pods that run no builds
  --budget-limit-memory-mib <mib>
                              the same limit for memory
  --pressure <signal>=<hold>:<shed>
                              take no new job from <hold>, give jobs back from <shed>
                              (repeatable): memory-available-mib, memory-stall-percent,
                              io-stall-percent, cpu-stall-percent, load-percent (macOS),
                              and disk-used-percent with --present-budget-*
  --present-budget-cores-millicores <m>
                              the budget while the owner uses this workstation (0 = no jobs)
  --present-budget-memory-mib <mib>
                              memory of that budget
  --present-budget-max-jobs <n>
                              builds at once within that budget
  --pause-file <path>         stop every job while this file exists

options (eval-nix / run-local):
  --flake-ref <ref>           override flake reference (default: .)
  --system <nix-system>       override target Nix system
  --extra-output <attr>       evaluate an additional flake attribute (repeatable)
  --memory-ceiling-mib <mib>  Nix daemon memory ceiling in MiB (default: 8192)
  --nix-eval-jobs <bin>       path or name of nix-eval-jobs binary
  --nix-binary <bin>          path or name of nix binary (run-local)
  --branch <ref>              branch or ref name for when filters (run-local, default: git HEAD)
  --event <event>             trigger event: push|pull_request|tag|workflow_dispatch|schedule
  --schedule <name>           schedule that starts the run (run-local, with --event schedule)
  --step <name>               run only the named step and its dependencies (repeatable, run-local)
  --env <KEY=VALUE>           set a step environment variable (repeatable, run-local)
  --secret-file <path>        load KEY=VALUE secrets from a file for masking/injection (run-local)

options (publish):
  --server <url>              garimpo's gRPC endpoint, as http://garimpo:50051 (required)
  --cache <name>              the cache of the projects that use the builds (default: main)
  --machine <name>            the name this machine is registered under (default: hostname)
  --flake-checks <ref>        publish the checks of a flake that are already built; the
                              default, with `.`, when no installable is given
  --nix-binary <bin>          path or name of nix binary (default: nix)
  --detach                    return at once, upload in the background and log to
                              $XDG_STATE_HOME/garimpo/publish.log

options (init):
  --template <preset>         template preset: nix|rust|node|minimal (default: auto-detect)
  --project-config            also scaffold a starter garimpo.toml
  --force                     overwrite existing ci.toml or garimpo.toml files

options (run-batch):
  --backend <k8s|podman|local>  batch runner backend
  --spec <path>                 path to RunSpec JSON
  --data-dir <path>             persistent artifact/corpus data directory
  --namespace <ns>              Kubernetes namespace (--backend k8s)
  --node-name <node>            Kubernetes node name (--backend k8s)
  --pvc-name <pvc>              Kubernetes PVC name (--backend k8s)
  --image-pull-secret <secret>  Kubernetes Secret for private images (--backend k8s, repeatable)
  --podman-bin <path>           path to podman binary (--backend podman)

options (observe-nix-daemon):
  --socket <path>               Unix socket path to bind (required, absolute path)
  --socket-mode <octal>         socket file mode: 0600 (default), 0660, or 0666
  --daemon-memory-limit-bytes <n>
                                daemon container memory limit in bytes for headroom reporting
  --daemon-cpu-limit-millicores <n>
                                daemon container CPU limit in millicores for headroom reporting
  --daemon-cgroup <path>        optional cgroup v2 directory of nix-daemon
  --sample-interval-ms <n>      procfs sampling interval in ms, 50..=5000 (default: 150)";

const CLI_ARGS_MAX: usize = 64;
const RUN_LOCAL_ARGS_MAX: usize = 512;
const DEFAULT_LOCAL_BRANCH: &str = "refs/heads/main";

const _: () = assert!(RUN_LOCAL_ARGS_MAX >= CLI_ARGS_MAX);
const _: () = assert!(matches!(VERSION.as_bytes(), [_, ..]));
const _: () = assert!(matches!(USAGE.as_bytes(), [_, ..]));
const _: () =
    assert!(NixSystem::from_rust_target(std::env::consts::ARCH, std::env::consts::OS).is_some());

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
    pub branch: Option<String>,
    pub event: crate::config::TriggerEvent,
    pub schedule: Option<String>,
    pub steps: Vec<crate::config::StepName>,
    pub env: std::collections::BTreeMap<crate::config::EnvKey, String>,
    pub secret_file: Option<std::path::PathBuf>,
    pub extra_outputs: Vec<crate::config::FlakeAttr>,
    pub memory_ceiling_mib: std::num::NonZeroU32,
    pub nix_eval_jobs_binary: String,
    pub nix_binary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Info,
    Init(crate::init::InitArgs),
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
    ObserveNixDaemon(crate::daemon_observer::ObserverConfig),
    Publish {
        args: crate::publish::PublishArgs,
        words: Vec<String>,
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
            Self::InvalidOptionValue { option, value } => {
                write!(f, "invalid value {value:?} for {option}\n\n{USAGE}")
            },
            Self::InvalidOption(message) => write!(f, "{message}\n\n{USAGE}"),
            Self::Run(error) => write!(f, "{error}\n\n{USAGE}"),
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
        let mut iter = args.into_iter();
        let Some(first) = iter.next() else {
            return Err(UsageError::MissingCommand);
        };
        let Some(first) = first.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        match first {
            "run" => parse_run(iter),
            "info" => {
                reject_extra(iter)?;
                Ok(Self::Info)
            },
            "init" => parse_init(iter),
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
            "observe-nix-daemon" => parse_observe_nix_daemon(iter),
            "publish" => {
                let words = utf8_words(iter)?;
                let args = crate::publish::PublishArgs::parse(&words)?;
                Ok(Self::Publish { args, words })
            },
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

fn utf8_words<I, S>(iter: I) -> Result<Vec<String>, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    iter.map(|word| word.as_ref().to_str().map(str::to_owned).ok_or(UsageError::NonUtf8Argument))
        .collect()
}

fn parse_run<I, S>(iter: I) -> Result<Command, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let options = crate::options::RunOptions::parse(utf8_words(iter)?).map_err(UsageError::Run)?;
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

fn parse_init<I, S>(mut iter: I) -> Result<Command, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut dir: Option<std::path::PathBuf> = None;
    let mut template = None;
    let mut project_config = false;
    let mut force = false;

    while let Some(arg) = iter.next() {
        let Some(text) = arg.as_ref().to_str() else {
            return Err(UsageError::NonUtf8Argument);
        };
        match text {
            "--template" => {
                let raw = next_utf8(&mut iter, "--template")?;
                let Some(parsed) = crate::init::InitTemplate::parse(&raw) else {
                    return Err(UsageError::InvalidOptionValue {
                        option: "--template",
                        value: raw,
                    });
                };
                template = Some(parsed);
            },
            "--project-config" => {
                project_config = true;
            },
            "--force" => {
                force = true;
            },
            other if other.starts_with('-') => {
                return Err(UsageError::InvalidOption(format!("unknown option: {other}")));
            },
            positional => {
                if dir.is_some() {
                    return Err(UsageError::UnexpectedArgument(positional.to_owned()));
                }
                dir = Some(std::path::PathBuf::from(positional));
            },
        }
    }

    Ok(Command::Init(crate::init::InitArgs {
        dir: dir.unwrap_or_else(|| std::path::PathBuf::from(".")),
        template,
        project_config,
        force,
    }))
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
    let mut branch = None;
    let mut event = crate::config::TriggerEvent::Push;
    let mut schedule = None;
    let mut steps = Vec::new();
    let mut env = std::collections::BTreeMap::new();
    let mut secret_file = None;
    let mut extra_outputs = Vec::new();
    let mut memory_ceiling_mib = default_ceiling_mib();
    let mut nix_eval_jobs_binary = "nix-eval-jobs".to_owned();
    let mut nix_binary = "nix".to_owned();

    let mut seen_args = 0_usize;
    while let Some(arg) = iter.next() {
        seen_args = seen_args.saturating_add(1);
        if seen_args > RUN_LOCAL_ARGS_MAX {
            return Err(UsageError::InvalidOption(format!(
                "too many arguments (maximum {RUN_LOCAL_ARGS_MAX})"
            )));
        }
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
            "--branch" => {
                let raw = next_utf8(&mut iter, "--branch")?;
                let parsed = parse_branch_opt("--branch", raw)?;
                set_unique_option(&mut branch, "--branch", parsed)?;
            },
            "--event" => {
                let raw = next_utf8(&mut iter, "--event")?;
                event = crate::config::TriggerEvent::parse(&raw)
                    .ok_or(UsageError::InvalidOptionValue { option: "--event", value: raw })?;
            },
            "--schedule" => {
                let raw = next_utf8(&mut iter, "--schedule")?;
                let parsed = parse_schedule_opt("--schedule", raw)?;
                set_unique_option(&mut schedule, "--schedule", parsed)?;
            },
            "--step" => {
                let raw = next_utf8(&mut iter, "--step")?;
                let step = crate::config::StepName::parse(&raw)
                    .map_err(|_| UsageError::InvalidOptionValue { option: "--step", value: raw })?;
                steps.push(step);
            },
            "--env" => {
                let raw = next_utf8(&mut iter, "--env")?;
                let Some((raw_key, raw_value)) = raw.split_once('=') else {
                    return Err(UsageError::InvalidOptionValue { option: "--env", value: raw });
                };
                if raw_value.as_bytes().contains(&0) {
                    return Err(UsageError::InvalidOptionValue { option: "--env", value: raw });
                }
                let key = crate::config::EnvKey::parse(raw_key).map_err(|_| {
                    UsageError::InvalidOptionValue { option: "--env", value: raw.clone() }
                })?;
                env.insert(key, raw_value.to_owned());
            },
            "--secret-file" => {
                let raw = next_utf8(&mut iter, "--secret-file")?;
                let parsed = parse_secret_file_opt("--secret-file", raw)?;
                set_unique_option(&mut secret_file, "--secret-file", parsed)?;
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

    if schedule.is_some() && event != crate::config::TriggerEvent::Schedule {
        return Err(UsageError::InvalidOption("--schedule needs --event schedule".to_owned()));
    }

    Ok(Command::RunLocal(RunLocalArgs {
        repo_path,
        flake_ref,
        system,
        branch,
        event,
        schedule,
        steps,
        env,
        secret_file,
        extra_outputs,
        memory_ceiling_mib,
        nix_eval_jobs_binary,
        nix_binary,
    }))
}

fn parse_branch_opt(option: &'static str, raw: String) -> Result<String, UsageError> {
    if raw.is_empty()
        || raw.len() > crate::config::MAX_ATTR_LEN
        || raw.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(UsageError::InvalidOptionValue { option, value: raw });
    }
    Ok(raw)
}

fn parse_schedule_opt(option: &'static str, raw: String) -> Result<String, UsageError> {
    if raw.trim().is_empty()
        || raw.len() > project_config::TRIGGER_SCHEDULE_NAME_MAX_LEN
        || raw.contains(char::is_control)
    {
        return Err(UsageError::InvalidOptionValue { option, value: raw });
    }
    Ok(raw)
}

fn parse_secret_file_opt(
    option: &'static str,
    raw: String,
) -> Result<std::path::PathBuf, UsageError> {
    if raw.is_empty() || raw.as_bytes().contains(&0) {
        return Err(UsageError::InvalidOptionValue { option, value: raw });
    }
    Ok(std::path::PathBuf::from(raw))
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
    let mut image_pull_secrets: Vec<String> = Vec::new();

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
            "--image-pull-secret" => {
                image_pull_secrets.push(next_utf8(&mut iter, "--image-pull-secret")?);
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
                image_pull_secrets,
            }
        },
        Some("podman") => {
            if namespace.is_some()
                || node_name.is_some()
                || pvc_name.is_some()
                || !image_pull_secrets.is_empty()
            {
                return Err(UsageError::InvalidOption(
                    "--namespace, --node-name, --pvc-name, and --image-pull-secret are only \
                     valid with --backend k8s"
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
                || !image_pull_secrets.is_empty()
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

fn parse_observe_nix_daemon<I, S>(mut iter: I) -> Result<Command, UsageError>
where
    I: Iterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut socket_path: Option<std::path::PathBuf> = None;
    let mut socket_mode: Option<crate::daemon_observer::SocketMode> = None;
    let mut daemon_memory_limit_bytes: Option<u64> = None;
    let mut daemon_cpu_limit_millicores: Option<u32> = None;
    let mut daemon_cgroup: Option<std::path::PathBuf> = None;
    let mut sample_interval_ms: Option<u64> = None;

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
            "--socket" => {
                let raw = next_utf8(&mut iter, "--socket")?;
                let path = std::path::PathBuf::from(&raw);
                if !path.is_absolute() || path.parent().is_none() || path.file_name().is_none() {
                    return Err(UsageError::InvalidOptionValue { option: "--socket", value: raw });
                }
                set_unique_option(&mut socket_path, "--socket", path)?;
            },
            "--socket-mode" => {
                let raw = next_utf8(&mut iter, "--socket-mode")?;
                let Some(mode) = crate::daemon_observer::SocketMode::parse(&raw) else {
                    return Err(UsageError::InvalidOptionValue {
                        option: "--socket-mode",
                        value: raw,
                    });
                };
                set_unique_option(&mut socket_mode, "--socket-mode", mode)?;
            },
            "--daemon-memory-limit-bytes" => {
                let raw = next_utf8(&mut iter, "--daemon-memory-limit-bytes")?;
                let bytes = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|&v| {
                        (crate::daemon_observer::DAEMON_MEMORY_LIMIT_BYTES_MIN
                            ..=crate::daemon_observer::DAEMON_MEMORY_LIMIT_BYTES_MAX)
                            .contains(&v)
                    })
                    .ok_or(UsageError::InvalidOptionValue {
                        option: "--daemon-memory-limit-bytes",
                        value: raw,
                    })?;
                set_unique_option(
                    &mut daemon_memory_limit_bytes,
                    "--daemon-memory-limit-bytes",
                    bytes,
                )?;
            },
            "--daemon-cpu-limit-millicores" => {
                let raw = next_utf8(&mut iter, "--daemon-cpu-limit-millicores")?;
                let mc = raw
                    .parse::<u32>()
                    .ok()
                    .filter(|&v| v > 0 && v <= crate::headroom::CORES_MILLICORES_MAX)
                    .ok_or(UsageError::InvalidOptionValue {
                        option: "--daemon-cpu-limit-millicores",
                        value: raw,
                    })?;
                set_unique_option(
                    &mut daemon_cpu_limit_millicores,
                    "--daemon-cpu-limit-millicores",
                    mc,
                )?;
            },
            "--daemon-cgroup" => {
                let raw = next_utf8(&mut iter, "--daemon-cgroup")?;
                let path = std::path::PathBuf::from(&raw);
                if !path.is_absolute() {
                    return Err(UsageError::InvalidOptionValue {
                        option: "--daemon-cgroup",
                        value: raw,
                    });
                }
                set_unique_option(&mut daemon_cgroup, "--daemon-cgroup", path)?;
            },
            "--sample-interval-ms" => {
                let raw = next_utf8(&mut iter, "--sample-interval-ms")?;
                let ms = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|&v| {
                        (crate::daemon_observer::SAMPLE_INTERVAL_MS_MIN
                            ..=crate::daemon_observer::SAMPLE_INTERVAL_MS_MAX)
                            .contains(&v)
                    })
                    .ok_or(UsageError::InvalidOptionValue {
                        option: "--sample-interval-ms",
                        value: raw,
                    })?;
                set_unique_option(&mut sample_interval_ms, "--sample-interval-ms", ms)?;
            },
            other => return Err(UsageError::UnexpectedArgument(other.to_owned())),
        }
    }

    let Some(socket_path) = socket_path else {
        return Err(UsageError::InvalidOption("observe-nix-daemon requires --socket".to_owned()));
    };
    Ok(Command::ObserveNixDaemon(crate::daemon_observer::ObserverConfig {
        socket_path,
        socket_mode: socket_mode.unwrap_or_default(),
        daemon_memory_limit_bytes,
        daemon_cpu_limit_millicores,
        daemon_cgroup,
        sample_interval: std::time::Duration::from_millis(
            sample_interval_ms.unwrap_or(crate::daemon_observer::DEFAULT_SAMPLE_INTERVAL_MS),
        ),
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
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
    Init(crate::init::InitError),
    Batch(crate::batch::BatchError),
    Publish(crate::publish::PublishError),
    Serialize(serde_json::Error),
    Write(std::io::Error),
    Config(crate::config::ConfigError),
    ProjectConfig(project_config::ParseError),
    SecretFile(String),
    Nix(crate::nix::NixError),
    Pipeline(crate::pipeline::PipelineError),
    Runtime(std::io::Error),
    PipelineFailed,
    Agent(crate::agent::Error),
    Observer(crate::daemon_observer::ObserverError),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Detect(error) => std::fmt::Display::fmt(error, f),
            Self::Init(error) => std::fmt::Display::fmt(error, f),
            Self::Batch(error) => std::fmt::Display::fmt(error, f),
            Self::Publish(error) => std::fmt::Display::fmt(error, f),
            Self::Serialize(error) => write!(f, "failed to serialize batch report: {error}"),
            Self::Write(error) => std::fmt::Display::fmt(error, f),
            Self::Config(error) => std::fmt::Display::fmt(error, f),
            Self::ProjectConfig(error) => std::fmt::Display::fmt(error, f),
            Self::SecretFile(message) => write!(f, "failed to load secret file: {message}"),
            Self::Nix(error) => std::fmt::Display::fmt(error, f),
            Self::Pipeline(error) => std::fmt::Display::fmt(error, f),
            Self::Runtime(error) => write!(f, "failed to initialize async runtime: {error}"),
            Self::PipelineFailed => f.write_str("one or more checks or steps failed"),
            Self::Agent(error) => std::fmt::Display::fmt(error, f),
            Self::Observer(error) => std::fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for RunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Detect(error) => Some(error),
            Self::Init(error) => Some(error),
            Self::Batch(error) => Some(error),
            Self::Publish(error) => Some(error),
            Self::Serialize(error) => Some(error),
            Self::Write(error) | Self::Runtime(error) => Some(error),
            Self::Config(error) => Some(error),
            Self::ProjectConfig(error) => Some(error),
            Self::SecretFile(_) | Self::PipelineFailed => None,
            Self::Nix(error) => Some(error),
            Self::Pipeline(error) => Some(error),
            Self::Agent(error) => Some(error),
            Self::Observer(error) => Some(error),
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
        },
        Command::Init(args) => {
            let outcome = crate::init::run_init(args).map_err(RunError::Init)?;
            writeln!(out, "template: {}", outcome.selection.template()).map_err(RunError::Write)?;
            if outcome.selection == crate::init::TemplateSelection::DetectedNixOverCargo {
                writeln!(
                    out,
                    "note: detected both flake.nix and Cargo.toml; selected nix template \
                     (use --template rust to override)"
                )
                .map_err(RunError::Write)?;
            }
            for path in &outcome.written_paths {
                writeln!(out, "wrote: {}", path.display()).map_err(RunError::Write)?;
            }
        },
        Command::ValidateConfig { path } => {
            if path.file_name().and_then(std::ffi::OsStr::to_str)
                == Some(crate::mutation_diff::PROJECT_CONFIG_FILE_NAME)
            {
                let config = load_project_config_file(path)?;
                writeln!(out, "project.slug: {}", config.project().slug())
                    .map_err(RunError::Write)?;
                writeln!(out, "fuzz_targets: {}", config.fuzz_targets().len())
                    .map_err(RunError::Write)?;
                writeln!(out, "mutation_targets: {}", config.mutation_targets().len())
                    .map_err(RunError::Write)?;
            } else {
                let config = crate::config::CiConfig::load_from_file(path, false)
                    .map_err(RunError::Config)?;
                let repo_dir = path.parent().unwrap_or(std::path::Path::new(""));
                config.check_schedules(repo_dir).map_err(RunError::Config)?;
                let order = config.topological_order().map_err(RunError::Config)?;
                writeln!(out, "nix.enabled: {}", config.nix.enabled).map_err(RunError::Write)?;
                writeln!(out, "steps: {}", config.steps.len()).map_err(RunError::Write)?;
                for index in order {
                    writeln!(out, "  - {}", config.steps[index].name).map_err(RunError::Write)?;
                }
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
            crate::check_conditions::check_names(&config.nix, &eval_result.discovered, system)
                .map_err(RunError::Config)?;
        },
        Command::RunLocal(args) => {
            let sink = crate::logs::TerminalLogSink::stderr();
            run_local_with_sink(args, out, &sink)?;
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
        Command::ObserveNixDaemon(config) => {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(RunError::Runtime)?;
            runtime
                .block_on(crate::daemon_observer::run_observer_until_signal(config.clone()))
                .map_err(RunError::Observer)?;
        },
        Command::Publish { args, words } => {
            crate::publish::run(args, words, out).map_err(RunError::Publish)?;
        },
        Command::Version => {
            let build = BUILD.map_or_else(String::new, |build| format!(" (build {build})"));
            writeln!(out, "garimpo-worker {VERSION}{build}").map_err(RunError::Write)?;
        },
        Command::Help => {
            writeln!(out, "{USAGE}").map_err(RunError::Write)?;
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
    out.flush().map_err(RunError::Write)?;
    Ok(())
}

fn load_project_config_file(
    path: &std::path::Path,
) -> Result<project_config::ProjectConfig, RunError> {
    use std::io::Read as _;

    let meta = std::fs::metadata(path)
        .map_err(|error| RunError::Config(crate::config::ConfigError::Io(error.to_string())))?;
    if !meta.file_type().is_file() {
        return Err(RunError::Config(crate::config::ConfigError::UnsafeConfigPath {
            path: path.display().to_string(),
            reason: "config path must be a regular file",
        }));
    }
    let meta_bytes = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    if meta_bytes > project_config::CONFIG_BYTES_MAX {
        return Err(RunError::ProjectConfig(project_config::ParseError::from(
            project_config::ValidationError::ConfigTooLarge {
                bytes: meta_bytes,
                max: project_config::CONFIG_BYTES_MAX,
            },
        )));
    }
    let file = std::fs::File::open(path)
        .map_err(|error| RunError::Config(crate::config::ConfigError::Io(error.to_string())))?;
    let opened_meta = file
        .metadata()
        .map_err(|error| RunError::Config(crate::config::ConfigError::Io(error.to_string())))?;
    if !opened_meta.file_type().is_file() {
        return Err(RunError::Config(crate::config::ConfigError::UnsafeConfigPath {
            path: path.display().to_string(),
            reason: "config path must be a regular file",
        }));
    }
    let cap = u64::try_from(project_config::CONFIG_BYTES_MAX.saturating_add(1)).unwrap_or(u64::MAX);
    let mut raw_bytes = Vec::with_capacity(meta_bytes.min(project_config::CONFIG_BYTES_MAX));
    file.take(cap)
        .read_to_end(&mut raw_bytes)
        .map_err(|error| RunError::Config(crate::config::ConfigError::Io(error.to_string())))?;
    if raw_bytes.len() > project_config::CONFIG_BYTES_MAX {
        return Err(RunError::ProjectConfig(project_config::ParseError::from(
            project_config::ValidationError::ConfigTooLarge {
                bytes: raw_bytes.len(),
                max: project_config::CONFIG_BYTES_MAX,
            },
        )));
    }
    assert!(raw_bytes.len() <= project_config::CONFIG_BYTES_MAX);
    let content = String::from_utf8(raw_bytes)
        .map_err(|error| RunError::Config(crate::config::ConfigError::Io(error.to_string())))?;
    project_config::parse(&content).map_err(RunError::ProjectConfig)
}

fn detect_git_branch(repo_path: &std::path::Path) -> String {
    let Ok(output) = std::process::Command::new("git")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .stdin(std::process::Stdio::null())
        .arg("-C")
        .arg(repo_path)
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .output()
    else {
        return DEFAULT_LOCAL_BRANCH.to_owned();
    };
    if !output.status.success() {
        return DEFAULT_LOCAL_BRANCH.to_owned();
    }
    let Ok(stdout) = std::str::from_utf8(&output.stdout) else {
        return DEFAULT_LOCAL_BRANCH.to_owned();
    };
    let trimmed = stdout.trim();
    let branch = if trimmed.is_empty()
        || trimmed.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        DEFAULT_LOCAL_BRANCH.to_owned()
    } else {
        trimmed.to_owned()
    };
    assert_ne!(branch, "");
    branch
}

fn load_secret_file(path: &std::path::Path) -> Result<crate::secrets::SecretStore, RunError> {
    use std::io::Read as _;

    let meta = std::fs::metadata(path).map_err(|error| {
        RunError::SecretFile(format!("failed to stat {}: {error}", path.display()))
    })?;
    if !meta.file_type().is_file() {
        return Err(RunError::SecretFile(format!("{} is not a regular file", path.display())));
    }
    let meta_bytes = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    if meta_bytes > crate::config::MAX_CONFIG_BYTES {
        return Err(RunError::SecretFile(format!(
            "secret file exceeds maximum {} bytes",
            crate::config::MAX_CONFIG_BYTES
        )));
    }
    let file = std::fs::File::open(path).map_err(|error| {
        RunError::SecretFile(format!("failed to open {}: {error}", path.display()))
    })?;
    let opened_meta = file.metadata().map_err(|error| {
        RunError::SecretFile(format!("failed to stat {}: {error}", path.display()))
    })?;
    if !opened_meta.file_type().is_file() {
        return Err(RunError::SecretFile(format!("{} is not a regular file", path.display())));
    }
    let cap = u64::try_from(crate::config::MAX_CONFIG_BYTES.saturating_add(1)).unwrap_or(u64::MAX);
    let mut raw_bytes = zeroize::Zeroizing::new(Vec::with_capacity(
        meta_bytes.min(crate::config::MAX_CONFIG_BYTES),
    ));
    file.take(cap).read_to_end(&mut raw_bytes).map_err(|error| {
        RunError::SecretFile(format!("failed to read {}: {error}", path.display()))
    })?;
    if raw_bytes.len() > crate::config::MAX_CONFIG_BYTES {
        return Err(RunError::SecretFile(format!(
            "secret file exceeds maximum {} bytes",
            crate::config::MAX_CONFIG_BYTES
        )));
    }
    let content = match String::from_utf8(std::mem::take(&mut *raw_bytes)) {
        Ok(content) => zeroize::Zeroizing::new(content),
        Err(error) => {
            drop(zeroize::Zeroizing::new(error.into_bytes()));
            return Err(RunError::SecretFile("secret file must be valid UTF-8".to_owned()));
        },
    };
    assert!(content.len() <= crate::config::MAX_CONFIG_BYTES);

    let mut store = crate::secrets::SecretStore::new();
    for (index, raw_line) in content.lines().enumerate() {
        let line_number = index + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            return Err(RunError::SecretFile(format!("line {line_number}: expected KEY=VALUE")));
        };
        let trimmed_key = raw_key.trim();
        let name = match crate::config::SecretName::parse(trimmed_key) {
            Ok(name) => name,
            Err(error) => {
                if crate::config::is_reserved_env_key(trimmed_key) {
                    return Err(RunError::Config(error));
                }
                let reason = match error {
                    crate::config::ConfigError::InvalidSecretName { reason, .. } => reason,
                    _ => "invalid secret name",
                };
                return Err(RunError::SecretFile(format!(
                    "line {line_number}: invalid secret name: {reason}"
                )));
            },
        };
        if raw_value.as_bytes().contains(&0) {
            return Err(RunError::SecretFile(format!(
                "line {line_number}: secret value must not contain NUL bytes"
            )));
        }
        if store.contains_name(name.as_str()) {
            return Err(RunError::SecretFile(format!(
                "line {line_number}: duplicate secret {:?}",
                name.as_str()
            )));
        }
        store.insert(name, crate::secrets::SecretValue::new(raw_value));
    }
    Ok(store)
}

fn apply_local_env_and_validate_secrets(
    config: &mut crate::config::CiConfig,
    cli_env: &std::collections::BTreeMap<crate::config::EnvKey, String>,
    secret_store: &crate::secrets::SecretStore,
) -> Result<(), RunError> {
    for env_key in cli_env.keys() {
        if secret_store.contains_name(env_key.as_str()) {
            return Err(RunError::Config(crate::config::ConfigError::SecretCollidesWithEnv {
                step: "<cli>".to_owned(),
                name: env_key.as_str().to_owned(),
            }));
        }
    }

    for step in &config.steps {
        for key in cli_env.keys() {
            if step.secrets.iter().any(|secret| secret.as_str() == key.as_str()) {
                return Err(RunError::Config(crate::config::ConfigError::SecretCollidesWithEnv {
                    step: step.name.as_str().to_owned(),
                    name: key.as_str().to_owned(),
                }));
            }
        }
        for env_key in step.env.keys() {
            if secret_store.contains_name(env_key.as_str()) {
                return Err(RunError::Config(crate::config::ConfigError::SecretCollidesWithEnv {
                    step: step.name.as_str().to_owned(),
                    name: env_key.as_str().to_owned(),
                }));
            }
        }
    }

    for step in &mut config.steps {
        for (key, value) in cli_env {
            step.env.insert(key.clone(), value.clone());
        }
    }

    Ok(())
}

fn run_local_with_sink(
    args: &RunLocalArgs,
    out: &mut impl std::io::Write,
    sink: &dyn crate::logs::LogSink,
) -> Result<(), RunError> {
    let host = HostInfo::detect().map_err(RunError::Detect)?;
    let system = args.system.unwrap_or_else(|| host.nix_system());
    let mut config = load_or_zero_config(&args.repo_path, system, args.flake_ref.is_some())?;
    append_extra_outputs(&mut config.nix, &args.extra_outputs);

    let mut config = crate::pipeline::filter_steps_for_targets(&config, &args.steps)
        .map_err(RunError::Pipeline)?;
    let secret_store = match &args.secret_file {
        Some(path) => load_secret_file(path)?,
        None => crate::secrets::SecretStore::new(),
    };
    apply_local_env_and_validate_secrets(&mut config, &args.env, &secret_store)?;

    let limits =
        crate::nix::EvalLimits::for_memory_ceiling(args.memory_ceiling_mib, host.cpu_cores())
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
        flake_ref_override: args.flake_ref.clone(),
    };
    let ref_name = args.branch.clone().unwrap_or_else(|| detect_git_branch(&args.repo_path));
    let context = crate::config::RunContext {
        event: args.event,
        ref_name,
        inputs: std::collections::BTreeMap::new(),
        schedule: args.schedule.clone(),
    };
    let reporter = crate::nix::MemoryEvalReporter::new();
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
            &secret_store,
            &reporter,
            sink,
        ))
        .map_err(RunError::Pipeline)?;

    write_pipeline_report(out, &outcome)?;
    if !outcome.succeeded() {
        return Err(RunError::PipelineFailed);
    }
    Ok(())
}

fn load_or_zero_config(
    repo_path: &std::path::Path,
    system: NixSystem,
    has_flake_override: bool,
) -> Result<crate::config::CiConfig, RunError> {
    match crate::config::CiConfig::load_from_repo(repo_path, system).map_err(RunError::Config)? {
        crate::config::ConfigLoadOutcome::FromFile(cfg) => {
            cfg.check_schedules(repo_path).map_err(RunError::Config)?;
            Ok(cfg)
        },
        crate::config::ConfigLoadOutcome::ZeroConfigFlake(cfg) => Ok(cfg),
        crate::config::ConfigLoadOutcome::NoConfig if has_flake_override => {
            Ok(crate::config::CiConfig::zero_config_flake(system))
        },
        crate::config::ConfigLoadOutcome::NoConfig => Ok(crate::config::CiConfig {
            nix: crate::config::NixConfig { enabled: false, ..crate::config::NixConfig::default() },
            inputs: project_config::DispatchInputSpecs::default(),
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
    for (check, skip) in &outcome.check_skips {
        writeln!(out, "[SKIP] {check}: {skip}").map_err(RunError::Write)?;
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
                if args.branch.as_deref() == Some("main")
                    && args.event == crate::config::TriggerEvent::Push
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
        let shown = String::from_utf8_lossy(&buf);
        assert!(shown.starts_with(&format!("garimpo-worker {}", crate::VERSION)), "{shown}");
        assert_eq!(shown.contains("(build "), crate::BUILD.is_some(), "{shown}");

        buf.clear();
        assert!(crate::run(&crate::Command::Info, &mut buf).is_ok());
        let info = String::from_utf8_lossy(&buf);
        let host = crate::HostInfo::detect().unwrap();
        assert!(info.contains(&format!("os: {}\n", host.os())));
        assert!(info.contains(&format!("arch: {}\n", host.arch())));
        assert!(info.contains(&format!("nix_system: {}\n", host.nix_system())));
        assert!(info.contains(&format!("cpu_cores: {}\n", host.cpu_cores())));
    }

    #[test]
    fn a_build_id_is_eight_to_sixty_four_lowercase_letters_and_digits() {
        for build in ["siqjsnab", &"0".repeat(64)] {
            assert!(crate::build_is_well_formed(Some(build)), "{build}");
        }
        for build in ["", "siqjsna", &"0".repeat(65), "SIQJSNAB", "siqjsnab-dirty"] {
            assert!(!crate::build_is_well_formed(Some(build)), "{build}");
        }
        assert!(crate::build_is_well_formed(None));
    }

    #[test]
    fn parse_run_local_supports_step_env_secret_file_and_optional_branch() {
        let parsed = crate::Command::parse([
            "run-local",
            "/tmp/repo",
            "--step",
            "lint",
            "--step",
            "deploy",
            "--env",
            "FOO=bar=baz",
            "--env",
            "EMPTY=",
            "--secret-file",
            "/tmp/secrets.env",
        ])
        .unwrap();
        let crate::Command::RunLocal(args) = parsed else {
            panic!("expected RunLocal command");
        };
        assert_eq!(args.branch, None);
        assert_eq!(
            args.steps.iter().map(crate::config::StepName::as_str).collect::<Vec<_>>(),
            vec!["lint", "deploy"]
        );
        assert_eq!(
            args.env.get(&crate::config::EnvKey::parse("FOO").unwrap()).map(String::as_str),
            Some("bar=baz")
        );
        assert_eq!(
            args.env.get(&crate::config::EnvKey::parse("EMPTY").unwrap()).map(String::as_str),
            Some("")
        );
        assert_eq!(args.secret_file, Some(std::path::PathBuf::from("/tmp/secrets.env")));

        assert!(matches!(
            crate::Command::parse(["run-local", "/tmp/repo", "--env", "MISSING_EQUALS"]),
            Err(crate::UsageError::InvalidOptionValue { option: "--env", .. })
        ));
        assert!(matches!(
            crate::Command::parse(["run-local", "/tmp/repo", "--env", "PATH=/tmp"]),
            Err(crate::UsageError::InvalidOptionValue { option: "--env", .. })
        ));
        assert!(matches!(
            crate::Command::parse(["run-local", "/tmp/repo", "--step", "-bad"]),
            Err(crate::UsageError::InvalidOptionValue { option: "--step", .. })
        ));
        assert!(matches!(
            crate::Command::parse(["run-local", "/tmp/repo", "--branch", ""]),
            Err(crate::UsageError::InvalidOptionValue { option: "--branch", .. })
        ));
        assert!(matches!(
            crate::Command::parse(["run-local", "/tmp/repo", "--branch", "bad branch"]),
            Err(crate::UsageError::InvalidOptionValue { option: "--branch", .. })
        ));
        assert!(matches!(
            crate::Command::parse(["run-local", "/tmp/repo", "--branch", "a", "--branch", "b"]),
            Err(crate::UsageError::InvalidOption(_))
        ));
        assert!(matches!(
            crate::Command::parse(["run-local", "/tmp/repo", "--secret-file", ""]),
            Err(crate::UsageError::InvalidOptionValue { option: "--secret-file", .. })
        ));
        assert!(matches!(
            crate::Command::parse([
                "run-local",
                "/tmp/repo",
                "--secret-file",
                "/tmp/a.secrets",
                "--secret-file",
                "/tmp/b.secrets",
            ]),
            Err(crate::UsageError::InvalidOption(_))
        ));
        assert!(matches!(
            crate::Command::parse(["run-local", "/tmp/repo", "--env", "FOO=bar\0baz"]),
            Err(crate::UsageError::InvalidOptionValue { option: "--env", .. })
        ));
        let mut too_many = vec!["run-local".to_owned(), "/tmp/repo".to_owned()];
        for index in 0..crate::RUN_LOCAL_ARGS_MAX {
            too_many.push("--step".to_owned());
            too_many.push(format!("step-{index}"));
        }
        assert!(matches!(
            crate::Command::parse(too_many),
            Err(crate::UsageError::InvalidOption(_))
        ));
    }

    #[test]
    fn detect_git_branch_reads_head_and_falls_back_to_main() {
        let non_git = crate::nix::TempDirGuard::create("garimpo-no-git").unwrap();
        assert_eq!(crate::detect_git_branch(non_git.path()), "refs/heads/main");

        let git_repo = crate::nix::TempDirGuard::create("garimpo-git-branch").unwrap();
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(git_repo.path())
            .args(["init", "--quiet", "-b", "feature/local-logs"])
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(crate::detect_git_branch(git_repo.path()), "refs/heads/feature/local-logs");

        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(git_repo.path())
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--allow-empty",
                "--quiet",
                "-m",
                "init",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(git_repo.path())
            .args(["checkout", "--quiet", "--detach", "HEAD"])
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(crate::detect_git_branch(git_repo.path()), "refs/heads/main");
    }

    #[test]
    fn run_local_streams_live_logs_filters_steps_injects_env_and_masks_secrets() {
        let temp = crate::nix::TempDirGuard::create("garimpo-run-local").unwrap();
        let ci_toml = r#"
[nix]
enabled = false

[[steps]]
name = "prepare"
command = "echo PREPARE_ENV=$LOCAL_FLAG"

[[steps]]
name = "target"
needs = ["prepare"]
secrets = ["DEPLOY_TOKEN"]
command = "echo TOKEN=$DEPLOY_TOKEN FLAG=$LOCAL_FLAG"

[[steps]]
name = "skipped-other"
command = "echo SHOULD_NOT_RUN"
"#;
        std::fs::write(temp.path().join("ci.toml"), ci_toml).unwrap();
        let secret_path = temp.path().join("local.secrets");
        std::fs::write(&secret_path, "# local secrets\nDEPLOY_TOKEN=ghp_LocalSuperSecret9876\n")
            .unwrap();

        let parsed = crate::Command::parse([
            "run-local",
            temp.path().to_str().unwrap(),
            "--step",
            "target",
            "--env",
            "LOCAL_FLAG=enabled",
            "--secret-file",
            secret_path.to_str().unwrap(),
        ])
        .unwrap();
        let crate::Command::RunLocal(args) = parsed else {
            panic!("expected RunLocal");
        };

        let sink = crate::logs::TerminalLogSink::new(Vec::new());
        let mut out = Vec::new();
        crate::run_local_with_sink(&args, &mut out, &sink).unwrap();

        let streamed = String::from_utf8(sink.into_inner()).unwrap();
        assert!(streamed.contains("PREPARE_ENV=enabled"));
        assert!(streamed.contains("TOKEN=[REDACTED] FLAG=enabled"));
        assert!(!streamed.contains("ghp_LocalSuperSecret9876"));
        assert!(!streamed.contains("SHOULD_NOT_RUN"));

        let report = String::from_utf8(out).unwrap();
        assert!(report.contains("[PASS] step prepare"));
        assert!(report.contains("[PASS] step target"));
        assert!(!report.contains("skipped-other"));
    }

    #[test]
    fn run_local_rejects_secret_collisions_and_preserves_pull_request_secret_guard() {
        let temp = crate::nix::TempDirGuard::create("garimpo-run-local-guard").unwrap();
        let ci_toml = r#"
[nix]
enabled = false

[[steps]]
name = "deploy"
env = { EXISTING_ENV = "value" }
secrets = ["DEPLOY_TOKEN"]
command = "echo $DEPLOY_TOKEN"
"#;
        std::fs::write(temp.path().join("ci.toml"), ci_toml).unwrap();

        let reserved_secret_file = temp.path().join("reserved.secrets");
        std::fs::write(&reserved_secret_file, "PATH=/evil\n").unwrap();
        let crate::Command::RunLocal(args) = crate::Command::parse([
            "run-local",
            temp.path().to_str().unwrap(),
            "--secret-file",
            reserved_secret_file.to_str().unwrap(),
        ])
        .unwrap() else {
            panic!("expected RunLocal");
        };
        let err = crate::run_local_with_sink(
            &args,
            &mut Vec::new(),
            &crate::logs::TerminalLogSink::new(Vec::new()),
        )
        .unwrap_err();
        assert!(matches!(
            err,
            crate::RunError::Config(crate::config::ConfigError::InvalidSecretName { .. })
        ));

        let colliding_secret_file = temp.path().join("colliding.secrets");
        std::fs::write(&colliding_secret_file, "EXISTING_ENV=secret_value\n").unwrap();
        let crate::Command::RunLocal(args) = crate::Command::parse([
            "run-local",
            temp.path().to_str().unwrap(),
            "--secret-file",
            colliding_secret_file.to_str().unwrap(),
        ])
        .unwrap() else {
            panic!("expected RunLocal");
        };
        let err = crate::run_local_with_sink(
            &args,
            &mut Vec::new(),
            &crate::logs::TerminalLogSink::new(Vec::new()),
        )
        .unwrap_err();
        assert!(matches!(
            err,
            crate::RunError::Config(crate::config::ConfigError::SecretCollidesWithEnv { .. })
        ));

        let valid_secret_file = temp.path().join("valid.secrets");
        std::fs::write(&valid_secret_file, "DEPLOY_TOKEN=secret_value\n").unwrap();
        let crate::Command::RunLocal(pr_args) = crate::Command::parse([
            "run-local",
            temp.path().to_str().unwrap(),
            "--event",
            "pull_request",
            "--secret-file",
            valid_secret_file.to_str().unwrap(),
        ])
        .unwrap() else {
            panic!("expected RunLocal");
        };
        let err = crate::run_local_with_sink(
            &pr_args,
            &mut Vec::new(),
            &crate::logs::TerminalLogSink::new(Vec::new()),
        )
        .unwrap_err();
        assert!(matches!(
            err,
            crate::RunError::Pipeline(crate::pipeline::PipelineError::Step(
                crate::step::StepError::SecretNotAllowedForPullRequest { .. }
            ))
        ));
    }

    #[test]
    fn run_local_takes_a_schedule_only_with_the_schedule_event() {
        let parse = |options: &[&str]| {
            crate::Command::parse(["run-local", "/tmp/repo"].iter().chain(options).copied())
        };
        let crate::Command::RunLocal(args) =
            parse(&["--schedule", "weekly checks", "--event", "schedule"]).unwrap()
        else {
            panic!("expected RunLocal");
        };
        assert_eq!(args.schedule.as_deref(), Some("weekly checks"));
        for options in [
            vec!["--schedule", "nightly"],
            vec!["--schedule", "nightly", "--event", "push"],
            vec!["--schedule", "a", "--schedule", "b", "--event", "schedule"],
        ] {
            assert!(
                matches!(parse(&options), Err(crate::UsageError::InvalidOption(_))),
                "{options:?}"
            );
        }
        assert!(matches!(
            parse(&["--schedule", " ", "--event", "schedule"]),
            Err(crate::UsageError::InvalidOptionValue { option: "--schedule", .. })
        ));
    }

    #[test]
    fn validate_config_checks_named_schedules_against_the_garimpo_toml_beside_it() {
        let temp = crate::nix::TempDirGuard::create("garimpo-validate-schedule").unwrap();
        let ci_toml = temp.path().join("ci.toml");
        std::fs::write(
            &ci_toml,
            "[[steps]]\nname = \"weekly\"\ncommand = \"true\"\nwhen.schedule = [\"weekly\"]\n",
        )
        .unwrap();
        let validate = || {
            let command = crate::Command::ValidateConfig { path: ci_toml.clone() };
            crate::run(&command, &mut Vec::new())
        };
        assert!(matches!(
            validate(),
            Err(crate::RunError::Config(crate::config::ConfigError::UnknownWhenSchedule { .. }))
        ));
        std::fs::write(
            temp.path().join("garimpo.toml"),
            r#"
[project]
slug = "demo"
repo_url = "https://github.com/example/demo"
default_branch = "main"

[[triggers.schedules]]
name = "weekly"
cron = "0 6 * * 1"
"#,
        )
        .unwrap();
        assert!(validate().is_ok());

        let mut out = Vec::new();
        let command = crate::Command::ValidateConfig { path: temp.path().join("garimpo.toml") };
        crate::run(&command, &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "project.slug: demo\nfuzz_targets: 0\nmutation_targets: 0\n"
        );
    }

    #[test]
    fn validate_config_supports_valid_and_invalid_garimpo_and_ci_toml() {
        let temp = crate::nix::TempDirGuard::create("garimpo-validate-cfg").unwrap();

        let valid_garimpo = temp.path().join("garimpo.toml");
        std::fs::write(
            &valid_garimpo,
            r#"
[project]
slug = "demo-project"
repo_url = "https://github.com/example/demo-project"
default_branch = "main"

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/example/demo-fuzz:main"
binary = "/targets/parser"
default_duration_seconds = 600
cpu_millicores = 1000
memory_mib = 512

[[mutation_targets]]
name = "demo-mutants"
image = "ghcr.io/example/demo-mutants:main"
tool = "cargo_mutants"
default_duration_seconds = 1800
default_overrun_policy = "allow_overrun"
cpu_millicores = 2000
memory_mib = 2048
"#,
        )
        .unwrap();

        let mut out = Vec::new();
        crate::run(&crate::Command::ValidateConfig { path: valid_garimpo }, &mut out).unwrap();
        let rendered = String::from_utf8(out).unwrap();
        assert_eq!(rendered, "project.slug: demo-project\nfuzz_targets: 1\nmutation_targets: 1\n");

        let schedule_only_dir = temp.path().join("schedule-only");
        std::fs::create_dir_all(&schedule_only_dir).unwrap();
        let schedule_only_garimpo = schedule_only_dir.join("garimpo.toml");
        std::fs::write(
            &schedule_only_garimpo,
            r#"
[project]
slug = "demo-schedule-only"
repo_url = "https://github.com/example/demo-schedule-only"
default_branch = "main"

[[triggers.schedules]]
name = "nightly"
cron = "0 4 * * *"
"#,
        )
        .unwrap();
        let mut schedule_out = Vec::new();
        crate::run(
            &crate::Command::ValidateConfig { path: schedule_only_garimpo },
            &mut schedule_out,
        )
        .unwrap();
        let schedule_rendered = String::from_utf8(schedule_out).unwrap();
        assert_eq!(
            schedule_rendered,
            "project.slug: demo-schedule-only\nfuzz_targets: 0\nmutation_targets: 0\n",
        );

        let invalid_dir = temp.path().join("invalid");
        std::fs::create_dir_all(&invalid_dir).unwrap();
        let invalid_garimpo = invalid_dir.join("garimpo.toml");
        std::fs::write(
            &invalid_garimpo,
            r#"
[project]
slug = "Bad Slug!"
repo_url = "https://github.com/example/demo-project"
default_branch = "main"
"#,
        )
        .unwrap();
        let err =
            crate::run(&crate::Command::ValidateConfig { path: invalid_garimpo }, &mut Vec::new())
                .unwrap_err();
        assert!(matches!(err, crate::RunError::ProjectConfig(_)));
        let message = err.to_string();
        assert!(message.contains("project.slug"));
        assert!(message.contains("fuzz_targets"));

        let valid_ci = temp.path().join("ci.toml");
        std::fs::write(
            &valid_ci,
            r#"
[nix]
enabled = false

[[steps]]
name = "test"
command = "echo ok"
"#,
        )
        .unwrap();
        let mut ci_out = Vec::new();
        crate::run(&crate::Command::ValidateConfig { path: valid_ci }, &mut ci_out).unwrap();
        let ci_rendered = String::from_utf8(ci_out).unwrap();
        assert_eq!(ci_rendered, "nix.enabled: false\nsteps: 1\n  - test\n");

        let invalid_ci = invalid_dir.join("ci.toml");
        std::fs::write(&invalid_ci, "[[steps]]\nname = \"\"\ncommand = \"echo\"\n").unwrap();
        let ci_err =
            crate::run(&crate::Command::ValidateConfig { path: invalid_ci }, &mut Vec::new())
                .unwrap_err();
        assert!(matches!(ci_err, crate::RunError::Config(_)));
    }

    #[test]
    fn load_secret_file_redacts_invalid_keys_and_rejects_nul_bytes() {
        let temp = crate::nix::TempDirGuard::create("garimpo-secret-errors").unwrap();

        let malformed = temp.path().join("malformed.secrets");
        std::fs::write(&malformed, "postgres://user:SuperSecretPass99@host/db?sslmode=require\n")
            .unwrap();
        let err = crate::load_secret_file(&malformed).unwrap_err();
        assert!(matches!(err, crate::RunError::SecretFile(_)));
        let rendered = err.to_string();
        assert!(rendered.contains("line 1"));
        assert!(!rendered.contains("SuperSecretPass99"));

        let nul_value = temp.path().join("nul.secrets");
        std::fs::write(&nul_value, b"API_KEY=abc\0def\n").unwrap();
        let nul_err = crate::load_secret_file(&nul_value).unwrap_err();
        assert!(matches!(nul_err, crate::RunError::SecretFile(_)));
        assert!(nul_err.to_string().contains("NUL"));
    }

    #[test]
    fn validate_config_reports_oversized_garimpo_toml_even_with_multibyte_utf8() {
        let temp = crate::nix::TempDirGuard::create("garimpo-oversized-cfg").unwrap();
        let oversized = temp.path().join("garimpo.toml");
        let mut bytes = vec![b'a'; project_config::CONFIG_BYTES_MAX];
        bytes.extend_from_slice("é".as_bytes());
        std::fs::write(&oversized, &bytes).unwrap();

        let err = crate::run(&crate::Command::ValidateConfig { path: oversized }, &mut Vec::new())
            .unwrap_err();
        assert!(matches!(
            err,
            crate::RunError::ProjectConfig(ref parse_err)
                if matches!(
                    parse_err.first(),
                    Some(project_config::ValidationError::ConfigTooLarge { .. })
                )
        ));
    }

    #[test]
    fn run_local_step_filter_isolates_unselected_secret_collisions_and_skips_unneeded_nix() {
        let temp = crate::nix::TempDirGuard::create("garimpo-step-isolation").unwrap();
        std::fs::write(temp.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        let ci_toml = r#"
[nix]
enabled = true

[[steps]]
name = "safe"
command = "echo SAFE=$DEPLOY_TOKEN"

[[steps]]
name = "deploy"
secrets = ["DEPLOY_TOKEN"]
command = "echo DEPLOY=$DEPLOY_TOKEN"
"#;
        std::fs::write(temp.path().join("ci.toml"), ci_toml).unwrap();

        let parsed = crate::Command::parse([
            "run-local",
            temp.path().to_str().unwrap(),
            "--step",
            "safe",
            "--env",
            "DEPLOY_TOKEN=local-override",
            "--nix-eval-jobs",
            "/nonexistent/nix-eval-jobs",
        ])
        .unwrap();
        let crate::Command::RunLocal(args) = parsed else {
            panic!("expected RunLocal");
        };

        let sink = crate::logs::TerminalLogSink::new(Vec::new());
        let mut out = Vec::new();
        crate::run_local_with_sink(&args, &mut out, &sink).unwrap();

        let streamed = String::from_utf8(sink.into_inner()).unwrap();
        assert!(streamed.contains("SAFE=local-override"));
        let report = String::from_utf8(out).unwrap();
        assert!(report.contains("[PASS] step safe"));
        assert!(!report.contains("deploy"));
    }

    #[test]
    fn validate_config_and_run_local_handle_matrix_groups_and_single_instances() {
        let temp = crate::nix::TempDirGuard::create("garimpo-matrix-cli").unwrap();
        let ci_toml = r#"
[nix]
enabled = false

[[steps]]
name = "test"
env = { PROFILE = "{matrix.profile}" }
command = "echo RUN={matrix.profile}"
[steps.matrix]
profile = ["debug", "release"]

[[steps]]
name = "publish"
needs = ["test"]
command = "echo PUBLISH"
"#;
        let config_path = temp.path().join("ci.toml");
        std::fs::write(&config_path, ci_toml).unwrap();

        let validate_cmd =
            crate::Command::parse(["validate-config", config_path.to_str().unwrap()]).unwrap();
        let mut validate_out = Vec::new();
        crate::run(&validate_cmd, &mut validate_out).unwrap();
        let validate_text = String::from_utf8(validate_out).unwrap();
        assert!(validate_text.contains("steps: 3"), "{validate_text}");
        assert!(validate_text.contains("  - test/debug"), "{validate_text}");
        assert!(validate_text.contains("  - test/release"), "{validate_text}");
        assert!(validate_text.contains("  - publish"), "{validate_text}");

        let group_parsed =
            crate::Command::parse(["run-local", temp.path().to_str().unwrap(), "--step", "test"])
                .unwrap();
        let crate::Command::RunLocal(group_args) = group_parsed else {
            panic!("expected RunLocal");
        };
        let group_sink = crate::logs::TerminalLogSink::new(Vec::new());
        let mut group_out = Vec::new();
        crate::run_local_with_sink(&group_args, &mut group_out, &group_sink).unwrap();
        let group_report = String::from_utf8(group_out).unwrap();
        assert!(group_report.contains("[PASS] step test/debug"), "{group_report}");
        assert!(group_report.contains("[PASS] step test/release"), "{group_report}");
        assert!(!group_report.contains("publish"), "{group_report}");

        let single_parsed = crate::Command::parse([
            "run-local",
            temp.path().to_str().unwrap(),
            "--step",
            "test/debug",
        ])
        .unwrap();
        let crate::Command::RunLocal(single_args) = single_parsed else {
            panic!("expected RunLocal");
        };
        let single_sink = crate::logs::TerminalLogSink::new(Vec::new());
        let mut single_out = Vec::new();
        crate::run_local_with_sink(&single_args, &mut single_out, &single_sink).unwrap();
        let single_report = String::from_utf8(single_out).unwrap();
        assert!(single_report.contains("[PASS] step test/debug"), "{single_report}");
        assert!(!single_report.contains("test/release"), "{single_report}");
        assert!(!single_report.contains("publish"), "{single_report}");
    }

    #[test]
    fn parse_and_run_init_command() {
        let default_cmd = crate::Command::parse(["init"]).unwrap();
        assert_eq!(
            default_cmd,
            crate::Command::Init(crate::init::InitArgs {
                dir: std::path::PathBuf::from("."),
                template: None,
                project_config: false,
                force: false,
            })
        );

        let full_cmd = crate::Command::parse([
            "init",
            "/tmp/example",
            "--template",
            "node",
            "--project-config",
            "--force",
        ])
        .unwrap();
        assert_eq!(
            full_cmd,
            crate::Command::Init(crate::init::InitArgs {
                dir: std::path::PathBuf::from("/tmp/example"),
                template: Some(crate::init::InitTemplate::Node),
                project_config: true,
                force: true,
            })
        );

        let bad_template = crate::Command::parse(["init", "--template", "python"]).unwrap_err();
        assert!(matches!(
            bad_template,
            crate::UsageError::InvalidOptionValue { option: "--template", .. }
        ));

        let temp = crate::nix::TempDirGuard::create("garimpo-cli-init").unwrap();
        std::fs::write(temp.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        std::fs::write(temp.path().join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();

        let cmd =
            crate::Command::parse(["init", temp.path().to_str().unwrap(), "--project-config"])
                .unwrap();
        let mut out = Vec::new();
        crate::run(&cmd, &mut out).unwrap();
        let rendered = String::from_utf8(out).unwrap();
        assert!(rendered.contains("template: nix"));
        assert!(rendered.contains("--template rust"));
        assert!(rendered.contains("ci.toml"));
        assert!(rendered.contains("garimpo.toml"));
    }

    #[test]
    fn parse_observe_nix_daemon_command() {
        let parsed = crate::Command::parse([
            "observe-nix-daemon",
            "--socket",
            "/nix/var/nix/daemon-socket/observer.sock",
            "--socket-mode",
            "0660",
            "--daemon-memory-limit-bytes",
            "17179869184",
            "--daemon-cpu-limit-millicores",
            "18000",
            "--sample-interval-ms",
            "200",
        ])
        .unwrap();
        assert_eq!(
            parsed,
            crate::Command::ObserveNixDaemon(crate::daemon_observer::ObserverConfig {
                socket_path: std::path::PathBuf::from("/nix/var/nix/daemon-socket/observer.sock"),
                socket_mode: crate::daemon_observer::SocketMode::OwnerAndGroup,
                daemon_memory_limit_bytes: Some(17_179_869_184),
                daemon_cpu_limit_millicores: Some(18_000),
                daemon_cgroup: None,
                sample_interval: std::time::Duration::from_millis(200),
            })
        );

        assert!(crate::Command::parse(["observe-nix-daemon"]).is_err());
        assert!(
            crate::Command::parse(["observe-nix-daemon", "--socket", "relative.sock"]).is_err()
        );
        assert!(crate::Command::parse(["observe-nix-daemon", "--socket", "/"]).is_err());
        assert!(crate::Command::parse(["observe-nix-daemon", "--socket", "/tmp/.."]).is_err());
        assert!(
            crate::Command::parse([
                "observe-nix-daemon",
                "--socket",
                "/tmp/a.sock",
                "--socket-mode",
                "0777",
            ])
            .is_err()
        );
        assert!(
            crate::Command::parse([
                "observe-nix-daemon",
                "--socket",
                "/tmp/a.sock",
                "--sample-interval-ms",
                "10",
            ])
            .is_err()
        );
    }
}
