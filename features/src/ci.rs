use base64::Engine as _;
use std::collections::HashMap;

pub const PAIRING_TOKEN_TTL: std::time::Duration = std::time::Duration::from_mins(15);

pub const HEARTBEAT_STALE_AFTER: std::time::Duration = std::time::Duration::from_mins(1);

pub const SECRET_BYTES: usize = 32;

pub const LOG_TAIL_BYTES_MAX: usize = 32 * 1024;

pub const SUPPORTED_NIX_SYSTEMS: [&str; 5] =
    ["x86_64-linux", "aarch64-linux", "i686-linux", "x86_64-darwin", "aarch64-darwin"];

#[derive(Debug)]
pub enum Error {
    Database(database::Error),
    Seal(seal::SealError),
    NoRandomness(getrandom::Error),
    Unauthenticated,
    MustChangePassword,
    PermissionDenied(&'static str),
    InvalidArgument { field: &'static str, message: &'static str },
    NotFound { entity: &'static str },
    AlreadyExists { entity: &'static str },
    InvalidPairingToken,
}

impl From<database::Error> for Error {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

impl From<seal::SealError> for Error {
    fn from(error: seal::SealError) -> Self {
        Self::Seal(error)
    }
}

impl From<getrandom::Error> for Error {
    fn from(error: getrandom::Error) -> Self {
        Self::NoRandomness(error)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => error.fmt(formatter),
            Self::Seal(error) => write!(formatter, "failed to seal secret: {error}"),
            Self::NoRandomness(error) => write!(formatter, "OS RNG failed: {error}"),
            Self::Unauthenticated => formatter.write_str("authentication required"),
            Self::MustChangePassword => {
                formatter.write_str("password must be changed before performing this action")
            },
            Self::PermissionDenied(reason) => formatter.write_str(reason),
            Self::InvalidArgument { field, message } => write!(formatter, "{field}: {message}"),
            Self::NotFound { entity } => write!(formatter, "{entity} not found"),
            Self::AlreadyExists { entity } => write!(formatter, "{entity} already exists"),
            Self::InvalidPairingToken => {
                formatter.write_str("pairing token is invalid, expired, or already used")
            },
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone)]
pub struct MachineSummary {
    pub id: database::types::CiMachineId,
    pub public_id: database::types::Uuidv7,
    pub name: String,
    pub os: String,
    pub arch: String,
    pub nix_system: String,
    pub cpu_cores: u32,
    pub online: bool,
    pub last_heartbeat_at: time::OffsetDateTime,
    pub created_at: time::OffsetDateTime,
}

impl MachineSummary {
    fn from_row(row: database::queries::ci_machines::Machine, now: time::OffsetDateTime) -> Self {
        let online = now - row.last_heartbeat_at <= HEARTBEAT_STALE_AFTER;
        let cpu_cores = u32::try_from(*row.cpu_cores).unwrap_or(1);
        Self {
            id: row.id,
            public_id: row.public_id,
            name: row.name,
            os: row.os,
            arch: row.arch,
            nix_system: row.nix_system,
            cpu_cores,
            online,
            last_heartbeat_at: row.last_heartbeat_at,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunSummary {
    pub public_id: database::types::Uuidv7,
    pub project_public_id: database::types::Uuidv7,
    pub project_name: String,
    pub machine_public_id: Option<database::types::Uuidv7>,
    pub machine_name: Option<String>,
    pub git_ref: String,
    pub job_type: database::queries::ci_fleet_runs::JobType,
    pub target_nix_system: String,
    pub status: database::queries::ci_fleet_runs::RunStatus,
    pub exit_code: Option<i32>,
    pub log_tail: String,
    pub created_at: time::OffsetDateTime,
    pub started_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone)]
pub struct Overview {
    pub server_time: time::OffsetDateTime,
    pub machines: Vec<MachineSummary>,
    pub projects: Vec<database::queries::ci_fleet_projects::Project>,
    pub runs: Vec<RunSummary>,
}

pub struct CreatedPairingToken {
    pub token: zeroize::Zeroizing<String>,
    pub expires_at: time::OffsetDateTime,
}

pub struct RegisteredMachine {
    pub machine: MachineSummary,
    pub worker_credential: zeroize::Zeroizing<String>,
}

pub struct ClaimedRun {
    pub run: RunSummary,
    pub repo_url: String,
}

fn generate_secret_text() -> Result<zeroize::Zeroizing<String>, getrandom::Error> {
    let mut bytes = zeroize::Zeroizing::new([0_u8; SECRET_BYTES]);
    getrandom::fill(&mut *bytes)?;
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(*bytes);
    Ok(zeroize::Zeroizing::new(encoded))
}

fn validate_text(field: &'static str, raw: &str, max_chars: usize) -> Result<String, Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Error::InvalidArgument { field, message: "must not be empty" });
    }
    if trimmed.chars().count() > max_chars {
        return Err(Error::InvalidArgument { field, message: "is too long" });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(Error::InvalidArgument { field, message: "contains control characters" });
    }
    Ok(trimmed.to_owned())
}

fn validate_nix_system(field: &'static str, raw: &str) -> Result<String, Error> {
    let trimmed = raw.trim();
    if !SUPPORTED_NIX_SYSTEMS.contains(&trimmed) {
        return Err(Error::InvalidArgument {
            field,
            message: "must be one of x86_64-linux, aarch64-linux, i686-linux, x86_64-darwin, aarch64-darwin",
        });
    }
    Ok(trimmed.to_owned())
}

fn validate_cpu_cores(cpu_cores: u32) -> Result<database::types::PositiveInteger, Error> {
    let signed = i32::try_from(cpu_cores)
        .map_err(|_| Error::InvalidArgument { field: "cpu_cores", message: "is out of range" })?;
    database::types::PositiveInteger::try_from(signed)
        .map_err(|_| Error::InvalidArgument { field: "cpu_cores", message: "must be at least 1" })
}

fn validate_repo_url(raw: &str) -> Result<String, Error> {
    let url = validate_text("repo_url", raw, 512)?;
    let allowed = url.starts_with("https://")
        || url.starts_with("http://")
        || url.starts_with("ssh://")
        || url.starts_with("git@")
        || url.starts_with("file://");
    if !allowed {
        return Err(Error::InvalidArgument {
            field: "repo_url",
            message: "must start with https://, http://, ssh://, git@, or file://",
        });
    }
    Ok(url)
}

fn validate_git_ref(raw: &str) -> Result<String, Error> {
    let git_ref = validate_text("git_ref", raw, 256)?;
    if git_ref.chars().any(char::is_whitespace) {
        return Err(Error::InvalidArgument {
            field: "git_ref",
            message: "must not contain whitespace",
        });
    }
    Ok(git_ref)
}

fn truncate_log_tail(raw: &str) -> String {
    let sanitized = raw.replace('\0', "\u{FFFD}");
    if sanitized.len() <= LOG_TAIL_BYTES_MAX {
        return sanitized;
    }
    let mut start = sanitized.len() - LOG_TAIL_BYTES_MAX;
    while !sanitized.is_char_boundary(start) {
        start += 1;
    }
    sanitized[start..].to_owned()
}

async fn require_operator_session(
    connection: &mut database::WriteConnection<'_>,
    digest: &database::queries::admin_sessions::TokenDigest,
) -> Result<database::queries::admin_users::ActiveAdmin, Error> {
    match crate::admin_sessions::fresh_session(connection, digest).await? {
        std::ops::ControlFlow::Continue(admin) => Ok(admin),
        std::ops::ControlFlow::Break(crate::admin_sessions::FreshRefused::NoSession) => {
            Err(Error::Unauthenticated)
        },
        std::ops::ControlFlow::Break(crate::admin_sessions::FreshRefused::MustChangePassword) => {
            Err(Error::MustChangePassword)
        },
    }
}

fn enrich_runs(
    runs: Vec<database::queries::ci_fleet_runs::RunRow>,
    projects: &[database::queries::ci_fleet_projects::Project],
    machines: &[database::queries::ci_machines::Machine],
) -> Vec<RunSummary> {
    let project_map: HashMap<i64, (database::types::Uuidv7, &str)> =
        projects.iter().map(|p| (*p.id, (p.public_id, p.name.as_str()))).collect();
    let machine_map: HashMap<i64, (database::types::Uuidv7, &str)> =
        machines.iter().map(|m| (*m.id, (m.public_id, m.name.as_str()))).collect();

    runs.into_iter()
        .filter_map(|run| {
            let &(project_public_id, project_name) = project_map.get(&*run.project_id)?;
            let (machine_public_id, machine_name) = run
                .machine_id
                .and_then(|mid| machine_map.get(&*mid).copied())
                .map_or((None, None), |(pid, name)| (Some(pid), Some(name.to_owned())));
            Some(RunSummary {
                public_id: run.public_id,
                project_public_id,
                project_name: project_name.to_owned(),
                machine_public_id,
                machine_name,
                git_ref: run.git_ref,
                job_type: run.job_type,
                target_nix_system: run.target_nix_system,
                status: run.status,
                exit_code: run.exit_code,
                log_tail: run.log_tail,
                created_at: run.created_at,
                started_at: run.started_at,
                finished_at: run.finished_at,
            })
        })
        .collect()
}

pub async fn get_overview(database: &database::Pool) -> Result<Overview, Error> {
    let overview = database
        .read(async move |connection| {
            let now = connection.now().get();
            let machines_raw = database::queries::ci_machines::list(
                connection,
                database::queries::ci_machines::LIST_LIMIT_MAX,
            )
            .await?;
            let projects = database::queries::ci_fleet_projects::list(
                connection,
                database::queries::ci_fleet_projects::LIST_LIMIT_MAX,
            )
            .await?;
            let runs_raw = database::queries::ci_fleet_runs::list_recent(
                connection,
                database::queries::ci_fleet_runs::LIST_LIMIT_MAX,
            )
            .await?;
            let runs = enrich_runs(runs_raw, &projects, &machines_raw);
            let machines =
                machines_raw.into_iter().map(|row| MachineSummary::from_row(row, now)).collect();
            Ok(Overview { server_time: now, machines, projects, runs })
        })
        .await?;
    Ok(overview)
}

pub async fn list_machines(database: &database::Pool) -> Result<Vec<MachineSummary>, Error> {
    let machines = database
        .read(async move |connection| {
            let now = connection.now().get();
            let rows = database::queries::ci_machines::list(
                connection,
                database::queries::ci_machines::LIST_LIMIT_MAX,
            )
            .await?;
            Ok(rows.into_iter().map(|row| MachineSummary::from_row(row, now)).collect())
        })
        .await?;
    Ok(machines)
}

pub async fn list_projects(
    database: &database::Pool,
) -> Result<Vec<database::queries::ci_fleet_projects::Project>, Error> {
    let projects = database
        .read(async move |connection| {
            database::queries::ci_fleet_projects::list(
                connection,
                database::queries::ci_fleet_projects::LIST_LIMIT_MAX,
            )
            .await
        })
        .await?;
    Ok(projects)
}

pub async fn list_runs(
    database: &database::Pool,
    project_public_id: Option<database::types::Uuidv7>,
    status: Option<database::queries::ci_fleet_runs::RunStatus>,
) -> Result<Vec<RunSummary>, Error> {
    let runs = database
        .read(async move |connection| {
            let machines = database::queries::ci_machines::list(
                connection,
                database::queries::ci_machines::LIST_LIMIT_MAX,
            )
            .await?;
            let projects = database::queries::ci_fleet_projects::list(
                connection,
                database::queries::ci_fleet_projects::LIST_LIMIT_MAX,
            )
            .await?;
            let runs_raw = database::queries::ci_fleet_runs::list_recent(
                connection,
                database::queries::ci_fleet_runs::LIST_LIMIT_MAX,
            )
            .await?;
            let mut runs = enrich_runs(runs_raw, &projects, &machines);
            if let Some(pid) = project_public_id {
                runs.retain(|r| r.project_public_id == pid);
            }
            if let Some(st) = status {
                runs.retain(|r| r.status == st);
            }
            Ok(runs)
        })
        .await?;
    Ok(runs)
}

pub async fn create_pairing_token(
    database: &database::Pool,
    cipher: &(impl seal::Seal + Sync),
    indexes: &blind_index::Indexes,
    admin_token: &crate::admin_sessions::Token,
    label: &str,
) -> Result<CreatedPairingToken, Error> {
    let trimmed_label = label.trim();
    if trimmed_label.chars().count() > 128 || trimmed_label.chars().any(char::is_control) {
        return Err(Error::InvalidArgument {
            field: "label",
            message: "must be at most 128 printable characters",
        });
    }
    let label_owned = trimmed_label.to_owned();
    let token_text = generate_secret_text()?;
    let tag = blind_index::PairingTokenBlindIndex::generate(indexes, token_text.as_bytes());
    let blind_idx = database::types::BlindIndex::from(&tag);
    let sealed: seal::Ciphertext<seal::Sensitive> = cipher.seal(token_text.as_str())?;
    let sealed_bytea = database::types::SealedBytea::from(&sealed);

    let digest = admin_token.digest();
    let result = database
        .write(async move |connection| {
            let _admin = match require_operator_session(connection, &digest).await {
                Ok(admin) => admin,
                Err(err) => return Ok(Err(err)),
            };
            let expires_at = connection.now().get() + PAIRING_TOKEN_TTL;
            let row = database::queries::ci_pairing_tokens::create(
                connection,
                blind_idx.clone(),
                sealed_bytea.clone(),
                &label_owned,
                expires_at,
            )
            .await?;
            Ok(Ok(row.expires_at))
        })
        .await?;

    let expires_at = result?;
    Ok(CreatedPairingToken { token: token_text, expires_at })
}

pub async fn register_machine(
    database: &database::Pool,
    cipher: &(impl seal::Seal + Sync),
    indexes: &blind_index::Indexes,
    pairing_token: &str,
    name: &str,
    os: &str,
    arch: &str,
    nix_system: &str,
    cpu_cores: u32,
) -> Result<RegisteredMachine, Error> {
    let pairing_token = validate_text("pairing_token", pairing_token, 256)?;
    let name = validate_text("name", name, 128)?;
    let os = validate_text("os", os, 64)?;
    let arch = validate_text("arch", arch, 64)?;
    let nix_system = validate_nix_system("nix_system", nix_system)?;
    let cpu_cores = validate_cpu_cores(cpu_cores)?;

    let pairing_tag =
        blind_index::PairingTokenBlindIndex::generate(indexes, pairing_token.as_bytes());
    let pairing_blind_idx = database::types::BlindIndex::from(&pairing_tag);

    let worker_credential = generate_secret_text()?;
    let cred_tag =
        blind_index::WorkerCredentialBlindIndex::generate(indexes, worker_credential.as_bytes());
    let cred_blind_idx = database::types::BlindIndex::from(&cred_tag);
    let cred_sealed: seal::Ciphertext<seal::Sensitive> = cipher.seal(worker_credential.as_str())?;
    let cred_sealed_bytea = database::types::SealedBytea::from(&cred_sealed);

    let result = database
        .write(async move |connection| {
            let now = connection.now().get();
            let Some(token_row) = database::queries::ci_pairing_tokens::find_by_blind_index(
                connection,
                &pairing_blind_idx,
            )
            .await?
            else {
                return Ok(Err(Error::InvalidPairingToken));
            };
            if token_row.used_at.is_some() || token_row.expires_at <= now {
                return Ok(Err(Error::InvalidPairingToken));
            }
            if database::queries::ci_machines::find_by_name(connection, &name).await?.is_some() {
                return Ok(Err(Error::AlreadyExists { entity: "machine" }));
            }
            let machine = database::queries::ci_machines::create(
                connection,
                database::queries::ci_machines::NewMachine {
                    name: &name,
                    os: &os,
                    arch: &arch,
                    nix_system: &nix_system,
                    cpu_cores,
                    credential_blind_index: cred_blind_idx.clone(),
                    credential_sealed: cred_sealed_bytea.clone(),
                },
            )
            .await?;
            database::queries::ci_pairing_tokens::mark_used(connection, token_row.id, machine.id)
                .await?;
            Ok(Ok(MachineSummary::from_row(machine, now)))
        })
        .await?;

    let machine = result?;
    Ok(RegisteredMachine { machine, worker_credential })
}

pub async fn heartbeat(
    database: &database::Pool,
    indexes: &blind_index::Indexes,
    worker_credential: &str,
    os: &str,
    arch: &str,
    nix_system: &str,
    cpu_cores: u32,
) -> Result<MachineSummary, Error> {
    if worker_credential.trim().is_empty() {
        return Err(Error::Unauthenticated);
    }
    let os = validate_text("os", os, 64)?;
    let arch = validate_text("arch", arch, 64)?;
    let nix_system = validate_nix_system("nix_system", nix_system)?;
    let cpu_cores = validate_cpu_cores(cpu_cores)?;

    let cred_tag =
        blind_index::WorkerCredentialBlindIndex::generate(indexes, worker_credential.as_bytes());
    let cred_blind_idx = database::types::BlindIndex::from(&cred_tag);

    database
        .write(async move |connection| {
            let now = connection.now().get();
            let Some(machine) =
                database::queries::ci_machines::find_by_credential(connection, &cred_blind_idx)
                    .await?
            else {
                return Ok(Err(Error::Unauthenticated));
            };
            let updated = database::queries::ci_machines::record_heartbeat(
                connection,
                machine.id,
                &os,
                &arch,
                &nix_system,
                cpu_cores,
            )
            .await?;
            Ok(Ok(MachineSummary::from_row(updated, now)))
        })
        .await?
}

pub async fn register_project(
    database: &database::Pool,
    admin_token: &crate::admin_sessions::Token,
    name: &str,
    repo_url: &str,
    default_branch: &str,
    target_nix_system: &str,
) -> Result<database::queries::ci_fleet_projects::Project, Error> {
    let name = validate_text("name", name, 128)?;
    let repo_url = validate_repo_url(repo_url)?;
    let default_branch = validate_git_ref(default_branch)?;
    let target_nix_system = validate_nix_system("target_nix_system", target_nix_system)?;

    let digest = admin_token.digest();
    database
        .write(async move |connection| {
            let _admin = match require_operator_session(connection, &digest).await {
                Ok(admin) => admin,
                Err(err) => return Ok(Err(err)),
            };
            if database::queries::ci_fleet_projects::find_by_name(connection, &name)
                .await?
                .is_some()
            {
                return Ok(Err(Error::AlreadyExists { entity: "project" }));
            }
            let project = database::queries::ci_fleet_projects::create(
                connection,
                database::queries::ci_fleet_projects::NewProject {
                    name: &name,
                    repo_url: &repo_url,
                    default_branch: &default_branch,
                    target_nix_system: &target_nix_system,
                },
            )
            .await?;
            Ok(Ok(project))
        })
        .await?
}

pub async fn dispatch_run(
    database: &database::Pool,
    admin_token: &crate::admin_sessions::Token,
    project_public_id: database::types::Uuidv7,
    git_ref: &str,
    job_type: database::queries::ci_fleet_runs::JobType,
) -> Result<RunSummary, Error> {
    let git_ref = validate_git_ref(git_ref)?;

    let digest = admin_token.digest();
    database
        .write(async move |connection| {
            let _admin = match require_operator_session(connection, &digest).await {
                Ok(admin) => admin,
                Err(err) => return Ok(Err(err)),
            };
            let Some(project) = database::queries::ci_fleet_projects::find_by_public_id(
                connection,
                project_public_id,
            )
            .await?
            else {
                return Ok(Err(Error::NotFound { entity: "project" }));
            };
            let run = database::queries::ci_fleet_runs::create(
                connection,
                project.id,
                &git_ref,
                job_type,
                &project.target_nix_system,
            )
            .await?;
            Ok(Ok(RunSummary {
                public_id: run.public_id,
                project_public_id: project.public_id,
                project_name: project.name,
                machine_public_id: None,
                machine_name: None,
                git_ref: run.git_ref,
                job_type: run.job_type,
                target_nix_system: run.target_nix_system,
                status: run.status,
                exit_code: run.exit_code,
                log_tail: run.log_tail,
                created_at: run.created_at,
                started_at: run.started_at,
                finished_at: run.finished_at,
            }))
        })
        .await?
}

pub async fn claim_run(
    database: &database::Pool,
    indexes: &blind_index::Indexes,
    worker_credential: &str,
) -> Result<Option<ClaimedRun>, Error> {
    if worker_credential.trim().is_empty() {
        return Err(Error::Unauthenticated);
    }
    let cred_tag =
        blind_index::WorkerCredentialBlindIndex::generate(indexes, worker_credential.as_bytes());
    let cred_blind_idx = database::types::BlindIndex::from(&cred_tag);

    database
        .write(async move |connection| {
            let Some(machine) =
                database::queries::ci_machines::find_by_credential(connection, &cred_blind_idx)
                    .await?
            else {
                return Ok(Err(Error::Unauthenticated));
            };
            let Some(run) = database::queries::ci_fleet_runs::claim_next_for_system(
                connection,
                machine.id,
                &machine.nix_system,
            )
            .await?
            else {
                return Ok(Ok(None));
            };
            let Some(project) =
                database::queries::ci_fleet_projects::find_by_id(connection, run.project_id)
                    .await?
            else {
                return Ok(Err(Error::NotFound { entity: "project" }));
            };
            Ok(Ok(Some(ClaimedRun {
                run: RunSummary {
                    public_id: run.public_id,
                    project_public_id: project.public_id,
                    project_name: project.name,
                    machine_public_id: Some(machine.public_id),
                    machine_name: Some(machine.name),
                    git_ref: run.git_ref,
                    job_type: run.job_type,
                    target_nix_system: run.target_nix_system,
                    status: run.status,
                    exit_code: run.exit_code,
                    log_tail: run.log_tail,
                    created_at: run.created_at,
                    started_at: run.started_at,
                    finished_at: run.finished_at,
                },
                repo_url: project.repo_url,
            })))
        })
        .await?
}

pub async fn report_run_outcome(
    database: &database::Pool,
    indexes: &blind_index::Indexes,
    worker_credential: &str,
    run_public_id: database::types::Uuidv7,
    status: database::queries::ci_fleet_runs::RunStatus,
    exit_code: Option<i32>,
    log_tail: &str,
) -> Result<RunSummary, Error> {
    if worker_credential.trim().is_empty() {
        return Err(Error::Unauthenticated);
    }
    if status == database::queries::ci_fleet_runs::RunStatus::Queued {
        return Err(Error::InvalidArgument {
            field: "status",
            message: "must be running, succeeded, or failed",
        });
    }
    let log_tail = truncate_log_tail(log_tail);
    let cred_tag =
        blind_index::WorkerCredentialBlindIndex::generate(indexes, worker_credential.as_bytes());
    let cred_blind_idx = database::types::BlindIndex::from(&cred_tag);

    database
        .write(async move |connection| {
            let Some(machine) =
                database::queries::ci_machines::find_by_credential(connection, &cred_blind_idx)
                    .await?
            else {
                return Ok(Err(Error::Unauthenticated));
            };
            let Some(existing) =
                database::queries::ci_fleet_runs::find_by_public_id(connection, run_public_id)
                    .await?
            else {
                return Ok(Err(Error::NotFound { entity: "run" }));
            };
            if existing.machine_id != Some(machine.id) {
                return Ok(Err(Error::PermissionDenied("run is not assigned to this worker")));
            }
            let updated = database::queries::ci_fleet_runs::update_outcome(
                connection,
                existing.id,
                machine.id,
                status,
                exit_code,
                &log_tail,
            )
            .await?;
            let Some(project) =
                database::queries::ci_fleet_projects::find_by_id(connection, updated.project_id)
                    .await?
            else {
                return Ok(Err(Error::NotFound { entity: "project" }));
            };
            Ok(Ok(RunSummary {
                public_id: updated.public_id,
                project_public_id: project.public_id,
                project_name: project.name,
                machine_public_id: Some(machine.public_id),
                machine_name: Some(machine.name),
                git_ref: updated.git_ref,
                job_type: updated.job_type,
                target_nix_system: updated.target_nix_system,
                status: updated.status,
                exit_code: updated.exit_code,
                log_tail: updated.log_tail,
                created_at: updated.created_at,
                started_at: updated.started_at,
                finished_at: updated.finished_at,
            }))
        })
        .await?
}
