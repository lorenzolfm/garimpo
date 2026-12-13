use std::io::Write as _;
use std::os::unix::fs::DirBuilderExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::fs::PermissionsExt as _;

pub const HEARTBEAT_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
pub const POLL_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
pub const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
pub const RPC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(30);
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
pub const CREDENTIAL_FILE: &str = "credential";
pub const JOBS_DIR: &str = "jobs";
pub const CACHE_DIR: &str = "cache";
const TOKEN_BYTES_MAX: usize = 256;
const MIB: u64 = 1024 * 1024;

pub type Client = crate::proto::worker_service_client::WorkerServiceClient<
    tonic::service::interceptor::InterceptedService<tonic::transport::Channel, Bearer>,
>;

#[derive(Clone)]
pub struct Bearer(tonic::metadata::MetadataValue<tonic::metadata::Ascii>);

impl tonic::service::Interceptor for Bearer {
    fn call(
        &mut self,
        mut request: tonic::Request<()>,
    ) -> Result<tonic::Request<()>, tonic::Status> {
        request.metadata_mut().insert("authorization", self.0.clone());
        Ok(request)
    }
}

#[derive(Debug)]
pub enum Error {
    Detect(crate::DetectError),
    StateDir(std::path::PathBuf, std::io::Error),
    ReadToken(std::path::PathBuf, std::io::Error),
    BadToken(std::path::PathBuf),
    NoCredential(std::path::PathBuf),
    WriteCredential(std::path::PathBuf, std::io::Error),
    Endpoint(tonic::transport::Error),
    Pair(tonic::Status),
    Unauthenticated(tonic::Status),
    Hardware(std::io::Error),
    Signal(std::io::Error),
    Task(tokio::task::JoinError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Detect(error) => std::fmt::Display::fmt(error, f),
            Self::StateDir(path, error) => {
                write!(f, "failed to prepare the state dir {}: {error}", path.display())
            },
            Self::ReadToken(path, error) => write!(f, "failed to read {}: {error}", path.display()),
            Self::BadToken(path) => {
                write!(f, "{} must hold one token of 1..=256 printable ASCII bytes", path.display())
            },
            Self::NoCredential(path) => write!(
                f,
                "no credential at {} and no --token-file to pair with; create a pairing token \
                 in garimpo and pass it with --token-file",
                path.display()
            ),
            Self::WriteCredential(path, error) => {
                write!(f, "failed to save the credential to {}: {error}", path.display())
            },
            Self::Endpoint(error) => write!(f, "invalid --server: {error}"),
            Self::Pair(status) => write!(f, "pairing failed: {}", status.message()),
            Self::Unauthenticated(status) => write!(
                f,
                "garimpo refused this worker's credential ({}); if it was revoked, remove the \
                 credential file and pair again with a new token",
                status.message()
            ),
            Self::Hardware(error) => write!(f, "failed to read the host's memory or disk: {error}"),
            Self::Signal(error) => write!(f, "failed to watch for SIGTERM: {error}"),
            Self::Task(error) => write!(f, "a worker task failed: {error}"),
        }
    }
}

impl std::error::Error for Error {}

pub struct Context {
    pub client: Client,
    pub options: crate::options::RunOptions,
    pub jobs_dir: std::path::PathBuf,
    pub github_token: Option<zeroize::Zeroizing<String>>,
    pub shutdown: tokio_util::sync::CancellationToken,
    pub draining: std::sync::atomic::AtomicBool,
    pub active_jobs: std::sync::atomic::AtomicU32,
}

#[derive(Debug, Clone, Copy)]
struct Probe {
    host: crate::HostInfo,
    nix: bool,
}

impl Probe {
    fn target(self) -> crate::proto::WorkerTargetInput {
        let target = match self.host.nix_system() {
            crate::NixSystem::X86_64Linux => {
                crate::proto::worker_target_input::Target::X8664Linux(())
            },
            crate::NixSystem::Aarch64Linux => {
                crate::proto::worker_target_input::Target::Aarch64Linux(())
            },
            crate::NixSystem::I686Linux => crate::proto::worker_target_input::Target::I686Linux(()),
            crate::NixSystem::X86_64Darwin => {
                crate::proto::worker_target_input::Target::X8664Darwin(())
            },
            crate::NixSystem::Aarch64Darwin => {
                crate::proto::worker_target_input::Target::Aarch64Darwin(())
            },
        };
        crate::proto::WorkerTargetInput { target: Some(target) }
    }

    const fn capabilities(self) -> crate::proto::WorkerCapabilities {
        crate::proto::WorkerCapabilities {
            nix: self.nix,
            nix_eval_jobs: false,
            podman: false,
            docker: false,
            attic: false,
        }
    }
}

async fn memory_mib() -> Result<u32, std::io::Error> {
    let bytes = if cfg!(target_os = "macos") {
        let output = tokio::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .stdin(std::process::Stdio::null())
            .output()
            .await?;
        if !output.status.success() {
            return Err(std::io::Error::other("sysctl -n hw.memsize failed"));
        }
        String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u64>()
            .map_err(|error| std::io::Error::other(format!("hw.memsize: {error}")))?
    } else {
        let meminfo = tokio::fs::read_to_string("/proc/meminfo").await?;
        let kib = meminfo
            .lines()
            .find_map(|line| line.strip_prefix("MemTotal:"))
            .and_then(|rest| rest.trim().strip_suffix("kB"))
            .and_then(|kib| kib.trim().parse::<u64>().ok())
            .ok_or_else(|| std::io::Error::other("/proc/meminfo has no MemTotal in kB"))?;
        kib.saturating_mul(1024)
    };
    u32::try_from(bytes / MIB)
        .ok()
        .filter(|mib| *mib > 0)
        .ok_or_else(|| std::io::Error::other("memory size out of range"))
}

fn disk_free_mib(path: &std::path::Path) -> Result<u64, std::io::Error> {
    let stat = rustix::fs::statvfs(path)?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize) / MIB)
}

async fn hardware(
    probe: Probe,
    state_dir: &std::path::Path,
) -> Result<crate::proto::WorkerHardware, Error> {
    Ok(crate::proto::WorkerHardware {
        cpu_cores: probe.host.cpu_cores().get(),
        memory_mib: memory_mib().await.map_err(Error::Hardware)?,
        disk_free_mib: disk_free_mib(state_dir).map_err(Error::Hardware)?,
    })
}

async fn has_nix() -> bool {
    let probed = tokio::time::timeout(
        PROBE_TIMEOUT,
        tokio::process::Command::new("nix")
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await;
    match probed {
        Ok(Ok(status)) => status.success(),
        Ok(Err(error)) => {
            tracing::warn!(%error, "no nix on PATH; pairing without the nix capability");
            false
        },
        Err(_) => {
            tracing::warn!("nix --version hung, so this worker pairs without the nix capability");
            false
        },
    }
}

fn private_dir(path: &std::path::Path) -> Result<(), Error> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|error| Error::StateDir(path.to_owned(), error))
}

fn prepare_state_dir(state_dir: &std::path::Path) -> Result<std::path::PathBuf, Error> {
    private_dir(state_dir)?;
    let jobs_dir = state_dir.join(JOBS_DIR);
    match std::fs::remove_dir_all(&jobs_dir) {
        Ok(()) => {
            tracing::info!(path = %jobs_dir.display(), "removed the scratch dirs a past run left");
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(Error::StateDir(jobs_dir, error)),
    }
    private_dir(&jobs_dir)?;
    private_dir(&state_dir.join(CACHE_DIR))?;
    Ok(jobs_dir)
}

#[must_use]
pub fn parse_token(text: &str) -> Option<&str> {
    let token = text.trim();
    let printable = token.bytes().all(|byte| byte.is_ascii_graphic());
    (!token.is_empty() && token.len() <= TOKEN_BYTES_MAX && printable).then_some(token)
}

fn read_token(path: &std::path::Path) -> Result<zeroize::Zeroizing<String>, Error> {
    let text = zeroize::Zeroizing::new(
        std::fs::read_to_string(path).map_err(|error| Error::ReadToken(path.to_owned(), error))?,
    );
    let token = parse_token(&text).ok_or_else(|| Error::BadToken(path.to_owned()))?;
    Ok(zeroize::Zeroizing::new(token.to_owned()))
}

fn write_credential(path: &std::path::Path, token: &str) -> Result<(), Error> {
    let fail = |error| Error::WriteCredential(path.to_owned(), error);
    let partial = path.with_extension("partial");
    match std::fs::remove_file(&partial) {
        Ok(()) => {},
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(fail(error)),
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&partial)
        .map_err(fail)?;
    file.write_all(token.as_bytes()).map_err(fail)?;
    file.write_all(b"\n").map_err(fail)?;
    file.sync_all().map_err(fail)?;
    drop(file);
    std::fs::rename(&partial, path).map_err(fail)
}

fn bearer(token: &str) -> Result<Bearer, Error> {
    let mut value: tonic::metadata::MetadataValue<tonic::metadata::Ascii> =
        format!("Bearer {token}")
            .parse()
            .map_err(|_| Error::BadToken(std::path::PathBuf::from(CREDENTIAL_FILE)))?;
    value.set_sensitive(true);
    Ok(Bearer(value))
}

async fn credential(
    options: &crate::options::RunOptions,
    channel: &tonic::transport::Channel,
    probe: Probe,
) -> Result<Bearer, Error> {
    let path = options.state_dir.join(CREDENTIAL_FILE);
    match std::fs::metadata(&path) {
        Ok(metadata) => {
            if metadata.permissions().mode() & 0o077 != 0 {
                tracing::warn!(path = %path.display(), "others could read the credential");
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                    .map_err(|error| Error::WriteCredential(path.clone(), error))?;
            }
            let token = read_token(&path)?;
            tracing::info!(path = %path.display(), "using the saved worker credential");
            return bearer(&token);
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(Error::ReadToken(path, error)),
    }
    let Some(token_file) = options.token_file.as_ref() else {
        return Err(Error::NoCredential(path));
    };
    let pairing_token = read_token(token_file)?;
    let mut client = crate::proto::worker_service_client::WorkerServiceClient::new(channel.clone());
    let mut request = tonic::Request::new(crate::proto::PairRequest {
        pairing_token: pairing_token.to_string(),
        name: options.name.clone(),
        target: Some(probe.target()),
        hardware: Some(hardware(probe, &options.state_dir).await?),
        capabilities: Some(probe.capabilities()),
        labels: options.labels.clone(),
        max_concurrency: u32::from(options.max_concurrency.get()),
        accepting_work: true,
    });
    request.set_timeout(RPC_TIMEOUT);
    let paired = client.pair(request).await.map_err(Error::Pair)?.into_inner();
    let bearer_token = zeroize::Zeroizing::new(paired.bearer_token);
    let worker_id = paired.worker.map(|worker| worker.id);
    write_credential(&path, &bearer_token)?;
    tracing::info!(?worker_id, path = %path.display(), "paired, and saved the credential");
    bearer(&bearer_token)
}

async fn heartbeat_once(context: &Context, probe: Probe) -> Result<bool, tonic::Status> {
    let hardware = hardware(probe, &context.options.state_dir)
        .await
        .map_err(|error| tonic::Status::internal(error.to_string()))?;
    let mut request = tonic::Request::new(crate::proto::HeartbeatRequest {
        hardware: Some(hardware),
        capabilities: Some(probe.capabilities()),
        accepting_work: !context.draining.load(std::sync::atomic::Ordering::Relaxed),
        active_jobs: context.active_jobs.load(std::sync::atomic::Ordering::Relaxed),
    });
    request.set_timeout(RPC_TIMEOUT);
    let response = context.client.clone().heartbeat(request).await?.into_inner();
    Ok(response.drain_requested)
}

async fn heartbeats(context: std::sync::Arc<Context>, probe: Probe) -> Result<(), Error> {
    loop {
        tokio::select! {
            () = context.shutdown.cancelled() => return Ok(()),
            () = tokio::time::sleep(HEARTBEAT_EVERY) => {},
        }
        match heartbeat_once(&context, probe).await {
            Ok(drain_requested) => {
                let was =
                    context.draining.swap(drain_requested, std::sync::atomic::Ordering::Relaxed);
                if drain_requested && !was {
                    tracing::info!("garimpo asked this worker to drain; it takes no new jobs");
                } else if was && !drain_requested {
                    tracing::info!("garimpo ended this worker's drain; it takes jobs again");
                }
            },
            Err(status) if status.code() == tonic::Code::Unauthenticated => {
                context.shutdown.cancel();
                return Err(Error::Unauthenticated(status));
            },
            Err(status) => tracing::warn!(%status, "a heartbeat failed; trying again"),
        }
    }
}

async fn lease(
    context: &Context,
) -> Result<Option<crate::proto::LeasedJobAssignment>, tonic::Status> {
    let ttl = context.options.lease_ttl;
    let mut request = tonic::Request::new(crate::proto::LeaseJobRequest {
        lease_ttl: Some(prost_types::Duration {
            seconds: i64::try_from(ttl.as_secs()).unwrap_or(i64::MAX),
            nanos: 0,
        }),
    });
    request.set_timeout(RPC_TIMEOUT);
    Ok(context.client.clone().lease_job(request).await?.into_inner().assignment)
}

async fn pause(context: &Context, duration: std::time::Duration) {
    tokio::select! {
        () = context.shutdown.cancelled() => {},
        () = tokio::time::sleep(duration) => {},
    }
}

async fn slot(context: std::sync::Arc<Context>, slot: u16) {
    while !context.shutdown.is_cancelled() {
        if context.draining.load(std::sync::atomic::Ordering::Relaxed) {
            pause(&context, POLL_EVERY).await;
            continue;
        }
        match lease(&context).await {
            Ok(Some(assignment)) => {
                context.active_jobs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                crate::job::run(&context, assignment).await;
                context.active_jobs.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            },
            Ok(None) => pause(&context, POLL_EVERY).await,
            Err(status) => {
                tracing::warn!(slot, %status, "leasing a job failed; trying again");
                pause(&context, RETRY_AFTER).await;
            },
        }
    }
}

fn signals(shutdown: tokio_util::sync::CancellationToken) -> Result<(), Error> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(Error::Signal)?;
    let mut interrupt = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
        .map_err(Error::Signal)?;
    tokio::spawn(async move {
        let name = tokio::select! {
            _ = terminate.recv() => "SIGTERM",
            _ = interrupt.recv() => "SIGINT",
            () = shutdown.cancelled() => return,
        };
        tracing::info!(
            signal = name,
            "stopping: running jobs are killed and left to expire into worker_lost"
        );
        shutdown.cancel();
    });
    Ok(())
}

pub async fn serve(options: crate::options::RunOptions) -> Result<(), Error> {
    let host = crate::HostInfo::detect().map_err(Error::Detect)?;
    let jobs_dir = prepare_state_dir(&options.state_dir)?;
    let probe = Probe { host, nix: has_nix().await };
    let channel = tonic::transport::Endpoint::from_shared(options.server.clone())
        .map_err(Error::Endpoint)?
        .connect_timeout(CONNECT_TIMEOUT)
        .tcp_keepalive(Some(KEEPALIVE))
        .http2_keep_alive_interval(KEEPALIVE)
        .keep_alive_while_idle(true)
        .connect_lazy();
    let bearer = credential(&options, &channel, probe).await?;
    let github_token = options.github_token_file.as_deref().map(read_token).transpose()?;
    let shutdown = tokio_util::sync::CancellationToken::new();
    signals(shutdown.clone())?;
    let context = std::sync::Arc::new(Context {
        client: crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
            channel, bearer,
        ),
        jobs_dir,
        github_token,
        draining: std::sync::atomic::AtomicBool::new(false),
        shutdown,
        active_jobs: std::sync::atomic::AtomicU32::new(0),
        options,
    });
    loop {
        match heartbeat_once(&context, probe).await {
            Ok(drain_requested) => {
                context.draining.store(drain_requested, std::sync::atomic::Ordering::Relaxed);
                break;
            },
            Err(status) if status.code() == tonic::Code::Unauthenticated => {
                return Err(Error::Unauthenticated(status));
            },
            Err(status) => {
                tracing::warn!(%status, "the first heartbeat failed; trying again");
                tokio::select! {
                    () = context.shutdown.cancelled() => return Ok(()),
                    () = tokio::time::sleep(RETRY_AFTER) => {},
                }
            },
        }
    }
    tracing::info!(
        name = context.options.name,
        server = context.options.server,
        slots = context.options.max_concurrency.get(),
        command = context.options.command.join(" "),
        nix = probe.nix,
        "garimpo-worker is online and leasing jobs"
    );
    let mut slots = tokio::task::JoinSet::new();
    for index in 0..context.options.max_concurrency.get() {
        slots.spawn(slot(std::sync::Arc::clone(&context), index));
    }
    let beating = tokio::spawn(heartbeats(std::sync::Arc::clone(&context), probe));
    while let Some(joined) = slots.join_next().await {
        joined.map_err(Error::Task)?;
    }
    context.shutdown.cancel();
    beating.await.map_err(Error::Task)??;
    tracing::info!("garimpo-worker stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_one_printable_token() {
        assert_eq!(crate::agent::parse_token("abc-_DEF\n"), Some("abc-_DEF"));
        assert_eq!(crate::agent::parse_token("  tok  "), Some("tok"));
        assert_eq!(crate::agent::parse_token(""), None);
        assert_eq!(crate::agent::parse_token("two words"), None);
        assert_eq!(crate::agent::parse_token(&"x".repeat(257)), None);
        assert_eq!(crate::agent::parse_token("caf\u{e9}"), None);
    }

    #[test]
    fn saves_the_credential_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("garimpo-worker-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::agent::CREDENTIAL_FILE);
        crate::agent::write_credential(&path, "secret").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "secret\n");
        crate::agent::write_credential(&path, "again").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "again\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
