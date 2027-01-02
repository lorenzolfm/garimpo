use tracing::Instrument as _;

const STREAM_LOGS_CHUNKS_MAX: u16 = 4096;
pub(crate) const STREAM_LOGS_SHUTDOWN_FLUSH_MAX: std::time::Duration =
    std::time::Duration::from_secs(5);
const WATCH_BUFFER: usize = 32;
const JOB_LOG_PAGES_MAX: u32 = 65_537;
const UPLOAD_ARTIFACT_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(4);
const UPLOAD_ARTIFACT_CHUNKS_MAX: usize = 4_096;
const DISPATCH_INPUTS_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(30);
const DISPATCH_INPUTS_CACHE_ENTRIES_MAX: usize = 256;

const _: () = assert!(!STREAM_LOGS_SHUTDOWN_FLUSH_MAX.is_zero());
const _: () = assert!(!UPLOAD_ARTIFACT_TIMEOUT.is_zero());
const _: () = assert!(!DISPATCH_INPUTS_CACHE_TTL.is_zero());
const _: () = assert!(DISPATCH_INPUTS_CACHE_ENTRIES_MAX > 0);
const _: () =
    assert!(database::types::ci::RUN_INPUTS_COUNT_MAX == project_config::DISPATCH_INPUTS_MAX);
const _: () = assert!(
    database::types::ci::RUN_INPUTS_JSON_BYTES_MAX
        == project_config::DISPATCH_INPUTS_PAYLOAD_BYTES_MAX
);
const _: () = assert!(
    database::types::ci::RUN_INPUT_NAME_LEN_MAX == project_config::DISPATCH_INPUT_NAME_MAX_LEN
);
const _: () = assert!(
    UPLOAD_ARTIFACT_CHUNKS_MAX * features::runs::ARTIFACT_CHUNK_BYTES_MAX
        >= features::runs::MUTATION_ARTIFACT_PAYLOAD_BYTES_MAX
);

#[expect(
    clippy::as_conversions,
    reason = "widening positive bounds in const assert where From is not const"
)]
const _: () = assert!(
    (JOB_LOG_PAGES_MAX as u64) * (database::queries::ci_runs::LOG_CHUNKS_PAGE_MAX as u64)
        > (database::types::ci::JOB_LOG_TOTAL_BYTES_MAX as u64)
);

struct ActiveUnstartedLease {
    database: database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
}

struct LeaseDropGuard {
    active: Option<ActiveUnstartedLease>,
}

impl LeaseDropGuard {
    const fn arm(
        database: database::Pool,
        worker_id: database::types::WorkerId,
        job_id: database::types::JobId,
        lease_id: database::types::LeaseId,
    ) -> Self {
        Self { active: Some(ActiveUnstartedLease { database, worker_id, job_id, lease_id }) }
    }

    fn disarm(&mut self) {
        self.active = None;
    }
}

impl Drop for LeaseDropGuard {
    fn drop(&mut self) {
        let Some(ActiveUnstartedLease { database, worker_id, job_id, lease_id }) =
            self.active.take()
        else {
            return;
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                drop(handle.spawn(async move {
                    if let Err(release_error) = database::within(
                        database::Budget::of(1),
                        features::ci_runs::release_unstarted_lease(
                            &database, worker_id, job_id, lease_id,
                        ),
                    )
                    .await
                    {
                        tracing::error!(
                            worker_id = *worker_id,
                            job_id = *job_id,
                            lease_id = lease_id.get(),
                            error = %release_error,
                            "failed to release unstarted lease after lease_job cancellation"
                        );
                    }
                }));
            },
            Err(error) => {
                tracing::error!(
                    worker_id = *worker_id,
                    job_id = *job_id,
                    lease_id = lease_id.get(),
                    %error,
                    "no tokio runtime available to release unstarted lease on drop"
                );
            },
        }
    }
}

struct WorkerLocks {
    locks: std::sync::Mutex<
        std::collections::BTreeMap<
            database::types::WorkerId,
            std::sync::Weak<tokio::sync::Mutex<()>>,
        >,
    >,
}

struct WorkerLockEntry<'a> {
    locks: &'a WorkerLocks,
    worker_id: database::types::WorkerId,
    weak: std::sync::Weak<tokio::sync::Mutex<()>>,
}

impl Drop for WorkerLockEntry<'_> {
    fn drop(&mut self) {
        if self.weak.strong_count() != 0 {
            return;
        }
        let mut guard = self.locks.locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard
            .get(&self.worker_id)
            .is_some_and(|entry| std::sync::Weak::ptr_eq(entry, &self.weak))
        {
            let removed = guard.remove(&self.worker_id);
            assert!(removed.as_ref().is_some_and(|entry| entry.strong_count() == 0));
        }
    }
}

#[must_use = "dropping the guard releases the per-worker lock"]
struct WorkerLockGuard<'a> {
    _guard: tokio::sync::OwnedMutexGuard<()>,
    _entry: WorkerLockEntry<'a>,
}

impl WorkerLocks {
    const fn new() -> Self {
        Self { locks: std::sync::Mutex::new(std::collections::BTreeMap::new()) }
    }

    fn acquire_entry(
        &self,
        worker_id: database::types::WorkerId,
    ) -> (std::sync::Arc<tokio::sync::Mutex<()>>, WorkerLockEntry<'_>) {
        let mut guard = self.locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mutex = if let Some(existing) = guard.get(&worker_id).and_then(std::sync::Weak::upgrade)
        {
            existing
        } else {
            let created = std::sync::Arc::new(tokio::sync::Mutex::new(()));
            if let Some(previous) = guard.insert(worker_id, std::sync::Arc::downgrade(&created)) {
                assert_eq!(previous.strong_count(), 0);
            }
            created
        };
        let weak = std::sync::Arc::downgrade(&mutex);
        assert!(guard.get(&worker_id).is_some_and(|entry| std::sync::Weak::ptr_eq(entry, &weak)));
        assert!(std::sync::Arc::strong_count(&mutex) >= 1);
        drop(guard);
        (mutex, WorkerLockEntry { locks: self, worker_id, weak })
    }

    async fn lock(&self, worker_id: database::types::WorkerId) -> WorkerLockGuard<'_> {
        let (mutex, entry) = self.acquire_entry(worker_id);
        let acquire = mutex.lock_owned();
        assert!(entry.weak.strong_count() >= 1);
        let guard = acquire.await;
        assert!(entry.weak.strong_count() >= 1);
        WorkerLockGuard { _guard: guard, _entry: entry }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner).len()
    }

    #[cfg(test)]
    fn active_count(&self, worker_id: database::types::WorkerId) -> usize {
        self.locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&worker_id)
            .map_or(0, std::sync::Weak::strong_count)
    }
}

pub(crate) struct WorkerGrpc {
    state: crate::state::AppState,
    timings: features::nextest::Reports,
    worker_locks: WorkerLocks,
    stop: stop::Stop,
}

impl WorkerGrpc {
    pub(crate) const fn new(
        state: crate::state::AppState,
        timings: features::nextest::Reports,
        stop: stop::Stop,
    ) -> Self {
        Self { state, timings, worker_locks: WorkerLocks::new(), stop }
    }

    async fn mint_clone_token(
        &self,
        project: &mut database::queries::ci_projects::Project,
    ) -> Result<Option<String>, tonic::Status> {
        let Some(minter) = self.state.clone_token_minter.as_ref() else {
            return Ok(None);
        };
        let answer = minter
            .mint_clone_token(&project.github_owner, &project.github_repo, project.installation_id)
            .await;
        match answer {
            Ok(clone_token) => {
                if let Some(fresh_id) = clone_token.refreshed_installation_id {
                    persist_project_installation_id(&self.state.database, project, Some(fresh_id))
                        .await;
                }
                Ok(Some((*clone_token.token).clone()))
            },
            Err(features::github::CloneTokenError::AppNotInstalled { owner, repo }) => {
                tracing::error!(
                    project_id = *project.id,
                    repo = format!("{owner}/{repo}"),
                    "GitHub App is not installed on repository; cannot mint clone token"
                );
                if project.installation_id.is_some() {
                    persist_project_installation_id(&self.state.database, project, None).await;
                }
                Err(tonic::Status::failed_precondition(format!(
                    "GitHub App is not installed on {owner}/{repo}"
                )))
            },
            Err(features::github::CloneTokenError::Unavailable(error)) => {
                tracing::error!(
                    project_id = *project.id,
                    %error,
                    "failed to mint short-lived GitHub clone token"
                );
                Err(tonic::Status::unavailable("failed to mint short-lived GitHub clone token"))
            },
        }
    }
}

struct CachedDispatchInputs {
    specs: project_config::DispatchInputSpecs,
    cached_at: tokio::time::Instant,
}

#[derive(Default)]
struct DispatchInputsCache {
    entries: std::collections::BTreeMap<(database::types::ProjectId, String), CachedDispatchInputs>,
}

impl DispatchInputsCache {
    fn get(
        &self,
        key: &(database::types::ProjectId, String),
        now: tokio::time::Instant,
    ) -> Option<project_config::DispatchInputSpecs> {
        let entry = self.entries.get(key)?;
        if now.saturating_duration_since(entry.cached_at) < DISPATCH_INPUTS_CACHE_TTL {
            Some(entry.specs.clone())
        } else {
            None
        }
    }

    fn insert(
        &mut self,
        key: (database::types::ProjectId, String),
        specs: project_config::DispatchInputSpecs,
        now: tokio::time::Instant,
    ) {
        self.entries.retain(|_, entry| {
            now.saturating_duration_since(entry.cached_at) < DISPATCH_INPUTS_CACHE_TTL
        });
        if !self.entries.contains_key(&key)
            && self.entries.len() >= DISPATCH_INPUTS_CACHE_ENTRIES_MAX
            && let Some(oldest_key) =
                self.entries.iter().min_by_key(|(_, entry)| entry.cached_at).map(|(k, _)| k.clone())
        {
            self.entries.remove(&oldest_key);
        }
        self.entries.insert(key, CachedDispatchInputs { specs, cached_at: now });
        assert!(self.entries.len() <= DISPATCH_INPUTS_CACHE_ENTRIES_MAX);
    }
}

pub(crate) struct ControlGrpc {
    state: crate::state::AppState,
    timings: features::nextest::Reports,
    dispatch_inputs_cache: tokio::sync::Mutex<DispatchInputsCache>,
}

impl ControlGrpc {
    pub(crate) fn new(state: crate::state::AppState, timings: features::nextest::Reports) -> Self {
        Self {
            state,
            timings,
            dispatch_inputs_cache: tokio::sync::Mutex::new(DispatchInputsCache::default()),
        }
    }

    async fn fetch_dispatch_input_specs(
        &self,
        project: &database::queries::ci_projects::Project,
        git_ref: &str,
    ) -> Result<project_config::DispatchInputSpecs, tonic::Status> {
        let Some(fetcher) = &self.state.repo_file_fetcher else {
            return Ok(project_config::DispatchInputSpecs::default());
        };
        let outcome = fetcher
            .fetch_repo_file(
                &project.github_owner,
                &project.github_repo,
                project.installation_id,
                features::github::CI_CONFIG_PATH,
                git_ref,
                features::github::REPO_CONFIG_BYTES_MAX,
            )
            .await
            .map_err(|error| {
                tonic::Status::unavailable(format!("failed to fetch ci.toml: {error}"))
            })?;
        match outcome {
            features::github::RepoFileOutcome::Found(content) => {
                project_config::parse_ci_toml_dispatch_inputs(&content).map_err(|error| {
                    tonic::Status::invalid_argument(format!("invalid ci.toml inputs: {error}"))
                })
            },
            features::github::RepoFileOutcome::NotFound => {
                Ok(project_config::DispatchInputSpecs::default())
            },
        }
    }

    async fn write_project_secret(
        &self,
        request: crate::grpc::whole::public::UpsertProjectSecretRequest,
        write: database::queries::ci_projects::ProjectSecretWrite,
    ) -> Result<crate::proto::ProjectSecretMeta, tonic::Status> {
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let name = database::types::ci::SecretName::parse(request.name)
            .map_err(|error| tonic::Status::invalid_argument(format!("name: {error}")))?;
        let branch_pattern = database::types::ci::BranchPattern::parse(request.branch_pattern)
            .map_err(|error| tonic::Status::invalid_argument(format!("branch_pattern: {error}")))?;
        let outcome = features::ci_projects::upsert_project_secret(
            &self.state.database,
            &self.state.cipher,
            project_id,
            &name,
            &branch_pattern,
            write,
            &request.plaintext_value,
        )
        .await
        .map_err(|error| secret_feature_status(&error, crate::grpc::database_status))?;
        match outcome {
            database::queries::ci_projects::UpsertProjectSecretOutcome::Upserted(meta) => {
                Ok(proto_secret_meta(&meta))
            },
            database::queries::ci_projects::UpsertProjectSecretOutcome::AlreadyExists => {
                Err(tonic::Status::already_exists("project secret already exists"))
            },
            database::queries::ci_projects::UpsertProjectSecretOutcome::SecretNotFound => {
                Err(tonic::Status::not_found("project secret not found"))
            },
            database::queries::ci_projects::UpsertProjectSecretOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
            database::queries::ci_projects::UpsertProjectSecretOutcome::LimitReached => {
                Err(tonic::Status::resource_exhausted("project reached maximum secret count"))
            },
        }
    }
}

pub(crate) struct ChannelStream<T> {
    receiver: tokio::sync::mpsc::Receiver<Result<T, tonic::Status>>,
}

impl<T> ChannelStream<T> {
    const fn new(receiver: tokio::sync::mpsc::Receiver<Result<T, tonic::Status>>) -> Self {
        Self { receiver }
    }
}

impl<T> tonic::codegen::tokio_stream::Stream for ChannelStream<T> {
    type Item = Result<T, tonic::Status>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.receiver.poll_recv(context)
    }
}

fn parse_list_runs_filters(
    request: crate::grpc::whole::public::ListRunsRequest,
) -> Result<database::queries::ci_runs::RunListFilters, tonic::Status> {
    let project_id = request
        .project_id
        .map(|id| {
            database::types::ProjectId::try_from(id)
                .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))
        })
        .transpose()?;
    let state = request
        .state
        .map(|raw| match raw {
            crate::proto::RunState::Held => Ok(database::types::RunState::Held),
            crate::proto::RunState::Pending => Ok(database::types::RunState::Pending),
            crate::proto::RunState::Waiting => Ok(database::types::RunState::Waiting),
            crate::proto::RunState::Running => Ok(database::types::RunState::Running),
            crate::proto::RunState::Succeeded => Ok(database::types::RunState::Succeeded),
            crate::proto::RunState::Failed => Ok(database::types::RunState::Failed),
            crate::proto::RunState::Cancelled => Ok(database::types::RunState::Cancelled),
            crate::proto::RunState::Unspecified => {
                Err(tonic::Status::invalid_argument("state must be specified"))
            },
        })
        .transpose()?;
    let ref_name = request
        .ref_name
        .map(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(tonic::Status::invalid_argument("ref_name must not be empty"));
            }
            let normalized = if trimmed.starts_with("refs/") {
                trimmed.to_owned()
            } else {
                format!("refs/heads/{trimmed}")
            };
            database::types::GitRefName::try_from(normalized)
                .map_err(|error| tonic::Status::invalid_argument(format!("ref_name: {error}")))
        })
        .transpose()?;
    let trigger_event = request
        .trigger_event
        .map(|raw| match raw {
            crate::proto::RunTriggerEvent::Push => Ok(database::types::RunTriggerEvent::Push),
            crate::proto::RunTriggerEvent::PullRequest => {
                Ok(database::types::RunTriggerEvent::PullRequest)
            },
            crate::proto::RunTriggerEvent::Manual => Ok(database::types::RunTriggerEvent::Manual),
            crate::proto::RunTriggerEvent::Schedule => {
                Ok(database::types::RunTriggerEvent::Schedule)
            },
            crate::proto::RunTriggerEvent::Idle => Ok(database::types::RunTriggerEvent::Idle),
            crate::proto::RunTriggerEvent::Unspecified => {
                Err(tonic::Status::invalid_argument("trigger_event must be specified"))
            },
        })
        .transpose()?;
    let actor = request
        .actor
        .map(|raw| {
            let trimmed = raw.trim();
            database::types::GithubActor::try_from(trimmed)
                .map_err(|error| tonic::Status::invalid_argument(format!("actor: {error}")))
        })
        .transpose()?;
    let head_sha = request
        .head_sha
        .map(|mut raw| {
            raw.make_ascii_lowercase();
            database::types::CommitPrefix::new(raw.trim())
                .map_err(|error| tonic::Status::invalid_argument(format!("head_sha: {error}")))
        })
        .transpose()?;
    Ok(database::queries::ci_runs::RunListFilters {
        project_id,
        state,
        ref_name,
        trigger_event,
        actor,
        head_sha,
    })
}

fn parse_duration(
    duration: prost_types::Duration,
    field: &str,
) -> Result<std::time::Duration, tonic::Status> {
    if duration.seconds < 0 || duration.nanos < 0 || duration.nanos >= 1_000_000_000 {
        return Err(tonic::Status::invalid_argument(format!("{field}: invalid duration")));
    }
    let seconds = u64::try_from(duration.seconds)
        .map_err(|_| tonic::Status::invalid_argument(format!("{field}: negative duration")))?;
    let nanos = u32::try_from(duration.nanos)
        .map_err(|_| tonic::Status::invalid_argument(format!("{field}: negative nanos")))?;
    Ok(std::time::Duration::new(seconds, nanos))
}

fn parse_phase_duration(
    duration: Option<prost_types::Duration>,
    field: &str,
) -> Result<Option<features::metrics::PhaseDuration>, tonic::Status> {
    let Some(duration) = duration else {
        return Ok(None);
    };
    let parsed = parse_duration(duration, field)?;
    features::metrics::PhaseDuration::try_new(parsed)
        .map(Some)
        .map_err(|error| tonic::Status::invalid_argument(format!("{field}: {error}")))
}

fn parse_worker_stats(
    raw: crate::grpc::whole::public::JobExecutionStats,
) -> Result<features::metrics::WorkerJobStats, tonic::Status> {
    let nix_builds = raw
        .nix_builds
        .map(|counts| features::metrics::NixBuildCounts::try_new(counts.built, counts.cached))
        .transpose()
        .map_err(|error| tonic::Status::invalid_argument(format!("stats.nix_builds: {error}")))?;
    let eval_cache_status = raw
        .eval_cache_status
        .map(|counts| {
            features::metrics::EvalCacheStatusCounts::try_new(
                counts.local,
                counts.cached,
                counts.not_built,
                counts.unknown,
            )
        })
        .transpose()
        .map_err(|error| {
            tonic::Status::invalid_argument(format!("stats.eval_cache_status: {error}"))
        })?;
    let checkout_duration = parse_phase_duration(raw.checkout_duration, "stats.checkout_duration")?;
    let eval_duration = parse_phase_duration(raw.eval_duration, "stats.eval_duration")?;
    let build_duration = parse_phase_duration(raw.build_duration, "stats.build_duration")?;
    let upload_duration = parse_phase_duration(raw.upload_duration, "stats.upload_duration")?;
    let log_bytes_lost =
        raw.log_bytes_lost.map(features::metrics::LogBytesLost::try_new).transpose().map_err(
            |error| tonic::Status::invalid_argument(format!("stats.log_bytes_lost: {error}")),
        )?;
    let resources = raw
        .resources
        .map(|usage| {
            database::queries::job_resources::JobResourceUsage::try_from_raw(
                usage.peak_memory_mib,
                usage.cpu_time_ms,
                usage.cpu_cores_millicores,
                usage.wall_time_ms,
            )
            .map_err(|error| tonic::Status::invalid_argument(format!("stats.resources: {error}")))
        })
        .transpose()?;
    Ok(features::metrics::WorkerJobStats {
        nix_builds,
        eval_cache_status,
        checkout_duration,
        eval_duration,
        build_duration,
        upload_duration,
        log_bytes_lost,
        resources,
    })
}

fn parse_limit(
    raw: Option<u32>,
    default: u16,
    max: u16,
) -> Result<std::num::NonZeroU16, tonic::Status> {
    let value = match raw {
        None => default,
        Some(value) => u16::try_from(value)
            .map_err(|_| tonic::Status::invalid_argument(format!("limit must be in 1..={max}")))?,
    };
    if value == 0 || value > max {
        return Err(tonic::Status::invalid_argument(format!("limit must be in 1..={max}")));
    }
    std::num::NonZeroU16::new(value)
        .ok_or_else(|| tonic::Status::invalid_argument(format!("limit must be in 1..={max}")))
}

pub(super) fn extract_bearer_token(
    metadata: &tonic::metadata::MetadataMap,
) -> Result<&str, tonic::Status> {
    let header = metadata
        .get("authorization")
        .ok_or_else(|| tonic::Status::unauthenticated("missing authorization header"))?;
    let text = header
        .to_str()
        .map_err(|_| tonic::Status::unauthenticated("non-ASCII authorization header"))?;
    let token = text
        .strip_prefix("Bearer ")
        .ok_or_else(|| tonic::Status::unauthenticated("expected Bearer authorization header"))?;
    if token.is_empty() || token.len() > database::types::ci::CI_TOKEN_TEXT_BYTES_MAX {
        return Err(tonic::Status::unauthenticated("invalid bearer token length"));
    }
    Ok(token)
}

fn proto_cache_machines(
    machines: &[database::queries::nix_cache_machines::Machine],
    cache: Option<&database::queries::nix_cache::NixCacheRow>,
    cache_url: Option<&str>,
) -> Vec<crate::proto::CacheMachine> {
    machines
        .iter()
        .map(|machine| {
            let name = machine.name.as_str();
            let access = if !machine.is_active() {
                crate::proto::cache_machine::Access::Revoked(())
            } else if let Some((cache, url)) = cache.zip(cache_url)
                && features::nix_cache_machines::has_usable_key(cache, machine)
            {
                crate::proto::cache_machine::Access::ServedUrl(format!("{url}/machines/{name}"))
            } else {
                crate::proto::cache_machine::Access::Unserved(())
            };
            crate::proto::CacheMachine {
                name: name.to_owned(),
                public_key: machine.public_key.as_str().to_owned(),
                access: Some(access),
            }
        })
        .collect()
}

async fn authenticate_worker(
    pool: &database::Pool,
    metadata: &tonic::metadata::MetadataMap,
    database_status: fn(&database::Error) -> tonic::Status,
) -> Result<database::queries::ci_workers::Worker, tonic::Status> {
    let token = extract_bearer_token(metadata)?;
    match features::ci_workers::authenticate_worker(pool, token)
        .await
        .map_err(|error| database_status(&error))?
    {
        features::ci_workers::AuthenticateWorkerOutcome::Authenticated(worker) => Ok(worker),
        features::ci_workers::AuthenticateWorkerOutcome::Unauthenticated => {
            Err(tonic::Status::unauthenticated("invalid or revoked worker bearer token"))
        },
    }
}

fn worker_feature_status(error: &features::ci_workers::Error) -> tonic::Status {
    match error {
        features::ci_workers::Error::Database(error) => crate::grpc::database_status(error),
        features::ci_workers::Error::Random(error) => {
            tracing::error!(%error, "token randomness error");
            tonic::Status::internal("internal error")
        },
    }
}

fn secret_feature_status(
    error: &features::ci_projects::SecretError,
    database_status: fn(&database::Error) -> tonic::Status,
) -> tonic::Status {
    match error {
        features::ci_projects::SecretError::Database(error) => database_status(error),
        features::ci_projects::SecretError::Seal(seal::SealError::Empty) => {
            tonic::Status::invalid_argument("plaintext_value must not be empty")
        },
        features::ci_projects::SecretError::Seal(seal::SealError::TooLong) => {
            tonic::Status::invalid_argument("plaintext_value is too long")
        },
        features::ci_projects::SecretError::Seal(error) => {
            tracing::error!(%error, "secret seal error");
            tonic::Status::internal("internal error")
        },
        features::ci_projects::SecretError::Open(_)
        | features::ci_projects::SecretError::OpenCancelled(_) => {
            tracing::error!(%error, "secret open error");
            tonic::Status::internal("internal error")
        },
    }
}

fn parse_hardware(
    hardware: &crate::grpc::whole::public::WorkerHardware,
) -> Result<database::queries::ci_workers::WorkerHardware, tonic::Status> {
    let cpu_cores = i32::try_from(hardware.cpu_cores)
        .ok()
        .and_then(|value| database::types::PositiveInteger::try_from(value).ok())
        .ok_or_else(|| tonic::Status::invalid_argument("hardware.cpu_cores must be positive"))?;
    let memory_mib = i32::try_from(hardware.memory_mib)
        .ok()
        .and_then(|value| database::types::PositiveInteger::try_from(value).ok())
        .ok_or_else(|| tonic::Status::invalid_argument("hardware.memory_mib must be positive"))?;
    let disk_free_mib = i64::try_from(hardware.disk_free_mib)
        .ok()
        .and_then(|value| database::types::NonNegativeBigint::try_from(value).ok())
        .ok_or_else(|| {
            tonic::Status::invalid_argument("hardware.disk_free_mib must be non-negative")
        })?;
    Ok(database::queries::ci_workers::WorkerHardware { cpu_cores, memory_mib, disk_free_mib })
}

fn parse_capabilities(
    capabilities: &crate::grpc::whole::public::WorkerCapabilities,
) -> Result<database::types::ci::WorkerCapabilities, tonic::Status> {
    let nix = database::types::ci::NixCapability::from_flags(
        capabilities.nix,
        capabilities.nix_eval_jobs,
    )
    .map_err(|error| tonic::Status::invalid_argument(format!("capabilities: {error}")))?;
    let batch_lane = capabilities
        .batch_lane
        .as_ref()
        .map(|lane| {
            let max_cpu_millicores = i32::try_from(lane.max_cpu_millicores)
                .ok()
                .and_then(|value| database::types::PositiveInteger::try_from(value).ok())
                .ok_or_else(|| {
                    tonic::Status::invalid_argument(
                        "capabilities.batch_lane.max_cpu_millicores must be positive",
                    )
                })?;
            let max_memory_mib = i32::try_from(lane.max_memory_mib)
                .ok()
                .and_then(|value| database::types::PositiveInteger::try_from(value).ok())
                .ok_or_else(|| {
                    tonic::Status::invalid_argument(
                        "capabilities.batch_lane.max_memory_mib must be positive",
                    )
                })?;
            Ok::<_, tonic::Status>(database::types::ci::BatchLaneCapacity {
                max_cpu_millicores,
                max_memory_mib,
            })
        })
        .transpose()?;
    let batch = database::types::ci::BatchCapability::from_parts(capabilities.fuzz, batch_lane)
        .map_err(|error| tonic::Status::invalid_argument(format!("capabilities: {error}")))?;
    Ok(database::types::ci::WorkerCapabilities::new(nix, capabilities.podman, capabilities.docker)
        .with_batch(batch))
}

fn parse_blocked_ci_slots(
    blocked_ci_slots: u32,
    blocked_ci_slots_by: Option<String>,
) -> Result<Option<database::queries::ci_workers::BlockedCiSlots>, tonic::Status> {
    if blocked_ci_slots == 0 {
        if blocked_ci_slots_by.is_some() {
            return Err(tonic::Status::invalid_argument(
                "blocked_ci_slots_by requires blocked_ci_slots > 0",
            ));
        }
        return Ok(None);
    }
    let slots = u16::try_from(blocked_ci_slots)
        .map_err(|_| tonic::Status::invalid_argument("blocked_ci_slots must be in 0..=255"))?;
    let raw_by = blocked_ci_slots_by.ok_or_else(|| {
        tonic::Status::invalid_argument("blocked_ci_slots_by is required when blocked_ci_slots > 0")
    })?;
    let by = database::types::JobName::try_from(raw_by).map_err(|error| {
        tonic::Status::invalid_argument(format!("blocked_ci_slots_by: {error}"))
    })?;
    let hold = database::queries::ci_workers::BlockedCiSlots::try_new(slots, by)
        .map_err(|error| tonic::Status::invalid_argument(format!("blocked_ci_slots: {error}")))?;
    Ok(Some(hold))
}

fn parse_target(
    target: &crate::grpc::whole::public::WorkerTargetInput,
) -> database::types::ci::WorkerTarget {
    match target.target {
        crate::grpc::whole::public::worker_target_input::Target::X8664Linux(()) => {
            database::types::ci::WorkerTarget::X86_64Linux
        },
        crate::grpc::whole::public::worker_target_input::Target::Aarch64Linux(()) => {
            database::types::ci::WorkerTarget::Aarch64Linux
        },
        crate::grpc::whole::public::worker_target_input::Target::I686Linux(()) => {
            database::types::ci::WorkerTarget::I686Linux
        },
        crate::grpc::whole::public::worker_target_input::Target::X8664Darwin(()) => {
            database::types::ci::WorkerTarget::X86_64Darwin
        },
        crate::grpc::whole::public::worker_target_input::Target::Aarch64Darwin(()) => {
            database::types::ci::WorkerTarget::Aarch64Darwin
        },
    }
}

fn parse_arch(arch: &crate::grpc::whole::public::WorkerArchInput) -> database::types::WorkerArch {
    match arch.arch {
        crate::grpc::whole::public::worker_arch_input::Arch::X8664(()) => {
            database::types::WorkerArch::X86_64
        },
        crate::grpc::whole::public::worker_arch_input::Arch::Aarch64(()) => {
            database::types::WorkerArch::Aarch64
        },
        crate::grpc::whole::public::worker_arch_input::Arch::I686(()) => {
            database::types::WorkerArch::I686
        },
    }
}

fn parse_job_kind(kind: &crate::grpc::whole::public::JobKindInput) -> database::types::JobKind {
    match kind.kind {
        crate::grpc::whole::public::job_kind_input::Kind::NixEval(()) => {
            database::types::JobKind::NixEval
        },
        crate::grpc::whole::public::job_kind_input::Kind::NixBuild(()) => {
            database::types::JobKind::NixBuild
        },
        crate::grpc::whole::public::job_kind_input::Kind::Step(()) => {
            database::types::JobKind::Step
        },
        crate::grpc::whole::public::job_kind_input::Kind::Mutation(()) => {
            database::types::JobKind::Mutation
        },
    }
}

fn parse_log_stream(
    stream: &crate::grpc::whole::public::JobLogStreamInput,
) -> database::types::JobLogStream {
    match stream.stream {
        crate::grpc::whole::public::job_log_stream_input::Stream::Stdout(()) => {
            database::types::JobLogStream::Stdout
        },
        crate::grpc::whole::public::job_log_stream_input::Stream::Stderr(()) => {
            database::types::JobLogStream::Stderr
        },
        crate::grpc::whole::public::job_log_stream_input::Stream::System(()) => {
            database::types::JobLogStream::System
        },
    }
}

fn parse_log_position(
    position: &crate::grpc::whole::public::LogPosition,
) -> Result<database::queries::ci_runs::LogPosition, tonic::Status> {
    database::queries::ci_runs::LogPosition::try_new(position.offset, position.lost_before)
        .ok_or_else(|| {
            tonic::Status::invalid_argument(
                "position.lost_before must not exceed position.offset, which must be below 2^62",
            )
        })
}

fn log_position_refused(refusal: database::queries::ci_runs::LogPositionRefusal) -> tonic::Status {
    match refusal {
        database::queries::ci_runs::LogPositionRefusal::Gap { offset, stored_end } => {
            tonic::Status::out_of_range(format!(
                "a log chunk at offset {offset} leaves an undeclared gap after {stored_end}"
            ))
        },
        database::queries::ci_runs::LogPositionRefusal::Overlap { offset, stored_end } => {
            tonic::Status::already_exists(format!(
                "a log chunk at offset {offset} differs from the log stored up to {stored_end}"
            ))
        },
    }
}

fn parse_new_jobs(
    jobs: Vec<crate::grpc::whole::public::NewJobInput>,
) -> Result<Vec<database::queries::ci_runs::NewJobSpec>, tonic::Status> {
    if jobs.is_empty() || jobs.len() > usize::from(database::queries::ci_runs::RUN_JOBS_MAX) {
        return Err(tonic::Status::invalid_argument(format!(
            "jobs must contain 1..={} entries",
            database::queries::ci_runs::RUN_JOBS_MAX
        )));
    }
    let mut parsed = Vec::with_capacity(jobs.len());
    for job in jobs {
        let name = database::types::JobName::try_from(job.name)
            .map_err(|error| tonic::Status::invalid_argument(format!("jobs.name: {error}")))?;
        let depends_on = database::types::ci::JobDependencies::parse(job.depends_on, &name)
            .map_err(|error| {
                tonic::Status::invalid_argument(format!("jobs.depends_on: {error}"))
            })?;
        let required_labels =
            database::types::ci::Labels::parse(job.required_labels).map_err(|error| {
                tonic::Status::invalid_argument(format!("jobs.required_labels: {error}"))
            })?;
        let spec_json = database::types::ci::JobSpecJson::parse_str(&job.spec_json)
            .map_err(|error| tonic::Status::invalid_argument(format!("jobs.spec_json: {error}")))?;
        let max_attempts = match job.max_attempts {
            None => database::types::ci::MaxAttempts::DEFAULT,
            Some(raw) => i16::try_from(raw)
                .ok()
                .and_then(|value| database::types::ci::MaxAttempts::try_new(value).ok())
                .ok_or_else(|| {
                    tonic::Status::invalid_argument("jobs.max_attempts must be in 1..=100")
                })?,
        };
        let reuse_key =
            job.reuse_key.map(database::types::Sha256Digest::try_from).transpose().map_err(
                |error| tonic::Status::invalid_argument(format!("jobs.reuse_key {error}")),
            )?;
        let job = database::queries::ci_runs::NewJobSpec {
            name,
            kind: parse_job_kind(&job.kind),
            depends_on,
            required_arch: parse_arch(&job.required_arch),
            required_labels,
            spec_json,
            max_attempts,
            reuse_key,
        };
        crate::grpc::validate_batch_dictionary(job.kind, job.spec_json.as_value())?;
        if !job.valid_step_policy() {
            return Err(tonic::Status::invalid_argument(
                "invalid jobs.spec_json step policy, skip_reason, skip_if_newer_ready or prepare",
            ));
        }
        parsed.push(job);
    }
    Ok(parsed)
}

fn proto_cache_machine(
    machine: &database::queries::nix_cache_machines::Machine,
) -> crate::proto::RegisteredCacheMachine {
    crate::proto::RegisteredCacheMachine {
        id: *machine.id,
        name: machine.name.as_str().to_owned(),
        public_key: machine.public_key.as_str().to_owned(),
        registered_at: Some(crate::grpc::timestamp(machine.registered_at)),
        revoked_at: machine.revoked_at.map(crate::grpc::timestamp),
    }
}

fn proto_worker_gate_kind(kind: database::types::WorkerGateKind) -> crate::proto::WorkerGateKind {
    match kind {
        database::types::WorkerGateKind::Disk => crate::proto::WorkerGateKind::Disk,
        database::types::WorkerGateKind::Inhibit => crate::proto::WorkerGateKind::Inhibit,
        database::types::WorkerGateKind::Power => crate::proto::WorkerGateKind::Power,
        database::types::WorkerGateKind::Idle => crate::proto::WorkerGateKind::Idle,
        database::types::WorkerGateKind::TimeWindow => crate::proto::WorkerGateKind::TimeWindow,
        database::types::WorkerGateKind::Process => crate::proto::WorkerGateKind::Process,
        database::types::WorkerGateKind::Gpu => crate::proto::WorkerGateKind::Gpu,
        database::types::WorkerGateKind::Memory => crate::proto::WorkerGateKind::Memory,
        database::types::WorkerGateKind::ConflictUnit => crate::proto::WorkerGateKind::ConflictUnit,
        database::types::WorkerGateKind::Custom => crate::proto::WorkerGateKind::Custom,
        database::types::WorkerGateKind::Pressure => crate::proto::WorkerGateKind::Pressure,
    }
}

fn parse_worker_gate_kind(
    kind: crate::proto::WorkerGateKind,
) -> Result<database::types::WorkerGateKind, tonic::Status> {
    match kind {
        crate::proto::WorkerGateKind::Disk => Ok(database::types::WorkerGateKind::Disk),
        crate::proto::WorkerGateKind::Inhibit => Ok(database::types::WorkerGateKind::Inhibit),
        crate::proto::WorkerGateKind::Power => Ok(database::types::WorkerGateKind::Power),
        crate::proto::WorkerGateKind::Idle => Ok(database::types::WorkerGateKind::Idle),
        crate::proto::WorkerGateKind::TimeWindow => Ok(database::types::WorkerGateKind::TimeWindow),
        crate::proto::WorkerGateKind::Process => Ok(database::types::WorkerGateKind::Process),
        crate::proto::WorkerGateKind::Gpu => Ok(database::types::WorkerGateKind::Gpu),
        crate::proto::WorkerGateKind::Memory => Ok(database::types::WorkerGateKind::Memory),
        crate::proto::WorkerGateKind::ConflictUnit => {
            Ok(database::types::WorkerGateKind::ConflictUnit)
        },
        crate::proto::WorkerGateKind::Custom => Ok(database::types::WorkerGateKind::Custom),
        crate::proto::WorkerGateKind::Pressure => Ok(database::types::WorkerGateKind::Pressure),
        crate::proto::WorkerGateKind::Unspecified => {
            Err(tonic::Status::invalid_argument("gate.kind must be a known WorkerGateKind"))
        },
    }
}

fn parse_worker_gate_report(
    gate: Option<crate::grpc::whole::public::WorkerGateState>,
) -> Result<Option<database::queries::ci_workers::WorkerGateReport>, tonic::Status> {
    let Some(crate::grpc::whole::public::WorkerGateState { kind, reason, since }) = gate else {
        return Ok(None);
    };
    if let Some(timestamp) = since {
        tracing::trace!(
            seconds = timestamp.seconds,
            nanos = timestamp.nanos,
            "worker supplied gate timestamp; server uses database time"
        );
    }
    let kind = parse_worker_gate_kind(kind)?;
    let reason = database::types::ci::GateReason::parse(&reason)
        .map_err(|error| tonic::Status::invalid_argument(format!("gate.reason: {error}")))?;
    Ok(Some(database::queries::ci_workers::WorkerGateReport { kind, reason }))
}

fn parse_worker_headroom_report(
    headroom: Option<crate::grpc::whole::public::WorkerHeadroomReport>,
) -> Result<Option<database::queries::ci_workers::WorkerHeadroom>, tonic::Status> {
    let Some(report) = headroom else {
        return Ok(None);
    };
    database::queries::ci_workers::WorkerHeadroom::try_from_raw(
        report.cores_free_millicores,
        report.memory_available_mib,
        report.root_disk_free_mib,
        report.nix_store_disk_free_mib,
        report.owner_active,
    )
    .map_err(|error| tonic::Status::invalid_argument(format!("headroom: {error}")))
}

fn parse_worker_budget(
    budget: Option<crate::grpc::whole::public::WorkerBudget>,
) -> Result<Option<database::queries::ci_workers::WorkerBudget>, tonic::Status> {
    let Some(budget) = budget else {
        return Ok(None);
    };
    let max_jobs = budget
        .max_jobs
        .map(|raw| {
            u16::try_from(raw)
                .map_err(|_| tonic::Status::invalid_argument("budget max_jobs must be in 1..=32"))
        })
        .transpose()?;
    database::queries::ci_workers::WorkerBudget::try_from_raw(
        budget.cores_millicores,
        budget.memory_mib,
        max_jobs,
        budget.memory_floor_mib,
    )
    .map(Some)
    .map_err(|error| tonic::Status::invalid_argument(format!("budget: {error}")))
}

fn parse_nix_daemon_memory(
    report: Option<crate::grpc::whole::public::NixDaemonMemoryReport>,
) -> Result<database::queries::ci_workers::NixDaemonMemoryReport, tonic::Status> {
    let Some(report) = report else {
        return Ok(database::queries::ci_workers::NixDaemonMemoryReport::Unlimited);
    };
    match report.limit {
        crate::grpc::whole::public::nix_daemon_memory_report::Limit::Unreadable(()) => {
            Ok(database::queries::ci_workers::NixDaemonMemoryReport::Unreadable)
        },
        crate::grpc::whole::public::nix_daemon_memory_report::Limit::LimitMib(limit) => {
            database::queries::ci_workers::NixDaemonMemoryLimit::try_from_mib(limit)
                .map(database::queries::ci_workers::NixDaemonMemoryReport::Limited)
                .map_err(|error| tonic::Status::invalid_argument(error.to_string()))
        },
    }
}

fn parse_budget_report(
    supports_budget_leasing: bool,
    owner_budget: Option<crate::grpc::whole::public::OwnerBudgetReport>,
    budget_limit: Option<crate::grpc::whole::public::WorkerBudgetLimit>,
) -> Result<database::queries::ci_workers::WorkerBudgetReport, tonic::Status> {
    let report = match (supports_budget_leasing, owner_budget, budget_limit) {
        (false, None, None) => {
            return Ok(database::queries::ci_workers::WorkerBudgetReport::Unsupported);
        },
        (false, Some(_), _) => {
            return Err(tonic::Status::invalid_argument(
                "owner_budget requires supports_budget_leasing",
            ));
        },
        (false, None, Some(_)) => {
            return Err(tonic::Status::invalid_argument(
                "budget_limit requires supports_budget_leasing",
            ));
        },
        (true, None, limit) => {
            let limit = limit
                .map(|limit| {
                    database::queries::ci_workers::WorkerBudgetLimit::try_from_raw(
                        limit.cores_millicores,
                        limit.memory_mib,
                    )
                })
                .transpose()
                .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?;
            return Ok(database::queries::ci_workers::WorkerBudgetReport::Supported { limit });
        },
        (true, Some(_), Some(_)) => {
            return Err(tonic::Status::invalid_argument(
                "owner_budget and budget_limit cannot be reported together",
            ));
        },
        (true, Some(report), None) => report,
    };
    let (applies, budget) = match report.applies {
        crate::grpc::whole::public::owner_budget_report::Applies::Away(budget) => {
            (database::types::WorkerOwnerBudget::Away, budget)
        },
        crate::grpc::whole::public::owner_budget_report::Applies::Present(budget) => {
            (database::types::WorkerOwnerBudget::Present, budget)
        },
        crate::grpc::whole::public::owner_budget_report::Applies::Suspended(budget) => {
            (database::types::WorkerOwnerBudget::Suspended, budget)
        },
    };
    let budget = parse_worker_budget(Some(budget))?
        .unwrap_or_else(|| unreachable!("a given budget parses to a budget or an error"));
    Ok(database::queries::ci_workers::WorkerBudgetReport::SetByOwner(
        database::queries::ci_workers::OwnerBudget { applies, budget },
    ))
}

const fn proto_owner_budget(
    applies: database::types::WorkerOwnerBudget,
) -> crate::proto::WorkerOwnerBudget {
    match applies {
        database::types::WorkerOwnerBudget::Away => crate::proto::WorkerOwnerBudget::Away,
        database::types::WorkerOwnerBudget::Present => crate::proto::WorkerOwnerBudget::Present,
        database::types::WorkerOwnerBudget::Suspended => crate::proto::WorkerOwnerBudget::Suspended,
    }
}

fn proto_worker_budget(
    budget: Option<database::queries::ci_workers::WorkerBudget>,
) -> Option<crate::proto::WorkerBudget> {
    budget.map(|budget| crate::proto::WorkerBudget {
        cores_millicores: budget.cores_millicores_u32(),
        memory_mib: budget.memory_mib_u32(),
        max_jobs: Some(u32::from(budget.max_jobs_u16())),
        memory_floor_mib: Some(budget.memory_floor_mib_u32()),
    })
}

fn proto_worker_budget_reservation(
    reservation: Option<database::queries::ci_workers::WorkerBudgetReservation>,
) -> Option<crate::proto::WorkerBudgetReservation> {
    reservation.map(|reservation| crate::proto::WorkerBudgetReservation {
        job_id: *reservation.job_id,
        skips: u32::try_from(*reservation.skips)
            .unwrap_or_else(|_| unreachable!("PositiveSmallint fits in u32")),
    })
}

fn proto_worker_headroom(
    live: database::queries::ci_workers::LiveWorkerHeadroom,
) -> Option<crate::proto::WorkerHeadroom> {
    match live {
        database::queries::ci_workers::LiveWorkerHeadroom::Unknown => None,
        database::queries::ci_workers::LiveWorkerHeadroom::Stale { reported_at, .. } => {
            Some(crate::proto::WorkerHeadroom {
                cores_free_millicores: None,
                memory_available_mib: None,
                root_disk_free_mib: None,
                nix_store_disk_free_mib: None,
                owner_active: None,
                reported_at: Some(crate::grpc::timestamp(reported_at)),
                stale: true,
            })
        },
        database::queries::ci_workers::LiveWorkerHeadroom::Fresh {
            headroom, reported_at, ..
        } => Some(crate::proto::WorkerHeadroom {
            cores_free_millicores: headroom.cores_free_millicores().map(|v| {
                u32::try_from(*v).unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u32"))
            }),
            memory_available_mib: headroom.memory_available_mib().map(|v| {
                u32::try_from(*v).unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u32"))
            }),
            root_disk_free_mib: headroom.root_disk_free_mib().map(|v| {
                u64::try_from(*v).unwrap_or_else(|_| unreachable!("NonNegativeBigint fits in u64"))
            }),
            nix_store_disk_free_mib: headroom.nix_store_disk_free_mib().map(|v| {
                u64::try_from(*v).unwrap_or_else(|_| unreachable!("NonNegativeBigint fits in u64"))
            }),
            owner_active: headroom.owner_active(),
            reported_at: Some(crate::grpc::timestamp(reported_at)),
            stale: false,
        }),
    }
}

pub(super) fn proto_job_resource_usage(
    usage: database::queries::job_resources::JobResourceUsage,
) -> crate::proto::JobResourceUsage {
    crate::proto::JobResourceUsage {
        peak_memory_mib: usage.peak_memory_mib().map(|v| {
            u32::try_from(*v).unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32"))
        }),
        cpu_time_ms: usage.cpu_time_ms().map(|v| {
            u64::try_from(*v).unwrap_or_else(|_| unreachable!("PositiveBigint fits in u64"))
        }),
        cpu_cores_millicores: usage.cpu_cores_millicores().map(|v| {
            u32::try_from(*v).unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32"))
        }),
        wall_time_ms: usage.wall_time_ms().map(|v| {
            u64::try_from(*v).unwrap_or_else(|_| unreachable!("PositiveBigint fits in u64"))
        }),
    }
}

pub(super) fn proto_job_expected_size(
    expected: database::queries::job_resources::JobExpectedSize,
) -> crate::proto::JobExpectedSize {
    let map_source = |source| match source {
        database::queries::job_resources::ExpectedSizeSource::Default => {
            crate::proto::JobExpectedSizeSource::Default.into()
        },
        database::queries::job_resources::ExpectedSizeSource::Measured => {
            crate::proto::JobExpectedSizeSource::Measured.into()
        },
    };
    crate::proto::JobExpectedSize {
        memory_mib: expected.memory_mib(),
        cores_millicores: expected.cores_millicores(),
        memory_sample_count: expected.memory_sample_count(),
        cores_sample_count: expected.cores_sample_count(),
        memory_source: map_source(expected.memory_source()),
        cores_source: map_source(expected.cores_source()),
    }
}

fn proto_worker(
    worker: &database::queries::ci_workers::Worker,
    now: time::OffsetDateTime,
) -> crate::proto::Worker {
    let (status, paused, accepting_work, revoked_at, gate) = match &worker.lifecycle {
        database::queries::ci_workers::WorkerLifecycle::Online { paused, accepting_work } => {
            (crate::proto::WorkerStatus::Online, *paused, *accepting_work, None, None)
        },
        database::queries::ci_workers::WorkerLifecycle::Gated { paused, gate } => (
            crate::proto::WorkerStatus::Gated,
            *paused,
            false,
            None,
            Some(crate::proto::WorkerGateState {
                kind: proto_worker_gate_kind(gate.kind).into(),
                reason: gate.reason.as_str().to_owned(),
                since: Some(crate::grpc::timestamp(gate.since)),
            }),
        ),
        database::queries::ci_workers::WorkerLifecycle::Offline { paused } => {
            (crate::proto::WorkerStatus::Offline, *paused, false, None, None)
        },
        database::queries::ci_workers::WorkerLifecycle::Draining { paused } => {
            (crate::proto::WorkerStatus::Draining, *paused, false, None, None)
        },
        database::queries::ci_workers::WorkerLifecycle::Revoked { paused, revoked_at } => (
            crate::proto::WorkerStatus::Revoked,
            *paused,
            false,
            Some(crate::grpc::timestamp(*revoked_at)),
            None,
        ),
    };
    let os = match worker.target.os() {
        database::types::WorkerOs::Linux => crate::proto::WorkerOs::Linux,
        database::types::WorkerOs::Darwin => crate::proto::WorkerOs::Darwin,
    };
    let arch = proto_arch(worker.target.arch());
    crate::proto::Worker {
        id: *worker.id,
        name: worker.name.as_str().to_owned(),
        status: status.into(),
        os: os.into(),
        arch: arch.into(),
        hardware: Some(crate::proto::WorkerHardware {
            cpu_cores: u32::try_from(*worker.hardware.cpu_cores)
                .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
            memory_mib: u32::try_from(*worker.hardware.memory_mib)
                .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
            disk_free_mib: u64::try_from(*worker.hardware.disk_free_mib)
                .unwrap_or_else(|_| unreachable!("NonNegativeBigint fits in u64")),
        }),
        capabilities: Some(crate::proto::WorkerCapabilities {
            nix: worker.capabilities.nix(),
            nix_eval_jobs: worker.capabilities.nix_eval_jobs(),
            podman: worker.capabilities.podman(),
            docker: worker.capabilities.docker(),
            fuzz: worker.capabilities.fuzz(),
            batch_lane: worker.capabilities.batch_lane().map(|lane| {
                crate::proto::BatchLaneCapacity {
                    max_cpu_millicores: u32::try_from(*lane.max_cpu_millicores)
                        .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
                    max_memory_mib: u32::try_from(*lane.max_memory_mib)
                        .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
                }
            }),
        }),
        labels: worker.labels.to_strings(),
        max_concurrency: u32::try_from(worker.max_concurrency.get())
            .unwrap_or_else(|_| unreachable!("MaxConcurrency fits in u32")),
        paused,
        accepting_work,
        created_at: Some(crate::grpc::timestamp(worker.created_at)),
        last_heartbeat_at: Some(crate::grpc::timestamp(worker.last_heartbeat_at)),
        revoked_at,
        blocked_ci_slots: worker
            .blocked_ci_slots
            .as_ref()
            .map_or(0, |hold| u32::from(hold.slots().get())),
        blocked_ci_slots_by: worker
            .blocked_ci_slots
            .as_ref()
            .map(|hold| hold.by().as_str().to_owned()),
        gate,
        headroom: proto_worker_headroom(worker.live_headroom(now)),
        budget_leasing: worker.scheduling.is_budget_enabled(),
        budget: proto_worker_budget(worker.scheduling.budget()),
        supports_budget_leasing: worker.supports_budget_leasing,
        code_rule: Some(proto_code_rule(&worker.code_rule)),
        owner_budget: worker.owner_budget.map(|applies| i32::from(proto_owner_budget(applies))),
        budget_limit: worker.budget_limit.map(|limit| crate::proto::WorkerBudgetLimit {
            cores_millicores: limit.cores_millicores_u32(),
            memory_mib: limit.memory_mib_u32(),
        }),
        budget_reservation: proto_worker_budget_reservation(worker.scheduling.reservation()),
        fallback: worker.fallback,
        nix_daemon_memory: worker.nix_daemon_memory.map(|daemon| crate::proto::NixDaemonMemory {
            limit_mib: daemon.limit_mib(),
            room_mib: daemon.room_mib(),
        }),
    }
}

fn proto_leased_job_size(
    footprint: database::queries::ci_runs::LeasedFootprint,
) -> crate::proto::LeasedJobSize {
    crate::proto::LeasedJobSize {
        memory_mib: u32::try_from(*footprint.expected_memory_mib)
            .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
        cores_millicores: u32::try_from(*footprint.expected_cores_millicores)
            .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
    }
}

fn proto_code_rule(rule: &database::types::ci::CodeRule) -> crate::proto::WorkerCodeRule {
    let rule = match rule {
        database::types::ci::CodeRule::AnyRun => crate::proto::worker_code_rule::Rule::AnyRun(()),
        database::types::ci::CodeRule::PersonPushed => {
            crate::proto::worker_code_rule::Rule::PersonPushed(())
        },
        database::types::ci::CodeRule::NamedProjects(projects) => {
            crate::proto::worker_code_rule::Rule::NamedProjects(crate::proto::ProjectNames {
                projects: projects.to_strings(),
            })
        },
    };
    crate::proto::WorkerCodeRule { rule: Some(rule) }
}

fn parse_code_rule(
    rule: Option<crate::grpc::whole::public::WorkerCodeRule>,
) -> Result<Option<database::types::ci::CodeRule>, tonic::Status> {
    rule.map(|rule| match rule.rule {
        crate::grpc::whole::public::worker_code_rule::Rule::AnyRun(()) => {
            Ok(database::types::ci::CodeRule::AnyRun)
        },
        crate::grpc::whole::public::worker_code_rule::Rule::PersonPushed(()) => {
            Ok(database::types::ci::CodeRule::PersonPushed)
        },
        crate::grpc::whole::public::worker_code_rule::Rule::NamedProjects(named) => {
            database::types::ci::CodeProjects::parse(named.projects)
                .map(database::types::ci::CodeRule::NamedProjects)
                .map_err(|error| tonic::Status::invalid_argument(format!("code_rule: {error}")))
        },
    })
    .transpose()
}

fn proto_arch(arch: database::types::WorkerArch) -> crate::proto::WorkerArch {
    match arch {
        database::types::WorkerArch::X86_64 => crate::proto::WorkerArch::X8664,
        database::types::WorkerArch::Aarch64 => crate::proto::WorkerArch::Aarch64,
        database::types::WorkerArch::I686 => crate::proto::WorkerArch::I686,
    }
}

fn proto_project(
    project: &database::queries::ci_projects::Project,
    last_run_has_x86_64_linux_checks: Option<bool>,
) -> crate::proto::Project {
    let visibility = match project.visibility {
        database::types::ProjectVisibility::Public => crate::proto::ProjectVisibility::Public,
        database::types::ProjectVisibility::Private => crate::proto::ProjectVisibility::Private,
    };
    let mode = match project.mode {
        database::types::ProjectMode::Gate => crate::proto::ProjectMode::Gate,
        database::types::ProjectMode::Shadow => crate::proto::ProjectMode::Shadow,
    };
    let trust_policy = match &project.trust_policy {
        database::types::ci::TrustPolicy::TrustedAuthorsOnly { authors, allow_forks } => {
            crate::proto::TrustPolicy {
                trusted_authors_only: true,
                trusted_authors: authors.to_strings(),
                allow_forks: *allow_forks,
            }
        },
        database::types::ci::TrustPolicy::AnyAuthor => crate::proto::TrustPolicy {
            trusted_authors_only: false,
            trusted_authors: Vec::new(),
            allow_forks: false,
        },
    };
    crate::proto::Project {
        id: *project.id,
        slug: project.slug.as_str().to_owned(),
        github_owner: project.github_owner.as_str().to_owned(),
        github_repo: project.github_repo.as_str().to_owned(),
        github_repo_id: project.github_repo_id.map(|id| *id),
        installation_id: project.installation_id.map(|id| *id),
        visibility: visibility.into(),
        trust_policy: Some(trust_policy),
        default_labels: project.default_labels.to_strings(),
        config_override_toml: project
            .config_override_toml
            .as_ref()
            .map(|toml| toml.as_str().to_owned()),
        enabled: project.enabled,
        created_at: Some(crate::grpc::timestamp(project.created_at)),
        updated_at: Some(crate::grpc::timestamp(project.updated_at)),
        managed_in_git: project.managed_in_git,
        last_run_has_x86_64_linux_checks,
        mode: mode.into(),
        cache_name: project.cache_name.as_ref().map(|name| name.as_str().to_owned()),
        default_branch: (*project.default_branch).to_owned(),
        config_sync_error: None,
        config_sync_error_at: None,
        hold_bot_pull_requests: project.hold_bot_pull_requests,
    }
}

fn proto_listed_project(
    listed: &database::queries::ci_projects::ListedProject,
) -> crate::proto::Project {
    let mut project = proto_project(&listed.project, listed.last_run_has_x86_64_linux_checks);
    if let Some(error) = &listed.config_sync_error {
        project.config_sync_error = Some(error.message.clone());
        project.config_sync_error_at = Some(crate::grpc::timestamp(error.at));
    }
    project
}

fn proto_secret_meta(
    meta: &database::queries::ci_projects::ProjectSecretMeta,
) -> crate::proto::ProjectSecretMeta {
    crate::proto::ProjectSecretMeta {
        id: *meta.id,
        project_id: *meta.project_id,
        name: meta.name.as_str().to_owned(),
        branch_pattern: meta.branch_pattern.as_str().to_owned(),
        created_at: Some(crate::grpc::timestamp(meta.created_at)),
        updated_at: Some(crate::grpc::timestamp(meta.updated_at)),
    }
}

fn proto_trigger_event(event: database::types::RunTriggerEvent) -> i32 {
    match event {
        database::types::RunTriggerEvent::Push => crate::proto::RunTriggerEvent::Push.into(),
        database::types::RunTriggerEvent::PullRequest => {
            crate::proto::RunTriggerEvent::PullRequest.into()
        },
        database::types::RunTriggerEvent::Manual => crate::proto::RunTriggerEvent::Manual.into(),
        database::types::RunTriggerEvent::Schedule => {
            crate::proto::RunTriggerEvent::Schedule.into()
        },
        database::types::RunTriggerEvent::Idle => crate::proto::RunTriggerEvent::Idle.into(),
    }
}

fn proto_notification_channel_meta(
    meta: &database::queries::notifications::NotificationChannelMeta,
) -> crate::proto::ProjectNotificationChannelMeta {
    let (kind, telegram_chat_id, has_signing_secret) = match &meta.target {
        database::queries::notifications::ChannelTargetMeta::Telegram { chat_id } => (
            crate::proto::NotificationChannelKind::Telegram,
            Some(chat_id.as_str().to_owned()),
            false,
        ),
        database::queries::notifications::ChannelTargetMeta::Webhook { has_signing_secret } => {
            (crate::proto::NotificationChannelKind::Webhook, None, *has_signing_secret)
        },
    };
    let last_delivery = meta.last_delivery.as_ref();
    let last_delivery_status = last_delivery.map(|delivery| match delivery.outcome.status() {
        database::types::notifications::NotificationDeliveryStatus::Succeeded => {
            crate::proto::NotificationDeliveryStatus::Succeeded.into()
        },
        database::types::notifications::NotificationDeliveryStatus::Failed => {
            crate::proto::NotificationDeliveryStatus::Failed.into()
        },
    });
    crate::proto::ProjectNotificationChannelMeta {
        id: *meta.id,
        project_id: *meta.project_id,
        name: meta.name.as_str().to_owned(),
        kind: kind.into(),
        target_preview: meta.target_preview.as_str().to_owned(),
        telegram_chat_id,
        has_signing_secret,
        enabled: meta.enabled,
        notify_on_failure: meta.notify_on_failure,
        notify_on_recovery: meta.notify_on_recovery,
        notify_on_fuzz_crash: meta.notify_on_fuzz_crash,
        branch_pattern: meta.branch_pattern.as_ref().map(|p| p.as_str().to_owned()),
        trigger_events: meta.trigger_events.iter().copied().map(proto_trigger_event).collect(),
        last_delivery_at: last_delivery.map(|delivery| crate::grpc::timestamp(delivery.at)),
        last_delivery_status,
        last_delivery_http_status: last_delivery
            .and_then(|delivery| delivery.outcome.http_status())
            .map(|http_status| u32::from(http_status.get())),
        last_delivery_error: last_delivery
            .and_then(|delivery| delivery.outcome.error())
            .map(str::to_owned),
        created_at: Some(crate::grpc::timestamp(meta.created_at)),
        updated_at: Some(crate::grpc::timestamp(meta.updated_at)),
    }
}

fn parse_notify_trigger_events(
    raw: &[crate::proto::RunTriggerEvent],
) -> Result<Vec<database::types::RunTriggerEvent>, tonic::Status> {
    let mut parsed = Vec::with_capacity(raw.len());
    for &item in raw {
        let event = match item {
            crate::proto::RunTriggerEvent::Push => database::types::RunTriggerEvent::Push,
            crate::proto::RunTriggerEvent::PullRequest => {
                database::types::RunTriggerEvent::PullRequest
            },
            crate::proto::RunTriggerEvent::Manual => database::types::RunTriggerEvent::Manual,
            crate::proto::RunTriggerEvent::Schedule => database::types::RunTriggerEvent::Schedule,
            crate::proto::RunTriggerEvent::Idle => database::types::RunTriggerEvent::Idle,
            crate::proto::RunTriggerEvent::Unspecified => {
                return Err(tonic::Status::invalid_argument("trigger_events must be specified"));
            },
        };
        if !parsed.contains(&event) {
            parsed.push(event);
        }
    }
    Ok(parsed)
}

fn notification_feature_status(
    error: &features::notifications::NotificationError,
) -> tonic::Status {
    match error {
        features::notifications::NotificationError::Validation(validation) => {
            tonic::Status::invalid_argument(validation.to_string())
        },
        features::notifications::NotificationError::SenderNotConfigured => {
            tonic::Status::failed_precondition("notification delivery is not configured")
        },
        features::notifications::NotificationError::Seal(_)
        | features::notifications::NotificationError::Open(_) => {
            tonic::Status::internal("notification encryption error")
        },
        features::notifications::NotificationError::Database(db) => {
            crate::grpc::database_status(db)
        },
    }
}

fn parse_window_days(
    window_days: Option<u32>,
) -> Result<features::performance::PerformanceWindowDays, tonic::Status> {
    let Some(raw) = window_days else {
        return Ok(features::performance::PerformanceWindowDays::DEFAULT);
    };
    let days = u16::try_from(raw).map_err(|_| {
        tonic::Status::invalid_argument(format!(
            "window_days must be in 1..={}",
            features::performance::WINDOW_DAYS_MAX
        ))
    })?;
    features::performance::PerformanceWindowDays::try_new(days)
        .map_err(|error| tonic::Status::invalid_argument(error.to_string()))
}

fn proto_failure_trend_day(day: &features::failures::TrendDay) -> crate::proto::FailureTrendDay {
    let count = |runs: u64| {
        u32::try_from(runs).unwrap_or_else(|_| unreachable!("a day's run count fits in u32"))
    };
    crate::proto::FailureTrendDay {
        date: day.date.to_string(),
        finished_runs: count(day.finished_runs),
        failed_runs: day
            .failed_runs
            .iter()
            .map(|(cause, runs)| crate::proto::FailureCauseRuns {
                cause: proto_failure_cause(Some(*cause)).into(),
                runs: count(*runs),
            })
            .collect(),
    }
}

const fn proto_failure_cause(
    cause: Option<database::types::FailureCause>,
) -> crate::proto::FailureCause {
    match cause {
        None => crate::proto::FailureCause::Unspecified,
        Some(database::types::FailureCause::Code) => crate::proto::FailureCause::Code,
        Some(database::types::FailureCause::Deploy) => crate::proto::FailureCause::Deploy,
        Some(database::types::FailureCause::Infrastructure) => {
            crate::proto::FailureCause::Infrastructure
        },
        Some(database::types::FailureCause::Network) => crate::proto::FailureCause::Network,
        Some(database::types::FailureCause::Timeout) => crate::proto::FailureCause::Timeout,
        Some(database::types::FailureCause::Unknown) => crate::proto::FailureCause::Unknown,
        Some(database::types::FailureCause::Dependency) => crate::proto::FailureCause::Dependency,
    }
}

const fn proto_run_priority_reason(
    reason: database::types::ci::RunPriorityReason,
) -> crate::proto::RunPriorityReason {
    match reason {
        database::types::ci::RunPriorityReason::Push => crate::proto::RunPriorityReason::Push,
        database::types::ci::RunPriorityReason::ProjectSetting => {
            crate::proto::RunPriorityReason::ProjectSetting
        },
        database::types::ci::RunPriorityReason::HumanSender => {
            crate::proto::RunPriorityReason::HumanSender
        },
        database::types::ci::RunPriorityReason::EarlierHumanPush => {
            crate::proto::RunPriorityReason::EarlierHumanPush
        },
        database::types::ci::RunPriorityReason::BotSender => {
            crate::proto::RunPriorityReason::BotSender
        },
        database::types::ci::RunPriorityReason::StartedByPerson => {
            crate::proto::RunPriorityReason::StartedByPerson
        },
        database::types::ci::RunPriorityReason::SenderTypeUnavailable => {
            crate::proto::RunPriorityReason::SenderTypeUnavailable
        },
        database::types::ci::RunPriorityReason::BotActor => {
            crate::proto::RunPriorityReason::BotActor
        },
        database::types::ci::RunPriorityReason::Default => crate::proto::RunPriorityReason::Default,
    }
}

const fn proto_retry_kind(kind: database::types::RetryKind) -> crate::proto::JobRetryKind {
    match kind {
        database::types::RetryKind::Automatic => crate::proto::JobRetryKind::Automatic,
        database::types::RetryKind::Setting => crate::proto::JobRetryKind::Setting,
        database::types::RetryKind::Manual => crate::proto::JobRetryKind::Manual,
        database::types::RetryKind::GivenBack => crate::proto::JobRetryKind::GivenBack,
    }
}

fn proto_earlier_attempt(
    earlier: &database::queries::retries::EarlierAttempt,
) -> crate::proto::JobEarlierAttempt {
    crate::proto::JobEarlierAttempt {
        attempt: u32::try_from(*earlier.attempt)
            .unwrap_or_else(|_| unreachable!("NonNegativeSmallint fits in u32")),
        cause: proto_failure_cause(Some(earlier.cause)).into(),
        line: earlier.line.as_deref().map(str::to_owned),
        worker_name: earlier.worker_name.as_str().to_owned(),
        retry: proto_retry_kind(earlier.kind).into(),
        retried_at: Some(crate::grpc::timestamp(earlier.retried_at)),
    }
}

fn proto_run(run: &database::queries::ci_runs::RunRecord) -> crate::proto::Run {
    let trigger_event = match run.trigger.event() {
        database::types::RunTriggerEvent::Push => crate::proto::RunTriggerEvent::Push,
        database::types::RunTriggerEvent::PullRequest => crate::proto::RunTriggerEvent::PullRequest,
        database::types::RunTriggerEvent::Manual => crate::proto::RunTriggerEvent::Manual,
        database::types::RunTriggerEvent::Schedule => crate::proto::RunTriggerEvent::Schedule,
        database::types::RunTriggerEvent::Idle => crate::proto::RunTriggerEvent::Idle,
    };
    let (state, cancel_reason, superseded_by_run_id, started_at, finished_at) = match run.lifecycle
    {
        database::queries::ci_runs::RunLifecycle::Held => {
            (crate::proto::RunState::Held, None, None, None, None)
        },
        database::queries::ci_runs::RunLifecycle::Pending => {
            (crate::proto::RunState::Pending, None, None, None, None)
        },
        database::queries::ci_runs::RunLifecycle::Waiting { started_at } => (
            crate::proto::RunState::Waiting,
            None,
            None,
            Some(crate::grpc::timestamp(started_at)),
            None,
        ),
        database::queries::ci_runs::RunLifecycle::Running { started_at } => (
            crate::proto::RunState::Running,
            None,
            None,
            Some(crate::grpc::timestamp(started_at)),
            None,
        ),
        database::queries::ci_runs::RunLifecycle::Succeeded { started_at, finished_at } => (
            crate::proto::RunState::Succeeded,
            None,
            None,
            Some(crate::grpc::timestamp(started_at)),
            Some(crate::grpc::timestamp(finished_at)),
        ),
        database::queries::ci_runs::RunLifecycle::Failed { started_at, finished_at, .. } => (
            crate::proto::RunState::Failed,
            None,
            None,
            Some(crate::grpc::timestamp(started_at)),
            Some(crate::grpc::timestamp(finished_at)),
        ),
        database::queries::ci_runs::RunLifecycle::Cancelled { started_at, finished_at, reason } => {
            let (reason, superseded_by_run_id) = match reason {
                database::queries::ci_runs::RunCancellation::UserRequested => {
                    (crate::proto::RunCancelReason::UserRequested, None)
                },
                database::queries::ci_runs::RunCancellation::Superseded { by_run_id } => {
                    (crate::proto::RunCancelReason::Superseded, by_run_id.map(|id| *id))
                },
                database::queries::ci_runs::RunCancellation::Timeout => {
                    (crate::proto::RunCancelReason::Timeout, None)
                },
                database::queries::ci_runs::RunCancellation::Untrusted => {
                    (crate::proto::RunCancelReason::Untrusted, None)
                },
            };
            (
                crate::proto::RunState::Cancelled,
                Some(reason.into()),
                superseded_by_run_id,
                started_at.map(crate::grpc::timestamp),
                Some(crate::grpc::timestamp(finished_at)),
            )
        },
    };
    crate::proto::Run {
        failure_cause: proto_failure_cause(run.lifecycle.failure_cause()).into(),
        id: *run.id,
        project_id: *run.project_id,
        trigger_event: trigger_event.into(),
        ref_name: run.ref_name.as_str().to_owned(),
        head_sha: run.head_sha.as_str().to_owned(),
        base_sha: run.trigger.base_sha().map(|sha| sha.as_str().to_owned()),
        pr_number: run.trigger.pr_number().map(|number| {
            u32::try_from(*number).unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32"))
        }),
        actor: run.actor.as_str().to_owned(),
        pr_sender_is_bot: run.trigger.pr_sender_is_bot(),
        pr_prior_human_push: run.trigger.pr_prior_human_push().then_some(true),
        activity: Some(crate::grpc::proto_run_activity(run.activity)),
        priority: match run.priority {
            database::types::ci::RunPriority::High => crate::proto::RunPriority::High,
            database::types::ci::RunPriority::Normal => crate::proto::RunPriority::Normal,
            database::types::ci::RunPriority::Low => crate::proto::RunPriority::Low,
        }
        .into(),
        priority_reason: proto_run_priority_reason(run.priority_reason()).into(),
        state: state.into(),
        cancel_reason,
        superseded_by_run_id,
        version: *run.version,
        annotations_version: *run.annotations_version,
        created_at: Some(crate::grpc::timestamp(run.created_at)),
        started_at,
        finished_at,
        updated_at: Some(crate::grpc::timestamp(run.updated_at)),
        root_flake_has_x86_64_linux_checks: run.root_flake_has_x86_64_linux_checks,
        public_id: Some(run.public_id.to_string()),
        ci_schedule: run.trigger.ci_schedule().map(|schedule| crate::proto::RunCiSchedule {
            name: schedule.name.as_deref().map(str::to_owned),
            cron_expression: (*schedule.cron_expression).to_owned(),
        }),
        inputs: run.trigger.inputs().map_or_default(|inputs| {
            inputs.as_map().iter().map(|(key, value)| (key.clone(), value.clone())).collect()
        }),
    }
}

fn proto_dispatch_input_spec(
    spec: &project_config::DispatchInputSpec,
) -> crate::proto::DispatchInputSpec {
    let input_type = match spec.input_type() {
        project_config::DispatchInputType::String => crate::proto::DispatchInputType::String,
        project_config::DispatchInputType::Boolean => crate::proto::DispatchInputType::Boolean,
        project_config::DispatchInputType::Choice => crate::proto::DispatchInputType::Choice,
        project_config::DispatchInputType::Number => crate::proto::DispatchInputType::Number,
    };
    crate::proto::DispatchInputSpec {
        name: spec.name().to_owned(),
        input_type: input_type.into(),
        description: spec.description().map(str::to_owned),
        default_value: spec.default_value().map(str::to_owned),
        required: spec.required(),
        options: spec.options().to_vec(),
    }
}

fn proto_deploy_waits(waits: &database::queries::ci_runs::DeployWaits) -> Vec<i64> {
    waits.iter().map(|job_id| **job_id).collect()
}

fn proto_job(job: &database::queries::ci_runs::JobRecord) -> crate::proto::Job {
    let kind = match job.kind {
        database::types::JobKind::NixEval => crate::proto::JobKind::NixEval,
        database::types::JobKind::NixBuild => crate::proto::JobKind::NixBuild,
        database::types::JobKind::Step => crate::proto::JobKind::Step,
        database::types::JobKind::Fuzz => crate::proto::JobKind::Fuzz,
        database::types::JobKind::Mutation => crate::proto::JobKind::Mutation,
    };
    let (state, worker_id, lease_id, expires_at, started_at, finished_at, summary, exit_code) =
        match &job.lifecycle {
            database::queries::ci_runs::JobLifecycle::Queued { last_lease_id, retry_at: _ } => (
                crate::proto::JobState::Queued,
                None,
                last_lease_id.map_or(0, database::types::LeaseId::get),
                None,
                None,
                None,
                None,
                None,
            ),
            database::queries::ci_runs::JobLifecycle::Leased {
                worker_id,
                lease_id,
                lease_expires_at,
            } => (
                crate::proto::JobState::Leased,
                Some(**worker_id),
                lease_id.get(),
                Some(crate::grpc::timestamp(*lease_expires_at)),
                None,
                None,
                None,
                None,
            ),
            database::queries::ci_runs::JobLifecycle::Running {
                worker_id,
                lease_id,
                lease_expires_at,
                started_at,
            } => (
                crate::proto::JobState::Running,
                Some(**worker_id),
                lease_id.get(),
                Some(crate::grpc::timestamp(*lease_expires_at)),
                Some(crate::grpc::timestamp(*started_at)),
                None,
                None,
                None,
            ),
            database::queries::ci_runs::JobLifecycle::Stopping {
                worker_id,
                lease_id,
                lease_expires_at,
                started_at,
                ..
            } => (
                crate::proto::JobState::Stopping,
                Some(**worker_id),
                lease_id.get(),
                Some(crate::grpc::timestamp(*lease_expires_at)),
                Some(crate::grpc::timestamp(*started_at)),
                None,
                None,
                None,
            ),
            database::queries::ci_runs::JobLifecycle::Succeeded {
                worker_id,
                lease_id,
                started_at,
                finished_at,
                summary_markdown,
            } => (
                crate::proto::JobState::Succeeded,
                Some(**worker_id),
                lease_id.get(),
                None,
                Some(crate::grpc::timestamp(*started_at)),
                Some(crate::grpc::timestamp(*finished_at)),
                summary_markdown.as_ref().map(|text| text.as_str().to_owned()),
                Some(0),
            ),
            database::queries::ci_runs::JobLifecycle::Failed {
                worker_id,
                lease_id,
                started_at,
                finished_at,
                exit_code,
                summary_markdown,
            } => (
                crate::proto::JobState::Failed,
                Some(**worker_id),
                lease_id.get(),
                None,
                started_at.map(crate::grpc::timestamp),
                Some(crate::grpc::timestamp(*finished_at)),
                summary_markdown.as_ref().map(|text| text.as_str().to_owned()),
                exit_code.map(std::num::NonZeroI32::get),
            ),
            database::queries::ci_runs::JobLifecycle::Refused { finished_at, summary_markdown } => {
                (
                    crate::proto::JobState::Failed,
                    None,
                    0,
                    None,
                    None,
                    Some(crate::grpc::timestamp(*finished_at)),
                    Some(summary_markdown.as_str().to_owned()),
                    None,
                )
            },
            database::queries::ci_runs::JobLifecycle::Reused { source_run_id, finished_at } => (
                crate::proto::JobState::Succeeded,
                None,
                0,
                None,
                None,
                Some(crate::grpc::timestamp(*finished_at)),
                Some(database::queries::ci_runs::describe_reuse(*source_run_id)),
                None,
            ),
            database::queries::ci_runs::JobLifecycle::Skipped { reason, finished_at } => (
                crate::proto::JobState::Skipped,
                None,
                0,
                None,
                None,
                Some(crate::grpc::timestamp(*finished_at)),
                Some(reason.describe()),
                None,
            ),
            database::queries::ci_runs::JobLifecycle::Cancelled {
                leased_by,
                started_at,
                finished_at,
                summary_markdown,
            } => (
                crate::proto::JobState::Cancelled,
                leased_by.map(|(worker_id, _)| *worker_id),
                leased_by.map_or(0, |(_, lease_id)| lease_id.get()),
                None,
                started_at.map(crate::grpc::timestamp),
                Some(crate::grpc::timestamp(*finished_at)),
                summary_markdown.as_ref().map(|text| text.as_str().to_owned()),
                None,
            ),
            database::queries::ci_runs::JobLifecycle::TimedOut {
                worker_id,
                lease_id,
                started_at,
                finished_at,
                summary_markdown,
            } => (
                crate::proto::JobState::TimedOut,
                Some(**worker_id),
                lease_id.get(),
                None,
                started_at.map(crate::grpc::timestamp),
                Some(crate::grpc::timestamp(*finished_at)),
                summary_markdown.as_ref().map(|text| text.as_str().to_owned()),
                None,
            ),
            database::queries::ci_runs::JobLifecycle::WorkerLost {
                worker_id,
                lease_id,
                started_at,
                finished_at,
                reason,
            } => (
                crate::proto::JobState::WorkerLost,
                Some(**worker_id),
                lease_id.get(),
                None,
                started_at.map(crate::grpc::timestamp),
                Some(crate::grpc::timestamp(*finished_at)),
                reason.summary_markdown().map(|text| text.as_str().to_owned()),
                None,
            ),
            database::queries::ci_runs::JobLifecycle::Crashed {
                worker_id,
                lease_id,
                started_at,
                finished_at,
                exit_code,
                summary_markdown,
            } => (
                crate::proto::JobState::Crashed,
                Some(**worker_id),
                lease_id.get(),
                None,
                Some(crate::grpc::timestamp(*started_at)),
                Some(crate::grpc::timestamp(*finished_at)),
                summary_markdown.as_ref().map(|text| text.as_str().to_owned()),
                *exit_code,
            ),
            database::queries::ci_runs::JobLifecycle::Incomplete {
                worker_id,
                lease_id,
                started_at,
                finished_at,
                summary_markdown,
            } => (
                crate::proto::JobState::Incomplete,
                Some(**worker_id),
                lease_id.get(),
                None,
                Some(crate::grpc::timestamp(*started_at)),
                Some(crate::grpc::timestamp(*finished_at)),
                summary_markdown.as_ref().map(|text| text.as_str().to_owned()),
                None,
            ),
            database::queries::ci_runs::JobLifecycle::Preempted {
                worker_id,
                lease_id,
                started_at,
                finished_at,
                summary_markdown,
            } => (
                crate::proto::JobState::Preempted,
                Some(**worker_id),
                lease_id.get(),
                None,
                started_at.map(crate::grpc::timestamp),
                Some(crate::grpc::timestamp(*finished_at)),
                summary_markdown.as_ref().map(|text| text.as_str().to_owned()),
                None,
            ),
        };
    crate::proto::Job {
        id: *job.id,
        run_id: *job.run_id,
        name: job.name.as_str().to_owned(),
        kind: kind.into(),
        depends_on: job.depends_on.to_strings(),
        required_arch: proto_arch(job.required_arch).into(),
        required_labels: job.required_labels.to_strings(),
        spec_json: job.spec_json.as_value().to_string(),
        state: state.into(),
        attempt: u32::try_from(*job.attempt)
            .unwrap_or_else(|_| unreachable!("NonNegativeSmallint fits in u32")),
        max_attempts: u32::try_from(job.max_attempts.get())
            .unwrap_or_else(|_| unreachable!("MaxAttempts fits in u32")),
        worker_id,
        lease_id,
        lease_expires_at: expires_at,
        github_check_run_id: job.github_check_run_id.map(|id| *id),
        replaced_by_run_id: match job.lifecycle {
            database::queries::ci_runs::JobLifecycle::Skipped {
                reason: database::queries::ci_runs::SkipReason::Replaced(id),
                ..
            } => Some(*id),
            _ => None,
        },
        reused_from_run_id: match job.lifecycle {
            database::queries::ci_runs::JobLifecycle::Reused { source_run_id, .. } => {
                Some(*source_run_id)
            },
            _ => None,
        },
        summary_markdown: summary,
        exit_code,
        created_at: Some(crate::grpc::timestamp(job.created_at)),
        started_at,
        finished_at,
        updated_at: Some(crate::grpc::timestamp(job.updated_at)),
        public_id: Some(job.public_id.to_string()),
        wait_reason: None,
        placement: job.placement.as_deref().map(str::to_owned),
        measured_size: None,
        expected_size: None,
        network_failure: job.failed_on_the_network(),
        failure_cause: proto_failure_cause(job.failure_cause).into(),
        failure_line: job.failure_line.as_deref().map(str::to_owned),
        earlier_attempts: Vec::new(),
        retry_at: job.retry_at().map(crate::grpc::timestamp),
        lost_on_workers: job
            .lost_on_workers
            .as_ref()
            .map_or_else(Vec::new, database::types::ci::LostWorkers::to_strings),
        lost_lease_terminal: job.ended_by_lost_lease(),
    }
}

fn proto_run_jobs(
    run: &database::queries::ci_runs::RunRecord,
    jobs: &[database::queries::ci_runs::JobRecord],
    wait_reasons: &database::queries::ci_runs::JobWaitReasons,
    measured_sizes: &database::queries::job_resources::JobMeasuredSizes,
    expected_sizes: &database::queries::job_resources::JobExpectedSizes,
    earlier_attempts: &database::queries::retries::EarlierAttempts,
) -> Vec<crate::proto::Job> {
    assert!(jobs.len() <= usize::from(database::queries::ci_runs::RUN_JOBS_MAX));
    let dependency_skipped = database::queries::ci_runs::dependency_skipped_job_ids(run, jobs);
    let mapped: Vec<crate::proto::Job> = jobs
        .iter()
        .map(|job| {
            let mut mapped = proto_job(job);
            if dependency_skipped.contains(&job.id) {
                mapped.state = crate::proto::JobState::Skipped.into();
            } else {
                mapped.wait_reason = wait_reasons.get(&job.id).cloned();
            }
            mapped.earlier_attempts = earlier_attempts
                .get(&job.id)
                .into_iter()
                .flatten()
                .map(proto_earlier_attempt)
                .collect();
            mapped.measured_size =
                measured_sizes.get(&job.id).copied().map(proto_job_resource_usage);
            let expected = expected_sizes
                .get(&(job.name.clone(), job.required_arch))
                .copied()
                .unwrap_or_else(database::queries::job_resources::JobExpectedSize::default_slot);
            mapped.expected_size = Some(proto_job_expected_size(expected));
            mapped
        })
        .collect();
    assert_eq!(mapped.len(), jobs.len());
    mapped
}

fn proto_log_chunk(chunk: &database::queries::ci_runs::JobLogChunk) -> crate::proto::JobLogChunk {
    let stream = match chunk.stream {
        database::types::JobLogStream::Stdout => crate::proto::JobLogStream::Stdout,
        database::types::JobLogStream::Stderr => crate::proto::JobLogStream::Stderr,
        database::types::JobLogStream::System => crate::proto::JobLogStream::System,
    };
    crate::proto::JobLogChunk {
        job_id: *chunk.job_id,
        seq: *chunk.seq,
        stream: stream.into(),
        data: chunk.data.as_bytes().to_vec(),
        byte_offset: u32::try_from(*chunk.byte_offset)
            .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u32")),
        created_at: Some(crate::grpc::timestamp(chunk.created_at)),
        received_at: chunk.received_at.map(crate::grpc::timestamp),
    }
}

async fn persist_project_installation_id(
    database: &database::Pool,
    project: &mut database::queries::ci_projects::Project,
    next_installation_id: Option<database::types::PositiveBigint>,
) {
    let expected_installation_id = project.installation_id;
    if expected_installation_id == next_installation_id {
        return;
    }
    let outcome = features::ci_projects::update_project_installation_id(
        database,
        project.id,
        expected_installation_id,
        next_installation_id,
    )
    .await;
    match outcome {
        Ok(database::queries::ci_projects::UpdateInstallationIdOutcome::Updated) => {
            project.installation_id = next_installation_id;
            if let Some(id) = next_installation_id {
                tracing::info!(
                    project_id = *project.id,
                    installation_id = *id,
                    "persisted refreshed GitHub App installation ID"
                );
            }
        },
        Ok(database::queries::ci_projects::UpdateInstallationIdOutcome::Unchanged) => {
            tracing::debug!(
                project_id = *project.id,
                "skipped GitHub App installation ID update because database row changed \
                 concurrently"
            );
        },
        Err(error) => {
            tracing::warn!(
                project_id = *project.id,
                %error,
                "failed to update GitHub App installation ID"
            );
        },
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::WorkerService for WorkerGrpc {
    const PAIR_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const HEARTBEAT_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const LEASE_JOB_TRANSACTIONS: database::Budget = database::Budget::of(6);
    const GET_PREPARE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const RENEW_LEASE_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const RELEASE_LEASE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const STREAM_LOGS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const REPORT_EVAL_JOBS_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const COMPLETE_JOB_TRANSACTIONS: database::Budget = database::Budget::of(4);
    const REPORT_RUN_FLAKE_CHECKS_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const QUERY_MISSING_PATHS_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const UPLOAD_NAR_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UPLOAD_JOB_ARTIFACT_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const LIST_UPSTREAM_ARTIFACTS_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const GET_UPSTREAM_ARTIFACT_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const GET_FLAKE_INPUT_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const UPSERT_RUN_ANNOTATIONS_TRANSACTIONS: database::Budget = database::Budget::of(2);

    type GetUpstreamArtifactStream = UpstreamArtifactPayloadStream;
    type GetFlakeInputStream = FlakeInputStream;

    async fn pair(
        &self,
        request: tonic::Request<crate::grpc::whole::public::PairRequest>,
    ) -> Result<tonic::Response<crate::proto::PairResponse>, tonic::Status> {
        let request = request.into_inner();
        if request.pairing_token.is_empty()
            || request.pairing_token.len() > database::types::ci::CI_TOKEN_TEXT_BYTES_MAX
        {
            return Err(tonic::Status::invalid_argument("pairing_token must be 1..=256 bytes"));
        }
        let name = database::types::WorkerName::try_from(request.name)
            .map_err(|error| tonic::Status::invalid_argument(format!("name: {error}")))?;
        let target = parse_target(&request.target);
        let hardware = parse_hardware(&request.hardware)?;
        let capabilities = parse_capabilities(&request.capabilities)?;
        let labels = database::types::ci::Labels::parse(request.labels)
            .map_err(|error| tonic::Status::invalid_argument(format!("labels: {error}")))?;
        let max_concurrency = i16::try_from(request.max_concurrency)
            .ok()
            .and_then(|value| database::types::ci::MaxConcurrency::try_new(value).ok())
            .ok_or_else(|| tonic::Status::invalid_argument("max_concurrency must be in 1..=256"))?;
        let budget = parse_worker_budget(request.budget)?;
        let outcome = features::ci_workers::pair_worker_with_budget(
            &self.state.database,
            &request.pairing_token,
            name,
            target,
            hardware,
            capabilities,
            labels,
            max_concurrency,
            request.accepting_work,
            budget,
            request.supports_budget_leasing,
        )
        .await
        .map_err(|error| worker_feature_status(&error))?;
        match outcome {
            features::ci_workers::PairOutcome::Paired { worker, bearer_token } => {
                Ok(tonic::Response::new(crate::proto::PairResponse {
                    worker: Some(proto_worker(&worker, worker.last_heartbeat_at)),
                    bearer_token: (*bearer_token).clone(),
                }))
            },
            features::ci_workers::PairOutcome::InvalidToken
            | features::ci_workers::PairOutcome::TokenExpired
            | features::ci_workers::PairOutcome::TokenAlreadyConsumed => {
                Err(tonic::Status::unauthenticated("invalid, expired, or consumed pairing token"))
            },
            features::ci_workers::PairOutcome::MachineMismatch => {
                Err(tonic::Status::permission_denied(
                    "pairing token is bound to a different machine name",
                ))
            },
            features::ci_workers::PairOutcome::NameTaken => {
                Err(tonic::Status::already_exists("an active worker already holds this name"))
            },
            features::ci_workers::PairOutcome::TooManyLabels => {
                Err(tonic::Status::invalid_argument("merged worker labels exceed 32"))
            },
            features::ci_workers::PairOutcome::DeployBudgetUnsupported => {
                Err(tonic::Status::invalid_argument("deploy workers cannot use budget leasing"))
            },
            features::ci_workers::PairOutcome::BudgetRefused(refusal) => {
                Err(tonic::Status::invalid_argument(refusal))
            },
        }
    }

    async fn heartbeat(
        &self,
        request: tonic::Request<crate::grpc::whole::public::HeartbeatRequest>,
    ) -> Result<tonic::Response<crate::proto::HeartbeatResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let request = request.into_inner();
        let blocked_ci_slots =
            parse_blocked_ci_slots(request.blocked_ci_slots, request.blocked_ci_slots_by)?;
        tracing::debug!(
            worker_id = *worker.id,
            active_jobs = request.active_jobs,
            accepting_work = request.accepting_work,
            blocked_ci_slots = blocked_ci_slots.as_ref().map_or(0, |hold| hold.slots().get()),
            blocked_ci_slots_by = blocked_ci_slots.as_ref().map(|hold| hold.by().as_str()),
            "worker heartbeat"
        );
        let leased_by_budget = worker.scheduling.is_budget_enabled();
        let hardware = parse_hardware(&request.hardware)?;
        let capabilities = parse_capabilities(&request.capabilities)?;
        let gate = parse_worker_gate_report(request.gate)?;
        let headroom = parse_worker_headroom_report(request.headroom)?;
        let budget_report = parse_budget_report(
            request.supports_budget_leasing,
            request.owner_budget,
            request.budget_limit,
        )?;
        let nix_daemon_memory = parse_nix_daemon_memory(request.nix_daemon_memory)?;
        let build = request
            .build
            .map(database::types::WorkerBuild::try_from)
            .transpose()
            .map_err(|_| tonic::Status::invalid_argument("invalid worker build"))?;
        if gate.is_some() && request.accepting_work {
            return Err(tonic::Status::invalid_argument(
                "gated worker must not report accepting_work = true",
            ));
        }
        if request.rooted_run_ids.len() > usize::from(u16::MAX) {
            return Err(tonic::Status::invalid_argument("too many rooted runs"));
        }
        let rooted_runs = request
            .rooted_run_ids
            .into_iter()
            .map(|id| {
                database::types::RunId::try_from(id)
                    .map_err(|_| tonic::Status::invalid_argument("invalid rooted run id"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let worker_lock = self.worker_locks.lock(worker.id).await;
        let result = features::ci_workers::heartbeat_with_budget(
            &self.state.database,
            worker.id,
            hardware,
            capabilities,
            request.accepting_work,
            blocked_ci_slots,
            rooted_runs,
            gate,
            headroom,
            budget_report,
            nix_daemon_memory,
            build,
        )
        .await;
        drop(worker_lock);
        let (outcome, release) =
            result.map_err(|error| crate::grpc::retried_database_status(&error))?;
        match outcome {
            database::queries::ci_workers::HeartbeatOutcome::Recorded(worker) => {
                if leased_by_budget
                    && let database::queries::ci_workers::WorkerScheduling::FixedSlots {
                        saved_budget: Some(budget),
                    } = *worker.scheduling
                    && let Some(limit) = worker.budget_limit
                    && !limit.holds(budget)
                {
                    tracing::warn!(
                        worker_id = *worker.id,
                        budget_cores_millicores = budget.cores_millicores_u32(),
                        budget_memory_mib = budget.memory_mib_u32(),
                        limit_cores_millicores = limit.cores_millicores_u32(),
                        limit_memory_mib = limit.memory_mib_u32(),
                        "the worker's node can no longer spare its budget; using fixed slots"
                    );
                }
                let drain_requested = matches!(
                    worker.lifecycle,
                    database::queries::ci_workers::WorkerLifecycle::Draining { .. }
                );
                let build_concurrency_limit =
                    u32::from(worker.effective_build_concurrency(worker.last_heartbeat_at));
                Ok(tonic::Response::new(crate::proto::HeartbeatResponse {
                    release_rooted_run_ids: release.into_iter().map(|id| *id).collect(),
                    worker: Some(proto_worker(&worker, worker.last_heartbeat_at)),
                    drain_requested,
                    dedicated_lanes: true,
                    build_concurrency_limit: Some(build_concurrency_limit),
                }))
            },
            database::queries::ci_workers::HeartbeatOutcome::NotFound
            | database::queries::ci_workers::HeartbeatOutcome::Revoked => {
                Err(tonic::Status::unauthenticated("worker has been revoked"))
            },
        }
    }

    async fn lease_job(
        &self,
        request: tonic::Request<crate::grpc::whole::public::LeaseJobRequest>,
    ) -> Result<tonic::Response<crate::proto::LeaseJobResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let span = tracing::info_span!(
            "lease_job",
            worker_id = *worker.id,
            run_id = tracing::field::Empty,
            job_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        async move {
            let request = request.into_inner();
            let ttl_duration = match request.lease_ttl {
                None => database::queries::ci_runs::LEASE_TTL_DEFAULT,
                Some(duration) => parse_duration(duration, "lease_ttl")?,
            };
            let lease_ttl = database::queries::ci_runs::LeaseTtl::try_new(ttl_duration)
                .map_err(|error| tonic::Status::invalid_argument(format!("lease_ttl: {error}")))?;
            let lane = match request.lane.map(|input| input.lane) {
                None => database::queries::ci_runs::LeaseRequestLane::Any,
                Some(crate::grpc::whole::public::lease_lane_input::Lane::Build(())) => {
                    database::queries::ci_runs::LeaseRequestLane::Build
                },
                Some(crate::grpc::whole::public::lease_lane_input::Lane::NixEval(())) => {
                    database::queries::ci_runs::LeaseRequestLane::NixEval
                },
                Some(crate::grpc::whole::public::lease_lane_input::Lane::CachedBuild(())) => {
                    database::queries::ci_runs::LeaseRequestLane::CachedBuild
                },
            };
            let worker_lock = self.worker_locks.lock(worker.id).await;
            let result = features::ci_runs::lease_job_in_lane(
                &self.state.database,
                std::sync::Arc::clone(&self.state.cipher),
                worker.id,
                lease_ttl,
                lane,
            )
            .await;
            drop(worker_lock);
            let outcome = result.map_err(|error| {
                secret_feature_status(&error, crate::grpc::retried_database_status)
            })?;
            let assignment = match outcome {
                features::ci_runs::LeaseAssignmentOutcome::Assigned {
                    leased,
                    mut project,
                    secrets,
                } => {
                    let mut lease_guard = LeaseDropGuard::arm(
                        self.state.database.clone(),
                        worker.id,
                        leased.job.id,
                        leased.lease_id,
                    );
                    let needs_clone_token =
                        !leased.job.kind.is_batch() || leased.job.mutation_diff_spec().is_some();
                    let clone_token = if needs_clone_token {
                        match self.mint_clone_token(&mut project).await {
                            Ok(clone_token) => clone_token,
                            Err(status) => {
                                if let Err(release_error) =
                                    features::ci_runs::release_unstarted_lease(
                                        &self.state.database,
                                        worker.id,
                                        leased.job.id,
                                        leased.lease_id,
                                    )
                                    .await
                                {
                                    tracing::error!(
                                        job_id = *leased.job.id,
                                        lease_id = leased.lease_id.get(),
                                        error = %release_error,
                                        "failed to release unstarted lease after clone token error"
                                    );
                                }
                                lease_guard.disarm();
                                return Err(status);
                            },
                        }
                    } else {
                        None
                    };
                    let deploys = leased.job.is_deploy();
                    let cache_push_name = if !deploys
                        && !leased.job.kind.is_batch()
                        && self.state.nar_writer.is_some()
                    {
                        features::nix_cache::cache_push_target(&project, &leased.run)
                            .map(|name| name.as_str().to_owned())
                    } else {
                        None
                    };
                    let cache = if let Some(name) = &project.cache_name
                        && !deploys
                        && (self.state.cache_url.is_some() || cache_push_name.is_some())
                    {
                        match features::nix_cache::ensure_cache(
                            &self.state.database,
                            self.state.cipher.as_ref(),
                            name,
                        )
                        .await
                        {
                            Ok(cache) => Some(cache),
                            Err(error) => {
                                tracing::warn!(%error, "could not prepare the Nix cache");
                                None
                            },
                        }
                    } else {
                        None
                    };
                    let cache_substituter =
                        self.state.cache_url.as_ref().zip(cache.as_ref()).map(|(origin, cache)| {
                            crate::proto::CacheSubstituter {
                                url: format!("{origin}/cache/{}", cache.name),
                                public_key: features::nix_cache::format_public_key(
                                    &cache.name,
                                    &cache.signing_public_key,
                                ),
                            }
                        });
                    let cache_machines = if deploys {
                        Vec::new()
                    } else {
                        match features::nix_cache_machines::list(&self.state.database).await {
                            Ok(machines) => proto_cache_machines(
                                &machines,
                                cache.as_ref(),
                                cache_substituter.as_ref().map(|substituter| &*substituter.url),
                            ),
                            Err(error) => {
                                if let Err(release_error) =
                                    features::ci_runs::release_unstarted_lease(
                                        &self.state.database,
                                        worker.id,
                                        leased.job.id,
                                        leased.lease_id,
                                    )
                                    .await
                                {
                                    tracing::error!(
                                        job_id = *leased.job.id,
                                        lease_id = leased.lease_id.get(),
                                        error = %release_error,
                                        "failed to release lease without its cache machines"
                                    );
                                }
                                lease_guard.disarm();
                                return Err(crate::grpc::retried_database_status(&error));
                            },
                        }
                    };
                    let cache_upstream_public_keys =
                        cache.filter(|_| cache_push_name.is_some()).map_or_default(|cache| {
                            cache
                                .upstream_keys()
                                .as_slice()
                                .iter()
                                .map(|key| key.as_str().to_owned())
                                .collect()
                        });
                    lease_guard.disarm();
                    Some(crate::proto::LeasedJobAssignment {
                        cache_substituter,
                        cache_machines,
                        cache_upstream_public_keys,
                        cache_push_branches: project.cache_push_branches.as_slice().to_vec(),
                        log_positions: true,
                        assigned_cores: leased
                            .budget_footprint
                            .map(|footprint| footprint.assigned_cores.get()),
                        expected_size: leased.budget_footprint.map(proto_leased_job_size),
                        job: Some(proto_job(&leased.job)),
                        run: Some(proto_run(&leased.run)),
                        lease_id: leased.lease_id.get(),
                        lease_expires_at: Some(crate::grpc::timestamp(leased.lease_expires_at)),
                        secrets: secrets
                            .into_iter()
                            .map(|secret| crate::proto::ResolvedSecret {
                                name: secret.name.as_str().to_owned(),
                                value: (*secret.value).clone(),
                            })
                            .collect(),
                        project: Some(proto_project(&project, None)),
                        clone_token,
                        cache_push_name,
                    })
                },
                features::ci_runs::LeaseAssignmentOutcome::NoEligibleJob
                    if worker.labels.reserve_for_deploys() =>
                {
                    let job_ids =
                        features::ci_runs::list_waiting_prepares(&self.state.database, worker.id)
                            .await
                            .map_err(|error| crate::grpc::retried_database_status(&error))?
                            .into_iter()
                            .map(|id| *id)
                            .collect();
                    return Ok(tonic::Response::new(crate::proto::LeaseJobResponse {
                        assignment: None,
                        prepares: Some(crate::proto::WaitingPrepares { job_ids }),
                    }));
                },
                features::ci_runs::LeaseAssignmentOutcome::WorkerNotEligible
                    if worker.labels.reserve_for_deploys() && worker.lifecycle.paused() =>
                {
                    return Ok(tonic::Response::new(crate::proto::LeaseJobResponse {
                        assignment: None,
                        prepares: Some(crate::proto::WaitingPrepares::default()),
                    }));
                },
                features::ci_runs::LeaseAssignmentOutcome::NoEligibleJob
                | features::ci_runs::LeaseAssignmentOutcome::WorkerNotEligible
                | features::ci_runs::LeaseAssignmentOutcome::AtCapacity => None,
            };
            Ok(tonic::Response::new(crate::proto::LeaseJobResponse { assignment, prepares: None }))
        }
        .instrument(span)
        .await
    }

    async fn get_prepare(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetPrepareRequest>,
    ) -> Result<tonic::Response<crate::proto::GetPrepareResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let job_id = database::types::JobId::try_from(request.into_inner().job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let found =
            features::ci_runs::find_waiting_prepare(&self.state.database, worker.id, job_id)
                .await
                .map_err(|error| crate::grpc::retried_database_status(&error))?;
        let database::queries::ci_runs::JobCheckContext { mut project, run, job, .. } = match found
        {
            features::ci_runs::FindPrepareOutcome::Found(found) => *found,
            features::ci_runs::FindPrepareOutcome::NotWaiting => {
                return Err(tonic::Status::not_found(
                    "no step waits for this worker to prepare it",
                ));
            },
        };
        let clone_token = self.mint_clone_token(&mut project).await?;
        tracing::info!(
            worker_id = *worker.id,
            job_id = *job.id,
            run_id = *run.id,
            project = project.slug.as_str(),
            "a deploy worker prepares a step"
        );
        Ok(tonic::Response::new(crate::proto::GetPrepareResponse {
            job: Some(proto_job(&job)),
            run: Some(proto_run(&run)),
            project: Some(proto_project(&project, None)),
            clone_token,
        }))
    }

    async fn renew_lease(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RenewLeaseRequest>,
    ) -> Result<tonic::Response<crate::proto::RenewLeaseResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let request = request.into_inner();
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let span = tracing::info_span!(
            "renew_lease",
            worker_id = *worker.id,
            job_id = *job_id,
            run_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        async move {
            let lease_id = database::types::LeaseId::try_from(request.lease_id)
                .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
            let ttl_duration = match request.lease_ttl {
                None => database::queries::ci_runs::LEASE_TTL_DEFAULT,
                Some(duration) => parse_duration(duration, "lease_ttl")?,
            };
            let lease_ttl = database::queries::ci_runs::LeaseTtl::try_new(ttl_duration)
                .map_err(|error| tonic::Status::invalid_argument(format!("lease_ttl: {error}")))?;
            let outcome = features::ci_runs::renew_lease(
                &self.state.database,
                worker.id,
                job_id,
                lease_id,
                lease_ttl,
                request.mark_running,
            )
            .await
            .map_err(|error| crate::grpc::retried_database_status(&error))?;
            match outcome {
                database::queries::ci_runs::RenewLeaseOutcome::Renewed {
                    lease_expires_at, ..
                } => Ok(tonic::Response::new(crate::proto::RenewLeaseResponse {
                    lease_expires_at: Some(crate::grpc::timestamp(lease_expires_at)),
                    cancel_requested: false,
                })),
                database::queries::ci_runs::RenewLeaseOutcome::Cancelled => {
                    Ok(tonic::Response::new(crate::proto::RenewLeaseResponse {
                        lease_expires_at: None,
                        cancel_requested: true,
                    }))
                },
                database::queries::ci_runs::RenewLeaseOutcome::StaleLease => {
                    Err(tonic::Status::failed_precondition("stale or expired job lease"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn release_lease(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ReleaseLeaseRequest>,
    ) -> Result<tonic::Response<crate::proto::ReleaseLeaseResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let request = request.into_inner();
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let span = tracing::info_span!(
            "release_lease",
            worker_id = *worker.id,
            job_id = *job_id,
            run_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        async move {
            let lease_id = database::types::LeaseId::try_from(request.lease_id)
                .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
            let mode = match (request.refund_attempt, request.require_build_slot) {
                (false, false) => database::queries::ci_runs::ReleaseLeaseMode::ConsumeAttempt,
                (true, false) => database::queries::ci_runs::ReleaseLeaseMode::RefundAttempt,
                (true, true) => database::queries::ci_runs::ReleaseLeaseMode::DemoteToBuildSlot,
                (false, true) => {
                    return Err(tonic::Status::invalid_argument(
                        "require_build_slot requires refund_attempt",
                    ));
                },
            };
            let gate_report = parse_worker_gate_report(request.gate_release)?;
            let disk_free_mib = request
                .disk_free_mib
                .map(|raw| {
                    i64::try_from(raw)
                        .ok()
                        .and_then(|value| database::types::NonNegativeBigint::try_from(value).ok())
                        .ok_or_else(|| {
                            tonic::Status::invalid_argument("disk_free_mib out of range")
                        })
                })
                .transpose()?;
            if gate_report.is_none() && request.shed {
                return Err(tonic::Status::invalid_argument("shed requires a gate_release"));
            }
            let stop = if request.shed {
                database::queries::ci_runs::GateStop::Shed
            } else {
                database::queries::ci_runs::GateStop::Everything
            };
            if gate_report.is_none() && disk_free_mib.is_some() {
                return Err(tonic::Status::invalid_argument(
                    "disk_free_mib requires a disk gate_release",
                ));
            }
            if gate_report.is_some()
                && mode != database::queries::ci_runs::ReleaseLeaseMode::ConsumeAttempt
            {
                return Err(tonic::Status::invalid_argument(
                    "gate_release cannot be combined with refund_attempt or require_build_slot",
                ));
            }
            let gate_release = gate_report
                .map(|report| {
                    database::queries::ci_runs::GateReleaseInput::try_new(
                        stop,
                        report.kind,
                        report.reason,
                        disk_free_mib,
                    )
                    .map_err(|error| tonic::Status::invalid_argument(error.to_string()))
                })
                .transpose()?;
            match features::ci_runs::release_lease(
                &self.state.database,
                worker.id,
                job_id,
                lease_id,
                mode,
                gate_release,
            )
            .await
            .map_err(|error| crate::grpc::retried_database_status(&error))?
            {
                database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job, run, .. }
                | database::queries::ci_runs::ReleaseLeaseOutcome::WorkerLost {
                    job, run, ..
                } => Ok(tonic::Response::new(crate::proto::ReleaseLeaseResponse {
                    job: Some(proto_job(&job)),
                    run: Some(proto_run(&run)),
                })),
                database::queries::ci_runs::ReleaseLeaseOutcome::RefundUnsupported => {
                    Err(tonic::Status::invalid_argument(
                        "refund_attempt is only valid for nix_eval jobs or cached_build demotions",
                    ))
                },
                database::queries::ci_runs::ReleaseLeaseOutcome::StaleLease => {
                    Err(tonic::Status::failed_precondition("stale or inactive job lease"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn stream_logs(
        &self,
        request: tonic::Request<crate::grpc::whole::WholeStream<crate::proto::StreamLogsRequest>>,
    ) -> Result<tonic::Response<crate::proto::StreamLogsResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let span = tracing::info_span!(
            "stream_logs",
            worker_id = *worker.id,
            job_id = tracing::field::Empty,
        );
        async move {
            struct BoundLogBatch {
                job_id: database::types::JobId,
                lease_id: database::types::LeaseId,
                chunks: Vec<database::queries::ci_runs::LogChunkInput>,
            }

            enum LogStreamEnd {
                Closed,
                Truncated,
                Stopping,
            }

            let mut stream = request.into_inner();
            let batch_max = usize::from(database::queries::ci_runs::LOG_CHUNKS_APPEND_MAX);
            let mut bound: Option<BoundLogBatch> = None;
            let mut chunks_received = 0_u64;
            let mut chunks_accepted = 0_u64;
            let mut last_seq = None;
            let mut total_bytes = 0_u32;
            let mut truncated = false;
            let mut stopped = std::pin::pin!(self.stop.closed());
            let end = loop {
                let next = tokio::select! {
                    biased;
                    () = &mut stopped => break LogStreamEnd::Stopping,
                    message = stream.message() => message?,
                };
                let Some(chunk) = next else {
                    break LogStreamEnd::Closed;
                };
                if chunks_received >= u64::from(STREAM_LOGS_CHUNKS_MAX) {
                    return Err(tonic::Status::resource_exhausted(
                        "stream exceeded maximum chunk count per RPC",
                    ));
                }
                let job_id = database::types::JobId::try_from(chunk.job_id)
                    .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
                let lease_id = database::types::LeaseId::try_from(chunk.lease_id)
                    .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
                let batch = match &mut bound {
                    None => {
                        tracing::Span::current().record("job_id", *job_id);
                        bound.insert(BoundLogBatch {
                            job_id,
                            lease_id,
                            chunks: Vec::with_capacity(batch_max),
                        })
                    },
                    Some(existing)
                        if existing.job_id != job_id || existing.lease_id != lease_id =>
                    {
                        return Err(tonic::Status::invalid_argument(
                            "stream_logs chunks must all target the same job_id and lease_id",
                        ));
                    },
                    Some(existing) => existing,
                };
                let log_stream = parse_log_stream(&chunk.stream);
                let data = database::types::ci::JobLogChunkData::try_new(chunk.data)
                    .map_err(|error| tonic::Status::invalid_argument(format!("data: {error}")))?;
                let position = chunk.position.as_ref().map(parse_log_position).transpose()?;
                let received_at = chunk
                    .received_at
                    .map(|at| crate::grpc::parse_timestamp("received_at", at))
                    .transpose()?;
                batch.chunks.push(database::queries::ci_runs::LogChunkInput {
                    received_at,
                    stream: log_stream,
                    data,
                    position,
                });
                chunks_received += 1;
                if batch.chunks.len() == batch_max {
                    let outcome = self
                        .state
                        .job_logs
                        .append(
                            &self.state.database,
                            worker.id,
                            batch.job_id,
                            batch.lease_id,
                            &batch.chunks,
                        )
                        .await
                        .map_err(|error| crate::grpc::retried_database_status(&error))?;
                    batch.chunks.clear();
                    match outcome {
                        database::queries::ci_runs::AppendLogChunksOutcome::Appended(appended) => {
                            chunks_accepted += appended.chunks_accepted;
                            last_seq = appended.last_seq.map(|seq| *seq);
                            total_bytes = u32::try_from(*appended.total_bytes)
                                .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u32"));
                            if appended.truncated {
                                break LogStreamEnd::Truncated;
                            }
                        },
                        database::queries::ci_runs::AppendLogChunksOutcome::Refused(refusal) => {
                            return Err(log_position_refused(refusal));
                        },
                        database::queries::ci_runs::AppendLogChunksOutcome::StaleLease => {
                            return Err(tonic::Status::failed_precondition(
                                "stale or inactive job lease",
                            ));
                        },
                    }
                }
            };
            match end {
                LogStreamEnd::Stopping => {
                    if let Some(batch) = &bound
                        && !batch.chunks.is_empty()
                    {
                        match tokio::time::timeout(
                            STREAM_LOGS_SHUTDOWN_FLUSH_MAX,
                            self.state.job_logs.append(
                                &self.state.database,
                                worker.id,
                                batch.job_id,
                                batch.lease_id,
                                &batch.chunks,
                            ),
                        )
                        .await
                        {
                            Ok(Ok(
                                database::queries::ci_runs::AppendLogChunksOutcome::Appended(_),
                            )) => {},
                            Ok(Ok(
                                database::queries::ci_runs::AppendLogChunksOutcome::Refused(
                                    refusal,
                                ),
                            )) => {
                                tracing::warn!(
                                    ?refusal,
                                    "refused buffered log chunks during shutdown",
                                );
                            },
                            Ok(Ok(
                                database::queries::ci_runs::AppendLogChunksOutcome::StaleLease,
                            )) => {
                                tracing::warn!(
                                    "stale lease while flushing log chunks during shutdown",
                                );
                            },
                            Ok(Err(error)) => {
                                tracing::warn!(
                                    %error,
                                    "failed to flush buffered log chunks during shutdown",
                                );
                            },
                            Err(_) => {
                                tracing::warn!(
                                    "timed out flushing buffered log chunks during shutdown",
                                );
                            },
                        }
                    }
                    return Err(tonic::Status::unavailable("server is shutting down"));
                },
                LogStreamEnd::Truncated => {
                    assert!(
                        bound.as_ref().is_none_or(|batch| batch.chunks.is_empty()),
                        "a truncated batch is cleared before ending the stream",
                    );
                    truncated = true;
                },
                LogStreamEnd::Closed => {
                    if let Some(batch) = &bound
                        && !batch.chunks.is_empty()
                    {
                        match self
                            .state
                            .job_logs
                            .append(
                                &self.state.database,
                                worker.id,
                                batch.job_id,
                                batch.lease_id,
                                &batch.chunks,
                            )
                            .await
                            .map_err(|error| crate::grpc::retried_database_status(&error))?
                        {
                            database::queries::ci_runs::AppendLogChunksOutcome::Appended(
                                appended,
                            ) => {
                                chunks_accepted += appended.chunks_accepted;
                                last_seq = appended.last_seq.map(|seq| *seq);
                                total_bytes =
                                    u32::try_from(*appended.total_bytes).unwrap_or_else(|_| {
                                        unreachable!("NonNegativeInteger fits in u32")
                                    });
                                truncated = appended.truncated;
                            },
                            database::queries::ci_runs::AppendLogChunksOutcome::Refused(
                                refusal,
                            ) => {
                                return Err(log_position_refused(refusal));
                            },
                            database::queries::ci_runs::AppendLogChunksOutcome::StaleLease => {
                                return Err(tonic::Status::failed_precondition(
                                    "stale or inactive job lease",
                                ));
                            },
                        }
                    }
                },
            }
            Ok(tonic::Response::new(crate::proto::StreamLogsResponse {
                chunks_accepted,
                last_seq,
                total_bytes,
                truncated,
            }))
        }
        .instrument(span)
        .await
    }

    async fn report_eval_jobs(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ReportEvalJobsRequest>,
    ) -> Result<tonic::Response<crate::proto::ReportEvalJobsResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let request = request.into_inner();
        let eval_job_id = database::types::JobId::try_from(request.eval_job_id)
            .map_err(|_| tonic::Status::invalid_argument("eval_job_id must be positive"))?;
        let span = tracing::info_span!(
            "report_eval_jobs",
            worker_id = *worker.id,
            job_id = *eval_job_id,
            run_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        async move {
            let lease_id = database::types::LeaseId::try_from(request.lease_id)
                .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
            let head_tree =
                request.head_tree.map(database::types::GitTree::try_from).transpose().map_err(
                    |error| tonic::Status::invalid_argument(format!("head_tree: {error}")),
                )?;
            let new_jobs = parse_new_jobs(request.jobs)?;
            match features::ci_runs::report_eval_jobs(
                &self.state.database,
                worker.id,
                eval_job_id,
                lease_id,
                head_tree.as_ref(),
                &new_jobs,
            )
            .await
            .map_err(|error| crate::grpc::retried_database_status(&error))?
            {
                database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { jobs, .. }
                | database::queries::ci_runs::ReportEvalJobsOutcome::AlreadyReported {
                    jobs, ..
                } => Ok(tonic::Response::new(crate::proto::ReportEvalJobsResponse {
                    jobs: jobs.iter().map(proto_job).collect(),
                })),
                database::queries::ci_runs::ReportEvalJobsOutcome::StaleLease => {
                    Err(tonic::Status::failed_precondition("stale or inactive eval job lease"))
                },
                database::queries::ci_runs::ReportEvalJobsOutcome::NotEvalJob => {
                    Err(tonic::Status::failed_precondition("target job is not a nix_eval job"))
                },
                database::queries::ci_runs::ReportEvalJobsOutcome::InvalidDag => Err(
                    tonic::Status::invalid_argument("reported jobs form an invalid or cyclic DAG"),
                ),
                database::queries::ci_runs::ReportEvalJobsOutcome::DifferentJobs(difference) => {
                    Err(tonic::Status::invalid_argument(format!(
                        "reported jobs differ from those that the run already has: {difference}"
                    )))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn complete_job(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CompleteJobRequest>,
    ) -> Result<tonic::Response<crate::proto::CompleteJobResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let request = request.into_inner();
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let span = tracing::info_span!(
            "complete_job",
            worker_id = *worker.id,
            job_id = *job_id,
            run_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        async move {
            let lease_id = database::types::LeaseId::try_from(request.lease_id)
                .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
            let parse_summary = |summary: Option<String>| -> Result<_, tonic::Status> {
                summary.map(database::types::SummaryMarkdown::try_from).transpose().map_err(
                    |error| tonic::Status::invalid_argument(format!("summary_markdown: {error}")),
                )
            };
            let completion = match request.outcome {
                crate::grpc::whole::public::complete_job_request::Outcome::Succeeded(succeeded) => {
                    database::queries::ci_runs::JobCompletion::Succeeded {
                        summary_markdown: parse_summary(succeeded.summary_markdown)?,
                    }
                },
                crate::grpc::whole::public::complete_job_request::Outcome::Failed(failed) => {
                    let exit_code = match failed.exit_code {
                        None => None,
                        Some(0) => {
                            return Err(tonic::Status::invalid_argument(
                                "failed job exit_code must be non-zero",
                            ));
                        },
                        Some(code) => std::num::NonZeroI32::new(code),
                    };
                    database::queries::ci_runs::JobCompletion::Failed {
                        exit_code,
                        summary_markdown: parse_summary(failed.summary_markdown)?,
                    }
                },
                crate::grpc::whole::public::complete_job_request::Outcome::Cancelled(cancelled) => {
                    database::queries::ci_runs::JobCompletion::Cancelled {
                        summary_markdown: parse_summary(cancelled.summary_markdown)?,
                    }
                },
                crate::grpc::whole::public::complete_job_request::Outcome::TimedOut(timed_out) => {
                    database::queries::ci_runs::JobCompletion::TimedOut {
                        summary_markdown: parse_summary(timed_out.summary_markdown)?,
                    }
                },
                crate::grpc::whole::public::complete_job_request::Outcome::InfraFailed(
                    infra_failed,
                ) => {
                    let network_failure = infra_failed.network_failure;
                    if network_failure && infra_failed.out_of_memory {
                        return Err(tonic::Status::invalid_argument(
                            "a failure has one cause: network_failure or out_of_memory",
                        ));
                    }
                    match parse_summary(infra_failed.summary_markdown)? {
                        Some(summary_markdown) if network_failure => {
                            database::queries::ci_runs::JobCompletion::NetworkFailed {
                                summary_markdown,
                            }
                        },
                        None if network_failure => {
                            return Err(tonic::Status::invalid_argument(
                                "a network failure needs a summary_markdown",
                            ));
                        },
                        summary_markdown if infra_failed.out_of_memory => {
                            database::queries::ci_runs::JobCompletion::OutOfMemory {
                                summary_markdown,
                            }
                        },
                        summary_markdown => {
                            database::queries::ci_runs::JobCompletion::InfraFailed {
                                summary_markdown,
                            }
                        },
                    }
                },
                crate::grpc::whole::public::complete_job_request::Outcome::Incomplete(input) => {
                    database::queries::ci_runs::JobCompletion::Incomplete {
                        summary_markdown: parse_summary(input.summary_markdown)?,
                    }
                },
                crate::grpc::whole::public::complete_job_request::Outcome::Crashed(crashed) => {
                    database::queries::ci_runs::JobCompletion::Crashed {
                        exit_code: crashed.exit_code,
                        summary_markdown: parse_summary(crashed.summary_markdown)?,
                    }
                },
            };
            let summary_json = request
                .summary_json
                .as_deref()
                .map(|raw| {
                    if raw.len() > database::types::ci::JOB_SPEC_JSON_BYTES_MAX {
                        return Err(tonic::Status::invalid_argument(
                            "summary_json exceeds size limit",
                        ));
                    }
                    let parsed: serde_json::Value = serde_json::from_str(raw).map_err(|error| {
                        tonic::Status::invalid_argument(format!("summary_json: {error}"))
                    })?;
                    if !parsed.is_object() {
                        return Err(tonic::Status::invalid_argument(
                            "summary_json must be a JSON object",
                        ));
                    }
                    Ok(parsed)
                })
                .transpose()?;
            let root_flake_has_x86_64_linux_checks =
                request.stats.as_ref().and_then(|stats| stats.root_flake_has_x86_64_linux_checks);
            let stats = request.stats.map(parse_worker_stats).transpose()?;
            match features::ci_runs::complete_job_with_summary(
                &self.state.database,
                worker.id,
                job_id,
                lease_id,
                &completion,
                summary_json.as_ref(),
                stats.as_ref(),
                root_flake_has_x86_64_linux_checks,
            )
            .await
            .map_err(|error| crate::grpc::retried_database_status(&error))?
            {
                database::queries::ci_runs::CompleteJobOutcome::Completed { job, run, .. }
                | database::queries::ci_runs::CompleteJobOutcome::Requeued { job, run, .. }
                | database::queries::ci_runs::CompleteJobOutcome::PartialRecorded { job, run } => {
                    if matches!(
                        completion,
                        database::queries::ci_runs::JobCompletion::OutOfMemory { .. }
                    ) {
                        features::metrics::record_job_out_of_memory(&worker.name, &job.name);
                    }
                    if job.lifecycle.is_terminal() {
                        self.timings.job_finished(job.id, job.attempt);
                    }
                    Ok(tonic::Response::new(crate::proto::CompleteJobResponse {
                        job: Some(proto_job(&job)),
                        run: Some(proto_run(&run)),
                    }))
                },
                database::queries::ci_runs::CompleteJobOutcome::StaleLease => {
                    Err(tonic::Status::failed_precondition("stale or inactive job lease"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn report_run_flake_checks(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ReportRunFlakeChecksRequest>,
    ) -> Result<tonic::Response<crate::proto::ReportRunFlakeChecksResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let request = request.into_inner();
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let lease_id = database::types::LeaseId::try_from(request.lease_id)
            .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
        let observed = request.root_flake_has_x86_64_linux_checks.ok_or_else(|| {
            tonic::Status::invalid_argument("root_flake_has_x86_64_linux_checks is required")
        })?;
        let outcome = features::ci_runs::report_run_flake_checks(
            &self.state.database,
            worker.id,
            job_id,
            lease_id,
            observed,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        let updated =
            matches!(outcome, database::queries::ci_runs::ReportRunFlakeChecksOutcome::Updated);
        Ok(tonic::Response::new(crate::proto::ReportRunFlakeChecksResponse { updated }))
    }

    async fn query_missing_paths(
        &self,
        request: tonic::Request<crate::grpc::whole::public::QueryMissingPathsRequest>,
    ) -> Result<tonic::Response<crate::proto::QueryMissingPathsResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::database_status,
        )
        .await?;
        if self.state.nar_writer.is_none() {
            return Err(tonic::Status::failed_precondition(
                "binary cache storage is not configured on this server",
            ));
        }
        let request = request.into_inner();
        let lease_id = database::types::LeaseId::try_from(request.lease_id)
            .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
        let cache_name = database::types::nix_cache::NixCacheName::parse(request.cache)
            .map_err(|error| tonic::Status::invalid_argument(format!("cache: {error}")))?;
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        if request.store_paths.len() > features::nix_cache::QUERY_MISSING_PATHS_PER_REQUEST_MAX {
            return Err(tonic::Status::invalid_argument(format!(
                "store_paths must contain at most {} entries",
                features::nix_cache::QUERY_MISSING_PATHS_PER_REQUEST_MAX
            )));
        }
        let mut store_paths = Vec::with_capacity(request.store_paths.len());
        for raw_path in request.store_paths {
            let parsed =
                database::types::nix_cache::NixStorePath::parse(raw_path).map_err(|error| {
                    tonic::Status::invalid_argument(format!("store_paths: {error}"))
                })?;
            store_paths.push(parsed);
        }
        match features::nix_cache::query_missing_paths_for_job(
            &self.state.database,
            &self.state.cache_upload_limiter,
            worker.id,
            job_id,
            lease_id,
            &cache_name,
            store_paths,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::nix_cache::QueryMissingPathsOutcome::Missing {
                missing_store_paths, ..
            } => Ok(tonic::Response::new(crate::proto::QueryMissingPathsResponse {
                missing_store_paths: missing_store_paths
                    .into_iter()
                    .map(database::types::nix_cache::NixStorePath::into_string)
                    .collect(),
            })),
            features::nix_cache::QueryMissingPathsOutcome::JobNotFound => {
                Err(tonic::Status::not_found("job not found"))
            },
            features::nix_cache::QueryMissingPathsOutcome::NotAllowed(reason) => {
                Err(tonic::Status::permission_denied(reason))
            },
            features::nix_cache::QueryMissingPathsOutcome::LimitExceeded(error) => {
                Err(tonic::Status::resource_exhausted(error.to_string()))
            },
        }
    }

    async fn upload_nar(
        &self,
        request: tonic::Request<crate::grpc::whole::WholeStream<crate::proto::UploadNarRequest>>,
    ) -> Result<tonic::Response<crate::proto::UploadNarResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::database_status,
        )
        .await?;
        let Some(nar_writer) = self.state.nar_writer.as_ref().map(std::sync::Arc::clone) else {
            return Err(tonic::Status::failed_precondition(
                "binary cache storage is not configured on this server",
            ));
        };
        let mut stream = request.into_inner();
        let first_message = tokio::select! {
            biased;
            () = self.stop.closed() => {
                return Err(tonic::Status::unavailable("server is shutting down"));
            },
            timed = tokio::time::timeout(
                features::nix_cache::UPLOAD_NAR_CHUNK_TIMEOUT,
                stream.message(),
            ) => {
                timed.map_err(|_| {
                    tonic::Status::deadline_exceeded("timed out waiting for upload metadata")
                })??
            },
        };
        let Some(crate::grpc::whole::public::UploadNarRequest {
            payload: crate::grpc::whole::public::upload_nar_request::Payload::Metadata(meta),
        }) = first_message
        else {
            return Err(tonic::Status::invalid_argument(
                "upload_nar stream must start with metadata",
            ));
        };

        let lease_id = database::types::LeaseId::try_from(meta.lease_id)
            .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
        let cache_name = database::types::nix_cache::NixCacheName::parse(meta.cache)
            .map_err(|error| tonic::Status::invalid_argument(format!("cache: {error}")))?;
        let job_id = database::types::JobId::try_from(meta.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let declared = crate::grpc::nar_upload::declared_nar(
            meta.store_path,
            meta.nar_sha256,
            meta.nar_size,
            meta.file_sha256,
            meta.file_size,
            &meta.compression,
            meta.references,
        )?;
        let deriver = meta
            .deriver
            .as_deref()
            .map(database::types::nix_cache::NixDeriverName::from_store_path_or_basename)
            .transpose()
            .map_err(|error| tonic::Status::invalid_argument(format!("deriver: {error}")))?;
        let signatures = database::types::nix_cache::NixSignatures::parse(meta.signatures)
            .map_err(|error| tonic::Status::invalid_argument(format!("signatures: {error}")))?;
        let ca = meta
            .ca
            .as_deref()
            .map(database::types::nix_cache::NixCa::parse)
            .transpose()
            .map_err(|error| tonic::Status::invalid_argument(format!("ca: {error}")))?;

        let (run_id, existing_cache_id) = match features::nix_cache::authorize_upload_for_job(
            &self.state.database,
            &self.state.cache_upload_limiter,
            worker.id,
            job_id,
            lease_id,
            &cache_name,
            &declared.store_path.store_hash(),
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::nix_cache::AuthorizeUploadOutcome::Authorized { run_id, cache_id } => {
                (run_id, cache_id)
            },
            features::nix_cache::AuthorizeUploadOutcome::AlreadyPresent { .. } => {
                return Ok(tonic::Response::new(crate::proto::UploadNarResponse {
                    outcome: Some(crate::proto::upload_nar_response::Outcome::AlreadyPresent(())),
                    bytes_received: 0,
                }));
            },
            features::nix_cache::AuthorizeUploadOutcome::LimitExceeded(error) => {
                return Err(tonic::Status::resource_exhausted(error.to_string()));
            },
            features::nix_cache::AuthorizeUploadOutcome::JobNotFound => {
                return Err(tonic::Status::not_found("job not found"));
            },
            features::nix_cache::AuthorizeUploadOutcome::NotAllowed(reason) => {
                return Err(tonic::Status::permission_denied(reason));
            },
        };

        let reservation = self
            .state
            .cache_upload_limiter
            .reserve_upload(run_id, declared.file_bytes)
            .map_err(|error| tonic::Status::resource_exhausted(error.to_string()))?;

        let received =
            crate::grpc::nar_upload::receive(&mut stream, nar_writer, &declared, &self.stop)
                .await?;

        let record_input = features::nix_cache::RecordUploadedNarinfoInput {
            worker_id: worker.id,
            job_id,
            lease_id,
            cache_name,
            existing_cache_id,
            store_path: declared.store_path,
            nar_sha256: declared.nar.nar_sha256,
            nar_size: declared.nar.nar_size,
            file_sha256: received.staged.file_sha256,
            file_size: received.staged.file_size,
            compression: declared.nar.compression,
            deriver,
            references_basenames: declared.references,
            signatures,
            ca,
        };
        let response = match features::nix_cache::record_uploaded_narinfo(
            &self.state.database,
            self.state.cipher.as_ref(),
            record_input,
        )
        .await
        {
            Ok(features::nix_cache::RecordUploadedNarinfoOutcome::Inserted) => {
                reservation.commit();
                Ok(tonic::Response::new(crate::proto::UploadNarResponse {
                    outcome: Some(crate::proto::upload_nar_response::Outcome::Created(())),
                    bytes_received: received.bytes,
                }))
            },
            Ok(features::nix_cache::RecordUploadedNarinfoOutcome::AlreadyPresent) => {
                reservation.commit();
                Ok(tonic::Response::new(crate::proto::UploadNarResponse {
                    outcome: Some(crate::proto::upload_nar_response::Outcome::AlreadyPresent(())),
                    bytes_received: received.bytes,
                }))
            },
            Ok(features::nix_cache::RecordUploadedNarinfoOutcome::NarMetadataMismatch) => {
                tracing::error!("existing NAR record disagrees with uploaded compressed file");
                Err(tonic::Status::internal("existing NAR metadata mismatch"))
            },
            Ok(features::nix_cache::RecordUploadedNarinfoOutcome::JobNotFound) => {
                Err(tonic::Status::not_found("job not found"))
            },
            Ok(features::nix_cache::RecordUploadedNarinfoOutcome::NotAllowed(reason)) => {
                Err(tonic::Status::permission_denied(reason))
            },
            Err(features::nix_cache::Error::Database(error)) => {
                Err(crate::grpc::database_status(&error))
            },
            Err(error) => {
                tracing::error!(%error, "failed to record uploaded narinfo");
                Err(tonic::Status::internal("failed to record uploaded narinfo"))
            },
        }?;
        received.record_metrics();
        Ok(response)
    }

    async fn upload_job_artifact(
        &self,
        request: tonic::Request<
            crate::grpc::whole::WholeStream<crate::proto::UploadJobArtifactRequest>,
        >,
    ) -> Result<tonic::Response<crate::proto::UploadJobArtifactResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let deadline = tokio::time::Instant::now() + UPLOAD_ARTIFACT_TIMEOUT;
        let mut stream = request.into_inner();
        let mut stopped = std::pin::pin!(self.stop.closed());
        let first_message = next_artifact_message(&mut stream, stopped.as_mut(), deadline).await?;
        let Some(crate::grpc::whole::public::UploadJobArtifactRequest {
            payload:
                crate::grpc::whole::public::upload_job_artifact_request::Payload::Metadata(meta),
        }) = first_message
        else {
            return Err(tonic::Status::invalid_argument(
                "upload_job_artifact stream must start with metadata",
            ));
        };

        let job_id = database::types::JobId::try_from(meta.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let lease_id = database::types::LeaseId::try_from(meta.lease_id)
            .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
        let kind = match meta.kind.kind {
            crate::grpc::whole::public::artifact_kind_input::Kind::Crash(()) => {
                database::types::ArtifactKind::Crash
            },
            crate::grpc::whole::public::artifact_kind_input::Kind::CorpusSummary(()) => {
                database::types::ArtifactKind::CorpusSummary
            },
            crate::grpc::whole::public::artifact_kind_input::Kind::MutationReport(()) => {
                database::types::ArtifactKind::MutationReport
            },
            crate::grpc::whole::public::artifact_kind_input::Kind::JunitReport(()) => {
                database::types::ArtifactKind::JunitReport
            },
            crate::grpc::whole::public::artifact_kind_input::Kind::StepArtifact(()) => {
                database::types::ArtifactKind::StepArtifact
            },
        };
        if kind == database::types::ArtifactKind::StepArtifact && !meta.has_payload {
            return Err(tonic::Status::invalid_argument("a step artifact must have a payload"));
        }
        let relative_path = meta
            .relative_path
            .parse::<database::types::ArtifactRelativePath>()
            .map_err(|error| tonic::Status::invalid_argument(format!("relative_path: {error}")))?;
        let size_bytes_i64 = i64::try_from(meta.size_bytes)
            .map_err(|_| tonic::Status::invalid_argument("size_bytes overflows i64"))?;
        let size_bytes = database::types::NonNegativeBigint::try_from(size_bytes_i64)
            .map_err(|_| tonic::Status::invalid_argument("size_bytes must be non-negative"))?;
        let sha256 = database::types::Sha256Digest::try_from(meta.sha256)
            .map_err(|_| tonic::Status::invalid_argument("sha256 must be exactly 32 bytes"))?;
        if meta.metadata_json.len() > database::types::ci::JOB_SPEC_JSON_BYTES_MAX {
            return Err(tonic::Status::invalid_argument("metadata_json exceeds size limit"));
        }
        let metadata_json: serde_json::Value = serde_json::from_str(&meta.metadata_json)
            .map_err(|error| tonic::Status::invalid_argument(format!("metadata_json: {error}")))?;
        if !metadata_json.is_object() {
            return Err(tonic::Status::invalid_argument("metadata_json must be a JSON object"));
        }

        let payload = if meta.has_payload {
            let max_bytes = u64::try_from(features::runs::artifact_payload_bytes_max(kind))
                .unwrap_or_else(|_| unreachable!("artifact payload max fits in u64"));
            if meta.size_bytes > max_bytes {
                return Err(tonic::Status::resource_exhausted(format!(
                    "artifact payload exceeds maximum of {max_bytes} bytes"
                )));
            }
            let expected_len = usize::try_from(meta.size_bytes)
                .unwrap_or_else(|_| unreachable!("bounded size_bytes fits in usize"));
            let mut buffer =
                Vec::with_capacity(expected_len.min(features::runs::ARTIFACT_CHUNK_BYTES_MAX));
            let mut finished = false;
            for chunks_received in 0..=UPLOAD_ARTIFACT_CHUNKS_MAX {
                let next_message =
                    next_artifact_message(&mut stream, stopped.as_mut(), deadline).await?;
                let Some(message) = next_message else {
                    finished = true;
                    break;
                };
                if chunks_received >= UPLOAD_ARTIFACT_CHUNKS_MAX {
                    return Err(tonic::Status::resource_exhausted(
                        "upload_job_artifact exceeded maximum chunk count",
                    ));
                }
                let crate::grpc::whole::public::upload_job_artifact_request::Payload::Chunk(chunk) =
                    message.payload
                else {
                    return Err(tonic::Status::invalid_argument(
                        "upload_job_artifact metadata must only appear once",
                    ));
                };
                if chunk.is_empty() || chunk.len() > features::runs::ARTIFACT_CHUNK_BYTES_MAX {
                    return Err(tonic::Status::invalid_argument(format!(
                        "upload_job_artifact chunk size must be in 1..={}",
                        features::runs::ARTIFACT_CHUNK_BYTES_MAX,
                    )));
                }
                if buffer.len().saturating_add(chunk.len()) > expected_len {
                    return Err(tonic::Status::invalid_argument(
                        "uploaded artifact bytes exceed declared size_bytes",
                    ));
                }
                buffer.extend_from_slice(&chunk);
            }
            if !finished {
                return Err(tonic::Status::resource_exhausted(
                    "upload_job_artifact exceeded maximum chunk count",
                ));
            }
            if buffer.len() != expected_len {
                return Err(tonic::Status::invalid_argument(format!(
                    "uploaded {} bytes, expected size_bytes {}",
                    buffer.len(),
                    expected_len,
                )));
            }
            Some(buffer)
        } else {
            let trailing = next_artifact_message(&mut stream, stopped.as_mut(), deadline).await?;
            if trailing.is_some() {
                return Err(tonic::Status::invalid_argument(
                    "upload_job_artifact with has_payload=false must not send chunks",
                ));
            }
            None
        };

        let input = database::queries::runs::NewJobArtifact {
            job_id,
            kind,
            relative_path,
            size_bytes,
            sha256,
            metadata_json,
        };
        match features::runs::record_job_artifact_for_lease(
            &self.state.database,
            worker.id,
            lease_id,
            input,
            payload,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::runs::UploadJobArtifactOutcome::Created(row) => {
                Ok(tonic::Response::new(crate::proto::UploadJobArtifactResponse {
                    artifact_public_id: row.public_id.to_string(),
                    outcome: Some(crate::proto::upload_job_artifact_response::Outcome::Created(())),
                }))
            },
            features::runs::UploadJobArtifactOutcome::AlreadyPresent(row) => {
                Ok(tonic::Response::new(crate::proto::UploadJobArtifactResponse {
                    artifact_public_id: row.public_id.to_string(),
                    outcome: Some(
                        crate::proto::upload_job_artifact_response::Outcome::AlreadyPresent(()),
                    ),
                }))
            },
            features::runs::UploadJobArtifactOutcome::StaleLease => {
                Err(tonic::Status::failed_precondition("stale or inactive job lease"))
            },
            features::runs::UploadJobArtifactOutcome::Conflict => Err(
                tonic::Status::already_exists("artifact path already recorded with different data"),
            ),
            features::runs::UploadJobArtifactOutcome::TooManyArtifacts => {
                Err(tonic::Status::resource_exhausted("job artifact count exceeds limit"))
            },
            features::runs::UploadJobArtifactOutcome::OutsideLeasedAttempt => {
                Err(tonic::Status::invalid_argument(
                    "a step artifact path must start with step-artifacts/attempt-<attempt>/",
                ))
            },
            features::runs::UploadJobArtifactOutcome::PayloadTooLarge => {
                Err(tonic::Status::resource_exhausted("artifact payload exceeds size limit"))
            },
            features::runs::UploadJobArtifactOutcome::SizeMismatch => {
                Err(tonic::Status::invalid_argument("artifact payload size mismatch"))
            },
            features::runs::UploadJobArtifactOutcome::DigestMismatch => {
                Err(tonic::Status::invalid_argument("artifact payload SHA-256 mismatch"))
            },
        }
    }

    async fn list_upstream_artifacts(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListUpstreamArtifactsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListUpstreamArtifactsResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let req = request.into_inner();
        let job_id = database::types::JobId::try_from(req.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let lease_id = database::types::LeaseId::try_from(req.lease_id)
            .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
        let upstream_job_name =
            database::types::JobName::try_from(req.upstream_job_name).map_err(|error| {
                tonic::Status::invalid_argument(format!("upstream_job_name: {error}"))
            })?;
        match features::runs::list_upstream_step_artifacts_for_lease(
            &self.state.database,
            worker.id,
            lease_id,
            job_id,
            upstream_job_name,
        )
        .await
        .map_err(|error| crate::grpc::retried_database_status(&error))?
        {
            features::runs::ListUpstreamStepArtifactsOutcome::Listed { job_name, artifacts } => {
                let job_name_str = job_name.as_str();
                Ok(tonic::Response::new(crate::proto::ListUpstreamArtifactsResponse {
                    artifacts: artifacts
                        .iter()
                        .map(|row| proto_upstream_artifact(job_name_str, row))
                        .collect(),
                }))
            },
            features::runs::ListUpstreamStepArtifactsOutcome::StaleLease => {
                Err(tonic::Status::failed_precondition("stale or inactive job lease"))
            },
            features::runs::ListUpstreamStepArtifactsOutcome::NotInDependsOn => {
                Err(tonic::Status::permission_denied(
                    "upstream job is not declared in this job's dependencies",
                ))
            },
            features::runs::ListUpstreamStepArtifactsOutcome::UpstreamJobNotFound => {
                Err(tonic::Status::not_found("upstream job not found in run"))
            },
        }
    }

    async fn get_upstream_artifact(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetUpstreamArtifactRequest>,
    ) -> Result<tonic::Response<Self::GetUpstreamArtifactStream>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let req = request.into_inner();
        let job_id = database::types::JobId::try_from(req.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let lease_id = database::types::LeaseId::try_from(req.lease_id)
            .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
        let artifact_public_id = req
            .artifact_uuid
            .parse::<database::types::Uuidv7>()
            .map_err(|error| tonic::Status::invalid_argument(format!("artifact_uuid: {error}")))?;
        match features::runs::get_upstream_step_artifact_payload_for_lease(
            &self.state.database,
            worker.id,
            lease_id,
            job_id,
            artifact_public_id,
        )
        .await
        .map_err(|error| crate::grpc::retried_database_status(&error))?
        {
            features::runs::GetUpstreamStepArtifactPayloadOutcome::Found {
                job_name,
                artifact,
                payload: Some(payload),
            } => Ok(tonic::Response::new(UpstreamArtifactPayloadStream {
                artifact: Some(proto_upstream_artifact(job_name.as_str(), &artifact)),
                payload,
                offset: 0,
            })),
            features::runs::GetUpstreamStepArtifactPayloadOutcome::Found {
                payload: None, ..
            } => Err(tonic::Status::not_found("artifact payload is not stored")),
            features::runs::GetUpstreamStepArtifactPayloadOutcome::StaleLease => {
                Err(tonic::Status::failed_precondition("stale or inactive job lease"))
            },
            features::runs::GetUpstreamStepArtifactPayloadOutcome::NotFound => {
                Err(tonic::Status::not_found("upstream step artifact not found"))
            },
        }
    }

    async fn get_flake_input(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetFlakeInputRequest>,
    ) -> Result<tonic::Response<Self::GetFlakeInputStream>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let request = request.into_inner();
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let lease_id = database::types::LeaseId::try_from(request.lease_id)
            .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
        let store_path = database::types::nix_cache::NixStorePath::parse(request.store_path)
            .map_err(|error| tonic::Status::invalid_argument(format!("store_path: {error}")))?;
        let Some(reader) = self.state.nar_reader.as_ref() else {
            return Err(tonic::Status::not_found("this server stores no Nix paths"));
        };
        let outcome = features::nix_cache::open_flake_input_for_deploy(
            &self.state.database,
            &**reader,
            worker.id,
            job_id,
            lease_id,
            store_path,
        )
        .await
        .map_err(|error| match error {
            features::nix_cache::Error::Database(error) => {
                crate::grpc::retried_database_status(&error)
            },
            error => {
                tracing::error!(%error, "could not open a flake input");
                tonic::Status::internal("could not open the flake input")
            },
        })?;
        match outcome {
            features::nix_cache::FlakeInputOutcome::Found {
                nar_size,
                file_size,
                chunks,
                guard,
            } => Ok(tonic::Response::new(FlakeInputStream {
                nar: Some(crate::proto::FlakeInputNar { nar_size, file_size }),
                chunks,
                _guard: guard,
            })),
            features::nix_cache::FlakeInputOutcome::NotFound => {
                Err(tonic::Status::not_found("the cache has no such flake input"))
            },
            features::nix_cache::FlakeInputOutcome::StaleLease => {
                Err(tonic::Status::failed_precondition("stale or inactive job lease"))
            },
            features::nix_cache::FlakeInputOutcome::NotADeploy => Err(
                tonic::Status::permission_denied("only a step with secrets gets its flake inputs"),
            ),
        }
    }

    async fn upsert_run_annotations(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpsertRunAnnotationsRequest>,
    ) -> Result<tonic::Response<crate::proto::UpsertRunAnnotationsResponse>, tonic::Status> {
        let worker = authenticate_worker(
            &self.state.database,
            request.metadata(),
            crate::grpc::retried_database_status,
        )
        .await?;
        let request = request.into_inner();
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let lease_id = database::types::LeaseId::try_from(request.lease_id)
            .map_err(|_| tonic::Status::invalid_argument("lease_id must be positive"))?;
        if request.annotations.len()
            > usize::from(database::queries::ci_runs::RUN_ANNOTATIONS_PER_JOB_MAX)
        {
            return Err(tonic::Status::invalid_argument(format!(
                "annotations exceeds maximum of {} per request",
                database::queries::ci_runs::RUN_ANNOTATIONS_PER_JOB_MAX,
            )));
        }
        let mut inputs = Vec::with_capacity(request.annotations.len());
        for (index, item) in request.annotations.into_iter().enumerate() {
            let context =
                database::types::AnnotationContext::try_from(item.context).map_err(|error| {
                    tonic::Status::invalid_argument(format!(
                        "annotations[{index}].context: {error}"
                    ))
                })?;
            let style = parse_annotation_style(item.style).ok_or_else(|| {
                tonic::Status::invalid_argument(format!(
                    "annotations[{index}].style: must be info, success, warning, or error"
                ))
            })?;
            let markdown =
                database::types::AnnotationMarkdown::try_from(item.markdown).map_err(|error| {
                    tonic::Status::invalid_argument(format!(
                        "annotations[{index}].markdown: {error}"
                    ))
                })?;
            inputs.push(database::queries::ci_runs::UpsertRunAnnotationInput {
                context,
                style,
                markdown,
            });
        }
        match features::ci_runs::upsert_run_annotations(
            &self.state.database,
            worker.id,
            job_id,
            lease_id,
            inputs,
        )
        .await
        .map_err(|error| crate::grpc::retried_database_status(&error))?
        {
            database::queries::ci_runs::UpsertRunAnnotationsOutcome::Stored(stored) => {
                Ok(tonic::Response::new(crate::proto::UpsertRunAnnotationsResponse {
                    annotations: stored.iter().map(proto_run_annotation).collect(),
                }))
            },
            database::queries::ci_runs::UpsertRunAnnotationsOutcome::StaleLease => {
                Err(tonic::Status::failed_precondition("stale or inactive job lease"))
            },
            database::queries::ci_runs::UpsertRunAnnotationsOutcome::LimitExceeded => {
                Err(tonic::Status::resource_exhausted(
                    "job or run annotation count or byte limit exceeded",
                ))
            },
        }
    }
}

async fn next_artifact_message<F: Future<Output = ()>>(
    stream: &mut crate::grpc::whole::WholeStream<crate::proto::UploadJobArtifactRequest>,
    stopped: std::pin::Pin<&mut F>,
    deadline: tokio::time::Instant,
) -> Result<Option<crate::grpc::whole::public::UploadJobArtifactRequest>, tonic::Status> {
    tokio::select! {
        biased;
        () = stopped => Err(tonic::Status::unavailable("server is shutting down")),
        timed = tokio::time::timeout_at(deadline, stream.message()) => {
            timed.map_err(|_| tonic::Status::deadline_exceeded("artifact upload timed out"))?
        },
    }
}

fn parse_annotation_style(
    raw: crate::proto::AnnotationStyle,
) -> Option<database::types::AnnotationStyle> {
    match raw {
        crate::proto::AnnotationStyle::Info => Some(database::types::AnnotationStyle::Info),
        crate::proto::AnnotationStyle::Success => Some(database::types::AnnotationStyle::Success),
        crate::proto::AnnotationStyle::Warning => Some(database::types::AnnotationStyle::Warning),
        crate::proto::AnnotationStyle::Error => Some(database::types::AnnotationStyle::Error),
        crate::proto::AnnotationStyle::Unspecified => None,
    }
}

fn proto_annotation_style(style: database::types::AnnotationStyle) -> i32 {
    match style {
        database::types::AnnotationStyle::Info => crate::proto::AnnotationStyle::Info.into(),
        database::types::AnnotationStyle::Success => crate::proto::AnnotationStyle::Success.into(),
        database::types::AnnotationStyle::Warning => crate::proto::AnnotationStyle::Warning.into(),
        database::types::AnnotationStyle::Error => crate::proto::AnnotationStyle::Error.into(),
    }
}

fn proto_run_annotation(
    annotation: &database::queries::ci_runs::RunAnnotationRecord,
) -> crate::proto::RunAnnotation {
    crate::proto::RunAnnotation {
        id: *annotation.id,
        run_id: *annotation.run_id,
        job_id: *annotation.job_id,
        context: annotation.context.as_str().to_owned(),
        style: proto_annotation_style(annotation.style),
        markdown: annotation.markdown.as_str().to_owned(),
        created_at: Some(crate::grpc::timestamp(annotation.created_at)),
        updated_at: Some(crate::grpc::timestamp(annotation.updated_at)),
    }
}

fn proto_upstream_artifact(
    job_name: &str,
    row: &database::queries::runs::JobArtifactRow,
) -> crate::proto::UpstreamJobArtifact {
    let size_bytes = u64::try_from(*row.size_bytes)
        .unwrap_or_else(|_| unreachable!("NonNegativeBigint fits in u64"));
    crate::proto::UpstreamJobArtifact {
        public_id: row.public_id.to_string(),
        job_name: job_name.to_owned(),
        relative_path: row.relative_path.clone().into_string(),
        size_bytes,
        sha256: row.sha256.as_bytes().to_vec(),
        metadata_json: row.metadata_json.to_string(),
    }
}

pub(crate) struct UpstreamArtifactPayloadStream {
    artifact: Option<crate::proto::UpstreamJobArtifact>,
    payload: Vec<u8>,
    offset: usize,
}

impl tonic::codegen::tokio_stream::Stream for UpstreamArtifactPayloadStream {
    type Item = Result<crate::proto::GetUpstreamArtifactResponse, tonic::Status>;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if let Some(artifact) = this.artifact.take() {
            return std::task::Poll::Ready(Some(Ok(crate::proto::GetUpstreamArtifactResponse {
                payload: Some(crate::proto::get_upstream_artifact_response::Payload::Artifact(
                    artifact,
                )),
            })));
        }
        if this.offset >= this.payload.len() {
            return std::task::Poll::Ready(None);
        }
        let end = this
            .offset
            .saturating_add(features::runs::ARTIFACT_CHUNK_BYTES_MAX)
            .min(this.payload.len());
        let chunk = this.payload[this.offset..end].to_vec();
        this.offset = end;
        std::task::Poll::Ready(Some(Ok(crate::proto::GetUpstreamArtifactResponse {
            payload: Some(crate::proto::get_upstream_artifact_response::Payload::Chunk(chunk)),
        })))
    }
}

pub(crate) struct FlakeInputStream {
    nar: Option<crate::proto::FlakeInputNar>,
    chunks: tokio::sync::mpsc::Receiver<Result<Vec<u8>, std::io::Error>>,
    _guard: features::nix_cache::StoreGuard,
}

impl tonic::codegen::tokio_stream::Stream for FlakeInputStream {
    type Item = Result<crate::proto::GetFlakeInputResponse, tonic::Status>;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let this = self.get_mut();
        let payload = if let Some(nar) = this.nar.take() {
            crate::proto::get_flake_input_response::Payload::Nar(nar)
        } else {
            match std::task::ready!(this.chunks.poll_recv(cx)) {
                None => return std::task::Poll::Ready(None),
                Some(Ok(chunk)) => crate::proto::get_flake_input_response::Payload::Chunk(chunk),
                Some(Err(error)) => {
                    tracing::error!(%error, "could not read a flake input");
                    return std::task::Poll::Ready(Some(Err(tonic::Status::internal(
                        "could not read the flake input",
                    ))));
                },
            }
        };
        std::task::Poll::Ready(Some(Ok(crate::proto::GetFlakeInputResponse {
            payload: Some(payload),
        })))
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::ControlService for ControlGrpc {
    const CREATE_PAIRING_TOKEN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_WORKERS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_CACHE_MACHINES_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const UPDATE_WORKER_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const REVOKE_WORKER_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_PROJECTS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_UNDECLARED_REPOS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const UPSERT_PROJECT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const UPSERT_PROJECT_SECRET_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const SAVE_PROJECT_SECRET_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_PROJECT_SECRETS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const DELETE_PROJECT_SECRET_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_NOTIFY_CHANNELS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const CREATE_NOTIFY_CHANNEL_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const UPDATE_NOTIFY_CHANNEL_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const DELETE_NOTIFY_CHANNEL_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const TEST_NOTIFY_CHANNEL_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const LIST_RUNS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_RUN_ANNOTATIONS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const TRIGGER_RUN_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const GET_DISPATCH_INPUTS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const CANCEL_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const RERUN_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const RERUN_JOB_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const WATCH_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const STREAM_JOB_LOGS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_JOB_TEST_TIMINGS_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const GET_PROJECT_PERFORMANCE_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_FAILURE_TREND_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_INSIGHTS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const CREATE_INSIGHT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const SWEEP_INSIGHTS_TRANSACTIONS: database::Budget =
        database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX);
    const HANDOFF_INSIGHT_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const DISMISS_INSIGHT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_WEBHOOK_DELIVERIES_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_WEBHOOK_DELIVERY_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const REPLAY_WEBHOOK_DELIVERY_TRANSACTIONS: database::Budget = database::Budget::of(1);

    type WatchRunStream = ChannelStream<crate::proto::WatchRunResponse>;
    type StreamJobLogsStream = ChannelStream<crate::proto::StreamJobLogsResponse>;

    async fn create_pairing_token(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CreatePairingTokenRequest>,
    ) -> Result<tonic::Response<crate::proto::CreatePairingTokenResponse>, tonic::Status> {
        let request = request.into_inner();
        let labels = database::types::ci::Labels::parse(request.labels)
            .map_err(|error| tonic::Status::invalid_argument(format!("labels: {error}")))?;
        let machine_name =
            request.machine_name.map(database::types::WorkerName::try_from).transpose().map_err(
                |error| tonic::Status::invalid_argument(format!("machine_name: {error}")),
            )?;
        let duration = match request.ttl {
            None => features::ci_workers::PAIRING_TOKEN_TTL_DEFAULT,
            Some(duration) => parse_duration(duration, "ttl")?,
        };
        let ttl = database::queries::ci_workers::PairingTokenTtl::try_new(duration)
            .map_err(|error| tonic::Status::invalid_argument(format!("ttl: {error}")))?;
        let code_rule = parse_code_rule(request.code_rule)?.unwrap_or_default();
        let issued = features::ci_workers::create_pairing_token(
            &self.state.database,
            &labels,
            &code_rule,
            machine_name,
            ttl,
        )
        .await
        .map_err(|error| worker_feature_status(&error))?;
        Ok(tonic::Response::new(crate::proto::CreatePairingTokenResponse {
            token_id: *issued.id,
            token: (*issued.token).clone(),
            expires_at: Some(crate::grpc::timestamp(issued.expires_at)),
        }))
    }

    async fn list_workers(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListWorkersRequest>,
    ) -> Result<tonic::Response<crate::proto::ListWorkersResponse>, tonic::Status> {
        let limit = parse_limit(
            request.into_inner().limit,
            features::ci_workers::LIST_LIMIT_DEFAULT,
            features::ci_workers::LIST_LIMIT_MAX,
        )?;
        let (workers, now) =
            features::ci_workers::list_workers_with_time(&self.state.database, limit)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::ListWorkersResponse {
            workers: workers.iter().map(|worker| proto_worker(worker, now)).collect(),
        }))
    }

    async fn list_cache_machines(
        &self,
        _request: tonic::Request<crate::grpc::whole::public::ListCacheMachinesRequest>,
    ) -> Result<tonic::Response<crate::proto::ListCacheMachinesResponse>, tonic::Status> {
        let inventory = features::nix_cache_machines::list_with_usage(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::ListCacheMachinesResponse {
            machines: inventory.machines.iter().map(proto_cache_machine).collect(),
            machine_bytes_used: inventory.used_bytes,
            machine_bytes_max: self.state.cache_machine_max_bytes,
            machines_max: u32::from(database::queries::nix_cache_machines::MACHINES_MAX),
        }))
    }

    async fn update_worker(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpdateWorkerRequest>,
    ) -> Result<tonic::Response<crate::proto::UpdateWorkerResponse>, tonic::Status> {
        let (worker_id, patch) = parse_worker_update(request.into_inner())?;
        let (outcome, now) =
            features::ci_workers::update_worker_with_time(&self.state.database, worker_id, &patch)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            database::queries::ci_workers::UpdateWorkerOutcome::Updated(worker) => {
                Ok(tonic::Response::new(crate::proto::UpdateWorkerResponse {
                    worker: Some(proto_worker(&worker, now)),
                }))
            },
            database::queries::ci_workers::UpdateWorkerOutcome::InvalidScheduling(reason) => {
                Err(tonic::Status::invalid_argument(reason))
            },
            database::queries::ci_workers::UpdateWorkerOutcome::NotFound => {
                Err(tonic::Status::not_found("worker not found"))
            },
            database::queries::ci_workers::UpdateWorkerOutcome::Revoked => {
                Err(tonic::Status::failed_precondition("cannot update a revoked worker"))
            },
        }
    }

    async fn revoke_worker(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RevokeWorkerRequest>,
    ) -> Result<tonic::Response<crate::proto::RevokeWorkerResponse>, tonic::Status> {
        let worker_id = database::types::WorkerId::try_from(request.into_inner().worker_id)
            .map_err(|_| tonic::Status::invalid_argument("worker_id must be positive"))?;
        let (outcome, now) =
            features::ci_workers::revoke_worker_with_time(&self.state.database, worker_id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            database::queries::ci_workers::RevokeWorkerOutcome::Revoked(worker) => {
                Ok(tonic::Response::new(crate::proto::RevokeWorkerResponse {
                    worker: Some(proto_worker(&worker, now)),
                }))
            },
            database::queries::ci_workers::RevokeWorkerOutcome::AlreadyRevoked => {
                Err(tonic::Status::failed_precondition("worker is already revoked"))
            },
            database::queries::ci_workers::RevokeWorkerOutcome::NotFound => {
                Err(tonic::Status::not_found("worker not found"))
            },
        }
    }

    async fn list_projects(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListProjectsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListProjectsResponse>, tonic::Status> {
        let limit = parse_limit(
            request.into_inner().limit,
            features::ci_projects::LIST_LIMIT_DEFAULT,
            features::ci_projects::LIST_LIMIT_MAX,
        )?;
        let projects = features::ci_projects::list_projects(&self.state.database, limit)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::ListProjectsResponse {
            projects: projects.iter().map(proto_listed_project).collect(),
        }))
    }

    async fn list_undeclared_repos(
        &self,
        _request: tonic::Request<crate::grpc::whole::public::ListUndeclaredReposRequest>,
    ) -> Result<tonic::Response<crate::proto::ListUndeclaredReposResponse>, tonic::Status> {
        let Some(lister) = self.state.accessible_repo_lister.as_ref() else {
            return Ok(tonic::Response::new(crate::proto::ListUndeclaredReposResponse {
                outcome: Some(
                    crate::proto::list_undeclared_repos_response::Outcome::NotConfigured(()),
                ),
            }));
        };
        let accessible = match lister.list_accessible_repos().await {
            Ok(repos) => repos,
            Err(error) => {
                tracing::warn!(%error, "failed to list repositories visible to GitHub App");
                return Ok(tonic::Response::new(crate::proto::ListUndeclaredReposResponse {
                    outcome: Some(crate::proto::list_undeclared_repos_response::Outcome::Error(
                        error.to_string(),
                    )),
                }));
            },
        };
        assert!(accessible.len() <= features::github::ACCESSIBLE_REPOS_MAX);
        let limit = std::num::NonZeroU16::new(features::ci_projects::LIST_LIMIT_MAX)
            .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX is positive"));
        let declared =
            features::ci_projects::list_project_repo_identities(&self.state.database, limit)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        let mut declared_repo_ids = std::collections::BTreeSet::new();
        let mut declared_names = std::collections::BTreeSet::new();
        for project in &declared {
            if let Some(repo_id) = project.github_repo_id {
                declared_repo_ids.insert(*repo_id);
            }
            declared_names.insert((
                project.github_owner.as_str().to_ascii_lowercase(),
                project.github_repo.as_str().to_ascii_lowercase(),
            ));
        }
        let accessible_count = accessible.len();
        let mut repos = Vec::with_capacity(accessible_count);
        for repo in accessible {
            let name_key = (
                repo.github_owner.as_str().to_ascii_lowercase(),
                repo.github_repo.as_str().to_ascii_lowercase(),
            );
            if declared_repo_ids.contains(&*repo.github_repo_id)
                || declared_names.contains(&name_key)
            {
                continue;
            }
            let visibility = match repo.visibility {
                database::types::ProjectVisibility::Public => {
                    crate::proto::ProjectVisibility::Public
                },
                database::types::ProjectVisibility::Private => {
                    crate::proto::ProjectVisibility::Private
                },
            };
            let (suggested_slug, projects_toml_snippet) =
                features::ci_projects::format_projects_toml_entry(&repo);
            repos.push(crate::proto::UndeclaredRepo {
                github_owner: repo.github_owner.as_str().to_owned(),
                github_repo: repo.github_repo.as_str().to_owned(),
                github_repo_id: *repo.github_repo_id,
                installation_id: *repo.installation_id,
                visibility: visibility.into(),
                default_branch: (*repo.default_branch).to_owned(),
                archived: repo.archived,
                suggested_slug: suggested_slug.as_str().to_owned(),
                projects_toml_snippet,
            });
        }
        assert!(repos.len() <= accessible_count);
        Ok(tonic::Response::new(crate::proto::ListUndeclaredReposResponse {
            outcome: Some(crate::proto::list_undeclared_repos_response::Outcome::Listed(
                crate::proto::UndeclaredRepoList { repos },
            )),
        }))
    }

    async fn upsert_project(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpsertProjectRequest>,
    ) -> Result<tonic::Response<crate::proto::UpsertProjectResponse>, tonic::Status> {
        let request = request.into_inner();
        let slug = database::types::ProjectSlug::try_from(request.slug)
            .map_err(|error| tonic::Status::invalid_argument(format!("slug: {error}")))?;
        let github_owner = database::types::GithubLogin::try_from(request.github_owner)
            .map_err(|error| tonic::Status::invalid_argument(format!("github_owner: {error}")))?;
        let github_repo = database::types::GithubRepoName::try_from(request.github_repo)
            .map_err(|error| tonic::Status::invalid_argument(format!("github_repo: {error}")))?;
        let github_repo_id = database::types::PositiveBigint::try_from(request.github_repo_id)
            .map_err(|_| tonic::Status::invalid_argument("github_repo_id must be positive"))?;
        let installation_id = database::types::PositiveBigint::try_from(request.installation_id)
            .map_err(|_| tonic::Status::invalid_argument("installation_id must be positive"))?;
        let visibility = match request.visibility {
            crate::grpc::whole::public::upsert_project_request::Visibility::Public(()) => {
                database::types::ProjectVisibility::Public
            },
            crate::grpc::whole::public::upsert_project_request::Visibility::Private(()) => {
                database::types::ProjectVisibility::Private
            },
        };
        let trust_policy = match request.trust_policy {
            crate::grpc::whole::public::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                policy,
            ) => {
                let authors = database::types::ci::TrustedAuthors::parse(policy.trusted_authors)
                    .map_err(|error| {
                        tonic::Status::invalid_argument(format!("trusted_authors: {error}"))
                    })?;
                database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors,
                    allow_forks: policy.allow_forks,
                }
            },
            crate::grpc::whole::public::upsert_project_request::TrustPolicy::AnyAuthor(()) => {
                database::types::ci::TrustPolicy::AnyAuthor
            },
        };
        let default_labels = database::types::ci::Labels::parse(request.default_labels)
            .map_err(|error| tonic::Status::invalid_argument(format!("default_labels: {error}")))?;
        let config_override_toml = request
            .config_override_toml
            .map(database::types::ConfigToml::try_from)
            .transpose()
            .map_err(|error| {
                tonic::Status::invalid_argument(format!("config_override_toml: {error}"))
            })?;
        let cache_name = request
            .cache_name
            .map(database::types::nix_cache::NixCacheName::parse)
            .transpose()
            .map_err(|error| tonic::Status::invalid_argument(format!("cache_name: {error}")))?;
        let mode = match request.mode {
            Some(crate::proto::ProjectMode::Shadow) => Some(database::types::ProjectMode::Shadow),
            Some(crate::proto::ProjectMode::Gate) => Some(database::types::ProjectMode::Gate),
            Some(crate::proto::ProjectMode::Unspecified) | None => None,
        };
        let default_branch = request
            .default_branch
            .map(|raw| {
                let branch = raw.trim();
                let invalid =
                    || tonic::Status::invalid_argument("default_branch: invalid branch name");
                database::types::GitRefName::try_from(format!("refs/heads/{branch}"))
                    .map_err(|_| invalid())?;
                if branch.starts_with('-')
                    || branch.ends_with('.')
                    || branch
                        .split('/')
                        .any(|part| part.starts_with('.') || part.as_bytes().ends_with(b".lock"))
                {
                    return Err(invalid());
                }
                database::types::NonEmptyText::try_from(branch.to_owned()).map_err(|_| invalid())
            })
            .transpose()?;
        let input = database::queries::ci_projects::UpsertProjectInput {
            slug,
            github_owner,
            github_repo,
            github_repo_id,
            installation_id,
            default_branch,
            create_only: request.create_only,
            visibility,
            mode,
            trust_policy,
            default_labels,
            config_override_toml,
            cache_name,
            enabled: request.enabled,
        };
        match features::ci_projects::upsert_project(&self.state.database, &input)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?
        {
            database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) => {
                Ok(tonic::Response::new(crate::proto::UpsertProjectResponse {
                    project: Some(proto_project(&project, None)),
                }))
            },
            database::queries::ci_projects::UpsertProjectOutcome::SlugConflict => {
                Err(tonic::Status::already_exists("project slug is taken; choose another slug"))
            },
            database::queries::ci_projects::UpsertProjectOutcome::RepoConflict => {
                Err(tonic::Status::already_exists(
                    "another project already uses this GitHub repository",
                ))
            },
            database::queries::ci_projects::UpsertProjectOutcome::ManagedInGit => {
                Err(tonic::Status::failed_precondition(
                    "project is managed in git; edit projects.toml instead",
                ))
            },
        }
    }

    async fn upsert_project_secret(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpsertProjectSecretRequest>,
    ) -> Result<tonic::Response<crate::proto::UpsertProjectSecretResponse>, tonic::Status> {
        let secret = self
            .write_project_secret(
                request.into_inner(),
                database::queries::ci_projects::ProjectSecretWrite::Upsert,
            )
            .await?;
        Ok(tonic::Response::new(crate::proto::UpsertProjectSecretResponse { secret: Some(secret) }))
    }

    async fn save_project_secret(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SaveProjectSecretRequest>,
    ) -> Result<tonic::Response<crate::proto::SaveProjectSecretResponse>, tonic::Status> {
        let request = request.into_inner();
        let write = match request.mode {
            crate::grpc::whole::public::save_project_secret_request::Mode::Create(()) => {
                database::queries::ci_projects::ProjectSecretWrite::Create
            },
            crate::grpc::whole::public::save_project_secret_request::Mode::RotateId(id) => {
                database::queries::ci_projects::ProjectSecretWrite::Rotate(
                    database::types::ProjectSecretId::try_from(id).map_err(|_| {
                        tonic::Status::invalid_argument("rotate_id must be positive")
                    })?,
                )
            },
        };
        let secret = self.write_project_secret(request.secret, write).await?;
        Ok(tonic::Response::new(crate::proto::SaveProjectSecretResponse { secret: Some(secret) }))
    }

    async fn list_project_secrets(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListProjectSecretsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListProjectSecretsResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let outcome = features::ci_projects::list_project_secrets(&self.state.database, project_id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            database::queries::ci_projects::ListProjectSecretsOutcome::Listed(secrets) => {
                assert!(
                    secrets.len() <= usize::from(features::ci_projects::SECRETS_PER_PROJECT_MAX)
                );
                for secret in &secrets {
                    assert_eq!(secret.project_id, project_id);
                }
                Ok(tonic::Response::new(crate::proto::ListProjectSecretsResponse {
                    secrets: secrets.iter().map(proto_secret_meta).collect(),
                }))
            },
            database::queries::ci_projects::ListProjectSecretsOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn delete_project_secret(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DeleteProjectSecretRequest>,
    ) -> Result<tonic::Response<crate::proto::DeleteProjectSecretResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let secret_id = database::types::ProjectSecretId::try_from(request.secret_id)
            .map_err(|_| tonic::Status::invalid_argument("secret_id must be positive"))?;
        let outcome = features::ci_projects::delete_project_secret(
            &self.state.database,
            project_id,
            secret_id,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            database::queries::ci_projects::DeleteProjectSecretOutcome::Deleted => {
                Ok(tonic::Response::new(crate::proto::DeleteProjectSecretResponse {}))
            },
            database::queries::ci_projects::DeleteProjectSecretOutcome::NotFound => {
                Err(tonic::Status::not_found("project secret not found"))
            },
        }
    }

    async fn list_notify_channels(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListNotifyChannelsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListNotifyChannelsResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let outcome = features::notifications::list_project_notification_channels(
            &self.state.database,
            project_id,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            database::queries::notifications::ListNotificationChannelsOutcome::Listed(channels) => {
                Ok(tonic::Response::new(crate::proto::ListNotifyChannelsResponse {
                    channels: channels.iter().map(proto_notification_channel_meta).collect(),
                }))
            },
            database::queries::notifications::ListNotificationChannelsOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn create_notify_channel(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CreateNotifyChannelRequest>,
    ) -> Result<tonic::Response<crate::proto::CreateNotifyChannelResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let name = database::types::notifications::NotificationChannelName::parse(&request.name)
            .map_err(|error| tonic::Status::invalid_argument(format!("name: {error}")))?;
        let branch_pattern = request
            .branch_pattern
            .filter(|raw| !raw.trim().is_empty())
            .map(database::types::ci::BranchPattern::parse)
            .transpose()
            .map_err(|error| tonic::Status::invalid_argument(format!("branch_pattern: {error}")))?;
        let trigger_events = parse_notify_trigger_events(&request.trigger_events)?;
        let target = match request.target {
            crate::grpc::whole::public::create_notify_channel_request::Target::Telegram(tg) => {
                let chat_id = database::types::notifications::TelegramChatId::parse(&tg.chat_id)
                    .map_err(|error| {
                        tonic::Status::invalid_argument(format!("chat_id: {error}"))
                    })?;
                features::notifications::CreateChannelTarget::Telegram {
                    bot_token: zeroize::Zeroizing::new(tg.bot_token),
                    chat_id,
                }
            },
            crate::grpc::whole::public::create_notify_channel_request::Target::Webhook(wh) => {
                features::notifications::CreateChannelTarget::Webhook {
                    url: zeroize::Zeroizing::new(wh.url),
                    signing_secret: wh.signing_secret.map(zeroize::Zeroizing::new),
                }
            },
        };
        let outcome = features::notifications::create_project_notification_channel(
            &self.state.database,
            &self.state.cipher,
            self.state.notification_sender.as_deref(),
            features::notifications::CreateChannelRequest {
                project_id,
                name,
                target,
                enabled: request.enabled,
                notify_on_failure: request.notify_on_failure,
                notify_on_recovery: request.notify_on_recovery,
                notify_on_fuzz_crash: request.notify_on_fuzz_crash,
                branch_pattern,
                trigger_events,
            },
        )
        .await
        .map_err(|error| notification_feature_status(&error))?;
        match outcome {
            database::queries::notifications::CreateNotificationChannelOutcome::Created(meta) => {
                Ok(tonic::Response::new(crate::proto::CreateNotifyChannelResponse {
                    channel: Some(proto_notification_channel_meta(&meta)),
                }))
            },
            database::queries::notifications::CreateNotificationChannelOutcome::AlreadyExists => {
                Err(tonic::Status::already_exists("notification channel name already exists"))
            },
            database::queries::notifications::CreateNotificationChannelOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
            database::queries::notifications::CreateNotificationChannelOutcome::LimitReached => {
                Err(tonic::Status::resource_exhausted(
                    "project reached maximum notification channel count",
                ))
            },
        }
    }

    async fn update_notify_channel(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpdateNotifyChannelRequest>,
    ) -> Result<tonic::Response<crate::proto::UpdateNotifyChannelResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let channel_id = database::types::NotificationChannelId::try_from(request.channel_id)
            .map_err(|_| tonic::Status::invalid_argument("channel_id must be positive"))?;
        let name = database::types::notifications::NotificationChannelName::parse(&request.name)
            .map_err(|error| tonic::Status::invalid_argument(format!("name: {error}")))?;
        let branch_pattern = request
            .branch_pattern
            .filter(|raw| !raw.trim().is_empty())
            .map(database::types::ci::BranchPattern::parse)
            .transpose()
            .map_err(|error| tonic::Status::invalid_argument(format!("branch_pattern: {error}")))?;
        let telegram_chat_id = request
            .telegram_chat_id
            .filter(|raw| !raw.trim().is_empty())
            .map(|raw| database::types::notifications::TelegramChatId::parse(&raw))
            .transpose()
            .map_err(|error| {
                tonic::Status::invalid_argument(format!("telegram_chat_id: {error}"))
            })?;
        let trigger_events = parse_notify_trigger_events(&request.trigger_events)?;
        let signing_secret = match (request.clear_signing_secret, request.replace_signing_secret) {
            (false, None) => features::notifications::SigningSecretChange::Keep,
            (true, None) => features::notifications::SigningSecretChange::Clear,
            (false, Some(secret)) => features::notifications::SigningSecretChange::Replace(
                zeroize::Zeroizing::new(secret),
            ),
            (true, Some(secret)) => {
                drop(zeroize::Zeroizing::new(secret));
                return Err(tonic::Status::invalid_argument(
                    "clear_signing_secret and replace_signing_secret exclude each other",
                ));
            },
        };
        let outcome = features::notifications::update_project_notification_channel(
            &self.state.database,
            &self.state.cipher,
            self.state.notification_sender.as_deref(),
            features::notifications::UpdateChannelRequest {
                project_id,
                channel_id,
                name,
                rotate_target: request.rotate_target.map(zeroize::Zeroizing::new),
                telegram_chat_id,
                signing_secret,
                enabled: request.enabled,
                notify_on_failure: request.notify_on_failure,
                notify_on_recovery: request.notify_on_recovery,
                notify_on_fuzz_crash: request.notify_on_fuzz_crash,
                branch_pattern,
                trigger_events,
            },
        )
        .await
        .map_err(|error| notification_feature_status(&error))?;
        match outcome {
            database::queries::notifications::UpdateNotificationChannelOutcome::Updated(meta) => {
                Ok(tonic::Response::new(crate::proto::UpdateNotifyChannelResponse {
                    channel: Some(proto_notification_channel_meta(&meta)),
                }))
            },
            database::queries::notifications::UpdateNotificationChannelOutcome::AlreadyExists => {
                Err(tonic::Status::already_exists("notification channel name already exists"))
            },
            database::queries::notifications::UpdateNotificationChannelOutcome::NotFound => {
                Err(tonic::Status::not_found("notification channel not found"))
            },
        }
    }

    async fn delete_notify_channel(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DeleteNotifyChannelRequest>,
    ) -> Result<tonic::Response<crate::proto::DeleteNotifyChannelResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let channel_id = database::types::NotificationChannelId::try_from(request.channel_id)
            .map_err(|_| tonic::Status::invalid_argument("channel_id must be positive"))?;
        let outcome = features::notifications::delete_project_notification_channel(
            &self.state.database,
            project_id,
            channel_id,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            database::queries::notifications::DeleteNotificationChannelOutcome::Deleted => {
                Ok(tonic::Response::new(crate::proto::DeleteNotifyChannelResponse {}))
            },
            database::queries::notifications::DeleteNotificationChannelOutcome::NotFound => {
                Err(tonic::Status::not_found("notification channel not found"))
            },
        }
    }

    async fn test_notify_channel(
        &self,
        request: tonic::Request<crate::grpc::whole::public::TestNotifyChannelRequest>,
    ) -> Result<tonic::Response<crate::proto::TestNotifyChannelResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let channel_id = database::types::NotificationChannelId::try_from(request.channel_id)
            .map_err(|_| tonic::Status::invalid_argument("channel_id must be positive"))?;
        let outcome = features::notifications::test_project_notification_channel(
            &self.state.database,
            &self.state.cipher,
            self.state.notification_sender.as_deref(),
            project_id,
            channel_id,
        )
        .await
        .map_err(|error| notification_feature_status(&error))?;
        match outcome {
            features::notifications::TestNotificationChannelOutcome::Tested(delivery) => {
                Ok(tonic::Response::new(crate::proto::TestNotifyChannelResponse {
                    delivered: delivery.status()
                        == database::types::notifications::NotificationDeliveryStatus::Succeeded,
                    http_status: delivery.http_status().map(|status| u32::from(status.get())),
                    error: delivery.error().map(str::to_owned),
                }))
            },
            features::notifications::TestNotificationChannelOutcome::NotFound => {
                Err(tonic::Status::not_found("notification channel not found"))
            },
        }
    }

    async fn list_runs(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListRunsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListRunsResponse>, tonic::Status> {
        let request = request.into_inner();
        let before_id = request
            .before_id
            .map(|id| {
                database::types::RunId::try_from(id)
                    .map_err(|_| tonic::Status::invalid_argument("before_id must be positive"))
            })
            .transpose()?;
        let limit = parse_limit(
            request.limit,
            features::ci_runs::LIST_LIMIT_DEFAULT,
            features::ci_runs::LIST_LIMIT_MAX,
        )?;
        let filters = parse_list_runs_filters(request)?;
        let page = features::ci_runs::list_runs(&self.state.database, filters, before_id, limit)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let next_before_id = page.more_after().map(|run| *run.id);
        assert!(page.rows().len() <= usize::from(limit.get()));
        if let Some(next) = next_before_id {
            assert!(next > 0);
            if let Some(cursor) = before_id {
                assert!(next < *cursor);
            }
        }
        Ok(tonic::Response::new(crate::proto::ListRunsResponse {
            runs: page.rows().iter().map(proto_run).collect(),
            next_before_id,
        }))
    }

    async fn get_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetRunRequest>,
    ) -> Result<tonic::Response<crate::proto::GetRunResponse>, tonic::Status> {
        let run_id = database::types::RunId::try_from(request.into_inner().run_id)
            .map_err(|_| tonic::Status::invalid_argument("run_id must be positive"))?;
        let span =
            tracing::info_span!("get_run", run_id = *run_id, project = tracing::field::Empty,);
        async move {
            match features::ci_runs::get_run(&self.state.database, run_id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
            {
                features::ci_runs::GetRunOutcome::Found(found) => {
                    Ok(tonic::Response::new(crate::proto::GetRunResponse {
                        run: Some(proto_run(&found.run)),
                        jobs: proto_run_jobs(
                            &found.run,
                            &found.jobs,
                            &found.wait_reasons,
                            &found.measured_sizes,
                            &found.expected_sizes,
                            &found.earlier_attempts,
                        ),
                        job_ids_waiting_for_deploy_worker: proto_deploy_waits(&found.deploy_waits),
                        mcp_actions: found
                            .mcp_actions
                            .into_iter()
                            .map(|action| crate::proto::McpRunAction {
                                tool: action.tool,
                                token_name: action.name.to_string(),
                                at: Some(crate::grpc::timestamp(action.at)),
                            })
                            .collect(),
                        annotations: found.annotations.iter().map(proto_run_annotation).collect(),
                    }))
                },
                features::ci_runs::GetRunOutcome::NotFound => {
                    Err(tonic::Status::not_found("run not found"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn list_run_annotations(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListRunAnnotationsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListRunAnnotationsResponse>, tonic::Status> {
        let run_id = database::types::RunId::try_from(request.into_inner().run_id)
            .map_err(|_| tonic::Status::invalid_argument("run_id must be positive"))?;
        let span = tracing::info_span!("list_run_annotations", run_id = *run_id);
        async move {
            match features::ci_runs::list_run_annotations(&self.state.database, run_id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
            {
                features::ci_runs::ListRunAnnotationsOutcome::Found(found) => {
                    Ok(tonic::Response::new(crate::proto::ListRunAnnotationsResponse {
                        annotations: found.annotations.iter().map(proto_run_annotation).collect(),
                        annotations_version: *found.annotations_version,
                    }))
                },
                features::ci_runs::ListRunAnnotationsOutcome::NotFound => {
                    Err(tonic::Status::not_found("run not found"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn trigger_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::TriggerRunRequest>,
    ) -> Result<tonic::Response<crate::proto::TriggerRunResponse>, tonic::Status> {
        let span = tracing::info_span!(
            "trigger_run",
            run_id = tracing::field::Empty,
            job_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        async move {
            let request = request.into_inner();
            let project_id = database::types::ProjectId::try_from(request.project_id)
                .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
            let parse_opt_sha = |sha: Option<String>| -> Result<_, tonic::Status> {
                sha.map(database::types::Commit::try_from)
                    .transpose()
                    .map_err(|error| tonic::Status::invalid_argument(format!("base_sha: {error}")))
            };
            let ref_name = database::types::GitRefName::try_from(request.ref_name)
                .map_err(|error| tonic::Status::invalid_argument(format!("ref_name: {error}")))?;
            let head_sha = database::types::Commit::try_from(request.head_sha)
                .map_err(|error| tonic::Status::invalid_argument(format!("head_sha: {error}")))?;
            let actor = database::types::GithubActor::try_from(request.actor)
                .map_err(|error| tonic::Status::invalid_argument(format!("actor: {error}")))?;
            let jobs = parse_new_jobs(request.jobs)?;
            let trigger = match request.trigger {
                crate::grpc::whole::public::trigger_run_request::Trigger::Manual(manual) => {
                    if manual.inputs.len() > project_config::DISPATCH_INPUTS_MAX {
                        return Err(tonic::Status::invalid_argument(format!(
                            "{} dispatch inputs exceed maximum {}",
                            manual.inputs.len(),
                            project_config::DISPATCH_INPUTS_MAX
                        )));
                    }
                    let raw_inputs: std::collections::BTreeMap<String, String> =
                        manual.inputs.into_iter().collect();
                    project_config::validate_raw_dispatch_input_values(&raw_inputs)
                        .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?;
                    let evaluates_ci_toml = matches!(
                        jobs.as_slice(),
                        [job] if job.kind == database::types::JobKind::NixEval
                            && job.depends_on.as_slice().is_empty()
                    );
                    if raw_inputs.is_empty()
                        && evaluates_ci_toml
                        && let features::ci_runs::ReleaseRunOutcome::Released(released) =
                            features::ci_runs::release_run_for_commit(
                                &self.state.database,
                                project_id,
                                head_sha,
                            )
                            .await
                            .map_err(|error| crate::grpc::database_status(&error))?
                    {
                        return Ok(tonic::Response::new(crate::proto::TriggerRunResponse {
                            run: Some(proto_run(&released.run)),
                            jobs: released.jobs.iter().map(proto_job).collect(),
                        }));
                    }
                    let resolved = if self.state.repo_file_fetcher.is_some() {
                        let project = self
                            .state
                            .database
                            .read(async move |connection| {
                                database::queries::ci_projects::find_project_by_id(
                                    connection, project_id,
                                )
                                .await
                            })
                            .await
                            .map_err(|error| crate::grpc::database_status(&error))?
                            .ok_or_else(|| tonic::Status::not_found("project not found"))?;
                        if !project.enabled {
                            return Err(tonic::Status::failed_precondition("project is disabled"));
                        }
                        if project.installation_id.is_none() || project.github_repo_id.is_none() {
                            return Err(tonic::Status::failed_precondition(
                                "GitHub App is not installed on project",
                            ));
                        }
                        let specs =
                            self.fetch_dispatch_input_specs(&project, head_sha.as_str()).await?;
                        project_config::resolve_dispatch_inputs(&specs, &raw_inputs)
                            .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?
                    } else {
                        raw_inputs
                    };
                    let inputs = database::types::ci::RunInputs::try_new(resolved)
                        .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?;
                    database::queries::ci_runs::RunTrigger::Manual {
                        base_sha: parse_opt_sha(manual.base_sha)?,
                        inputs,
                    }
                },
                crate::grpc::whole::public::trigger_run_request::Trigger::Push(push) => {
                    database::queries::ci_runs::RunTrigger::Push {
                        base_sha: parse_opt_sha(push.base_sha)?,
                    }
                },
                crate::grpc::whole::public::trigger_run_request::Trigger::PullRequest(pr) => {
                    let pr_number = i32::try_from(pr.pr_number)
                        .ok()
                        .and_then(|value| database::types::PositiveInteger::try_from(value).ok())
                        .ok_or_else(|| {
                            tonic::Status::invalid_argument("pr_number must be positive")
                        })?;
                    let base_sha =
                        database::types::Commit::try_from(pr.base_sha).map_err(|error| {
                            tonic::Status::invalid_argument(format!("base_sha: {error}"))
                        })?;
                    database::queries::ci_runs::RunTrigger::PullRequest {
                        sender_is_bot: None,
                        pr_number,
                        base_sha,
                    }
                },
                crate::grpc::whole::public::trigger_run_request::Trigger::Schedule(schedule) => {
                    database::queries::ci_runs::RunTrigger::Schedule {
                        base_sha: parse_opt_sha(schedule.base_sha)?,
                        ci_schedule: None,
                    }
                },
            };
            let input = database::queries::ci_runs::CreateRunInput {
                project_id,
                trigger,
                ref_name,
                head_sha,
                actor,
                jobs,
            };
            match features::ci_runs::trigger_run(&self.state.database, &input)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
            {
                database::queries::ci_runs::CreateRunOutcome::Created(created) => {
                    Ok(tonic::Response::new(crate::proto::TriggerRunResponse {
                        run: Some(proto_run(&created.run)),
                        jobs: created.jobs.iter().map(proto_job).collect(),
                    }))
                },
                database::queries::ci_runs::CreateRunOutcome::ProjectNotFound => {
                    Err(tonic::Status::not_found("project not found"))
                },
                database::queries::ci_runs::CreateRunOutcome::ProjectDisabled => {
                    Err(tonic::Status::failed_precondition("project is disabled"))
                },
                database::queries::ci_runs::CreateRunOutcome::AppNotInstalled => Err(
                    tonic::Status::failed_precondition("GitHub App is not installed on project"),
                ),
                database::queries::ci_runs::CreateRunOutcome::InvalidTriggerRef => {
                    Err(tonic::Status::invalid_argument(
                        "pull_request runs must use a refs/pull/ ref_name",
                    ))
                },
                database::queries::ci_runs::CreateRunOutcome::InvalidDag => {
                    Err(tonic::Status::invalid_argument("jobs form an invalid or cyclic DAG"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn get_dispatch_inputs(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetDispatchInputsRequest>,
    ) -> Result<tonic::Response<crate::proto::GetDispatchInputsResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let project = self
            .state
            .database
            .read(async move |connection| {
                database::queries::ci_projects::find_project_by_id(connection, project_id).await
            })
            .await
            .map_err(|error| crate::grpc::database_status(&error))?
            .ok_or_else(|| tonic::Status::not_found("project not found"))?;
        if self.state.repo_file_fetcher.is_some()
            && (project.installation_id.is_none() || project.github_repo_id.is_none())
        {
            return Err(tonic::Status::failed_precondition(
                "GitHub App is not installed on project",
            ));
        }
        let git_ref = if request.branch.trim().is_empty() {
            project.default_branch.to_string()
        } else {
            let trimmed = request.branch.trim();
            let normalized = if trimmed.starts_with("refs/") {
                trimmed.to_owned()
            } else {
                format!("refs/heads/{trimmed}")
            };
            let parsed = database::types::GitRefName::try_from(normalized)
                .map_err(|error| tonic::Status::invalid_argument(format!("branch: {error}")))?;
            parsed.as_str().strip_prefix("refs/heads/").unwrap_or(parsed.as_str()).to_owned()
        };
        let cache_key = (project.id, git_ref.clone());
        let now = tokio::time::Instant::now();
        let cached = self.dispatch_inputs_cache.lock().await.get(&cache_key, now);
        let specs = if let Some(specs) = cached {
            specs
        } else {
            let specs = self.fetch_dispatch_input_specs(&project, &git_ref).await?;
            self.dispatch_inputs_cache.lock().await.insert(
                cache_key,
                specs.clone(),
                tokio::time::Instant::now(),
            );
            specs
        };
        Ok(tonic::Response::new(crate::proto::GetDispatchInputsResponse {
            inputs: specs.iter().map(proto_dispatch_input_spec).collect(),
        }))
    }

    async fn cancel_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CancelRunRequest>,
    ) -> Result<tonic::Response<crate::proto::CancelRunResponse>, tonic::Status> {
        let request = request.into_inner();
        let run_id = database::types::RunId::try_from(request.run_id)
            .map_err(|_| tonic::Status::invalid_argument("run_id must be positive"))?;
        let span =
            tracing::info_span!("cancel_run", run_id = *run_id, project = tracing::field::Empty,);
        async move {
            let reason = match request.reason {
                crate::grpc::whole::public::cancel_run_request::Reason::UserRequested(()) => {
                    database::types::RunCancelReason::UserRequested
                },
                crate::grpc::whole::public::cancel_run_request::Reason::Superseded(()) => {
                    database::types::RunCancelReason::Superseded
                },
                crate::grpc::whole::public::cancel_run_request::Reason::Timeout(()) => {
                    database::types::RunCancelReason::Timeout
                },
                crate::grpc::whole::public::cancel_run_request::Reason::Untrusted(()) => {
                    database::types::RunCancelReason::Untrusted
                },
            };
            match features::ci_runs::cancel_run(&self.state.database, run_id, reason)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
            {
                database::queries::ci_runs::CancelRunOutcome::Cancelled(cancelled) => {
                    Ok(tonic::Response::new(crate::proto::CancelRunResponse {
                        run: Some(proto_run(&cancelled.run)),
                        jobs: cancelled.jobs.iter().map(proto_job).collect(),
                    }))
                },
                database::queries::ci_runs::CancelRunOutcome::AlreadyTerminal => {
                    Err(tonic::Status::failed_precondition("run is already in a terminal state"))
                },
                database::queries::ci_runs::CancelRunOutcome::NotFound => {
                    Err(tonic::Status::not_found("run not found"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn rerun_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RerunRunRequest>,
    ) -> Result<tonic::Response<crate::proto::RerunRunResponse>, tonic::Status> {
        let request = request.into_inner();
        let run_id = database::types::RunId::try_from(request.run_id)
            .map_err(|_| tonic::Status::invalid_argument("run_id must be positive"))?;
        let mode = match request.mode {
            crate::proto::RerunRunMode::Unspecified => {
                return Err(tonic::Status::invalid_argument("mode must be specified"));
            },
            crate::proto::RerunRunMode::FailedOnly => {
                database::queries::ci_runs::RerunRunMode::FailedOnly
            },
            crate::proto::RerunRunMode::All => database::queries::ci_runs::RerunRunMode::All,
        };
        let span =
            tracing::info_span!("rerun_run", run_id = *run_id, project = tracing::field::Empty);
        async move {
            match features::ci_runs::rerun_run(&self.state.database, run_id, mode)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
            {
                database::queries::ci_runs::RerunRunOutcome::Requeued(requeued) => {
                    Ok(tonic::Response::new(crate::proto::RerunRunResponse {
                        run: Some(proto_run(&requeued.run)),
                        jobs: proto_run_jobs(
                            &requeued.run,
                            &requeued.jobs,
                            &requeued.wait_reasons,
                            &requeued.measured_sizes,
                            &requeued.expected_sizes,
                            &requeued.earlier_attempts,
                        ),
                    }))
                },
                database::queries::ci_runs::RerunRunOutcome::NotFound => {
                    Err(tonic::Status::not_found("run not found"))
                },
                database::queries::ci_runs::RerunRunOutcome::RunActive => {
                    Err(tonic::Status::failed_precondition("cannot rerun an active run"))
                },
                database::queries::ci_runs::RerunRunOutcome::InvalidDag => {
                    Err(tonic::Status::failed_precondition("invalid job dependency graph"))
                },
                database::queries::ci_runs::RerunRunOutcome::NoFailedJobs => {
                    Err(tonic::Status::failed_precondition("run has no failed jobs to rerun"))
                },
                database::queries::ci_runs::RerunRunOutcome::Disabled => {
                    Err(tonic::Status::failed_precondition("project or target disabled"))
                },
                database::queries::ci_runs::RerunRunOutcome::MaxAttemptsReached => {
                    Err(tonic::Status::failed_precondition("job reached maximum attempt limit"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn rerun_job(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RerunJobRequest>,
    ) -> Result<tonic::Response<crate::proto::RerunJobResponse>, tonic::Status> {
        let inner = request.into_inner();
        let job_id = database::types::JobId::try_from(inner.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let scope = match inner.include_downstream {
            Some(false) => database::queries::ci_runs::RerunJobScope::JobOnly,
            Some(true) | None => database::queries::ci_runs::RerunJobScope::WithDownstream,
        };
        let include_downstream = scope == database::queries::ci_runs::RerunJobScope::WithDownstream;
        let span = tracing::info_span!(
            "rerun_job",
            job_id = *job_id,
            include_downstream,
            run_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        async move {
            match features::ci_runs::rerun_job_with_options(&self.state.database, job_id, scope)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
            {
                database::queries::ci_runs::RerunJobOutcome::Requeued {
                    job,
                    requeued_dependents,
                    run,
                } => Ok(tonic::Response::new(crate::proto::RerunJobResponse {
                    job: Some(proto_job(&job)),
                    run: Some(proto_run(&run)),
                    requeued_dependents: requeued_dependents.iter().map(proto_job).collect(),
                })),
                database::queries::ci_runs::RerunJobOutcome::NotFound => {
                    Err(tonic::Status::not_found("job not found"))
                },
                database::queries::ci_runs::RerunJobOutcome::NotRerunnable => {
                    Err(tonic::Status::failed_precondition(
                        "job cannot be rerun from its current state",
                    ))
                },
                database::queries::ci_runs::RerunJobOutcome::BlockedByDependency => {
                    Err(tonic::Status::failed_precondition(
                        "cannot rerun job with blocked or invalid dependencies",
                    ))
                },
                database::queries::ci_runs::RerunJobOutcome::ActiveDependent => {
                    Err(tonic::Status::failed_precondition(
                        "cannot rerun job while a dependent job is still active",
                    ))
                },
                database::queries::ci_runs::RerunJobOutcome::Disabled => {
                    Err(tonic::Status::failed_precondition("project or target disabled"))
                },
                database::queries::ci_runs::RerunJobOutcome::MaxAttemptsReached => {
                    Err(tonic::Status::failed_precondition("job reached maximum attempt limit"))
                },
            }
        }
        .instrument(span)
        .await
    }

    async fn watch_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::WatchRunRequest>,
    ) -> Result<tonic::Response<Self::WatchRunStream>, tonic::Status> {
        let run_id = database::types::RunId::try_from(request.into_inner().run_id)
            .map_err(|_| tonic::Status::invalid_argument("run_id must be positive"))?;
        let span = tracing::info_span!("watch_run", run_id = *run_id);
        let task_span = span.clone();
        async move {
            let opened = self
                .state
                .run_watch
                .open(&self.state.database, run_id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            let (first, watcher) = match opened {
                features::watch::Opened::Watching { first, watcher } => (first, watcher),
                features::watch::Opened::NotFound => {
                    return Err(tonic::Status::not_found("run not found"));
                },
                features::watch::Opened::Refused(features::watch::Refused::Full) => {
                    return Err(tonic::Status::resource_exhausted("watch stream limit reached"));
                },
                features::watch::Opened::Refused(features::watch::Refused::Stopping) => {
                    return Err(tonic::Status::unavailable("server is shutting down"));
                },
            };
            let (sender, receiver) = tokio::sync::mpsc::channel(WATCH_BUFFER);
            let first_response = crate::proto::WatchRunResponse {
                run: Some(proto_run(&first.run)),
                jobs: proto_run_jobs(
                    &first.run,
                    &first.jobs,
                    &first.wait_reasons,
                    &first.measured_sizes,
                    &first.expected_sizes,
                    &first.earlier_attempts,
                ),
                job_ids_waiting_for_deploy_worker: proto_deploy_waits(&first.deploy_waits),
            };
            let watcher = watcher.into_active();
            if sender.send(Ok(first_response)).await.is_ok()
                && let Some(mut watcher) = watcher
            {
                tokio::spawn(
                    async move {
                        loop {
                            let next = tokio::select! {
                                biased;
                                () = sender.closed() => break,
                                next = watcher.next() => next,
                            };
                            match next {
                                Ok(next) => {
                                    let active = watcher.into_active();
                                    let response = crate::proto::WatchRunResponse {
                                        run: Some(proto_run(&next.run)),
                                        jobs: proto_run_jobs(
                                            &next.run,
                                            &next.jobs,
                                            &next.wait_reasons,
                                            &next.measured_sizes,
                                            &next.expected_sizes,
                                            &next.earlier_attempts,
                                        ),
                                        job_ids_waiting_for_deploy_worker: proto_deploy_waits(
                                            &next.deploy_waits,
                                        ),
                                    };
                                    if sender.send(Ok(response)).await.is_err() {
                                        break;
                                    }
                                    let Some(next_watcher) = active else {
                                        break;
                                    };
                                    watcher = next_watcher;
                                },
                                Err(features::watch::End::Stopped) => {
                                    if sender
                                        .send(Err(tonic::Status::unavailable(
                                            "server is shutting down",
                                        )))
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                    break;
                                },
                                Err(
                                    features::watch::End::Last
                                    | features::watch::End::Idle
                                    | features::watch::End::Gone,
                                ) => break,
                            }
                        }
                    }
                    .instrument(task_span),
                );
            }
            Ok(tonic::Response::new(ChannelStream::new(receiver)))
        }
        .instrument(span)
        .await
    }

    async fn get_job_test_timings(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetJobTestTimingsRequest>,
    ) -> Result<tonic::Response<crate::proto::GetJobTestTimingsResponse>, tonic::Status> {
        let request = request.into_inner();
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let attempt = i16::try_from(request.attempt)
            .ok()
            .and_then(|value| database::types::NonNegativeSmallint::try_from(value).ok())
            .ok_or_else(|| tonic::Status::invalid_argument("attempt is out of range"))?;
        let suites = self
            .timings
            .for_job(job_id, attempt)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let junit =
            match features::junit::get_job_test_report(&self.state.database, job_id, attempt)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
            {
                features::junit::GetJobTestReportOutcome::Found(report) => {
                    Some(proto_junit_test_report(*report))
                },
                features::junit::GetJobTestReportOutcome::NotFound => None,
            };
        let report =
            (!suites.is_empty() || junit.is_some()).then(|| crate::proto::JobTestTimings {
                attempt: request.attempt,
                suites: suites
                    .iter()
                    .map(|suite| crate::proto::NextestSuite {
                        test_count: suite.test_count,
                        total_ms: suite.total_ms,
                        slowest: suite
                            .slowest
                            .iter()
                            .map(|test| crate::proto::SlowTest {
                                name: test.name.clone(),
                                ms: test.ms,
                                main_ms: test.main_ms,
                            })
                            .collect(),
                        last: suite.last.as_ref().map(|test| crate::proto::FinalTest {
                            name: test.name.clone(),
                            alone_ms: test.alone_ms,
                        }),
                    })
                    .collect(),
                junit,
            });
        Ok(tonic::Response::new(crate::proto::GetJobTestTimingsResponse { report }))
    }

    async fn stream_job_logs(
        &self,
        request: tonic::Request<crate::grpc::whole::public::StreamJobLogsRequest>,
    ) -> Result<tonic::Response<Self::StreamJobLogsStream>, tonic::Status> {
        let request = request.into_inner();
        let job_id = database::types::JobId::try_from(request.job_id)
            .map_err(|_| tonic::Status::invalid_argument("job_id must be positive"))?;
        let span = tracing::info_span!("stream_job_logs", job_id = *job_id);
        let task_span = span.clone();
        async move {
            let cursor = request
                .after_seq
                .map(|seq| {
                    database::types::NonNegativeBigint::try_from(seq).map_err(|_| {
                        tonic::Status::invalid_argument("after_seq must be non-negative")
                    })
                })
                .transpose()?;
            let watcher = if request.follow {
                let opened = self
                    .state
                    .job_logs_watch
                    .open(&self.state.database, job_id)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                job_logs_watcher(opened)?
            } else {
                match features::ci_runs::check_job_exists(&self.state.database, job_id)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?
                {
                    features::ci_runs::JobLookupOutcome::Exists => None,
                    features::ci_runs::JobLookupOutcome::NotFound => {
                        return Err(tonic::Status::not_found("job not found"));
                    },
                }
            };
            let (sender, receiver) = tokio::sync::mpsc::channel(WATCH_BUFFER);
            let pool = self.state.database.clone();
            let drain = DatabaseLogDrainer { pool, job_id, cursor, sender: sender.clone() };
            tokio::spawn(
                async move {
                    drive_job_logs_stream(watcher, job_id, sender, drain).await;
                }
                .instrument(task_span),
            );
            Ok(tonic::Response::new(ChannelStream::new(receiver)))
        }
        .instrument(span)
        .await
    }

    async fn get_project_performance(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetProjectPerformanceRequest>,
    ) -> Result<tonic::Response<crate::proto::GetProjectPerformanceResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = database::types::ProjectId::try_from(request.project_id)
            .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
        let window_days = parse_window_days(request.window_days)?;
        match features::performance::get_project_performance(
            &self.state.database,
            project_id,
            window_days,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::performance::GetProjectPerformanceOutcome::Found(performance) => {
                Ok(tonic::Response::new(proto_project_performance(&performance)))
            },
            features::performance::GetProjectPerformanceOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn get_failure_trend(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetFailureTrendRequest>,
    ) -> Result<tonic::Response<crate::proto::GetFailureTrendResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = request
            .project_id
            .map(|raw| {
                database::types::ProjectId::try_from(raw)
                    .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))
            })
            .transpose()?;
        let which = match request.runs {
            crate::proto::FailureTrendRuns::All => database::queries::failures::TrendRuns::All,
            crate::proto::FailureTrendRuns::DefaultBranch => {
                database::queries::failures::TrendRuns::DefaultBranch
            },
            crate::proto::FailureTrendRuns::PullRequests => {
                database::queries::failures::TrendRuns::PullRequests
            },
            crate::proto::FailureTrendRuns::Unspecified => {
                return Err(tonic::Status::invalid_argument("runs must not be unspecified"));
            },
        };
        let window_days = parse_window_days(request.window_days)?;
        match features::failures::trend(&self.state.database, project_id, which, window_days)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::failures::TrendOutcome::Found(days) => {
                Ok(tonic::Response::new(crate::proto::GetFailureTrendResponse {
                    days: days.iter().map(proto_failure_trend_day).collect(),
                }))
            },
            features::failures::TrendOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn list_insights(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListInsightsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListInsightsResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = request
            .project_id
            .map(|raw| {
                database::types::ProjectId::try_from(raw)
                    .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))
            })
            .transpose()?;
        let limit = parse_limit(
            request.limit,
            database::queries::insights::LIST_LIMIT_MAX,
            database::queries::insights::LIST_LIMIT_MAX,
        )?;
        let signal_kind = match request.signal_kind {
            Some(crate::proto::InsightSignalKind::Fuzz) => {
                Some(database::types::insights::InsightSignalKind::Fuzz)
            },
            Some(crate::proto::InsightSignalKind::Mutation) => {
                Some(database::types::insights::InsightSignalKind::Mutation)
            },
            Some(crate::proto::InsightSignalKind::Logs) => {
                Some(database::types::insights::InsightSignalKind::Logs)
            },
            Some(crate::proto::InsightSignalKind::Metrics) => {
                Some(database::types::insights::InsightSignalKind::Metrics)
            },
            Some(crate::proto::InsightSignalKind::Traces) => {
                Some(database::types::insights::InsightSignalKind::Traces)
            },
            Some(crate::proto::InsightSignalKind::Ci) => {
                Some(database::types::insights::InsightSignalKind::Ci)
            },
            Some(crate::proto::InsightSignalKind::Unspecified) => {
                return Err(tonic::Status::invalid_argument("signal_kind must not be unspecified"));
            },
            None => None,
        };
        let include_dismissed = request.include_dismissed.unwrap_or(false);
        let focus_id = request
            .focus_id
            .map(|raw| {
                database::types::InsightId::try_from(raw)
                    .map_err(|_| tonic::Status::invalid_argument("focus_id must be positive"))
            })
            .transpose()?;
        let insights = features::insights::list_insights_filtered(
            &self.state.database,
            project_id,
            signal_kind,
            include_dismissed,
            focus_id,
            limit,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::ListInsightsResponse {
            insights: insights.iter().map(proto_insight).collect(),
        }))
    }

    async fn create_insight(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CreateInsightRequest>,
    ) -> Result<tonic::Response<crate::proto::CreateInsightResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_slug = database::types::ProjectSlug::try_from(request.project_slug)
            .map_err(|error| tonic::Status::invalid_argument(format!("project_slug: {error}")))?;
        let metric = parse_insight_metric(&request.metric);
        let scope = parse_insight_scope(request.scope)?;
        let target = database::types::insights::InsightTarget::try_new(metric, scope)
            .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?;
        let title = database::types::insights::InsightTitle::parse(request.title)
            .map_err(|error| tonic::Status::invalid_argument(format!("title: {error}")))?;
        let action = database::types::insights::InsightAction::parse(request.action)
            .map_err(|error| tonic::Status::invalid_argument(format!("action: {error}")))?;
        let github_issue_number = request
            .github_issue_number
            .map(|raw| {
                let parsed = i32::try_from(raw).map_err(|_| {
                    tonic::Status::invalid_argument(
                        "github_issue_number must be a positive integer",
                    )
                })?;
                database::types::PositiveInteger::try_from(parsed).map_err(|_| {
                    tonic::Status::invalid_argument(
                        "github_issue_number must be a positive integer",
                    )
                })
            })
            .transpose()?;
        let baseline_days = match request.baseline_days {
            None => features::insights::BaselineDays::DEFAULT,
            Some(raw) => {
                let parsed = u16::try_from(raw).map_err(|_| {
                    tonic::Status::invalid_argument(format!(
                        "baseline_days must be in 1..={}",
                        features::insights::BASELINE_DAYS_MAX
                    ))
                })?;
                features::insights::BaselineDays::try_new(parsed)
                    .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?
            },
        };
        let threshold_ratio = match request.threshold_ratio {
            None => database::types::insights::ThresholdRatio::DEFAULT,
            Some(raw) => database::types::insights::ThresholdRatio::try_new(raw)
                .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?,
        };
        let reflect_window_days = match request.reflect_window_days {
            None => database::types::insights::ReflectWindowDays::default_days(),
            Some(raw) => {
                let parsed = i16::try_from(raw).map_err(|_| {
                    tonic::Status::invalid_argument(format!(
                        "reflect_window_days must be in 1..={}",
                        database::types::insights::REFLECT_WINDOW_DAYS_MAX
                    ))
                })?;
                database::types::insights::ReflectWindowDays::try_new(parsed)
                    .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?
            },
        };
        let reflect_min_runs = match request.reflect_min_runs {
            None => database::types::insights::ReflectMinRuns::default_runs(),
            Some(raw) => {
                let parsed = i32::try_from(raw).map_err(|_| {
                    tonic::Status::invalid_argument(format!(
                        "reflect_min_runs must be in 1..={}",
                        database::types::insights::REFLECT_MIN_RUNS_MAX
                    ))
                })?;
                database::types::insights::ReflectMinRuns::try_new(parsed)
                    .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?
            },
        };
        let input = features::insights::CreateInsightInput {
            project_slug,
            target,
            title,
            action,
            github_issue_number,
            baseline_days,
            threshold_ratio,
            reflect_window_days,
            reflect_min_runs,
        };
        match features::insights::create_insight_for_project(&self.state.database, &input)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::insights::CreateInsightOutcome::Created(insight) => {
                Ok(tonic::Response::new(crate::proto::CreateInsightResponse {
                    insight: Some(proto_insight(&insight)),
                }))
            },
            features::insights::CreateInsightOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn sweep_insights(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SweepInsightsRequest>,
    ) -> Result<tonic::Response<crate::proto::SweepInsightsResponse>, tonic::Status> {
        let request = request.into_inner();
        let project_id = request
            .project_id
            .map(|raw| {
                database::types::ProjectId::try_from(raw)
                    .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))
            })
            .transpose()?;
        let window_days = match request.window_days {
            None => features::insights::BaselineDays::DEFAULT,
            Some(raw) => {
                let parsed = u16::try_from(raw).map_err(|_| {
                    tonic::Status::invalid_argument(format!(
                        "window_days must be in 1..={}",
                        features::insights::BASELINE_DAYS_MAX
                    ))
                })?;
                features::insights::BaselineDays::try_new(parsed)
                    .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?
            },
        };
        let summary = match project_id {
            Some(project_id) => {
                match features::insights::suggest::sweep_project_suggestions(
                    &self.state.database,
                    project_id,
                    window_days,
                )
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
                {
                    features::insights::suggest::SweepProjectOutcome::Swept(summary) => summary,
                    features::insights::suggest::SweepProjectOutcome::ProjectNotFound => {
                        return Err(tonic::Status::not_found("project not found"));
                    },
                }
            },
            None => {
                features::insights::suggest::sweep_all_projects(&self.state.database, window_days)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?
            },
        };
        Ok(tonic::Response::new(crate::proto::SweepInsightsResponse {
            projects_scanned: summary.projects_scanned,
            suggestions_generated: summary.suggestions_generated,
            created: summary.created,
            updated: summary.updated,
            skipped: summary.skipped,
        }))
    }

    async fn handoff_insight(
        &self,
        request: tonic::Request<crate::grpc::whole::public::HandoffInsightRequest>,
    ) -> Result<tonic::Response<crate::proto::HandoffInsightResponse>, tonic::Status> {
        let request = request.into_inner();
        let insight_id = database::types::InsightId::try_from(request.insight_id)
            .map_err(|_| tonic::Status::invalid_argument("insight_id must be positive"))?;
        let option_index = request
            .option_index
            .map(|raw| {
                usize::try_from(raw)
                    .map_err(|_| tonic::Status::invalid_argument("option_index out of range"))
            })
            .transpose()?;
        let opener: Option<&dyn features::insights::IssueOpener> =
            self.state.issue_opener.as_deref();
        let outcome = features::insights::handoff_insight_to_github(
            &self.state.database,
            opener,
            insight_id,
            option_index,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        let (insight, issue_number, issue_url) = handed_off(outcome)?;
        Ok(tonic::Response::new(crate::proto::HandoffInsightResponse {
            insight: Some(proto_insight(&insight)),
            github_issue_number: u32::try_from(*issue_number)
                .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
            issue_url,
        }))
    }

    async fn dismiss_insight(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DismissInsightRequest>,
    ) -> Result<tonic::Response<crate::proto::DismissInsightResponse>, tonic::Status> {
        let request = request.into_inner();
        let insight_id = database::types::InsightId::try_from(request.insight_id)
            .map_err(|_| tonic::Status::invalid_argument("insight_id must be positive"))?;
        match features::insights::dismiss_insight(&self.state.database, insight_id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::insights::DismissInsightOutcome::Dismissed(insight) => {
                Ok(tonic::Response::new(crate::proto::DismissInsightResponse {
                    insight: Some(proto_insight(&insight)),
                }))
            },
            features::insights::DismissInsightOutcome::NotOpen => {
                Err(tonic::Status::failed_precondition("insight is not open"))
            },
        }
    }

    async fn list_webhook_deliveries(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListWebhookDeliveriesRequest>,
    ) -> Result<tonic::Response<crate::proto::ListWebhookDeliveriesResponse>, tonic::Status> {
        let request = request.into_inner();
        let scope = match request.scope {
            crate::grpc::whole::public::list_webhook_deliveries_request::Scope::ProjectId(raw) => {
                let project_id = database::types::ProjectId::try_from(raw)
                    .map_err(|_| tonic::Status::invalid_argument("project_id must be positive"))?;
                database::queries::github_webhook_deliveries::WebhookDeliveryScope::Project(
                    project_id,
                )
            },
            crate::grpc::whole::public::list_webhook_deliveries_request::Scope::Unmatched(()) => {
                database::queries::github_webhook_deliveries::WebhookDeliveryScope::Unmatched
            },
        };
        let status = request
            .status
            .map(|raw| match raw {
                crate::proto::WebhookDeliveryStatus::Accepted => {
                    Ok(database::types::WebhookDeliveryStatus::Accepted)
                },
                crate::proto::WebhookDeliveryStatus::Deduplicated => {
                    Ok(database::types::WebhookDeliveryStatus::Deduplicated)
                },
                crate::proto::WebhookDeliveryStatus::Duplicate => {
                    Ok(database::types::WebhookDeliveryStatus::Duplicate)
                },
                crate::proto::WebhookDeliveryStatus::Ignored => {
                    Ok(database::types::WebhookDeliveryStatus::Ignored)
                },
                crate::proto::WebhookDeliveryStatus::Rejected => {
                    Ok(database::types::WebhookDeliveryStatus::Rejected)
                },
                crate::proto::WebhookDeliveryStatus::BadRequest => {
                    Ok(database::types::WebhookDeliveryStatus::BadRequest)
                },
                crate::proto::WebhookDeliveryStatus::InvalidSignature => {
                    Ok(database::types::WebhookDeliveryStatus::InvalidSignature)
                },
                crate::proto::WebhookDeliveryStatus::Unspecified => {
                    Err(tonic::Status::invalid_argument("status must be specified"))
                },
            })
            .transpose()?;
        let event_name = request
            .event_name
            .map(|raw| {
                let trimmed = raw.trim();
                database::queries::github_webhook_deliveries::WebhookEventName::parse(trimmed)
                    .map_err(|error| {
                        tonic::Status::invalid_argument(format!("event_name: {error}"))
                    })
            })
            .transpose()?;
        let before_delivery_id = request
            .before_delivery_id
            .map(|raw| {
                database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(raw).map_err(
                    |error| tonic::Status::invalid_argument(format!("before_delivery_id: {error}")),
                )
            })
            .transpose()?;
        let limit = request
            .limit
            .unwrap_or(database::queries::github_webhook_deliveries::DELIVERY_LIST_LIMIT_DEFAULT);
        let filter = database::queries::github_webhook_deliveries::WebhookDeliveryFilter {
            scope,
            status,
            event_name,
            limit,
            before_delivery_id,
        };
        let page = features::github::list_webhook_deliveries(&self.state.database, &filter)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let database::queries::github_webhook_deliveries::ListDeliveriesOutcome::Listed(page) =
            page
        else {
            return Err(tonic::Status::invalid_argument(
                "before_delivery_id: no such webhook delivery",
            ));
        };
        Ok(tonic::Response::new(crate::proto::ListWebhookDeliveriesResponse {
            deliveries: page.deliveries.iter().map(proto_webhook_delivery).collect(),
            next_before_delivery_id: page.next_before_delivery_id.map(|id| id.as_str().to_owned()),
        }))
    }

    async fn get_webhook_delivery(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetWebhookDeliveryRequest>,
    ) -> Result<tonic::Response<crate::proto::GetWebhookDeliveryResponse>, tonic::Status> {
        let request = request.into_inner();
        let delivery_id = database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
            request.delivery_id,
        )
        .map_err(|error| tonic::Status::invalid_argument(format!("delivery_id: {error}")))?;
        match features::github::get_webhook_delivery(&self.state.database, &delivery_id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::github::GetWebhookDeliveryOutcome::Found(detail) => {
                let payload_json =
                    detail.payload.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
                Ok(tonic::Response::new(crate::proto::GetWebhookDeliveryResponse {
                    delivery: Some(proto_webhook_delivery(&detail.summary)),
                    payload_json,
                }))
            },
            features::github::GetWebhookDeliveryOutcome::NotFound => {
                Err(tonic::Status::not_found("webhook delivery not found"))
            },
        }
    }

    async fn replay_webhook_delivery(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ReplayWebhookDeliveryRequest>,
    ) -> Result<tonic::Response<crate::proto::ReplayWebhookDeliveryResponse>, tonic::Status> {
        let request = request.into_inner();
        let delivery_id = database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
            request.delivery_id,
        )
        .map_err(|error| tonic::Status::invalid_argument(format!("delivery_id: {error}")))?;
        match features::github::replay_webhook_delivery(
            &self.state.database,
            &self.state.webhook_trusted_senders,
            &delivery_id,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::github::ReplayWebhookDeliveryOutcome::Replayed(summary) => {
                Ok(tonic::Response::new(crate::proto::ReplayWebhookDeliveryResponse {
                    delivery: Some(proto_webhook_delivery(&summary)),
                }))
            },
            features::github::ReplayWebhookDeliveryOutcome::NotFound => {
                Err(tonic::Status::not_found("webhook delivery not found"))
            },
            features::github::ReplayWebhookDeliveryOutcome::PayloadExpired => Err(
                tonic::Status::failed_precondition("webhook payload has expired and been pruned"),
            ),
            features::github::ReplayWebhookDeliveryOutcome::PayloadUnavailable => {
                Err(tonic::Status::failed_precondition(
                    "webhook delivery has no stored payload to replay",
                ))
            },
        }
    }
}

fn proto_webhook_delivery_status(
    status: Option<database::types::WebhookDeliveryStatus>,
) -> crate::proto::WebhookDeliveryStatus {
    match status {
        None => crate::proto::WebhookDeliveryStatus::Unspecified,
        Some(database::types::WebhookDeliveryStatus::Accepted) => {
            crate::proto::WebhookDeliveryStatus::Accepted
        },
        Some(database::types::WebhookDeliveryStatus::Deduplicated) => {
            crate::proto::WebhookDeliveryStatus::Deduplicated
        },
        Some(database::types::WebhookDeliveryStatus::Duplicate) => {
            crate::proto::WebhookDeliveryStatus::Duplicate
        },
        Some(database::types::WebhookDeliveryStatus::Ignored) => {
            crate::proto::WebhookDeliveryStatus::Ignored
        },
        Some(database::types::WebhookDeliveryStatus::Rejected) => {
            crate::proto::WebhookDeliveryStatus::Rejected
        },
        Some(database::types::WebhookDeliveryStatus::BadRequest) => {
            crate::proto::WebhookDeliveryStatus::BadRequest
        },
        Some(database::types::WebhookDeliveryStatus::InvalidSignature) => {
            crate::proto::WebhookDeliveryStatus::InvalidSignature
        },
    }
}

fn proto_webhook_delivery(
    summary: &database::queries::github_webhook_deliveries::WebhookDeliverySummary,
) -> crate::proto::WebhookDelivery {
    crate::proto::WebhookDelivery {
        delivery_id: summary.delivery_id.as_str().to_owned(),
        event_name: summary.event_name.as_str().to_owned(),
        received_at: Some(crate::grpc::timestamp(summary.received_at)),
        status: proto_webhook_delivery_status(summary.status).into(),
        reason: summary.reason.clone(),
        http_status: summary.http_status.map(i32::from),
        project_id: summary.project_id.map(|id| *id),
        github_repo_id: summary.github_repo_id.map(|id| *id),
        action: summary.action.clone(),
        ref_name: summary.ref_name.clone(),
        head_sha: summary.head_sha.clone(),
        actor: summary.actor.clone(),
        run_id: summary.run_id.map(|id| *id),
        deduplicated_run_id: summary.deduplicated_run_id.map(|id| *id),
        job_id: summary.job_id.map(|id| *id),
        replayed_from_delivery_id: summary
            .replayed_from_delivery_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        payload_available: summary.payload_available,
        payload_expired: summary.payload_expired,
        payload_bytes: summary.payload_bytes,
        payload_expires_at: summary.payload_expires_at.map(crate::grpc::timestamp),
    }
}

fn parse_insight_metric(
    input: &crate::grpc::whole::public::InsightMetricInput,
) -> database::types::insights::InsightMetric {
    match input.metric {
        crate::grpc::whole::public::insight_metric_input::Metric::RunDurationP50(()) => {
            database::types::insights::InsightMetric::RunDurationP50
        },
        crate::grpc::whole::public::insight_metric_input::Metric::RunDurationP95(()) => {
            database::types::insights::InsightMetric::RunDurationP95
        },
        crate::grpc::whole::public::insight_metric_input::Metric::JobDurationP50(()) => {
            database::types::insights::InsightMetric::JobDurationP50
        },
        crate::grpc::whole::public::insight_metric_input::Metric::JobDurationP95(()) => {
            database::types::insights::InsightMetric::JobDurationP95
        },
        crate::grpc::whole::public::insight_metric_input::Metric::QueueWaitP50(()) => {
            database::types::insights::InsightMetric::QueueWaitP50
        },
        crate::grpc::whole::public::insight_metric_input::Metric::QueueWaitP95(()) => {
            database::types::insights::InsightMetric::QueueWaitP95
        },
        crate::grpc::whole::public::insight_metric_input::Metric::WorkerUtilisation(()) => {
            database::types::insights::InsightMetric::WorkerUtilisation
        },
        crate::grpc::whole::public::insight_metric_input::Metric::FailureRate(()) => {
            database::types::insights::InsightMetric::FailureRate
        },
        crate::grpc::whole::public::insight_metric_input::Metric::InfraFailureRate(()) => {
            database::types::insights::InsightMetric::InfraFailureRate
        },
        crate::grpc::whole::public::insight_metric_input::Metric::CodeFailureRate(()) => {
            database::types::insights::InsightMetric::CodeFailureRate
        },
        crate::grpc::whole::public::insight_metric_input::Metric::FlakyRate(()) => {
            database::types::insights::InsightMetric::FlakyRate
        },
        crate::grpc::whole::public::insight_metric_input::Metric::MutationClusterSurvivors(()) => {
            database::types::insights::InsightMetric::MutationClusterSurvivors
        },
    }
}

fn parse_insight_scope(
    input: crate::grpc::whole::public::InsightScope,
) -> Result<database::types::insights::InsightScope, tonic::Status> {
    match input.scope {
        crate::grpc::whole::public::insight_scope::Scope::Project(()) => {
            Ok(database::types::insights::InsightScope::Project)
        },
        crate::grpc::whole::public::insight_scope::Scope::CheckName(name) => {
            let parsed = database::types::JobName::try_from(name).map_err(|error| {
                tonic::Status::invalid_argument(format!("scope.check_name: {error}"))
            })?;
            Ok(database::types::insights::InsightScope::Check(parsed))
        },
        crate::grpc::whole::public::insight_scope::Scope::MachineName(name) => {
            let parsed = database::types::WorkerName::try_from(name).map_err(|error| {
                tonic::Status::invalid_argument(format!("scope.machine_name: {error}"))
            })?;
            Ok(database::types::insights::InsightScope::Machine(parsed))
        },
    }
}

fn format_date_iso(date: time::Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), u8::from(date.month()), date.day())
}

fn proto_insight_metric(metric: database::types::insights::InsightMetric) -> i32 {
    let value = match metric {
        database::types::insights::InsightMetric::RunDurationP50 => {
            crate::proto::InsightMetric::RunDurationP50
        },
        database::types::insights::InsightMetric::RunDurationP95 => {
            crate::proto::InsightMetric::RunDurationP95
        },
        database::types::insights::InsightMetric::JobDurationP50 => {
            crate::proto::InsightMetric::JobDurationP50
        },
        database::types::insights::InsightMetric::JobDurationP95 => {
            crate::proto::InsightMetric::JobDurationP95
        },
        database::types::insights::InsightMetric::QueueWaitP50 => {
            crate::proto::InsightMetric::QueueWaitP50
        },
        database::types::insights::InsightMetric::QueueWaitP95 => {
            crate::proto::InsightMetric::QueueWaitP95
        },
        database::types::insights::InsightMetric::WorkerUtilisation => {
            crate::proto::InsightMetric::WorkerUtilisation
        },
        database::types::insights::InsightMetric::FailureRate => {
            crate::proto::InsightMetric::FailureRate
        },
        database::types::insights::InsightMetric::InfraFailureRate => {
            crate::proto::InsightMetric::InfraFailureRate
        },
        database::types::insights::InsightMetric::CodeFailureRate => {
            crate::proto::InsightMetric::CodeFailureRate
        },
        database::types::insights::InsightMetric::FlakyRate => {
            crate::proto::InsightMetric::FlakyRate
        },
        database::types::insights::InsightMetric::MutationClusterSurvivors => {
            crate::proto::InsightMetric::MutationClusterSurvivors
        },
    };
    value.into()
}

fn proto_insight_scope(
    scope: &database::types::insights::InsightScope,
) -> crate::proto::InsightScope {
    let inner = match scope {
        database::types::insights::InsightScope::Project => {
            crate::proto::insight_scope::Scope::Project(())
        },
        database::types::insights::InsightScope::Check(name) => {
            crate::proto::insight_scope::Scope::CheckName(name.as_str().to_owned())
        },
        database::types::insights::InsightScope::Machine(name) => {
            crate::proto::insight_scope::Scope::MachineName(name.as_str().to_owned())
        },
    };
    crate::proto::InsightScope { scope: Some(inner) }
}

fn proto_insight_evaluation(
    evaluation: &database::types::insights::InsightEvaluation,
) -> crate::proto::InsightEvaluation {
    crate::proto::InsightEvaluation {
        result_value: evaluation.result_value().get(),
        window_start: Some(crate::grpc::timestamp(evaluation.window_start())),
        window_end: Some(crate::grpc::timestamp(evaluation.window_end())),
        sample_count: u32::try_from(*evaluation.sample_count())
            .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u32")),
        evaluated_at: Some(crate::grpc::timestamp(evaluation.evaluated_at())),
    }
}

fn proto_insight_signal_kind(kind: database::types::insights::InsightSignalKind) -> i32 {
    let value = match kind {
        database::types::insights::InsightSignalKind::Fuzz => crate::proto::InsightSignalKind::Fuzz,
        database::types::insights::InsightSignalKind::Mutation => {
            crate::proto::InsightSignalKind::Mutation
        },
        database::types::insights::InsightSignalKind::Logs => crate::proto::InsightSignalKind::Logs,
        database::types::insights::InsightSignalKind::Metrics => {
            crate::proto::InsightSignalKind::Metrics
        },
        database::types::insights::InsightSignalKind::Traces => {
            crate::proto::InsightSignalKind::Traces
        },
        database::types::insights::InsightSignalKind::Ci => crate::proto::InsightSignalKind::Ci,
    };
    value.into()
}

fn proto_insight_option_effort(effort: database::types::insights::OptionEffort) -> i32 {
    let value = match effort {
        database::types::insights::OptionEffort::Low => crate::proto::InsightOptionEffort::Low,
        database::types::insights::OptionEffort::Medium => {
            crate::proto::InsightOptionEffort::Medium
        },
        database::types::insights::OptionEffort::High => crate::proto::InsightOptionEffort::High,
    };
    value.into()
}

type HandedOff =
    (Box<database::queries::insights::Insight>, database::types::PositiveInteger, String);

pub(super) fn handed_off(
    outcome: features::insights::HandoffInsightOutcome,
) -> Result<HandedOff, tonic::Status> {
    match outcome {
        features::insights::HandoffInsightOutcome::Filed { insight, issue_number, issue_url } => {
            Ok((insight, issue_number, issue_url))
        },
        features::insights::HandoffInsightOutcome::NotFound => {
            Err(tonic::Status::not_found("insight not found"))
        },
        features::insights::HandoffInsightOutcome::NotOpenOrAlreadyFiled => {
            Err(tonic::Status::failed_precondition(
                "insight is not open or already has a linked GitHub issue",
            ))
        },
        features::insights::HandoffInsightOutcome::InvalidOptionIndex => {
            Err(tonic::Status::invalid_argument("option_index is out of range"))
        },
        features::insights::HandoffInsightOutcome::GithubNotConfigured => Err(
            tonic::Status::failed_precondition("GitHub App is not configured for issue hand-off"),
        ),
        features::insights::HandoffInsightOutcome::GithubError(message) => {
            Err(tonic::Status::unavailable(message))
        },
    }
}

fn proto_insight(insight: &database::queries::insights::Insight) -> crate::proto::Insight {
    let lifecycle = match &insight.lifecycle {
        database::types::insights::InsightLifecycle::Open { github_issue_number } => {
            crate::proto::insight::Lifecycle::Open(crate::proto::InsightOpenState {
                github_issue_number: github_issue_number.map(|number| {
                    u32::try_from(*number)
                        .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32"))
                }),
            })
        },
        database::types::insights::InsightLifecycle::Dismissed { github_issue_number } => {
            crate::proto::insight::Lifecycle::Dismissed(crate::proto::InsightDismissedState {
                github_issue_number: github_issue_number.map(|number| {
                    u32::try_from(*number)
                        .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32"))
                }),
            })
        },
        database::types::insights::InsightLifecycle::Tracking {
            github_issue_number,
            tracking_started_at,
        } => crate::proto::insight::Lifecycle::Tracking(crate::proto::InsightTrackingState {
            github_issue_number: u32::try_from(**github_issue_number)
                .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
            tracking_started_at: Some(crate::grpc::timestamp(*tracking_started_at)),
        }),
        database::types::insights::InsightLifecycle::Improved {
            github_issue_number,
            tracking_started_at,
            evaluation,
        } => crate::proto::insight::Lifecycle::Improved(crate::proto::InsightResolvedState {
            github_issue_number: u32::try_from(**github_issue_number)
                .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
            tracking_started_at: Some(crate::grpc::timestamp(*tracking_started_at)),
            evaluation: Some(proto_insight_evaluation(evaluation)),
        }),
        database::types::insights::InsightLifecycle::NoChange {
            github_issue_number,
            tracking_started_at,
            evaluation,
        } => crate::proto::insight::Lifecycle::NoChange(crate::proto::InsightResolvedState {
            github_issue_number: u32::try_from(**github_issue_number)
                .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
            tracking_started_at: Some(crate::grpc::timestamp(*tracking_started_at)),
            evaluation: Some(proto_insight_evaluation(evaluation)),
        }),
        database::types::insights::InsightLifecycle::Worse {
            github_issue_number,
            tracking_started_at,
            evaluation,
        } => crate::proto::insight::Lifecycle::Worse(crate::proto::InsightResolvedState {
            github_issue_number: u32::try_from(**github_issue_number)
                .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32")),
            tracking_started_at: Some(crate::grpc::timestamp(*tracking_started_at)),
            evaluation: Some(proto_insight_evaluation(evaluation)),
        }),
    };
    let evidence = crate::proto::InsightEvidence {
        summary: insight.evidence.summary().to_owned(),
        metric_name: insight.evidence.metric_name().map(str::to_owned),
        query: insight.evidence.query().map(str::to_owned),
        link: insight.evidence.link().map(str::to_owned),
        link_label: insight.evidence.link_label().map(str::to_owned),
        sample_count: insight.evidence.sample_count(),
        details: insight.evidence.details().to_vec(),
        affected_projects: insight
            .evidence
            .affected_projects()
            .iter()
            .map(|(_, slug)| slug.as_str().to_owned())
            .collect(),
    };
    let options = insight
        .options
        .as_slice()
        .iter()
        .map(|option| crate::proto::InsightOption {
            title: option.title().to_owned(),
            tradeoffs: option.tradeoffs().to_owned(),
            effort: proto_insight_option_effort(option.effort()),
            recommended: option.recommended(),
        })
        .collect();
    crate::proto::Insight {
        id: *insight.id,
        project_id: *insight.project_id,
        metric: proto_insight_metric(insight.target.metric()),
        scope: Some(proto_insight_scope(insight.target.scope())),
        title: insight.title.as_str().to_owned(),
        action: insight.action.as_str().to_owned(),
        baseline_value: insight.baseline_value.get(),
        baseline_window_start: Some(crate::grpc::timestamp(insight.baseline_window_start)),
        baseline_window_end: Some(crate::grpc::timestamp(insight.baseline_window_end)),
        baseline_sample_count: u32::try_from(*insight.baseline_sample_count)
            .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u32")),
        threshold_ratio: insight.threshold_ratio.get(),
        reflect_window_days: u32::try_from(insight.reflect_window_days.days())
            .unwrap_or_else(|_| unreachable!("ReflectWindowDays fits in u32")),
        reflect_min_runs: insight.reflect_min_runs.runs(),
        lifecycle: Some(lifecycle),
        created_at: Some(crate::grpc::timestamp(insight.created_at)),
        updated_at: Some(crate::grpc::timestamp(insight.updated_at)),
        signal_kind: proto_insight_signal_kind(insight.signal_kind),
        fingerprint: insight.fingerprint.as_ref().map(|fp| fp.as_str().to_owned()),
        summary: insight.summary.as_ref().map(|s| s.as_str().to_owned()),
        evidence: Some(evidence),
        options,
        expected_impact: insight.expected_impact.as_ref().map(|i| i.as_str().to_owned()),
        confidence: insight.confidence.get(),
        rank_score: insight.rank_score.get(),
        expiry_reason: insight.expiry_reason.as_deref().map(str::to_owned),
        previous_insight_id: insight.previous_insight_id.map(|id| *id),
        recheck_note: insight.recheck_note.as_deref().map(str::to_owned),
        resolved_at: insight.resolution.as_ref().map(|done| crate::grpc::timestamp(done.at)),
        resolved_reason: insight.resolution.as_ref().map(|done| (*done.reason).to_owned()),
        chosen_option: insight.chosen_option.as_ref().map(|c| c.as_str().to_owned()),
    }
}

fn proto_daily_duration(
    point: &features::performance::DailyDurationPoint,
) -> crate::proto::DailyDurationPoint {
    crate::proto::DailyDurationPoint {
        date: format_date_iso(point.date),
        sample_count: point.sample_count,
        p50_seconds: point.p50_seconds,
        p95_seconds: point.p95_seconds,
    }
}

fn parse_worker_update(
    request: crate::grpc::whole::public::UpdateWorkerRequest,
) -> Result<(database::types::WorkerId, database::queries::ci_workers::WorkerUpdate), tonic::Status>
{
    let worker_id = database::types::WorkerId::try_from(request.worker_id)
        .map_err(|_| tonic::Status::invalid_argument("worker_id must be positive"))?;
    let max_concurrency = request
        .max_concurrency
        .map(|raw| {
            i16::try_from(raw)
                .ok()
                .and_then(|value| database::types::ci::MaxConcurrency::try_new(value).ok())
                .ok_or_else(|| {
                    tonic::Status::invalid_argument("max_concurrency must be in 1..=256")
                })
        })
        .transpose()?;
    let labels = request
        .labels
        .map(|list| database::types::ci::Labels::parse(list.labels))
        .transpose()
        .map_err(|error| tonic::Status::invalid_argument(format!("labels: {error}")))?;
    let budget = parse_worker_budget(request.budget)?;
    let scheduling = match (request.clear_budget, budget, request.budget_leasing) {
        (true, Some(_), _) => {
            return Err(tonic::Status::invalid_argument(
                "cannot set budget and clear_budget together",
            ));
        },
        (true, None, Some(true)) => {
            return Err(tonic::Status::invalid_argument(
                "cannot enable budget_leasing and clear_budget together",
            ));
        },
        (true, None, None | Some(false)) => {
            database::queries::ci_workers::WorkerSchedulingUpdate::ClearBudget
        },
        (false, Some(budget), enable) => {
            database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget { budget, enable }
        },
        (false, None, Some(true)) => {
            database::queries::ci_workers::WorkerSchedulingUpdate::EnableBudget
        },
        (false, None, Some(false)) => {
            database::queries::ci_workers::WorkerSchedulingUpdate::SwitchToFixedSlots
        },
        (false, None, None) => database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
    };
    let patch = database::queries::ci_workers::WorkerUpdate {
        paused: request.paused,
        max_concurrency,
        labels,
        drain: request.drain,
        fallback: request.fallback,
        code_rule: parse_code_rule(request.code_rule)?,
        scheduling,
    };
    Ok((worker_id, patch))
}

fn proto_worker_status(status: database::types::WorkerStatus) -> i32 {
    let value = match status {
        database::types::WorkerStatus::Online => crate::proto::WorkerStatus::Online,
        database::types::WorkerStatus::Gated => crate::proto::WorkerStatus::Gated,
        database::types::WorkerStatus::Offline => crate::proto::WorkerStatus::Offline,
        database::types::WorkerStatus::Draining => crate::proto::WorkerStatus::Draining,
        database::types::WorkerStatus::Revoked => crate::proto::WorkerStatus::Revoked,
    };
    value.into()
}

fn proto_project_performance(
    perf: &features::performance::ProjectPerformance,
) -> crate::proto::GetProjectPerformanceResponse {
    crate::proto::GetProjectPerformanceResponse {
        project: Some(proto_project(&perf.project, None)),
        window_start: Some(crate::grpc::timestamp(perf.window_start)),
        window_end: Some(crate::grpc::timestamp(perf.window_end)),
        summary: Some(crate::proto::PerformanceSummary {
            total_runs: perf.summary.total_runs,
            run_p50_seconds: perf.summary.run_p50_seconds,
            run_p95_seconds: perf.summary.run_p95_seconds,
            queue_wait_p50_seconds: perf.summary.queue_wait_p50_seconds,
            queue_wait_p95_seconds: perf.summary.queue_wait_p95_seconds,
            total_terminal_jobs: perf.summary.total_terminal_jobs,
            infra_failures: perf.summary.infra_failures,
            code_failures: perf.summary.code_failures,
            infra_failure_rate: perf.summary.infra_failure_rate,
            code_failure_rate: perf.summary.code_failure_rate,
            flaky_pairs: perf.summary.flaky_pairs,
            evaluated_pairs: perf.summary.evaluated_pairs,
            flaky_rate: perf.summary.flaky_rate,
        }),
        run_duration_daily: perf.run_duration_daily.iter().map(proto_daily_duration).collect(),
        push_to_result: perf
            .push_to_result
            .iter()
            .map(|series| crate::proto::RunTimeSeries {
                sender: match series.sender {
                    features::performance::RunSender::Person => crate::proto::RunSender::Person,
                    features::performance::RunSender::Bot => crate::proto::RunSender::Bot,
                }
                .into(),
                daily: series
                    .daily
                    .iter()
                    .map(|point| crate::proto::DailyRunTimePoint {
                        date: format_date_iso(point.date),
                        sample_count: point.sample_count,
                        result_p50_seconds: point.result_p50_seconds,
                        result_p95_seconds: point.result_p95_seconds,
                        waiting_p50_seconds: point.waiting_p50_seconds,
                        running_p50_seconds: point.running_p50_seconds,
                    })
                    .collect(),
            })
            .collect(),
        check_duration_series: perf
            .check_duration_series
            .iter()
            .map(|series| crate::proto::CheckDurationSeries {
                check_name: series.check_name.clone(),
                sample_count: series.sample_count,
                p50_seconds: series.p50_seconds,
                p95_seconds: series.p95_seconds,
                infra_failures: series.infra_failures,
                code_failures: series.code_failures,
                evaluated_commits: series.evaluated_commits,
                flaky_commits: series.flaky_commits,
                daily: series.daily.iter().map(proto_daily_duration).collect(),
            })
            .collect(),
        queue_wait_daily: perf.queue_wait_daily.iter().map(proto_daily_duration).collect(),
        worker_utilisation: perf
            .worker_utilisation
            .iter()
            .map(|series| crate::proto::WorkerUtilisationSeries {
                worker_id: *series.worker_id,
                worker_name: series.worker_name.clone(),
                status: proto_worker_status(series.status),
                max_concurrency: series.max_concurrency,
                total_busy_seconds: series.total_busy_seconds,
                overall_utilisation: series.overall_utilisation,
                daily: series
                    .daily
                    .iter()
                    .map(|point| crate::proto::DailyWorkerUtilisation {
                        date: format_date_iso(point.date),
                        busy_seconds: point.busy_seconds,
                        capacity_seconds: point.capacity_seconds,
                        utilisation: point.utilisation,
                    })
                    .collect(),
            })
            .collect(),
        failure_rate_daily: perf
            .failure_rate_daily
            .iter()
            .map(|point| crate::proto::DailyFailurePoint {
                date: format_date_iso(point.date),
                total_jobs: point.total_jobs,
                succeeded_jobs: point.succeeded_jobs,
                infra_failures: point.infra_failures,
                code_failures: point.code_failures,
                infra_failure_rate: point.infra_failure_rate,
                code_failure_rate: point.code_failure_rate,
            })
            .collect(),
        flaky_rate_daily: perf
            .flaky_rate_daily
            .iter()
            .map(|point| crate::proto::DailyFlakyPoint {
                date: format_date_iso(point.date),
                evaluated_pairs: point.evaluated_pairs,
                flaky_pairs: point.flaky_pairs,
                flaky_rate: point.flaky_rate,
            })
            .collect(),
        flaky_checks: perf
            .flaky_checks
            .iter()
            .map(|item| crate::proto::FlakyCheckSummary {
                check_name: item.check_name.clone(),
                evaluated_commits: item.evaluated_commits,
                flaky_commits: item.flaky_commits,
                flaky_rate: item.flaky_rate,
            })
            .collect(),
        insights: perf.insights.iter().map(proto_insight).collect(),
    }
}

trait DrainLogs: Send {
    fn drain(&mut self) -> impl std::future::Future<Output = bool> + Send;
}

struct DatabaseLogDrainer {
    pool: database::Pool,
    job_id: database::types::JobId,
    cursor: Option<database::types::NonNegativeBigint>,
    sender: tokio::sync::mpsc::Sender<Result<crate::proto::StreamJobLogsResponse, tonic::Status>>,
}

impl DrainLogs for DatabaseLogDrainer {
    async fn drain(&mut self) -> bool {
        drain_log_pages(&self.pool, self.job_id, &mut self.cursor, &self.sender).await
    }
}

fn job_logs_watcher(
    opened: features::watch::Opened<features::ci_watch::JobLogsWatch>,
) -> Result<Option<features::watch::Watcher<features::ci_watch::JobLogsWatch>>, tonic::Status> {
    match opened {
        features::watch::Opened::Watching { watcher, .. } => Ok(watcher.into_active()),
        features::watch::Opened::NotFound => Err(tonic::Status::not_found("job not found")),
        features::watch::Opened::Refused(features::watch::Refused::Full) => {
            Err(tonic::Status::resource_exhausted("log stream limit reached"))
        },
        features::watch::Opened::Refused(features::watch::Refused::Stopping) => {
            Err(tonic::Status::unavailable("server is shutting down"))
        },
    }
}

async fn drive_job_logs_stream<D: DrainLogs>(
    watcher: Option<features::watch::Watcher<features::ci_watch::JobLogsWatch>>,
    job_id: database::types::JobId,
    sender: tokio::sync::mpsc::Sender<Result<crate::proto::StreamJobLogsResponse, tonic::Status>>,
    mut log_sink: D,
) {
    let mut active = watcher;
    while log_sink.drain().await {
        let Some(mut watcher) = active else {
            tracing::debug!(job_id = *job_id, "job log stream finished");
            return;
        };
        let next = tokio::select! {
            biased;
            () = sender.closed() => return,
            next = watcher.next() => next,
        };
        match next {
            Ok(_) => active = watcher.into_active(),
            Err(features::watch::End::Last) => {
                unreachable!("terminal cursors release their watcher before draining")
            },
            Err(features::watch::End::Stopped) => {
                if sender
                    .send(Err(tonic::Status::unavailable("server is shutting down")))
                    .await
                    .is_err()
                {
                    return;
                }
                return;
            },
            Err(features::watch::End::Idle | features::watch::End::Gone) => return,
        }
    }
}

async fn drain_log_pages(
    pool: &database::Pool,
    job_id: database::types::JobId,
    cursor: &mut Option<database::types::NonNegativeBigint>,
    sender: &tokio::sync::mpsc::Sender<Result<crate::proto::StreamJobLogsResponse, tonic::Status>>,
) -> bool {
    let page_limit = std::num::NonZeroU16::new(database::queries::ci_runs::LOG_CHUNKS_PAGE_MAX)
        .unwrap_or_else(|| unreachable!());
    for _ in 0..JOB_LOG_PAGES_MAX {
        let batch = database::within(
            database::Budget::of(1),
            features::ci_runs::read_log_chunks(pool, job_id, *cursor, page_limit),
        )
        .await;
        let chunks = match batch {
            Ok(chunks) => chunks,
            Err(error) => {
                if sender.send(Err(crate::grpc::database_status(&error))).await.is_err() {
                    tracing::debug!(job_id = *job_id, "log stream client closed before error send");
                }
                return false;
            },
        };
        let count = chunks.len();
        for chunk in chunks {
            if let Some(prev) = *cursor {
                assert!(*chunk.seq > *prev, "log chunk seq must advance strictly");
            }
            *cursor = Some(chunk.seq);
            let msg = crate::proto::StreamJobLogsResponse { chunk: Some(proto_log_chunk(&chunk)) };
            if sender.send(Ok(msg)).await.is_err() {
                return false;
            }
        }
        if count < usize::from(page_limit.get()) {
            return true;
        }
    }
    true
}

fn proto_junit_test_report(
    report: features::junit::JunitTestReport,
) -> crate::proto::JunitTestReport {
    crate::proto::JunitTestReport {
        passed: report.passed,
        failed: report.failed,
        errored: report.errored,
        skipped: report.skipped,
        duration_ms: report.duration_ms,
        suites: report
            .suites
            .into_iter()
            .map(|suite| crate::proto::JunitSuiteSummary {
                name: suite.name,
                passed: suite.passed,
                failed: suite.failed,
                errored: suite.errored,
                skipped: suite.skipped,
                duration_ms: suite.duration_ms,
            })
            .collect(),
        failures: report
            .failures
            .into_iter()
            .map(|failure| crate::proto::JunitTestFailure {
                suite: failure.suite,
                classname: failure.classname,
                name: failure.name,
                kind: match failure.kind {
                    features::junit::JunitFailureKind::Failure => {
                        crate::proto::JunitFailureKind::Failure.into()
                    },
                    features::junit::JunitFailureKind::Error => {
                        crate::proto::JunitFailureKind::Error.into()
                    },
                },
                duration_ms: failure.duration_ms,
                message: failure.message,
                trace: failure.trace,
                trace_truncated: failure.trace_truncated,
                artifact_public_id: failure.artifact_public_id,
            })
            .collect(),
        truncated_failures: report.truncated_failures,
        warnings: report.warnings,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn control_jobs_reject_a_batch_dictionary_for_mutation() {
        let job = crate::grpc::whole::public::NewJobInput {
            name: "mutants".to_owned(),
            kind: crate::grpc::whole::public::JobKindInput {
                kind: crate::grpc::whole::public::job_kind_input::Kind::Mutation(()),
            },
            depends_on: vec![],
            required_arch: crate::grpc::whole::public::WorkerArchInput {
                arch: crate::grpc::whole::public::worker_arch_input::Arch::X8664(()),
            },
            required_labels: vec![],
            spec_json: serde_json::json!({"dictionary": "/dict/parser.dict"}).to_string(),
            max_attempts: None,
            reuse_key: None,
        };
        let Err(error) = super::parse_new_jobs(vec![job]) else {
            panic!("a mutation cannot use a fuzz dictionary");
        };
        assert_eq!(error.code(), tonic::Code::InvalidArgument);
        assert!(error.message().contains("spec_json.dictionary"));
    }

    struct CheckPermitDrainer {
        hub: features::watch::Hub<features::ci_watch::JobLogsWatch>,
        permit_free_during_drain: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl super::DrainLogs for CheckPermitDrainer {
        fn drain(&mut self) -> impl std::future::Future<Output = bool> + Send {
            self.permit_free_during_drain
                .store(self.hub.available_permits() == 1, std::sync::atomic::Ordering::SeqCst);
            std::future::ready(true)
        }
    }

    fn cursor_for(
        job_state: database::types::JobState,
    ) -> database::queries::ci_runs::JobLogCursor {
        database::queries::ci_runs::JobLogCursor {
            job_state,
            run_version: database::types::PositiveBigint::try_from(1).unwrap(),
            latest_seq: Some(database::types::NonNegativeBigint::try_from(42).unwrap()),
        }
    }

    #[test]
    fn a_budget_report_is_one_of_unsupported_limited_by_the_node_or_set_by_the_owner() {
        let limit = |cores_millicores| crate::grpc::whole::public::WorkerBudgetLimit {
            cores_millicores,
            memory_mib: 9_391,
        };
        let owner = || crate::grpc::whole::public::OwnerBudgetReport {
            applies: crate::grpc::whole::public::owner_budget_report::Applies::Away(
                crate::grpc::whole::public::WorkerBudget {
                    cores_millicores: 8_000,
                    memory_mib: 8_192,
                    max_jobs: None,
                    memory_floor_mib: None,
                },
            ),
        };
        let parse = |supports, owner, limit| {
            super::parse_budget_report(supports, owner, limit)
                .map_err(|status| status.message().to_owned())
        };
        assert_eq!(
            parse(false, None, None),
            Ok(database::queries::ci_workers::WorkerBudgetReport::Unsupported)
        );
        assert_eq!(
            parse(true, None, None),
            Ok(database::queries::ci_workers::WorkerBudgetReport::Supported { limit: None })
        );
        assert!(matches!(
            parse(true, None, Some(limit(8_705))),
            Ok(database::queries::ci_workers::WorkerBudgetReport::Supported { limit: Some(_) })
        ));
        assert!(matches!(
            parse(true, Some(owner()), None),
            Ok(database::queries::ci_workers::WorkerBudgetReport::SetByOwner(_))
        ));
        for (supports, owner, limit, reason) in [
            (false, Some(owner()), None, "owner_budget requires"),
            (false, None, Some(limit(8_705)), "budget_limit requires"),
            (true, Some(owner()), Some(limit(8_705)), "cannot be reported together"),
            (true, None, Some(limit(999)), "must be in 1000..=256000"),
        ] {
            let refusal = parse(supports, owner, limit).unwrap_err();
            assert!(refusal.contains(reason), "{refusal}");
        }
    }

    #[tokio::test]
    async fn stream_job_logs_releases_permit_before_draining_terminal_job() {
        let terminal_states = [
            database::types::JobState::Succeeded,
            database::types::JobState::Failed,
            database::types::JobState::Cancelled,
            database::types::JobState::TimedOut,
            database::types::JobState::WorkerLost,
            database::types::JobState::Crashed,
            database::types::JobState::Incomplete,
            database::types::JobState::Preempted,
        ];

        for state in terminal_states {
            let mut builder = features::watch::Builder::bounded(
                std::num::NonZeroUsize::new(1).unwrap(),
                std::time::Duration::from_secs(60),
            );
            let hub = builder.hub::<features::ci_watch::JobLogsWatch>();
            let _watches = builder.build();
            let job_id = database::types::JobId::try_from(101).unwrap();

            assert_eq!(hub.available_permits(), 1);
            let opened = hub.open_for_test(&job_id, cursor_for(state));
            assert_eq!(hub.available_permits(), 0, "open holds the single watch permit");

            let watcher = super::job_logs_watcher(opened).unwrap();
            assert!(watcher.is_none(), "terminal state {state:?} must drop watcher immediately");
            assert_eq!(
                hub.available_permits(),
                1,
                "terminal state {state:?} must release watch permit before drain_log_pages starts"
            );

            let (sender, _receiver) = tokio::sync::mpsc::channel(4);
            let permit_free_during_drain =
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let drainer = CheckPermitDrainer {
                hub: hub.clone(),
                permit_free_during_drain: std::sync::Arc::clone(&permit_free_during_drain),
            };
            super::drive_job_logs_stream(watcher, job_id, sender, drainer).await;
            assert!(
                permit_free_during_drain.load(std::sync::atomic::Ordering::SeqCst),
                "watch permit must already be available while draining terminal state {state:?}"
            );
        }
    }

    #[tokio::test]
    async fn stream_job_logs_keeps_permit_for_active_job_until_watcher_dropped() {
        let active_states = [
            database::types::JobState::Queued,
            database::types::JobState::Leased,
            database::types::JobState::Running,
            database::types::JobState::Stopping,
        ];

        for state in active_states {
            let mut builder = features::watch::Builder::bounded(
                std::num::NonZeroUsize::new(1).unwrap(),
                std::time::Duration::from_secs(60),
            );
            let hub = builder.hub::<features::ci_watch::JobLogsWatch>();
            let _watches = builder.build();
            let job_id = database::types::JobId::try_from(202).unwrap();

            let opened = hub.open_for_test(&job_id, cursor_for(state));
            let watcher = super::job_logs_watcher(opened).unwrap();
            assert!(watcher.is_some(), "active state {state:?} must retain watcher");
            assert_eq!(hub.available_permits(), 0, "active state {state:?} must hold permit");
            drop(watcher);
            assert_eq!(hub.available_permits(), 1, "dropping watcher must release permit");
        }
    }

    fn parse_list_runs_filters(
        request: crate::proto::ListRunsRequest,
    ) -> Result<database::queries::ci_runs::RunListFilters, tonic::Status> {
        let request = crate::grpc::whole::request(tonic::Request::new(request))?;
        super::parse_list_runs_filters(request.into_inner())
    }

    #[test]
    fn proto_worker_maps_budget_reservation() {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let budget = database::queries::ci_workers::WorkerBudget::try_from_raw(
            12_000,
            24_576,
            Some(8),
            Some(4_096),
        )
        .unwrap();
        let mut worker = database::queries::ci_workers::Worker {
            id: database::types::WorkerId::try_from(7).unwrap(),
            name: database::types::WorkerName::try_from("nix-builder-01".to_owned()).unwrap(),
            lifecycle: database::queries::ci_workers::WorkerLifecycle::Online {
                paused: false,
                accepting_work: true,
            },
            target: database::types::ci::WorkerTarget::from_parts(
                database::types::WorkerOs::Linux,
                database::types::WorkerArch::X86_64,
            )
            .unwrap(),
            hardware: Box::new(database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(16).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(32_768).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(180_000).unwrap(),
            }),
            headroom: None,
            capabilities: database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: false },
                false,
                false,
            ),
            labels: database::types::ci::Labels::parse(Vec::new()).unwrap(),
            max_concurrency: database::types::ci::MaxConcurrency::try_new(4).unwrap(),
            blocked_ci_slots: None,
            scheduling: Box::new(database::queries::ci_workers::WorkerScheduling::Budget {
                budget,
                reservation: Some(database::queries::ci_workers::WorkerBudgetReservation {
                    job_id: database::types::JobId::try_from(412).unwrap(),
                    skips: database::types::PositiveSmallint::try_from(4).unwrap(),
                }),
            }),
            supports_budget_leasing: true,
            owner_budget: None,
            budget_limit: None,
            nix_daemon_memory: None,
            fallback: false,
            code_rule: Box::new(database::types::ci::CodeRule::AnyRun),
            created_at: now,
            last_heartbeat_at: now,
        };
        let mapped = super::proto_worker(&worker, now);
        assert_eq!(
            mapped.budget_reservation,
            Some(crate::proto::WorkerBudgetReservation { job_id: 412, skips: 4 }),
        );

        *worker.scheduling = database::queries::ci_workers::WorkerScheduling::FixedSlots {
            saved_budget: Some(budget),
        };
        let fixed = super::proto_worker(&worker, now);
        assert_eq!(fixed.budget_reservation, None);
    }

    #[test]
    fn parse_list_runs_filters_accepts_valid_inputs_and_normalizes_refs_and_shas() {
        let parsed = parse_list_runs_filters(crate::proto::ListRunsRequest {
            project_id: Some(42),
            state: Some(crate::proto::RunState::Failed.into()),
            ref_name: Some(" main ".to_owned()),
            trigger_event: Some(crate::proto::RunTriggerEvent::PullRequest.into()),
            actor: Some(" dependabot[bot] ".to_owned()),
            head_sha: Some(" A1B2C3D ".to_owned()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(parsed.project_id, Some(database::types::ProjectId::try_from(42).unwrap()));
        assert_eq!(parsed.state, Some(database::types::RunState::Failed));
        assert_eq!(
            parsed.ref_name,
            Some(database::types::GitRefName::try_from("refs/heads/main").unwrap()),
        );
        assert_eq!(parsed.trigger_event, Some(database::types::RunTriggerEvent::PullRequest));
        assert_eq!(
            parsed.actor,
            Some(database::types::GithubActor::try_from("dependabot[bot]").unwrap()),
        );
        assert_eq!(parsed.head_sha, Some(database::types::CommitPrefix::new("a1b2c3d").unwrap()),);

        let full_ref = parse_list_runs_filters(crate::proto::ListRunsRequest {
            ref_name: Some("refs/tags/v1.0.0".to_owned()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            full_ref.ref_name,
            Some(database::types::GitRefName::try_from("refs/tags/v1.0.0").unwrap()),
        );
    }

    #[test]
    fn parse_list_runs_filters_rejects_invalid_enums_refs_actors_and_shas() {
        let reject = |request, field: &str| {
            let error = parse_list_runs_filters(request).unwrap_err();
            assert_eq!(error.code(), tonic::Code::InvalidArgument);
            assert!(error.message().contains(field), "{error}");
        };
        reject(
            crate::proto::ListRunsRequest { project_id: Some(0), ..Default::default() },
            "project_id",
        );

        for value in [0, -1, i32::MAX] {
            reject(
                crate::proto::ListRunsRequest { state: Some(value), ..Default::default() },
                "state",
            );
            reject(
                crate::proto::ListRunsRequest { trigger_event: Some(value), ..Default::default() },
                "trigger_event",
            );
        }

        for invalid_ref in ["", "   ", "main..other", "bad ref"] {
            reject(
                crate::proto::ListRunsRequest {
                    ref_name: Some(invalid_ref.to_owned()),
                    ..Default::default()
                },
                "ref_name",
            );
        }

        for invalid_actor in ["", "-leading", "two--hyphens", "bad actor"] {
            reject(
                crate::proto::ListRunsRequest {
                    actor: Some(invalid_actor.to_owned()),
                    ..Default::default()
                },
                "actor",
            );
        }

        for invalid_sha in ["", "abc", "zzzz", &"a".repeat(41)] {
            reject(
                crate::proto::ListRunsRequest {
                    head_sha: Some(invalid_sha.to_owned()),
                    ..Default::default()
                },
                "head_sha",
            );
        }
    }

    fn sample_run_record(
        lifecycle: database::queries::ci_runs::RunLifecycle,
    ) -> database::queries::ci_runs::RunRecord {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        database::queries::ci_runs::RunRecord {
            id: database::types::RunId::try_from(4821).unwrap(),
            public_id: "01900000-0000-7000-8000-000000004821"
                .parse::<database::types::Uuidv7>()
                .unwrap(),
            project_id: database::types::ProjectId::try_from(7).unwrap(),
            trigger: database::queries::ci_runs::RecordedRunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            priority: database::types::ci::RunPriority::Normal,
            lifecycle,
            activity: database::queries::ci_runs::RunActivity::starting_at(now),
            version: database::types::PositiveBigint::try_from(1).unwrap(),
            annotations_version: database::types::NonNegativeBigint::try_from(0).unwrap(),
            root_flake_has_x86_64_linux_checks: Some(true),
            github_check_run_id: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn proto_run_populates_superseded_by_run_id_only_when_superseded_with_replacement() {
        let finished_at = time::OffsetDateTime::from_unix_timestamp(1_700_000_060).unwrap();
        let replacement = database::types::RunId::try_from(4824).unwrap();

        let superseded_with_id = super::proto_run(&sample_run_record(
            database::queries::ci_runs::RunLifecycle::Cancelled {
                started_at: None,
                finished_at,
                reason: database::queries::ci_runs::RunCancellation::Superseded {
                    by_run_id: Some(replacement),
                },
            },
        ));
        assert_eq!(superseded_with_id.state, i32::from(crate::proto::RunState::Cancelled));
        assert_eq!(
            superseded_with_id.cancel_reason,
            Some(i32::from(crate::proto::RunCancelReason::Superseded)),
        );
        assert_eq!(superseded_with_id.superseded_by_run_id, Some(4824));

        let superseded_without_id = super::proto_run(&sample_run_record(
            database::queries::ci_runs::RunLifecycle::Cancelled {
                started_at: None,
                finished_at,
                reason: database::queries::ci_runs::RunCancellation::Superseded { by_run_id: None },
            },
        ));
        assert_eq!(
            superseded_without_id.cancel_reason,
            Some(i32::from(crate::proto::RunCancelReason::Superseded)),
        );
        assert_eq!(superseded_without_id.superseded_by_run_id, None);

        for reason in [
            database::queries::ci_runs::RunCancellation::UserRequested,
            database::queries::ci_runs::RunCancellation::Timeout,
            database::queries::ci_runs::RunCancellation::Untrusted,
        ] {
            let cancelled = super::proto_run(&sample_run_record(
                database::queries::ci_runs::RunLifecycle::Cancelled {
                    started_at: None,
                    finished_at,
                    reason,
                },
            ));
            assert_eq!(cancelled.superseded_by_run_id, None, "unexpected id for {reason:?}");
        }

        let pending =
            super::proto_run(&sample_run_record(database::queries::ci_runs::RunLifecycle::Pending));
        assert_eq!(pending.superseded_by_run_id, None);
    }

    #[test]
    fn proto_project_populates_config_sync_error_fields() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let error_at = time::OffsetDateTime::from_unix_timestamp(1_700_000_123).unwrap();
        let project = database::queries::ci_projects::Project {
            id: database::types::ProjectId::try_from(7).unwrap(),
            slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
            github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
            github_repo: database::types::GithubRepoName::try_from("garimpo").unwrap(),
            github_repo_id: Some(database::types::PositiveBigint::try_from(1001).unwrap()),
            installation_id: Some(database::types::PositiveBigint::try_from(42).unwrap()),
            default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
            visibility: database::types::ProjectVisibility::Public,
            mode: database::types::ProjectMode::Gate,
            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
            default_labels: database::types::ci::Labels::empty(),
            config_override_toml: None,
            cache_name: None,
            cache_push_branches: database::types::ci::CachePushBranches::default(),
            enabled: true,
            managed_in_git: true,
            hold_bot_pull_requests: false,
            before_merge_check: false,
            created_at: now,
            updated_at: now,
        };

        let mut listed = database::queries::ci_projects::ListedProject {
            project,
            last_run_has_x86_64_linux_checks: Some(true),
            config_sync_error: Some(database::queries::ci_projects::ConfigSyncError {
                message: "parse error at line 14: unknown field".to_owned(),
                at: error_at,
            }),
        };
        let mapped = super::proto_listed_project(&listed);
        assert_eq!(
            mapped.config_sync_error.as_deref(),
            Some("parse error at line 14: unknown field"),
        );
        assert_eq!(mapped.config_sync_error_at, Some(crate::grpc::timestamp(error_at)));

        listed.config_sync_error = None;
        let mapped_clean = super::proto_listed_project(&listed);
        assert_eq!(mapped_clean, super::proto_project(&listed.project, Some(true)));
        assert_eq!(mapped_clean.config_sync_error, None);
        assert_eq!(mapped_clean.config_sync_error_at, None);
    }

    #[test]
    fn proto_job_maps_skipped_lifecycle_to_skipped_state() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let finished_at = time::OffsetDateTime::from_unix_timestamp(1_700_000_042).unwrap();
        let name = database::types::JobName::try_from("integration-tests".to_owned()).unwrap();
        let depends_on =
            database::types::ci::JobDependencies::parse(vec!["build".to_owned()], &name).unwrap();
        let job = database::queries::ci_runs::JobRecord {
            failure_cause: None,
            failure_line: None,
            id: database::types::JobId::try_from(11).unwrap(),
            public_id: "01900000-0000-7000-8000-000000000011"
                .parse::<database::types::Uuidv7>()
                .unwrap(),
            run_id: database::types::RunId::try_from(7).unwrap(),
            name,
            kind: database::types::JobKind::Step,
            depends_on,
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::empty(),
            spec_json: database::types::ci::JobSpecJson::try_new(serde_json::json!({})).unwrap(),
            lifecycle: database::queries::ci_runs::JobLifecycle::Skipped {
                reason: database::queries::ci_runs::SkipReason::Condition,
                finished_at,
            },
            attempt: database::types::NonNegativeSmallint::try_from(0).unwrap(),
            max_attempts: database::types::ci::MaxAttempts::DEFAULT,
            automatic_retries: None,
            lost_on_workers: None,
            placement: None,
            github_check_run_id: None,
            created_at: now,
            updated_at: finished_at,
        };

        let mapped = super::proto_job(&job);
        assert_eq!(mapped.state, i32::from(crate::proto::JobState::Skipped));
        assert_eq!(mapped.finished_at, Some(crate::grpc::timestamp(finished_at)));
        assert_eq!(mapped.started_at, None);
        assert_eq!(mapped.worker_id, None);
        assert_eq!(mapped.exit_code, None);
        assert_eq!(mapped.depends_on, ["build"]);
        assert_eq!(mapped.summary_markdown.as_deref(), Some("The step condition did not match."));
        let mut replaced = job;
        replaced.lifecycle = database::queries::ci_runs::JobLifecycle::Skipped {
            reason: database::queries::ci_runs::SkipReason::Replaced(
                database::types::RunId::try_from(42).unwrap(),
            ),
            finished_at,
        };
        let mapped = super::proto_job(&replaced);
        assert_eq!(mapped.replaced_by_run_id, Some(42));
        assert_eq!(mapped.summary_markdown.as_deref(), Some("Replaced by run #42."));
    }

    #[test]
    fn dispatch_inputs_cache_expires_entries_and_enforces_capacity_bound() {
        let mut cache = super::DispatchInputsCache::default();
        let project = database::types::ProjectId::try_from(1).unwrap();
        let t0 = tokio::time::Instant::now();
        let specs = project_config::parse_ci_toml_dispatch_inputs(
            "[inputs.env]\ntype = \"string\"\ndefault = \"staging\"\n",
        )
        .unwrap();

        let first_key = (project, "main".to_owned());
        cache.insert(first_key.clone(), specs.clone(), t0);
        assert_eq!(cache.get(&first_key, t0), Some(specs.clone()));
        assert_eq!(cache.get(&first_key, t0 + super::DISPATCH_INPUTS_CACHE_TTL), None);

        for index in 0..=super::DISPATCH_INPUTS_CACHE_ENTRIES_MAX {
            let key = (project, format!("branch-{index}"));
            let stamp = t0 + std::time::Duration::from_millis(u64::try_from(index).unwrap());
            cache.insert(key, specs.clone(), stamp);
        }
        assert_eq!(cache.entries.len(), super::DISPATCH_INPUTS_CACHE_ENTRIES_MAX);
        assert_eq!(cache.get(&(project, "branch-0".to_owned()), t0), None);
        let newest = (project, format!("branch-{}", super::DISPATCH_INPUTS_CACHE_ENTRIES_MAX));
        assert_eq!(cache.get(&newest, t0), Some(specs));
    }

    fn sample_job_record(
        id: i64,
        name: &str,
        depends_on: Vec<&str>,
        spec_json: serde_json::Value,
        lifecycle: database::queries::ci_runs::JobLifecycle,
    ) -> database::queries::ci_runs::JobRecord {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let job_name = database::types::JobName::try_from(name).unwrap();
        let deps: Vec<String> = depends_on.into_iter().map(str::to_owned).collect();
        database::queries::ci_runs::JobRecord {
            failure_cause: None,
            failure_line: None,
            id: database::types::JobId::try_from(id).unwrap(),
            public_id: "01900000-0000-7000-8000-000000004822"
                .parse::<database::types::Uuidv7>()
                .unwrap(),
            run_id: database::types::RunId::try_from(4821).unwrap(),
            depends_on: database::types::ci::JobDependencies::parse(deps, &job_name).unwrap(),
            name: job_name,
            kind: database::types::JobKind::Step,
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::empty(),
            spec_json: database::types::ci::JobSpecJson::try_new(spec_json).unwrap(),
            lifecycle,
            attempt: database::types::NonNegativeSmallint::try_from(0).unwrap(),
            max_attempts: database::types::ci::MaxAttempts::try_new(3).unwrap(),
            automatic_retries: None,
            lost_on_workers: None,
            placement: None,
            github_check_run_id: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn proto_run_jobs_maps_skipped_and_blocked_downstream_jobs() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let finished_at = time::OffsetDateTime::from_unix_timestamp(1_700_000_060).unwrap();
        let failed_run = sample_run_record(database::queries::ci_runs::RunLifecycle::Failed {
            started_at: now,
            finished_at,
            cause: None,
        });
        let cancelled_run =
            sample_run_record(database::queries::ci_runs::RunLifecycle::Cancelled {
                started_at: Some(now),
                finished_at,
                reason: database::queries::ci_runs::RunCancellation::UserRequested,
            });
        let worker_id = database::types::WorkerId::try_from(7).unwrap();
        let lease_id = database::types::LeaseId::try_from(1).unwrap();
        let jobs = vec![
            sample_job_record(
                1,
                "build-worker",
                vec![],
                serde_json::json!({}),
                database::queries::ci_runs::JobLifecycle::Failed {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at,
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
            ),
            sample_job_record(
                2,
                "integration-tests",
                vec!["build-worker"],
                serde_json::json!({}),
                database::queries::ci_runs::JobLifecycle::Cancelled {
                    leased_by: None,
                    started_at: None,
                    finished_at,
                    summary_markdown: None,
                },
            ),
            sample_job_record(
                3,
                "condition-only",
                vec![],
                serde_json::json!({}),
                database::queries::ci_runs::JobLifecycle::Skipped {
                    reason: database::queries::ci_runs::SkipReason::Condition,
                    finished_at,
                },
            ),
            sample_job_record(
                4,
                "advisory-lint",
                vec![],
                serde_json::json!({"ci_toml_step": "advisory-lint", "allow_failure": true}),
                database::queries::ci_runs::JobLifecycle::Failed {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at,
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
            ),
            sample_job_record(
                5,
                "after-advisory",
                vec!["advisory-lint"],
                serde_json::json!({}),
                database::queries::ci_runs::JobLifecycle::Cancelled {
                    leased_by: None,
                    started_at: None,
                    finished_at,
                    summary_markdown: None,
                },
            ),
            sample_job_record(
                6,
                "always-cleanup",
                vec!["build-worker"],
                serde_json::json!({"ci_toml_step": "always-cleanup", "when_status": "always"}),
                database::queries::ci_runs::JobLifecycle::Cancelled {
                    leased_by: None,
                    started_at: None,
                    finished_at,
                    summary_markdown: None,
                },
            ),
        ];

        let empty_waits = database::queries::ci_runs::JobWaitReasons::new();
        let empty_measured = database::queries::job_resources::JobMeasuredSizes::new();
        let empty_expected = database::queries::job_resources::JobExpectedSizes::new();
        let no_earlier_attempts = database::queries::retries::EarlierAttempts::new();
        let mapped_failed = super::proto_run_jobs(
            &failed_run,
            &jobs,
            &empty_waits,
            &empty_measured,
            &empty_expected,
            &no_earlier_attempts,
        );
        assert_eq!(mapped_failed[0].state, i32::from(crate::proto::JobState::Failed));
        assert_eq!(mapped_failed[1].state, i32::from(crate::proto::JobState::Skipped));
        assert_eq!(mapped_failed[2].state, i32::from(crate::proto::JobState::Skipped));
        assert_eq!(mapped_failed[3].state, i32::from(crate::proto::JobState::Failed));
        assert_eq!(mapped_failed[4].state, i32::from(crate::proto::JobState::Cancelled));
        assert_eq!(mapped_failed[5].state, i32::from(crate::proto::JobState::Cancelled));

        let mapped_cancelled = super::proto_run_jobs(
            &cancelled_run,
            &jobs,
            &empty_waits,
            &empty_measured,
            &empty_expected,
            &no_earlier_attempts,
        );
        assert_eq!(mapped_cancelled[1].state, i32::from(crate::proto::JobState::Cancelled));
        assert_eq!(mapped_cancelled[2].state, i32::from(crate::proto::JobState::Skipped));
        assert_eq!(mapped_cancelled[4].state, i32::from(crate::proto::JobState::Cancelled));
        assert_eq!(mapped_cancelled[5].state, i32::from(crate::proto::JobState::Cancelled));
    }

    #[test]
    fn proto_job_maps_retry_at_and_lost_lease_fields() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let retry_at = now + time::Duration::seconds(60);
        let lost = database::types::ci::LostWorkers::parse(vec!["builder-02".to_owned()]).unwrap();
        let mut job = sample_job_record(
            10,
            "cargo-test",
            vec![],
            serde_json::json!({}),
            database::queries::ci_runs::JobLifecycle::Queued {
                last_lease_id: Some(database::types::LeaseId::try_from(2).unwrap()),
                retry_at: Some(retry_at),
            },
        );
        job.lost_on_workers = Some(lost);

        let mapped = super::proto_job(&job);
        assert_eq!(mapped.retry_at, Some(crate::grpc::timestamp(retry_at)));
        assert_eq!(mapped.lost_on_workers, vec!["builder-02"]);
        assert!(!mapped.lost_lease_terminal);

        job.lifecycle = database::queries::ci_runs::JobLifecycle::WorkerLost {
            worker_id: database::types::WorkerId::try_from(3).unwrap(),
            lease_id: database::types::LeaseId::try_from(3).unwrap(),
            started_at: Some(now),
            finished_at: retry_at,
            reason: database::queries::ci_runs::WorkerLostReason::LeaseLost {
                summary_markdown: None,
            },
        };
        let terminal = super::proto_job(&job);
        assert_eq!(terminal.retry_at, None);
        assert_eq!(terminal.lost_on_workers, vec!["builder-02"]);
        assert!(terminal.lost_lease_terminal);
    }

    #[test]
    fn proto_worker_maps_fallback_flag() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let worker = database::queries::ci_workers::Worker {
            id: database::types::WorkerId::try_from(7).unwrap(),
            name: database::types::WorkerName::try_from("builder-fallback".to_owned()).unwrap(),
            lifecycle: database::queries::ci_workers::WorkerLifecycle::Online {
                paused: false,
                accepting_work: true,
            },
            target: database::types::ci::WorkerTarget::X86_64Linux,
            hardware: Box::new(database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(8).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(16_384).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(100_000).unwrap(),
            }),
            capabilities: database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Absent,
                false,
                false,
            ),
            labels: database::types::ci::Labels::empty(),
            max_concurrency: database::types::ci::MaxConcurrency::try_new(4).unwrap(),
            blocked_ci_slots: None,
            headroom: None,
            scheduling: Box::new(database::queries::ci_workers::WorkerScheduling::FixedSlots {
                saved_budget: None,
            }),
            supports_budget_leasing: false,
            owner_budget: None,
            budget_limit: None,
            nix_daemon_memory: None,
            fallback: true,
            code_rule: Box::new(database::types::ci::CodeRule::AnyRun),
            created_at: now,
            last_heartbeat_at: now,
        };
        let mapped = super::proto_worker(&worker, now);
        assert!(mapped.fallback);
    }

    #[test]
    fn parse_worker_update_propagates_fallback() {
        let base = crate::grpc::whole::public::UpdateWorkerRequest {
            worker_id: 7,
            paused: None,
            max_concurrency: None,
            labels: None,
            drain: None,
            budget_leasing: None,
            budget: None,
            clear_budget: false,
            code_rule: None,
            fallback: Some(true),
        };
        let (worker_id, patch) = super::parse_worker_update(base).unwrap();
        assert_eq!(*worker_id, 7);
        assert_eq!(patch.fallback, Some(true));

        let cleared = crate::grpc::whole::public::UpdateWorkerRequest {
            worker_id: 7,
            paused: None,
            max_concurrency: None,
            labels: None,
            drain: None,
            budget_leasing: None,
            budget: None,
            clear_budget: false,
            code_rule: None,
            fallback: Some(false),
        };
        let (_, patch) = super::parse_worker_update(cleared).unwrap();
        assert_eq!(patch.fallback, Some(false));

        let omitted = crate::grpc::whole::public::UpdateWorkerRequest {
            worker_id: 7,
            paused: None,
            max_concurrency: None,
            labels: None,
            drain: None,
            budget_leasing: None,
            budget: None,
            clear_budget: false,
            code_rule: None,
            fallback: None,
        };
        let (_, patch) = super::parse_worker_update(omitted).unwrap();
        assert_eq!(patch.fallback, None);
    }

    struct BlockingCloneTokenMinter {
        entered: std::sync::Arc<tokio::sync::Notify>,
        gate: std::sync::Arc<tokio::sync::Notify>,
    }

    impl features::github::CloneTokenMinter for BlockingCloneTokenMinter {
        fn mint_clone_token<'a>(
            &'a self,
            _: &'a database::types::GithubLogin,
            _: &'a database::types::GithubRepoName,
            _: Option<database::types::PositiveBigint>,
        ) -> std::pin::Pin<
            Box<
                dyn Future<
                        Output = Result<
                            features::github::MintedCloneToken,
                            features::github::CloneTokenError,
                        >,
                    > + Send
                    + 'a,
            >,
        > {
            let entered = std::sync::Arc::clone(&self.entered);
            let gate = std::sync::Arc::clone(&self.gate);
            Box::pin(async move {
                entered.notify_one();
                gate.notified().await;
                Ok(features::github::MintedCloneToken {
                    token: zeroize::Zeroizing::new("ghs_never_returned".to_owned()),
                    refreshed_installation_id: None,
                })
            })
        }
    }

    #[tokio::test]
    async fn lease_job_releases_unstarted_lease_when_cancelled_during_clone_token_mint() {
        use crate::grpc::whole::public::ControlService as _;
        use crate::grpc::whole::public::WorkerService as _;

        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();

        let entered = std::sync::Arc::new(tokio::sync::Notify::new());
        let gate = std::sync::Arc::new(tokio::sync::Notify::new());
        let minter = std::sync::Arc::new(BlockingCloneTokenMinter {
            entered: std::sync::Arc::clone(&entered),
            gate: std::sync::Arc::clone(&gate),
        });
        let state = crate::state::AppState {
            database: pool.clone(),
            cipher: std::sync::Arc::new(seal::testing::cipher()),
            indexes: std::sync::Arc::new(blind_index::testing::indexes()),
            commit: features::admin_logs::RunningCommit::NONE,
            run_watch: features::watch::Hub::stopped(),
            job_logs_watch: features::watch::Hub::stopped(),
            job_logs: features::job_logs::new().0,
            clone_token_minter: Some(minter),
            accessible_repo_lister: None,
            repo_file_fetcher: None,
            issue_opener: None,
            cache_url: None,
            nar_writer: None,
            nar_reader: None,
            cache_upload_limiter: std::sync::Arc::new(features::nix_cache::RunUploadLimiter::new()),
            cache_machine_max_bytes: features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT,
            notification_sender: None,
            webhook_trusted_senders: std::sync::Arc::new(
                features::github::TrustedSenders::default_owner(),
            ),
        };
        let timings = features::nextest::Reports::new(pool.clone());
        let control = super::ControlGrpc::new(state.clone(), timings.clone());
        let (stop, _stop_guard) = stop::new();
        let worker_grpc = std::sync::Arc::new(super::WorkerGrpc::new(state, timings, stop));

        let trust_policy =
            crate::grpc::whole::public::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                crate::grpc::whole::public::TrustedAuthorsPolicyInput {
                    trusted_authors: vec!["lorenzolfm".to_owned()],
                    allow_forks: false,
                },
            );
        let project = database::within(
            database::Budget::of(4),
            control.upsert_project(tonic::Request::new(
                crate::grpc::whole::public::UpsertProjectRequest {
                    slug: "garimpo".to_owned(),
                    github_owner: "lorenzolfm".to_owned(),
                    github_repo: "garimpo".to_owned(),
                    github_repo_id: 424_242,
                    installation_id: 777,
                    visibility:
                        crate::grpc::whole::public::upsert_project_request::Visibility::Private(()),
                    trust_policy,
                    default_labels: vec![],
                    config_override_toml: None,
                    enabled: true,
                    cache_name: None,
                    create_only: false,
                    mode: None,
                    default_branch: None,
                },
            )),
        )
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

        let issued = database::within(
            database::Budget::of(4),
            features::ci_workers::create_pairing_token(
                &pool,
                &database::types::ci::Labels::empty(),
                &database::types::ci::CodeRule::AnyRun,
                None,
                database::queries::ci_workers::PairingTokenTtl::try_new(
                    std::time::Duration::from_secs(300),
                )
                .unwrap(),
            ),
        )
        .await
        .unwrap();

        let paired = database::within(
            database::Budget::of(4),
            features::ci_workers::pair_worker(
                &pool,
                &issued.token,
                database::types::WorkerName::try_from("cancel-worker".to_owned()).unwrap(),
                database::types::ci::WorkerTarget::X86_64Linux,
                database::queries::ci_workers::WorkerHardware {
                    cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                    memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                    disk_free_mib: database::types::NonNegativeBigint::try_from(50_000).unwrap(),
                },
                database::types::ci::WorkerCapabilities::new(
                    database::types::ci::NixCapability::Available { eval_jobs: true },
                    false,
                    false,
                ),
                database::types::ci::Labels::empty(),
                database::types::ci::MaxConcurrency::try_new(2).unwrap(),
                true,
            ),
        )
        .await
        .unwrap();
        let features::ci_workers::PairOutcome::Paired { bearer_token: worker_token, .. } = paired
        else {
            panic!("expected Paired outcome");
        };

        let run = database::within(
            database::Budget::of(4),
            control.trigger_run(tonic::Request::new(
                crate::grpc::whole::public::TriggerRunRequest {
                    project_id: project.id,
                    trigger: crate::grpc::whole::public::trigger_run_request::Trigger::Manual(
                        crate::grpc::whole::public::ManualTriggerInput {
                            base_sha: None,
                            inputs: std::collections::HashMap::new(),
                        },
                    ),
                    ref_name: "refs/heads/main".to_owned(),
                    head_sha: "a".repeat(40),
                    actor: "lorenzolfm".to_owned(),
                    jobs: vec![crate::grpc::whole::public::NewJobInput {
                        name: "nix-eval".to_owned(),
                        kind: crate::grpc::whole::public::JobKindInput {
                            kind: crate::grpc::whole::public::job_kind_input::Kind::NixEval(()),
                        },
                        depends_on: vec![],
                        required_arch: crate::grpc::whole::public::WorkerArchInput {
                            arch: crate::grpc::whole::public::worker_arch_input::Arch::X8664(()),
                        },
                        required_labels: vec![],
                        spec_json: "{}".to_owned(),
                        max_attempts: Some(1),
                        reuse_key: None,
                    }],
                },
            )),
        )
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();
        let run_id = database::types::RunId::try_from(run.id).unwrap();

        let lease_task = tokio::spawn({
            let worker_grpc = std::sync::Arc::clone(&worker_grpc);
            async move {
                let mut request =
                    tonic::Request::new(crate::grpc::whole::public::LeaseJobRequest {
                        lease_ttl: None,
                        lane: None,
                    });
                let header: tonic::metadata::MetadataValue<tonic::metadata::Ascii> =
                    format!("Bearer {}", worker_token.as_str()).parse().unwrap();
                request.metadata_mut().insert("authorization", header);
                database::within(database::Budget::of(4), worker_grpc.lease_job(request)).await
            }
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified()).await.unwrap();

        let features::ci_runs::GetRunOutcome::Found(while_leased) = Box::pin(database::within(
            database::Budget::of(1),
            features::ci_runs::get_run(&pool, run_id),
        ))
        .await
        .unwrap() else {
            panic!("run disappeared");
        };
        assert!(
            matches!(
                while_leased.jobs[0].lifecycle,
                database::queries::ci_runs::JobLifecycle::Leased { .. }
            ),
            "expected job to be Leased while minting clone token: {:?}",
            while_leased.jobs[0].lifecycle
        );

        lease_task.abort();
        let Err(join_error) = lease_task.await else {
            panic!("expected lease_task cancellation");
        };
        assert!(join_error.is_cancelled(), "expected lease_task cancellation, got {join_error:?}");

        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let features::ci_runs::GetRunOutcome::Found(details) = Box::pin(database::within(
                    database::Budget::of(1),
                    features::ci_runs::get_run(&pool, run_id),
                ))
                .await
                .unwrap() else {
                    panic!("run disappeared");
                };
                if matches!(
                    details.jobs[0].lifecycle,
                    database::queries::ci_runs::JobLifecycle::Queued { .. }
                ) {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn worker_locks_serialize_same_worker_and_reclaim_idle_entries() {
        let locks = std::sync::Arc::new(super::WorkerLocks::new());
        let worker_id = database::types::WorkerId::try_from(101).unwrap();

        let first_guard = locks.lock(worker_id).await;
        assert_eq!(locks.len(), 1);

        let acquired = std::sync::Arc::new(tokio::sync::Notify::new());
        let release_second = std::sync::Arc::new(tokio::sync::Notify::new());
        let second_task = tokio::spawn({
            let locks = std::sync::Arc::clone(&locks);
            let acquired = std::sync::Arc::clone(&acquired);
            let release_second = std::sync::Arc::clone(&release_second);
            async move {
                let _guard = locks.lock(worker_id).await;
                acquired.notify_one();
                release_second.notified().await;
            }
        });

        tokio::task::yield_now().await;
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), acquired.notified())
                .await
                .is_err(),
            "second caller must wait while first caller holds the same worker lock"
        );

        drop(first_guard);
        tokio::time::timeout(std::time::Duration::from_secs(2), acquired.notified()).await.unwrap();
        assert_eq!(locks.len(), 1);

        release_second.notify_one();
        second_task.await.unwrap();
        assert_eq!(locks.len(), 0);
    }

    #[tokio::test]
    async fn worker_locks_allow_different_workers_in_parallel() {
        let locks = std::sync::Arc::new(super::WorkerLocks::new());
        let worker_a = database::types::WorkerId::try_from(201).unwrap();
        let worker_b = database::types::WorkerId::try_from(202).unwrap();
        let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));

        let task_a = tokio::spawn({
            let locks = std::sync::Arc::clone(&locks);
            let barrier = std::sync::Arc::clone(&barrier);
            async move {
                let _guard = locks.lock(worker_a).await;
                barrier.wait().await;
            }
        });
        let task_b = tokio::spawn({
            let locks = std::sync::Arc::clone(&locks);
            let barrier = std::sync::Arc::clone(&barrier);
            async move {
                let _guard = locks.lock(worker_b).await;
                barrier.wait().await;
            }
        });

        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            task_a.await.unwrap();
            task_b.await.unwrap();
        })
        .await
        .unwrap();
        assert_eq!(locks.len(), 0);
    }

    #[tokio::test]
    async fn worker_locks_cancel_waiter_does_not_block_or_leak() {
        use std::future::Future as _;

        let locks = super::WorkerLocks::new();
        let worker_id = database::types::WorkerId::try_from(301).unwrap();
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);

        let holder = locks.lock(worker_id).await;
        assert_eq!(locks.active_count(worker_id), 1);

        let mut waiter = Box::pin(locks.lock(worker_id));
        assert!(waiter.as_mut().poll(&mut context).is_pending());
        assert_eq!(locks.active_count(worker_id), 2);
        drop(waiter);
        assert_eq!(locks.active_count(worker_id), 1);
        assert_eq!(locks.len(), 1);

        drop(holder);
        assert_eq!(locks.len(), 0);

        let holder_handoff = locks.lock(worker_id).await;
        let mut handoff_waiter = Box::pin(locks.lock(worker_id));
        assert!(handoff_waiter.as_mut().poll(&mut context).is_pending());
        assert_eq!(locks.active_count(worker_id), 2);

        drop(holder_handoff);
        assert_eq!(locks.active_count(worker_id), 1);
        assert_eq!(locks.len(), 1);

        drop(handoff_waiter);
        assert_eq!(locks.len(), 0);

        let next = tokio::time::timeout(std::time::Duration::from_secs(2), locks.lock(worker_id))
            .await
            .unwrap();
        assert_eq!(locks.len(), 1);
        drop(next);
        assert_eq!(locks.len(), 0);
    }

    struct SerializationFailureCounter {
        count: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    struct SerializationFailureVisitor {
        matched: bool,
    }

    impl tracing::field::Visit for SerializationFailureVisitor {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "db.response.status_code" && matches!(value, "40001" | "40P01") {
                self.matched = true;
            }
        }

        fn record_debug(&mut self, _field: &tracing::field::Field, _value: &dyn std::fmt::Debug) {}
    }

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for SerializationFailureCounter {
        fn on_record(
            &self,
            _id: &tracing::span::Id,
            values: &tracing::span::Record<'_>,
            _ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut visitor = SerializationFailureVisitor { matched: false };
            values.record(&mut visitor);
            if visitor.matched {
                self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
    }

    fn test_worker_app_state(
        pool: &database::Pool,
        clone_token_minter: Option<std::sync::Arc<dyn features::github::CloneTokenMinter>>,
    ) -> crate::state::AppState {
        crate::state::AppState {
            database: pool.clone(),
            cipher: std::sync::Arc::new(seal::testing::cipher()),
            indexes: std::sync::Arc::new(blind_index::testing::indexes()),
            commit: features::admin_logs::RunningCommit::NONE,
            run_watch: features::watch::Hub::stopped(),
            job_logs_watch: features::watch::Hub::stopped(),
            job_logs: features::job_logs::new().0,
            clone_token_minter,
            accessible_repo_lister: None,
            repo_file_fetcher: None,
            issue_opener: None,
            cache_url: None,
            nar_writer: None,
            nar_reader: None,
            cache_upload_limiter: std::sync::Arc::new(features::nix_cache::RunUploadLimiter::new()),
            cache_machine_max_bytes: features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT,
            notification_sender: None,
            webhook_trusted_senders: std::sync::Arc::new(
                features::github::TrustedSenders::default_owner(),
            ),
        }
    }

    async fn pair_test_worker(
        pool: &database::Pool,
        name: &str,
        max_concurrency: i16,
    ) -> (database::types::WorkerId, String) {
        let issued = database::within(
            database::Budget::of(4),
            features::ci_workers::create_pairing_token(
                pool,
                &database::types::ci::Labels::empty(),
                &database::types::ci::CodeRule::AnyRun,
                None,
                database::queries::ci_workers::PairingTokenTtl::try_new(
                    std::time::Duration::from_secs(300),
                )
                .unwrap(),
            ),
        )
        .await
        .unwrap();
        let paired = database::within(
            database::Budget::of(4),
            features::ci_workers::pair_worker(
                pool,
                &issued.token,
                database::types::WorkerName::try_from(name.to_owned()).unwrap(),
                database::types::ci::WorkerTarget::X86_64Linux,
                database::queries::ci_workers::WorkerHardware {
                    cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                    memory_mib: database::types::PositiveInteger::try_from(8192).unwrap(),
                    disk_free_mib: database::types::NonNegativeBigint::try_from(50_000).unwrap(),
                },
                database::types::ci::WorkerCapabilities::new(
                    database::types::ci::NixCapability::Available { eval_jobs: true },
                    false,
                    false,
                ),
                database::types::ci::Labels::empty(),
                database::types::ci::MaxConcurrency::try_new(max_concurrency).unwrap(),
                true,
            ),
        )
        .await
        .unwrap();
        let features::ci_workers::PairOutcome::Paired { worker, bearer_token } = paired else {
            panic!("expected Paired outcome");
        };
        (worker.id, bearer_token.as_str().to_owned())
    }

    fn bearer_request<T>(token: &str, body: T) -> tonic::Request<T> {
        let mut request = tonic::Request::new(body);
        let header: tonic::metadata::MetadataValue<tonic::metadata::Ascii> =
            format!("Bearer {token}").parse().unwrap();
        request.metadata_mut().insert("authorization", header);
        request
    }

    fn sample_heartbeat_request() -> crate::grpc::whole::public::HeartbeatRequest {
        crate::grpc::whole::public::HeartbeatRequest {
            hardware: crate::grpc::whole::public::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8192,
                disk_free_mib: 50_000,
            },
            capabilities: crate::grpc::whole::public::WorkerCapabilities {
                nix: true,
                podman: false,
                docker: false,
                fuzz: false,
                nix_eval_jobs: true,
                batch_lane: None,
            },
            accepting_work: true,
            active_jobs: 0,
            blocked_ci_slots: 0,
            blocked_ci_slots_by: None,
            rooted_run_ids: vec![],
            gate: None,
            headroom: None,
            supports_budget_leasing: false,
            owner_budget: None,
            build: None,
            budget_limit: None,
            nix_daemon_memory: None,
        }
    }

    #[tokio::test]
    async fn concurrent_lease_job_and_heartbeat_for_same_worker_serialize_without_conflicts() {
        use crate::grpc::whole::public::ControlService as _;
        use crate::grpc::whole::public::WorkerService as _;
        use tracing::instrument::WithSubscriber as _;
        use tracing_subscriber::layer::SubscriberExt as _;

        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(8).unwrap(), wait)
                .unwrap();

        let state = test_worker_app_state(&pool, None);
        let timings = features::nextest::Reports::new(pool.clone());
        let control = super::ControlGrpc::new(state.clone(), timings.clone());
        let (stop, _stop_guard) = stop::new();
        let worker_grpc = std::sync::Arc::new(super::WorkerGrpc::new(state, timings, stop));

        let trust_policy =
            crate::grpc::whole::public::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                crate::grpc::whole::public::TrustedAuthorsPolicyInput {
                    trusted_authors: vec!["lorenzolfm".to_owned()],
                    allow_forks: false,
                },
            );
        let project = database::within(
            database::Budget::of(4),
            control.upsert_project(tonic::Request::new(
                crate::grpc::whole::public::UpsertProjectRequest {
                    slug: "garimpo".to_owned(),
                    github_owner: "lorenzolfm".to_owned(),
                    github_repo: "garimpo".to_owned(),
                    github_repo_id: 525_252,
                    installation_id: 888,
                    visibility:
                        crate::grpc::whole::public::upsert_project_request::Visibility::Private(()),
                    trust_policy,
                    default_labels: vec![],
                    config_override_toml: None,
                    enabled: true,
                    cache_name: None,
                    create_only: false,
                    mode: None,
                    default_branch: None,
                },
            )),
        )
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

        let (_worker_id, worker_token) = pair_test_worker(&pool, "serialize-worker", 4).await;

        let jobs = (0..4)
            .map(|index| crate::grpc::whole::public::NewJobInput {
                name: format!("nix-eval-{index}"),
                kind: crate::grpc::whole::public::JobKindInput {
                    kind: crate::grpc::whole::public::job_kind_input::Kind::NixEval(()),
                },
                depends_on: vec![],
                required_arch: crate::grpc::whole::public::WorkerArchInput {
                    arch: crate::grpc::whole::public::worker_arch_input::Arch::X8664(()),
                },
                required_labels: vec![],
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
                reuse_key: None,
            })
            .collect();
        database::within(
            database::Budget::of(4),
            control.trigger_run(tonic::Request::new(
                crate::grpc::whole::public::TriggerRunRequest {
                    project_id: project.id,
                    trigger: crate::grpc::whole::public::trigger_run_request::Trigger::Manual(
                        crate::grpc::whole::public::ManualTriggerInput {
                            base_sha: None,
                            inputs: std::collections::HashMap::new(),
                        },
                    ),
                    ref_name: "refs/heads/main".to_owned(),
                    head_sha: "b".repeat(40),
                    actor: "lorenzolfm".to_owned(),
                    jobs,
                },
            )),
        )
        .await
        .unwrap();

        let serialization_failures = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let subscriber = tracing_subscriber::registry().with(SerializationFailureCounter {
            count: std::sync::Arc::clone(&serialization_failures),
        });
        let dispatch = tracing::Dispatch::new(subscriber);
        let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(8));

        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..8 {
            let worker_grpc = std::sync::Arc::clone(&worker_grpc);
            let worker_token = worker_token.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            let dispatch = dispatch.clone();
            tasks.spawn(async move {
                let fut = async move {
                    barrier.wait().await;
                    if index % 2 == 0 {
                        database::within(
                            database::Budget::of(4),
                            worker_grpc.lease_job(bearer_request(
                                &worker_token,
                                crate::grpc::whole::public::LeaseJobRequest {
                                    lease_ttl: None,
                                    lane: None,
                                },
                            )),
                        )
                        .await
                        .unwrap();
                    } else {
                        database::within(
                            database::Budget::of(4),
                            worker_grpc.heartbeat(bearer_request(
                                &worker_token,
                                sample_heartbeat_request(),
                            )),
                        )
                        .await
                        .unwrap();
                    }
                };
                fut.with_subscriber(dispatch).await;
            });
        }

        while let Some(result) = tasks.join_next().await {
            result.unwrap();
        }
        assert_eq!(
            serialization_failures.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "expected zero serialization failures for same-worker LeaseJob and Heartbeat RPCs"
        );
        assert_eq!(worker_grpc.worker_locks.len(), 0);
    }

    #[tokio::test]
    async fn lease_job_releases_worker_lock_before_mint_clone_token_and_handles_waiter_cancel() {
        use crate::grpc::whole::public::ControlService as _;
        use crate::grpc::whole::public::WorkerService as _;

        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();

        let entered = std::sync::Arc::new(tokio::sync::Notify::new());
        let gate = std::sync::Arc::new(tokio::sync::Notify::new());
        let minter = std::sync::Arc::new(BlockingCloneTokenMinter {
            entered: std::sync::Arc::clone(&entered),
            gate: std::sync::Arc::clone(&gate),
        });
        let state = test_worker_app_state(&pool, Some(minter));
        let timings = features::nextest::Reports::new(pool.clone());
        let control = super::ControlGrpc::new(state.clone(), timings.clone());
        let (stop, _stop_guard) = stop::new();
        let worker_grpc = std::sync::Arc::new(super::WorkerGrpc::new(state, timings, stop));

        let trust_policy =
            crate::grpc::whole::public::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                crate::grpc::whole::public::TrustedAuthorsPolicyInput {
                    trusted_authors: vec!["lorenzolfm".to_owned()],
                    allow_forks: false,
                },
            );
        let project = database::within(
            database::Budget::of(4),
            control.upsert_project(tonic::Request::new(
                crate::grpc::whole::public::UpsertProjectRequest {
                    slug: "garimpo".to_owned(),
                    github_owner: "lorenzolfm".to_owned(),
                    github_repo: "garimpo".to_owned(),
                    github_repo_id: 626_262,
                    installation_id: 999,
                    visibility:
                        crate::grpc::whole::public::upsert_project_request::Visibility::Private(()),
                    trust_policy,
                    default_labels: vec![],
                    config_override_toml: None,
                    enabled: true,
                    cache_name: None,
                    create_only: false,
                    mode: None,
                    default_branch: None,
                },
            )),
        )
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

        let (worker_id, worker_token) = pair_test_worker(&pool, "mint-lock-worker", 2).await;

        database::within(
            database::Budget::of(4),
            control.trigger_run(tonic::Request::new(
                crate::grpc::whole::public::TriggerRunRequest {
                    project_id: project.id,
                    trigger: crate::grpc::whole::public::trigger_run_request::Trigger::Manual(
                        crate::grpc::whole::public::ManualTriggerInput {
                            base_sha: None,
                            inputs: std::collections::HashMap::new(),
                        },
                    ),
                    ref_name: "refs/heads/main".to_owned(),
                    head_sha: "c".repeat(40),
                    actor: "lorenzolfm".to_owned(),
                    jobs: vec![crate::grpc::whole::public::NewJobInput {
                        name: "nix-eval".to_owned(),
                        kind: crate::grpc::whole::public::JobKindInput {
                            kind: crate::grpc::whole::public::job_kind_input::Kind::NixEval(()),
                        },
                        depends_on: vec![],
                        required_arch: crate::grpc::whole::public::WorkerArchInput {
                            arch: crate::grpc::whole::public::worker_arch_input::Arch::X8664(()),
                        },
                        required_labels: vec![],
                        spec_json: "{}".to_owned(),
                        max_attempts: Some(1),
                        reuse_key: None,
                    }],
                },
            )),
        )
        .await
        .unwrap();

        let lease_task = tokio::spawn({
            let worker_grpc = std::sync::Arc::clone(&worker_grpc);
            let worker_token = worker_token.clone();
            async move {
                database::within(
                    database::Budget::of(4),
                    worker_grpc.lease_job(bearer_request(
                        &worker_token,
                        crate::grpc::whole::public::LeaseJobRequest { lease_ttl: None, lane: None },
                    )),
                )
                .await
            }
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified()).await.unwrap();

        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            database::within(
                database::Budget::of(4),
                worker_grpc.heartbeat(bearer_request(&worker_token, sample_heartbeat_request())),
            ),
        )
        .await
        .unwrap()
        .unwrap();

        gate.notify_one();
        lease_task.await.unwrap().unwrap();
        assert_eq!(worker_grpc.worker_locks.len(), 0);

        let held = worker_grpc.worker_locks.lock(worker_id).await;
        let waiting_lease = tokio::spawn({
            let worker_grpc = std::sync::Arc::clone(&worker_grpc);
            let worker_token = worker_token.clone();
            async move {
                database::within(
                    database::Budget::of(4),
                    worker_grpc.lease_job(bearer_request(
                        &worker_token,
                        crate::grpc::whole::public::LeaseJobRequest { lease_ttl: None, lane: None },
                    )),
                )
                .await
            }
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while worker_grpc.worker_locks.active_count(worker_id) < 2 {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        waiting_lease.abort();
        let Err(join_error) = waiting_lease.await else {
            panic!("expected waiting lease_job cancellation");
        };
        assert!(join_error.is_cancelled());

        drop(held);
        assert_eq!(worker_grpc.worker_locks.len(), 0);

        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            database::within(
                database::Budget::of(4),
                worker_grpc.heartbeat(bearer_request(&worker_token, sample_heartbeat_request())),
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(worker_grpc.worker_locks.len(), 0);
    }

    #[tokio::test]
    async fn concurrent_lease_job_and_heartbeat_for_different_workers_run_in_parallel() {
        use crate::grpc::whole::public::WorkerService as _;

        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();

        let state = test_worker_app_state(&pool, None);
        let timings = features::nextest::Reports::new(pool.clone());
        let (stop, _stop_guard) = stop::new();
        let worker_grpc = std::sync::Arc::new(super::WorkerGrpc::new(state, timings, stop));

        let (worker_a_id, _worker_a_token) = pair_test_worker(&pool, "worker-a", 2).await;
        let (_worker_b_id, worker_b_token) = pair_test_worker(&pool, "worker-b", 2).await;

        let held_a = worker_grpc.worker_locks.lock(worker_a_id).await;

        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            database::within(
                database::Budget::of(4),
                worker_grpc.heartbeat(bearer_request(&worker_b_token, sample_heartbeat_request())),
            ),
        )
        .await
        .unwrap()
        .unwrap();
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            database::within(
                database::Budget::of(4),
                worker_grpc.lease_job(bearer_request(
                    &worker_b_token,
                    crate::grpc::whole::public::LeaseJobRequest { lease_ttl: None, lane: None },
                )),
            ),
        )
        .await
        .unwrap()
        .unwrap();

        drop(held_a);
        assert_eq!(worker_grpc.worker_locks.len(), 0);
    }
}
