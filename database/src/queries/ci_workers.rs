use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const PAIRING_TOKEN_TTL_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const PAIRING_TOKEN_TTL_MAX: std::time::Duration = std::time::Duration::from_hours(24);
pub const WORKER_OFFLINE_AFTER_DEFAULT: std::time::Duration = std::time::Duration::from_secs(35);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairingTokenTtl(std::time::Duration);

impl PairingTokenTtl {
    pub fn try_new(duration: std::time::Duration) -> Result<Self, crate::types::ci::InvalidValue> {
        if duration < PAIRING_TOKEN_TTL_MIN || duration > PAIRING_TOKEN_TTL_MAX {
            return Err(crate::types::ci::InvalidValue::new(
                "pairing token TTL must be in 1s..=24h",
            ));
        }
        if duration.subsec_nanos() % 1_000 != 0 {
            return Err(crate::types::ci::InvalidValue::new(
                "pairing token TTL must have microsecond precision",
            ));
        }
        Ok(Self(duration))
    }

    #[must_use]
    pub const fn get(self) -> std::time::Duration {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerHardware {
    pub cpu_cores: crate::types::PositiveInteger,
    pub memory_mib: crate::types::PositiveInteger,
    pub disk_free_mib: crate::types::NonNegativeBigint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerLifecycle {
    Online { paused: bool, accepting_work: bool },
    Offline { paused: bool },
    Draining { paused: bool },
    Revoked { paused: bool, revoked_at: time::OffsetDateTime },
}

impl WorkerLifecycle {
    #[must_use]
    pub const fn status(self) -> crate::types::ci::WorkerStatus {
        match self {
            Self::Online { .. } => crate::types::ci::WorkerStatus::Online,
            Self::Offline { .. } => crate::types::ci::WorkerStatus::Offline,
            Self::Draining { .. } => crate::types::ci::WorkerStatus::Draining,
            Self::Revoked { .. } => crate::types::ci::WorkerStatus::Revoked,
        }
    }

    #[must_use]
    pub const fn paused(self) -> bool {
        match self {
            Self::Online { paused, .. }
            | Self::Offline { paused }
            | Self::Draining { paused }
            | Self::Revoked { paused, .. } => paused,
        }
    }

    #[must_use]
    pub const fn accepting_work(self) -> bool {
        match self {
            Self::Online { accepting_work, .. } => accepting_work,
            Self::Offline { .. } | Self::Draining { .. } | Self::Revoked { .. } => false,
        }
    }

    #[must_use]
    pub const fn is_schedulable(self) -> bool {
        matches!(self, Self::Online { paused: false, accepting_work: true })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    pub id: crate::types::WorkerId,
    pub name: crate::types::ci::WorkerName,
    pub lifecycle: WorkerLifecycle,
    pub target: crate::types::ci::WorkerTarget,
    pub hardware: WorkerHardware,
    pub capabilities: crate::types::ci::WorkerCapabilities,
    pub labels: crate::types::ci::Labels,
    pub max_concurrency: crate::types::ci::MaxConcurrency,
    pub created_at: time::OffsetDateTime,
    pub last_heartbeat_at: time::OffsetDateTime,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Diesel projection of workers table capability and control columns"
)]
#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerRow {
    id: crate::types::WorkerId,
    name: crate::types::ci::WorkerName,
    status: crate::types::ci::WorkerStatus,
    os: crate::types::ci::WorkerOs,
    arch: crate::types::ci::WorkerArch,
    cpu_cores: crate::types::PositiveInteger,
    memory_mib: crate::types::PositiveInteger,
    disk_free_mib: crate::types::NonNegativeBigint,
    cap_nix: bool,
    cap_nix_eval_jobs: bool,
    cap_podman: bool,
    cap_docker: bool,
    cap_attic: bool,
    cap_fuzz: Option<bool>,
    labels: crate::types::ci::Labels,
    max_concurrency: crate::types::ci::MaxConcurrency,
    paused: bool,
    accepting_work: bool,
    created_at: time::OffsetDateTime,
    last_heartbeat_at: time::OffsetDateTime,
    revoked_at: Option<time::OffsetDateTime>,
}

impl Worker {
    fn from_row(row: WorkerRow) -> Result<Self, crate::Error> {
        let WorkerRow {
            id,
            name,
            status,
            os,
            arch,
            cpu_cores,
            memory_mib,
            disk_free_mib,
            cap_nix,
            cap_nix_eval_jobs,
            cap_podman,
            cap_docker,
            cap_attic,
            cap_fuzz,
            labels,
            max_concurrency,
            paused,
            accepting_work,
            created_at,
            last_heartbeat_at,
            revoked_at,
        } = row;
        let corrupt = |message: String| {
            crate::Error::Query(diesel::result::Error::DeserializationError(message.into()))
        };
        let target = crate::types::ci::WorkerTarget::from_parts(os, arch)
            .map_err(|error| corrupt(format!("worker {}: {error}", *id)))?;
        let nix = crate::types::ci::NixCapability::from_flags(cap_nix, cap_nix_eval_jobs)
            .map_err(|error| corrupt(format!("worker {}: {error}", *id)))?;
        let capabilities =
            crate::types::ci::WorkerCapabilities::new(nix, cap_podman, cap_docker, cap_attic)
                .with_fuzz(cap_fuzz.unwrap_or(false));
        let lifecycle = match (status, accepting_work, revoked_at) {
            (crate::types::ci::WorkerStatus::Online, accepting_work, None) => {
                WorkerLifecycle::Online { paused, accepting_work }
            },
            (crate::types::ci::WorkerStatus::Offline, false, None) => {
                WorkerLifecycle::Offline { paused }
            },
            (crate::types::ci::WorkerStatus::Draining, false, None) => {
                WorkerLifecycle::Draining { paused }
            },
            (crate::types::ci::WorkerStatus::Revoked, false, Some(revoked_at)) => {
                WorkerLifecycle::Revoked { paused, revoked_at }
            },
            _ => {
                return Err(corrupt(format!(
                    "worker {} has inconsistent status={status:?} accepting={accepting_work} \
                     revoked_at={revoked_at:?}",
                    *id,
                )));
            },
        };
        Ok(Self {
            id,
            name,
            lifecycle,
            target,
            hardware: WorkerHardware { cpu_cores, memory_mib, disk_free_mib },
            capabilities,
            labels,
            max_concurrency,
            created_at,
            last_heartbeat_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedPairingToken {
    pub id: crate::types::PairingTokenId,
    pub expires_at: time::OffsetDateTime,
}

pub async fn create_pairing_token(
    connection: &mut crate::WriteConnection<'_>,
    token_digest: &crate::types::ci::CiTokenDigest,
    labels: &crate::types::ci::Labels,
    machine_name: Option<&crate::types::ci::WorkerName>,
    ttl: PairingTokenTtl,
) -> Result<CreatedPairingToken, crate::Error> {
    let now = connection.now();
    let expires_at = now.get() + ttl.get();
    let id: crate::types::PairingTokenId =
        diesel::insert_into(crate::schema::pairing_tokens::table)
            .values((
                crate::schema::pairing_tokens::token_sha256.eq(token_digest),
                crate::schema::pairing_tokens::labels.eq(labels),
                crate::schema::pairing_tokens::created_at.eq(now),
                crate::schema::pairing_tokens::expires_at.eq(expires_at),
                crate::schema::pairing_tokens::consumed_at.eq(None::<time::OffsetDateTime>),
                crate::schema::pairing_tokens::machine_name.eq(machine_name),
            ))
            .returning(crate::schema::pairing_tokens::id)
            .get_one(connection)
            .await?;
    Ok(CreatedPairingToken { id, expires_at })
}

#[derive(Debug, Clone)]
pub struct PairWorkerInput {
    pub pairing_token_digest: crate::types::ci::CiTokenDigest,
    pub worker_token_digest: crate::types::ci::CiTokenDigest,
    pub name: crate::types::ci::WorkerName,
    pub target: crate::types::ci::WorkerTarget,
    pub hardware: WorkerHardware,
    pub capabilities: crate::types::ci::WorkerCapabilities,
    pub labels: crate::types::ci::Labels,
    pub max_concurrency: crate::types::ci::MaxConcurrency,
    pub accepting_work: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum PairWorkerOutcome {
    Paired(Worker),
    InvalidToken,
    TokenExpired,
    TokenAlreadyConsumed,
    MachineMismatch,
    NameTaken,
    TooManyLabels,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::pairing_tokens, check_for_backend(diesel::pg::Pg))]
struct PairingTokenRow {
    id: crate::types::PairingTokenId,
    labels: crate::types::ci::Labels,
    expires_at: time::OffsetDateTime,
    consumed_at: Option<time::OffsetDateTime>,
    machine_name: Option<crate::types::ci::WorkerName>,
}

fn map_worker_name_conflict(error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if info.constraint_name() == Some("workers_name_unique_active") => {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure,
                info,
            ))
        },
        other => other,
    }
}

pub async fn pair_worker(
    connection: &mut crate::WriteConnection<'_>,
    input: &PairWorkerInput,
) -> Result<PairWorkerOutcome, crate::Error> {
    let now = connection.now();
    let token: Option<PairingTokenRow> = crate::schema::pairing_tokens::table
        .filter(crate::schema::pairing_tokens::token_sha256.eq(&input.pairing_token_digest))
        .select(PairingTokenRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(token) = token else {
        return Ok(PairWorkerOutcome::InvalidToken);
    };
    if token.consumed_at.is_some() {
        return Ok(PairWorkerOutcome::TokenAlreadyConsumed);
    }
    if token.expires_at <= now.get() {
        return Ok(PairWorkerOutcome::TokenExpired);
    }
    if token.machine_name.as_ref().is_some_and(|expected| expected != &input.name) {
        return Ok(PairWorkerOutcome::MachineMismatch);
    }
    let Ok(merged_labels) = token.labels.merge_unique(&input.labels) else {
        return Ok(PairWorkerOutcome::TooManyLabels);
    };

    let active_named: Option<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(&input.name))
        .filter(crate::schema::workers::status.ne(crate::types::ci::WorkerStatus::Revoked))
        .select(crate::schema::workers::id)
        .load_at_most_one(connection)
        .await?;
    if active_named.is_some() {
        return Ok(PairWorkerOutcome::NameTaken);
    }

    let consumed = diesel::update(
        crate::schema::pairing_tokens::table
            .filter(crate::schema::pairing_tokens::id.eq(token.id))
            .filter(crate::schema::pairing_tokens::consumed_at.is_null())
            .filter(crate::schema::pairing_tokens::expires_at.gt(now)),
    )
    .set(crate::schema::pairing_tokens::consumed_at.eq(Some(now.get())))
    .execute_at_most_one(connection)
    .await?;
    if !consumed {
        return Ok(PairWorkerOutcome::TokenAlreadyConsumed);
    }

    let row: WorkerRow = diesel::insert_into(crate::schema::workers::table)
        .values((
            crate::schema::workers::name.eq(&input.name),
            crate::schema::workers::paired_from_token_id.eq(token.id),
            crate::schema::workers::token_sha256.eq(Some(&input.worker_token_digest)),
            crate::schema::workers::status.eq(crate::types::ci::WorkerStatus::Online),
            crate::schema::workers::os.eq(input.target.os()),
            crate::schema::workers::arch.eq(input.target.arch()),
            crate::schema::workers::cpu_cores.eq(input.hardware.cpu_cores),
            crate::schema::workers::memory_mib.eq(input.hardware.memory_mib),
            crate::schema::workers::disk_free_mib.eq(input.hardware.disk_free_mib),
            crate::schema::workers::cap_nix.eq(input.capabilities.nix()),
            crate::schema::workers::cap_nix_eval_jobs.eq(input.capabilities.nix_eval_jobs()),
            crate::schema::workers::cap_podman.eq(input.capabilities.podman()),
            crate::schema::workers::cap_docker.eq(input.capabilities.docker()),
            crate::schema::workers::cap_attic.eq(input.capabilities.attic()),
            crate::schema::workers::cap_fuzz.eq(Some(input.capabilities.fuzz())),
            crate::schema::workers::labels.eq(&merged_labels),
            crate::schema::workers::max_concurrency.eq(input.max_concurrency),
            crate::schema::workers::paused.eq(false),
            crate::schema::workers::accepting_work.eq(input.accepting_work),
            crate::schema::workers::created_at.eq(now),
            crate::schema::workers::last_heartbeat_at.eq(now),
            crate::schema::workers::revoked_at.eq(None::<time::OffsetDateTime>),
        ))
        .returning(WorkerRow::as_select())
        .get_one(connection)
        .await
        .map_err(map_worker_name_conflict)?;
    Ok(PairWorkerOutcome::Paired(Worker::from_row(row)?))
}

pub async fn authenticate_worker(
    connection: &mut crate::ReadConnection<'_>,
    token_digest: &crate::types::ci::CiTokenDigest,
) -> Result<Option<Worker>, crate::Error> {
    let row: Option<WorkerRow> = crate::schema::workers::table
        .filter(crate::schema::workers::token_sha256.eq(Some(token_digest)))
        .filter(crate::schema::workers::status.ne(crate::types::ci::WorkerStatus::Revoked))
        .select(WorkerRow::as_select())
        .load_at_most_one(connection)
        .await?;
    row.map(Worker::from_row).transpose()
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum HeartbeatOutcome {
    Recorded(Worker),
    NotFound,
    Revoked,
}

pub async fn heartbeat(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    hardware: WorkerHardware,
    capabilities: crate::types::ci::WorkerCapabilities,
    accepting_work: bool,
) -> Result<HeartbeatOutcome, crate::Error> {
    let now = connection.now();
    let current: Option<crate::types::ci::WorkerStatus> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(crate::schema::workers::status)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(status) = current else {
        return Ok(HeartbeatOutcome::NotFound);
    };
    let (next_status, next_accepting) = match status {
        crate::types::ci::WorkerStatus::Online | crate::types::ci::WorkerStatus::Offline => {
            (crate::types::ci::WorkerStatus::Online, accepting_work)
        },
        crate::types::ci::WorkerStatus::Draining => {
            (crate::types::ci::WorkerStatus::Draining, false)
        },
        crate::types::ci::WorkerStatus::Revoked => return Ok(HeartbeatOutcome::Revoked),
    };
    let row: WorkerRow = diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq(worker_id))
            .filter(crate::schema::workers::status.ne(crate::types::ci::WorkerStatus::Revoked)),
    )
    .set((
        crate::schema::workers::status.eq(next_status),
        crate::schema::workers::cpu_cores.eq(hardware.cpu_cores),
        crate::schema::workers::memory_mib.eq(hardware.memory_mib),
        crate::schema::workers::disk_free_mib.eq(hardware.disk_free_mib),
        crate::schema::workers::cap_nix.eq(capabilities.nix()),
        crate::schema::workers::cap_nix_eval_jobs.eq(capabilities.nix_eval_jobs()),
        crate::schema::workers::cap_podman.eq(capabilities.podman()),
        crate::schema::workers::cap_docker.eq(capabilities.docker()),
        crate::schema::workers::cap_attic.eq(capabilities.attic()),
        crate::schema::workers::cap_fuzz.eq(Some(capabilities.fuzz())),
        crate::schema::workers::accepting_work.eq(next_accepting),
        crate::schema::workers::last_heartbeat_at.eq(now),
    ))
    .returning(WorkerRow::as_select())
    .get_one(connection)
    .await?;
    Ok(HeartbeatOutcome::Recorded(Worker::from_row(row)?))
}

pub async fn list_workers(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<Worker>, crate::Error> {
    let rows: Vec<WorkerRow> = crate::schema::workers::table
        .select(WorkerRow::as_select())
        .order(crate::schema::workers::id.asc())
        .load_up_to(connection, limit)
        .await?;
    rows.into_iter().map(Worker::from_row).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerUpdate {
    pub paused: Option<bool>,
    pub max_concurrency: Option<crate::types::ci::MaxConcurrency>,
    pub labels: Option<crate::types::ci::Labels>,
    pub drain: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpdateWorkerOutcome {
    Updated(Worker),
    NotFound,
    Revoked,
}

pub async fn update_worker(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    patch: &WorkerUpdate,
) -> Result<UpdateWorkerOutcome, crate::Error> {
    let current: Option<WorkerRow> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(WorkerRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(current) = current else {
        return Ok(UpdateWorkerOutcome::NotFound);
    };
    let current = Worker::from_row(current)?;
    if matches!(current.lifecycle, WorkerLifecycle::Revoked { .. }) {
        return Ok(UpdateWorkerOutcome::Revoked);
    }
    let next_paused = patch.paused.unwrap_or_else(|| current.lifecycle.paused());
    let next_max_concurrency = patch.max_concurrency.unwrap_or(current.max_concurrency);
    let next_labels = patch.labels.as_ref().unwrap_or(&current.labels);
    let now = connection.now();
    let (next_status, next_accepting) = match (current.lifecycle, patch.drain) {
        (_, Some(true)) => (crate::types::ci::WorkerStatus::Draining, false),
        (WorkerLifecycle::Draining { .. }, Some(false)) => {
            let stale_cutoff = now.get() - WORKER_OFFLINE_AFTER_DEFAULT;
            let status = if current.last_heartbeat_at < stale_cutoff {
                crate::types::ci::WorkerStatus::Offline
            } else {
                crate::types::ci::WorkerStatus::Online
            };
            (status, false)
        },
        (lifecycle, _) => (lifecycle.status(), lifecycle.accepting_work()),
    };
    let row: WorkerRow = diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq(worker_id))
            .filter(crate::schema::workers::status.ne(crate::types::ci::WorkerStatus::Revoked)),
    )
    .set((
        crate::schema::workers::status.eq(next_status),
        crate::schema::workers::paused.eq(next_paused),
        crate::schema::workers::accepting_work.eq(next_accepting),
        crate::schema::workers::max_concurrency.eq(next_max_concurrency),
        crate::schema::workers::labels.eq(next_labels),
    ))
    .returning(WorkerRow::as_select())
    .get_one(connection)
    .await?;
    Ok(UpdateWorkerOutcome::Updated(Worker::from_row(row)?))
}

pub async fn update_worker_by_name(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::ci::WorkerName,
    patch: &WorkerUpdate,
) -> Result<UpdateWorkerOutcome, crate::Error> {
    let active_id: Option<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .filter(crate::schema::workers::status.ne(crate::types::ci::WorkerStatus::Revoked))
        .select(crate::schema::workers::id)
        .load_at_most_one(connection)
        .await?;
    if let Some(worker_id) = active_id {
        return update_worker(connection, worker_id, patch).await;
    }
    let revoked_any: Vec<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .select(crate::schema::workers::id)
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    if revoked_any.is_empty() {
        Ok(UpdateWorkerOutcome::NotFound)
    } else {
        Ok(UpdateWorkerOutcome::Revoked)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RevokeWorkerOutcome {
    Revoked(Worker),
    AlreadyRevoked,
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RevokeWorkerDetailedOutcome {
    Revoked {
        worker: Worker,
        terminated_jobs: Vec<crate::queries::ci_runs::TerminatedJobRef>,
        terminated_runs: Vec<crate::queries::ci_runs::TerminatedRunRef>,
    },
    AlreadyRevoked,
    NotFound,
}

#[cfg(feature = "testing")]
pub async fn revoke_worker(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<RevokeWorkerOutcome, crate::Error> {
    Ok(match revoke_worker_detailed(connection, worker_id).await? {
        RevokeWorkerDetailedOutcome::Revoked { worker, .. } => RevokeWorkerOutcome::Revoked(worker),
        RevokeWorkerDetailedOutcome::AlreadyRevoked => RevokeWorkerOutcome::AlreadyRevoked,
        RevokeWorkerDetailedOutcome::NotFound => RevokeWorkerOutcome::NotFound,
    })
}

pub async fn revoke_worker_detailed(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<RevokeWorkerDetailedOutcome, crate::Error> {
    let now = connection.now();
    let current: Option<crate::types::ci::WorkerStatus> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(crate::schema::workers::status)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    match current {
        None => return Ok(RevokeWorkerDetailedOutcome::NotFound),
        Some(crate::types::ci::WorkerStatus::Revoked) => {
            return Ok(RevokeWorkerDetailedOutcome::AlreadyRevoked);
        },
        Some(
            crate::types::ci::WorkerStatus::Online
            | crate::types::ci::WorkerStatus::Offline
            | crate::types::ci::WorkerStatus::Draining,
        ) => {},
    }
    let row: WorkerRow = diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq(worker_id))
            .filter(crate::schema::workers::status.ne(crate::types::ci::WorkerStatus::Revoked)),
    )
    .set((
        crate::schema::workers::status.eq(crate::types::ci::WorkerStatus::Revoked),
        crate::schema::workers::token_sha256.eq(None::<crate::types::ci::CiTokenDigest>),
        crate::schema::workers::accepting_work.eq(false),
        crate::schema::workers::revoked_at.eq(Some(now.get())),
    ))
    .returning(WorkerRow::as_select())
    .get_one(connection)
    .await?;
    let (terminated_jobs, terminated_runs) =
        crate::queries::ci_runs::release_worker_leases(connection, worker_id).await?;
    Ok(RevokeWorkerDetailedOutcome::Revoked {
        worker: Worker::from_row(row)?,
        terminated_jobs,
        terminated_runs,
    })
}

pub async fn revoke_worker_by_name_detailed(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::ci::WorkerName,
) -> Result<RevokeWorkerDetailedOutcome, crate::Error> {
    let active_id: Option<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .filter(crate::schema::workers::status.ne(crate::types::ci::WorkerStatus::Revoked))
        .select(crate::schema::workers::id)
        .load_at_most_one(connection)
        .await?;
    if let Some(worker_id) = active_id {
        return revoke_worker_detailed(connection, worker_id).await;
    }
    let revoked_any: Vec<crate::types::WorkerId> = crate::schema::workers::table
        .filter(crate::schema::workers::name.eq(name))
        .select(crate::schema::workers::id)
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    if revoked_any.is_empty() {
        Ok(RevokeWorkerDetailedOutcome::NotFound)
    } else {
        Ok(RevokeWorkerDetailedOutcome::AlreadyRevoked)
    }
}

pub async fn mark_stale_workers_offline(
    connection: &mut crate::WriteConnection<'_>,
    offline_after: std::time::Duration,
    batch: std::num::NonZeroU16,
) -> Result<usize, crate::Error> {
    let cutoff = connection.now().get() - offline_after;
    let ids: Vec<crate::types::WorkerId> = crate::schema::workers::table
        .select(crate::schema::workers::id)
        .filter(crate::schema::workers::status.eq(crate::types::ci::WorkerStatus::Online))
        .filter(crate::schema::workers::last_heartbeat_at.lt(cutoff))
        .order(crate::schema::workers::last_heartbeat_at.asc())
        .for_update()
        .skip_locked()
        .load_page(connection, batch)
        .await?
        .into_rows();
    if ids.is_empty() {
        return Ok(0);
    }
    diesel::update(
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq_any(&ids))
            .filter(crate::schema::workers::status.eq(crate::types::ci::WorkerStatus::Online)),
    )
    .set((
        crate::schema::workers::status.eq(crate::types::ci::WorkerStatus::Offline),
        crate::schema::workers::accepting_work.eq(false),
    ))
    .execute_exact(connection, ids.len())
    .await?;
    Ok(ids.len())
}
