use base64::Engine as _;

pub const LIST_LIMIT_DEFAULT: u16 = 100;
pub const LIST_LIMIT_MAX: u16 = 500;
pub const PAIRING_TOKEN_TTL_DEFAULT: std::time::Duration = std::time::Duration::from_mins(15);

#[derive(Debug)]
pub enum Error {
    Database(database::Error),
    Random(getrandom::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => std::fmt::Display::fmt(error, formatter),
            Self::Random(error) => write!(formatter, "failed to generate random token: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<database::Error> for Error {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

fn generate_token()
-> Result<(zeroize::Zeroizing<String>, database::types::ci::CiTokenDigest), Error> {
    let mut raw = zeroize::Zeroizing::new([0_u8; database::types::ci::CI_TOKEN_BYTES]);
    getrandom::fill(&mut *raw).map_err(Error::Random)?;
    let encoded =
        zeroize::Zeroizing::new(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(*raw));
    let digest = database::types::ci::CiTokenDigest::from_token_bytes(encoded.as_bytes());
    Ok((encoded, digest))
}

#[must_use]
pub struct IssuedPairingToken {
    pub id: database::types::PairingTokenId,
    pub token: zeroize::Zeroizing<String>,
    pub expires_at: time::OffsetDateTime,
}

pub async fn create_pairing_token(
    pool: &database::Pool,
    labels: &database::types::ci::Labels,
    code_rule: &database::types::ci::CodeRule,
    machine_name: Option<database::types::WorkerName>,
    ttl: database::queries::ci_workers::PairingTokenTtl,
) -> Result<IssuedPairingToken, Error> {
    let (token, digest) = generate_token()?;
    let labels = labels.clone();
    let code_rule = code_rule.clone();
    let created = pool
        .write(async move |connection| {
            database::queries::ci_workers::create_pairing_token(
                connection,
                &digest,
                &labels,
                &code_rule,
                machine_name.as_ref(),
                ttl,
            )
            .await
        })
        .await?;
    Ok(IssuedPairingToken { id: created.id, token, expires_at: created.expires_at })
}

#[must_use]
pub enum PairOutcome {
    Paired {
        worker: Box<database::queries::ci_workers::Worker>,
        bearer_token: zeroize::Zeroizing<String>,
    },
    InvalidToken,
    TokenExpired,
    TokenAlreadyConsumed,
    MachineMismatch,
    NameTaken,
    TooManyLabels,
    DeployBudgetUnsupported,
    BudgetRefused(String),
}

#[expect(
    clippy::too_many_arguments,
    reason = "worker pairing takes target, hardware, capabilities, labels, and concurrency"
)]
pub async fn pair_worker(
    pool: &database::Pool,
    pairing_token: &str,
    name: database::types::WorkerName,
    target: database::types::ci::WorkerTarget,
    hardware: database::queries::ci_workers::WorkerHardware,
    capabilities: database::types::ci::WorkerCapabilities,
    labels: database::types::ci::Labels,
    max_concurrency: database::types::ci::MaxConcurrency,
    accepting_work: bool,
) -> Result<PairOutcome, Error> {
    pair_worker_with_budget(
        pool,
        pairing_token,
        name,
        target,
        hardware,
        capabilities,
        labels,
        max_concurrency,
        accepting_work,
        None,
        false,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "worker pairing takes target, hardware, capabilities, labels, concurrency, and budget"
)]
pub async fn pair_worker_with_budget(
    pool: &database::Pool,
    pairing_token: &str,
    name: database::types::WorkerName,
    target: database::types::ci::WorkerTarget,
    hardware: database::queries::ci_workers::WorkerHardware,
    capabilities: database::types::ci::WorkerCapabilities,
    labels: database::types::ci::Labels,
    max_concurrency: database::types::ci::MaxConcurrency,
    accepting_work: bool,
    budget: Option<database::queries::ci_workers::WorkerBudget>,
    supports_budget_leasing: bool,
) -> Result<PairOutcome, Error> {
    let (bearer_token, worker_token_digest) = generate_token()?;
    let pairing_token_digest =
        database::types::ci::CiTokenDigest::from_token_bytes(pairing_token.as_bytes());
    let input = database::queries::ci_workers::PairWorkerInput {
        pairing_token_digest,
        worker_token_digest,
        name,
        target,
        hardware,
        capabilities,
        labels,
        max_concurrency,
        accepting_work,
        budget,
        supports_budget_leasing,
    };
    let paired = pool
        .write(async move |connection| {
            database::queries::ci_workers::pair_worker(connection, &input).await
        })
        .await?;
    Ok(match paired {
        database::queries::ci_workers::PairWorkerOutcome::Paired(worker) => {
            PairOutcome::Paired { worker: Box::new(worker), bearer_token }
        },
        database::queries::ci_workers::PairWorkerOutcome::InvalidToken => PairOutcome::InvalidToken,
        database::queries::ci_workers::PairWorkerOutcome::TokenExpired => PairOutcome::TokenExpired,
        database::queries::ci_workers::PairWorkerOutcome::TokenAlreadyConsumed => {
            PairOutcome::TokenAlreadyConsumed
        },
        database::queries::ci_workers::PairWorkerOutcome::MachineMismatch => {
            PairOutcome::MachineMismatch
        },
        database::queries::ci_workers::PairWorkerOutcome::NameTaken => PairOutcome::NameTaken,
        database::queries::ci_workers::PairWorkerOutcome::TooManyLabels => {
            PairOutcome::TooManyLabels
        },
        database::queries::ci_workers::PairWorkerOutcome::DeployBudgetUnsupported => {
            PairOutcome::DeployBudgetUnsupported
        },
        database::queries::ci_workers::PairWorkerOutcome::BudgetRefused(refusal) => {
            PairOutcome::BudgetRefused(refusal)
        },
    })
}

#[must_use]
pub enum AuthenticateWorkerOutcome {
    Authenticated(database::queries::ci_workers::Worker),
    Unauthenticated,
}

pub async fn authenticate_worker(
    pool: &database::Pool,
    bearer_token: &str,
) -> Result<AuthenticateWorkerOutcome, database::Error> {
    if bearer_token.is_empty() {
        return Ok(AuthenticateWorkerOutcome::Unauthenticated);
    }
    let digest = database::types::ci::CiTokenDigest::from_token_bytes(bearer_token.as_bytes());
    let found = pool
        .read(async move |connection| {
            database::queries::ci_workers::authenticate_worker(connection, &digest).await
        })
        .await?;
    Ok(match found {
        Some(worker) => AuthenticateWorkerOutcome::Authenticated(worker),
        None => AuthenticateWorkerOutcome::Unauthenticated,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "heartbeat carries worker state, roots, gate, and live headroom"
)]
pub async fn heartbeat(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    hardware: database::queries::ci_workers::WorkerHardware,
    capabilities: database::types::ci::WorkerCapabilities,
    accepting_work: bool,
    blocked_ci_slots: Option<database::queries::ci_workers::BlockedCiSlots>,
    rooted_runs: Vec<database::types::RunId>,
    gate: Option<database::queries::ci_workers::WorkerGateReport>,
    headroom: Option<database::queries::ci_workers::WorkerHeadroom>,
) -> Result<
    (database::queries::ci_workers::HeartbeatOutcome, Vec<database::types::RunId>),
    database::Error,
> {
    heartbeat_with_budget(
        pool,
        worker_id,
        hardware,
        capabilities,
        accepting_work,
        blocked_ci_slots,
        rooted_runs,
        gate,
        headroom,
        database::queries::ci_workers::WorkerBudgetReport::Unsupported,
        database::queries::ci_workers::NixDaemonMemoryReport::Unlimited,
        None,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "heartbeat carries worker state, roots, gate, headroom, budget capability, and build"
)]
pub async fn heartbeat_with_budget(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    hardware: database::queries::ci_workers::WorkerHardware,
    capabilities: database::types::ci::WorkerCapabilities,
    accepting_work: bool,
    blocked_ci_slots: Option<database::queries::ci_workers::BlockedCiSlots>,
    rooted_runs: Vec<database::types::RunId>,
    gate: Option<database::queries::ci_workers::WorkerGateReport>,
    headroom: Option<database::queries::ci_workers::WorkerHeadroom>,
    budget_report: database::queries::ci_workers::WorkerBudgetReport,
    nix_daemon_memory: database::queries::ci_workers::NixDaemonMemoryReport,
    build: Option<database::types::WorkerBuild>,
) -> Result<
    (database::queries::ci_workers::HeartbeatOutcome, Vec<database::types::RunId>),
    database::Error,
> {
    pool.write(async move |connection| {
        let outcome = database::queries::ci_workers::heartbeat_with_gate_and_budget(
            connection,
            worker_id,
            hardware,
            capabilities,
            accepting_work,
            blocked_ci_slots.as_ref(),
            gate.as_ref(),
            headroom.as_ref(),
            budget_report,
            nix_daemon_memory,
            build.as_ref(),
        )
        .await?;
        if rooted_runs.is_empty()
            || !matches!(outcome, database::queries::ci_workers::HeartbeatOutcome::Recorded(_))
        {
            return Ok((outcome, Vec::new()));
        }
        let pending =
            database::queries::ci_runs::pending_nix_runs(connection, worker_id, &rooted_runs)
                .await?
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>();
        let release = rooted_runs.iter().copied().filter(|id| !pending.contains(id)).collect();
        Ok((outcome, release))
    })
    .await
}

pub async fn list_workers(
    pool: &database::Pool,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::ci_workers::Worker>, database::Error> {
    pool.read(async move |connection| {
        database::queries::ci_workers::list_workers(connection, limit).await
    })
    .await
}

pub async fn list_workers_with_time(
    pool: &database::Pool,
    limit: std::num::NonZeroU16,
) -> Result<(Vec<database::queries::ci_workers::Worker>, time::OffsetDateTime), database::Error> {
    pool.read(async move |connection| {
        let now = connection.now().get();
        let workers = database::queries::ci_workers::list_workers(connection, limit).await?;
        Ok((workers, now))
    })
    .await
}

pub async fn update_worker(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    patch: &database::queries::ci_workers::WorkerUpdate,
) -> Result<database::queries::ci_workers::UpdateWorkerOutcome, database::Error> {
    let patch = patch.clone();
    pool.write(async move |connection| {
        database::queries::ci_workers::update_worker(connection, worker_id, &patch).await
    })
    .await
}

pub async fn update_worker_with_time(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    patch: &database::queries::ci_workers::WorkerUpdate,
) -> Result<
    (database::queries::ci_workers::UpdateWorkerOutcome, time::OffsetDateTime),
    database::Error,
> {
    let patch = patch.clone();
    pool.write(async move |connection| {
        let now = connection.now().get();
        let outcome =
            database::queries::ci_workers::update_worker(connection, worker_id, &patch).await?;
        Ok((outcome, now))
    })
    .await
}

pub async fn update_worker_by_name(
    pool: &database::Pool,
    name: &database::types::WorkerName,
    patch: &database::queries::ci_workers::WorkerUpdate,
) -> Result<database::queries::ci_workers::UpdateWorkerOutcome, database::Error> {
    let name = name.clone();
    let patch = patch.clone();
    pool.write(async move |connection| {
        database::queries::ci_workers::update_worker_by_name(connection, &name, &patch).await
    })
    .await
}

pub async fn revoke_worker(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
) -> Result<database::queries::ci_workers::RevokeWorkerOutcome, database::Error> {
    let (outcome, events) = pool
        .write(async move |connection| {
            let outcome =
                database::queries::ci_workers::revoke_worker_detailed(connection, worker_id)
                    .await?;
            finish_revoke(connection, outcome).await
        })
        .await?;
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}

pub async fn revoke_worker_with_time(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
) -> Result<
    (database::queries::ci_workers::RevokeWorkerOutcome, time::OffsetDateTime),
    database::Error,
> {
    let (outcome, now, events) = pool
        .write(async move |connection| {
            let now = connection.now().get();
            let outcome =
                database::queries::ci_workers::revoke_worker_detailed(connection, worker_id)
                    .await?;
            let (outcome, events) = finish_revoke(connection, outcome).await?;
            Ok((outcome, now, events))
        })
        .await?;
    crate::metrics::record_terminal_events(&events);
    Ok((outcome, now))
}

pub async fn revoke_worker_by_name(
    pool: &database::Pool,
    name: &database::types::WorkerName,
) -> Result<database::queries::ci_workers::RevokeWorkerOutcome, database::Error> {
    let name = name.clone();
    let (outcome, events) = pool
        .write(async move |connection| {
            let outcome =
                database::queries::ci_workers::revoke_worker_by_name_detailed(connection, &name)
                    .await?;
            finish_revoke(connection, outcome).await
        })
        .await?;
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}

async fn finish_revoke(
    connection: &mut database::WriteConnection<'_>,
    outcome: database::queries::ci_workers::RevokeWorkerDetailedOutcome,
) -> Result<
    (database::queries::ci_workers::RevokeWorkerOutcome, Vec<crate::metrics::TerminalJobEvent>),
    database::Error,
> {
    match outcome {
        database::queries::ci_workers::RevokeWorkerDetailedOutcome::Revoked {
            worker,
            requeued_jobs,
            retried_attempts,
            terminated_jobs,
            terminated_runs,
        } => {
            let reports: Vec<(database::types::JobId, crate::github::CheckRunStage)> =
                terminated_jobs
                    .iter()
                    .filter(|job| {
                        crate::github::is_github_triggered(job.trigger_event)
                            || job.github_check_run_id.is_some()
                    })
                    .map(|job| (job.job_id, crate::github::CheckRunStage::Completed))
                    .collect();
            crate::github::enqueue_check_run_reports(connection, &reports).await?;
            let run_reports: Vec<(database::types::RunId, crate::github::CheckRunStage)> =
                terminated_runs
                    .iter()
                    .filter(|terminated_run| {
                        crate::github::is_github_triggered(terminated_run.trigger_event)
                            || terminated_run.github_check_run_id.is_some()
                    })
                    .map(|terminated_run| {
                        (terminated_run.run_id, crate::github::CheckRunStage::Completed)
                    })
                    .collect();
            crate::github::enqueue_run_check_run_reports(connection, &run_reports).await?;
            let terminated_run_ids: Vec<database::types::RunId> =
                terminated_runs.iter().map(|terminated_run| terminated_run.run_id).collect();
            crate::notifications::enqueue_runs_notifications(connection, &terminated_run_ids)
                .await?;
            let mut events =
                crate::metrics::resolve_terminated_events(connection, &terminated_jobs).await?;
            events.extend(
                crate::metrics::resolve_retried_events(connection, &retried_attempts).await?,
            );
            let changed = requeued_jobs
                .into_iter()
                .chain(terminated_jobs.iter().map(|ended| (ended.run_id, ended.job_name.clone())));
            crate::ci_runs::report_deploy_waits(connection, changed).await?;
            Ok((database::queries::ci_workers::RevokeWorkerOutcome::Revoked(*worker), events))
        },
        database::queries::ci_workers::RevokeWorkerDetailedOutcome::AlreadyRevoked => {
            Ok((database::queries::ci_workers::RevokeWorkerOutcome::AlreadyRevoked, Vec::new()))
        },
        database::queries::ci_workers::RevokeWorkerDetailedOutcome::NotFound => {
            Ok((database::queries::ci_workers::RevokeWorkerOutcome::NotFound, Vec::new()))
        },
    }
}
