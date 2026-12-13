use std::fmt::Write as _;

#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    clippy::pedantic,
    dead_code,
    reason = "generated protobuf and tonic client code"
)]
pub mod proto {
    tonic::include_proto!("garimpo.v1");
}

const LOG_TAIL_MAX_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct Credentials {
    pub server: String,
    pub machine_id: String,
    pub machine_name: String,
    pub credential: String,
}

#[derive(Debug)]
pub enum WorkerError {
    Detect(crate::DetectError),
    Io(std::io::Error),
    Json(serde_json::Error),
    Transport(tonic::transport::Error),
    Grpc(tonic::Status),
    InvalidMetadata(String),
    MissingMachineInResponse,
}

impl std::fmt::Display for WorkerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Detect(error) => error.fmt(f),
            Self::Io(error) => error.fmt(f),
            Self::Json(error) => error.fmt(f),
            Self::Transport(error) => write!(f, "gRPC transport error: {error}"),
            Self::Grpc(status) => write!(f, "gRPC error ({}): {}", status.code(), status.message()),
            Self::InvalidMetadata(message) => write!(f, "invalid auth header: {message}"),
            Self::MissingMachineInResponse => f.write_str("server returned no machine details"),
        }
    }
}

impl std::error::Error for WorkerError {}

impl From<crate::DetectError> for WorkerError {
    fn from(error: crate::DetectError) -> Self {
        Self::Detect(error)
    }
}

impl From<std::io::Error> for WorkerError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for WorkerError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<tonic::transport::Error> for WorkerError {
    fn from(error: tonic::transport::Error) -> Self {
        Self::Transport(error)
    }
}

impl From<tonic::Status> for WorkerError {
    fn from(error: tonic::Status) -> Self {
        Self::Grpc(error)
    }
}

#[must_use]
pub fn normalize_endpoint(target: &str) -> String {
    let trimmed = target.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    }
}

#[must_use]
pub fn default_config_path() -> std::path::PathBuf {
    #[expect(
        clippy::disallowed_methods,
        reason = "standalone worker CLI resolves XDG_CONFIG_HOME / HOME for local credentials file"
    )]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
        })
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("garimpo-worker").join("credentials.json")
}

#[must_use]
pub fn detect_hostname() -> String {
    if let Ok(contents) = std::fs::read_to_string("/etc/hostname") {
        let trimmed = contents.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    if let Ok(output) = std::process::Command::new("hostname").output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    "garimpo-worker".to_owned()
}

pub fn save_credentials(
    path: &std::path::Path,
    credentials: &Credentials,
) -> Result<(), WorkerError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(credentials)?;
    std::fs::write(path, json)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let permissions = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

pub fn load_credentials(path: &std::path::Path) -> Result<Credentials, WorkerError> {
    let raw = std::fs::read_to_string(path)?;
    let creds = serde_json::from_str(&raw)?;
    Ok(creds)
}

fn with_bearer<T>(
    message: T,
    credential: &str,
) -> Result<tonic::Request<T>, WorkerError> {
    let mut request = tonic::Request::new(message);
    let header_value = format!("Bearer {credential}")
        .parse::<tonic::metadata::MetadataValue<tonic::metadata::Ascii>>()
        .map_err(|error| WorkerError::InvalidMetadata(error.to_string()))?;
    request.metadata_mut().insert("authorization", header_value);
    Ok(request)
}

pub async fn pair_machine(
    options: &crate::PairOptions,
    out: &mut impl std::io::Write,
) -> Result<Credentials, WorkerError> {
    let host = crate::HostInfo::detect()?;
    let endpoint = normalize_endpoint(&options.server);
    let name = options.name.clone().unwrap_or_else(detect_hostname);
    let config_path = options.config.clone().unwrap_or_else(default_config_path);

    let mut client =
        proto::garimpo_service_client::GarimpoServiceClient::connect(endpoint.clone()).await?;
    let response = client
        .register_machine(proto::RegisterMachineRequest {
            pairing_token: options.token.clone(),
            name: name.clone(),
            os: host.os().to_owned(),
            arch: host.arch().to_owned(),
            nix_system: host.nix_system().as_str().to_owned(),
            cpu_cores: host.cpu_cores().get(),
        })
        .await?
        .into_inner();

    let machine = response.machine.ok_or(WorkerError::MissingMachineInResponse)?;
    let credentials = Credentials {
        server: endpoint,
        machine_id: machine.id.clone(),
        machine_name: machine.name.clone(),
        credential: response.worker_credential,
    };
    save_credentials(&config_path, &credentials)?;

    writeln!(
        out,
        "paired machine '{}' (id={}, system={}, cores={})",
        machine.name, machine.id, machine.nix_system, machine.cpu_cores
    )?;
    writeln!(out, "credentials written to {}", config_path.display())?;
    out.flush()?;
    Ok(credentials)
}

fn truncate_tail(text: &str) -> String {
    if text.len() <= LOG_TAIL_MAX_BYTES {
        return text.to_owned();
    }
    let mut start = text.len() - LOG_TAIL_MAX_BYTES;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_owned()
}

fn job_command(job_type: &str) -> (&'static str, &'static [&'static str]) {
    match job_type {
        "cargo_test" => ("cargo", &["test"]),
        "fuzz" => ("cargo", &["fuzz", "list"]),
        "mutants" => ("cargo", &["mutants"]),
        _ => ("nix", &["build", "--no-link"]),
    }
}

async fn execute_run(claimed: &proto::ClaimedRun) -> (bool, i32, String) {
    let Some(run) = &claimed.run else {
        return (false, 1, "claimed run payload missing run details".to_owned());
    };
    let workdir = std::env::temp_dir().join(format!("garimpo-run-{}", run.id));
    let _ = std::fs::remove_dir_all(&workdir);
    if let Err(error) = std::fs::create_dir_all(&workdir) {
        return (false, 1, format!("failed to create workdir: {error}"));
    }

    let mut log = String::new();
    let clone_out = tokio::process::Command::new("git")
        .arg("clone")
        .arg("--depth")
        .arg("1")
        .arg("--branch")
        .arg(&run.git_ref)
        .arg(&claimed.repo_url)
        .arg(&workdir)
        .output()
        .await;

    let clone_ok = match clone_out {
        Ok(output) => {
            log.push_str(&String::from_utf8_lossy(&output.stdout));
            log.push_str(&String::from_utf8_lossy(&output.stderr));
            output.status.success()
        },
        Err(error) => {
            let _ = writeln!(log, "failed to spawn git clone: {error}");
            false
        },
    };

    if !clone_ok {
        let _ = std::fs::remove_dir_all(&workdir);
        return (false, 1, truncate_tail(&log));
    }

    let (program, args) = job_command(&run.job_type);
    let exec_out = tokio::process::Command::new(program)
        .args(args)
        .current_dir(&workdir)
        .output()
        .await;

    let (succeeded, exit_code) = match exec_out {
        Ok(output) => {
            log.push_str(&String::from_utf8_lossy(&output.stdout));
            log.push_str(&String::from_utf8_lossy(&output.stderr));
            let code = output.status.code().unwrap_or(1);
            (output.status.success(), code)
        },
        Err(error) => {
            let _ = writeln!(log, "failed to spawn {program}: {error}");
            (false, 127)
        },
    };

    let _ = std::fs::remove_dir_all(&workdir);
    (succeeded, exit_code, truncate_tail(&log))
}

async fn send_heartbeat(
    client: &mut proto::garimpo_service_client::GarimpoServiceClient<tonic::transport::Channel>,
    host: crate::HostInfo,
    credential: &str,
) -> Result<(), WorkerError> {
    let req = with_bearer(
        proto::HeartbeatRequest {
            os: host.os().to_owned(),
            arch: host.arch().to_owned(),
            nix_system: host.nix_system().as_str().to_owned(),
            cpu_cores: host.cpu_cores().get(),
        },
        credential,
    )?;
    client.heartbeat(req).await?;
    Ok(())
}

pub async fn run_daemon(
    options: &crate::DaemonOptions,
    out: &mut impl std::io::Write,
) -> Result<(), WorkerError> {
    let config_path = options.config.clone().unwrap_or_else(default_config_path);
    let creds = load_credentials(&config_path)?;
    let host = crate::HostInfo::detect()?;

    let mut client =
        proto::garimpo_service_client::GarimpoServiceClient::connect(creds.server.clone()).await?;

    send_heartbeat(&mut client, host, &creds.credential).await?;
    writeln!(
        out,
        "worker '{}' online ({}, {} cores)",
        creds.machine_name,
        host.nix_system(),
        host.cpu_cores()
    )?;
    out.flush()?;

    let mut poll_tick =
        tokio::time::interval(std::time::Duration::from_secs(options.poll_interval_secs));
    let mut heartbeat_tick =
        tokio::time::interval(std::time::Duration::from_secs(options.heartbeat_interval_secs));
    poll_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    heartbeat_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        let claim_req = with_bearer(proto::ClaimRunRequest {}, &creds.credential)?;
        let claimed = client.claim_run(claim_req).await?.into_inner().claimed;

        if let Some(claimed_run) = claimed
            && let Some(run) = &claimed_run.run
        {
            writeln!(
                out,
                "claimed run {} ({} · {} · {})",
                run.id, run.project_name, run.git_ref, run.job_type
            )?;
            out.flush()?;

            let (succeeded, exit_code, log_tail) = execute_run(&claimed_run).await;
            let status = if succeeded { "succeeded" } else { "failed" };
            let report_req = with_bearer(
                proto::ReportRunOutcomeRequest {
                    run_id: run.id.clone(),
                    status: status.to_owned(),
                    exit_code: Some(exit_code),
                    log_tail,
                },
                &creds.credential,
            )?;
            client.report_run_outcome(report_req).await?;
            writeln!(out, "reported run {} as {} (exit_code={exit_code})", run.id, status)?;
            out.flush()?;
        }

        if options.once {
            break;
        }

        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                writeln!(out, "shutting down worker")?;
                out.flush()?;
                break;
            },
            _ = heartbeat_tick.tick() => {
                send_heartbeat(&mut client, host, &creds.credential).await?;
            },
            _ = poll_tick.tick() => {},
        }
    }

    Ok(())
}
