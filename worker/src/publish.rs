use std::io::Read as _;
use std::io::Seek as _;
use std::io::Write as _;

const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(30);
const TOTAL_TIMEOUT: std::time::Duration = std::time::Duration::from_hours(1);
const LOCK_POLL: std::time::Duration = std::time::Duration::from_secs(1);
const LOG_BYTES_MAX: u64 = 1024 * 1024;
const INSTALLABLES_MAX: usize = 256;
const LISTED_UNSIGNED_MAX: usize = 5;
const NICENESS: i32 = 10;
const DEFAULT_CACHE: &str = "main";
const NAME_BYTES_MAX: usize = 64;
const LIMITS: crate::cache_push::Limits = crate::cache_push::Limits {
    discovery: std::time::Duration::from_mins(10),
    path_info: std::time::Duration::from_mins(10),
    push: std::time::Duration::from_mins(50),
};

const _: () = assert!(LIMITS.push.as_secs() < TOTAL_TIMEOUT.as_secs());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Foreground,
    Detach,
    Detached,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishArgs {
    pub server: String,
    pub cache: String,
    pub machine: Option<String>,
    pub nix_binary: String,
    pub mode: Mode,
    pub flake_checks: Option<String>,
    pub installables: Vec<String>,
}

#[derive(Debug)]
pub enum PublishError {
    State(String),
    Io { what: &'static str, error: std::io::Error },
    Failed(String),
}

impl std::fmt::Display for PublishError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::State(reason) | Self::Failed(reason) => formatter.write_str(reason),
            Self::Io { what, error } => write!(formatter, "{what}: {error}"),
        }
    }
}

impl std::error::Error for PublishError {}

fn io_error(what: &'static str) -> impl FnOnce(std::io::Error) -> PublishError {
    move |error| PublishError::Io { what, error }
}

impl PublishArgs {
    pub fn parse(arguments: &[String]) -> Result<Self, crate::UsageError> {
        let mut server = None;
        let mut cache = None;
        let mut machine = None;
        let mut nix_binary = None;
        let mut flake_checks = None;
        let mut mode = Mode::Foreground;
        let mut installables = Vec::new();
        let mut words = arguments.iter();
        while let Some(word) = words.next() {
            let (option, slot) = match word.as_str() {
                "--detach" => {
                    mode = Mode::Detach;
                    continue;
                },
                "--detached" => {
                    mode = Mode::Detached;
                    continue;
                },
                "--server" => ("--server", &mut server),
                "--cache" => ("--cache", &mut cache),
                "--machine" => ("--machine", &mut machine),
                "--nix-binary" => ("--nix-binary", &mut nix_binary),
                "--flake-checks" => ("--flake-checks", &mut flake_checks),
                other if other.starts_with('-') || other.is_empty() => {
                    return Err(crate::UsageError::InvalidOption(format!(
                        "unknown option: {other}"
                    )));
                },
                installable => {
                    if installables.len() >= INSTALLABLES_MAX {
                        return Err(crate::UsageError::UnexpectedArgument(installable.to_owned()));
                    }
                    installables.push(installable.to_owned());
                    continue;
                },
            };
            let value = words.next().ok_or(crate::UsageError::MissingOptionValue(option))?;
            let invalid = || crate::UsageError::InvalidOptionValue { option, value: value.clone() };
            let valid = match option {
                "--server" => value.strip_prefix("http://").is_some_and(|host| !host.is_empty()),
                "--flake-checks" => crate::nix::validate_flake_ref(value).is_ok(),
                "--nix-binary" => value == "nix" || value.ends_with("/nix"),
                _ => crate::job::is_valid_server_name(value, NAME_BYTES_MAX),
            };
            if !valid || slot.replace(value.clone()).is_some() {
                return Err(invalid());
            }
        }
        Ok(Self {
            server: server.ok_or(crate::UsageError::MissingOptionValue("--server"))?,
            cache: cache.unwrap_or_else(|| DEFAULT_CACHE.to_owned()),
            machine,
            nix_binary: nix_binary.unwrap_or_else(|| "nix".to_owned()),
            mode,
            flake_checks,
            installables,
        })
    }

    fn commands(&self) -> Vec<Vec<String>> {
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        let mut commands: Vec<Vec<String>> = Vec::new();
        let checks =
            self.flake_checks.as_deref().or_else(|| self.installables.is_empty().then_some("."));
        if let Some(flake) = checks {
            commands.push(words(&[&self.nix_binary, "flake", "check", "--", flake]));
        }
        if !self.installables.is_empty() {
            let mut command: Vec<String> = words(&[&self.nix_binary, "build", "--no-link", "--"]);
            command.extend(self.installables.iter().cloned());
            commands.push(command);
        }
        commands
    }
}

fn machine_name(given: Option<&str>) -> Result<String, PublishError> {
    if let Some(name) = given {
        return Ok(name.to_owned());
    }
    let host = rustix::system::uname().nodename().to_string_lossy().to_lowercase();
    let name = host.split('.').next().unwrap_or_default();
    if crate::job::is_valid_server_name(name, NAME_BYTES_MAX) {
        return Ok(name.to_owned());
    }
    Err(PublishError::State(format!(
        "this host's name {host:?} cannot be a machine's name; give one with --machine"
    )))
}

#[expect(clippy::disallowed_methods, reason = "it runs for a person, in their own environment")]
fn host_variable(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name)
}

fn state_dir() -> Result<std::path::PathBuf, PublishError> {
    use std::os::unix::fs::DirBuilderExt as _;

    let absolute =
        |name| host_variable(name).map(std::path::PathBuf::from).filter(|dir| dir.is_absolute());
    let base = absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))
        .ok_or_else(|| {
            PublishError::State("neither XDG_STATE_HOME nor HOME is an absolute path".to_owned())
        })?;
    let dir = base.join("garimpo");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(io_error("creating the state directory"))?;
    Ok(dir)
}

fn open_log(path: &std::path::Path) -> Result<std::fs::File, PublishError> {
    let what = "opening the publish log";
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .map_err(io_error(what))?;
    let size = log.metadata().map_err(io_error(what))?.len();
    if size > LOG_BYTES_MAX {
        let mut kept = Vec::new();
        log.seek(std::io::SeekFrom::Start(size - LOG_BYTES_MAX / 2)).map_err(io_error(what))?;
        (&log).take(LOG_BYTES_MAX).read_to_end(&mut kept).map_err(io_error(what))?;
        log.set_len(0).map_err(io_error(what))?;
        log.write_all(&kept).map_err(io_error(what))?;
    }
    Ok(log)
}

fn detach(
    arguments: &[String],
    state: &std::path::Path,
) -> Result<std::path::PathBuf, PublishError> {
    let log_path = state.join("publish.log");
    let log = open_log(&log_path)?;
    let program = std::env::current_exe().map_err(io_error("finding garimpo-worker"))?;
    let again = log.try_clone().map_err(io_error("opening the publish log"))?;
    let child = std::process::Command::new(program)
        .arg("publish")
        .arg("--detached")
        .args(arguments.iter().filter(|word| *word != "--detach"))
        .stdin(std::process::Stdio::null())
        .stdout(log)
        .stderr(again)
        .spawn()
        .map_err(io_error("starting the background upload"))?;
    drop(child);
    Ok(log_path)
}

async fn lock(state: &std::path::Path) -> Result<std::fs::File, PublishError> {
    let what = "locking the state directory";
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state.join("publish.lock"))
        .map_err(io_error(what))?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => tokio::time::sleep(LOCK_POLL).await,
            Err(std::fs::TryLockError::Error(error)) => return Err(io_error(what)(error)),
        }
    }
}

fn fresh_tmp(state: &std::path::Path) -> Result<std::path::PathBuf, PublishError> {
    let tmp = state.join("publish-tmp");
    match std::fs::remove_dir_all(&tmp) {
        Ok(()) => {},
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(io_error("clearing the upload directory")(error)),
    }
    std::fs::create_dir(&tmp).map_err(io_error("creating the upload directory"))?;
    Ok(tmp)
}

#[expect(clippy::disallowed_methods, reason = "nix reads the person's own settings")]
fn nix_env() -> Vec<(String, String)> {
    std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(key, _)| !key.starts_with("GIT_"))
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Sorted {
    ours: Vec<crate::cache_push::LocalPathInfo>,
    upstream: usize,
    unsigned: Vec<String>,
}

fn sort_closure(
    closure: Vec<crate::cache_push::LocalPathInfo>,
    key: &crate::cache_push::SigningKey,
    upstream: &crate::cache_push::UpstreamKeys,
) -> Sorted {
    let mut sorted = Sorted::default();
    for info in closure {
        if upstream.signed(&info) {
            sorted.upstream += 1;
        } else if key.signature(&info).is_some() {
            sorted.ours.push(info);
        } else {
            sorted.unsigned.push(info.store_path);
        }
    }
    sorted
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub machine: String,
    pub cwd: std::path::PathBuf,
    pub state: std::path::PathBuf,
    pub env: Vec<(String, String)>,
}

pub async fn publish(
    args: &PublishArgs,
    host: &Host,
    shutdown: &tokio_util::sync::CancellationToken,
    out: &mut impl std::io::Write,
) -> Result<(), PublishError> {
    let failed = PublishError::Failed;
    let Host { machine, cwd, state, env } = host;
    let lock = lock(state).await?;
    let channel = tonic::transport::Endpoint::from_shared(args.server.clone())
        .map_err(|error| failed(format!("--server: {error}")))?
        .connect_timeout(CONNECT_TIMEOUT)
        .tcp_keepalive(Some(KEEPALIVE))
        .http2_keep_alive_interval(KEEPALIVE)
        .connect_lazy();
    let client = crate::cache_push::MachineClient::new(channel);
    let mut request = tonic::Request::new(crate::proto::GetCacheMachineRequest {
        cache: args.cache.clone(),
        machine: machine.clone(),
    });
    request.set_timeout(crate::agent::RPC_TIMEOUT);
    let registered = client
        .clone()
        .get_cache_machine(request)
        .await
        .map_err(|status| {
            failed(match status.code() {
                tonic::Code::NotFound
                | tonic::Code::PermissionDenied
                | tonic::Code::FailedPrecondition => {
                    format!("garimpo refused machine `{machine}`: {}", status.message())
                },
                _ => format!("asking garimpo at {}: {}", args.server, status.message()),
            })
        })?
        .into_inner();
    let key = crate::cache_push::SigningKey::parse(&registered.public_key)
        .ok_or_else(|| failed("garimpo sent an invalid key for this machine".to_owned()))?;
    let upstream = crate::cache_push::UpstreamKeys::parse(&registered.upstream_public_keys);
    let system = crate::HostInfo::detect()
        .map_err(|error| failed(format!("detecting this host: {error}")))?
        .nix_system();
    let tmp = fresh_tmp(state)?;
    let mut roots = 0_usize;
    let mut total = crate::cache_push::PushSummary::default();
    for command in args.commands() {
        let built = crate::cache_push::find_built(cwd, &command, env, system, LIMITS, shutdown)
            .await
            .map_err(failed)?;
        roots += built.outputs.roots.len();
        if !built.outputs.absent.is_empty() {
            writeln!(out, "{} check outputs are not built here", built.outputs.absent.len())
                .map_err(io_error("writing the result"))?;
        }
        let (signer, sources) = (key.clone(), upstream.clone());
        let sorted =
            tokio::task::spawn_blocking(move || sort_closure(built.closure, &signer, &sources))
                .await
                .map_err(|error| failed(format!("checking signatures: {error}")))?;
        report_unsigned(&sorted, key.name(), out).map_err(io_error("writing the result"))?;
        let summary = crate::cache_push::push_closure(
            crate::cache_push::Target::Machine {
                client: &client,
                cache: &args.cache,
                machine,
                key: &key,
            },
            &built.outputs.invocation,
            env,
            &tmp,
            &sorted.ours,
            LIMITS.push,
            shutdown,
        )
        .await
        .map_err(failed)?;
        total.closure_paths += summary.closure_paths;
        total.missing_paths += summary.missing_paths;
        total.uploaded += summary.uploaded;
        total.already_present += summary.already_present;
        total.bytes_uploaded = total.bytes_uploaded.saturating_add(summary.bytes_uploaded);
    }
    drop(std::fs::remove_dir_all(&tmp));
    drop(lock);
    writeln!(out, "{}", result_line(&total, roots, machine)).map_err(io_error("writing the result"))
}

fn result_line(total: &crate::cache_push::PushSummary, roots: usize, machine: &str) -> String {
    let sent = total.uploaded + total.already_present;
    assert!(sent <= total.missing_paths);
    assert!(total.missing_paths <= total.closure_paths);
    let left = total.missing_paths - sent;
    let known = total.closure_paths - total.missing_paths + total.already_present;
    let stopped = if left > 0 {
        format!("; stopped at the size limit of one upload with {left} left, so publish again")
    } else {
        String::new()
    };
    format!(
        "published {} new store paths ({} bytes) of {roots} outputs as machine `{machine}`; \
         garimpo already had {known}{stopped}",
        total.uploaded, total.bytes_uploaded
    )
}

fn report_unsigned(
    sorted: &Sorted,
    key: &str,
    out: &mut impl std::io::Write,
) -> std::io::Result<()> {
    if sorted.unsigned.is_empty() {
        return Ok(());
    }
    writeln!(
        out,
        "left out {} store paths that `{key}` did not sign: this host's Nix daemon did not build \
         them, or built them before it had the key",
        sorted.unsigned.len()
    )?;
    for path in sorted.unsigned.iter().take(LISTED_UNSIGNED_MAX) {
        writeln!(out, "  {path}")?;
    }
    Ok(())
}

async fn stop_signal() {
    let mut terminate =
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(terminate) => terminate,
            Err(error) => {
                tracing::warn!(%error, "cannot listen for SIGTERM");
                return std::future::pending().await;
            },
        };
    tokio::select! {
        _ = terminate.recv() => {},
        _ = tokio::signal::ctrl_c() => {},
    }
}

pub fn run(
    args: &PublishArgs,
    arguments: &[String],
    out: &mut impl std::io::Write,
) -> Result<(), PublishError> {
    if args.mode == Mode::Detach {
        let started = state_dir().and_then(|state| detach(arguments, &state));
        let line = match started {
            Ok(log) => format!("publishing in the background; see {}", log.display()),
            Err(error) => format!("not publishing: {error}"),
        };
        drop(writeln!(out, "garimpo-worker: {line}"));
        return Ok(());
    }
    if args.mode == Mode::Detached {
        tracing::info!(server = args.server, "publishing this machine's builds");
        if let Err(error) = rustix::process::setsid() {
            tracing::warn!(%error, "still in the session of the command that started the upload");
        }
        if let Err(error) = rustix::process::nice(NICENESS) {
            tracing::warn!(%error, "could not lower the upload's priority");
        }
    }
    let host = Host {
        machine: machine_name(args.machine.as_deref())?,
        cwd: std::env::current_dir().map_err(io_error("finding the current directory"))?,
        state: state_dir()?,
        env: nix_env(),
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(io_error("starting the async runtime"))?;
    runtime.block_on(async {
        let shutdown = tokio_util::sync::CancellationToken::new();
        let work = publish(args, &host, &shutdown, out);
        tokio::pin!(work);
        let stopped = tokio::select! {
            result = &mut work => return result,
            () = stop_signal() => "stopped by a signal",
            () = tokio::time::sleep(TOTAL_TIMEOUT) => "gave up after an hour",
        };
        shutdown.cancel();
        drop(tokio::time::timeout(CONNECT_TIMEOUT, work).await);
        Err(PublishError::Failed(stopped.to_owned()))
    })
}

#[cfg(test)]
mod tests {
    fn parse(words: &[&str]) -> Result<crate::publish::PublishArgs, crate::UsageError> {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        crate::publish::PublishArgs::parse(&words)
    }

    #[test]
    fn publishes_the_flake_checks_unless_installables_are_given() {
        let server = "http://garimpo:50051";
        let commands = |words: &[&str]| parse(words).unwrap().commands();
        let checks = ["nix", "flake", "check", "--", "."];
        assert_eq!(commands(&["--server", server]), [checks]);
        assert_eq!(
            commands(&["--server", server, "./result", ".#app"]),
            [["nix", "build", "--no-link", "--", "./result", ".#app"]]
        );
        let both = commands(&["./result", "--server", server, "--flake-checks", "."]);
        assert_eq!(both.len(), 2);

        let args = parse(&["--server", server, "--detach", "--machine", "desk"]).unwrap();
        assert_eq!(args.mode, crate::publish::Mode::Detach);
        assert_eq!(args.machine.as_deref(), Some("desk"));
        assert_eq!(args.cache, "main");
    }

    #[test]
    fn the_result_tells_paths_left_at_the_size_limit_from_paths_garimpo_had() {
        let mut total = crate::cache_push::PushSummary {
            closure_paths: 10,
            missing_paths: 6,
            uploaded: 5,
            already_present: 1,
            bytes_uploaded: 700,
            ..Default::default()
        };
        let done = "published 5 new store paths (700 bytes) of 2 outputs as machine `desk`; \
                    garimpo already had 5";
        assert_eq!(crate::publish::result_line(&total, 2, "desk"), done);
        total.missing_paths = 9;
        assert_eq!(
            crate::publish::result_line(&total, 2, "desk"),
            "published 5 new store paths (700 bytes) of 2 outputs as machine `desk`; garimpo \
             already had 2; stopped at the size limit of one upload with 3 left, so publish again"
        );
    }

    #[test]
    fn rejects_bad_publish_options() {
        let server = "http://garimpo:50051";
        for words in [
            &[][..],
            &["--server"],
            &["--server", "https://garimpo"],
            &["--server", "http://"],
            &["--server", server, "--server", server],
            &["--server", server, "--cache", "Main"],
            &["--server", server, "--machine", "a b"],
            &["--server", server, "--nix-binary", "/bin/sh"],
            &["--server", server, "--store=/tmp"],
            &["--server", server, ""],
        ] {
            assert!(parse(words).is_err(), "{words:?}");
        }
    }

    #[test]
    fn the_log_keeps_its_newest_half_when_it_grows_too_long() {
        use std::io::Write as _;

        let dir = std::env::temp_dir().join(format!("garimpo-log-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("publish.log");
        let size = usize::try_from(crate::publish::LOG_BYTES_MAX).unwrap();
        std::fs::write(&path, [vec![b'a'; size], b"newest\n".to_vec()].concat()).unwrap();
        let mut log = crate::publish::open_log(&path).unwrap();
        log.write_all(b"next\n").unwrap();
        let text = std::fs::read(&path).unwrap();
        assert!(text.ends_with(b"anewest\nnext\n"));
        assert_eq!(text.len(), size / 2 + "next\n".len());
        drop(std::fs::remove_dir_all(&dir));
    }
}
