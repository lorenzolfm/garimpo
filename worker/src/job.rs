use sha2::Digest as _;
use std::os::unix::process::ExitStatusExt as _;
use tracing::Instrument as _;

const ARTIFACT_UPLOAD_CHUNK_BYTES: usize = 65_536;
const STEP_ARTIFACT_TRANSFER_CONCURRENCY: usize = 4;
const DEPLOY_NIX_CONFIG: &str = "substituters = https://cache.nixos.org/";
const PREPARE_KEY: &str = "prepare";
const PREPARE_FETCH_TRIES_MAX: u32 = 3;
const PREPARE_LOG_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const ARTIFACT_UPLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const FUZZ_SALVAGE_UPLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const STEP_ARTIFACT_ATTEMPT_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(4);
const STEP_ARTIFACTS_UPLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(10);
const JUNIT_UPLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
const ANNOTATIONS_UPLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const ANNOTATIONS_BATCH_BYTES_MAX: usize = 2 * 1024 * 1024;
const FUZZ_SUMMARY_JSON_BYTES_MAX: usize = 65_536;
const CRASH_METADATA_JSON_BYTES_MAX: usize = 32_768;
const DEFAULT_BATCH_CPU_MILLICORES: u32 = 1_000;
const DEFAULT_BATCH_MEMORY_MIB: u32 = 1_024;
const DEFAULT_BATCH_DURATION_SECONDS: u32 = 1_800;

const REPORT_ATTEMPTS: u32 = 15;
const REPORT_BACKOFF: std::time::Duration = std::time::Duration::from_secs(2);
const REPORT_BACKOFF_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const REPORT_WINDOW: std::time::Duration = std::time::Duration::from_secs(120);
const COMPLETE_RPC_STEPS_MAX: u32 = REPORT_ATTEMPTS + 1;
const RENEW_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1);
const RENEW_BACKOFF_MAX: std::time::Duration = std::time::Duration::from_secs(5);
const RUN_JOBS_MAX: usize = 512;
const JOB_DEPENDENCIES_MAX: usize = 64;
const CACHE_NAME_BYTES_MAX: usize = 64;
const RESERVED_AGGREGATE_JOB_NAME: &str = "all";
const LOGS_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
const SHUTDOWN_LOGS_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const RENEWS_PER_TTL: u32 = 3;
const RENEW_EVERY_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const MIRROR_REF_PREFIX: &str = "refs/garimpo/commits";
const MIRROR_COMMIT_REFS_MAX: usize = 64;
const MIRROR_PRUNE_BATCH_MAX: usize = 256;
const MIRROR_REF_LIST_BYTES_MAX: usize = 512 * 1024;
const EVAL_JOB_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(30);
const FLAKE_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const FLAKE_PROBE_OUTPUT_MAX_BYTES: u16 = 16;
const FLAKE_CHECKS_PROBE_EXPR: &str = concat!(
    "outputs: let checks = outputs.checks.x86_64-linux or {}; ",
    "in builtins.isAttrs checks && builtins.attrNames checks != []"
);
const FLAKE_REPORT_ATTEMPTS: u32 = 3;
const FLAKE_REPORT_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1);
const FETCH_RETRY_MAX_ATTEMPTS: u32 = 13;
const FETCH_RETRY_MIN_TOTAL_DURATION: std::time::Duration = std::time::Duration::from_mins(15);
const FETCH_RETRY_INITIAL_BACKOFF: std::time::Duration = std::time::Duration::from_secs(5);
const FETCH_RETRY_MAX_BACKOFF: std::time::Duration = std::time::Duration::from_secs(120);
const FETCH_LOW_SPEED_LIMIT_BYTES_PER_SEC: u32 = 1;
const FETCH_LOW_SPEED_TIME: std::time::Duration = std::time::Duration::from_secs(20);
const FETCH_ATTEMPT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const FETCH_REASON_MAX_BYTES: usize = 256;
const MIRROR_PAIR_RECONCILE_MAX: u32 = 4;
const HEAD_TREE_OUTPUT_BYTES_MAX: usize = 256;
pub const BASE_SHA_ENV_KEY: &str = "GARIMPO_BASE_SHA";

const fn fetch_backoff_secs(attempt: u32, initial_secs: u64, max_secs: u64) -> u64 {
    assert!(attempt >= 1);
    assert!(initial_secs > 0);
    assert!(initial_secs <= max_secs);
    let shift = if attempt - 1 > 31 { 31 } else { attempt - 1 };
    let factor = 1_u64 << shift;
    let scaled = initial_secs.saturating_mul(factor);
    if scaled < max_secs { scaled } else { max_secs }
}

const fn fetch_total_backoff_secs(max_attempts: u32, initial_secs: u64, max_secs: u64) -> u64 {
    assert!(max_attempts >= 1);
    let mut total = 0_u64;
    let mut attempt = 1_u32;
    while attempt < max_attempts {
        total = total.saturating_add(fetch_backoff_secs(attempt, initial_secs, max_secs));
        attempt += 1;
    }
    total
}

const _: () = assert!(REPORT_ATTEMPTS > 0);
const _: () = assert!(!FUZZ_SALVAGE_UPLOAD_TIMEOUT.is_zero());
const _: () = assert!(FUZZ_SALVAGE_UPLOAD_TIMEOUT.as_secs() < ARTIFACT_UPLOAD_TIMEOUT.as_secs());
const _: () = assert!(STEP_ARTIFACT_TRANSFER_CONCURRENCY > 0);
#[expect(clippy::as_conversions, reason = "lossless const widening from usize to u64")]
const _: () = assert!(
    STEP_ARTIFACT_ATTEMPT_TIMEOUT.as_secs()
        >= ARTIFACT_UPLOAD_TIMEOUT.as_secs() * STEP_ARTIFACT_TRANSFER_CONCURRENCY as u64
);
const _: () =
    assert!(STEP_ARTIFACT_ATTEMPT_TIMEOUT.as_secs() < STEP_ARTIFACTS_UPLOAD_TIMEOUT.as_secs());
const _: () = assert!(REPORT_BACKOFF.as_secs() <= REPORT_BACKOFF_MAX.as_secs());
const _: () = assert!(REPORT_WINDOW.as_secs() < crate::options::LEASE_TTL_DEFAULT.as_secs());
const _: () = assert!(report_backoff_total().as_secs() >= REPORT_WINDOW.as_secs());
const _: () = assert!(COMPLETE_RPC_STEPS_MAX == REPORT_ATTEMPTS + 1);
const _: () = assert!(!RENEW_EVERY_MAX.is_zero());
const _: () = assert!(!RENEW_BACKOFF.is_zero());
const _: () = assert!(RENEW_BACKOFF.as_secs() <= RENEW_BACKOFF_MAX.as_secs());
const _: () = assert!(RENEW_BACKOFF_MAX.as_secs() <= RENEW_EVERY_MAX.as_secs());
const _: () = assert!(RUN_JOBS_MAX > 0);
const _: () = assert!(
    ANNOTATIONS_BATCH_BYTES_MAX
        >= crate::step_summary::ANNOTATION_MAX_BYTES
            + crate::step_summary::ANNOTATION_CONTEXT_MAX_LEN
            + 64
);
const _: () = assert!(MIRROR_COMMIT_REFS_MAX > 0);
const _: () = assert!(MIRROR_PRUNE_BATCH_MAX > 0);
const _: () = assert!(MIRROR_REF_LIST_BYTES_MAX > 0);
const _: () = assert!(EVAL_JOB_TIMEOUT.as_secs() > crate::nix::DEFAULT_NIX_EVAL_TIMEOUT_SECS);
const _: () = assert!(FLAKE_PROBE_TIMEOUT.as_secs() > 0);
const _: () = assert!(FLAKE_PROBE_OUTPUT_MAX_BYTES >= 6);
const _: () = assert!(FLAKE_REPORT_ATTEMPTS > 0);
const _: () = assert!(FETCH_RETRY_MAX_ATTEMPTS >= 2);
const _: () = assert!(FETCH_RETRY_MIN_TOTAL_DURATION.as_secs() >= 15 * 60);
const _: () = assert!(!FETCH_RETRY_INITIAL_BACKOFF.is_zero());
const _: () = assert!(FETCH_RETRY_INITIAL_BACKOFF.as_secs() <= FETCH_RETRY_MAX_BACKOFF.as_secs());
const _: () = assert!(FETCH_LOW_SPEED_LIMIT_BYTES_PER_SEC > 0);
const _: () = assert!(FETCH_LOW_SPEED_TIME.as_secs() > 0);
const _: () = assert!(FETCH_LOW_SPEED_TIME.as_secs() <= FETCH_ATTEMPT_TIMEOUT.as_secs());
const _: () = assert!(FETCH_REASON_MAX_BYTES > 0);
const _: () = assert!(MIRROR_PAIR_RECONCILE_MAX >= 1);
const _: () = FetchRetryPolicy::DEFAULT.assert_valid();
const _: () = assert!(
    fetch_total_backoff_secs(
        FETCH_RETRY_MAX_ATTEMPTS,
        FETCH_RETRY_INITIAL_BACKOFF.as_secs(),
        FETCH_RETRY_MAX_BACKOFF.as_secs(),
    ) >= FETCH_RETRY_MIN_TOTAL_DURATION.as_secs()
);
const _: () = assert!(JOB_DEPENDENCIES_MAX > 0);
const _: () = assert!(!SHUTDOWN_LOGS_WAIT.is_zero());
const _: () = assert!(SHUTDOWN_LOGS_WAIT.as_secs() <= LOGS_WAIT.as_secs());
const _: () = assert!(
    crate::upload::Retries::DEFAULT.window.as_secs()
        + crate::upload::Retries::AFTER_THE_END.window.as_secs()
        < LOGS_WAIT.as_secs()
);

#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    Complete(crate::proto::complete_job_request::Outcome),
    CrashUploadFailed(crate::proto::JobInfraFailedInput),
    RequeueNoNixRoots,
    RequeueNeedsBuildSlot,
    Abandon(crate::process::StopCause),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildSlotMode {
    BuildSlot,
    CachedOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Finished,
    RequeuedNoNixRoots,
    RequeuedNeedsBuildSlot,
}

#[must_use]
pub fn elapsed_text(elapsed: std::time::Duration) -> String {
    let secs = elapsed.as_secs();
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{}.{}s", seconds, elapsed.subsec_millis() / 100)
    }
}

fn failed(exit_code: Option<i32>, summary: String) -> Ending {
    Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
        crate::proto::JobFailedInput { exit_code, summary_markdown: Some(summary) },
    ))
}

fn infra_failed(summary: String) -> Ending {
    let failure = infra_failure(summary);
    Ending::Complete(crate::proto::complete_job_request::Outcome::InfraFailed(failure))
}

fn infra_failure(summary: String) -> crate::proto::JobInfraFailedInput {
    crate::proto::JobInfraFailedInput {
        summary_markdown: Some(summary),
        network_failure: false,
        out_of_memory: false,
    }
}

fn network_failed(summary: String) -> Ending {
    assert_ne!(summary, "");
    Ending::Complete(crate::proto::complete_job_request::Outcome::InfraFailed(
        crate::proto::JobInfraFailedInput {
            summary_markdown: Some(summary),
            network_failure: true,
            out_of_memory: false,
        },
    ))
}

fn nix_daemon_failed(
    failure: &crate::nix_daemon::NixDaemonFailure,
    command: &str,
    elapsed: &str,
) -> Ending {
    Ending::Complete(crate::proto::complete_job_request::Outcome::InfraFailed(
        crate::proto::JobInfraFailedInput {
            summary_markdown: Some(failure.summary(command, elapsed)),
            network_failure: false,
            out_of_memory: matches!(
                failure,
                crate::nix_daemon::NixDaemonFailure::OutOfMemory { .. }
            ),
        },
    ))
}

fn watch_oom_kills() -> crate::nix_daemon::OomKills {
    crate::nix_daemon::OomKills::watch(std::path::Path::new("/proc"))
}

async fn find_nix_daemon_failure(
    context: &crate::agent::Context,
    oom_kills: crate::nix_daemon::OomKills,
    stderr_tail: &[u8],
) -> Option<crate::nix_daemon::NixDaemonFailure> {
    let failure =
        detect_nix_daemon_failure(context.nix_daemon.as_ref(), &context.shutdown, stderr_tail)
            .await?;
    Some(if oom_kills.happened(std::path::Path::new("/proc")) {
        crate::nix_daemon::NixDaemonFailure::OutOfMemory {
            worker: context.options.name.clone(),
            limit_mib: context.headroom.nix_daemon_limit_mib(),
        }
    } else {
        failure
    })
}

async fn detect_nix_daemon_failure(
    daemon: Option<&crate::nix_daemon::DaemonSocket>,
    shutdown: &tokio_util::sync::CancellationToken,
    stderr_tail: &[u8],
) -> Option<crate::nix_daemon::NixDaemonFailure> {
    let daemon = daemon?;
    match crate::nix_daemon::classify_stderr_outcome(stderr_tail) {
        crate::nix_daemon::StderrClassification::Definite(failure) => Some(failure),
        crate::nix_daemon::StderrClassification::PossibleIpcIoError(detail) => {
            let probed = tokio::select! {
                biased;
                () = shutdown.cancelled() => return None,
                result = daemon.probe() => result,
            };
            probed.is_err().then_some(crate::nix_daemon::NixDaemonFailure::Disconnected(detail))
        },
        crate::nix_daemon::StderrClassification::None => None,
    }
}

#[must_use]
pub fn exited(status: std::process::ExitStatus, command: &str, elapsed: &str) -> Ending {
    match (status.code(), status.signal()) {
        (Some(0), _) => Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
            crate::proto::JobSucceededInput {
                summary_markdown: Some(format!("`{command}` passed in {elapsed}.")),
            },
        )),
        (Some(code), _) => {
            failed(Some(code), format!("`{command}` exited with code {code} after {elapsed}."))
        },
        (None, Some(signal)) => {
            failed(None, format!("`{command}` was killed by signal {signal} after {elapsed}."))
        },
        (None, None) => failed(None, format!("`{command}` ended with {status} after {elapsed}.")),
    }
}

fn stopped(cause: crate::process::StopCause, timeout: std::time::Duration) -> Ending {
    match cause {
        crate::process::StopCause::TimedOut => Ending::Complete(
            crate::proto::complete_job_request::Outcome::TimedOut(crate::proto::JobTimedOutInput {
                summary_markdown: Some(format!(
                    "Stopped at the time limit of {}.",
                    elapsed_text(timeout)
                )),
            }),
        ),
        crate::process::StopCause::Cancelled
        | crate::process::StopCause::LeaseLost
        | crate::process::StopCause::Shutdown
        | crate::process::StopCause::GateVetoed => Ending::Abandon(cause),
    }
}

#[must_use]
pub fn is_commit(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[must_use]
pub fn clone_url(base: &str, owner: &str, repo: &str) -> String {
    format!("{base}/{owner}/{repo}.git")
}

fn renew_every(ttl: std::time::Duration) -> std::time::Duration {
    let every = (ttl / RENEWS_PER_TTL).min(RENEW_EVERY_MAX);
    assert!(!every.is_zero());
    every
}

async fn start_lease(
    mut renew: impl AsyncFnMut(
        tonic::Request<crate::proto::RenewLeaseRequest>,
    ) -> Result<
        tonic::Response<crate::proto::RenewLeaseResponse>,
        tonic::Status,
    >,
    job_id: i64,
    lease_id: i64,
    ttl: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<(), crate::process::StopCause> {
    assert!(job_id > 0);
    assert!(lease_id > 0);
    let every = renew_every(ttl);
    let valid_until = tokio::time::Instant::now() + ttl;
    let mut delay = RENEW_BACKOFF.min(every);
    loop {
        if shutdown.is_cancelled() {
            return Err(crate::process::StopCause::Shutdown);
        }
        let asked = tokio::time::Instant::now();
        if asked >= valid_until {
            tracing::warn!("marking the lease running failed until it expired; giving up");
            return Err(crate::process::StopCause::LeaseLost);
        }
        let mut request = tonic::Request::new(crate::proto::RenewLeaseRequest {
            job_id,
            lease_id,
            lease_ttl: Some(prost_types::Duration {
                seconds: i64::try_from(ttl.as_secs()).unwrap_or(i64::MAX),
                nanos: 0,
            }),
            mark_running: true,
        });
        request.set_timeout(every.min(crate::agent::RPC_TIMEOUT).min(valid_until - asked));
        let outcome = tokio::select! {
            biased;
            () = shutdown.cancelled() => return Err(crate::process::StopCause::Shutdown),
            response = tokio::time::timeout_at(valid_until, renew(request)) => response,
        };
        let Ok(outcome) = outcome else {
            tracing::warn!("marking the lease running did not finish before it expired; giving up");
            return Err(crate::process::StopCause::LeaseLost);
        };
        match outcome {
            Ok(response) if response.get_ref().cancel_requested => {
                tracing::info!("the run was cancelled before the job started");
                return Err(crate::process::StopCause::Cancelled);
            },
            Ok(_) if shutdown.is_cancelled() => {
                return Err(crate::process::StopCause::Shutdown);
            },
            Ok(_) => return Ok(()),
            Err(status) if status.code() == tonic::Code::FailedPrecondition => {
                tracing::warn!(%status, "garimpo no longer holds this lease");
                return Err(crate::process::StopCause::LeaseLost);
            },
            Err(status) => {
                tracing::warn!(%status, "marking the lease running failed; retrying");
                let retry_at = valid_until.min(tokio::time::Instant::now() + delay);
                tokio::select! {
                    biased;
                    () = shutdown.cancelled() => return Err(crate::process::StopCause::Shutdown),
                    () = tokio::time::sleep_until(retry_at) => {},
                }
                delay = (delay * 2).min(every);
            },
        }
    }
}

async fn keep_lease(
    mut renew: impl AsyncFnMut(
        tonic::Request<crate::proto::RenewLeaseRequest>,
    ) -> Result<
        tonic::Response<crate::proto::RenewLeaseResponse>,
        tonic::Status,
    >,
    job_id: i64,
    lease_id: i64,
    ttl: std::time::Duration,
) -> crate::process::StopCause {
    assert!(job_id > 0);
    assert!(lease_id > 0);
    let every = renew_every(ttl);
    let backoff_cap = RENEW_BACKOFF_MAX.min(every);
    let initial_backoff = RENEW_BACKOFF.min(backoff_cap);
    let mut delay = every;
    let mut next_backoff = initial_backoff;
    let mut valid_until = tokio::time::Instant::now() + ttl;
    loop {
        tokio::time::sleep_until(valid_until.min(tokio::time::Instant::now() + delay)).await;
        let asked = tokio::time::Instant::now();
        if asked >= valid_until {
            return crate::process::StopCause::LeaseLost;
        }
        let mut request = tonic::Request::new(crate::proto::RenewLeaseRequest {
            job_id,
            lease_id,
            lease_ttl: Some(prost_types::Duration {
                seconds: i64::try_from(ttl.as_secs()).unwrap_or(i64::MAX),
                nanos: 0,
            }),
            mark_running: false,
        });
        request.set_timeout(every.min(crate::agent::RPC_TIMEOUT).min(valid_until - asked));
        let Ok(outcome) = tokio::time::timeout_at(valid_until, renew(request)).await else {
            return crate::process::StopCause::LeaseLost;
        };
        delay = match outcome {
            Ok(response) if response.get_ref().cancel_requested => {
                tracing::info!("the run was cancelled");
                return crate::process::StopCause::Cancelled;
            },
            Ok(_) => {
                valid_until = asked + ttl;
                next_backoff = initial_backoff;
                every
            },
            Err(status) if status.code() == tonic::Code::FailedPrecondition => {
                tracing::warn!(%status, "garimpo no longer holds this lease");
                return crate::process::StopCause::LeaseLost;
            },
            Err(status) if status.code() == tonic::Code::Aborted => {
                tracing::warn!(%status, "lease renewal conflicted; retrying");
                RENEW_BACKOFF.min(every / 2)
            },
            Err(status) => {
                tracing::warn!(%status, "renewing the lease failed");
                let wait = next_backoff;
                next_backoff = next_backoff.saturating_mul(2).min(backoff_cap);
                wait
            },
        };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Credential {
    LeaseCloneToken,
    GithubTokenFile,
}

impl Credential {
    const fn describe(self) -> &'static str {
        match self {
            Self::LeaseCloneToken => "the lease's GitHub App clone token",
            Self::GithubTokenFile => "--github-token-file",
        }
    }
}

struct CloneAuth {
    credential: Credential,
    git: crate::secrets::GitCloneAuth,
}

fn clone_auth(
    git_base_url: &str,
    clone_token: Option<crate::secrets::SecretValue>,
    github_token: Option<&str>,
) -> Result<Option<CloneAuth>, &'static str> {
    if !git_base_url.starts_with("https://") && !git_base_url.starts_with("http://") {
        return Ok(None);
    }
    let (credential, token) = match (clone_token, github_token) {
        (Some(token), _) => (Credential::LeaseCloneToken, token),
        (None, Some(token)) => {
            (Credential::GithubTokenFile, crate::secrets::SecretValue::new(token))
        },
        (None, None) => return Ok(None),
    };
    let git = crate::secrets::GitCloneAuth::for_github_token(git_base_url, token)?;
    Ok(Some(CloneAuth { credential, git }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FetchRetryPolicy {
    max_attempts: u32,
    min_total_duration: std::time::Duration,
    initial_backoff: std::time::Duration,
    max_backoff: std::time::Duration,
    low_speed_limit: u32,
    low_speed_time: std::time::Duration,
    attempt_timeout: std::time::Duration,
}

impl FetchRetryPolicy {
    const DEFAULT: Self = Self {
        max_attempts: FETCH_RETRY_MAX_ATTEMPTS,
        min_total_duration: FETCH_RETRY_MIN_TOTAL_DURATION,
        initial_backoff: FETCH_RETRY_INITIAL_BACKOFF,
        max_backoff: FETCH_RETRY_MAX_BACKOFF,
        low_speed_limit: FETCH_LOW_SPEED_LIMIT_BYTES_PER_SEC,
        low_speed_time: FETCH_LOW_SPEED_TIME,
        attempt_timeout: FETCH_ATTEMPT_TIMEOUT,
    };

    const fn assert_valid(&self) {
        assert!(self.max_attempts >= 1);
        assert!(!self.initial_backoff.is_zero());
        assert!(self.initial_backoff.as_nanos() <= self.max_backoff.as_nanos());
        assert!(self.low_speed_limit > 0);
        assert!(self.low_speed_time.as_secs() > 0);
        assert!(!self.attempt_timeout.is_zero());
        assert!(self.low_speed_time.as_nanos() <= self.attempt_timeout.as_nanos());
    }

    fn backoff_for_attempt(&self, attempt: u32) -> std::time::Duration {
        assert!(attempt >= 1, "fetch attempt counter must be 1-based");
        assert!(attempt < self.max_attempts, "backoff requested only before a subsequent try");
        assert!(!self.initial_backoff.is_zero(), "initial fetch backoff must be positive");
        assert!(self.initial_backoff <= self.max_backoff, "initial backoff must not exceed max");
        let shift = (attempt - 1).min(31);
        let factor = 1_u32 << shift;
        self.initial_backoff.saturating_mul(factor).min(self.max_backoff)
    }

    fn low_speed_time_secs(&self) -> u64 {
        let secs = self.low_speed_time.as_secs();
        assert!(secs > 0, "low_speed_time must be at least one second");
        secs
    }
}

struct MirrorCheckout {
    dir: std::path::PathBuf,
    lock: std::sync::Arc<tokio::sync::Mutex<()>>,
}

struct Checkout<'a> {
    url: String,
    sha: &'a str,
    base_sha: Option<&'a str>,
    parent: &'a std::path::Path,
    dir: &'a std::path::Path,
    mirror: MirrorCheckout,
    env: &'a [(String, String)],
    auth: Option<&'a crate::secrets::GitCloneAuth>,
    fetch_retry: FetchRetryPolicy,
}

fn mirror_key(url: &str) -> artifacts::layout::Sha256Hex {
    assert!(!url.is_empty(), "mirror URL must not be empty");
    artifacts::layout::Sha256Hex::digest(url.as_bytes())
}

fn is_valid_mirror_commit_ref(ref_name: &str) -> bool {
    ref_name
        .strip_prefix(MIRROR_REF_PREFIX)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(is_commit)
}

fn job_env(
    runtime_env: &crate::secrets::WorkerRuntimeEnv,
    state_dir: &std::path::Path,
    scratch: &std::path::Path,
) -> Vec<(String, String)> {
    scrubbed_job_env(runtime_env, state_dir, scratch).into_vars()
}

fn scrubbed_job_env(
    runtime_env: &crate::secrets::WorkerRuntimeEnv,
    state_dir: &std::path::Path,
    scratch: &std::path::Path,
) -> crate::secrets::ScrubbedEnv {
    let mut runtime = runtime_env.clone();
    let cache = state_dir.join(crate::agent::CACHE_DIR);
    runtime.xdg_cache_home = Some(cache.to_string_lossy().into_owned());
    crate::secrets::ScrubbedEnv::build(
        &runtime,
        &scratch.join("home"),
        &scratch.join("tmp"),
        &std::collections::BTreeMap::new(),
        &[],
        true,
    )
}

fn git_env(
    job_env: &[(String, String)],
    auth: Option<&crate::secrets::GitCloneAuth>,
) -> zeroize::Zeroizing<Vec<(String, String)>> {
    let mut env = zeroize::Zeroizing::new(Vec::with_capacity(job_env.len() + 4));
    env.extend_from_slice(job_env);
    match auth {
        Some(auth) => {
            env.extend(auth.git_env().map(|(key, value)| (key.to_owned(), value.to_owned())));
        },
        None => env.push(("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned())),
    }
    env
}

fn git_step_label(argv: &[String]) -> String {
    assert!(!argv.is_empty(), "git step argv must not be empty");
    if argv.first().map(String::as_str) == Some("git") {
        let mut index = 1;
        while index < argv.len() {
            match argv[index].as_str() {
                "-c" | "--git-dir" => index = index.saturating_add(2),
                subcommand => return format!("git {subcommand}"),
            }
        }
    }
    argv[..2.min(argv.len())].join(" ")
}

async fn run_git_step(
    argv: &[String],
    cwd: &std::path::Path,
    env: &[(String, String)],
    masker: &std::sync::Arc<crate::secrets::SecretMasker>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Option<Ending> {
    assert!(!argv.is_empty(), "git step argv must not be empty");
    let step = crate::process::Step {
        argv,
        cwd,
        env,
        stdout: crate::upload::Stream::System,
        stderr: crate::upload::Stream::System,
        masker,
    };
    let text = git_step_label(argv);
    match crate::process::run(&step, logs, stopper).await {
        crate::process::StepEnd::Exited { status, .. } if status.success() => None,
        crate::process::StepEnd::Exited { status, .. } => {
            Some(failed(None, format!("`{text}` failed ({status}), see the log.")))
        },
        crate::process::StepEnd::SpawnFailed(error) => {
            Some(failed(None, format!("Could not start `git`: {error}.")))
        },
        crate::process::StepEnd::WaitFailed(error) => {
            Some(failed(None, format!("Lost track of `{text}`: {error}.")))
        },
        crate::process::StepEnd::Stopped(cause) => Some(stopped(cause, stopper.limit())),
    }
}

async fn kill_and_reap_child(child: &mut tokio::process::Child, label: &str) {
    if let Err(error) = child.kill().await
        && error.kind() != std::io::ErrorKind::InvalidInput
    {
        tracing::warn!(%error, label, "failed to kill mirror helper process");
    }
    if let Err(error) = child.wait().await {
        tracing::warn!(%error, label, "failed to reap mirror helper process");
    }
}

async fn mirror_has_commit(
    mirror_dir: &std::path::Path,
    sha: &str,
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<bool, crate::process::StopCause> {
    assert!(mirror_dir.is_absolute(), "mirror dir must be an absolute path");
    assert!(is_commit(sha), "mirror commit check requires a full 40-char commit SHA");
    let mut command = tokio::process::Command::new("git");
    command
        .arg("--git-dir")
        .arg(mirror_dir)
        .args(["cat-file", "-e", &format!("{sha}^{{commit}}")])
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "failed to start git cat-file on mirror; falling back to fetch");
            return Ok(false);
        },
    };
    tokio::select! {
        waited = child.wait() => match waited {
            Ok(status) => Ok(status.success()),
            Err(error) => {
                tracing::warn!(%error, "failed to wait for git cat-file on mirror");
                Ok(false)
            },
        },
        cause = stopper.wait() => {
            kill_and_reap_child(&mut child, "git cat-file").await;
            Err(cause)
        },
    }
}

async fn prune_mirror_refs(
    mirror_dir: &std::path::Path,
    keep_refs: &[&str],
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<(), crate::process::StopCause> {
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    assert!(mirror_dir.is_absolute(), "mirror dir must be an absolute path");
    assert!(!keep_refs.is_empty(), "keep_refs must not be empty");
    assert!(
        keep_refs.iter().all(|keep| is_valid_mirror_commit_ref(keep)),
        "keep_refs must hold mirror commit refs"
    );

    let mut list = tokio::process::Command::new("git");
    list.arg("--git-dir")
        .arg(mirror_dir)
        .args(["for-each-ref", "--format=%(refname)", "--sort=-committerdate", MIRROR_REF_PREFIX])
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut list_child = match list.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "failed to spawn git for-each-ref for mirror pruning");
            return Ok(());
        },
    };
    let Some(stdout_pipe) = list_child.stdout.take() else {
        kill_and_reap_child(&mut list_child, "git for-each-ref").await;
        return Ok(());
    };
    let read_limit = u64::try_from(MIRROR_REF_LIST_BYTES_MAX).unwrap_or(u64::MAX);
    let mut raw_stdout = Vec::new();
    let list_result = tokio::select! {
        res = async {
            stdout_pipe.take(read_limit).read_to_end(&mut raw_stdout).await?;
            list_child.wait().await
        } => res,
        cause = stopper.wait() => {
            kill_and_reap_child(&mut list_child, "git for-each-ref").await;
            return Err(cause);
        },
    };
    match list_result {
        Ok(status) if status.success() => {},
        Ok(status) => {
            tracing::warn!(%status, "git for-each-ref failed while pruning mirror refs");
            return Ok(());
        },
        Err(error) => {
            tracing::warn!(%error, "reading git for-each-ref failed while pruning mirror refs");
            return Ok(());
        },
    }
    let stdout = String::from_utf8_lossy(&raw_stdout);
    let stale: Vec<&str> = stdout
        .lines()
        .filter(|line| is_valid_mirror_commit_ref(line) && !keep_refs.contains(line))
        .skip(MIRROR_COMMIT_REFS_MAX.saturating_sub(keep_refs.len()))
        .take(MIRROR_PRUNE_BATCH_MAX)
        .collect();
    assert!(stale.len() <= MIRROR_PRUNE_BATCH_MAX);
    if stale.is_empty() {
        return Ok(());
    }

    let mut update = tokio::process::Command::new("git");
    update
        .args(["-c", "gc.autoDetach=false"])
        .arg("--git-dir")
        .arg(mirror_dir)
        .args(["update-ref", "--stdin"])
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut update_child = match update.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "failed to spawn git update-ref for mirror pruning");
            return Ok(());
        },
    };
    let mut batch = String::new();
    for ref_name in stale {
        batch.push_str("delete ");
        batch.push_str(ref_name);
        batch.push('\n');
    }
    let mut stdin_pipe = update_child.stdin.take();
    let update_result = tokio::select! {
        res = async {
            if let Some(mut stdin) = stdin_pipe.take() {
                stdin.write_all(batch.as_bytes()).await?;
                stdin.shutdown().await?;
            }
            update_child.wait().await
        } => res,
        cause = stopper.wait() => {
            drop(stdin_pipe);
            kill_and_reap_child(&mut update_child, "git update-ref").await;
            return Err(cause);
        },
    };
    match update_result {
        Ok(status) if status.success() => {},
        Ok(status) => {
            tracing::warn!(%status, "git update-ref failed while pruning mirror refs");
        },
        Err(error) => {
            tracing::warn!(%error, "writing to git update-ref failed while pruning mirror refs");
        },
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FetchTarget {
    Commit,
    BaseCommit,
}

impl FetchTarget {
    const fn log_label(self) -> &'static str {
        match self {
            Self::Commit => "git fetch",
            Self::BaseCommit => "git fetch (base commit)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GitFetchFailure {
    TransientNetwork(String),
    Permanent,
    Unclassified,
}

pub(crate) fn backoff_text(duration: std::time::Duration) -> String {
    let secs = duration.as_secs();
    if secs == 0 {
        return format!("{}ms", duration.as_millis());
    }
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else if minutes > 0 {
        if seconds == 0 { format!("{minutes}m") } else { format!("{minutes}m {seconds:02}s") }
    } else if duration.subsec_millis() == 0 {
        format!("{seconds}s")
    } else {
        format!("{}.{}s", seconds, duration.subsec_millis() / 100)
    }
}

pub(crate) fn contains_http_status_in_range(
    lower: &str,
    prefix: &str,
    min_code: u16,
    max_code: u16,
) -> bool {
    assert!(!prefix.is_empty(), "HTTP status prefix must not be empty");
    assert!(min_code <= max_code);
    assert!(max_code <= 999);
    let mut rest = lower;
    while let Some(pos) = rest.find(prefix) {
        let after = &rest[pos + prefix.len()..];
        let bytes = after.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_digit()
            && bytes[1].is_ascii_digit()
            && bytes[2].is_ascii_digit()
            && !bytes.get(3).is_some_and(u8::is_ascii_digit)
        {
            let code = u16::from(bytes[0] - b'0') * 100
                + u16::from(bytes[1] - b'0') * 10
                + u16::from(bytes[2] - b'0');
            if (min_code..=max_code).contains(&code) {
                return true;
            }
        }
        rest = after;
    }
    false
}

fn is_transient_rpc_curl_error(lower: &str) -> bool {
    const PREFIX: &str = "rpc failed; curl ";
    let mut rest = lower;
    while let Some(pos) = rest.find(PREFIX) {
        let after = &rest[pos + PREFIX.len()..];
        let digit_len = after.bytes().take_while(u8::is_ascii_digit).count();
        if let Ok(code) = after[..digit_len].parse::<u16>()
            && matches!(code, 5 | 6 | 7 | 16 | 18 | 28 | 35 | 52 | 55 | 56 | 92)
        {
            return true;
        }
        rest = after;
    }
    false
}

fn strip_fetch_line_url_prefix(line: &str) -> &str {
    let without_prefix =
        line.strip_prefix("fatal: ").or_else(|| line.strip_prefix("error: ")).unwrap_or(line);
    if let Some(rest) = without_prefix.strip_prefix("unable to access '")
        && let Some((_, detail)) = rest.split_once("': ")
    {
        detail
    } else {
        without_prefix
    }
}

pub(crate) fn is_permanent_fetch_line(lower: &str) -> bool {
    lower.contains("no space left on device")
        || lower.contains("disk quota exceeded")
        || lower.contains("read-only file system")
        || lower.contains("permission denied")
        || lower.contains("unable to write")
        || lower.contains("unable to create")
        || lower.contains("cannot create")
        || lower.contains("insufficient permission")
        || lower.contains("not our ref")
        || lower.contains("couldn't find remote ref")
        || lower.contains("unadvertised object")
        || lower.contains("not a valid object")
        || (lower.contains("repository '") && lower.contains("not found"))
        || lower.contains("does not appear to be a git repository")
        || lower.contains("could not read username")
        || lower.contains("could not read password")
        || lower.contains("authentication failed")
        || lower.contains("terminal prompts disabled")
        || lower.contains("invalid username or password")
        || lower.contains("invalid username or token")
        || lower.contains("ssl certificate problem")
        || lower.contains("certificate verify failed")
        || lower.contains("self-signed certificate")
        || contains_http_status_in_range(lower, "returned error: ", 400, 499)
        || contains_http_status_in_range(lower, "rpc failed; http ", 400, 499)
        || contains_http_status_in_range(lower, "http/1.1 ", 400, 499)
        || contains_http_status_in_range(lower, "http/2 ", 400, 499)
}

pub(crate) fn is_specific_transient_network_line(lower: &str) -> bool {
    let detail = strip_fetch_line_url_prefix(lower);
    detail.contains("failed to connect to ")
        || detail.contains("could not connect to server")
        || detail.contains("couldn't connect to server")
        || detail.contains("connection refused")
        || detail.contains("network is unreachable")
        || detail.contains("no route to host")
        || detail.contains("host is unreachable")
        || detail.contains("network is down")
        || detail.contains("software caused connection abort")
        || detail.contains("cannot assign requested address")
        || detail.contains("could not resolve host")
        || detail.contains("couldn't resolve host")
        || detail.contains("could not resolve proxy")
        || detail.contains("temporary failure in name resolution")
        || detail.contains("name or service not known")
        || detail.contains("resolve timed out")
        || detail.contains("operation timed out")
        || detail.contains("connection timed out")
        || detail.contains("timed out after")
        || detail.contains("operation too slow")
        || detail.contains("connection reset by peer")
        || detail.contains("empty reply from server")
        || detail.contains("broken pipe")
        || detail.contains("unexpected eof")
        || detail.contains("connection closed")
        || detail.contains("recv failure")
        || detail.contains("send failure")
        || detail.contains("transfer closed with")
        || detail.contains("gnutls_handshake() failed")
        || detail.contains("ssl_connect:")
        || detail.contains("openssl ssl_connect")
        || detail.contains("ssl_read:")
        || detail.contains("openssl ssl_read")
        || detail.contains("failed to receive handshake")
        || detail.contains("error in the pull function")
        || detail.contains("error in the push function")
        || detail.contains("http/2 stream")
        || contains_http_status_in_range(detail, "returned error: ", 500, 599)
        || contains_http_status_in_range(detail, "rpc failed; http ", 500, 599)
        || contains_http_status_in_range(detail, "http/1.1 ", 500, 599)
        || contains_http_status_in_range(detail, "http/2 ", 500, 599)
        || is_transient_rpc_curl_error(detail)
}

fn is_generic_transient_network_line(lower: &str) -> bool {
    lower.contains("the remote end hung up unexpectedly") || lower.contains("early eof")
}

fn scrub_url_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(scheme_pos) = rest.find("://") {
        let after_scheme = scheme_pos + 3;
        out.push_str(&rest[..after_scheme]);
        rest = &rest[after_scheme..];
        let authority_end = rest
            .find(|ch: char| {
                ch.is_whitespace() || matches!(ch, '/' | '?' | '#' | '\'' | '"' | ')' | '>')
            })
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            out.push_str(crate::secrets::REDACTED);
            out.push_str(&authority[at_pos..]);
        } else {
            out.push_str(authority);
        }
        rest = &rest[authority_end..];
    }
    out.push_str(rest);
    out
}

pub(crate) fn sanitize_fetch_reason(raw: &str, masker: &crate::secrets::SecretMasker) -> String {
    let redacted = masker.mask_str(raw);
    let no_ansi = crate::secrets::strip_ansi(&redacted);
    let redacted_again = masker.mask_str(&no_ansi);
    let scrubbed = scrub_url_userinfo(&redacted_again);
    let concise = strip_fetch_line_url_prefix(scrubbed.trim());
    let mut cleaned = String::with_capacity(concise.len().min(FETCH_REASON_MAX_BYTES));
    for ch in concise.trim().chars() {
        let mapped = match ch {
            '\t' | '\r' | '\n' => Some(' '),
            ch if ch.is_control() => None,
            ch => Some(ch),
        };
        let Some(mapped) = mapped else {
            continue;
        };
        if cleaned.len() + mapped.len_utf8() > FETCH_REASON_MAX_BYTES {
            break;
        }
        cleaned.push(mapped);
    }
    let result = cleaned.trim().to_owned();
    assert!(!result.contains('\0'));
    assert!(result.len() <= FETCH_REASON_MAX_BYTES);
    result
}

fn classify_git_fetch_stderr(
    stderr_tail: &[u8],
    masker: &crate::secrets::SecretMasker,
) -> GitFetchFailure {
    if stderr_tail.is_empty() {
        return GitFetchFailure::Unclassified;
    }
    let decoded = String::from_utf8_lossy(stderr_tail);
    let cleaned = crate::secrets::strip_ansi(&decoded);
    for line in cleaned.lines() {
        let lower = line.to_ascii_lowercase();
        if is_permanent_fetch_line(&lower) {
            return GitFetchFailure::Permanent;
        }
    }
    let mut fallback: Option<String> = None;
    for line in cleaned.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if is_specific_transient_network_line(&lower) {
            let reason = sanitize_fetch_reason(trimmed, masker);
            if !reason.is_empty() {
                return GitFetchFailure::TransientNetwork(reason);
            }
        } else if fallback.is_none() && is_generic_transient_network_line(&lower) {
            let reason = sanitize_fetch_reason(trimmed, masker);
            if !reason.is_empty() {
                fallback = Some(reason);
            }
        }
    }
    match fallback {
        Some(reason) => GitFetchFailure::TransientNetwork(reason),
        None => GitFetchFailure::Unclassified,
    }
}

fn network_fetch_failure_summary(
    target: FetchTarget,
    attempts: u32,
    elapsed: &str,
    reason: &str,
    masker: &crate::secrets::SecretMasker,
) -> String {
    assert!(attempts > 0);
    assert_ne!(elapsed, "");
    assert_ne!(reason, "");
    let try_word = if attempts == 1 { "try" } else { "tries" };
    let raw = match target {
        FetchTarget::Commit => format!(
            "Network failure: `git fetch` could not reach the remote after {attempts} \
             {try_word} ({elapsed}); last error: {reason}."
        ),
        FetchTarget::BaseCommit => format!(
            "Network failure: `git fetch` for the base commit could not reach the remote after \
             {attempts} {try_word} ({elapsed}); last error: {reason}."
        ),
    };
    let summary = crate::secrets::sanitize_check_run_summary(
        &raw,
        masker,
        crate::secrets::CHECK_RUN_MAX_BYTES,
    );
    assert_ne!(summary, "");
    assert!(!summary.contains('\0'));
    assert!(summary.len() <= crate::secrets::CHECK_RUN_MAX_BYTES);
    summary
}

async fn pin_mirror_ref(
    mirror_str: &str,
    ref_name: &str,
    sha: &str,
    cwd: &std::path::Path,
    local_env: &[(String, String)],
    masker: &std::sync::Arc<crate::secrets::SecretMasker>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Option<Ending> {
    assert!(is_commit(sha), "pin_mirror_ref requires a full 40-char commit SHA");
    assert!(is_valid_mirror_commit_ref(ref_name), "ref_name must be a valid mirror commit ref");
    let pin_ref = vec![
        "git".to_owned(),
        "-c".to_owned(),
        "gc.autoDetach=false".to_owned(),
        "--git-dir".to_owned(),
        mirror_str.to_owned(),
        "update-ref".to_owned(),
        ref_name.to_owned(),
        sha.to_owned(),
    ];
    run_git_step(&pin_ref, cwd, local_env, masker, logs, stopper).await
}

fn network_fetch_argv(
    mirror_str: &str,
    url: &str,
    sha: &str,
    ref_name: &str,
    policy: FetchRetryPolicy,
) -> Vec<String> {
    assert!(!url.starts_with('-'), "fetch URL must not start with '-'");
    assert!(is_commit(sha), "network fetch requires a full 40-char commit SHA");
    assert!(is_valid_mirror_commit_ref(ref_name), "ref_name must be a valid mirror commit ref");
    let refspec = format!("+{sha}:{ref_name}");
    vec![
        "git".to_owned(),
        "-c".to_owned(),
        "gc.autoDetach=false".to_owned(),
        "-c".to_owned(),
        format!("http.lowSpeedLimit={}", policy.low_speed_limit),
        "-c".to_owned(),
        format!("http.lowSpeedTime={}", policy.low_speed_time_secs()),
        "--git-dir".to_owned(),
        mirror_str.to_owned(),
        "fetch".to_owned(),
        "--no-tags".to_owned(),
        "--quiet".to_owned(),
        url.to_owned(),
        refspec,
    ]
}

async fn ensure_mirror_commit<'lock>(
    checkout: &Checkout<'_>,
    target: FetchTarget,
    sha: &str,
    ref_name: &str,
    mut guard: tokio::sync::MutexGuard<'lock, ()>,
    mirror_lock: &'lock tokio::sync::Mutex<()>,
    local_env: &[(String, String)],
    auth_env: &[(String, String)],
    masker: &std::sync::Arc<crate::secrets::SecretMasker>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<(tokio::sync::MutexGuard<'lock, ()>, bool), Ending> {
    assert!(is_commit(sha), "ensure_mirror_commit requires a full 40-char commit SHA");
    assert!(is_valid_mirror_commit_ref(ref_name), "ref_name must be a valid mirror commit ref");
    let policy = checkout.fetch_retry;
    policy.assert_valid();
    let mirror_dir = &checkout.mirror.dir;
    let mirror_str = mirror_dir.to_string_lossy().into_owned();
    let fetch_argv = network_fetch_argv(&mirror_str, &checkout.url, sha, ref_name, policy);
    let label = target.log_label();
    let started = tokio::time::Instant::now();
    let mut released_lock = false;

    for attempt in 1..=policy.max_attempts {
        let has_commit = match mirror_has_commit(mirror_dir, sha, local_env, stopper).await {
            Ok(has_commit) => has_commit,
            Err(cause) => {
                drop(guard);
                return Err(stopped(cause, stopper.limit()));
            },
        };
        if has_commit {
            if attempt > 1 {
                logs.system(&format!("{label} satisfied from local mirror before try {attempt}"))
                    .await;
            }
            if let Some(ending) = pin_mirror_ref(
                &mirror_str,
                ref_name,
                sha,
                checkout.parent,
                local_env,
                masker,
                logs,
                stopper,
            )
            .await
            {
                drop(guard);
                return Err(ending);
            }
            return Ok((guard, released_lock));
        }

        if attempt == 1 && target == FetchTarget::BaseCommit {
            logs.system(&format!("fetching base commit {sha}")).await;
        }

        let step = crate::process::Step {
            argv: &fetch_argv,
            cwd: checkout.parent,
            env: auth_env,
            stdout: crate::upload::Stream::System,
            stderr: crate::upload::Stream::System,
            masker,
        };
        let transient_reason =
            match crate::process::run_with_timeout(&step, logs, stopper, policy.attempt_timeout)
                .await
            {
                crate::process::TimedStepEnd::Step(crate::process::StepEnd::Exited {
                    status,
                    ..
                }) if status.success() => {
                    if attempt > 1 {
                        logs.system(&format!("{label} try {attempt} succeeded")).await;
                    }
                    return Ok((guard, released_lock));
                },
                crate::process::TimedStepEnd::Step(crate::process::StepEnd::Stopped(cause)) => {
                    drop(guard);
                    return Err(stopped(cause, stopper.limit()));
                },
                crate::process::TimedStepEnd::Step(crate::process::StepEnd::SpawnFailed(error)) => {
                    drop(guard);
                    return Err(failed(None, format!("Could not start `git`: {error}.")));
                },
                crate::process::TimedStepEnd::Step(crate::process::StepEnd::WaitFailed(error)) => {
                    drop(guard);
                    return Err(failed(None, format!("Lost track of `git fetch`: {error}.")));
                },
                crate::process::TimedStepEnd::AttemptTimedOut { stderr_tail } => {
                    match classify_git_fetch_stderr(&stderr_tail, masker) {
                        GitFetchFailure::TransientNetwork(reason) => reason,
                        GitFetchFailure::Unclassified => {
                            format!("timed out after {}", backoff_text(policy.attempt_timeout))
                        },
                        GitFetchFailure::Permanent => {
                            drop(guard);
                            return Err(failed(
                                None,
                                format!(
                                    "`git fetch` timed out after {}, see the log.",
                                    backoff_text(policy.attempt_timeout)
                                ),
                            ));
                        },
                    }
                },
                crate::process::TimedStepEnd::Step(crate::process::StepEnd::Exited {
                    status,
                    stderr_tail,
                    ..
                }) => {
                    if status.code().is_some()
                        && let GitFetchFailure::TransientNetwork(reason) =
                            classify_git_fetch_stderr(&stderr_tail, masker)
                    {
                        reason
                    } else {
                        drop(guard);
                        return Err(failed(
                            None,
                            format!("`git fetch` failed ({status}), see the log."),
                        ));
                    }
                },
            };

        if let Some(cause) = stopper.check_stopped().await {
            drop(guard);
            return Err(stopped(cause, stopper.limit()));
        }

        let should_retry =
            attempt < policy.max_attempts && started.elapsed() < policy.min_total_duration;
        if !should_retry {
            let elapsed = elapsed_text(started.elapsed());
            let line = masker.mask_str(&format!(
                "{label} try {attempt} failed: {transient_reason}; giving up after {elapsed}"
            ));
            logs.system(&line).await;
            drop(guard);
            let summary =
                network_fetch_failure_summary(target, attempt, &elapsed, &transient_reason, masker);
            return Err(network_failed(summary));
        }

        let delay = policy.backoff_for_attempt(attempt);
        let next_attempt = attempt + 1;
        let line = masker.mask_str(&format!(
            "{label} try {attempt} failed: {transient_reason}; try {next_attempt} starts in {}",
            backoff_text(delay)
        ));
        logs.system(&line).await;
        drop(guard);
        released_lock = true;

        tokio::select! {
            biased;
            cause = stopper.wait() => return Err(stopped(cause, stopper.limit())),
            () = tokio::time::sleep(delay) => {},
        }
        guard = tokio::select! {
            biased;
            cause = stopper.wait() => return Err(stopped(cause, stopper.limit())),
            locked = mirror_lock.lock() => locked,
        };
    }

    unreachable!("ensure_mirror_commit exits inside bounded policy.max_attempts loop")
}

async fn check_out(
    checkout: &Checkout<'_>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Option<Ending> {
    assert!(is_commit(checkout.sha), "check_out requires a full 40-char commit SHA");
    if let Some(base_sha) = checkout.base_sha {
        assert!(is_commit(base_sha), "check_out base_sha must be a full 40-char commit SHA");
    }
    assert!(!checkout.url.starts_with('-'), "checkout URL must not start with '-'");
    assert!(checkout.mirror.dir.is_absolute(), "mirror dir must be an absolute path");

    let masker = match checkout.auth {
        Some(auth) => crate::secrets::SecretMasker::from_secrets(auth.mask_secrets().iter()),
        None => Ok(crate::secrets::SecretMasker::empty()),
    };
    let masker = match masker {
        Ok(masker) => std::sync::Arc::new(masker),
        Err(error) => {
            return Some(failed(None, format!("Could not mask the clone token: {error}.")));
        },
    };
    let auth_env = git_env(checkout.env, checkout.auth);
    let local_env = git_env(checkout.env, None);
    let dir = checkout.dir.to_string_lossy().into_owned();
    let mirror_dir = &checkout.mirror.dir;
    let mirror_str = mirror_dir.to_string_lossy().into_owned();

    let mut guard = tokio::select! {
        biased;
        cause = stopper.wait() => return Some(stopped(cause, stopper.limit())),
        guard = checkout.mirror.lock.lock() => guard,
    };
    if !mirror_dir.join("HEAD").exists() {
        let init_mirror = vec![
            "git".to_owned(),
            "init".to_owned(),
            "--bare".to_owned(),
            "--quiet".to_owned(),
            mirror_str.clone(),
        ];
        if let Some(ending) =
            run_git_step(&init_mirror, checkout.parent, &local_env, &masker, logs, stopper).await
        {
            drop(guard);
            return Some(ending);
        }
    }
    let commit_ref = format!("{MIRROR_REF_PREFIX}/{}", checkout.sha);
    guard = match ensure_mirror_commit(
        checkout,
        FetchTarget::Commit,
        checkout.sha,
        &commit_ref,
        guard,
        &checkout.mirror.lock,
        &local_env,
        &auth_env,
        &masker,
        logs,
        stopper,
    )
    .await
    {
        Ok((guard, _)) => guard,
        Err(ending) => return Some(ending),
    };
    let mut base_ref = None;
    if let Some(base_sha) = checkout.base_sha
        && base_sha != checkout.sha
    {
        let ref_name = format!("{MIRROR_REF_PREFIX}/{base_sha}");
        let mut reconciled = false;
        for _ in 0..MIRROR_PAIR_RECONCILE_MAX {
            let base_released_lock;
            (guard, base_released_lock) = match ensure_mirror_commit(
                checkout,
                FetchTarget::BaseCommit,
                base_sha,
                &ref_name,
                guard,
                &checkout.mirror.lock,
                &local_env,
                &auth_env,
                &masker,
                logs,
                stopper,
            )
            .await
            {
                Ok(result) => result,
                Err(ending) => return Some(ending),
            };
            if !base_released_lock {
                reconciled = true;
                break;
            }
            let commit_released_lock;
            (guard, commit_released_lock) = match ensure_mirror_commit(
                checkout,
                FetchTarget::Commit,
                checkout.sha,
                &commit_ref,
                guard,
                &checkout.mirror.lock,
                &local_env,
                &auth_env,
                &masker,
                logs,
                stopper,
            )
            .await
            {
                Ok(result) => result,
                Err(ending) => return Some(ending),
            };
            if !commit_released_lock {
                reconciled = true;
                break;
            }
        }
        if !reconciled {
            drop(guard);
            return Some(network_failed(
                "Network failure: `git fetch` could not keep both the head and base commits \
                 pinned in the local mirror across retries."
                    .to_owned(),
            ));
        }
        base_ref = Some(ref_name);
    }
    let mut keep_refs: Vec<&str> = Vec::with_capacity(2);
    keep_refs.push(&commit_ref);
    if let Some(ref_name) = base_ref.as_deref() {
        keep_refs.push(ref_name);
    }
    if let Err(cause) = prune_mirror_refs(mirror_dir, &keep_refs, &local_env, stopper).await {
        drop(guard);
        return Some(stopped(cause, stopper.limit()));
    }

    let init_worktree = vec!["git".to_owned(), "init".to_owned(), "--quiet".to_owned(), dir];
    if let Some(ending) =
        run_git_step(&init_worktree, checkout.parent, &local_env, &masker, logs, stopper).await
    {
        drop(guard);
        return Some(ending);
    }
    let mut fetch_local = vec![
        "git".to_owned(),
        "fetch".to_owned(),
        "--no-tags".to_owned(),
        "--quiet".to_owned(),
        mirror_str,
        commit_ref,
    ];
    if let Some(ref_name) = base_ref {
        fetch_local.push(ref_name);
    }
    let local_fetch_ending =
        run_git_step(&fetch_local, checkout.dir, &local_env, &masker, logs, stopper).await;
    drop(guard);
    if let Some(ending) = local_fetch_ending {
        return Some(ending);
    }

    let detach = vec![
        "git".to_owned(),
        "checkout".to_owned(),
        "--quiet".to_owned(),
        "--detach".to_owned(),
        checkout.sha.to_owned(),
    ];
    run_git_step(&detach, checkout.dir, &local_env, &masker, logs, stopper).await
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExecutedCommand {
    argv: Vec<String>,
    cwd: std::path::PathBuf,
    env: Vec<(String, String)>,
}

#[derive(Default)]
enum FlakeObservation {
    #[default]
    Unknown,
    Known(bool),
    Probe(crate::agent::FlakeChecksKey),
}

async fn root_flake_is_file(source: &std::path::Path) -> Option<bool> {
    match tokio::fs::metadata(source.join(crate::config::FLAKE_FILE_NAME)).await {
        Ok(metadata) => Some(metadata.is_file()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(false),
        Err(error) => {
            tracing::debug!(%error, "checking flake.nix existence failed");
            None
        },
    }
}

fn plan_flake_probe(
    context: &crate::agent::Context,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
) -> FlakeObservation {
    let url = clone_url(&context.options.git_base_url, &project.github_owner, &project.github_repo);
    let key = crate::agent::FlakeChecksKey {
        mirror_key: mirror_key(&url),
        head_sha: run.head_sha.clone(),
    };
    FlakeObservation::Probe(key)
}

#[derive(Default)]
struct ExecutionStats {
    executed: Option<ExecutedCommand>,
    build_roots: Option<crate::nix::roots::GcRoots>,
    checkout_duration: Option<std::time::Duration>,
    eval_duration: Option<std::time::Duration>,
    build_duration: Option<std::time::Duration>,
    nix_builds: Option<crate::proto::NixBuildCounts>,
    eval_cache_status: Option<crate::proto::EvalCacheStatusCounts>,
    resources: Option<crate::resources::MeasuredResources>,
    flake: FlakeObservation,
    summary_json: Option<String>,
    flake_inputs: Option<crate::flake_inputs::Shared>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum MutationJobMode {
    Diff,
}

#[derive(Debug, Default, serde::Deserialize)]
struct RawBatchJobSpec {
    #[serde(default)]
    mode: Option<MutationJobMode>,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    binary: Option<String>,
    #[serde(default)]
    tool: Option<project_config::MutationTool>,
    package: Option<String>,
    #[serde(default)]
    directory: Option<String>,
    #[serde(default)]
    scope: Vec<String>,
    #[serde(default)]
    command: Option<Vec<String>>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    cpu_millicores: Option<u32>,
    #[serde(default)]
    memory_mib: Option<u32>,
    #[serde(default)]
    ci_slot_weight: Option<u32>,
    #[serde(default)]
    duration_seconds: Option<u32>,
    #[serde(default)]
    deadline_seconds: Option<u32>,
    #[serde(default)]
    seed_corpus_dir: Option<String>,
    #[serde(default)]
    dictionary: Option<String>,
    #[serde(default)]
    max_len: Option<u32>,
    #[serde(default)]
    timeout_seconds: Option<u32>,
    #[serde(default)]
    fail_on_survivor: Option<bool>,
    #[serde(default)]
    base_sha: Option<String>,
    #[serde(default)]
    shard_index: Option<u16>,
    #[serde(default)]
    shard_count: Option<u16>,
    #[serde(default)]
    overrun_policy: Option<project_config::OverrunPolicy>,
}

struct ParsedBatchSpec {
    spec: runner::RunSpec,
    fuzz_binary: Option<String>,
    diff_request: Option<MutationDiffRequest>,
    allows_overrun: bool,
    window_deadline_seconds: std::num::NonZeroU32,
}

struct MutationDiffRequest {
    base_sha: String,
    policy: crate::mutation_diff::MutationDiffPolicy,
    target_packages: Vec<String>,
}

fn has_in_diff_scope_arg(args: &[String]) -> bool {
    for arg in args {
        if arg == "--" {
            break;
        }
        let flag = arg.split_once('=').map_or(arg.as_str(), |(head, _)| head);
        if matches!(flag, "-D" | "--in-diff") || arg.starts_with("-D") {
            return true;
        }
    }
    false
}

const MUTATION_SHARD_COUNT_MIN: u16 = 1;
const MUTATION_SHARD_COUNT_MAX: u16 = 31;

const _: () = assert!(MUTATION_SHARD_COUNT_MIN == 1);
const _: () = assert!(MUTATION_SHARD_COUNT_MAX == 31);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MutationShardSpec {
    index: u16,
    count: u16,
}

fn parse_mutation_shard(
    shard_index: Option<u16>,
    shard_count: Option<u16>,
) -> Result<Option<MutationShardSpec>, String> {
    match (shard_index, shard_count) {
        (None, None) => Ok(None),
        (Some(index), Some(count)) => {
            if !(MUTATION_SHARD_COUNT_MIN..=MUTATION_SHARD_COUNT_MAX).contains(&count) {
                return Err(format!(
                    "mutation job shard_count {count} must be within \
                     {MUTATION_SHARD_COUNT_MIN}..={MUTATION_SHARD_COUNT_MAX}",
                ));
            }
            if index >= count {
                return Err(format!(
                    "mutation job shard_index {index} must be less than shard_count {count}",
                ));
            }
            let spec = MutationShardSpec { index, count };
            assert!(spec.count >= MUTATION_SHARD_COUNT_MIN);
            assert!(spec.count <= MUTATION_SHARD_COUNT_MAX);
            assert!(spec.index < spec.count);
            Ok(Some(spec))
        },
        _ => Err("mutation job spec must set both shard_index and shard_count".to_owned()),
    }
}

fn scope_has_shard_flag(scope: &[String]) -> bool {
    scope
        .iter()
        .take_while(|arg| arg.as_str() != "--")
        .any(|arg| arg == "--shard" || arg.starts_with("--shard="))
}

fn batch_run_id(job: &crate::proto::Job, lease_id: i64) -> uuid::Uuid {
    assert!(lease_id >= 1, "batch_run_id requires positive lease_id");
    let parsed_public = job.public_id.as_deref().and_then(|raw| uuid::Uuid::parse_str(raw).ok());
    if lease_id == 1
        && let Some(public_id) = parsed_public
    {
        return public_id;
    }
    let mut hasher = sha2::Sha256::new();
    hasher.update(b"garimpo-fuzz-run-id-v1");
    if let Some(public_id) = parsed_public {
        hasher.update(public_id.as_bytes());
    } else {
        hasher.update(job.id.to_be_bytes());
    }
    hasher.update(lease_id.to_be_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let derived = uuid::Uuid::from_bytes(bytes);
    assert!(!derived.is_nil());
    derived
}

#[derive(serde::Deserialize)]
struct BatchSlotWeightHints {
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    memory_mib: Option<u32>,
    #[serde(default)]
    ci_slot_weight: Option<u32>,
}

fn is_valid_job_holder_name(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 128
        && bytes[0].is_ascii_alphanumeric()
        && bytes.iter().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'/' | b'-')
        })
}

pub(crate) fn batch_slot_hold_for_assignment(
    assignment: &crate::proto::LeasedJobAssignment,
    ci_slot_memory_mib: std::num::NonZeroU32,
    max_concurrency: std::num::NonZeroU16,
) -> Option<(u16, String)> {
    let job = assignment.job.as_ref()?;
    let kind = match crate::proto::JobKind::try_from(job.kind) {
        Ok(crate::proto::JobKind::Mutation) => runner::RunKind::Mutation,
        Ok(crate::proto::JobKind::Fuzz) => runner::RunKind::Fuzz,
        _ => return None,
    };
    let Ok(hints) = serde_json::from_str::<BatchSlotWeightHints>(&job.spec_json) else {
        let fallback = if is_valid_job_holder_name(&job.name) {
            job.name.clone()
        } else {
            kind.as_str().to_owned()
        };
        return Some((0, fallback));
    };
    let memory_mib = hints.memory_mib.unwrap_or(DEFAULT_BATCH_MEMORY_MIB);
    let explicit_weight =
        hints.ci_slot_weight.filter(|weight| *weight <= project_config::CI_SLOT_WEIGHT_MAX);
    let weight = crate::slots::compute_batch_ci_slot_weight(
        memory_mib,
        explicit_weight,
        ci_slot_memory_mib,
        max_concurrency,
    );
    let target_name = hints.target.filter(|value| !value.is_empty()).unwrap_or_else(|| {
        job.name.strip_prefix(&format!("{kind}:")).unwrap_or(&job.name).to_owned()
    });
    let candidate = format!("{kind}:{target_name}");
    let held_by = if is_valid_job_holder_name(&candidate) {
        candidate
    } else if is_valid_job_holder_name(&job.name) {
        job.name.clone()
    } else {
        kind.as_str().to_owned()
    };
    Some((weight, held_by))
}

fn parse_batch_job_spec(
    job: &crate::proto::Job,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    lease_id: i64,
) -> Result<ParsedBatchSpec, String> {
    let kind = match crate::proto::JobKind::try_from(job.kind) {
        Ok(crate::proto::JobKind::Mutation) => runner::RunKind::Mutation,
        Ok(crate::proto::JobKind::Fuzz) => runner::RunKind::Fuzz,
        _ => return Err(format!("unexpected batch job kind {}", job.kind)),
    };
    let mut raw: RawBatchJobSpec = serde_json::from_str(&job.spec_json)
        .map_err(|error| format!("invalid batch job spec_json: {error}"))?;
    if raw.env.contains_key("GARIMPO_MUTATION_TOOL") || raw.env.contains_key("GARIMPO_MUTATION_DIR")
    {
        return Err(
            "GARIMPO_MUTATION_TOOL and GARIMPO_MUTATION_DIR are managed by the worker".to_owned()
        );
    }
    if kind != runner::RunKind::Mutation
        && (raw.mode.is_some() || raw.tool.is_some() || raw.directory.is_some())
    {
        return Err("mode, tool, and directory are only supported for mutation jobs".to_owned());
    }
    let mutation_tool = raw.tool.unwrap_or(project_config::MutationTool::CargoMutants);
    let is_mutation_diff = raw.mode == Some(MutationJobMode::Diff);
    if kind == runner::RunKind::Mutation {
        if is_mutation_diff && mutation_tool != project_config::MutationTool::CargoMutants {
            return Err("mutation-diff is only supported for cargo_mutants targets".to_owned());
        }
        match mutation_tool {
            project_config::MutationTool::CargoMutants => {
                if raw.directory.is_some() {
                    return Err(
                        "directory is not supported for cargo_mutants mutation jobs".to_owned()
                    );
                }
            },
            project_config::MutationTool::Stryker => {
                if raw.package.is_some() {
                    return Err("package is not supported for stryker mutation jobs".to_owned());
                }
                if raw.shard_index.is_some() || raw.shard_count.is_some() {
                    return Err("sharding is not supported for stryker mutation jobs".to_owned());
                }
            },
        }
    }
    let diff_request = if is_mutation_diff {
        if !crate::mutation_diff::is_nonzero_commit(&run.head_sha) {
            return Err(format!("`{}` is not a full commit SHA.", run.head_sha));
        }
        let base_sha = raw
            .base_sha
            .take()
            .or_else(|| run.base_sha.clone())
            .ok_or_else(|| "mutation-diff job is missing base_sha".to_owned())?;
        if !crate::mutation_diff::is_nonzero_commit(&base_sha) {
            return Err(format!("mutation-diff base_sha `{base_sha}` is not a full commit SHA."));
        }
        if has_in_diff_scope_arg(&raw.scope) || has_in_diff_scope_arg(&raw.args) {
            return Err("mutation-diff scope must not pass --in-diff or -D".to_owned());
        }
        let target_packages =
            crate::mutation_diff::extract_target_packages(raw.package.as_deref(), &raw.scope);
        Some(MutationDiffRequest {
            base_sha,
            policy: crate::mutation_diff::MutationDiffPolicy {
                fail_on_survivor: raw.fail_on_survivor.unwrap_or(false),
            },
            target_packages,
        })
    } else {
        None
    };

    let target_name = raw.target.filter(|value| !value.is_empty()).unwrap_or_else(|| {
        job.name.strip_prefix(&format!("{kind}:")).unwrap_or(&job.name).to_owned()
    });
    if kind == runner::RunKind::Mutation {
        match mutation_tool {
            project_config::MutationTool::CargoMutants => {
                raw.env.insert("CARGO_NET_OFFLINE".to_owned(), "true".to_owned());
            },
            project_config::MutationTool::Stryker => {
                raw.env.insert("GARIMPO_MUTATION_TOOL".to_owned(), "stryker".to_owned());
                if let Some(directory) = raw.directory.as_deref() {
                    let normalized = project_config::normalize_priority_path_prefix(directory)
                        .ok_or_else(|| {
                            format!("invalid stryker mutation directory `{directory}`")
                        })?;
                    raw.env.insert("GARIMPO_MUTATION_DIR".to_owned(), normalized);
                }
            },
        }
    }
    let mut fuzz_binary = None;
    let (command, args) = if let Some(command) = raw.command.filter(|cmd| !cmd.is_empty()) {
        (command, raw.args)
    } else if kind == runner::RunKind::Mutation {
        match mutation_tool {
            project_config::MutationTool::CargoMutants => {
                let mut args = Vec::new();
                if let Some(package) = raw.package {
                    args.extend(["--package".to_owned(), package]);
                }
                if let Some(shard) = parse_mutation_shard(raw.shard_index, raw.shard_count)?
                    && !scope_has_shard_flag(&raw.scope)
                {
                    args.extend(["--shard".to_owned(), format!("{}/{}", shard.index, shard.count)]);
                }
                args.extend(raw.scope);
                (vec!["garimpo-job-run".to_owned(), "cargo".to_owned(), "mutants".to_owned()], args)
            },
            project_config::MutationTool::Stryker => {
                if raw.scope.len() > project_config::SCOPE_ARGS_MAX {
                    return Err(format!(
                        "stryker scope has {} args, exceeding maximum {}",
                        raw.scope.len(),
                        project_config::SCOPE_ARGS_MAX,
                    ));
                }
                for (index, arg) in raw.scope.iter().enumerate() {
                    let leading_positional = index == 0 && !arg.starts_with('-');
                    if arg.len() > project_config::SCOPE_ARG_MAX_LEN
                        || arg.trim().is_empty()
                        || arg.chars().any(char::is_control)
                        || leading_positional
                        || project_config::is_forbidden_mutation_scope_arg(
                            project_config::MutationTool::Stryker,
                            arg,
                        )
                    {
                        return Err(format!("invalid stryker scope argument `{arg}`"));
                    }
                }
                (
                    vec!["garimpo-job-run".to_owned(), "stryker".to_owned(), "run".to_owned()],
                    raw.scope,
                )
            },
        }
    } else if let Some(binary) = raw.binary.filter(|bin| !bin.is_empty()) {
        let mut args = Vec::new();
        if let Some(max_len) = raw.max_len {
            if max_len == 0 {
                return Err("fuzz job max_len must be positive".to_owned());
            }
            args.push(format!("-max_len={max_len}"));
        }
        if let Some(timeout_seconds) = raw.timeout_seconds {
            if timeout_seconds == 0 {
                return Err("fuzz job timeout_seconds must be positive".to_owned());
            }
            args.push(format!("-timeout={timeout_seconds}"));
        }
        args.extend(raw.args);
        fuzz_binary = Some(binary.clone());
        (vec!["garimpo-job-run".to_owned(), binary], args)
    } else {
        return Err("fuzz job spec must set binary or command".to_owned());
    };
    let cpu_raw = raw.cpu_millicores.unwrap_or(DEFAULT_BATCH_CPU_MILLICORES);
    let cpu_millicores = std::num::NonZeroU32::new(cpu_raw)
        .ok_or_else(|| "batch job cpu_millicores must be positive".to_owned())?;
    let memory_raw = raw.memory_mib.unwrap_or(DEFAULT_BATCH_MEMORY_MIB);
    let memory_mib = std::num::NonZeroU32::new(memory_raw)
        .ok_or_else(|| "batch job memory_mib must be positive".to_owned())?;
    let allows_overrun = kind == runner::RunKind::Mutation
        && !is_mutation_diff
        && raw.overrun_policy == Some(project_config::OverrunPolicy::AllowOverrun);
    if let Some(weight) = raw.ci_slot_weight
        && weight > project_config::CI_SLOT_WEIGHT_MAX
    {
        return Err(format!(
            "batch job ci_slot_weight {weight} exceeds maximum {}",
            project_config::CI_SLOT_WEIGHT_MAX,
        ));
    }
    let default_deadline = if is_mutation_diff {
        project_config::MUTATION_DIFF_TIMEOUT_SECONDS_DEFAULT
    } else {
        DEFAULT_BATCH_DURATION_SECONDS
    };
    let deadline_raw = raw.deadline_seconds.or(raw.duration_seconds).unwrap_or(default_deadline);
    if is_mutation_diff
        && (deadline_raw == 0 || deadline_raw > project_config::MUTATION_DIFF_TIMEOUT_SECONDS_MAX)
    {
        return Err(format!(
            "mutation-diff timeout {deadline_raw}s exceeds allowed bound 1..={}s",
            project_config::MUTATION_DIFF_TIMEOUT_SECONDS_MAX,
        ));
    }
    let window_deadline_seconds = std::num::NonZeroU32::new(deadline_raw)
        .ok_or_else(|| "batch job duration_seconds must be positive".to_owned())?;
    let deadline_seconds = if allows_overrun {
        runner::spec::DEFAULT_MAX_DEADLINE_SECONDS
    } else {
        window_deadline_seconds
    };
    if is_mutation_diff {
        assert!(!allows_overrun);
        assert!(deadline_seconds.get() <= project_config::MUTATION_DIFF_TIMEOUT_SECONDS_MAX);
        assert!(diff_request.is_some());
    }
    Ok(ParsedBatchSpec {
        spec: runner::RunSpec {
            run_id: batch_run_id(job, lease_id),
            project_slug: project.slug.clone(),
            target_name,
            kind,
            image: raw.image.unwrap_or_default(),
            command,
            args,
            env: raw.env,
            commit_ref: run.head_sha.clone(),
            cpu_millicores,
            memory_mib,
            deadline_seconds,
            data_mount_path: "/data".to_owned(),
            seed_corpus_dir: raw.seed_corpus_dir,
            dictionary: raw.dictionary,
        },
        fuzz_binary,
        diff_request,
        allows_overrun,
        window_deadline_seconds,
    })
}

#[cfg(test)]
fn build_batch_run_spec(
    job: &crate::proto::Job,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    lease_id: i64,
) -> Result<runner::RunSpec, String> {
    parse_batch_job_spec(job, run, project, lease_id).map(|parsed| parsed.spec)
}

fn upload_artifact_retry_action(
    status: &tonic::Status,
    attempt: u32,
    elapsed: std::time::Duration,
) -> CompleteRetryAction {
    if matches!(status.code(), tonic::Code::AlreadyExists | tonic::Code::ResourceExhausted) {
        return CompleteRetryAction::Stop;
    }
    complete_retry_action(status, false, attempt, elapsed)
}

async fn upload_job_artifact(
    client: &crate::agent::Client,
    metadata: crate::proto::UploadJobArtifactMetadata,
    payload: Option<&[u8]>,
    attempt_timeout: std::time::Duration,
) -> Result<String, tonic::Status> {
    assert!(metadata.job_id > 0, "upload_job_artifact requires positive job_id");
    assert!(metadata.lease_id > 0, "upload_job_artifact requires positive lease_id");
    assert_eq!(
        metadata.has_payload,
        payload.is_some(),
        "upload_job_artifact has_payload must match payload presence",
    );
    let started = tokio::time::Instant::now();
    for attempt in 1..=REPORT_ATTEMPTS {
        let mut messages = Vec::new();
        messages.push(crate::proto::UploadJobArtifactRequest {
            payload: Some(crate::proto::upload_job_artifact_request::Payload::Metadata(
                metadata.clone(),
            )),
        });
        if let Some(bytes) = payload {
            for chunk in bytes.chunks(ARTIFACT_UPLOAD_CHUNK_BYTES) {
                messages.push(crate::proto::UploadJobArtifactRequest {
                    payload: Some(crate::proto::upload_job_artifact_request::Payload::Chunk(
                        chunk.to_vec(),
                    )),
                });
            }
        }
        let mut request = tonic::Request::new(tokio_stream::iter(messages));
        request.set_timeout(attempt_timeout);
        match client.clone().upload_job_artifact(request).await {
            Ok(response) => return Ok(response.into_inner().artifact_public_id),
            Err(status) => {
                match upload_artifact_retry_action(&status, attempt, started.elapsed()) {
                    CompleteRetryAction::RetryAfterBackoff(delay) => {
                        tracing::warn!(attempt, %status, "uploading job artifact failed; retrying");
                        tokio::time::sleep(delay).await;
                    },
                    CompleteRetryAction::RetryWithoutStats | CompleteRetryAction::Stop => {
                        return Err(status);
                    },
                }
            },
        }
    }
    unreachable!("upload_job_artifact loop terminates within REPORT_ATTEMPTS")
}

fn truncate_utf8_bytes(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

fn build_crash_metadata_json(
    target_name: &str,
    crash: &crate::batch::CollectedCrash,
    libfuzzer_report: Option<&artifacts::libfuzzer::LibFuzzerReport>,
) -> String {
    let error_summary = libfuzzer_report
        .and_then(|parsed| parsed.error_summary.as_deref())
        .map(|summary| truncate_utf8_bytes(summary, artifacts::libfuzzer::ERROR_LINE_BYTES_MAX));
    let error_lines = libfuzzer_report.map_or(&[][..], |parsed| parsed.error_lines.as_slice());
    let stack_frames = libfuzzer_report.map_or(&[][..], |parsed| parsed.stack_frames.as_slice());
    let signature = artifacts::libfuzzer::crash_signature(
        target_name,
        crash.kind,
        error_summary,
        stack_frames,
        &crash.sha256_hex,
    );
    let stack_lines =
        artifacts::libfuzzer::format_stack_lines(error_summary, error_lines, stack_frames);

    let mut meta = serde_json::Map::new();
    meta.insert("target".to_owned(), serde_json::json!(target_name));
    meta.insert("kind".to_owned(), serde_json::json!(crash.kind.as_str()));
    meta.insert("filename".to_owned(), serde_json::json!(crash.filename));
    meta.insert("sha256_hex".to_owned(), serde_json::json!(crash.sha256_hex));
    meta.insert("signature".to_owned(), serde_json::json!(signature));
    if let Some(summary) = error_summary {
        meta.insert("error_summary".to_owned(), serde_json::json!(summary));
    }
    meta.insert("stack_lines".to_owned(), serde_json::Value::Array(Vec::new()));

    let mut used_bytes = serde_json::Value::Object(meta.clone()).to_string().len();
    let mut kept_lines = Vec::new();
    for line in stack_lines {
        let entry = serde_json::Value::String(line);
        let extra = entry.to_string().len().saturating_add(1);
        if used_bytes.saturating_add(extra) > CRASH_METADATA_JSON_BYTES_MAX {
            break;
        }
        used_bytes = used_bytes.saturating_add(extra);
        kept_lines.push(entry);
    }
    meta.insert("stack_lines".to_owned(), serde_json::Value::Array(kept_lines));
    let serialized = serde_json::Value::Object(meta).to_string();
    assert!(
        serialized.len() <= CRASH_METADATA_JSON_BYTES_MAX,
        "crash metadata_json exceeded {} bytes: {}",
        CRASH_METADATA_JSON_BYTES_MAX,
        serialized.len(),
    );
    serialized
}

async fn upload_fuzz_crashes(
    client: &crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    target_name: &str,
    report: &crate::batch::StreamedBatchReport,
) -> Result<(), String> {
    for crash in &report.crashes {
        assert_eq!(u64::try_from(crash.payload.len()), Ok(crash.size_bytes));
        let crash_meta_json =
            build_crash_metadata_json(target_name, crash, report.libfuzzer_report.as_ref());
        let metadata = crate::proto::UploadJobArtifactMetadata {
            job_id,
            lease_id,
            kind: Some(crate::proto::ArtifactKindInput {
                kind: Some(crate::proto::artifact_kind_input::Kind::Crash(())),
            }),
            relative_path: crash.relative_path.clone(),
            size_bytes: crash.size_bytes,
            sha256: crash.sha256.to_vec(),
            metadata_json: crash_meta_json,
            has_payload: true,
        };
        upload_job_artifact(client, metadata, Some(&crash.payload), ARTIFACT_UPLOAD_TIMEOUT)
            .await
            .map_err(|status| format!("crash artifact {}: {status}", crash.relative_path))?;
    }
    Ok(())
}

async fn upload_fuzz_artifacts(
    client: &crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    target_name: &str,
    report: &crate::batch::StreamedBatchReport,
) -> Result<(), String> {
    let upload = upload_fuzz_crashes(client, job_id, lease_id, target_name, report);
    let Some(corpus) = report.corpus_scan else {
        assert_ne!(report.crashes.len(), 0);
        return tokio::time::timeout(FUZZ_SALVAGE_UPLOAD_TIMEOUT, upload).await.map_err(|_| {
            format!("stopped uploading crashes after {}", elapsed_text(FUZZ_SALVAGE_UPLOAD_TIMEOUT))
        })?;
    };
    upload.await?;

    let mut corpus_meta = serde_json::Map::new();
    corpus_meta.insert("target".to_owned(), serde_json::json!(target_name));
    corpus_meta.insert("files".to_owned(), serde_json::json!(corpus.files));
    corpus_meta.insert("total_bytes".to_owned(), serde_json::json!(corpus.total_bytes));
    corpus_meta.insert("corpus_dir".to_owned(), serde_json::json!(report.corpus_dir));
    if corpus.truncated {
        corpus_meta.insert("corpus_scan_truncated".to_owned(), serde_json::json!(true));
    }
    if let Some(stats) = report.libfuzzer_report.as_ref().and_then(|parsed| parsed.stats) {
        corpus_meta.insert("executions".to_owned(), serde_json::json!(stats.executions));
        corpus_meta.insert("execs_per_sec".to_owned(), serde_json::json!(stats.execs_per_sec));
        corpus_meta.insert("coverage_edges".to_owned(), serde_json::json!(stats.coverage_edges));
        corpus_meta.insert("features".to_owned(), serde_json::json!(stats.features));
        corpus_meta.insert("peak_rss_mb".to_owned(), serde_json::json!(stats.rss_mb));
    }
    let corpus_meta_json = serde_json::Value::Object(corpus_meta).to_string();
    let corpus_digest: [u8; 32] = sha2::Sha256::digest(corpus_meta_json.as_bytes()).into();
    let corpus_summary_path = if lease_id == 1 {
        format!("{}/summary.json", report.corpus_dir)
    } else {
        format!("{}/lease-{lease_id}/summary.json", report.corpus_dir)
    };
    let corpus_metadata = crate::proto::UploadJobArtifactMetadata {
        job_id,
        lease_id,
        kind: Some(crate::proto::ArtifactKindInput {
            kind: Some(crate::proto::artifact_kind_input::Kind::CorpusSummary(())),
        }),
        relative_path: corpus_summary_path.clone(),
        size_bytes: corpus.total_bytes,
        sha256: corpus_digest.to_vec(),
        metadata_json: corpus_meta_json,
        has_payload: false,
    };
    upload_job_artifact(client, corpus_metadata, None, ARTIFACT_UPLOAD_TIMEOUT)
        .await
        .map_err(|status| format!("corpus summary {corpus_summary_path}: {status}"))?;
    Ok(())
}

fn build_fuzz_summary_json(
    target_name: &str,
    report: &crate::batch::StreamedBatchReport,
) -> String {
    let mut summary = serde_json::Map::new();
    summary.insert("target".to_owned(), serde_json::json!(target_name));
    if let Some(corpus) = report.corpus_scan {
        summary.insert("corpus_dir".to_owned(), serde_json::json!(report.corpus_dir));
        summary.insert("corpus_files".to_owned(), serde_json::json!(corpus.files));
        summary.insert("corpus_total_bytes".to_owned(), serde_json::json!(corpus.total_bytes));
        if corpus.truncated {
            summary.insert("corpus_scan_truncated".to_owned(), serde_json::json!(true));
        }
    }
    summary.insert("crash_count".to_owned(), serde_json::json!(report.crashes.len()));
    summary.insert("crashes".to_owned(), serde_json::Value::Array(Vec::new()));
    if let Some(stats) = report.libfuzzer_report.as_ref().and_then(|parsed| parsed.stats) {
        summary.insert("executions".to_owned(), serde_json::json!(stats.executions));
        summary.insert("execs_per_sec".to_owned(), serde_json::json!(stats.execs_per_sec));
        summary.insert("coverage_edges".to_owned(), serde_json::json!(stats.coverage_edges));
        summary.insert("features".to_owned(), serde_json::json!(stats.features));
        summary.insert("peak_rss_mb".to_owned(), serde_json::json!(stats.rss_mb));
    }
    let error_summary =
        report.libfuzzer_report.as_ref().and_then(|parsed| parsed.error_summary.as_deref());
    let stack_frames =
        report.libfuzzer_report.as_ref().map_or(&[][..], |parsed| parsed.stack_frames.as_slice());
    let mut used_bytes = serde_json::Value::Object(summary.clone()).to_string().len();
    let mut crashes = Vec::new();
    for crash in &report.crashes {
        let signature = artifacts::libfuzzer::crash_signature(
            target_name,
            crash.kind,
            error_summary,
            stack_frames,
            &crash.sha256_hex,
        );
        let entry = serde_json::json!({
            "relative_path": crash.relative_path,
            "filename": crash.filename,
            "size_bytes": crash.size_bytes,
            "sha256_hex": crash.sha256_hex,
            "kind": crash.kind.as_str(),
            "signature": signature,
        });
        let extra = entry.to_string().len().saturating_add(1);
        if used_bytes.saturating_add(extra) > FUZZ_SUMMARY_JSON_BYTES_MAX {
            break;
        }
        used_bytes = used_bytes.saturating_add(extra);
        crashes.push(entry);
    }
    summary.insert("crashes".to_owned(), serde_json::Value::Array(crashes));
    let serialized = serde_json::Value::Object(summary).to_string();
    assert!(
        serialized.len() <= FUZZ_SUMMARY_JSON_BYTES_MAX,
        "fuzz summary_json exceeded {} bytes: {}",
        FUZZ_SUMMARY_JSON_BYTES_MAX,
        serialized.len(),
    );
    serialized
}

fn is_permanent_batch_spec_error(error: &crate::batch::BatchError) -> bool {
    matches!(
        error,
        crate::batch::BatchError::InvalidSpec(_)
            | crate::batch::BatchError::Layout(_)
            | crate::batch::BatchError::Runner(runner::RunnerError::InvalidSpec { .. })
    )
}

const BATCH_REFUSAL_SUMMARY_BYTES_MAX: usize = 2_048;
const BATCH_REFUSAL_REASON_BYTES_MAX: usize = 128;

const _: () = assert!(BATCH_REFUSAL_REASON_BYTES_MAX > 0);
const _: () = assert!(BATCH_REFUSAL_REASON_BYTES_MAX < BATCH_REFUSAL_SUMMARY_BYTES_MAX);
const _: () = assert!(BATCH_REFUSAL_SUMMARY_BYTES_MAX <= 65_535);

fn sanitize_single_line(raw: &str, max_bytes: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_bytes));
    for word in
        raw.split(|ch: char| ch.is_whitespace() || ch.is_control()).filter(|word| !word.is_empty())
    {
        if !out.is_empty() {
            if out.len() >= max_bytes {
                break;
            }
            out.push(' ');
        }
        let remaining = max_bytes - out.len();
        let slice = &word[..word.floor_char_boundary(remaining)];
        out.push_str(slice);
        if slice.len() < word.len() {
            break;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    assert!(out.len() <= max_bytes);
    assert!(!out.contains('\0'));
    out
}

fn batch_job_refused(spec: &runner::RunSpec, status: u16, reason: &str, message: &str) -> Ending {
    let kind = match spec.kind {
        runner::RunKind::Fuzz => "Fuzz",
        runner::RunKind::Mutation => "Mutation",
    };
    let target = sanitize_single_line(&spec.target_name, runner::spec::METADATA_VALUE_BYTES_MAX);
    let clean_reason = sanitize_single_line(reason, BATCH_REFUSAL_REASON_BYTES_MAX);
    let reason_label = if clean_reason.is_empty() { "Refused" } else { clean_reason.as_str() };
    let prefix = format!(
        "{kind} target `{target}` batch Job was refused by the cluster \
         (HTTP {status} {reason_label})"
    );
    let detail_budget = BATCH_REFUSAL_SUMMARY_BYTES_MAX.saturating_sub(prefix.len() + 2);
    let detail = sanitize_single_line(message, detail_budget);
    let summary =
        if detail.is_empty() { format!("{prefix}.") } else { format!("{prefix}: {detail}") };
    assert!(summary.len() <= BATCH_REFUSAL_SUMMARY_BYTES_MAX);
    assert!(!summary.contains('\0'));
    failed(None, summary)
}

fn classify_batch_error(
    spec: &runner::RunSpec,
    elapsed: std::time::Duration,
    error: &crate::batch::BatchError,
) -> Ending {
    if is_permanent_batch_spec_error(error) {
        return failed(None, format!("invalid batch job spec: {error}"));
    }
    if let crate::batch::BatchError::Runner(runner::RunnerError::JobRefused {
        status,
        reason,
        message,
    }) = error
    {
        return batch_job_refused(spec, *status, reason, message);
    }
    if let crate::batch::BatchError::NeverStarted(block) = error {
        return never_started(spec, elapsed, block);
    }
    infra_failed(format!("batch job runner failed: {error}"))
}

fn never_started(
    spec: &runner::RunSpec,
    elapsed: std::time::Duration,
    block: &runner::StartBlock,
) -> Ending {
    let kind = match spec.kind {
        runner::RunKind::Fuzz => "Fuzz",
        runner::RunKind::Mutation => "Mutation",
    };
    let (target, elapsed) = (&spec.target_name, elapsed_text(elapsed));
    failed(
        None,
        format!("{kind} target `{target}` never started, gave up after {elapsed}: {block}"),
    )
}

async fn finish_skipped_mutation_diff(
    context: &crate::agent::Context,
    job_id: i64,
    lease_id: i64,
    spec: &runner::RunSpec,
    policy: crate::mutation_diff::MutationDiffPolicy,
    reason: &str,
    checkout_duration: std::time::Duration,
    elapsed: std::time::Duration,
) -> (Ending, ExecutionStats) {
    let layout = match artifacts::layout::Layout::for_project(&spec.project_slug) {
        Ok(layout) => layout,
        Err(error) => {
            return (failed(None, format!("Mutation layout: {error}")), ExecutionStats::default());
        },
    };
    let directory = match layout.report_dir(&spec.run_id.to_string()) {
        Ok(dir) => dir.to_string(),
        Err(error) => {
            return (failed(None, format!("Mutation layout: {error}")), ExecutionStats::default());
        },
    };
    let report = artifacts::mutants::MutationReport {
        caught: 0,
        unviable: 0,
        timeout: 0,
        baseline_failed: false,
        missed_mutants: Vec::new(),
    };
    let summary = crate::mutation_diff::format_mutation_summary(
        &spec.target_name,
        &report,
        Some(0),
        Some(policy),
        Some(reason),
    );
    let metadata = serde_json::json!({
        "target": spec.target_name,
        "tested": 0_u64,
        "total": 0_u64,
        "report_path": format!("{directory}/report.json"),
        "caught": 0_u64,
        "missed": 0_u64,
        "timeout": 0_u64,
        "unviable": 0_u64,
        "mode": "diff",
        "fail_on_survivor": policy.fail_on_survivor,
        "skipped": true,
    })
    .to_string();
    let serialized = match serde_json::to_vec(&report) {
        Ok(bytes) => bytes,
        Err(error) => return (failed(None, error.to_string()), ExecutionStats::default()),
    };
    let upload = crate::proto::UploadJobArtifactMetadata {
        job_id,
        lease_id,
        kind: Some(crate::proto::ArtifactKindInput {
            kind: Some(crate::proto::artifact_kind_input::Kind::MutationReport(())),
        }),
        relative_path: format!("{directory}/report.json"),
        size_bytes: u64::try_from(serialized.len()).unwrap_or(u64::MAX),
        sha256: sha2::Sha256::digest(&serialized).to_vec(),
        metadata_json: metadata.clone(),
        has_payload: true,
    };
    if let Err(error) =
        upload_job_artifact(&context.client, upload, Some(&serialized), ARTIFACT_UPLOAD_TIMEOUT)
            .await
    {
        return (
            infra_failed(format!("Mutation artifact report.json: {error}")),
            ExecutionStats {
                checkout_duration: Some(checkout_duration),
                ..ExecutionStats::default()
            },
        );
    }
    (
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
            crate::proto::JobSucceededInput { summary_markdown: Some(summary) },
        )),
        ExecutionStats {
            checkout_duration: Some(checkout_duration),
            build_duration: Some(elapsed),
            summary_json: Some(metadata),
            ..ExecutionStats::default()
        },
    )
}

fn batch_stop_reason(
    context: &crate::agent::Context,
    job_id: i64,
    cause: crate::process::StopCause,
) -> Option<String> {
    match cause {
        crate::process::StopCause::GateVetoed => {
            let veto = context
                .running_jobs
                .stopped_for(job_id)
                .or_else(|| context.gate.current_veto())
                .map_or_else(|| "the worker's gate".to_owned(), |veto| veto.reason);
            Some(format!("Stopped early by the worker: {veto}."))
        },
        crate::process::StopCause::Shutdown => {
            Some("Stopped early: the worker shut down.".to_owned())
        },
        crate::process::StopCause::TimedOut
        | crate::process::StopCause::Cancelled
        | crate::process::StopCause::LeaseLost => None,
    }
}

fn fuzz_terminal_ending(
    spec: &runner::RunSpec,
    state: &runner::JobState,
    elapsed: &str,
    corpus_summary_text: &str,
) -> Ending {
    let target = sanitize_single_line(&spec.target_name, runner::spec::METADATA_VALUE_BYTES_MAX);
    match state {
        runner::JobState::Succeeded => {
            Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
                crate::proto::JobSucceededInput {
                    summary_markdown: Some(format!(
                        "Fuzz target `{target}` finished clean in {elapsed} \
                         (corpus: {corpus_summary_text}).",
                    )),
                },
            ))
        },
        runner::JobState::TimedOut => Ending::Complete(
            crate::proto::complete_job_request::Outcome::TimedOut(crate::proto::JobTimedOutInput {
                summary_markdown: Some(format!(
                    "Fuzz target `{target}` reached its time budget after {elapsed}.",
                )),
            }),
        ),
        runner::JobState::Cancelled => {
            Ending::Complete(crate::proto::complete_job_request::Outcome::Cancelled(
                crate::proto::JobCancelledInput {
                    summary_markdown: Some(format!(
                        "Fuzz target `{target}` was cancelled after {elapsed}.",
                    )),
                },
            ))
        },
        runner::JobState::Failed { .. } if crate::batch::ran_out_of_memory(state) => {
            out_of_memory_ending(
                spec,
                &format!(
                    "Fuzz target `{target}` ran for {elapsed} (corpus: {corpus_summary_text}).",
                ),
            )
        },
        runner::JobState::Failed { exit_code, reason } => failed(
            exit_code.filter(|&code| code != 0),
            format!("Fuzz target `{target}` failed after {elapsed}: {reason}."),
        ),
        runner::JobState::Pending | runner::JobState::Blocked(_) | runner::JobState::Running => {
            unreachable!("execute_leased always returns a terminal state")
        },
    }
}

fn out_of_memory_ending(spec: &runner::RunSpec, summary: &str) -> Ending {
    let text = format!(
        "The kernel stopped the run: it needed more than its {} MiB of memory. {summary}",
        spec.memory_mib,
    );
    assert!(!text.contains('\0'));
    assert!(text.len() <= crate::secrets::CHECK_RUN_MAX_BYTES);
    failed(None, text)
}

async fn finish_fuzz(
    context: &crate::agent::Context,
    job_id: i64,
    lease_id: i64,
    spec: &runner::RunSpec,
    report: &crate::batch::StreamedBatchReport,
    elapsed_duration: std::time::Duration,
    timeout_limit: std::time::Duration,
) -> (Ending, ExecutionStats) {
    assert_eq!(spec.kind, runner::RunKind::Fuzz);
    let timed_out = match report.stopped_by {
        Some(
            cause @ (crate::process::StopCause::Cancelled | crate::process::StopCause::LeaseLost),
        ) => {
            return (Ending::Abandon(cause), ExecutionStats::default());
        },
        Some(
            cause @ (crate::process::StopCause::GateVetoed | crate::process::StopCause::Shutdown),
        ) => {
            assert!(report.corpus_scan.is_none());
            if report.crashes.is_empty() {
                return (Ending::Abandon(cause), ExecutionStats::default());
            }
            false
        },
        Some(crate::process::StopCause::TimedOut) => true,
        None => false,
    };

    let mut stats =
        ExecutionStats { build_duration: Some(elapsed_duration), ..ExecutionStats::default() };
    let target = &spec.target_name;
    if let Err(error) =
        upload_fuzz_artifacts(&context.client, job_id, lease_id, target, report).await
    {
        if !report.crashes.is_empty() {
            let failure = infra_failure(format!("failed to upload fuzz artifacts: {error}"));
            return (Ending::CrashUploadFailed(failure), stats);
        }
        if !timed_out {
            return (infra_failed(format!("failed to upload fuzz artifacts: {error}")), stats);
        }
        tracing::warn!(%error, "failed to upload fuzz artifacts after timeout");
    }
    stats.summary_json = Some(build_fuzz_summary_json(target, report));
    let elapsed = elapsed_text(elapsed_duration);
    let count = report.crashes.len();
    let (exit_code, summary) = if let Some(corpus) = report.corpus_scan {
        let corpus_text = if corpus.truncated {
            format!(
                ">={} files, >={} bytes; scan limit of {} entries reached",
                corpus.files,
                corpus.total_bytes,
                crate::batch::DIR_ENTRIES_MAX,
            )
        } else {
            format!("{} files, {} bytes", corpus.files, corpus.total_bytes)
        };
        if count == 0 {
            let ending = if timed_out {
                stopped(crate::process::StopCause::TimedOut, timeout_limit)
            } else {
                fuzz_terminal_ending(spec, &report.state, &elapsed, &corpus_text)
            };
            return (ending, stats);
        }
        let exit_code = match report.state {
            runner::JobState::Failed { exit_code, .. } => exit_code,
            _ => None,
        };
        let when = if timed_out { "before timing out after" } else { "in" };
        let summary = format!(
            "Fuzz target `{target}` found {count} crash(es) {when} {elapsed} \
             (corpus: {corpus_text})."
        );
        (exit_code, summary)
    } else {
        let reason = report
            .stopped_by
            .and_then(|cause| batch_stop_reason(context, job_id, cause))
            .unwrap_or_else(|| unreachable!("only a stopped fuzz run skips its corpus scan"));
        let summary =
            format!("{reason} Fuzz target `{target}` found {count} crash(es) in {elapsed}.");
        (None, summary)
    };
    assert!(count > 0);
    let crashed = crate::proto::JobCrashedInput { exit_code, summary_markdown: Some(summary) };
    (Ending::Complete(crate::proto::complete_job_request::Outcome::Crashed(crashed)), stats)
}

async fn finish_mutation(
    context: &crate::agent::Context,
    job_id: i64,
    lease_id: i64,
    spec: &runner::RunSpec,
    batch: &crate::batch::StreamedBatchReport,
    elapsed: std::time::Duration,
    diff_policy: Option<crate::mutation_diff::MutationDiffPolicy>,
    checkout_duration: Option<std::time::Duration>,
) -> (Ending, ExecutionStats) {
    let released = match batch.stopped_by {
        Some(crate::process::StopCause::LeaseLost) => {
            return (
                Ending::Abandon(crate::process::StopCause::LeaseLost),
                ExecutionStats::default(),
            );
        },
        Some(
            cause @ (crate::process::StopCause::Shutdown | crate::process::StopCause::GateVetoed),
        ) => {
            if diff_policy.is_some() {
                return (Ending::Abandon(cause), ExecutionStats::default());
            }
            Some(cause)
        },
        Some(crate::process::StopCause::TimedOut | crate::process::StopCause::Cancelled) | None => {
            None
        },
    };
    let interrupted = batch.stopped_by.is_some()
        || matches!(
            batch.state,
            runner::JobState::TimedOut
                | runner::JobState::Cancelled
                | runner::JobState::Failed { exit_code: Some(130 | 143), .. }
        );
    let mutation_tool = match crate::batch::mutation_tool_for_spec(spec) {
        Ok(tool) => tool,
        Err(error) => {
            return (failed(None, format!("Mutation spec: {error}")), ExecutionStats::default());
        },
    };
    let is_partial = interrupted || crate::batch::died_early_for_tool(mutation_tool, &batch.state);
    let allow_missing_outcomes =
        diff_policy.is_some() && !interrupted && matches!(batch.state, runner::JobState::Succeeded);
    let raw_report_file = match mutation_tool {
        project_config::MutationTool::CargoMutants => "outcomes.json",
        project_config::MutationTool::Stryker => "mutation-report.json",
    };
    let runtime = context.batch.as_ref().unwrap_or_else(|| unreachable!("batch runtime started"));
    let root = runtime.data_dir.clone();
    let owned = spec.clone();
    if interrupted && matches!(runtime.runner, crate::batch::BatchRunner::Kubernetes(_)) {
        let path = root.join(format!(
            "projects/{}/reports/{}/{raw_report_file}",
            spec.project_slug, spec.run_id
        ));
        let grace_seconds = runner::k8s_manifest::DEFAULT_TERMINATION_GRACE_PERIOD_SECONDS;
        for _ in 0..grace_seconds * 10 {
            match tokio::fs::try_exists(&path).await {
                Ok(true) => break,
                Ok(false) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
                Err(error) => return (infra_failed(error.to_string()), ExecutionStats::default()),
            }
        }
    }
    let artifacts = match tokio::task::spawn_blocking(move || {
        crate::batch::collect_mutation(&root, &owned, is_partial, allow_missing_outcomes)
    })
    .await
    {
        Ok(Ok(artifacts)) => artifacts,
        Ok(Err(error)) => {
            if let Some(cause) = released {
                tracing::warn!(%error, "a stopped mutation run left no readable report");
                return (Ending::Abandon(cause), ExecutionStats::default());
            }
            if crate::batch::ran_out_of_memory(&batch.state) {
                let detail =
                    sanitize_single_line(&error.to_string(), BATCH_REFUSAL_SUMMARY_BYTES_MAX);
                let summary = if detail.is_empty() {
                    "Mutation report unavailable.".to_owned()
                } else {
                    format!("Mutation report unavailable: {detail}.")
                };
                return (out_of_memory_ending(spec, &summary), ExecutionStats::default());
            }
            return (failed(None, format!("Mutation report: {error}")), ExecutionStats::default());
        },
        Err(error) => return (infra_failed(error.to_string()), ExecutionStats::default()),
    };
    let report = &artifacts.report;
    let tested = report.total();
    if let Some(cause) = released
        && tested == 0
    {
        return (Ending::Abandon(cause), ExecutionStats::default());
    }
    let mut summary = crate::mutation_diff::format_mutation_summary(
        &spec.target_name,
        report,
        artifacts.total,
        diff_policy,
        None,
    );
    if let Some(reason) = released.and_then(|cause| batch_stop_reason(context, job_id, cause)) {
        summary = format!("{reason} {summary}");
    }
    let mut meta = serde_json::Map::new();
    meta.insert("target".to_owned(), serde_json::json!(spec.target_name));
    meta.insert("tool".to_owned(), serde_json::json!(mutation_tool.as_str()));
    meta.insert("tested".to_owned(), serde_json::json!(tested));
    meta.insert("total".to_owned(), serde_json::json!(artifacts.total));
    meta.insert(
        "report_path".to_owned(),
        serde_json::json!(format!("{}/report.json", artifacts.directory)),
    );
    meta.insert("caught".to_owned(), serde_json::json!(report.caught));
    meta.insert("missed".to_owned(), serde_json::json!(report.missed()));
    meta.insert("timeout".to_owned(), serde_json::json!(report.timeout));
    meta.insert("unviable".to_owned(), serde_json::json!(report.unviable));
    if let Some(policy) = diff_policy {
        meta.insert("mode".to_owned(), serde_json::json!("diff"));
        meta.insert("fail_on_survivor".to_owned(), serde_json::json!(policy.fail_on_survivor));
    }
    let metadata = serde_json::Value::Object(meta).to_string();
    let serialized = match serde_json::to_vec(report) {
        Ok(bytes) => bytes,
        Err(error) => return (failed(None, error.to_string()), ExecutionStats::default()),
    };
    for (name, payload) in [
        (raw_report_file, artifacts.outcomes.as_deref()),
        ("inventory.json", artifacts.inventory.as_deref()),
        ("report.json", Some(serialized.as_slice())),
    ] {
        let Some(payload) = payload else {
            continue;
        };
        let upload = crate::proto::UploadJobArtifactMetadata {
            job_id,
            lease_id,
            kind: Some(crate::proto::ArtifactKindInput {
                kind: Some(crate::proto::artifact_kind_input::Kind::MutationReport(())),
            }),
            relative_path: format!("{}/{name}", artifacts.directory),
            size_bytes: u64::try_from(payload.len()).unwrap_or(u64::MAX),
            sha256: sha2::Sha256::digest(payload).to_vec(),
            metadata_json: metadata.clone(),
            has_payload: true,
        };
        if let Err(error) =
            upload_job_artifact(&context.client, upload, Some(payload), ARTIFACT_UPLOAD_TIMEOUT)
                .await
        {
            return (
                infra_failed(format!("Mutation artifact {name}: {error}")),
                ExecutionStats::default(),
            );
        }
    }
    let ending = if crate::batch::ran_out_of_memory(&batch.state) {
        out_of_memory_ending(spec, &summary)
    } else {
        crate::mutation_diff::classify_mutation_outcome_for_tool(
            mutation_tool,
            report,
            artifacts.total,
            &batch.state,
            interrupted,
            diff_policy,
            summary,
        )
    };
    (
        ending,
        ExecutionStats {
            checkout_duration,
            build_duration: Some(elapsed),
            summary_json: Some(metadata),
            ..ExecutionStats::default()
        },
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "mirrors execute_nix_eval/execute_step with checkout and batch context"
)]
async fn execute_batch(
    context: &crate::agent::Context,
    lease_id: i64,
    clone_token: Option<crate::secrets::SecretValue>,
    job: &crate::proto::Job,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    scratch: &std::path::Path,
    turn: &mut crate::local_work::Turn,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Ending, ExecutionStats) {
    let Some(batch) = context.batch.as_ref() else {
        return (
            infra_failed(
                "garimpo-worker has no batch backend configured for batch jobs.".to_owned(),
            ),
            ExecutionStats::default(),
        );
    };
    let ParsedBatchSpec {
        mut spec,
        fuzz_binary,
        diff_request,
        allows_overrun,
        window_deadline_seconds,
    } = match parse_batch_job_spec(job, run, project, lease_id) {
        Ok(parsed) => parsed,
        Err(reason) => return (failed(None, reason), ExecutionStats::default()),
    };

    let mut checkout_duration = None;
    let mut staged_src_to_clean: Option<std::path::PathBuf> = None;
    let diff_policy = diff_request.as_ref().map(|request| request.policy);

    if let Some(diff_req) = diff_request {
        if let Err(ending) = prepare_scratch(scratch) {
            return (ending, ExecutionStats::default());
        }
        let env = job_env(&context.runtime_env, &context.options.state_dir, scratch);
        let source = scratch.join("src");
        let (fetched, elapsed_checkout) = checkout_repo(
            context,
            clone_token,
            run,
            project,
            Some(&diff_req.base_sha),
            &source,
            &env,
            logs,
            stopper,
        )
        .await;
        checkout_duration = Some(elapsed_checkout);
        let stats_with_checkout = ExecutionStats {
            checkout_duration: Some(elapsed_checkout),
            ..ExecutionStats::default()
        };
        if let Some(ending) = fetched {
            return (ending, stats_with_checkout);
        }
        let diff_started = tokio::time::Instant::now();
        let changed_files = match crate::mutation_diff::list_changed_files(
            &source,
            &diff_req.base_sha,
            &run.head_sha,
            &env,
            stopper,
        )
        .await
        {
            Ok(files) => files,
            Err(crate::mutation_diff::DiffCommandError::Stopped(cause)) => {
                return (stopped(cause, stopper.limit()), stats_with_checkout);
            },
            Err(crate::mutation_diff::DiffCommandError::Failed(reason)) => {
                return (failed(None, reason), stats_with_checkout);
            },
        };
        let rust_diff = crate::mutation_diff::diff_touches_target_rust_sources(
            &source,
            &changed_files,
            &diff_req.target_packages,
        );
        if let Some(reason) = rust_diff.skip_reason() {
            logs.system(&format!(
                "mutation-diff target `{}` skipped cleanly (0 mutants): {reason}",
                spec.target_name
            ))
            .await;
            return finish_skipped_mutation_diff(
                context,
                job.id,
                lease_id,
                &spec,
                diff_req.policy,
                reason,
                elapsed_checkout,
                diff_started.elapsed(),
            )
            .await;
        }
        let diff_bytes = match crate::mutation_diff::generate_unified_diff(
            &source,
            &diff_req.base_sha,
            &run.head_sha,
            &env,
            stopper,
        )
        .await
        {
            Ok(bytes) => bytes,
            Err(crate::mutation_diff::DiffCommandError::Stopped(cause)) => {
                return (stopped(cause, stopper.limit()), stats_with_checkout);
            },
            Err(crate::mutation_diff::DiffCommandError::Failed(reason)) => {
                return (failed(None, reason), stats_with_checkout);
            },
        };
        if diff_bytes.is_empty() {
            let reason = "unified diff is empty";
            logs.system(&format!(
                "mutation-diff target `{}` skipped cleanly (0 mutants): {reason}",
                spec.target_name
            ))
            .await;
            return finish_skipped_mutation_diff(
                context,
                job.id,
                lease_id,
                &spec,
                diff_req.policy,
                reason,
                elapsed_checkout,
                diff_started.elapsed(),
            )
            .await;
        }
        let layout = match artifacts::layout::Layout::for_project(&spec.project_slug) {
            Ok(layout) => layout,
            Err(error) => {
                return (
                    failed(None, format!("invalid mutation layout: {error}")),
                    stats_with_checkout,
                );
            },
        };
        let reports_rel = match layout.report_dir(&spec.run_id.to_string()) {
            Ok(rel) => rel,
            Err(error) => {
                return (
                    failed(None, format!("invalid mutation layout: {error}")),
                    stats_with_checkout,
                );
            },
        };
        let host_report_dir = batch.data_dir.join(reports_rel.as_str());
        let stage_source = source.clone();
        let stage_dir = host_report_dir.clone();
        let staged = match tokio::task::spawn_blocking(move || {
            crate::mutation_diff::stage_diff_inputs(&stage_source, &stage_dir, &diff_bytes)
        })
        .await
        {
            Ok(Ok(path)) => path,
            Ok(Err(crate::mutation_diff::StageError::LimitExceeded(reason))) => {
                return (failed(None, reason), stats_with_checkout);
            },
            Ok(Err(crate::mutation_diff::StageError::Io(reason))) => {
                return (infra_failed(reason), stats_with_checkout);
            },
            Err(error) => return (infra_failed(error.to_string()), stats_with_checkout),
        };
        staged_src_to_clean = Some(staged);
        let in_diff_path = match batch.runner {
            crate::batch::BatchRunner::Local(_) => host_report_dir
                .join(crate::mutation_diff::DIFF_FILE_NAME)
                .to_string_lossy()
                .into_owned(),
            crate::batch::BatchRunner::Podman(_) | crate::batch::BatchRunner::Kubernetes(_) => {
                format!(
                    "{}/{}/{}",
                    spec.data_mount_path,
                    reports_rel.as_str(),
                    crate::mutation_diff::DIFF_FILE_NAME,
                )
            },
        };
        crate::mutation_diff::insert_in_diff_arg(&mut spec.args, in_diff_path);
    }

    let held = context.slots.blocked_snapshot().blocked_ci_slots;
    let holding = if held > 0 {
        format!(", holding {held} of {} CI slots", context.options.max_concurrency)
    } else {
        String::new()
    };
    if allows_overrun {
        logs.system(&format!(
            "running {} target `{}` (cpu={}m, memory={}Mi, window={}s, policy=allow_overrun, \
             cap={}s{holding})",
            spec.kind,
            spec.target_name,
            spec.cpu_millicores,
            spec.memory_mib,
            window_deadline_seconds,
            spec.deadline_seconds,
        ))
        .await;
    } else {
        logs.system(&format!(
            "running {} target `{}` (cpu={}m, memory={}Mi, budget={}s{holding})",
            spec.kind,
            spec.target_name,
            spec.cpu_millicores,
            spec.memory_mib,
            spec.deadline_seconds
        ))
        .await;
    }
    let started = tokio::time::Instant::now();
    if spec.kind == runner::RunKind::Mutation {
        let budget = std::time::Duration::from_secs(u64::from(spec.deadline_seconds.get()));
        if allows_overrun {
            stopper.restart_limit(budget);
        } else {
            stopper.tighten_limit(budget);
        }
    }
    if matches!(batch.runner, crate::batch::BatchRunner::Kubernetes(_)) {
        turn.leave();
    }
    let corpus_lock = (spec.kind == runner::RunKind::Fuzz)
        .then(|| batch.corpus_locks.for_target(&spec.project_slug, &spec.target_name));
    let corpus_guard = match &corpus_lock {
        Some(lock) => {
            tokio::select! {
                biased;
                cause = stopper.wait() => {
                    return (stopped(cause, stopper.limit()), ExecutionStats::default());
                },
                guard = lock.lock() => Some(guard),
            }
        },
        None => None,
    };
    if spec.kind == runner::RunKind::Fuzz {
        if let Some(binary_path) = fuzz_binary.as_deref() {
            let params = crate::corpus_merge::MinimizationParams {
                spec: &spec,
                binary_path,
                data_root: &batch.data_dir,
                schedule: batch.schedule,
                budget: batch.budget,
                policy: batch.minimization_policy,
                now: crate::corpus_merge::current_utc_time(),
            };
            match crate::corpus_merge::maybe_minimize_corpus_on_runner(
                &batch.runner,
                &params,
                logs,
                stopper,
            )
            .await
            {
                Ok(crate::corpus_merge::MinimizationOutcome::Stopped(cause)) => {
                    drop(corpus_guard);
                    return (stopped(cause, stopper.limit()), ExecutionStats::default());
                },
                Ok(
                    crate::corpus_merge::MinimizationOutcome::Minimized { elapsed, .. }
                    | crate::corpus_merge::MinimizationOutcome::Failed { elapsed, .. },
                ) => {
                    spec.deadline_seconds = crate::corpus_merge::remaining_fuzz_deadline(
                        spec.deadline_seconds,
                        elapsed,
                    );
                },
                Ok(
                    crate::corpus_merge::MinimizationOutcome::Skipped(_)
                    | crate::corpus_merge::MinimizationOutcome::SkippedSlotTooShort,
                ) => {},
                Err(error) => {
                    if stopper.is_shutdown() {
                        drop(corpus_guard);
                        return (
                            Ending::Abandon(crate::process::StopCause::Shutdown),
                            ExecutionStats::default(),
                        );
                    }
                    if stopper.is_gate_vetoed() {
                        drop(corpus_guard);
                        return (
                            Ending::Abandon(crate::process::StopCause::GateVetoed),
                            ExecutionStats::default(),
                        );
                    }
                    logs.system(&format!(
                        "corpus minimization check for `{}` failed ({error}); continuing with \
                         existing corpus",
                        spec.target_name,
                    ))
                    .await;
                },
            }
        } else {
            let recover_root = batch.data_dir.clone();
            let recover_project = spec.project_slug.clone();
            let recover_target = spec.target_name.clone();
            match tokio::task::spawn_blocking(move || {
                crate::corpus_merge::recover_target_corpus(
                    &recover_root,
                    &recover_project,
                    &recover_target,
                )
            })
            .await
            {
                Ok(Ok(recovered)) if recovered.any_action() => {
                    logs.system(&format!(
                        "recovered corpus state for `{}` (restored_backup={}, \
                         removed_staging={}, removed_control={}, removed_backup={}, \
                         removed_temp={})",
                        spec.target_name,
                        recovered.restored_from_backup,
                        recovered.removed_staging_dirs,
                        recovered.removed_control_files,
                        recovered.removed_backup_dirs,
                        recovered.removed_temp_files,
                    ))
                    .await;
                },
                Ok(Ok(_)) => {},
                Ok(Err(error)) => {
                    tracing::warn!(%error, target = %spec.target_name, "corpus recovery failed");
                },
                Err(error) => {
                    tracing::warn!(
                        %error,
                        target = %spec.target_name,
                        "corpus recovery task failed",
                    );
                },
            }
        }
    }
    let report =
        batch.runner.execute_leased(&spec, &batch.data_dir, batch.schedule, logs, stopper).await;
    if let Some(staged_src) = staged_src_to_clean
        && let Err(error) = tokio::fs::remove_dir_all(&staged_src).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, path = %staged_src.display(), "failed to clean staged mutation src");
    }
    let report = match report {
        Ok(report) => report,
        Err(error) => {
            drop(corpus_guard);
            let stats = ExecutionStats { checkout_duration, ..ExecutionStats::default() };
            if stopper.is_shutdown() {
                return (Ending::Abandon(crate::process::StopCause::Shutdown), stats);
            }
            if stopper.is_gate_vetoed() {
                return (Ending::Abandon(crate::process::StopCause::GateVetoed), stats);
            }
            return (classify_batch_error(&spec, started.elapsed(), &error), stats);
        },
    };
    if spec.kind == runner::RunKind::Mutation {
        drop(corpus_guard);
        return finish_mutation(
            context,
            job.id,
            lease_id,
            &spec,
            &report,
            started.elapsed(),
            diff_policy,
            checkout_duration,
        )
        .await;
    }
    if report.corpus_scan.is_some() {
        let record_root = batch.data_dir.clone();
        let record_project = spec.project_slug.clone();
        let record_target = spec.target_name.clone();
        match tokio::task::spawn_blocking(move || {
            crate::corpus_merge::record_completed_fuzz_run(
                &record_root,
                &record_project,
                &record_target,
            )
        })
        .await
        {
            Ok(Ok(_)) => {},
            Ok(Err(error)) => {
                tracing::warn!(
                    %error,
                    target = %spec.target_name,
                    "failed to record completed fuzz run for corpus minimization",
                );
            },
            Err(error) => {
                tracing::warn!(
                    %error,
                    target = %spec.target_name,
                    "record completed fuzz run task failed",
                );
            },
        }
    }
    drop(corpus_guard);
    if let Some(corpus) = report.corpus_scan.filter(|scan| scan.truncated) {
        tracing::warn!(
            project = %spec.project_slug,
            target = %spec.target_name,
            limit = crate::batch::DIR_ENTRIES_MAX,
            counted_files = corpus.files,
            counted_bytes = corpus.total_bytes,
            "fuzz corpus directory exceeded scan limit; reporting bounded counts",
        );
        logs.system(&format!(
            "warning: corpus for `{}` exceeded the {} entry scan limit (counted >= {} files, >= \
             {} bytes); run results preserved and minimization will shrink it",
            spec.target_name,
            crate::batch::DIR_ENTRIES_MAX,
            corpus.files,
            corpus.total_bytes,
        ))
        .await;
    }
    finish_fuzz(context, job.id, lease_id, &spec, &report, started.elapsed(), stopper.limit()).await
}

#[derive(Debug, Default, serde::Deserialize)]
struct RawStepJobSpec {
    #[serde(default)]
    ci_toml_step: Option<String>,
    #[serde(default)]
    command: Option<Vec<String>>,
    #[serde(default)]
    secrets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum StepJobTarget {
    CiTomlStep { name: crate::config::StepName, secrets: Vec<crate::config::SecretName> },
    Command(Vec<String>),
    DefaultCommand,
}

impl StepJobTarget {
    fn parse(spec_json: &str) -> Result<Self, String> {
        let raw: RawStepJobSpec = if spec_json.trim().is_empty() {
            RawStepJobSpec::default()
        } else {
            serde_json::from_str(spec_json)
                .map_err(|error| format!("Invalid step spec_json: {error}."))?
        };
        if raw.ci_toml_step.is_none() && !raw.secrets.is_empty() {
            return Err("Step spec_json `secrets` needs `ci_toml_step`.".to_owned());
        }
        match (raw.ci_toml_step, raw.command) {
            (Some(_), Some(_)) => {
                Err("Step spec_json cannot specify both `ci_toml_step` and `command`.".to_owned())
            },
            (Some(step_name), None) => {
                let parsed = crate::config::StepName::parse(&step_name)
                    .map_err(|error| format!("Invalid ci_toml_step in spec_json: {error}."))?;
                let secrets = raw
                    .secrets
                    .iter()
                    .map(|name| crate::config::SecretName::parse(name))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| format!("Invalid secrets in spec_json: {error}."))?;
                Ok(Self::CiTomlStep { name: parsed, secrets })
            },
            (None, Some(argv)) => {
                if argv.is_empty() || argv.len() > crate::options::COMMAND_ARGS_MAX {
                    return Err("Step command must hold 1..=64 arguments.".to_owned());
                }
                if argv[0].trim().is_empty() || argv.iter().any(|arg| arg.contains('\0')) {
                    return Err(
                        "Step command must have a non-empty program and no NUL bytes.".to_owned()
                    );
                }
                Ok(Self::Command(argv))
            },
            (None, None) => Ok(Self::DefaultCommand),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum NixBuildPlan {
    FromDrv { drv_path: String, args: Vec<String> },
    FromFlake { flake_attr: String, args: Vec<String> },
}

fn select_nix_build_plan(
    spec: &crate::nix::NixBuildJobSpec,
    drv_exists: bool,
    assigned_cores: Option<std::num::NonZeroU32>,
) -> NixBuildPlan {
    assert_ne!(spec.drv_path, "");
    assert_ne!(spec.flake_attr, "");
    if drv_exists {
        NixBuildPlan::FromDrv {
            drv_path: spec.drv_path.clone(),
            args: crate::nix::build_nix_build_args(&spec.drv_path, spec.rebuild, assigned_cores),
        }
    } else {
        let mut args =
            vec!["build".to_owned(), "--no-link".to_owned(), "--print-build-logs".to_owned()];
        if let Some(cores) = assigned_cores {
            args.push("--cores".to_owned());
            args.push(cores.get().to_string());
        }
        if spec.rebuild {
            args.push("--rebuild".to_owned());
        }
        args.push(format!(".#{}", spec.flake_attr));
        NixBuildPlan::FromFlake { flake_attr: spec.flake_attr.clone(), args }
    }
}

fn append_nix_config_limits(
    existing: Option<String>,
    cores: Option<std::num::NonZeroU32>,
    max_jobs: Option<std::num::NonZeroU32>,
) -> Option<String> {
    let mut lines = Vec::new();
    if let Some(cores) = cores {
        lines.push(format!("cores = {}", cores.get()));
    }
    if let Some(max_jobs) = max_jobs {
        lines.push(format!("max-jobs = {}", max_jobs.get()));
    }
    if lines.is_empty() {
        return existing;
    }
    let appended = lines.join("\n");
    Some(match existing {
        Some(mut current) if !current.is_empty() => {
            if !current.ends_with('\n') {
                current.push('\n');
            }
            current.push_str(&appended);
            current
        },
        _ => appended,
    })
}

fn effective_nix_cores(
    local_nix_cores: Option<std::num::NonZeroU32>,
    server_assigned_cores: Option<std::num::NonZeroU32>,
) -> Option<std::num::NonZeroU32> {
    match (local_nix_cores, server_assigned_cores) {
        (Some(local), Some(assigned)) => Some(local.min(assigned)),
        (Some(local), None) => Some(local),
        (None, Some(assigned)) => Some(assigned),
        (None, None) => None,
    }
}

struct SleepInhibitGuard {
    child: Option<tokio::process::Child>,
}

impl SleepInhibitGuard {
    async fn start(caffeinate_path: Option<&std::path::Path>) -> Self {
        let Some(path) = caffeinate_path else {
            return Self { child: None };
        };
        let on_ac_power =
            cfg!(target_os = "macos") && crate::macos_power::check_ac_power().await == Some(true);
        Self::start_with_ac_power(path, on_ac_power)
    }

    fn start_with_ac_power(path: &std::path::Path, on_ac_power: bool) -> Self {
        assert!(path.is_absolute());
        let mut cmd = tokio::process::Command::new(path);
        cmd.arg("-i");
        if on_ac_power {
            cmd.arg("-s");
        }
        cmd.args(["-w", &std::process::id().to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        match cmd.spawn() {
            Ok(child) => Self { child: Some(child) },
            Err(error) => {
                tracing::warn!(
                    path = %path.display(),
                    %error,
                    "could not start per-job caffeinate"
                );
                Self { child: None }
            },
        }
    }

    async fn stop(self) {
        if let Some(mut child) = self.child
            && let Err(error) = child.kill().await
        {
            tracing::warn!(%error, "could not stop per-job caffeinate");
        }
    }
}

fn proto_worker_arch_from_nix_system(system: crate::NixSystem) -> crate::proto::WorkerArchInput {
    let arch = match system.rust_arch() {
        "x86_64" => crate::proto::worker_arch_input::Arch::X8664(()),
        "aarch64" => crate::proto::worker_arch_input::Arch::Aarch64(()),
        "i686" => crate::proto::worker_arch_input::Arch::I686(()),
        other => unreachable!("unsupported NixSystem rust_arch {other}"),
    };
    crate::proto::WorkerArchInput { arch: Some(arch) }
}

fn proto_worker_arch_from_step_arch(
    step_arch: Option<crate::config::StepArch>,
    fallback_proto_arch: i32,
) -> Result<crate::proto::WorkerArchInput, String> {
    let arch = match step_arch {
        Some(crate::config::StepArch::X86_64) => crate::proto::worker_arch_input::Arch::X8664(()),
        Some(crate::config::StepArch::Aarch64) => {
            crate::proto::worker_arch_input::Arch::Aarch64(())
        },
        Some(crate::config::StepArch::I686) => crate::proto::worker_arch_input::Arch::I686(()),
        Some(crate::config::StepArch::System(system)) => {
            return Ok(proto_worker_arch_from_nix_system(system));
        },
        None => match crate::proto::WorkerArch::try_from(fallback_proto_arch) {
            Ok(crate::proto::WorkerArch::X8664) => crate::proto::worker_arch_input::Arch::X8664(()),
            Ok(crate::proto::WorkerArch::Aarch64) => {
                crate::proto::worker_arch_input::Arch::Aarch64(())
            },
            Ok(crate::proto::WorkerArch::I686) => crate::proto::worker_arch_input::Arch::I686(()),
            Ok(crate::proto::WorkerArch::Unspecified) | Err(_) => {
                return Err(format!(
                    "eval job carries unspecified or unknown required_arch {fallback_proto_arch}"
                ));
            },
        },
    };
    Ok(crate::proto::WorkerArchInput { arch: Some(arch) })
}

fn run_context_from_proto(run: &crate::proto::Run) -> Result<crate::config::RunContext, String> {
    let event = match crate::proto::RunTriggerEvent::try_from(run.trigger_event) {
        Ok(crate::proto::RunTriggerEvent::Push) => {
            if matches!(run.ref_name.as_str(), "refs/tags/" | "refs/heads/") {
                return Err("push ref is missing its name".to_owned());
            }
            if run.ref_name.starts_with("refs/tags/") {
                crate::config::TriggerEvent::Tag
            } else {
                crate::config::TriggerEvent::Push
            }
        },
        Ok(crate::proto::RunTriggerEvent::PullRequest) => crate::config::TriggerEvent::PullRequest,
        Ok(crate::proto::RunTriggerEvent::Manual) => crate::config::TriggerEvent::WorkflowDispatch,
        Ok(crate::proto::RunTriggerEvent::Schedule | crate::proto::RunTriggerEvent::Idle) => {
            crate::config::TriggerEvent::Schedule
        },
        Ok(crate::proto::RunTriggerEvent::Unspecified) | Err(_) => {
            return Err(format!(
                "run carries unspecified or unknown trigger_event {}",
                run.trigger_event
            ));
        },
    };
    let inputs: std::collections::BTreeMap<String, String> =
        if event == crate::config::TriggerEvent::WorkflowDispatch {
            if run.inputs.len() > project_config::DISPATCH_INPUTS_MAX {
                return Err(format!(
                    "run carries {} dispatch inputs, exceeding maximum {}",
                    run.inputs.len(),
                    project_config::DISPATCH_INPUTS_MAX
                ));
            }
            run.inputs.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        } else {
            if !run.inputs.is_empty() {
                return Err(format!("non-manual run ({event}) must not carry dispatch inputs"));
            }
            std::collections::BTreeMap::new()
        };
    let schedule = run.ci_schedule.as_ref().and_then(|schedule| schedule.name.clone());
    if schedule.is_some() && event != crate::config::TriggerEvent::Schedule {
        return Err(format!("run with event {event} must not carry a schedule name"));
    }
    Ok(crate::config::RunContext { ref_name: run.ref_name.clone(), event, inputs, schedule })
}

fn build_step_context_env(
    run_context: &crate::config::RunContext,
    run: &crate::proto::Run,
    job: &crate::proto::Job,
    project: &crate::proto::Project,
) -> Vec<(&'static str, String)> {
    let mut vars = crate::step::run_context_env(run_context);
    vars.push(("GARIMPO_SHA", run.head_sha.clone()));
    if let Some(pr_number) = run.pr_number {
        vars.push(("GARIMPO_PR_NUMBER", pr_number.to_string()));
    }
    vars.push(("GARIMPO_RUN_ID", public_or_numeric_id(run.public_id.as_deref(), run.id)));
    vars.push(("GARIMPO_JOB_ID", public_or_numeric_id(job.public_id.as_deref(), job.id)));
    vars.push(("GARIMPO_JOB_NAME", job.name.clone()));
    vars.push(("GARIMPO_JOB_ATTEMPT", job.attempt.to_string()));
    vars.push(("GARIMPO_ACTOR", run.actor.clone()));
    if !project.github_owner.is_empty() && !project.github_repo.is_empty() {
        vars.push((
            "GARIMPO_REPOSITORY",
            format!("{}/{}", project.github_owner, project.github_repo),
        ));
    }
    vars.push(("GARIMPO_PROJECT_SLUG", project.slug.clone()));
    vars.push(("GARIMPO_DEFAULT_BRANCH", project.default_branch.clone()));
    vars.retain(|(_, value)| !value.is_empty());
    for (key, _) in &vars {
        assert!(crate::config::is_reserved_env_key(key), "{key} must be reserved");
    }
    vars
}

fn public_or_numeric_id(public_id: Option<&str>, numeric_id: i64) -> String {
    public_id.filter(|id| !id.is_empty()).map_or_else(|| numeric_id.to_string(), str::to_owned)
}

fn step_forwarded_env_keys(
    step_cfg: &crate::config::StepConfig,
    resolved_inputs: &std::collections::BTreeMap<String, String>,
    secret_keys: &std::collections::BTreeSet<String>,
    secrets: &[(crate::config::SecretName, crate::secrets::SecretValue)],
    base_sha: Option<&str>,
    builtin_context_env: &[(&'static str, String)],
) -> Vec<String> {
    let mut forwarded_env_keys: Vec<String> =
        step_cfg.env.keys().map(|key| key.as_str().to_owned()).collect();
    for name in resolved_inputs.keys() {
        if !project_config::is_valid_dispatch_input_name(name) {
            continue;
        }
        let env_key = project_config::dispatch_input_env_key(name);
        if crate::config::is_reserved_env_key(&env_key)
            || secret_keys.contains(&env_key)
            || step_cfg.env.keys().any(|key| key.as_str() == env_key)
        {
            continue;
        }
        forwarded_env_keys.push(env_key);
    }
    forwarded_env_keys.extend(secrets.iter().map(|(name, _)| name.as_str().to_owned()));
    crate::step::extend_forwarded_env_keys(&mut forwarded_env_keys, ["CI", "GARIMPO"]);
    if base_sha.is_some() {
        crate::step::extend_forwarded_env_keys(&mut forwarded_env_keys, [BASE_SHA_ENV_KEY]);
    }
    crate::step::extend_forwarded_env_keys(
        &mut forwarded_env_keys,
        builtin_context_env.iter().map(|(key, _)| *key),
    );
    crate::step::extend_forwarded_env_keys(
        &mut forwarded_env_keys,
        crate::step_summary::StepSummaryWorkspace::forwarded_env_keys(),
    );
    forwarded_env_keys
}

fn is_valid_server_job_name(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > crate::config::MAX_IDENTIFIER_LEN {
        return false;
    }
    if !bytes[0].is_ascii_alphanumeric() {
        return false;
    }
    bytes[1..].iter().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'/' | b'-')
    })
}

fn validate_planned_job_name(name: &str, kind: &str) -> Result<(), String> {
    if name == RESERVED_AGGREGATE_JOB_NAME {
        return Err(format!(
            "{kind} `{name}` is reserved for the aggregate check run `garimpo / all`"
        ));
    }
    if !is_valid_server_job_name(name) {
        return Err(format!(
            "{kind} `{name}` is not a valid job name (must be 1..=128 ASCII chars starting with \
             an alphanumeric and containing only [A-Za-z0-9._:/-])"
        ));
    }
    Ok(())
}

pub(crate) fn is_valid_server_name(text: &str, bytes_max: usize) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > bytes_max {
        return false;
    }
    let mut word_starts = true;
    for &byte in bytes {
        match byte {
            b'a'..=b'z' | b'0'..=b'9' => word_starts = false,
            b'.' | b'_' | b'-' if !word_starts => word_starts = true,
            _ => return false,
        }
    }
    !word_starts
}

fn load_ci_config(
    source: &std::path::Path,
    project: &crate::proto::Project,
    host_system: crate::NixSystem,
) -> Result<crate::config::ConfigLoadOutcome, crate::config::ConfigError> {
    if let Some(override_toml) = project.config_override_toml.as_deref() {
        let manifest = project_config::parse_project_override(override_toml)
            .map_err(|error| crate::config::ConfigError::InvalidToml(error.to_string()))?;
        let Some(manifest) = manifest else {
            let config = crate::config::CiConfig::parse_toml(override_toml)?;
            config.check_schedules(source)?;
            return Ok(crate::config::ConfigLoadOutcome::FromFile(config));
        };
        let repo = format!("https://github.com/{}/{}", project.github_owner, project.github_repo);
        if !manifest.project().matches_github_project(&project.slug, &repo) {
            return Err(crate::config::ConfigError::InvalidToml(
                "override belongs to a different project".to_owned(),
            ));
        }
    }
    let loaded = crate::config::CiConfig::load_from_repo(source, host_system)?;
    if let crate::config::ConfigLoadOutcome::FromFile(config) = &loaded {
        config.check_schedules(source)?;
    }
    Ok(loaded)
}

fn merge_labels(base: &[String], extra: &[crate::config::Label]) -> Result<Vec<String>, String> {
    let mut merged = Vec::with_capacity(base.len() + extra.len());
    for label in base {
        if !is_valid_server_name(label, crate::config::MAX_LABEL_LEN) {
            return Err(format!("invalid inherited worker label `{label}`"));
        }
        if !merged.contains(label) {
            merged.push(label.clone());
        }
    }
    for label in extra {
        let value = label.as_str();
        if !is_valid_server_name(value, crate::config::MAX_LABEL_LEN) {
            return Err(format!("invalid step label `{value}`"));
        }
        if !merged.iter().any(|existing| existing == value) {
            merged.push(value.to_owned());
        }
    }
    if merged.len() > crate::options::LABELS_MAX {
        return Err(format!(
            "merged labels count {} exceeds maximum of {}",
            merged.len(),
            crate::options::LABELS_MAX
        ));
    }
    assert!(merged.len() <= crate::options::LABELS_MAX);
    Ok(merged)
}

struct PlannedEvalJobs {
    jobs: Vec<crate::proto::NewJobInput>,
    nix_count: usize,
    step_count: usize,
    skipped_steps: Vec<String>,
    path_skipped_steps: Vec<String>,
}

fn plan_eval_jobs(
    eval_job: &crate::proto::Job,
    discovered: &[crate::nix::DiscoveredNixJob],
    config: &crate::config::CiConfig,
    run_context: &crate::config::RunContext,
    changed_files: &crate::changed_files::ChangedFiles,
    check_skips: &crate::check_conditions::Skips,
    reuse: crate::reuse_key::Context<'_>,
) -> Result<PlannedEvalJobs, String> {
    let mut external_names = std::collections::BTreeSet::new();
    let nix_aliases = crate::nix::job_aliases(discovered);
    let mut planned = Vec::with_capacity(discovered.len() + config.steps.len());
    let mut seen_names = std::collections::BTreeSet::new();
    seen_names.insert(eval_job.name.clone());

    let mut skipped_check_count = 0_usize;
    for nix_job in discovered {
        validate_planned_job_name(&nix_job.job_name, "flake check")?;
        if !seen_names.insert(nix_job.job_name.clone()) {
            return Err(format!(
                "flake check `{}` collides with an existing job name",
                nix_job.job_name
            ));
        }
        external_names.insert(nix_job.job_name.clone());
        external_names.insert(nix_job.short_name.clone());
        external_names.insert(nix_job.flake_attr.clone());

        let report = nix_job
            .to_eval_report(".", &eval_job.required_labels)
            .map_err(|error| format!("failed to build spec for `{}`: {error}", nix_job.job_name))?;
        let (spec_json, reuse_key) = if let Some(skip) = check_skips.get(&nix_job.job_name) {
            skipped_check_count += 1;
            let spec = serde_json::json!({
                "flake_attr": nix_job.flake_attr,
                "skip_reason": skip.as_str(),
            });
            (spec.to_string(), None)
        } else {
            let key = crate::reuse_key::of_build(&report.spec_json, &report.required_labels)?;
            (report.spec_json, Some(key))
        };
        planned.push(crate::proto::NewJobInput {
            name: report.name,
            kind: Some(crate::proto::JobKindInput {
                kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
            }),
            depends_on: Vec::new(),
            required_arch: Some(proto_worker_arch_from_nix_system(nix_job.system)),
            required_labels: report.required_labels,
            spec_json,
            max_attempts: Some(1),
            reuse_key,
        });
    }

    assert_eq!(skipped_check_count, check_skips.len(), "each skip names one discovered output");

    config
        .validate_dependencies_against(&external_names)
        .map_err(|error| format!("invalid ci.toml dependencies: {error}"))?;
    let order = config
        .topological_order()
        .map_err(|error| format!("invalid ci.toml step ordering: {error}"))?;

    let step_names: std::collections::BTreeSet<&str> =
        config.steps.iter().map(|step| step.name.as_str()).collect();
    let is_skipped_check = |dep: &str| {
        !step_names.contains(dep)
            && nix_aliases.get(dep).is_some_and(|&name| check_skips.contains_key(name))
    };
    let mut included_steps = std::collections::BTreeSet::new();
    let mut skipped_steps = std::collections::BTreeSet::new();
    let mut skipped_list = Vec::new();
    let mut path_skipped_steps = Vec::new();
    let mut step_count = 0_usize;

    for index in order {
        let step = &config.steps[index];
        let step_name = step.name.as_str();
        if !step.matches_context(run_context) {
            skipped_steps.insert(step_name.to_owned());
            skipped_list.push(step_name.to_owned());
            continue;
        }
        let path_skipped =
            step.when.paths.as_ref().is_some_and(|filter| !changed_files.select(filter));
        let needs_skipped = step
            .needs
            .iter()
            .any(|dep| skipped_steps.contains(dep.as_str()) || is_skipped_check(dep.as_str()));
        if !path_skipped && needs_skipped {
            skipped_steps.insert(step_name.to_owned());
            skipped_list.push(step_name.to_owned());
            continue;
        }
        validate_planned_job_name(step_name, "ci.toml step")?;
        if !seen_names.insert(step_name.to_owned()) {
            return Err(format!(
                "ci.toml step `{step_name}` collides with a flake check or eval job name"
            ));
        }
        if let Some(group) = &step.group
            && seen_names.contains(group.as_str())
        {
            return Err(format!(
                "ci.toml matrix step `{group}` collides with a flake check or eval job name"
            ));
        }

        let required_arch = proto_worker_arch_from_step_arch(step.arch, eval_job.required_arch)?;
        let required_labels = merge_labels(&eval_job.required_labels, &step.labels)?;
        let mut spec = serde_json::Map::new();
        spec.insert("ci_toml_step".to_owned(), serde_json::Value::String(step_name.to_owned()));
        if path_skipped {
            spec.insert("skip_reason".to_owned(), serde_json::Value::String("paths".to_owned()));
            planned.push(crate::proto::NewJobInput {
                name: step_name.to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                }),
                depends_on: Vec::new(),
                required_arch: Some(required_arch),
                required_labels,
                spec_json: serde_json::Value::Object(spec).to_string(),
                max_attempts: Some(step.max_attempts.get()),
                reuse_key: None,
            });
            skipped_steps.insert(step_name.to_owned());
            path_skipped_steps.push(step_name.to_owned());
            continue;
        }

        let mut depends_on = Vec::with_capacity(step.needs.len());
        for dep in &step.needs {
            let dep_str = dep.as_str();
            let resolved = if included_steps.contains(dep_str) {
                dep_str.to_owned()
            } else if let Some(canonical) = nix_aliases.get(dep_str) {
                (*canonical).to_owned()
            } else {
                return Err(format!(
                    "ci.toml step `{step_name}` depends on unknown job `{dep_str}`"
                ));
            };
            if !depends_on.contains(&resolved) {
                depends_on.push(resolved);
            }
        }
        if depends_on.len() > JOB_DEPENDENCIES_MAX {
            return Err(format!(
                "ci.toml step `{step_name}` has {} dependencies, exceeding maximum of \
                 {JOB_DEPENDENCIES_MAX}",
                depends_on.len()
            ));
        }

        if let Some(retries) = step.max_attempts.delayed_retries() {
            spec.insert("retries".to_owned(), serde_json::json!(retries));
        }
        if let Some(safe) = step.safe_to_retry {
            spec.insert("safe_to_retry".to_owned(), serde_json::Value::Bool(safe));
        }
        if step.allow_failure {
            spec.insert("allow_failure".to_owned(), serde_json::Value::Bool(true));
        }
        if !step.secrets.is_empty() {
            if step.env.iter().any(|(key, value)| {
                key.as_str() == "GARIMPO_SKIP_IF_NEWER_READY" && value == "true"
            }) {
                spec.insert("skip_if_newer_ready".to_owned(), serde_json::Value::Bool(true));
            }
            if step.prepare.is_some() {
                spec.insert(PREPARE_KEY.to_owned(), serde_json::Value::Bool(true));
            }
            let names = step.secrets.iter().map(|name| name.as_str().into()).collect();
            spec.insert("secrets".to_owned(), serde_json::Value::Array(names));
        }
        if step.when.status != crate::config::StepWhenStatus::OnSuccess {
            spec.insert(
                "when_status".to_owned(),
                serde_json::Value::String(step.when.status.as_str().to_owned()),
            );
        }
        let reuse_key = crate::reuse_key::of_step(step, &required_labels, reuse)?;
        let spec_json = serde_json::Value::Object(spec).to_string();
        planned.push(crate::proto::NewJobInput {
            name: step_name.to_owned(),
            kind: Some(crate::proto::JobKindInput {
                kind: Some(crate::proto::job_kind_input::Kind::Step(())),
            }),
            depends_on,
            required_arch: Some(required_arch),
            required_labels,
            spec_json,
            max_attempts: Some(step.max_attempts.get()),
            reuse_key,
        });
        included_steps.insert(step_name.to_owned());
        step_count += 1;
    }

    if planned.len() >= RUN_JOBS_MAX {
        return Err(format!(
            "evaluation produced {} jobs, exceeding the per-run limit of {RUN_JOBS_MAX}",
            planned.len() + 1,
        ));
    }
    assert_eq!(planned.len(), discovered.len() + step_count + path_skipped_steps.len());
    assert!(planned.len() < RUN_JOBS_MAX);

    Ok(PlannedEvalJobs {
        jobs: planned,
        nix_count: discovered.len() - skipped_check_count,
        step_count,
        skipped_steps: skipped_list,
        path_skipped_steps,
    })
}

async fn report_eval_jobs_with_retry(
    context: &crate::agent::Context,
    eval_job_id: i64,
    lease_id: i64,
    head_tree: Option<String>,
    jobs: Vec<crate::proto::NewJobInput>,
    stopper: &mut crate::process::Stopper,
) -> Result<Vec<crate::proto::Job>, Ending> {
    assert!(eval_job_id > 0);
    assert!(lease_id > 0);
    assert_ne!(jobs.len(), 0);
    let payload = crate::proto::ReportEvalJobsRequest { eval_job_id, lease_id, jobs, head_tree };
    let started = tokio::time::Instant::now();
    for attempt in 1..=REPORT_ATTEMPTS {
        let mut request = tonic::Request::new(payload.clone());
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        let mut client = context.client.clone();
        let outcome = tokio::select! {
            response = client.report_eval_jobs(request) => Ok(response),
            cause = stopper.wait() => Err(cause),
        };
        let response = match outcome {
            Ok(response) => response,
            Err(cause) => return Err(stopped(cause, stopper.limit())),
        };
        match response {
            Ok(response) => return Ok(response.into_inner().jobs),
            Err(status) if status.code() == tonic::Code::FailedPrecondition => {
                tracing::warn!(%status, "garimpo refused ReportEvalJobs: lease lost");
                return Err(Ending::Abandon(crate::process::StopCause::LeaseLost));
            },
            Err(status) if status.code() == tonic::Code::InvalidArgument => {
                return Err(failed(
                    None,
                    format!("garimpo rejected evaluated jobs: {}", status.message()),
                ));
            },
            Err(status) => {
                let Some(delay) = report_retry_delay(attempt, started.elapsed()) else {
                    return Err(failed(
                        None,
                        format!("ReportEvalJobs failed after {attempt} attempts: {status}"),
                    ));
                };
                tracing::warn!(attempt, %status, "ReportEvalJobs failed; retrying");
                tokio::select! {
                    cause = stopper.wait() => {
                        return Err(stopped(cause, stopper.limit()));
                    },
                    () = tokio::time::sleep(delay) => {},
                }
            },
        }
    }
    unreachable!("report_eval_jobs_with_retry exits inside bounded attempts loop")
}

fn prepare_scratch(scratch: &std::path::Path) -> Result<(), Ending> {
    assert!(scratch.is_absolute());
    for dir in [scratch.to_path_buf(), scratch.join("home"), scratch.join("tmp")] {
        if let Err(error) = std::fs::create_dir(&dir) {
            return Err(failed(None, format!("Could not create {}: {error}.", dir.display())));
        }
    }
    Ok(())
}

fn run_checkout<'a>(
    context: &'a crate::agent::Context,
    run: &'a crate::proto::Run,
    project: &crate::proto::Project,
    base_sha: Option<&'a str>,
    source: &'a std::path::Path,
    env: &'a [(String, String)],
    auth: Option<&'a crate::secrets::GitCloneAuth>,
) -> Checkout<'a> {
    let url = clone_url(&context.options.git_base_url, &project.github_owner, &project.github_repo);
    let key = mirror_key(&url);
    let mirror = MirrorCheckout {
        dir: context.git_cache_dir.join(format!("{}.git", key.as_str())),
        lock: context.git_mirrors.for_key(&key),
    };
    Checkout {
        url,
        sha: &run.head_sha,
        base_sha,
        parent: &context.jobs_dir,
        dir: source,
        mirror,
        env,
        auth,
        fetch_retry: FetchRetryPolicy::DEFAULT,
    }
}

async fn fetch_base_into_checkout(
    checkout: &Checkout<'_>,
    base_sha: &str,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<(), Ending> {
    assert!(is_commit(base_sha), "base_sha must be a full 40-char commit SHA");
    let masker = match checkout.auth {
        Some(auth) => crate::secrets::SecretMasker::from_secrets(auth.mask_secrets().iter()),
        None => Ok(crate::secrets::SecretMasker::empty()),
    };
    let masker = std::sync::Arc::new(
        masker
            .map_err(|error| failed(None, format!("Could not mask the clone token: {error}.")))?,
    );
    let auth_env = git_env(checkout.env, checkout.auth);
    let local_env = git_env(checkout.env, None);
    let base_ref = format!("{MIRROR_REF_PREFIX}/{base_sha}");
    let guard = tokio::select! {
        biased;
        cause = stopper.wait() => return Err(stopped(cause, stopper.limit())),
        guard = checkout.mirror.lock.lock() => guard,
    };
    let (guard, _) = ensure_mirror_commit(
        checkout,
        FetchTarget::BaseCommit,
        base_sha,
        &base_ref,
        guard,
        &checkout.mirror.lock,
        &local_env,
        &auth_env,
        &masker,
        logs,
        stopper,
    )
    .await?;
    let fetch_local = [
        "git".to_owned(),
        "fetch".to_owned(),
        "--no-tags".to_owned(),
        "--quiet".to_owned(),
        checkout.mirror.dir.to_string_lossy().into_owned(),
        base_ref,
    ];
    let ending = run_git_step(&fetch_local, checkout.dir, &local_env, &masker, logs, stopper).await;
    drop(guard);
    ending.map_or(Ok(()), Err)
}

async fn find_changed_files(
    context: &crate::agent::Context,
    clone_token: Option<crate::secrets::SecretValue>,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    source: &std::path::Path,
    env: &[(String, String)],
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<crate::changed_files::ChangedFiles, Ending> {
    let Some(comparison) = crate::changed_files::Comparison::for_run(run) else {
        logs.system("no earlier commit to compare with, so when.paths selects every job").await;
        return Ok(crate::changed_files::ChangedFiles::Unknown);
    };
    let base_sha = comparison.base_sha();
    let auth = clone_auth(
        &context.options.git_base_url,
        clone_token,
        context.github_token.as_ref().map(crate::agent::Token::as_str),
    )
    .map_err(|reason| {
        failed(None, format!("Could not set up git's clone credential: {reason}."))
    })?;
    let git_auth = auth.as_ref().map(|auth| &auth.git);
    let checkout = run_checkout(context, run, project, Some(base_sha), source, env, git_auth);
    let fetched = fetch_base_into_checkout(&checkout, base_sha, logs, stopper).await;
    let reason = match fetched {
        Ok(()) => {
            match crate::changed_files::list(source, comparison, &run.head_sha, env, stopper).await
            {
                Ok(files) => {
                    let count = files.len();
                    logs.system(&format!("found {count} changed file(s) since {base_sha}")).await;
                    return Ok(crate::changed_files::ChangedFiles::Known(files));
                },
                Err(crate::mutation_diff::DiffCommandError::Stopped(cause)) => {
                    return Err(stopped(cause, stopper.limit()));
                },
                Err(crate::mutation_diff::DiffCommandError::Failed(reason)) => reason,
            }
        },
        Err(ending) => {
            if stopper.check_stopped().await.is_some() {
                return Err(ending);
            }
            "the base commit could not be fetched".to_owned()
        },
    };
    logs.system(&format!(
        "could not compare with {base_sha}, so when.paths selects every job: {reason}"
    ))
    .await;
    Ok(crate::changed_files::ChangedFiles::Unknown)
}

async fn checkout_repo(
    context: &crate::agent::Context,
    clone_token: Option<crate::secrets::SecretValue>,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    base_sha: Option<&str>,
    source: &std::path::Path,
    env: &[(String, String)],
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Option<Ending>, std::time::Duration) {
    let auth = match clone_auth(
        &context.options.git_base_url,
        clone_token,
        context.github_token.as_ref().map(crate::agent::Token::as_str),
    ) {
        Ok(auth) => auth,
        Err(reason) => {
            return (
                Some(failed(None, format!("Could not set up git's clone credential: {reason}."))),
                std::time::Duration::ZERO,
            );
        },
    };
    let git_auth = auth.as_ref().map(|auth| &auth.git);
    let checkout = run_checkout(context, run, project, base_sha, source, env, git_auth);
    let with = auth.as_ref().map_or("no credential", |auth| auth.credential.describe());
    logs.system(&format!("fetching {} at {} with {with}", checkout.url, checkout.sha)).await;
    let checkout_started = tokio::time::Instant::now();
    let fetched = check_out(&checkout, logs, stopper).await;
    let checkout_elapsed = checkout_started.elapsed();
    drop(checkout);
    drop(auth);
    (fetched, checkout_elapsed)
}

fn eval_fetch_failure(
    outcome: &Result<
        Result<crate::nix::NixEvalResult, crate::nix::NixError>,
        crate::process::StopCause,
    >,
) -> Option<crate::network_fetch::FetchFailure> {
    match outcome {
        Ok(Ok(result)) => crate::network_fetch::classify_all(
            result.eval_errors.iter().map(|failed| failed.error.as_str()),
        ),
        Ok(Err(crate::nix::NixError::EvalFailed { fetch_failure, .. })) => fetch_failure.clone(),
        Ok(Err(_)) | Err(_) => None,
    }
}

async fn find_head_tree(
    source: &std::path::Path,
    head_sha: &str,
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<Option<String>, crate::process::StopCause> {
    assert!(is_commit(head_sha));
    let revision = format!("{head_sha}^{{tree}}");
    let args = ["rev-parse", "--verify", "--end-of-options", revision.as_str()];
    let found = crate::mutation_diff::run_git_capture(
        source,
        &args,
        env,
        HEAD_TREE_OUTPUT_BYTES_MAX,
        stopper,
    )
    .await;
    match found {
        Ok(output) => {
            let tree = String::from_utf8_lossy(&output).trim().to_owned();
            if is_commit(&tree) {
                return Ok(Some(tree));
            }
            tracing::warn!(head_sha, "git named no tree for the commit");
            Ok(None)
        },
        Err(crate::mutation_diff::DiffCommandError::Failed(reason)) => {
            tracing::warn!(head_sha, reason, "could not find the tree of the commit");
            Ok(None)
        },
        Err(crate::mutation_diff::DiffCommandError::Stopped(cause)) => Err(cause),
    }
}

async fn execute_nix_eval(
    context: &crate::agent::Context,
    runtime_env: &crate::secrets::WorkerRuntimeEnv,
    lease_id: i64,
    clone_token: Option<crate::secrets::SecretValue>,
    job: &crate::proto::Job,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    scratch: &std::path::Path,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Ending, ExecutionStats) {
    let oom_kills = watch_oom_kills();
    let mut stats = ExecutionStats::default();
    stopper.tighten_limit(EVAL_JOB_TIMEOUT);
    if !is_commit(&run.head_sha) {
        return (failed(None, format!("`{}` is not a full commit SHA.", run.head_sha)), stats);
    }
    let root_priority = match crate::nix::roots::RootPriority::for_run(run) {
        Ok(priority) => priority,
        Err(raw) => {
            return (
                failed(None, format!("run carries unspecified or unknown priority {raw}")),
                stats,
            );
        },
    };
    if let Err(ending) = prepare_scratch(scratch) {
        return (ending, stats);
    }
    let env = job_env(runtime_env, &context.options.state_dir, scratch);
    let source = scratch.join("src");
    let (fetched, checkout_elapsed) = checkout_repo(
        context,
        clone_token.clone(),
        run,
        project,
        None,
        &source,
        &env,
        logs,
        stopper,
    )
    .await;
    stats.checkout_duration = Some(checkout_elapsed);
    if let Some(ending) = fetched {
        return (ending, stats);
    }

    let head_tree = match find_head_tree(&source, &run.head_sha, &env, stopper).await {
        Ok(head_tree) => head_tree,
        Err(cause) => return (stopped(cause, stopper.limit()), stats),
    };

    let host_system = context.host.nix_system();
    let config = match load_ci_config(&source, project, host_system) {
        Ok(
            crate::config::ConfigLoadOutcome::FromFile(config)
            | crate::config::ConfigLoadOutcome::ZeroConfigFlake(config),
        ) => config,
        Ok(crate::config::ConfigLoadOutcome::NoConfig) => {
            return (
                failed(None, "Repository has neither `ci.toml` nor `flake.nix`.".to_owned()),
                stats,
            );
        },
        Err(error) => {
            return (failed(None, format!("Could not load CI configuration: {error}.")), stats);
        },
    };

    let run_context = match run_context_from_proto(run) {
        Ok(context) => context,
        Err(reason) => return (failed(None, reason), stats),
    };
    if run_context.event == crate::config::TriggerEvent::WorkflowDispatch
        && let Err(error) =
            project_config::resolve_dispatch_inputs(&config.inputs, &run_context.inputs)
    {
        return (failed(None, format!("Invalid dispatch inputs: {error}.")), stats);
    }
    let has_flake = root_flake_is_file(&source).await;
    let evaluates_flake = has_flake == Some(true) && config.nix.should_evaluate_system(host_system);
    let default_branch = project.default_branch.as_str();
    let steps_need_paths = config
        .steps
        .iter()
        .any(|step| step.when.paths.is_some() && step.matches_context(&run_context));
    let checks_need_paths = evaluates_flake
        && crate::check_conditions::need_changed_files(&config.nix, &run_context, default_branch);
    let changed_files = if steps_need_paths || checks_need_paths {
        let found =
            find_changed_files(context, clone_token, run, project, &source, &env, logs, stopper)
                .await;
        match found {
            Ok(changed_files) => changed_files,
            Err(ending) => return (ending, stats),
        }
    } else {
        drop(clone_token);
        crate::changed_files::ChangedFiles::Unknown
    };

    let mut gc_roots = None;
    let mut discovered = Vec::new();
    let mut eval_errors = Vec::new();
    if has_flake == Some(false) && run.root_flake_has_x86_64_linux_checks.is_none() {
        stats.flake = FlakeObservation::Known(false);
    }
    if evaluates_flake {
        if !context.nix_roots.lock().await.can_reserve(root_priority) {
            logs.system(
                "no Nix root slot free for this run's priority; returning evaluation to queue",
            )
            .await;
            context.request_heartbeat();
            return (Ending::RequeueNoNixRoots, stats);
        }
        let eval_limits = match crate::nix::EvalLimits::for_memory_ceiling(
            context.options.memory_ceiling_mib,
            context.host.cpu_cores(),
        ) {
            Ok(limits) => limits,
            Err(error) => {
                return (failed(None, format!("Invalid Nix eval limits: {error}.")), stats);
            },
        };
        let mut runtime_env = runtime_env.clone();
        let cache = context.options.state_dir.join(crate::agent::CACHE_DIR);
        runtime_env.xdg_cache_home = Some(cache.to_string_lossy().into_owned());
        let mut nix_exec = crate::nix::NixExecutorConfig::new(eval_limits, runtime_env);
        nix_exec.nix_binary.clone_from(&context.options.nix_binary);
        nix_exec.nix_eval_jobs_binary.clone_from(&context.options.nix_eval_jobs_binary);
        nix_exec.eval_timeout = context
            .options
            .job_timeout
            .min(std::time::Duration::from_secs(crate::nix::DEFAULT_NIX_EVAL_TIMEOUT_SECS));
        nix_exec.required_labels.clone_from(&job.required_labels);

        logs.system(&format!(
            "evaluating flake for {host_system} with {} (workers={}, max_memory={} MiB)",
            nix_exec.nix_eval_jobs_binary,
            eval_limits.workers(),
            eval_limits.max_memory_size_mib(),
        ))
        .await;

        let eval_started = tokio::time::Instant::now();
        let mut retries = crate::network_fetch::Retries::start("the flake evaluation".to_owned());
        let (eval_outcome, fetch_failure) = loop {
            let eval_outcome = tokio::select! {
                result = crate::nix::evaluate_flake(
                    &source,
                    ".",
                    &config.nix,
                    host_system,
                    &nix_exec,
                    &crate::nix::NoopEvalReporter,
                ) => Ok(result),
                cause = stopper.wait() => Err(cause),
            };
            let Some(failure) = eval_fetch_failure(&eval_outcome) else {
                break (eval_outcome, None);
            };
            match retries.after(&failure, logs, stopper).await {
                Ok(crate::network_fetch::Next::TryAgain) => {},
                Ok(crate::network_fetch::Next::GiveUp) => break (eval_outcome, Some(failure)),
                Err(cause) => return (stopped(cause, stopper.limit()), stats),
            }
        };

        let eval_result = match eval_outcome {
            Ok(Ok(result)) => result,
            Ok(Err(error @ crate::nix::NixError::EvalTimedOut { .. })) => {
                logs.system(&format!("nix-eval-jobs error: {error}")).await;
                return (
                    Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(
                        crate::proto::JobTimedOutInput {
                            summary_markdown: Some(format!("Flake evaluation timed out: {error}.")),
                        },
                    )),
                    stats,
                );
            },
            Ok(Err(
                error @ (crate::nix::NixError::RootSession(_)
                | crate::nix::NixError::MissingDerivation(_)),
            )) => {
                logs.system(&format!("failed to protect Nix paths: {error}")).await;
                return (infra_failed(error.to_string()), stats);
            },
            Ok(Err(error)) => {
                logs.system(&format!("nix-eval-jobs error: {error}")).await;
                let stderr_tail = match &error {
                    crate::nix::NixError::EvalFailed { stderr_tail, .. } => stderr_tail.as_bytes(),
                    _ => &[],
                };
                if let Some(failure) =
                    find_nix_daemon_failure(context, oom_kills, stderr_tail).await
                {
                    let elapsed = elapsed_text(eval_started.elapsed());
                    let command = &context.options.nix_eval_jobs_binary;
                    return (nix_daemon_failed(&failure, command, &elapsed), stats);
                }
                if let Some(failure) = &fetch_failure {
                    return (network_failed(retries.summary(failure)), stats);
                }
                return (failed(None, format!("Flake evaluation failed: {error}.")), stats);
            },
            Err(cause) => {
                return (stopped(cause, stopper.limit()), stats);
            },
        };

        stats.eval_duration = Some(eval_result.duration);
        stats.resources = eval_result.resources;
        let mut cache_counts = crate::pipeline::EvalCacheCounts::default();
        for found in &eval_result.discovered {
            cache_counts.record(found.cache_status);
            logs.system(&format!(
                "discovered flake check `{}` ({}, cache={:?})",
                found.job_name, found.flake_attr, found.cache_status
            ))
            .await;
        }
        if !eval_result.discovered.is_empty() {
            stats.eval_cache_status = Some(crate::proto::EvalCacheStatusCounts {
                local: cache_counts.local,
                cached: cache_counts.cached,
                not_built: cache_counts.not_built,
                unknown: cache_counts.unknown,
            });
        }
        if eval_result.eval_errors.is_empty() {
            let named = crate::check_conditions::check_names(
                &config.nix,
                &eval_result.discovered,
                host_system,
            );
            if let Err(error) = named {
                return (failed(None, format!("Invalid ci.toml: {error}.")), stats);
            }
            let limited = config.nix.timeout_secs.keys().map(|output| ("timeout_secs", output));
            let exempt =
                config.nix.deploy_gate_exempt.keys().map(|output| ("deploy_gate_exempt", output));
            let conditional = config.nix.when.keys().map(|output| ("when", output));
            let unused = limited.chain(exempt).chain(conditional).filter(|(_, output)| {
                !eval_result
                    .discovered
                    .iter()
                    .any(|found| output.names_output(&found.flake_attr, found.system))
            });
            for (key, output) in unused {
                logs.system(&format!(
                    "nix.{key} names `{output}`, which matches no {host_system} job"
                ))
                .await;
            }
        }
        for eval_error in &eval_result.eval_errors {
            logs.system(&format!(
                "eval error in `{}`: {}",
                eval_error.flake_attr, eval_error.error
            ))
            .await;
        }
        if let Some(failure) = &fetch_failure {
            return (network_failed(retries.summary(failure)), stats);
        }
        discovered = eval_result.discovered;
        eval_errors = eval_result.eval_errors;
        gc_roots = Some(eval_result.gc_roots);
    }

    if let Some(first) = eval_errors.first() {
        return (
            failed(
                None,
                format!(
                    "Flake evaluation failed with {} error(s); first in `{}`: {}",
                    eval_errors.len(),
                    first.flake_attr,
                    first.error
                ),
            ),
            stats,
        );
    }

    let check_skips = crate::check_conditions::skips(
        &config.nix,
        &discovered,
        host_system,
        &run_context,
        default_branch,
        &changed_files,
    );
    let mut planned = match plan_eval_jobs(
        job,
        &discovered,
        &config,
        &run_context,
        &changed_files,
        &check_skips,
        crate::reuse_key::Context::new(run, project),
    ) {
        Ok(planned) => planned,
        Err(reason) => return (failed(None, reason), stats),
    };
    match crate::deploy_gates::check(&config, &discovered, &run_context, default_branch) {
        Ok(exemptions) => {
            for crate::deploy_gates::Exemption { deploy, job, reason } in exemptions {
                logs.system(&format!("step `{deploy}` does not wait for `{job}`: {reason}")).await;
            }
        },
        Err(reason) => return (failed(None, reason), stats),
    }
    let project_cfg = match crate::mutation_diff::load_project_config(&source) {
        Ok(cfg) => cfg,
        Err(reason) => return (failed(None, reason), stats),
    };
    let mut mutation_diff_planned = false;
    if let Some(project_cfg) = project_cfg {
        match crate::mutation_diff::plan_mutation_diff_job(job, run, project, &project_cfg) {
            Ok(Some(mutation_job)) => {
                if planned.jobs.iter().any(|existing| existing.name == mutation_job.name)
                    || mutation_job.name == job.name
                {
                    return (
                        failed(
                            None,
                            format!(
                                "mutation-diff job `{}` collides with an existing job name",
                                mutation_job.name
                            ),
                        ),
                        stats,
                    );
                }
                if planned.jobs.len() + 1 >= RUN_JOBS_MAX {
                    return (
                        failed(
                            None,
                            format!(
                                "evaluation produced {} jobs, exceeding the per-run limit of \
                                 {RUN_JOBS_MAX}",
                                planned.jobs.len() + 2,
                            ),
                        ),
                        stats,
                    );
                }
                planned.jobs.push(mutation_job);
                mutation_diff_planned = true;
            },
            Ok(None) => {},
            Err(reason) => return (failed(None, reason), stats),
        }
    }
    for (check, skip) in &check_skips {
        logs.system(&format!("skipping flake check `{check}` ({skip})")).await;
    }
    for skipped in &planned.skipped_steps {
        logs.system(&format!("skipping ci.toml step `{skipped}` (when condition did not match)"))
            .await;
    }

    for skipped in &planned.path_skipped_steps {
        logs.system(&format!(
            "skipping ci.toml step `{skipped}` (no changed file matches when.paths)"
        ))
        .await;
    }

    if planned.jobs.is_empty() {
        logs.system("no flake checks or matching ci.toml steps discovered").await;
    } else {
        let retained = if planned.nix_count > 0 {
            let Some(roots) = gc_roots else {
                return (infra_failed("missing evaluation roots".to_owned()), stats);
            };
            let Ok(run) = context.nix_roots.lock().await.reserve(lease_id, root_priority, roots)
            else {
                logs.system(
                    "no Nix root slot free for this run's priority; returning evaluation \
                     to queue",
                )
                .await;
                context.request_heartbeat();
                return (Ending::RequeueNoNixRoots, stats);
            };
            Some(run)
        } else {
            None
        };
        let reported = match report_eval_jobs_with_retry(
            context,
            job.id,
            lease_id,
            head_tree,
            planned.jobs,
            stopper,
        )
        .await
        {
            Ok(jobs) => jobs,
            Err(ending) => return (ending, stats),
        };
        if let Some(roots) = retained {
            let full = {
                let mut rooted = context.nix_roots.lock().await;
                rooted.retain(run.id, roots);
                !rooted.has_capacity()
            };
            if full {
                context.request_heartbeat();
            }
        }
        let skipped_count = planned.path_skipped_steps.len() + check_skips.len();
        let mut reused_count = 0_usize;
        for job in &reported {
            if let Some(source) = job.reused_from_run_id {
                reused_count += 1;
                logs.system(&format!(
                    "reusing the result of `{}` from run #{source}, which passed on the same tree",
                    job.name
                ))
                .await;
            }
        }
        let queued_count = reported.len().saturating_sub(skipped_count + reused_count);
        let reused_text =
            if reused_count > 0 { format!(", reused {reused_count}") } else { String::new() };
        let mutation_suffix = if mutation_diff_planned { " and 1 mutation-diff job" } else { "" };
        logs.system(&format!(
            "queued {queued_count} job(s){reused_text}: {} flake check(s), \
             {} ci.toml step(s){mutation_suffix}",
            planned.nix_count, planned.step_count
        ))
        .await;
    }

    if has_flake == Some(true) && run.root_flake_has_x86_64_linux_checks.is_none() {
        stats.flake =
            if discovered.iter().any(|job| job.flake_attr.starts_with("checks.x86_64-linux.")) {
                FlakeObservation::Known(true)
            } else {
                plan_flake_probe(context, run, project)
            };
    }

    if has_flake == Some(true) && config.steps.iter().any(|step| !step.secrets.is_empty()) {
        stats.flake_inputs = Some(crate::flake_inputs::Shared { source, env });
    }

    let elapsed = elapsed_text(stats.eval_duration.unwrap_or(checkout_elapsed));
    let skipped = match check_skips.len() {
        0 => String::new(),
        count => format!(" nix.when skips {count} flake check(s)."),
    };
    let summary = format!(
        "Evaluated {} flake check(s) and {} ci.toml step(s) in {elapsed}.{skipped}",
        discovered.len(),
        planned.step_count
    );
    (
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
            crate::proto::JobSucceededInput { summary_markdown: Some(summary) },
        )),
        stats,
    )
}

const CACHED_DRY_RUN_OUTPUT_MAX_BYTES: usize = 512 * 1024;

const _: () = assert!(CACHED_DRY_RUN_OUTPUT_MAX_BYTES > 0);

fn cached_build_executed_argv(
    nix_binary: &str,
    outputs: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    assert!(!nix_binary.is_empty(), "nix binary path must be non-empty");
    assert!(!outputs.is_empty(), "cached build executed argv requires outputs");
    let mut argv = Vec::with_capacity(3 + outputs.len());
    argv.push(nix_binary.to_owned());
    argv.push("build".to_owned());
    argv.push("--no-link".to_owned());
    argv.extend(outputs.values().cloned());
    argv
}

fn cached_success_ending(
    command_text: &str,
    mode_label: &str,
    elapsed: &str,
    outputs: &std::collections::BTreeMap<String, String>,
) -> Ending {
    let paths = crate::nix::format_cached_output_paths(outputs);
    let summary = if paths.is_empty() {
        format!("`{command_text}` succeeded ({mode_label} in {elapsed}).")
    } else {
        format!("`{command_text}` succeeded ({mode_label} in {elapsed}): {paths}.")
    };
    Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
        crate::proto::JobSucceededInput { summary_markdown: Some(summary) },
    ))
}

async fn kill_and_reap_group(
    group: &mut crate::process::ProcessGroupGuard,
    child: &mut tokio::process::Child,
    label: &str,
) {
    group.kill_now();
    if let Err(error) = child.wait().await {
        tracing::warn!(%error, label, "failed to reap child process");
    }
}

async fn run_cached_dry_run(
    nix_binary: &str,
    targets: &[String],
    cwd: &std::path::Path,
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<Result<(std::process::ExitStatus, Vec<u8>), String>, crate::process::StopCause> {
    use tokio::io::AsyncReadExt as _;

    assert!(!targets.is_empty(), "cached dry-run requires non-empty targets");
    let args = crate::nix::build_nix_cached_dry_run_args(targets);
    let mut command = tokio::process::Command::new(nix_binary);
    command
        .args(&args)
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let mut child = match crate::local_work::TrackedChild::spawn(&mut command) {
        Ok(child) => child,
        Err(error) => return Ok(Err(format!("Could not start `{nix_binary}`: {error}"))),
    };
    let mut group = crate::process::ProcessGroupGuard::from_child(&child);
    let Some(stderr_pipe) = child.stderr.take() else {
        kill_and_reap_group(&mut group, &mut child, "nix build --dry-run").await;
        return Ok(Err("nix build --dry-run had no stderr pipe".to_owned()));
    };
    let read_limit =
        u64::try_from(CACHED_DRY_RUN_OUTPUT_MAX_BYTES).unwrap_or(u64::MAX).saturating_add(1);
    let mut stderr = Vec::new();
    let work = async {
        stderr_pipe.take(read_limit).read_to_end(&mut stderr).await?;
        if stderr.len() > CACHED_DRY_RUN_OUTPUT_MAX_BYTES {
            return Ok(None);
        }
        child.wait().await.map(Some)
    };
    let outcome = tokio::select! {
        biased;
        cause = stopper.wait() => {
            kill_and_reap_group(&mut group, &mut child, "nix build --dry-run").await;
            return Err(cause);
        },
        timed = tokio::time::timeout(crate::nix::CACHED_DRY_RUN_TIMEOUT, work) => timed,
    };
    match outcome {
        Ok(Ok(Some(status))) => {
            group.kill_now();
            assert!(stderr.len() <= CACHED_DRY_RUN_OUTPUT_MAX_BYTES);
            Ok(Ok((status, stderr)))
        },
        Ok(Ok(None)) => {
            kill_and_reap_group(&mut group, &mut child, "nix build --dry-run").await;
            Ok(Err(format!(
                "nix build --dry-run stderr exceeded {CACHED_DRY_RUN_OUTPUT_MAX_BYTES} bytes"
            )))
        },
        Ok(Err(error)) => {
            kill_and_reap_group(&mut group, &mut child, "nix build --dry-run").await;
            Ok(Err(format!("reading nix build --dry-run stderr failed: {error}")))
        },
        Err(_) => {
            kill_and_reap_group(&mut group, &mut child, "nix build --dry-run").await;
            Ok(Err(format!(
                "nix build --dry-run timed out after {}s",
                crate::nix::CACHED_DRY_RUN_TIMEOUT.as_secs()
            )))
        },
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "cached fetch shares execution context, roots, logs, and stopper"
)]
async fn execute_nix_cached_fetch(
    context: &crate::agent::Context,
    spec: &crate::nix::NixBuildJobSpec,
    drv_present: bool,
    scratch: &std::path::Path,
    env: Vec<(String, String)>,
    roots: crate::nix::roots::GcRoots,
    command_text: &str,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
    mut stats: ExecutionStats,
) -> (Ending, ExecutionStats) {
    assert!(!spec.rebuild, "cached fetch must never run for rebuild jobs");
    assert!(!spec.outputs.is_empty(), "cached fetch requires known output paths");
    let oom_kills = watch_oom_kills();
    let targets: Vec<String> = if drv_present {
        vec![format!("{}^*", spec.drv_path)]
    } else {
        spec.outputs.values().cloned().collect()
    };
    assert!(!targets.is_empty(), "cached fetch requires non-empty targets");
    let dry_run =
        match run_cached_dry_run(&context.options.nix_binary, &targets, scratch, &env, stopper)
            .await
        {
            Ok(result) => result,
            Err(cause) => return (stopped(cause, stopper.limit()), stats),
        };
    let (dry_status, dry_stderr) = match dry_run {
        Ok(pair) => pair,
        Err(reason) => {
            logs.system(&format!(
                "cached-lane dry-run failed ({reason}); requeuing for a build slot"
            ))
            .await;
            return (Ending::RequeueNeedsBuildSlot, stats);
        },
    };
    if !dry_status.success() {
        if let Some(failure) = find_nix_daemon_failure(context, oom_kills, &dry_stderr).await {
            return (nix_daemon_failed(&failure, command_text, "0.0s"), stats);
        }
        logs.system(&format!(
            "cached-lane dry-run exited with {dry_status}; requeuing for a build slot"
        ))
        .await;
        return (Ending::RequeueNeedsBuildSlot, stats);
    }
    let dry_stderr_text = String::from_utf8_lossy(&dry_stderr);
    match crate::nix::parse_dry_run_fetch_plan(&dry_stderr_text) {
        crate::nix::DryRunDecision::AlreadyLocal => {
            logs.system(&format!(
                "dry-run found outputs already local for `{}`; verifying with --max-jobs 0",
                spec.flake_attr
            ))
            .await;
        },
        crate::nix::DryRunDecision::FetchAllowed(estimate) => {
            logs.system(&format!(
                "fetching {} path(s) from trusted cache for `{}` (download={}B, unpacked={}B)",
                estimate.path_count,
                spec.flake_attr,
                estimate.download_bytes,
                estimate.unpacked_bytes,
            ))
            .await;
        },
        crate::nix::DryRunDecision::NeedsBuild { reason }
        | crate::nix::DryRunDecision::ExceedsBounds { reason, .. }
        | crate::nix::DryRunDecision::UnrecognizedOutput { reason } => {
            logs.system(&format!(
                "cannot realize `{}` in cached lane ({reason}); requeuing for a build slot",
                spec.flake_attr
            ))
            .await;
            return (Ending::RequeueNeedsBuildSlot, stats);
        },
    }

    let fetch_args = crate::nix::build_nix_cached_fetch_args(&targets);
    let mut argv = Vec::with_capacity(1 + fetch_args.len());
    argv.push(context.options.nix_binary.clone());
    argv.extend(fetch_args);

    let started = tokio::time::Instant::now();
    let step = crate::process::Step {
        argv: &argv,
        cwd: scratch,
        env: &env,
        stdout: crate::upload::Stream::Stdout,
        stderr: crate::upload::Stream::Stderr,
        masker: &std::sync::Arc::new(crate::secrets::SecretMasker::empty()),
    };
    let timed_end =
        crate::process::run_with_timeout(&step, logs, stopper, crate::nix::CACHED_FETCH_TIMEOUT)
            .await;
    let fetch_elapsed = started.elapsed();
    let elapsed = elapsed_text(fetch_elapsed);
    let end = match timed_end {
        crate::process::TimedStepEnd::Step(end) => end,
        crate::process::TimedStepEnd::AttemptTimedOut { stderr_tail } => {
            if let Some(failure) = find_nix_daemon_failure(context, oom_kills, &stderr_tail).await {
                return (nix_daemon_failed(&failure, command_text, &elapsed), stats);
            }
            logs.system(&format!(
                "cached-lane fetch timed out after {}s; requeuing for a build slot",
                crate::nix::CACHED_FETCH_TIMEOUT.as_secs()
            ))
            .await;
            return (Ending::RequeueNeedsBuildSlot, stats);
        },
    };
    match end {
        crate::process::StepEnd::Exited { status, .. } if status.success() => {
            stats.build_duration = Some(fetch_elapsed);
            stats.nix_builds = Some(crate::proto::NixBuildCounts { built: 0, cached: 1 });
            stats.build_roots = Some(roots);
            let executed_argv =
                cached_build_executed_argv(&context.options.nix_binary, &spec.outputs);
            stats.executed =
                Some(ExecutedCommand { argv: executed_argv, cwd: scratch.to_path_buf(), env });
            (cached_success_ending(command_text, "cached, fetched", &elapsed, &spec.outputs), stats)
        },
        crate::process::StepEnd::Exited { status, stderr_tail, .. } => {
            if let Some(failure) = find_nix_daemon_failure(context, oom_kills, &stderr_tail).await {
                return (nix_daemon_failed(&failure, command_text, &elapsed), stats);
            }
            logs.system(&format!(
                "cached-lane fetch failed ({status}) after {elapsed}; requeuing for a build slot"
            ))
            .await;
            (Ending::RequeueNeedsBuildSlot, stats)
        },
        crate::process::StepEnd::SpawnFailed(error) => {
            logs.system(&format!(
                "could not start `{}` for cached fetch: {error}; requeuing for a build slot",
                context.options.nix_binary
            ))
            .await;
            (Ending::RequeueNeedsBuildSlot, stats)
        },
        crate::process::StepEnd::WaitFailed(error) => {
            logs.system(&format!(
                "lost track of cached fetch `{command_text}`: {error}; requeuing for a build slot"
            ))
            .await;
            (Ending::RequeueNeedsBuildSlot, stats)
        },
        crate::process::StepEnd::Stopped(cause) => (stopped(cause, stopper.limit()), stats),
    }
}

struct MeasuredRun {
    end: crate::process::StepEnd,
    resources: Option<crate::resources::MeasuredResources>,
    network_summary: Option<String>,
}

async fn run_with_network_retries(
    step: &crate::process::Step<'_>,
    label: &str,
    may_run_again: bool,
    measure_target: impl Fn() -> crate::resources::MeasureTarget,
    mut before_retry: impl FnMut() -> std::io::Result<()>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> MeasuredRun {
    let mut retries = crate::network_fetch::Retries::start(format!("`{label}`"));
    loop {
        let (end, resources) =
            crate::process::run_measured(step, logs, stopper, measure_target()).await;
        let crate::process::StepEnd::Exited { fetch_failure: Some(failure), .. } = &end else {
            return MeasuredRun { end, resources, network_summary: None };
        };
        let next = if may_run_again {
            retries.after(failure, logs, stopper).await
        } else {
            Ok(crate::network_fetch::Next::GiveUp)
        };
        match next {
            Ok(crate::network_fetch::Next::TryAgain) => {
                if let Err(error) = before_retry() {
                    logs.system(&format!("could not prepare the next try: {error}")).await;
                    let network_summary = Some(retries.summary(failure));
                    return MeasuredRun { end, resources, network_summary };
                }
            },
            Ok(crate::network_fetch::Next::GiveUp) => {
                let network_summary = Some(retries.summary(failure));
                return MeasuredRun { end, resources, network_summary };
            },
            Err(cause) => {
                let end = crate::process::StepEnd::Stopped(cause);
                return MeasuredRun { end, resources, network_summary: None };
            },
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "nix_build execution takes job context, assignment fields, mode, cores, and stopper"
)]
async fn execute_nix_build(
    context: &crate::agent::Context,
    runtime_env: &crate::secrets::WorkerRuntimeEnv,
    clone_token: Option<crate::secrets::SecretValue>,
    job: &crate::proto::Job,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    scratch: &std::path::Path,
    mode: BuildSlotMode,
    assigned_cores: Option<std::num::NonZeroU32>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Ending, ExecutionStats) {
    let oom_kills = watch_oom_kills();
    let mut stats = ExecutionStats::default();
    let spec: crate::nix::NixBuildJobSpec = match serde_json::from_str(&job.spec_json) {
        Ok(spec) => spec,
        Err(error) => {
            return (failed(None, format!("Invalid nix_build spec_json: {error}.")), stats);
        },
    };
    if let Err(error) = crate::nix::validate_drv_path(&spec.drv_path) {
        return (
            failed(None, format!("Invalid derivation path in nix_build spec: {error}.")),
            stats,
        );
    }
    if spec.flake_attr.contains(['{', '}']) {
        return (
            failed(
                None,
                format!(
                    "Invalid flake attribute in nix_build spec: `{}` contains an unexpanded \
                     placeholder.",
                    spec.flake_attr
                ),
            ),
            stats,
        );
    }
    if let Err(error) = crate::config::FlakeAttr::parse(&spec.flake_attr) {
        return (
            failed(None, format!("Invalid flake attribute in nix_build spec: {error}.")),
            stats,
        );
    }
    let host_system = context.host.nix_system();
    match crate::NixSystem::from_nix_str(&spec.system) {
        Some(target_system) if target_system == host_system => {},
        Some(target_system) => {
            return (
                failed(
                    None,
                    format!(
                        "nix_build targets `{target_system}` but worker host is `{host_system}`."
                    ),
                ),
                stats,
            );
        },
        None => {
            return (
                failed(
                    None,
                    format!("Unsupported Nix system `{}` in nix_build spec.", spec.system),
                ),
                stats,
            );
        },
    }
    stopper.tighten_limit(crate::nix::build_time_limit(&spec.flake_attr, spec.timeout_secs));
    if mode == BuildSlotMode::CachedOnly && (spec.rebuild || spec.outputs.is_empty()) {
        logs.system("job requires a build slot (rebuild requested or outputs unknown); requeuing")
            .await;
        return (Ending::RequeueNeedsBuildSlot, stats);
    }
    if let Err(ending) = prepare_scratch(scratch) {
        return (ending, stats);
    }

    let scrubbed = scrubbed_job_env(runtime_env, &context.options.state_dir, scratch);
    let roots = crate::nix::roots::GcRoots::default();
    let protected = tokio::select! {
        cause = stopper.wait() => return (stopped(cause, stopper.limit()), stats),
        result = roots.protect_and_check(&scrubbed, &spec.drv_path, &spec.outputs) => match result {
            Ok(protected) => protected,
            Err(error) => return (infra_failed(error.to_string()), stats),
        },
    };
    let env = scrubbed.into_vars();
    let command_text = format!("nix build .#{}", spec.flake_attr);

    if !spec.rebuild && protected.all_outputs_local {
        drop(clone_token);
        let paths = crate::nix::format_cached_output_paths(&spec.outputs);
        logs.system(&format!(
            "all outputs already valid in local Nix store for `{}`: {paths}",
            spec.flake_attr
        ))
        .await;
        stats.build_duration = Some(std::time::Duration::ZERO);
        stats.nix_builds = Some(crate::proto::NixBuildCounts { built: 0, cached: 1 });
        stats.build_roots = Some(roots);
        let executed_argv = cached_build_executed_argv(&context.options.nix_binary, &spec.outputs);
        stats.executed =
            Some(ExecutedCommand { argv: executed_argv, cwd: scratch.to_path_buf(), env });
        return (
            cached_success_ending(&command_text, "cached locally", "0.0s", &spec.outputs),
            stats,
        );
    }

    if mode == BuildSlotMode::CachedOnly {
        drop(clone_token);
        return execute_nix_cached_fetch(
            context,
            &spec,
            protected.drv_present,
            scratch,
            env,
            roots,
            &command_text,
            logs,
            stopper,
            stats,
        )
        .await;
    }

    let plan = select_nix_build_plan(&spec, protected.drv_present, assigned_cores);
    let cores_note =
        assigned_cores.map_or_else(String::new, |cores| format!(" (--cores {})", cores.get()));
    let (argv, cwd) = match plan {
        NixBuildPlan::FromDrv { drv_path, args } => {
            drop(clone_token);
            logs.system(&format!(
                "building derivation `{drv_path}` for `{}`{cores_note}",
                spec.flake_attr
            ))
            .await;
            let mut argv = Vec::with_capacity(1 + args.len());
            argv.push(context.options.nix_binary.clone());
            argv.extend(args);
            (argv, scratch.to_path_buf())
        },
        NixBuildPlan::FromFlake { flake_attr, args } => {
            if !is_commit(&run.head_sha) {
                return (
                    failed(None, format!("`{}` is not a full commit SHA.", run.head_sha)),
                    stats,
                );
            }
            logs.system(&format!(
                "derivation `{}` not present locally; checking out {} to build \
                 `.#{flake_attr}`{cores_note}",
                spec.drv_path, run.head_sha
            ))
            .await;
            let source = scratch.join("src");
            let (fetched, checkout_elapsed) = checkout_repo(
                context,
                clone_token,
                run,
                project,
                None,
                &source,
                &env,
                logs,
                stopper,
            )
            .await;
            stats.checkout_duration = Some(checkout_elapsed);
            if let Some(ending) = fetched {
                return (ending, stats);
            }
            let mut argv = Vec::with_capacity(1 + args.len());
            argv.push(context.options.nix_binary.clone());
            argv.extend(args);
            (argv, source)
        },
    };

    let started = tokio::time::Instant::now();
    let step = crate::process::Step {
        argv: &argv,
        cwd: &cwd,
        env: &env,
        stdout: crate::upload::Stream::Stdout,
        stderr: crate::upload::Stream::Stderr,
        masker: &std::sync::Arc::new(crate::secrets::SecretMasker::empty()),
    };
    let measure_target = || match context.headroom.nix_daemon_observer() {
        Some(socket) => crate::resources::MeasureTarget::NixBuildObserver(
            crate::daemon_observer::NixBuildObserverTarget::new(
                socket.to_path_buf(),
                spec.drv_path.clone(),
            ),
        ),
        None => crate::resources::MeasureTarget::NixBuild {
            nix_daemon_cgroup: context
                .headroom
                .nix_daemon_cgroup()
                .map(std::path::Path::to_path_buf),
        },
    };
    let MeasuredRun { end, resources: measured, network_summary } = run_with_network_retries(
        &step,
        &command_text,
        true,
        measure_target,
        || Ok(()),
        logs,
        stopper,
    )
    .await;
    let build_elapsed = started.elapsed();
    if !matches!(end, crate::process::StepEnd::SpawnFailed(_)) {
        stats.build_duration = Some(build_elapsed);
        stats.resources = measured;
    }
    let elapsed = elapsed_text(build_elapsed);
    let ending = match end {
        crate::process::StepEnd::Exited { status, stdout_tail, stderr_tail, .. } => {
            stats.summary_json =
                annotations_summary_json_from_tails(&stdout_tail, &stderr_tail, step.masker);
            if status.success() {
                let cached = !spec.rebuild
                    && matches!(
                        spec.cache_status,
                        crate::nix::EvalCacheStatus::Local | crate::nix::EvalCacheStatus::Cached
                    );
                stats.nix_builds = Some(if cached {
                    crate::proto::NixBuildCounts { built: 0, cached: 1 }
                } else {
                    crate::proto::NixBuildCounts { built: 1, cached: 0 }
                });
                exited(status, &command_text, &elapsed)
            } else {
                match find_nix_daemon_failure(context, oom_kills, &stderr_tail).await {
                    Some(failure) => nix_daemon_failed(&failure, &command_text, &elapsed),
                    None => network_summary
                        .map_or_else(|| exited(status, &command_text, &elapsed), network_failed),
                }
            }
        },
        crate::process::StepEnd::SpawnFailed(error) => {
            failed(None, format!("Could not start `{}`: {error}.", context.options.nix_binary))
        },
        crate::process::StepEnd::WaitFailed(error) => {
            failed(None, format!("Lost track of `{command_text}`: {error}."))
        },
        crate::process::StepEnd::Stopped(cause) => stopped(cause, stopper.limit()),
    };
    stats.build_roots = Some(roots);
    stats.executed = Some(ExecutedCommand { argv, cwd, env });
    (ending, stats)
}

struct StepArtifactRules {
    step_name: String,
    uploads: Vec<crate::config::ArtifactUploadSpec>,
    downloads: Vec<crate::config::ArtifactDownloadSpec>,
}

async fn back_off_artifact_download(
    status: tonic::Status,
    attempt: u32,
    elapsed: std::time::Duration,
) -> Result<(), tonic::Status> {
    if status.code() == tonic::Code::NotFound {
        return Err(status);
    }
    match complete_retry_action(&status, false, attempt, elapsed) {
        CompleteRetryAction::RetryAfterBackoff(delay) => {
            tracing::warn!(attempt, %status, "downloading step artifacts failed; retrying");
            tokio::time::sleep(delay).await;
            Ok(())
        },
        CompleteRetryAction::RetryWithoutStats | CompleteRetryAction::Stop => Err(status),
    }
}

async fn list_upstream_step_artifacts(
    client: &crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    from: &crate::config::StepName,
) -> Result<Vec<crate::proto::UpstreamJobArtifact>, tonic::Status> {
    let started = tokio::time::Instant::now();
    for attempt in 1..=REPORT_ATTEMPTS {
        let mut request = tonic::Request::new(crate::proto::ListUpstreamArtifactsRequest {
            job_id,
            lease_id,
            upstream_job_name: from.as_str().to_owned(),
        });
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        match client.clone().list_upstream_artifacts(request).await {
            Ok(response) => return Ok(response.into_inner().artifacts),
            Err(status) => back_off_artifact_download(status, attempt, started.elapsed()).await?,
        }
    }
    unreachable!("list_upstream_step_artifacts terminates within REPORT_ATTEMPTS")
}

async fn download_upstream_step_artifact(
    client: &crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    listed: &crate::proto::UpstreamJobArtifact,
) -> Result<Vec<u8>, tonic::Status> {
    let started = tokio::time::Instant::now();
    for attempt in 1..=REPORT_ATTEMPTS {
        match stream_upstream_step_artifact(client, job_id, lease_id, listed).await {
            Ok(payload) => return Ok(payload),
            Err(status) => back_off_artifact_download(status, attempt, started.elapsed()).await?,
        }
    }
    unreachable!("download_upstream_step_artifact terminates within REPORT_ATTEMPTS")
}

async fn stream_upstream_step_artifact(
    client: &crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    listed: &crate::proto::UpstreamJobArtifact,
) -> Result<Vec<u8>, tonic::Status> {
    let expected_len = usize::try_from(listed.size_bytes).unwrap_or(usize::MAX);
    if expected_len > crate::step_artifacts::ARTIFACT_PAYLOAD_BYTES_MAX {
        return Err(tonic::Status::invalid_argument("the artifact exceeds the payload limit"));
    }
    let mut request = tonic::Request::new(crate::proto::GetUpstreamArtifactRequest {
        job_id,
        lease_id,
        artifact_uuid: listed.public_id.clone(),
    });
    request.set_timeout(ARTIFACT_UPLOAD_TIMEOUT);
    let mut stream = client.clone().get_upstream_artifact(request).await?.into_inner();
    let first = stream.message().await?.and_then(|frame| frame.payload);
    if !matches!(
        first,
        Some(crate::proto::get_upstream_artifact_response::Payload::Artifact(ref artifact))
            if artifact == listed
    ) {
        return Err(tonic::Status::data_loss("the stream must start with the listed artifact"));
    }
    let mut payload = Vec::with_capacity(expected_len);
    while let Some(frame) = stream.message().await? {
        let Some(crate::proto::get_upstream_artifact_response::Payload::Chunk(chunk)) =
            frame.payload
        else {
            return Err(tonic::Status::data_loss("expected an artifact chunk"));
        };
        if chunk.is_empty() || chunk.len() > expected_len - payload.len() {
            return Err(tonic::Status::data_loss("the chunks do not fit the artifact size"));
        }
        payload.extend_from_slice(&chunk);
    }
    if payload.len() != expected_len {
        return Err(tonic::Status::data_loss("the artifact was truncated"));
    }
    let (payload, digest) = tokio::task::spawn_blocking(move || {
        let digest = sha2::Sha256::digest(&payload);
        (payload, digest)
    })
    .await
    .map_err(|error| tonic::Status::internal(format!("hashing artifact failed: {error}")))?;
    if digest.as_slice() != listed.sha256.as_slice() {
        return Err(tonic::Status::data_loss("the artifact failed its SHA-256 check"));
    }
    Ok(payload)
}

#[derive(Clone)]
struct ListedStepArtifact {
    artifact: crate::proto::UpstreamJobArtifact,
    metadata: crate::step_artifacts::StepArtifactMetadata,
}

struct PlannedStepArtifactDownload<'a> {
    rule: &'a crate::config::ArtifactDownloadSpec,
    listed: ListedStepArtifact,
}

async fn list_step_artifacts(
    client: &crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    from: &crate::config::StepName,
) -> Result<Vec<ListedStepArtifact>, String> {
    list_upstream_step_artifacts(client, job_id, lease_id, from)
        .await
        .map_err(|status| format!("Could not list artifacts from step `{from}`: {status}."))?
        .into_iter()
        .map(|artifact| {
            match crate::step_artifacts::StepArtifactMetadata::parse(&artifact.metadata_json) {
                Ok(metadata) => Ok(ListedStepArtifact { artifact, metadata }),
                Err(error) => Err(format!("Artifact `{}`: {error}.", artifact.relative_path)),
            }
        })
        .collect()
}

async fn plan_step_artifact_downloads<'a>(
    client: &crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    rules: &'a [crate::config::ArtifactDownloadSpec],
) -> Result<Vec<PlannedStepArtifactDownload<'a>>, String> {
    let mut listed_by_step = std::collections::HashMap::new();
    let mut planned = Vec::new();
    for rule in rules {
        let from = &rule.from;
        let listed = match listed_by_step.entry(from) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(list_step_artifacts(client, job_id, lease_id, from).await?)
            },
        };
        let planned_before = planned.len();
        for listed in listed.iter() {
            let artifact_name = listed.metadata.artifact_name.as_deref();
            if rule.name.as_ref().is_none_or(|name| artifact_name == Some(name.as_str())) {
                planned.push(PlannedStepArtifactDownload { rule, listed: listed.clone() });
            }
        }
        if planned.len() == planned_before {
            return Err(match rule.name.as_ref() {
                Some(name) => {
                    format!("Required upstream artifact `{name}` from step `{from}` was not found.")
                },
                None => format!("Required upstream artifacts from step `{from}` were not found."),
            });
        }
    }
    Ok(planned)
}

async fn download_step_artifacts(
    client: &crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    workspace: &std::path::Path,
    rules: &[crate::config::ArtifactDownloadSpec],
    logs: &crate::upload::Sender,
) -> Result<(), String> {
    let mut remaining =
        plan_step_artifact_downloads(client, job_id, lease_id, rules).await?.into_iter();
    let mut in_flight =
        std::collections::VecDeque::with_capacity(STEP_ARTIFACT_TRANSFER_CONCURRENCY);
    loop {
        while in_flight.len() < STEP_ARTIFACT_TRANSFER_CONCURRENCY
            && let Some(planned) = remaining.next()
        {
            let client = client.clone();
            let artifact = planned.listed.artifact.clone();
            let download = tokio::spawn(
                async move {
                    download_upstream_step_artifact(&client, job_id, lease_id, &artifact).await
                }
                .in_current_span(),
            );
            in_flight.push_back((planned, tokio_util::task::AbortOnDropHandle::new(download)));
        }
        let Some((PlannedStepArtifactDownload { rule, listed }, download)) = in_flight.pop_front()
        else {
            return Ok(());
        };
        let from = &rule.from;
        let path = &listed.artifact.relative_path;
        let payload = download
            .await
            .map_err(|error| format!("Downloading artifact `{path}` failed: {error}."))?
            .map_err(|status| format!("Could not download artifact `{path}`: {status}."))?;
        let size_bytes = payload.len();
        let root = workspace.to_path_buf();
        let target = rule.path.clone();
        let content = listed.metadata.content;
        let extracted = tokio::task::spawn_blocking(move || {
            crate::step_artifacts::extract_downloaded_artifact(
                &root,
                target.as_ref().map(crate::config::ArtifactTargetPath::as_str),
                &content,
                &payload,
            )
        })
        .await
        .map_err(|error| format!("Extracting artifact `{path}` failed: {error}."))?
        .map_err(|error| format!("Could not extract artifact `{path}`: {error}."))?;
        logs.system(&format!(
            "downloaded artifact `{path}` from step `{from}` ({size_bytes} bytes, \
             {extracted} file(s))"
        ))
        .await;
    }
}

async fn upload_step_artifacts(
    client: &crate::agent::Client,
    job: &crate::proto::Job,
    lease_id: i64,
    workspace: &std::path::Path,
    step_name: &str,
    rules: Vec<crate::config::ArtifactUploadSpec>,
    logs: &crate::upload::Sender,
) -> Result<(), String> {
    let root = workspace.to_path_buf();
    let planned = tokio::task::spawn_blocking(move || {
        crate::step_artifacts::plan_step_artifacts(&root, &rules)
    })
    .await
    .map_err(|error| format!("Step artifact collection failed: {error}."))?
    .map_err(|error| format!("Step artifact collection failed: {error}."))?;
    if planned.is_empty() {
        logs.system(&format!("no files matched artifact rules for step `{step_name}`")).await;
    }
    let mut remaining = planned.into_iter();
    let mut in_flight = tokio::task::JoinSet::new();
    loop {
        while in_flight.len() < STEP_ARTIFACT_TRANSFER_CONCURRENCY
            && let Some(artifact) = remaining.next()
        {
            let relative_path = artifact.relative_path(job.attempt);
            let root = workspace.to_path_buf();
            let step = step_name.to_owned();
            let prepared = tokio::task::spawn_blocking(move || {
                crate::step_artifacts::prepare_step_artifact(&root, &step, artifact)
            })
            .await
            .map_err(|error| format!("Preparing artifact `{relative_path}` failed: {error}."))?
            .map_err(|error| format!("Could not prepare artifact `{relative_path}`: {error}."))?;
            let size_bytes = u64::try_from(prepared.payload.len())
                .unwrap_or_else(|_| unreachable!("bounded payload fits in u64"));
            let metadata = crate::proto::UploadJobArtifactMetadata {
                job_id: job.id,
                lease_id,
                kind: Some(crate::proto::ArtifactKindInput {
                    kind: Some(crate::proto::artifact_kind_input::Kind::StepArtifact(())),
                }),
                relative_path: relative_path.clone(),
                size_bytes,
                sha256: prepared.sha256.to_vec(),
                metadata_json: serde_json::json!(prepared.metadata).to_string(),
                has_payload: true,
            };
            let client = client.clone();
            in_flight.spawn(
                async move {
                    let payload = Some(prepared.payload.as_slice());
                    match upload_job_artifact(
                        &client,
                        metadata,
                        payload,
                        STEP_ARTIFACT_ATTEMPT_TIMEOUT,
                    )
                    .await
                    {
                        Ok(_) => Ok((relative_path, size_bytes)),
                        Err(status) => {
                            Err(format!("Could not upload artifact `{relative_path}`: {status}."))
                        },
                    }
                }
                .in_current_span(),
            );
        }
        let Some(uploaded) = in_flight.join_next().await else {
            return Ok(());
        };
        let (relative_path, size_bytes) =
            uploaded.map_err(|error| format!("Uploading a step artifact failed: {error}."))??;
        logs.system(&format!("uploaded step artifact `{relative_path}` ({size_bytes} bytes)"))
            .await;
    }
}

fn step_artifact_rules_for(
    ending: &Ending,
    uploads: &[crate::config::ArtifactUploadSpec],
) -> Vec<crate::config::ArtifactUploadSpec> {
    let succeeded = match ending {
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(_)) => true,
        Ending::Complete(
            crate::proto::complete_job_request::Outcome::Failed(_)
            | crate::proto::complete_job_request::Outcome::TimedOut(_)
            | crate::proto::complete_job_request::Outcome::Crashed(_),
        ) => false,
        _ => return Vec::new(),
    };
    uploads
        .iter()
        .filter(|rule| match rule.when {
            crate::config::StepWhenStatus::OnSuccess => succeeded,
            crate::config::StepWhenStatus::OnFailure => !succeeded,
            crate::config::StepWhenStatus::Always => true,
        })
        .cloned()
        .collect()
}

async fn finish_step_artifacts(
    upload: impl Future<Output = Result<(), String>>,
    ending: Ending,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Ending {
    let uploaded = tokio::select! {
        biased;
        cause = stopper.wait_past_deadline() => Err(Ending::Abandon(cause)),
        uploaded = tokio::time::timeout(STEP_ARTIFACTS_UPLOAD_TIMEOUT, upload) => match uploaded {
            Ok(Ok(())) => Ok(()),
            Ok(Err(reason)) => Err(failed(None, reason)),
            Err(_) => Err(failed(
                None,
                format!(
                    "Stopped uploading step artifacts after {}.",
                    elapsed_text(STEP_ARTIFACTS_UPLOAD_TIMEOUT)
                ),
            )),
        },
    };
    let Err(upload_ending) = uploaded else {
        return ending;
    };
    if let Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(ref failure)) =
        upload_ending
        && let Some(reason) = failure.summary_markdown.as_deref()
    {
        logs.system(reason).await;
    }
    let step_succeeded = matches!(
        ending,
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(_))
    );
    if step_succeeded { upload_ending } else { ending }
}

fn is_trusted_with_secrets(run: &crate::proto::Run) -> bool {
    run.pr_number.is_none()
        && match run.trigger_event() {
            crate::proto::RunTriggerEvent::Push
            | crate::proto::RunTriggerEvent::Manual
            | crate::proto::RunTriggerEvent::Schedule
            | crate::proto::RunTriggerEvent::Idle => true,
            crate::proto::RunTriggerEvent::PullRequest
            | crate::proto::RunTriggerEvent::Unspecified => false,
        }
}

fn resolve_step_secrets(
    step_name: &crate::config::StepName,
    names: &[crate::config::SecretName],
    run: &crate::proto::Run,
    sent: &[crate::proto::ResolvedSecret],
) -> Result<Vec<(crate::config::SecretName, crate::secrets::SecretValue)>, String> {
    let trusted = is_trusted_with_secrets(run);
    names
        .iter()
        .map(|name| {
            if !trusted {
                return Err(format!(
                    "Step `{step_name}` needs secret `{name}`, which a pull request run never gets."
                ));
            }
            let Some(secret) = sent.iter().find(|secret| secret.name == name.as_str()) else {
                return Err(format!(
                    "Step `{step_name}` needs secret `{name}`, which the project does not have for \
                     `{}`.",
                    run.ref_name
                ));
            };
            match std::str::from_utf8(&secret.value) {
                Ok(value) if !value.contains('\0') => {
                    Ok((name.clone(), crate::secrets::SecretValue::new(value)))
                },
                _ => Err(format!(
                    "Step `{step_name}` needs secret `{name}`, whose value is not text that an \
                     environment variable can hold."
                )),
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
enum StepPurpose<'a> {
    Run { lease_id: i64, secrets: &'a [crate::proto::ResolvedSecret] },
    Prepare,
}

impl StepPurpose<'_> {
    const fn lease_id(self) -> Option<i64> {
        match self {
            Self::Run { lease_id, .. } => Some(lease_id),
            Self::Prepare => None,
        }
    }

    const fn runs_alone(self) -> &'static str {
        match self {
            Self::Run { .. } => {
                "a step with secrets runs alone; waiting for this worker's other jobs to end"
            },
            Self::Prepare => {
                "a prepare command runs alone; waiting for this worker's other jobs to end"
            },
        }
    }
}

async fn check_out_alone(
    context: &crate::agent::Context,
    purpose: StepPurpose<'_>,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    base_sha: Option<&str>,
    scratch: &std::path::Path,
    source: &std::path::Path,
    env: &[(String, String)],
    turn: &mut crate::local_work::Turn,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<(), Ending> {
    logs.system(purpose.runs_alone()).await;
    tokio::select! {
        biased;
        cause = stopper.wait_past_deadline() => {
            return Err(stopped(cause, stopper.limit()));
        },
        alone = turn.go_alone() => alone.map_err(|error| {
            infra_failed(format!("Could not keep the step's secrets from other jobs: {error}."))
        })?,
    }
    stopper.restart_limit(context.options.job_timeout);
    remove_scratch(scratch.to_path_buf()).await;
    prepare_scratch(scratch)?;
    let shared = run_checkout(context, run, project, base_sha, source, env, None);
    let private = Checkout {
        url: shared.mirror.dir.to_string_lossy().into_owned(),
        mirror: MirrorCheckout { dir: scratch.join("mirror.git"), lock: std::sync::Arc::default() },
        ..shared
    };
    check_out(&private, logs, stopper).await.map_or(Ok(()), Err)
}

async fn prefetch_flake_inputs(
    context: &crate::agent::Context,
    job_id: i64,
    lease_id: i64,
    source: &std::path::Path,
    scratch: &std::path::Path,
    base_env: &[(String, String)],
    cache_dir: &std::path::Path,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<(), crate::process::StopCause> {
    assert!(cache_dir.starts_with(scratch));
    let inputs = match crate::flake_inputs::read_lock(source).await {
        Ok(inputs) => inputs,
        Err(error) => {
            logs.system(&format!("did not fetch flake inputs ahead of the step: {error}")).await;
            return Ok(());
        },
    };
    if inputs.is_empty() {
        return Ok(());
    }
    let mut env = base_env.to_vec();
    env.retain(|(key, _)| key != "XDG_CACHE_HOME");
    env.push(("XDG_CACHE_HOME".to_owned(), cache_dir.to_string_lossy().into_owned()));
    let prefetch = crate::flake_inputs::Prefetch {
        nars: crate::flake_inputs::GarimpoNars { client: &context.client, job_id, lease_id },
        nix_binary: &context.options.nix_binary,
        source,
        scratch,
        env: &env,
        stage_timeout: crate::flake_inputs::STAGE_TIMEOUT,
        shutdown: &context.shutdown,
    };
    prefetch.run(&inputs, logs, stopper).await.map(drop)
}

async fn execute_step(
    context: &crate::agent::Context,
    purpose: StepPurpose<'_>,
    runtime_env: &crate::secrets::WorkerRuntimeEnv,
    clone_token: Option<crate::secrets::SecretValue>,
    masker: &std::sync::Arc<crate::secrets::SecretMasker>,
    job: &crate::proto::Job,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    scratch: &std::path::Path,
    turn: &mut crate::local_work::Turn,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Ending, ExecutionStats) {
    let oom_kills = watch_oom_kills();
    let mut stats = ExecutionStats::default();
    let lease_id = purpose.lease_id();
    let target = match StepJobTarget::parse(&job.spec_json) {
        Ok(target) => target,
        Err(reason) => return (failed(None, reason), stats),
    };
    if !is_commit(&run.head_sha) {
        return (failed(None, format!("`{}` is not a full commit SHA.", run.head_sha)), stats);
    }
    let run_context = match run_context_from_proto(run) {
        Ok(run_context) => run_context,
        Err(reason) => return (failed(None, reason), stats),
    };
    let base_sha = match run.base_sha.as_deref() {
        Some(base) if is_commit(base) => Some(base),
        Some(base) => {
            return (failed(None, format!("`{base}` is not a valid base commit SHA.")), stats);
        },
        None => None,
    };
    let secrets = match (&target, purpose) {
        (StepJobTarget::CiTomlStep { name, secrets }, StepPurpose::Run { secrets: sent, .. }) => {
            match resolve_step_secrets(name, secrets, run, sent) {
                Ok(resolved) => resolved,
                Err(reason) => return (failed(None, reason), stats),
            }
        },
        (StepJobTarget::CiTomlStep { .. }, StepPurpose::Prepare)
        | (StepJobTarget::Command(_) | StepJobTarget::DefaultCommand, _) => Vec::new(),
    };
    let alone = matches!(purpose, StepPurpose::Prepare) || !secrets.is_empty();
    if !masker.is_empty() {
        logs.mask_with(std::sync::Arc::clone(masker));
    }
    let cache_dir = if alone {
        scratch.join("cache")
    } else {
        context.options.state_dir.join(crate::agent::CACHE_DIR)
    };
    if let Err(ending) = prepare_scratch(scratch) {
        return (ending, stats);
    }

    let base_env = job_env(runtime_env, &context.options.state_dir, scratch);
    let source = scratch.join("src");
    let (fetched, checkout_elapsed) = checkout_repo(
        context,
        clone_token,
        run,
        project,
        base_sha,
        &source,
        &base_env,
        logs,
        stopper,
    )
    .await;
    stats.checkout_duration = Some(checkout_elapsed);
    if let Some(ending) = fetched {
        return (ending, stats);
    }
    if alone
        && let Err(ending) = check_out_alone(
            context, purpose, run, project, base_sha, scratch, &source, &base_env, turn, logs,
            stopper,
        )
        .await
    {
        return (ending, stats);
    }
    if let Some(lease_id) = lease_id
        && !secrets.is_empty()
        && let Err(cause) = prefetch_flake_inputs(
            context, job.id, lease_id, &source, scratch, &base_env, &cache_dir, logs, stopper,
        )
        .await
    {
        return (stopped(cause, stopper.limit()), stats);
    }
    let mut summary_workspace = match crate::step_summary::StepSummaryWorkspace::prepare(scratch) {
        Ok(workspace) => workspace,
        Err(error) => {
            return (
                infra_failed(format!("Could not prepare step summary directory: {error}.")),
                stats,
            );
        },
    };

    let flake = if run.root_flake_has_x86_64_linux_checks.is_some()
        || matches!(target, StepJobTarget::CiTomlStep { .. })
    {
        FlakeObservation::Unknown
    } else {
        match root_flake_is_file(&source).await {
            Some(true) => plan_flake_probe(context, run, project),
            Some(false) => FlakeObservation::Known(false),
            None => FlakeObservation::Unknown,
        }
    };
    let builtin_context_env = build_step_context_env(&run_context, run, job, project);
    let mut may_run_again = secrets.is_empty();
    let may_replace_worker =
        matches!(purpose, StepPurpose::Run { .. }) && context.options.is_deploy_worker();
    let (argv, step_env, command_label, artifact_rules, junit_reports) = match target {
        StepJobTarget::CiTomlStep { name: step_name, secrets: planned_secrets } => {
            let step_name = step_name.as_str();
            let host_system = context.host.nix_system();
            let config = match load_ci_config(&source, project, host_system) {
                Ok(
                    crate::config::ConfigLoadOutcome::FromFile(config)
                    | crate::config::ConfigLoadOutcome::ZeroConfigFlake(config),
                ) => config,
                Ok(crate::config::ConfigLoadOutcome::NoConfig) => {
                    return (
                        failed(
                            None,
                            format!("ci.toml not found while loading step `{step_name}`."),
                        ),
                        stats,
                    );
                },
                Err(error) => {
                    return (
                        failed(None, format!("Could not load ci.toml for `{step_name}`: {error}.")),
                        stats,
                    );
                },
            };
            let Some(step_cfg) = config.steps.iter().find(|item| item.name.as_str() == step_name)
            else {
                return (failed(None, format!("Step `{step_name}` not found in ci.toml.")), stats);
            };
            if let Some(required_arch) = step_cfg.arch
                && !required_arch.matches(host_system)
            {
                return (
                    failed(
                        None,
                        format!(
                            "Step `{step_name}` requires `{}` but worker host is \
                                 `{host_system}`.",
                            required_arch.as_str()
                        ),
                    ),
                    stats,
                );
            }
            if step_cfg.secrets != planned_secrets {
                return (
                    failed(
                        None,
                        format!(
                            "Step `{step_name}` names other secrets in ci.toml than this run \
                                 was planned with. Start a new run."
                        ),
                    ),
                    stats,
                );
            }
            let preparing = step_cfg.preparing();
            let (step_cfg, label) = match (purpose, &step_cfg.prepare, &preparing) {
                (StepPurpose::Run { .. }, ..) => (step_cfg, format!("step {step_name}")),
                (StepPurpose::Prepare, Some(command), Some(preparing)) => {
                    (preparing, command.to_string())
                },
                (StepPurpose::Prepare, ..) => {
                    let reason = format!(
                        "Step `{step_name}` has no `{}` in ci.toml.",
                        crate::config::PREPARE_ENV_KEY
                    );
                    return (failed(None, reason), stats);
                },
            };
            let is_container = matches!(step_cfg.sandbox, crate::config::SandboxMode::Container(_));
            let replaces_worker =
                may_replace_worker.then(|| summary_workspace.replaces_worker_env_var(is_container));
            if is_container {
                let rendered = source.display().to_string();
                if rendered.contains(':') || rendered.contains('\0') {
                    return (
                        failed(
                            None,
                            format!(
                                "Workspace path `{rendered}` cannot be mounted into container."
                            ),
                        ),
                        stats,
                    );
                }
            }
            stopper.tighten_limit(step_cfg.timeout.as_duration());
            may_run_again &=
                matches!(purpose, StepPurpose::Prepare) || step_cfg.safe_to_retry != Some(false);

            let resolved_inputs = if run_context.event
                == crate::config::TriggerEvent::WorkflowDispatch
            {
                match project_config::resolve_dispatch_inputs(&config.inputs, &run_context.inputs) {
                    Ok(resolved) => resolved,
                    Err(error) => {
                        return (
                            failed(
                                None,
                                format!("Invalid dispatch inputs for `{step_name}`: {error}."),
                            ),
                            stats,
                        );
                    },
                }
            } else {
                std::collections::BTreeMap::new()
            };

            let secret_keys: std::collections::BTreeSet<String> =
                secrets.iter().map(|(name, _)| name.as_str().to_owned()).collect();
            let mut forwarded_env_keys = step_forwarded_env_keys(
                step_cfg,
                &resolved_inputs,
                &secret_keys,
                &secrets,
                base_sha,
                &builtin_context_env,
            );
            crate::step::extend_forwarded_env_keys(
                &mut forwarded_env_keys,
                replaces_worker.iter().map(|(key, _)| *key),
            );
            let summary_mount = if is_container {
                match summary_workspace.container_mount_arg() {
                    Ok(mount) => Some(mount),
                    Err(path) => {
                        return (
                            failed(
                                None,
                                format!(
                                    "Step summary path `{path}` cannot be mounted into \
                                         container."
                                ),
                            ),
                            stats,
                        );
                    },
                }
            } else {
                None
            };
            let mut step_exec =
                crate::step::StepExecutorConfig::new(host_system, runtime_env.clone());
            step_exec.nix_binary.clone_from(&context.options.nix_binary);
            let invocation = crate::step::build_step_invocation_with_summary(
                step_cfg,
                &source,
                &step_exec,
                &forwarded_env_keys,
                summary_mount.as_deref(),
            );
            let include_nix_vars = !is_container;
            let step_secrets: Vec<_> =
                secrets.iter().map(|(name, value)| (name.clone(), value)).collect();
            let mut scrubbed = crate::secrets::ScrubbedEnv::build(
                &step_exec.runtime_env,
                &scratch.join("home"),
                &scratch.join("tmp"),
                &step_cfg.env,
                &step_secrets,
                include_nix_vars,
            );
            scrubbed.insert_dispatch_inputs(&resolved_inputs, &secret_keys);
            if matches!(step_cfg.sandbox, crate::config::SandboxMode::ReadOnly) {
                scrubbed.set_worker_var("GARIMPO_SANDBOX", "read_only".to_owned());
            }
            if !is_container {
                scrubbed.set_worker_var("XDG_CACHE_HOME", cache_dir.to_string_lossy().into_owned());
            }
            if let Some(base) = base_sha {
                scrubbed.set_worker_var(BASE_SHA_ENV_KEY, base.to_owned());
            }
            for (key, value) in builtin_context_env {
                scrubbed.set_worker_var(key, value);
            }
            for (key, value) in
                summary_workspace.env_vars(is_container).into_iter().chain(replaces_worker)
            {
                scrubbed.set_worker_var(key, value);
            }
            let env: Vec<(String, String)> =
                scrubbed.vars().iter().map(|(key, value)| (key.clone(), value.clone())).collect();
            let mut argv = Vec::with_capacity(1 + invocation.args.len());
            argv.push(invocation.program);
            argv.extend(invocation.args);
            let artifact_rules =
                if step_cfg.artifacts.is_empty() && step_cfg.download_artifacts.is_empty() {
                    None
                } else {
                    Some(StepArtifactRules {
                        step_name: step_name.to_owned(),
                        uploads: step_cfg.artifacts.clone(),
                        downloads: step_cfg.download_artifacts.clone(),
                    })
                };
            (argv, env, label, artifact_rules, step_cfg.junit_reports.clone())
        },
        StepJobTarget::Command(argv) => {
            let mut env = base_env;
            if let Some(base) = base_sha {
                env.push((BASE_SHA_ENV_KEY.to_owned(), base.to_owned()));
            }
            env.extend(builtin_context_env.into_iter().map(|(key, value)| (key.to_owned(), value)));
            env.extend(
                summary_workspace
                    .env_vars(false)
                    .into_iter()
                    .map(|(key, value)| (key.to_owned(), value)),
            );
            let label = argv.join(" ");
            (argv, env, label, None, Vec::new())
        },
        StepJobTarget::DefaultCommand => {
            let argv = context.options.command.clone();
            let mut env = base_env;
            if let Some(base) = base_sha {
                env.push((BASE_SHA_ENV_KEY.to_owned(), base.to_owned()));
            }
            env.extend(builtin_context_env.into_iter().map(|(key, value)| (key.to_owned(), value)));
            env.extend(
                summary_workspace
                    .env_vars(false)
                    .into_iter()
                    .map(|(key, value)| (key.to_owned(), value)),
            );
            let label = argv.join(" ");
            (argv, env, label, None, Vec::new())
        },
    };

    if let (Some(lease_id), Some(rules)) = (lease_id, &artifact_rules)
        && !rules.downloads.is_empty()
    {
        let downloaded = tokio::select! {
            biased;
            cause = stopper.wait() => return (stopped(cause, stopper.limit()), stats),
            downloaded = download_step_artifacts(
                &context.client,
                job.id,
                lease_id,
                &source,
                &rules.downloads,
                logs,
            ) => downloaded,
        };
        if let Err(reason) = downloaded {
            logs.system(&reason).await;
            return (failed(None, reason), stats);
        }
    }

    logs.system(&format!("running `{command_label}`")).await;
    let started = tokio::time::Instant::now();
    let step = crate::process::Step {
        argv: &argv,
        cwd: &source,
        env: &step_env,
        stdout: crate::upload::Stream::Stdout,
        stderr: crate::upload::Stream::Stderr,
        masker,
    };
    let MeasuredRun { end, resources: measured, network_summary } = run_with_network_retries(
        &step,
        &command_label,
        may_run_again,
        || crate::resources::MeasureTarget::ProcessTree,
        || {
            summary_workspace = crate::step_summary::StepSummaryWorkspace::prepare(scratch)?;
            Ok(())
        },
        logs,
        stopper,
    )
    .await;
    let build_elapsed = started.elapsed();
    if may_replace_worker && summary_workspace.step_replaces_worker() {
        let reason = context.gate.wait_for_replacement(&project.slug, &job.name);
        context.request_heartbeat();
        logs.system(&reason).await;
    }
    if !matches!(end, crate::process::StepEnd::SpawnFailed(_)) {
        stats.build_duration = Some(build_elapsed);
        stats.resources = measured;
    }
    let collected_summary =
        if lease_id.is_some() && matches!(end, crate::process::StepEnd::Exited { .. }) {
            let workspace = summary_workspace.clone();
            let masker_clone = std::sync::Arc::clone(masker);
            match tokio::task::spawn_blocking(move || workspace.collect(&masker_clone)).await {
                Ok(collected) => Some(collected),
                Err(error) => {
                    logs.system(&format!("annotations: collection failed: {error}")).await;
                    None
                },
            }
        } else {
            None
        };
    if let (Some(lease_id), Some(collected)) = (lease_id, &collected_summary) {
        let annotations = collected.all_annotations_for_upload();
        if !annotations.is_empty() {
            let upload = upload_step_annotations(context, job, lease_id, &annotations, logs);
            if tokio::time::timeout(ANNOTATIONS_UPLOAD_TIMEOUT, upload).await.is_err() {
                let seconds = ANNOTATIONS_UPLOAD_TIMEOUT.as_secs();
                logs.system(&format!("annotations: stopped uploading after {seconds}s")).await;
            }
        }
    }
    if let Some(lease_id) = lease_id
        && !junit_reports.is_empty()
        && matches!(end, crate::process::StepEnd::Exited { .. })
    {
        let upload =
            upload_step_junit_reports(context, job, lease_id, &source, junit_reports, logs);
        if tokio::time::timeout(JUNIT_UPLOAD_TIMEOUT, upload).await.is_err() {
            let seconds = JUNIT_UPLOAD_TIMEOUT.as_secs();
            logs.system(&format!("junit: stopped uploading reports after {seconds}s")).await;
        }
    }
    let elapsed = elapsed_text(build_elapsed);
    let mut ending = match end {
        crate::process::StepEnd::Exited { status, stdout_tail, stderr_tail, .. }
            if status.success() =>
        {
            stats.summary_json =
                annotations_summary_json_from_tails(&stdout_tail, &stderr_tail, step.masker);
            exited(status, &command_label, &elapsed)
        },
        crate::process::StepEnd::Exited { status, stdout_tail, stderr_tail, .. } => {
            stats.summary_json =
                annotations_summary_json_from_tails(&stdout_tail, &stderr_tail, step.masker);
            match find_nix_daemon_failure(context, oom_kills, &stderr_tail).await {
                Some(failure) => nix_daemon_failed(&failure, &command_label, &elapsed),
                None => network_summary
                    .map_or_else(|| exited(status, &command_label, &elapsed), network_failed),
            }
        },
        crate::process::StepEnd::SpawnFailed(error) => {
            failed(None, format!("Could not start `{command_label}`: {error}."))
        },
        crate::process::StepEnd::WaitFailed(error) => {
            failed(None, format!("Lost track of `{command_label}`: {error}."))
        },
        crate::process::StepEnd::Stopped(cause) => stopped(cause, stopper.limit()),
    };
    if let Some(collected) = &collected_summary
        && !collected.is_empty()
    {
        apply_step_summary_to_ending(&mut ending, collected, masker);
    }
    if let (Some(lease_id), Some(rules)) = (lease_id, &artifact_rules) {
        let uploads = step_artifact_rules_for(&ending, &rules.uploads);
        if !uploads.is_empty() {
            let upload = upload_step_artifacts(
                &context.client,
                job,
                lease_id,
                &source,
                &rules.step_name,
                uploads,
                logs,
            );
            ending = finish_step_artifacts(upload, ending, logs, stopper).await;
        }
    }
    if matches!(
        ending,
        Ending::Complete(
            crate::proto::complete_job_request::Outcome::Succeeded(_)
                | crate::proto::complete_job_request::Outcome::Failed(_)
        )
    ) {
        stats.flake = flake;
    }
    let mut env = step_env;
    env.retain(|(key, _)| !secrets.iter().any(|(name, _)| name.as_str() == key));
    stats.executed = Some(ExecutedCommand { argv, cwd: source, env });
    (ending, stats)
}

fn whole_tail_lines(tail: &[u8]) -> &[u8] {
    if tail.len() < crate::process::STDERR_TAIL_BYTES_MAX {
        return tail;
    }
    tail.iter().position(|&byte| byte == b'\n').map_or(&[], |newline| &tail[newline + 1..])
}

fn annotations_summary_json_from_tails(
    stdout_tail: &[u8],
    stderr_tail: &[u8],
    masker: &crate::secrets::SecretMasker,
) -> Option<String> {
    let stdout_lines = whole_tail_lines(stdout_tail);
    let stderr_lines = whole_tail_lines(stderr_tail);
    let mut combined = String::with_capacity(stdout_lines.len() + stderr_lines.len() + 1);
    combined.push_str(&String::from_utf8_lossy(stdout_lines));
    if !combined.is_empty() && !combined.ends_with('\n') {
        combined.push('\n');
    }
    combined.push_str(&String::from_utf8_lossy(stderr_lines));
    let annotations = crate::annotations::extract_annotations(&combined, masker);
    crate::annotations::build_annotations_summary_json(&annotations)
}

async fn upload_step_annotations(
    context: &crate::agent::Context,
    job: &crate::proto::Job,
    lease_id: i64,
    annotations: &[crate::step_summary::CollectedAnnotation],
    logs: &crate::upload::Sender,
) {
    assert_ne!(annotations.len(), 0);
    assert!(annotations.len() <= crate::step_summary::ANNOTATION_FILES_MAX);
    let mut batch: Vec<crate::proto::RunAnnotationInput> = Vec::new();
    let mut batch_bytes = 0usize;
    for item in annotations {
        assert_ne!(item.context, "");
        assert!(item.context.len() <= crate::step_summary::ANNOTATION_CONTEXT_MAX_LEN);
        assert_ne!(item.markdown, "");
        assert!(item.markdown.len() <= crate::step_summary::ANNOTATION_MAX_BYTES);
        let item_bytes = item.context.len() + item.markdown.len() + 64;
        if !batch.is_empty() && batch_bytes.saturating_add(item_bytes) > ANNOTATIONS_BATCH_BYTES_MAX
        {
            send_annotations_batch(context, job, lease_id, std::mem::take(&mut batch), logs).await;
            batch_bytes = 0;
        }
        batch.push(crate::proto::RunAnnotationInput {
            context: item.context.clone(),
            style: item.style.to_proto(),
            markdown: item.markdown.clone(),
        });
        batch_bytes = batch_bytes.saturating_add(item_bytes);
    }
    if !batch.is_empty() {
        send_annotations_batch(context, job, lease_id, batch, logs).await;
    }
}

async fn send_annotations_batch(
    context: &crate::agent::Context,
    job: &crate::proto::Job,
    lease_id: i64,
    annotations: Vec<crate::proto::RunAnnotationInput>,
    logs: &crate::upload::Sender,
) {
    assert_ne!(annotations.len(), 0);
    assert!(annotations.len() <= crate::step_summary::ANNOTATION_FILES_MAX);
    let count = annotations.len();
    let request =
        crate::proto::UpsertRunAnnotationsRequest { job_id: job.id, lease_id, annotations };
    if let Err(error) = context.client.clone().upsert_run_annotations(request).await {
        logs.system(&format!("annotations: failed to upload {count} annotation(s): {error}")).await;
    }
}

fn apply_step_summary_to_ending(
    ending: &mut Ending,
    collected: &crate::step_summary::CollectedStepSummary,
    masker: &crate::secrets::SecretMasker,
) {
    assert!(!collected.is_empty());
    let summary_slot = match ending {
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::InfraFailed(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(
            crate::proto::complete_job_request::Outcome::Cancelled(_)
            | crate::proto::complete_job_request::Outcome::Crashed(_)
            | crate::proto::complete_job_request::Outcome::Incomplete(_),
        )
        | Ending::CrashUploadFailed(_)
        | Ending::RequeueNoNixRoots
        | Ending::RequeueNeedsBuildSlot
        | Ending::Abandon(_) => return,
    };
    let base = summary_slot.as_deref().unwrap_or("");
    let distilled = crate::step_summary::distill_check_run_summary(
        base,
        collected.custom_summary.as_deref(),
        &collected.annotations,
        masker,
    );
    if !distilled.is_empty() {
        *summary_slot = Some(distilled);
    }
}

fn build_job_secret_masker(
    secrets: &[crate::proto::ResolvedSecret],
    clone_token: Option<&crate::secrets::SecretValue>,
) -> Result<std::sync::Arc<crate::secrets::SecretMasker>, crate::secrets::SecretMaskerError> {
    let mut values: Vec<crate::secrets::SecretValue> = Vec::new();
    if let Some(token) = clone_token {
        values.push(token.clone());
    }
    for secret in secrets {
        if let Ok(text) = std::str::from_utf8(&secret.value)
            && !text.is_empty()
        {
            values.push(crate::secrets::SecretValue::new(text.to_owned()));
        }
    }
    crate::secrets::SecretMasker::from_secrets(values.iter()).map(std::sync::Arc::new)
}

async fn upload_step_junit_reports(
    context: &crate::agent::Context,
    job: &crate::proto::Job,
    lease_id: i64,
    workspace_root: &std::path::Path,
    patterns: Vec<crate::config::JunitReportPattern>,
    logs: &crate::upload::Sender,
) {
    let root = workspace_root.to_path_buf();
    let collected =
        tokio::task::spawn_blocking(move || crate::junit::collect_junit_files(&root, &patterns))
            .await;
    let collection = match collected {
        Ok(collection) => collection,
        Err(error) => {
            logs.system(&format!("junit: report collection failed: {error}")).await;
            return;
        },
    };
    for warning in &collection.warnings {
        logs.system(&format!("junit: {warning}")).await;
    }
    let masker = logs.masker();
    for file in &collection.files {
        let bytes = masker.mask_bytes(&file.bytes);
        if bytes.len() > artifacts::junit::JUNIT_XML_BYTES_MAX {
            logs.system(&format!("junit: `{}` is too large once masked", file.relative_path)).await;
            continue;
        }
        let metadata_json = serde_json::json!({
            "source_path": file.relative_path,
        })
        .to_string();
        let upload = crate::proto::UploadJobArtifactMetadata {
            job_id: job.id,
            lease_id,
            kind: Some(crate::proto::ArtifactKindInput {
                kind: Some(crate::proto::artifact_kind_input::Kind::JunitReport(())),
            }),
            relative_path: format!("junit/attempt-{}/{}", job.attempt, file.relative_path),
            size_bytes: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            sha256: sha2::Sha256::digest(&bytes).to_vec(),
            metadata_json,
            has_payload: true,
        };
        if let Err(error) =
            upload_job_artifact(&context.client, upload, Some(&bytes), ARTIFACT_UPLOAD_TIMEOUT)
                .await
        {
            logs.system(&format!("junit: failed to upload `{}`: {error}", file.relative_path))
                .await;
        }
    }
}

async fn read_probe_output(stdout: tokio::process::ChildStdout) -> Option<bool> {
    use tokio::io::AsyncReadExt as _;

    let mut bytes = Vec::with_capacity(usize::from(FLAKE_PROBE_OUTPUT_MAX_BYTES) + 1);
    let read =
        stdout.take(u64::from(FLAKE_PROBE_OUTPUT_MAX_BYTES) + 1).read_to_end(&mut bytes).await;
    match read {
        Ok(count) if count <= usize::from(FLAKE_PROBE_OUTPUT_MAX_BYTES) => {
            serde_json::from_slice(&bytes).ok()
        },
        Ok(_) => None,
        Err(error) => {
            tracing::debug!(%error, "could not read the flake probe result");
            None
        },
    }
}

async fn probe_root_flake_x86_64_linux_checks_with_binary(
    mirror: &std::path::Path,
    head_sha: &str,
    env: &crate::secrets::ScrubbedEnv,
    shutdown: &tokio_util::sync::CancellationToken,
    nix_binary: &str,
) -> Option<crate::agent::FlakeProbeResult> {
    use std::os::unix::ffi::OsStrExt as _;

    assert!(mirror.is_absolute());
    assert!(is_commit(head_sha));
    let mut reference = String::from("git+file://");
    for &byte in mirror.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            reference.push(char::from(byte));
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            reference.push('%');
            reference.push(char::from(HEX[usize::from(byte >> 4)]));
            reference.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    reference.push_str("?rev=");
    reference.push_str(head_sha);
    reference.push_str("#.");
    let deadline = tokio::time::Instant::now() + FLAKE_PROBE_TIMEOUT;
    let evaluate = |lock_flag: &'static str| {
        let mut command = tokio::process::Command::new(nix_binary);
        env.apply_to_tokio_command(&mut command);
        command
            .args([
                "eval",
                "--extra-experimental-features",
                "nix-command flakes",
                "--json",
                lock_flag,
                &reference,
                "--apply",
                FLAKE_CHECKS_PROBE_EXPR,
            ])
            .current_dir(mirror);
        run_flake_probe(command, shutdown, deadline)
    };
    match evaluate("--no-update-lock-file").await {
        Ok(value) => Some(crate::agent::FlakeProbeResult::Locked(value)),
        Err(FlakeProbeFailure::Evaluation) => evaluate("--no-write-lock-file")
            .await
            .ok()
            .map(crate::agent::FlakeProbeResult::Unlocked),
        Err(FlakeProbeFailure::Unavailable) => None,
    }
}

enum FlakeProbeFailure {
    Evaluation,
    Unavailable,
}

async fn run_flake_probe(
    mut command: tokio::process::Command,
    shutdown: &tokio_util::sync::CancellationToken,
    deadline: tokio::time::Instant,
) -> Result<bool, FlakeProbeFailure> {
    if shutdown.is_cancelled() || tokio::time::Instant::now() >= deadline {
        return Err(FlakeProbeFailure::Unavailable);
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .kill_on_drop(true);
    let mut child = match crate::local_work::TrackedChild::spawn(&mut command) {
        Ok(child) => child,
        Err(error) => {
            tracing::debug!(%error, "could not spawn nix for flake probe");
            return Err(FlakeProbeFailure::Unavailable);
        },
    };
    let group =
        child.id().and_then(|id| i32::try_from(id).ok()).and_then(rustix::process::Pid::from_raw);
    let Some(stdout) = child.stdout.take() else {
        unreachable!("the probe pipes stdout");
    };
    let result = {
        let run_probe = async {
            let (observed, status) = tokio::join!(read_probe_output(stdout), child.wait());
            match status {
                Ok(exit) if exit.success() => observed.ok_or(FlakeProbeFailure::Unavailable),
                Ok(_) => Err(FlakeProbeFailure::Evaluation),
                Err(error) => {
                    tracing::debug!(%error, "waiting for root flake probe process failed");
                    Err(FlakeProbeFailure::Unavailable)
                },
            }
        };
        tokio::select! {
            biased;
            () = shutdown.cancelled() => {
                tracing::debug!("root flake checks.x86_64-linux probe stopped on shutdown");
                Err(FlakeProbeFailure::Unavailable)
            },
            () = tokio::time::sleep_until(deadline) => {
                tracing::debug!("root flake checks.x86_64-linux probe timed out");
                Err(FlakeProbeFailure::Unavailable)
            },
            result = run_probe => result,
        }
    };
    if let Some(group) = group {
        crate::process::signal_group(group, rustix::process::Signal::KILL);
    }
    if let Err(error) = child.wait().await {
        tracing::warn!(%error, "could not reap the flake probe");
    }
    result
}

fn substituter_config(
    assignment: &crate::proto::LeasedJobAssignment,
    cache_origin: Option<&crate::machines::CacheOrigin>,
) -> Option<String> {
    use base64::Engine as _;
    let cache = assignment.cache_substituter.as_ref()?;
    let name = assignment.project.as_ref()?.cache_name.as_deref()?;
    let (key_name, key) = cache.public_key.split_once(':')?;
    let uri = cache.url.parse::<tonic::codegen::http::Uri>().ok()?;
    let authority = uri.authority()?;
    if !is_valid_server_name(name, CACHE_NAME_BYTES_MAX)
        || key_name != name
        || key.len() != 44
        || base64::engine::general_purpose::STANDARD.decode(key).ok()?.len() != 32
        || !matches!(uri.scheme_str(), Some("http" | "https"))
        || authority.as_str().contains('@')
        || authority.host().is_empty()
        || (authority.as_str() != authority.host() && !matches!(authority.port_u16(), Some(1..)))
        || uri.path() != format!("/cache/{name}")
        || uri.query().is_some()
        || cache.url.contains(['#', ' ', '\n', '\r', '\t'])
    {
        return None;
    }
    let primary_url = crate::machines::reachable_url(&cache.url, cache_origin)?;
    let machines = crate::machines::served(&assignment.cache_machines, cache, cache_origin);
    let mut urls = vec![primary_url.as_str()];
    let mut keys = vec![cache.public_key.as_str()];
    for machine in &machines {
        urls.push(machine.url.as_str());
        keys.push(machine.public_key);
    }
    Some(format!(
        "extra-substituters = {}\nextra-trusted-public-keys = {}\nrequire-sigs = true\n\
         narinfo-cache-negative-ttl = 0\nnarinfo-cache-positive-ttl = 0",
        urls.join(" "),
        keys.join(" ")
    ))
}

#[cfg(test)]
async fn execute(
    context: &crate::agent::Context,
    assignment: &crate::proto::LeasedJobAssignment,
    clone_token: Option<crate::secrets::SecretValue>,
    job: &crate::proto::Job,
    scratch: &std::path::Path,
    turn: &mut crate::local_work::Turn,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Ending, ExecutionStats) {
    execute_in_mode(
        context,
        assignment,
        clone_token,
        job,
        scratch,
        BuildSlotMode::BuildSlot,
        turn,
        logs,
        stopper,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "job dispatch passes assignment, scratch, slot mode, turn, logs, and stopper"
)]
async fn execute_in_mode(
    context: &crate::agent::Context,
    assignment: &crate::proto::LeasedJobAssignment,
    clone_token: Option<crate::secrets::SecretValue>,
    job: &crate::proto::Job,
    scratch: &std::path::Path,
    mode: BuildSlotMode,
    turn: &mut crate::local_work::Turn,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Ending, ExecutionStats) {
    let (Some(run), Some(project)) = (assignment.run.as_ref(), assignment.project.as_ref()) else {
        return (
            failed(
                None,
                "garimpo leased this job without its run or project; is it older than this \
                 garimpo-worker?"
                    .to_owned(),
            ),
            ExecutionStats::default(),
        );
    };
    logs.system(&format!(
        "garimpo-worker {} on {}: job {} `{}` of run {}, attempt {}/{}, {} {} at {}",
        crate::VERSION,
        context.options.name,
        job.id,
        job.name,
        run.id,
        job.attempt,
        job.max_attempts,
        project.slug,
        run.ref_name,
        run.head_sha
    ))
    .await;
    let assigned_cores_max = crate::options::BUDGET_CORES_MILLICORES_MAX / 1_000;
    let server_cores = (!context.options.is_deploy_worker())
        .then_some(assignment.assigned_cores)
        .flatten()
        .and_then(|raw| std::num::NonZeroU32::new(raw.min(assigned_cores_max)));
    let assigned_cores = if context.options.is_deploy_worker() {
        None
    } else {
        effective_nix_cores(context.options.nix_cores, server_cores)
    };
    let cache_origin = context.options.cache_url.as_ref();
    let substituters = if context.options.is_deploy_worker() {
        None
    } else {
        substituter_config(assignment, cache_origin)
    };
    let downloads_from_cache = substituters.is_some();
    let mut runtime_env = context.runtime_env.clone();
    runtime_env.nix_config = if context.options.is_deploy_worker() {
        Some(DEPLOY_NIX_CONFIG.to_owned())
    } else {
        append_nix_config_limits(substituters, assigned_cores, context.options.nix_max_jobs)
    };
    if downloads_from_cache && let Some(cache) = &assignment.cache_substituter {
        let machines: Vec<String> =
            crate::machines::served(&assignment.cache_machines, cache, cache_origin)
                .into_iter()
                .map(|machine| format!("`{}`", machine.name))
                .collect();
        if !machines.is_empty() {
            logs.system(&format!(
                "this job may download Nix builds that these machines made, instead of building \
                 them: {}",
                machines.join(", ")
            ))
            .await;
        }
    }
    match crate::proto::JobKind::try_from(job.kind) {
        Ok(crate::proto::JobKind::NixEval) => {
            execute_nix_eval(
                context,
                &runtime_env,
                assignment.lease_id,
                clone_token,
                job,
                run,
                project,
                scratch,
                logs,
                stopper,
            )
            .await
        },
        Ok(crate::proto::JobKind::NixBuild) => {
            execute_nix_build(
                context,
                &runtime_env,
                clone_token,
                job,
                run,
                project,
                scratch,
                mode,
                assigned_cores,
                logs,
                stopper,
            )
            .await
        },
        Ok(crate::proto::JobKind::Step) => {
            let secrets = &assignment.secrets;
            let Ok(masker) = build_job_secret_masker(secrets, clone_token.as_ref()) else {
                return (
                    infra_failed("Could not initialize secret masking.".to_owned()),
                    ExecutionStats::default(),
                );
            };
            execute_step(
                context,
                StepPurpose::Run { lease_id: assignment.lease_id, secrets },
                &runtime_env,
                clone_token,
                &masker,
                job,
                run,
                project,
                scratch,
                turn,
                logs,
                stopper,
            )
            .await
        },
        Ok(crate::proto::JobKind::Fuzz | crate::proto::JobKind::Mutation) => {
            execute_batch(
                context,
                assignment.lease_id,
                clone_token,
                job,
                run,
                project,
                scratch,
                turn,
                logs,
                stopper,
            )
            .await
        },
        Ok(crate::proto::JobKind::Unspecified) | Err(_) => {
            (failed(None, format!("Unknown job kind {}.", job.kind)), ExecutionStats::default())
        },
    }
}

#[cfg(test)]
fn ending_line(ending: &Ending) -> String {
    ending_line_with_gate(ending, None)
}

fn ending_line_with_gate(ending: &Ending, gate_reason: Option<&str>) -> String {
    match ending {
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(input)) => {
            format!("succeeded: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(input)) => {
            format!("failed: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Cancelled(input)) => {
            format!("cancelled: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(input)) => {
            format!("timed out: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::InfraFailed(input))
        | Ending::CrashUploadFailed(input) => {
            format!(
                "infrastructure failure: {}",
                input.summary_markdown.as_deref().unwrap_or_default()
            )
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Incomplete(input)) => {
            format!("incomplete: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Crashed(input)) => {
            format!("crashed: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::RequeueNoNixRoots => {
            "no Nix root slot free; releasing lease back to queue".to_owned()
        },
        Ending::RequeueNeedsBuildSlot => {
            "cannot realize in cached lane; requeuing for a build slot".to_owned()
        },
        Ending::Abandon(crate::process::StopCause::Shutdown) => {
            "stopped (Shutdown); releasing lease back to queue".to_owned()
        },
        Ending::Abandon(crate::process::StopCause::GateVetoed) => match gate_reason {
            Some(reason) => {
                format!("stopped (availability gate: {reason}); releasing lease back to queue")
            },
            None => "stopped (availability gate); releasing lease back to queue".to_owned(),
        },
        Ending::Abandon(cause) => format!("stopped ({cause:?}); not reporting an outcome"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompleteRetryAction {
    RetryWithoutStats,
    RetryAfterBackoff(std::time::Duration),
    Stop,
}

const fn report_backoff(attempt: u32) -> std::time::Duration {
    assert!(attempt >= 1, "attempt counter must be 1-based");
    let delay = REPORT_BACKOFF.saturating_mul(attempt);
    if delay.as_nanos() < REPORT_BACKOFF_MAX.as_nanos() { delay } else { REPORT_BACKOFF_MAX }
}

const fn report_backoff_total() -> std::time::Duration {
    let mut total = std::time::Duration::ZERO;
    let mut attempt = 1_u32;
    while attempt < REPORT_ATTEMPTS {
        total = total.saturating_add(report_backoff(attempt));
        attempt += 1;
    }
    total
}

fn report_retry_delay(attempt: u32, elapsed: std::time::Duration) -> Option<std::time::Duration> {
    assert!(attempt <= REPORT_ATTEMPTS, "attempt counter must stay within REPORT_ATTEMPTS");
    let delay = report_backoff(attempt);
    (attempt < REPORT_ATTEMPTS && elapsed + delay <= REPORT_WINDOW).then_some(delay)
}

fn complete_retry_action(
    status: &tonic::Status,
    has_stats: bool,
    attempt: u32,
    elapsed: std::time::Duration,
) -> CompleteRetryAction {
    match status.code() {
        tonic::Code::InvalidArgument if has_stats => CompleteRetryAction::RetryWithoutStats,
        tonic::Code::FailedPrecondition
        | tonic::Code::InvalidArgument
        | tonic::Code::Unauthenticated
        | tonic::Code::PermissionDenied
        | tonic::Code::Unimplemented => CompleteRetryAction::Stop,
        _ => match report_retry_delay(attempt, elapsed) {
            Some(delay) => CompleteRetryAction::RetryAfterBackoff(delay),
            None => CompleteRetryAction::Stop,
        },
    }
}

type CompleteResult = Result<crate::proto::CompleteJobResponse, tonic::Status>;
type FlakeReportResult = Result<crate::proto::ReportRunFlakeChecksResponse, tonic::Status>;
type ReleaseResult = Result<crate::proto::ReleaseLeaseResponse, tonic::Status>;

trait JobBackend: Clone + Send + Sync + 'static {
    fn start_lease(
        &self,
        job_id: i64,
        lease_id: i64,
        ttl: std::time::Duration,
        shutdown: &tokio_util::sync::CancellationToken,
    ) -> impl std::future::Future<Output = Result<(), crate::process::StopCause>> + Send;

    fn start_logs(
        &self,
        job_id: i64,
        lease_id: i64,
        delivery: crate::upload::Delivery,
    ) -> (crate::upload::Sender, tokio::task::JoinHandle<crate::upload::Uploaded>);

    fn start_lease_keeper(
        &self,
        job_id: i64,
        lease_id: i64,
        ttl: std::time::Duration,
    ) -> tokio::task::JoinHandle<crate::process::StopCause>;

    fn send_complete_job(
        &self,
        request: crate::proto::CompleteJobRequest,
    ) -> impl std::future::Future<Output = CompleteResult> + Send;

    fn send_report_run_flake_checks(
        &self,
        request: crate::proto::ReportRunFlakeChecksRequest,
    ) -> impl std::future::Future<Output = FlakeReportResult> + Send;

    fn send_release_lease(
        &self,
        request: crate::proto::ReleaseLeaseRequest,
    ) -> impl std::future::Future<Output = ReleaseResult> + Send;
}

impl JobBackend for crate::agent::Client {
    async fn start_lease(
        &self,
        job_id: i64,
        lease_id: i64,
        ttl: std::time::Duration,
        shutdown: &tokio_util::sync::CancellationToken,
    ) -> Result<(), crate::process::StopCause> {
        let mut client = self.clone();
        start_lease(
            async move |request| client.renew_lease(request).await,
            job_id,
            lease_id,
            ttl,
            shutdown,
        )
        .await
    }

    fn start_logs(
        &self,
        job_id: i64,
        lease_id: i64,
        delivery: crate::upload::Delivery,
    ) -> (crate::upload::Sender, tokio::task::JoinHandle<crate::upload::Uploaded>) {
        crate::upload::start(self.clone(), job_id, lease_id, delivery)
    }

    fn start_lease_keeper(
        &self,
        job_id: i64,
        lease_id: i64,
        ttl: std::time::Duration,
    ) -> tokio::task::JoinHandle<crate::process::StopCause> {
        let mut client = self.clone();
        tokio::spawn(
            keep_lease(
                async move |request| client.renew_lease(request).await,
                job_id,
                lease_id,
                ttl,
            )
            .instrument(tracing::Span::current()),
        )
    }

    async fn send_complete_job(
        &self,
        request: crate::proto::CompleteJobRequest,
    ) -> Result<crate::proto::CompleteJobResponse, tonic::Status> {
        let mut request = tonic::Request::new(request);
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        self.clone().complete_job(request).await.map(tonic::Response::into_inner)
    }

    async fn send_report_run_flake_checks(
        &self,
        request: crate::proto::ReportRunFlakeChecksRequest,
    ) -> Result<crate::proto::ReportRunFlakeChecksResponse, tonic::Status> {
        let mut request = tonic::Request::new(request);
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        self.clone().report_run_flake_checks(request).await.map(tonic::Response::into_inner)
    }

    async fn send_release_lease(
        &self,
        request: crate::proto::ReleaseLeaseRequest,
    ) -> Result<crate::proto::ReleaseLeaseResponse, tonic::Status> {
        let mut request = tonic::Request::new(request);
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        self.clone().release_lease(request).await.map(tonic::Response::into_inner)
    }
}

async fn complete<B: JobBackend>(
    backend: &B,
    job_id: i64,
    lease_id: i64,
    outcome: crate::proto::complete_job_request::Outcome,
    execution_stats: Option<crate::proto::JobExecutionStats>,
    summary_json: Option<String>,
) -> bool {
    let mut message = crate::proto::CompleteJobRequest {
        job_id,
        lease_id,
        outcome: Some(outcome),
        stats: execution_stats,
        summary_json,
    };
    let started = tokio::time::Instant::now();
    let mut attempt: u32 = 1;
    let mut stripped_stats = false;
    for _ in 0..COMPLETE_RPC_STEPS_MAX {
        assert!(attempt <= REPORT_ATTEMPTS);
        match backend.send_complete_job(message.clone()).await {
            Ok(response) => {
                tracing::info!(
                    job_state = response.job.map(|job| job.state),
                    run_state = response.run.map(|run| run.state),
                    "reported the job's outcome"
                );
                return true;
            },
            Err(status) => match complete_retry_action(
                &status,
                message.stats.is_some(),
                attempt,
                started.elapsed(),
            ) {
                CompleteRetryAction::RetryWithoutStats => {
                    assert!(!stripped_stats, "stats can only be stripped once");
                    tracing::warn!(
                        %status,
                        "garimpo rejected job execution stats; retrying completion without stats"
                    );
                    message.stats = None;
                    stripped_stats = true;
                },
                CompleteRetryAction::RetryAfterBackoff(delay) => {
                    tracing::warn!(attempt, %status, "reporting the job's outcome failed");
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                },
                CompleteRetryAction::Stop => {
                    if status.code() == tonic::Code::FailedPrecondition {
                        tracing::warn!(%status, "garimpo refused the outcome: the lease is gone");
                    } else if status.code() == tonic::Code::InvalidArgument {
                        tracing::error!(%status, "garimpo rejected the job's outcome as invalid");
                    } else {
                        tracing::warn!(attempt, %status, "reporting the job's outcome failed");
                        tracing::error!(
                            "gave up reporting the job's outcome; its lease will expire into \
                             worker_lost"
                        );
                    }
                    return false;
                },
            },
        }
    }
    unreachable!("complete loop terminates within COMPLETE_RPC_STEPS_MAX iterations");
}

async fn report_flake_checks<B: JobBackend>(
    backend: &B,
    shutdown: &tokio_util::sync::CancellationToken,
    job_id: i64,
    lease_id: i64,
    observed: bool,
) {
    let request = crate::proto::ReportRunFlakeChecksRequest {
        job_id,
        lease_id,
        root_flake_has_x86_64_linux_checks: Some(observed),
    };
    for attempt in 1..=FLAKE_REPORT_ATTEMPTS {
        let response = tokio::select! {
            biased;
            () = shutdown.cancelled() => return,
            result = backend.send_report_run_flake_checks(request) => result,
        };
        match response {
            Ok(response) => {
                tracing::debug!(
                    job_id,
                    lease_id,
                    observed,
                    updated = response.updated,
                    "reported async run flake checks probe result"
                );
                return;
            },
            Err(status)
                if matches!(
                    status.code(),
                    tonic::Code::InvalidArgument
                        | tonic::Code::FailedPrecondition
                        | tonic::Code::Unimplemented
                        | tonic::Code::PermissionDenied
                        | tonic::Code::Unauthenticated
                ) =>
            {
                tracing::warn!(
                    job_id, lease_id, %status, "garimpo rejected the flake checks report"
                );
                return;
            },
            Err(status) if attempt < FLAKE_REPORT_ATTEMPTS => {
                tracing::warn!(
                    job_id, lease_id,
                    attempt,
                    %status,
                    "reporting async run flake checks failed; retrying"
                );
                tokio::select! {
                    () = shutdown.cancelled() => return,
                    () = tokio::time::sleep(FLAKE_REPORT_BACKOFF * attempt) => {},
                }
            },
            Err(status) => {
                tracing::warn!(
                    job_id, lease_id,
                    attempt,
                    %status,
                    "gave up reporting async run flake checks"
                );
                return;
            },
        }
    }
}

async fn observe_flake_checks(
    context: &crate::agent::Context,
    key: &crate::agent::FlakeChecksKey,
    scratch: &std::path::Path,
) -> Option<bool> {
    match context.flake_checks.try_begin_probe(key) {
        crate::agent::FlakeProbeClaim::Cached(value) => Some(value),
        crate::agent::FlakeProbeClaim::InFlight(mut result) => {
            tokio::select! {
                () = context.shutdown.cancelled() => None,
                changed = result.changed() => changed.ok().and_then(|()| *result.borrow()),
            }
        },
        crate::agent::FlakeProbeClaim::StartProbe(guard) => {
            let permit = tokio::select! {
                biased;
                () = context.shutdown.cancelled() => return None,
                acquired = context.flake_probe_permits.acquire() => acquired.ok()?,
            };
            let turn = tokio::select! {
                biased;
                () = context.shutdown.cancelled() => return None,
                turn = context.local_work.share() => turn,
            };
            let mirror = context.git_cache_dir.join(format!("{}.git", key.mirror_key.as_str()));
            let probe_home = scratch.join("flake-probe");
            if let Err(error) = tokio::fs::create_dir(&probe_home).await {
                tracing::warn!(%error, "could not create a clean home for the flake probe");
                return None;
            }
            let mut env = crate::secrets::ScrubbedEnv::build(
                &context.runtime_env,
                &probe_home,
                &probe_home,
                &std::collections::BTreeMap::new(),
                &[],
                true,
            );
            env.set_worker_var(
                "XDG_CACHE_HOME",
                context.options.state_dir.join(crate::agent::CACHE_DIR).display().to_string(),
            );
            let observed = probe_root_flake_x86_64_linux_checks_with_binary(
                &mirror,
                &key.head_sha,
                &env,
                &context.shutdown,
                &context.options.nix_binary,
            )
            .await;
            drop(turn);
            drop(permit);
            guard.finish(observed);
            observed.map(crate::agent::FlakeProbeResult::value)
        },
    }
}

async fn remove_scratch(scratch: std::path::PathBuf) {
    match tokio::task::spawn_blocking(move || crate::agent::remove_tree(&scratch)).await {
        Ok(Ok(_)) => {},
        Ok(Err(error)) => {
            tracing::warn!(%error, "could not remove the scratch dir");
        },
        Err(error) => {
            tracing::warn!(%error, "the scratch dir cleanup task failed");
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReleaseRetryAction {
    RetryAfterBackoff(std::time::Duration),
    Stop,
}

fn release_retry_action(
    status: &tonic::Status,
    attempt: u32,
    elapsed: std::time::Duration,
) -> ReleaseRetryAction {
    match status.code() {
        tonic::Code::FailedPrecondition
        | tonic::Code::InvalidArgument
        | tonic::Code::Unauthenticated
        | tonic::Code::PermissionDenied
        | tonic::Code::Unimplemented => ReleaseRetryAction::Stop,
        _ => match report_retry_delay(attempt, elapsed) {
            Some(delay) => ReleaseRetryAction::RetryAfterBackoff(delay),
            None => ReleaseRetryAction::Stop,
        },
    }
}

fn resolve_ending_for_shutdown(ending: Ending, shutdown_cancelled: bool) -> Ending {
    if !shutdown_cancelled {
        return ending;
    }
    match ending {
        Ending::Complete(
            crate::proto::complete_job_request::Outcome::Failed(_)
            | crate::proto::complete_job_request::Outcome::InfraFailed(_),
        ) => Ending::Abandon(crate::process::StopCause::Shutdown),
        other => other,
    }
}

fn resolve_ending_for_gate(ending: Ending, gate_cancelled: bool) -> Ending {
    if !gate_cancelled {
        return ending;
    }
    match ending {
        Ending::Complete(
            crate::proto::complete_job_request::Outcome::Failed(_)
            | crate::proto::complete_job_request::Outcome::InfraFailed(_),
        ) => Ending::Abandon(crate::process::StopCause::GateVetoed),
        other => other,
    }
}

fn with_log_tail(mut ending: Ending, logs: &crate::upload::Sender) -> Ending {
    if let Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(input)) =
        &mut ending
    {
        let mut summary = input.summary_markdown.take().unwrap_or_default();
        summary.push('\n');
        let tail = logs.last_lines();
        input.summary_markdown =
            Some(crate::secrets::finalize_check_run_summary(summary, Some(&tail), &logs.masker()));
    }
    ending
}

fn mask_ending(mut ending: Ending, masker: &crate::secrets::SecretMasker) -> Ending {
    if masker.is_empty() {
        return ending;
    }
    let summary = match &mut ending {
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Cancelled(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::InfraFailed(input))
        | Ending::CrashUploadFailed(input) => &mut input.summary_markdown,
        Ending::Complete(crate::proto::complete_job_request::Outcome::Crashed(input)) => {
            &mut input.summary_markdown
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Incomplete(input)) => {
            &mut input.summary_markdown
        },
        Ending::RequeueNoNixRoots | Ending::RequeueNeedsBuildSlot | Ending::Abandon(_) => {
            return ending;
        },
    };
    if let Some(text) = summary {
        *text = crate::secrets::sanitize_check_run_summary(
            text,
            masker,
            crate::secrets::CHECK_RUN_MAX_BYTES,
        );
    }
    ending
}

#[must_use]
pub fn deploy_refusal(assignment: &crate::proto::LeasedJobAssignment) -> Option<&'static str> {
    let (Some(job), Some(run)) = (&assignment.job, &assignment.run) else {
        return Some("the lease names no job or no run");
    };
    if job.kind() != crate::proto::JobKind::Step {
        return Some("the job is not a step");
    }
    match StepJobTarget::parse(&job.spec_json) {
        Ok(StepJobTarget::CiTomlStep { secrets, .. }) if !secrets.is_empty() => {},
        _ => return Some("the job is not a ci.toml step that declares secrets"),
    }
    let deployed_ref =
        run.ref_name.starts_with("refs/heads/") || run.ref_name.starts_with("refs/tags/");
    if !is_trusted_with_secrets(run) || !deployed_ref {
        return Some("the job's run may not receive project secrets");
    }
    None
}

struct AcceptedPrepare {
    job: crate::proto::Job,
    run: crate::proto::Run,
    project: crate::proto::Project,
    clone_token: Option<crate::secrets::SecretValue>,
}

fn accept_prepare(
    job_id: i64,
    prepare: crate::proto::GetPrepareResponse,
) -> Result<AcceptedPrepare, &'static str> {
    let crate::proto::GetPrepareResponse { job, run, project, clone_token } = prepare;
    let clone_token = clone_token.map(crate::secrets::SecretValue::new);
    let (Some(job), Some(run), Some(project)) = (job, run, project) else {
        return Err("the answer names no job, no run or no project");
    };
    if job.id != job_id {
        return Err("the answer is about another job");
    }
    if job.kind() != crate::proto::JobKind::Step {
        return Err("the job is not a step");
    }
    match StepJobTarget::parse(&job.spec_json) {
        Ok(StepJobTarget::CiTomlStep { secrets, .. }) if !secrets.is_empty() => {},
        _ => return Err("the job is not a ci.toml step that declares secrets"),
    }
    let pushed_to_default_branch = run.trigger_event() == crate::proto::RunTriggerEvent::Push
        && run.pr_number.is_none()
        && !project.default_branch.is_empty()
        && run.ref_name.strip_prefix("refs/heads/") == Some(&*project.default_branch);
    if job.run_id != run.id || run.project_id != project.id || !pushed_to_default_branch {
        return Err("the job's run is not a push to the project's default branch");
    }
    Ok(AcceptedPrepare { job, run, project, clone_token })
}

fn declares_prepare(spec_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(spec_json)
        .is_ok_and(|spec| spec.get(PREPARE_KEY) == Some(&serde_json::Value::Bool(true)))
}

async fn fetch_prepare(
    context: &crate::agent::Context,
    job_id: i64,
) -> Result<crate::proto::GetPrepareResponse, tonic::Status> {
    let mut tries = 1;
    loop {
        let mut request = tonic::Request::new(crate::proto::GetPrepareRequest { job_id });
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        match context.client.clone().get_prepare(request).await {
            Ok(response) => return Ok(response.into_inner()),
            Err(status)
                if status.code() != tonic::Code::NotFound && tries < PREPARE_FETCH_TRIES_MAX =>
            {
                tracing::warn!(tries, %status, "could not fetch a step to prepare; trying again");
                tries += 1;
                tokio::time::sleep(crate::agent::RETRY_AFTER).await;
            },
            Err(status) => return Err(status),
        }
    }
}

fn prepare_outcome(
    ending: Ending,
    masker: &crate::secrets::SecretMasker,
    stopped_for: Option<crate::prepare::StopReason>,
) -> crate::prepare::Outcome {
    match mask_ending(ending, masker) {
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(input)) => {
            crate::prepare::Outcome::Passed(input.summary_markdown.unwrap_or_default())
        },
        Ending::Complete(
            crate::proto::complete_job_request::Outcome::Failed(crate::proto::JobFailedInput {
                summary_markdown,
                ..
            })
            | crate::proto::complete_job_request::Outcome::TimedOut(crate::proto::JobTimedOutInput {
                summary_markdown,
            })
            | crate::proto::complete_job_request::Outcome::InfraFailed(
                crate::proto::JobInfraFailedInput { summary_markdown, .. },
            ),
        ) => crate::prepare::Outcome::Failed(summary_markdown.unwrap_or_default()),
        Ending::Abandon(cause) => crate::prepare::Outcome::Stopped(match (cause, stopped_for) {
            (crate::process::StopCause::Cancelled, Some(reason)) => reason.to_string(),
            (crate::process::StopCause::GateVetoed, _) => {
                "the worker's availability gate closed".to_owned()
            },
            (crate::process::StopCause::LeaseLost, _) => {
                crate::prepare::StopReason::NotWaiting.to_string()
            },
            (cause, _) => format!("{cause:?}"),
        }),
        other => crate::prepare::Outcome::Failed(ending_line_with_gate(&other, None)),
    }
}

async fn execute_prepare(
    context: &std::sync::Arc<crate::agent::Context>,
    job_id: i64,
    scratch: &std::path::Path,
    turn: &mut crate::local_work::Turn,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Ending {
    let fetched = tokio::select! {
        biased;
        cause = stopper.wait() => return stopped(cause, stopper.limit()),
        fetched = fetch_prepare(context, job_id) => fetched,
    };
    let prepare = match fetched {
        Ok(prepare) => prepare,
        Err(status) if status.code() == tonic::Code::NotFound => {
            return Ending::Abandon(crate::process::StopCause::LeaseLost);
        },
        Err(status) => return failed(None, format!("garimpo did not send the step: {status}.")),
    };
    let AcceptedPrepare { job, run, project, clone_token } = match accept_prepare(job_id, prepare) {
        Ok(accepted) => accepted,
        Err(reason) => {
            tracing::error!(reason, "garimpo asked for a prepare command that this worker refuses");
            return failed(None, format!("This worker refuses to prepare the step: {reason}."));
        },
    };
    let Ok(masker) = build_job_secret_masker(&[], clone_token.as_ref()) else {
        return infra_failed("Could not initialize secret masking.".to_owned());
    };
    tracing::info!(name = job.name, run_id = run.id, project = project.slug, "preparing a step");
    logs.system(&format!(
        "garimpo-worker {} on {}: preparing `{}` of run {}, {} {} at {}",
        crate::VERSION,
        context.options.name,
        job.name,
        run.id,
        project.slug,
        run.ref_name,
        run.head_sha
    ))
    .await;
    tokio::select! {
        biased;
        cause = stopper.wait() => return stopped(cause, stopper.limit()),
        () = turn.share() => {},
    }
    let mut runtime_env = context.runtime_env.clone();
    runtime_env.nix_config = Some(DEPLOY_NIX_CONFIG.to_owned());
    let (ending, _) = execute_step(
        context,
        StepPurpose::Prepare,
        &runtime_env,
        clone_token,
        &masker,
        &job,
        &run,
        &project,
        scratch,
        turn,
        logs,
        stopper,
    )
    .await;
    ending
}

pub async fn prepare(
    context: &std::sync::Arc<crate::agent::Context>,
    preparation: crate::prepare::Preparation,
) {
    let job_id = preparation.job_id();
    async {
        let started = tokio::time::Instant::now();
        let scratch = context.jobs_dir.join(format!("prepare-{job_id}"));
        let (logs, receiver) = crate::upload::channel();
        let log = tokio::spawn(crate::prepare::Log::keep(receiver));
        let stop = preparation.stop_token();
        let keeper = tokio::spawn(async move {
            stop.cancelled().await;
            crate::process::StopCause::Cancelled
        });
        let running = context.running_jobs.register(
            &context.gate.job_cancel_token(),
            job_id,
            crate::workstation::Lane::Build,
            None,
        );
        let mut stopper = crate::process::Stopper::new(
            context.shutdown.clone(),
            context.options.job_timeout,
            keeper,
        )
        .with_gate_cancel(running.cancel_token().token());
        let mut turn = context.local_work.postpone();
        let ending =
            execute_prepare(context, job_id, &scratch, &mut turn, &logs, &mut stopper).await;
        leave_alone(context, &turn).await;
        remove_scratch(scratch).await;
        drop(turn);
        let outcome = prepare_outcome(ending, &logs.masker(), preparation.stopped_for());
        drop(logs);
        tracing::info!(?outcome, "the prepare command ended");
        let log = if let Ok(Ok(log)) = tokio::time::timeout(PREPARE_LOG_WAIT, log).await {
            log
        } else {
            tracing::warn!("the prepare command's output did not end in time");
            crate::prepare::Log::default()
        };
        preparation.finish(crate::prepare::Report { outcome, ran: started.elapsed(), log });
    }
    .instrument(tracing::info_span!("prepare", job_id))
    .await;
}

async fn leave_alone(context: &crate::agent::Context, turn: &crate::local_work::Turn) {
    if turn.is_alone()
        && let Err(error) = turn.clear().await
    {
        tracing::error!(%error, "a job that ran alone left processes; stopping the worker");
        context.shutdown.cancel();
    }
}

async fn settle_prepare(
    job: &crate::proto::Job,
    job_timeout: std::time::Duration,
    active: &crate::prepare::ActiveJob,
    turn: &mut crate::local_work::Turn,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<(), Ending> {
    if active.must_wait() {
        turn.leave();
        logs.system("waiting for the prepare command that this worker runs to end").await;
    }
    let report = tokio::select! {
        biased;
        cause = stopper.wait_past_deadline() => return Err(stopped(cause, stopper.limit())),
        report = active.report() => report,
    };
    stopper.restart_limit(job_timeout);
    if let Some(report) = report {
        report.write_to(logs).await;
    } else if declares_prepare(&job.spec_json) {
        logs.system(
            "this step's prepare command did not run on this worker before the step was ready, so \
             the step builds everything itself",
        )
        .await;
    }
    tokio::select! {
        biased;
        cause = stopper.wait_past_deadline() => Err(stopped(cause, stopper.limit())),
        () = turn.share() => Ok(()),
    }
}

pub fn forget_caches(assignment: &mut crate::proto::LeasedJobAssignment) {
    assignment.cache_substituter = None;
    assignment.cache_push_name = None;
    assignment.cache_upstream_public_keys.clear();
    assignment.cache_machines.clear();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReleaseLeaseMode {
    ConsumeAttempt,
    RefundAttempt,
    DemoteToBuildSlot,
}

struct GateRelease {
    veto: crate::gate::GateVeto,
    shed: bool,
    disk_free_mib: Option<u64>,
}

fn leased_size(
    assignment: &crate::proto::LeasedJobAssignment,
) -> Option<crate::workstation::JobSize> {
    assignment.expected_size.map(|size| crate::workstation::JobSize {
        memory_mib: size.memory_mib,
        cores_millicores: size.cores_millicores,
    })
}

const fn running_lane(
    kind: crate::proto::JobKind,
    mode: BuildSlotMode,
) -> crate::workstation::Lane {
    match (kind, mode) {
        (crate::proto::JobKind::NixEval, _) => crate::workstation::Lane::Eval,
        (crate::proto::JobKind::Fuzz | crate::proto::JobKind::Mutation, _) => {
            crate::workstation::Lane::Batch
        },
        (_, BuildSlotMode::CachedOnly) => crate::workstation::Lane::CachedBuild,
        (_, BuildSlotMode::BuildSlot) => crate::workstation::Lane::Build,
    }
}

pub async fn refuse(
    context: &crate::agent::Context,
    assignment: &crate::proto::LeasedJobAssignment,
) {
    if let Some(job) = &assignment.job {
        release_lease(
            &context.client,
            job.id,
            assignment.lease_id,
            ReleaseLeaseMode::ConsumeAttempt,
            None,
        )
        .await;
    }
}

async fn release_lease<B: JobBackend>(
    backend: &B,
    job_id: i64,
    lease_id: i64,
    mode: ReleaseLeaseMode,
    gate_release: Option<GateRelease>,
) {
    assert!(job_id > 0);
    assert!(lease_id > 0);
    let (refund_attempt, require_build_slot) = match mode {
        ReleaseLeaseMode::ConsumeAttempt => (false, false),
        ReleaseLeaseMode::RefundAttempt => (true, false),
        ReleaseLeaseMode::DemoteToBuildSlot => (true, true),
    };
    let shed = gate_release.as_ref().is_some_and(|release| release.shed);
    let disk_free_mib = gate_release.as_ref().and_then(|release| release.disk_free_mib);
    let message = crate::proto::ReleaseLeaseRequest {
        job_id,
        lease_id,
        refund_attempt,
        require_build_slot,
        gate_release: gate_release.map(|release| release.veto.to_proto()),
        disk_free_mib,
        shed,
    };
    let started = tokio::time::Instant::now();
    for attempt in 1..=REPORT_ATTEMPTS {
        match backend.send_release_lease(message.clone()).await {
            Ok(response) => {
                let job_state = response.job.map(|job| job.state);
                let run_state = response.run.map(|run| run.state);
                if job_state == Some(i32::from(crate::proto::JobState::Queued)) {
                    tracing::info!(
                        job_state,
                        run_state,
                        "released the job's lease back to the queue"
                    );
                } else {
                    tracing::warn!(
                        job_state,
                        run_state,
                        "released the job's lease without requeuing"
                    );
                }
                return;
            },
            Err(status) => match release_retry_action(&status, attempt, started.elapsed()) {
                ReleaseRetryAction::RetryAfterBackoff(delay) => {
                    tracing::warn!(attempt, %status, "releasing the job's lease failed");
                    tokio::time::sleep(delay).await;
                },
                ReleaseRetryAction::Stop => {
                    match status.code() {
                        tonic::Code::FailedPrecondition => {
                            tracing::warn!(
                                %status,
                                "garimpo refused the release: the lease is gone"
                            );
                        },
                        tonic::Code::Unimplemented => {
                            tracing::warn!(
                                %status,
                                "garimpo does not support ReleaseLease; its lease will expire"
                            );
                        },
                        tonic::Code::InvalidArgument
                        | tonic::Code::Unauthenticated
                        | tonic::Code::PermissionDenied => {
                            tracing::error!(%status, "garimpo rejected ReleaseLease");
                        },
                        _ => {
                            tracing::warn!(attempt, %status, "releasing the job's lease failed");
                            tracing::error!(
                                "gave up releasing the job's lease; its lease will expire"
                            );
                        },
                    }
                    return;
                },
            },
        }
    }
    unreachable!("release loop terminates within REPORT_ATTEMPTS iterations");
}

enum Pushed {
    Outputs(ExecutedCommand),
    FlakeInputs(crate::flake_inputs::Shared),
}

impl Pushed {
    fn of(
        executed: Option<ExecutedCommand>,
        flake_inputs: Option<crate::flake_inputs::Shared>,
    ) -> Option<Self> {
        executed.map(Self::Outputs).or_else(|| flake_inputs.map(Self::FlakeInputs))
    }

    fn env(&self) -> &[(String, String)] {
        match self {
            Self::Outputs(executed) => &executed.env,
            Self::FlakeInputs(shared) => &shared.env,
        }
    }
}

fn cache_push_target(assignment: crate::proto::LeasedJobAssignment) -> Option<String> {
    let cache = assignment.cache_push_name?;
    let job = assignment.job?;
    let run = assignment.run?;
    let project = assignment.project?;
    if job.lease_id != assignment.lease_id || job.run_id != run.id || run.project_id != project.id {
        return None;
    }
    if run.trigger_event() != crate::proto::RunTriggerEvent::Push || run.pr_number.is_some() {
        return None;
    }
    if !matches!(
        job.kind(),
        crate::proto::JobKind::Step
            | crate::proto::JobKind::NixBuild
            | crate::proto::JobKind::NixEval
    ) {
        return None;
    }
    let branch = run.ref_name.strip_prefix("refs/heads/")?;
    (project.enabled
        && !branch.is_empty()
        && (branch == project.default_branch
            || assignment.cache_push_branches.iter().any(|name| name == branch))
        && is_valid_server_name(&cache, CACHE_NAME_BYTES_MAX)
        && project.cache_name.as_ref() == Some(&cache))
    .then_some(cache)
}

async fn find_built(
    context: &crate::agent::Context,
    executed: &ExecutedCommand,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<crate::cache_push::Built, String> {
    crate::cache_push::find_built(
        &executed.cwd,
        &executed.argv,
        &executed.env,
        context.host.nix_system(),
        crate::cache_push::Limits::JOB,
        shutdown,
    )
    .await
}

async fn check_origins(
    context: &crate::agent::Context,
    machines: &crate::machines::Machines,
    cache_url: Option<&str>,
    executed: &ExecutedCommand,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Option<String>, Option<crate::cache_push::Built>) {
    let shutdown = context.shutdown.child_token();
    let check = async {
        let built = find_built(context, executed, &shutdown).await?;
        let origins = crate::machines::find_origins(
            machines,
            cache_url,
            &built,
            &executed.cwd,
            &executed.env,
            &shutdown,
        )
        .await?;
        Ok::<_, String>((origins, built))
    };
    let checked = tokio::select! {
        checked = check => checked,
        cause = stopper.wait_past_deadline() => Err(format!("the job was stopped: {cause:?}")),
    };
    match checked {
        Ok((origins, built)) => {
            for line in origins.lines() {
                logs.system(&line).await;
            }
            (origins.refusal(), Some(built))
        },
        Err(error) => {
            tracing::warn!(%error, "could not check which machine built the job's outputs");
            logs.system(&format!(
                "could not check whether a machine built this job's outputs: {error}"
            ))
            .await;
            (None, None)
        },
    }
}

#[cfg(test)]
async fn run_with_backend<B: JobBackend>(
    context: &std::sync::Arc<crate::agent::Context>,
    assignment: crate::proto::LeasedJobAssignment,
    turn: crate::local_work::Turn,
    backend: B,
) -> RunOutcome {
    run_with_backend_in_mode(context, assignment, turn, BuildSlotMode::BuildSlot, backend).await
}

async fn run_with_backend_in_mode<B: JobBackend>(
    context: &std::sync::Arc<crate::agent::Context>,
    mut assignment: crate::proto::LeasedJobAssignment,
    mut turn: crate::local_work::Turn,
    mode: BuildSlotMode,
    backend: B,
) -> RunOutcome {
    let clone_token = assignment.clone_token.take().map(crate::secrets::SecretValue::new);
    let lease_id = assignment.lease_id;
    let Some(job) = assignment.job.clone() else {
        tracing::error!(lease_id, "garimpo leased a job without the job; leaving it to expire");
        return RunOutcome::Finished;
    };
    let project = assignment.project.as_ref().map(|project| project.slug.as_str());
    let span = tracing::info_span!("job", job_id = job.id, lease_id, run_id = job.run_id, project,);
    let active = context.prepares.begin_job(job.id);
    async {
        tracing::info!(name = job.name, "leased a job");
        if let Err(cause) = backend
            .start_lease(job.id, lease_id, context.options.lease_ttl, &context.shutdown)
            .await
        {
            if cause == crate::process::StopCause::Shutdown {
                tracing::info!("job stopped before starting; releasing lease back to queue");
                release_lease(&backend, job.id, lease_id, ReleaseLeaseMode::ConsumeAttempt, None)
                    .await;
            } else {
                tracing::info!(?cause, "job stopped before starting");
            }
            return RunOutcome::Finished;
        }
        let scratch = context.jobs_dir.join(format!("job-{}-lease-{lease_id}", job.id));
        let delivery = crate::upload::Delivery::of_lease(assignment.log_positions);
        let (logs, uploaded) = backend.start_logs(job.id, lease_id, delivery);
        let keeper = backend.start_lease_keeper(job.id, lease_id, context.options.lease_ttl);
        let running = context.running_jobs.register(
            &context.gate.job_cancel_token(),
            job.id,
            running_lane(job.kind(), mode),
            leased_size(&assignment),
        );
        let gate_cancel = running.cancel_token();
        let mut stopper = crate::process::Stopper::new(
            context.shutdown.clone(),
            context.options.job_timeout,
            keeper,
        )
        .with_gate_cancel(gate_cancel.token());
        let sleep_inhibit =
            SleepInhibitGuard::start(context.options.caffeinate_per_job.as_deref()).await;
        let is_batch =
            matches!(job.kind(), crate::proto::JobKind::Fuzz | crate::proto::JobKind::Mutation);
        let settled = settle_prepare(
            &job,
            context.options.job_timeout,
            &active,
            &mut turn,
            &logs,
            &mut stopper,
        )
        .await;
        let (raw_ending, exec_stats) = match settled {
            Ok(()) => {
                execute_in_mode(
                    context,
                    &assignment,
                    clone_token,
                    &job,
                    &scratch,
                    mode,
                    &mut turn,
                    &logs,
                    &mut stopper,
                )
                .await
            },
            Err(ending) => (ending, ExecutionStats::default()),
        };
        let upstream_keys =
            crate::cache_push::UpstreamKeys::parse(&assignment.cache_upstream_public_keys);
        let cache_origin = context.options.cache_url.as_ref();
        let machines = crate::machines::Machines::parse(&assignment.cache_machines, cache_origin);
        let cache_url = assignment
            .cache_substituter
            .as_ref()
            .and_then(|cache| crate::machines::reachable_url(&cache.url, cache_origin));
        let cache_push_name = cache_push_target(assignment);
        let (raw_ending, built) = match (&raw_ending, &exec_stats.executed) {
            (
                Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(_)),
                Some(executed),
            ) if !machines.is_empty() => {
                let (refusal, built) = Box::pin(check_origins(
                    context,
                    &machines,
                    cache_url.as_deref(),
                    executed,
                    &logs,
                    &mut stopper,
                ))
                .await;
                (refusal.map_or(raw_ending, |reason| failed(None, reason)), built)
            },
            _ => (raw_ending, None),
        };
        let resolved = resolve_ending_for_gate(
            resolve_ending_for_shutdown(raw_ending, context.shutdown.is_cancelled()),
            gate_cancel.is_cancelled(),
        );
        let ending = mask_ending(resolved, &logs.masker());
        let gate_veto = (ending == Ending::Abandon(crate::process::StopCause::GateVetoed))
            .then(|| gate_cancel.veto().or_else(|| context.gate.current_veto()))
            .flatten();
        let line =
            ending_line_with_gate(&ending, gate_veto.as_ref().map(|veto| veto.reason.as_str()));
        tracing::info!(ending = line, "the job ended");
        let ending = if is_batch { ending } else { with_log_tail(ending, &logs) };
        logs.system(&line).await;
        let succeeded = matches!(
            ending,
            Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(_))
        );
        if succeeded
            && !context.shutdown.is_cancelled()
            && let Some(cache_name) = cache_push_name
            && let Some(pushed) = Pushed::of(exec_stats.executed, exec_stats.flake_inputs)
        {
            let tmp_dir = scratch.join("tmp");
            let shutdown = context.shutdown.child_token();
            let mut push = Box::pin(async {
                let built = match (built, &pushed) {
                    (Some(built), _) => built,
                    (None, Pushed::Outputs(executed)) => {
                        find_built(context, executed, &shutdown).await?
                    },
                    (None, Pushed::FlakeInputs(shared)) => {
                        let nix_binary = &context.options.nix_binary;
                        crate::flake_inputs::find_shared(nix_binary, shared, &shutdown).await?
                    },
                };
                crate::cache_push::push_job_outputs(
                    crate::cache_push::Target::Job {
                        client: &context.client,
                        cache: &cache_name,
                        job_id: job.id,
                        lease_id,
                    },
                    &tmp_dir,
                    pushed.env(),
                    built,
                    upstream_keys,
                    machines,
                    &logs,
                    &shutdown,
                )
                .await
            });
            let result = tokio::select! {
                result = &mut push => result,
                cause = stopper.wait_past_deadline() => {
                    shutdown.cancel();
                    let grace = std::time::Duration::from_secs(10);
                    if tokio::time::timeout(grace, push).await.is_err() {
                        tracing::warn!("timed out stopping Nix cache upload");
                    }
                    Err(format!("upload stopped: {cause:?}"))
                }
            };
            if let Err(error) = result {
                tracing::warn!(
                    cache = cache_name,
                    %error,
                    "pushing build outputs to garimpo cache failed"
                );
            }
        }
        if turn.is_alone() {
            leave_alone(context, &turn).await;
            remove_scratch(scratch.clone()).await;
        }
        drop(turn);
        drop(logs);
        let logs_wait = match ending {
            Ending::Abandon(
                crate::process::StopCause::Shutdown | crate::process::StopCause::GateVetoed,
            ) => SHUTDOWN_LOGS_WAIT,
            Ending::CrashUploadFailed(_)
            | Ending::Complete(crate::proto::complete_job_request::Outcome::Crashed(_))
                if stopper.is_shutdown() || stopper.is_gate_vetoed() =>
            {
                SHUTDOWN_LOGS_WAIT
            },
            _ => LOGS_WAIT,
        };
        let mut uploaded = uploaded;
        let (upload_duration, log_bytes_lost) =
            match tokio::time::timeout(logs_wait, &mut uploaded).await {
                Ok(Ok(summary)) => {
                    if summary.dropped_bytes > 0 {
                        tracing::warn!(?summary, "some of the job's log did not reach garimpo");
                    }
                    (summary.duration, Some(summary.dropped_bytes))
                },
                Ok(Err(error)) => {
                    tracing::error!(%error, "the log upload task failed");
                    (None, None)
                },
                Err(_) => {
                    uploaded.abort();
                    tracing::error!("the log upload did not finish in time");
                    (None, None)
                },
            };
        let mut flake = exec_stats.flake;
        if let FlakeObservation::Probe(key) = &flake
            && let Some(value) = context.flake_checks.get(key)
        {
            flake = FlakeObservation::Known(value);
        }
        drop(exec_stats.build_roots);
        let report = |outcome| {
            let stats = crate::proto::JobExecutionStats {
                nix_builds: exec_stats.nix_builds,
                eval_cache_status: exec_stats.eval_cache_status,
                checkout_duration: exec_stats.checkout_duration.map(crate::proto_duration),
                eval_duration: exec_stats.eval_duration.map(crate::proto_duration),
                build_duration: exec_stats.build_duration.map(crate::proto_duration),
                upload_duration: upload_duration.map(crate::proto_duration),
                log_bytes_lost,
                root_flake_has_x86_64_linux_checks: match flake {
                    FlakeObservation::Known(value) => Some(value),
                    FlakeObservation::Unknown | FlakeObservation::Probe(_) => None,
                },
                resources: exec_stats
                    .resources
                    .and_then(crate::resources::MeasuredResources::to_proto),
            };
            let has_any_stat = stats.nix_builds.is_some()
                || stats.eval_cache_status.is_some()
                || stats.checkout_duration.is_some()
                || stats.eval_duration.is_some()
                || stats.build_duration.is_some()
                || stats.upload_duration.is_some()
                || stats.log_bytes_lost.is_some()
                || stats.root_flake_has_x86_64_linux_checks.is_some()
                || stats.resources.is_some();
            complete(
                &backend,
                job.id,
                lease_id,
                outcome,
                has_any_stat.then_some(stats),
                exec_stats.summary_json,
            )
        };
        let (reported, run_outcome) = match ending {
            Ending::Complete(outcome) => (report(outcome).await, RunOutcome::Finished),
            Ending::CrashUploadFailed(failure) => {
                let outcome = crate::proto::complete_job_request::Outcome::InfraFailed(failure);
                (report(outcome).await, RunOutcome::Finished)
            },
            Ending::RequeueNoNixRoots => {
                release_lease(&backend, job.id, lease_id, ReleaseLeaseMode::RefundAttempt, None)
                    .await;
                (false, RunOutcome::RequeuedNoNixRoots)
            },
            Ending::RequeueNeedsBuildSlot => {
                release_lease(
                    &backend,
                    job.id,
                    lease_id,
                    ReleaseLeaseMode::DemoteToBuildSlot,
                    None,
                )
                .await;
                (false, RunOutcome::RequeuedNeedsBuildSlot)
            },
            Ending::Abandon(crate::process::StopCause::Shutdown) => {
                release_lease(&backend, job.id, lease_id, ReleaseLeaseMode::ConsumeAttempt, None)
                    .await;
                (false, RunOutcome::Finished)
            },
            Ending::Abandon(crate::process::StopCause::GateVetoed) => {
                remove_scratch(scratch.clone()).await;
                let gate_release = gate_veto.map(|veto| {
                    let is_disk = veto.kind == crate::proto::WorkerGateKind::Disk;
                    let disk_free_mib = is_disk
                        .then(|| crate::agent::disk_free_mib(&context.options.state_dir))
                        .and_then(|measured| {
                            measured
                                .inspect_err(|error| {
                                    tracing::warn!(
                                        %error,
                                        "failed to read post-cleanup disk_free_mib for gate release"
                                    );
                                })
                                .ok()
                        });
                    GateRelease { veto, shed: gate_cancel.is_shed(), disk_free_mib }
                });
                let mode = ReleaseLeaseMode::ConsumeAttempt;
                release_lease(&backend, job.id, lease_id, mode, gate_release).await;
                (false, RunOutcome::Finished)
            },
            Ending::Abandon(_) => (false, RunOutcome::Finished),
        };
        drop(stopper);
        sleep_inhibit.stop().await;
        if let FlakeObservation::Probe(key) = flake
            && reported
            && !context.shutdown.is_cancelled()
        {
            let probe_context = std::sync::Arc::clone(context);
            let probe_scratch = scratch.clone();
            if context.flake_probes.try_spawn(
                async move {
                    let observed = observe_flake_checks(&probe_context, &key, &probe_scratch).await;
                    remove_scratch(probe_scratch).await;
                    if let Some(value) = observed {
                        report_flake_checks(
                            &backend,
                            &probe_context.shutdown,
                            job.id,
                            lease_id,
                            value,
                        )
                        .await;
                    }
                }
                .in_current_span(),
            ) {
                return run_outcome;
            }
            tracing::debug!("skipped flake probe because all background slots are occupied");
        }
        remove_scratch(scratch).await;
        run_outcome
    }
    .instrument(span)
    .await
}

pub async fn run(
    context: &std::sync::Arc<crate::agent::Context>,
    assignment: crate::proto::LeasedJobAssignment,
    turn: crate::local_work::Turn,
    mode: BuildSlotMode,
) -> RunOutcome {
    run_with_backend_in_mode(context, assignment, turn, mode, context.client.clone()).await
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt as _;

    fn summary(ending: &crate::job::Ending) -> (&'static str, Option<i32>, String) {
        match ending {
            crate::job::Ending::Complete(
                crate::proto::complete_job_request::Outcome::Succeeded(input),
            ) => ("succeeded", None, input.summary_markdown.clone().unwrap()),
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
                input,
            )) => ("failed", input.exit_code, input.summary_markdown.clone().unwrap()),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn maps_exit_statuses_to_outcomes() {
        let ok =
            crate::job::exited(std::process::ExitStatus::from_raw(0), "nix flake check -L", "3.0s");
        assert_eq!(
            summary(&ok),
            ("succeeded", None, "`nix flake check -L` passed in 3.0s.".to_owned())
        );
        let code =
            crate::job::exited(std::process::ExitStatus::from_raw(1 << 8), "false", "1m 02s");
        assert_eq!(
            summary(&code),
            ("failed", Some(1), "`false` exited with code 1 after 1m 02s.".to_owned())
        );
        let killed = crate::job::exited(std::process::ExitStatus::from_raw(9), "sleep 9", "0.5s");
        assert_eq!(
            summary(&killed),
            ("failed", None, "`sleep 9` was killed by signal 9 after 0.5s.".to_owned())
        );
    }

    #[test]
    fn step_artifact_rules_follow_the_step_outcome() {
        let rules: Vec<crate::config::ArtifactUploadSpec> = [
            crate::config::StepWhenStatus::OnSuccess,
            crate::config::StepWhenStatus::OnFailure,
            crate::config::StepWhenStatus::Always,
        ]
        .into_iter()
        .map(|when| crate::config::ArtifactUploadSpec { name: None, paths: Vec::new(), when })
        .collect();
        let selected = |ending: &crate::job::Ending| -> Vec<crate::config::StepWhenStatus> {
            crate::job::step_artifact_rules_for(ending, &rules)
                .into_iter()
                .map(|rule| rule.when)
                .collect()
        };
        let success =
            crate::job::exited(std::os::unix::process::ExitStatusExt::from_raw(0), "true", "1s");
        let timeout = std::time::Duration::from_mins(1);
        assert_eq!(
            selected(&success),
            [crate::config::StepWhenStatus::OnSuccess, crate::config::StepWhenStatus::Always,]
        );
        for failure in [
            crate::job::failed(Some(1), String::new()),
            crate::job::stopped(crate::process::StopCause::TimedOut, timeout),
        ] {
            assert_eq!(
                selected(&failure),
                [crate::config::StepWhenStatus::OnFailure, crate::config::StepWhenStatus::Always,]
            );
        }
        for ending in [
            crate::job::infra_failed(String::new()),
            crate::job::stopped(crate::process::StopCause::Cancelled, timeout),
        ] {
            assert_eq!(selected(&ending), Vec::new());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn artifact_uploads_outlive_the_step_deadline_but_not_a_cancelled_lease() {
        let (logs, _receiver) = crate::upload::channel();
        let success =
            || crate::job::exited(std::os::unix::process::ExitStatusExt::from_raw(0), "true", "1s");
        let timed_out = || {
            crate::job::stopped(
                crate::process::StopCause::TimedOut,
                std::time::Duration::from_mins(1),
            )
        };
        let expired = |keeper| {
            crate::process::Stopper::new(
                tokio_util::sync::CancellationToken::new(),
                std::time::Duration::ZERO,
                keeper,
            )
        };

        let mut stopper = expired(tokio::spawn(std::future::pending()));
        assert_eq!(stopper.wait().await, crate::process::StopCause::TimedOut);
        let slow = async {
            tokio::time::sleep(std::time::Duration::from_mins(1)).await;
            Ok(())
        };
        let kept = crate::job::finish_step_artifacts(slow, timed_out(), &logs, &mut stopper).await;
        assert_eq!(kept, timed_out());

        let hung = std::future::pending();
        let late = crate::job::finish_step_artifacts(hung, success(), &logs, &mut stopper).await;
        assert!(matches!(
            late,
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(_))
        ));

        for (ending, expected) in [
            (success(), crate::job::Ending::Abandon(crate::process::StopCause::Cancelled)),
            (timed_out(), timed_out()),
        ] {
            let keeper = tokio::spawn(async { crate::process::StopCause::Cancelled });
            let mut stopper = expired(keeper);
            let hung = std::future::pending();
            let cancelled =
                crate::job::finish_step_artifacts(hung, ending, &logs, &mut stopper).await;
            assert_eq!(cancelled, expected);
        }
    }

    #[test]
    fn abandons_on_cancel_lease_loss_and_shutdown_but_reports_a_timeout() {
        let timeout = std::time::Duration::from_mins(90);
        for cause in [
            crate::process::StopCause::Cancelled,
            crate::process::StopCause::LeaseLost,
            crate::process::StopCause::Shutdown,
        ] {
            assert_eq!(crate::job::stopped(cause, timeout), crate::job::Ending::Abandon(cause));
        }
        assert_eq!(
            crate::job::stopped(crate::process::StopCause::TimedOut, timeout),
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(
                crate::proto::JobTimedOutInput {
                    summary_markdown: Some("Stopped at the time limit of 1h 30m 00s.".to_owned()),
                }
            ))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn lease_renewal_stops_at_expiry_even_with_a_pending_request() {
        let ttl = crate::options::LEASE_TTL_MIN;
        let start = tokio::time::Instant::now();
        let cause = crate::job::keep_lease(
            async |_| {
                tokio::time::sleep(ttl).await;
                Err(tonic::Status::aborted("transaction conflict"))
            },
            1,
            1,
            ttl,
        )
        .await;
        assert_eq!(cause, crate::process::StopCause::LeaseLost);
        assert_eq!(start.elapsed(), ttl);
    }

    const SERVER_RESTART: std::time::Duration = std::time::Duration::from_secs(100);

    #[tokio::test(start_paused = true)]
    async fn a_lease_starts_and_renews_through_a_server_restart() {
        let ttl = crate::options::LEASE_TTL_DEFAULT;
        let start = tokio::time::Instant::now();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let answer = |cancel_requested| {
            if start.elapsed() < SERVER_RESTART {
                return Err(tonic::Status::unavailable("connection refused"));
            }
            Ok(tonic::Response::new(crate::proto::RenewLeaseResponse {
                lease_expires_at: None,
                cancel_requested,
            }))
        };

        let started = crate::job::start_lease(async |_| answer(false), 1, 1, ttl, &shutdown).await;
        assert_eq!(started, Ok(()));
        assert!(start.elapsed() <= SERVER_RESTART + crate::job::RENEW_EVERY_MAX);

        let start = tokio::time::Instant::now();
        let cause = crate::job::keep_lease(
            async |_| {
                if start.elapsed() < SERVER_RESTART {
                    return Err(tonic::Status::unavailable("connection refused"));
                }
                answer(true)
            },
            1,
            1,
            ttl,
        )
        .await;
        assert_eq!(cause, crate::process::StopCause::Cancelled);
        assert!(start.elapsed() <= SERVER_RESTART + crate::job::RENEW_EVERY_MAX);
    }

    #[tokio::test(start_paused = true)]
    async fn starting_a_lease_gives_up_when_the_lease_expires() {
        let ttl = crate::options::LEASE_TTL_DEFAULT;
        let start = tokio::time::Instant::now();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let started = crate::job::start_lease(
            async |_| Err(tonic::Status::unavailable("connection refused")),
            1,
            1,
            ttl,
            &shutdown,
        )
        .await;
        assert_eq!(started, Err(crate::process::StopCause::LeaseLost));
        assert_eq!(start.elapsed(), ttl);
    }

    #[tokio::test(start_paused = true)]
    async fn starting_a_lease_stops_at_expiry_even_with_a_pending_request() {
        let ttl = crate::options::LEASE_TTL_DEFAULT;
        let start = tokio::time::Instant::now();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let started =
            crate::job::start_lease(async |_| std::future::pending().await, 1, 1, ttl, &shutdown)
                .await;
        assert_eq!(started, Err(crate::process::StopCause::LeaseLost));
        assert_eq!(start.elapsed(), ttl);
    }

    #[tokio::test(start_paused = true)]
    async fn an_outcome_reaches_a_server_that_restarts_and_gives_up_within_the_window() {
        let start = tokio::time::Instant::now();
        let outcome = || {
            crate::proto::complete_job_request::Outcome::Succeeded(
                crate::proto::JobSucceededInput { summary_markdown: None },
            )
        };
        let restarting =
            MockJobBackend { down_until: Some(start + SERVER_RESTART), ..Default::default() };
        assert!(crate::job::complete(&restarting, 1, 1, outcome(), None, None).await);
        assert!(start.elapsed() <= SERVER_RESTART + crate::job::REPORT_BACKOFF_MAX);

        let start = tokio::time::Instant::now();
        let gone = MockJobBackend {
            down_until: Some(start + crate::options::LEASE_TTL_DEFAULT),
            ..Default::default()
        };
        assert!(!crate::job::complete(&gone, 1, 1, outcome(), None, None).await);
        assert!(start.elapsed() <= crate::job::REPORT_WINDOW);
    }

    #[tokio::test(start_paused = true)]
    async fn lease_renewal_recovers_from_two_conflicts_before_expiry() {
        let ttl = crate::options::LEASE_TTL_DEFAULT;
        let every = crate::job::renew_every(ttl);
        let start = tokio::time::Instant::now();
        let mut attempts = Vec::new();
        let cause = crate::job::keep_lease(
            async |request| {
                assert!(!request.get_ref().mark_running);
                attempts.push(start.elapsed());
                match attempts.len() {
                    1 | 2 => Err(tonic::Status::aborted("transaction conflict")),
                    3 if start.elapsed() >= ttl => Err(tonic::Status::failed_precondition("stale")),
                    3 | 4 => Ok(tonic::Response::new(crate::proto::RenewLeaseResponse {
                        lease_expires_at: None,
                        cancel_requested: attempts.len() == 4,
                    })),
                    _ => panic!("unexpected renewal after cancellation"),
                }
            },
            1,
            1,
            ttl,
        )
        .await;
        assert_eq!(cause, crate::process::StopCause::Cancelled);
        assert_eq!(attempts[0], every);
        assert!(attempts[2] < ttl);
        assert_eq!(attempts[3], attempts[2] + every);
    }

    #[tokio::test(start_paused = true)]
    async fn lease_renewal_backs_off_bounded_on_transient_errors_and_resets_on_success() {
        let ttl = crate::options::LEASE_TTL_DEFAULT;
        let every = crate::job::renew_every(ttl);
        let start = tokio::time::Instant::now();
        let mut attempts = Vec::new();
        let cause = crate::job::keep_lease(
            async |_| {
                attempts.push(start.elapsed());
                match attempts.len() {
                    1 => Err(tonic::Status::unavailable("connection refused")),
                    2 | 4 => Err(tonic::Status::deadline_exceeded("rpc timed out")),
                    3 => Err(tonic::Status::unavailable("host unreachable")),
                    5 => Ok(tonic::Response::new(crate::proto::RenewLeaseResponse {
                        lease_expires_at: None,
                        cancel_requested: false,
                    })),
                    6 => Err(tonic::Status::unavailable("transient blip after recovery")),
                    7 => Err(tonic::Status::failed_precondition("stale or inactive job lease")),
                    _ => panic!("unexpected renewal attempt {}", attempts.len()),
                }
            },
            1,
            1,
            ttl,
        )
        .await;
        assert_eq!(cause, crate::process::StopCause::LeaseLost);
        let intervals: Vec<std::time::Duration> =
            attempts.windows(2).map(|pair| pair[1].checked_sub(pair[0]).unwrap()).collect();
        assert_eq!(attempts[0], every);
        assert_eq!(
            intervals,
            vec![
                std::time::Duration::from_secs(1),
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(4),
                std::time::Duration::from_secs(5),
                every,
                std::time::Duration::from_secs(1),
            ]
        );
    }

    #[derive(Default)]
    struct MockRestartServerState {
        generation: std::sync::atomic::AtomicU32,
        renewals_by_generation: std::sync::Mutex<Vec<u32>>,
        log_chunks_by_generation: std::sync::Mutex<Vec<u32>>,
        stale_log_rejections: std::sync::atomic::AtomicU32,
        expired_leases: std::sync::atomic::AtomicU32,
        cancel_after_generation: std::sync::atomic::AtomicU32,
    }

    #[derive(Clone)]
    struct MockRestartRenewSvc {
        generation: u32,
        state: std::sync::Arc<MockRestartServerState>,
    }

    impl tonic::server::UnaryService<crate::proto::RenewLeaseRequest> for MockRestartRenewSvc {
        type Response = crate::proto::RenewLeaseResponse;
        type Future = std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<tonic::Response<Self::Response>, tonic::Status>,
                    > + Send,
            >,
        >;

        fn call(&mut self, _req: tonic::Request<crate::proto::RenewLeaseRequest>) -> Self::Future {
            let generation = self.generation;
            let state = std::sync::Arc::clone(&self.state);
            Box::pin(async move {
                state.renewals_by_generation.lock().unwrap().push(generation);
                let cancel_after =
                    state.cancel_after_generation.load(std::sync::atomic::Ordering::SeqCst);
                let cancel_requested = cancel_after > 0 && generation >= cancel_after;
                Ok(tonic::Response::new(crate::proto::RenewLeaseResponse {
                    lease_expires_at: None,
                    cancel_requested,
                }))
            })
        }
    }

    #[derive(Clone)]
    struct RestartLogsSvc {
        generation: u32,
        state: std::sync::Arc<MockRestartServerState>,
    }

    impl tonic::server::ClientStreamingService<crate::proto::StreamLogsRequest> for RestartLogsSvc {
        type Response = crate::proto::StreamLogsResponse;
        type Future = std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<tonic::Response<Self::Response>, tonic::Status>,
                    > + Send,
            >,
        >;

        fn call(
            &mut self,
            req: tonic::Request<tonic::Streaming<crate::proto::StreamLogsRequest>>,
        ) -> Self::Future {
            let generation = self.generation;
            let state = std::sync::Arc::clone(&self.state);
            Box::pin(async move {
                let mut stream = req.into_inner();
                let mut chunks = 0_u64;
                let mut total_bytes = 0_u32;
                while let Some(frame) = stream.message().await? {
                    chunks = chunks.saturating_add(1);
                    total_bytes = total_bytes
                        .saturating_add(u32::try_from(frame.data.len()).unwrap_or(u32::MAX));
                    state.log_chunks_by_generation.lock().unwrap().push(generation);
                }
                if state.expired_leases.load(std::sync::atomic::Ordering::SeqCst) > 0 {
                    state.stale_log_rejections.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    return Err(tonic::Status::failed_precondition("stale or inactive job lease"));
                }
                Ok(tonic::Response::new(crate::proto::StreamLogsResponse {
                    chunks_accepted: chunks,
                    last_seq: i64::try_from(chunks).ok(),
                    total_bytes,
                    truncated: false,
                }))
            })
        }
    }

    #[derive(Clone)]
    struct RestartWorkerSvc {
        generation: u32,
        state: std::sync::Arc<MockRestartServerState>,
    }

    impl tonic::server::NamedService for RestartWorkerSvc {
        const NAME: &'static str = "garimpo.v1.WorkerService";
    }

    impl tower::Service<tonic::codegen::http::Request<tonic::body::Body>> for RestartWorkerSvc {
        type Response = tonic::codegen::http::Response<tonic::body::Body>;
        type Error = std::convert::Infallible;
        type Future = std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<Self::Response, Self::Error>> + Send>,
        >;

        fn poll_ready(
            &mut self,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Result<(), Self::Error>> {
            std::task::Poll::Ready(Ok(()))
        }

        fn call(&mut self, req: tonic::codegen::http::Request<tonic::body::Body>) -> Self::Future {
            let generation = self.generation;
            let state = std::sync::Arc::clone(&self.state);
            match req.uri().path() {
                "/garimpo.v1.WorkerService/RenewLease" => Box::pin(async move {
                    let mut grpc = tonic::server::Grpc::new(tonic_prost::ProstCodec::default());
                    Ok(grpc.unary(MockRestartRenewSvc { generation, state }, req).await)
                }),
                "/garimpo.v1.WorkerService/StreamLogs" => Box::pin(async move {
                    let mut grpc = tonic::server::Grpc::new(tonic_prost::ProstCodec::default());
                    Ok(grpc.client_streaming(RestartLogsSvc { generation, state }, req).await)
                }),
                _ => Box::pin(async move {
                    Ok(tonic::Status::unimplemented("unimplemented mock RPC").into_http())
                }),
            }
        }
    }

    #[tokio::test]
    async fn simulated_server_restart_renews_lease_and_uploads_logs_without_stale_errors() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = std::sync::Arc::new(MockRestartServerState::default());

        let spawn_instance =
            |listener: tokio::net::TcpListener, state: std::sync::Arc<MockRestartServerState>| {
                let generation =
                    state.generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                let shutdown = tokio_util::sync::CancellationToken::new();
                let stop = shutdown.clone();
                let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
                let service = RestartWorkerSvc { generation, state };
                let handle = tokio::spawn(async move {
                    drop(
                        tonic::transport::Server::builder()
                            .add_service(service)
                            .serve_with_incoming_shutdown(incoming, stop.cancelled())
                            .await,
                    );
                });
                (shutdown, handle)
            };

        let (stop1, server1) = spawn_instance(listener, std::sync::Arc::clone(&state));
        let channel =
            crate::agent::channel_endpoint(format!("http://{addr}")).unwrap().connect_lazy();
        let token = crate::agent::Token::parse("test-worker-token").unwrap();
        let client = crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
            channel,
            crate::agent::bearer(&token),
        );

        let (logs, uploaded) =
            crate::upload::start(client.clone(), 42, 7, crate::upload::Delivery::of_lease(true));
        let mut renew_client = client;
        let lease_task = tokio::spawn(async move {
            crate::job::keep_lease(
                async move |req| renew_client.renew_lease(req).await,
                42,
                7,
                std::time::Duration::from_secs(9),
            )
            .await
        });

        logs.send(crate::upload::Stream::Stdout, b"before-restart\n".to_vec()).await;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            let gen1_renewed = state.renewals_by_generation.lock().unwrap().contains(&1);
            let gen1_logged = state.log_chunks_by_generation.lock().unwrap().contains(&1);
            if gen1_renewed && gen1_logged {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(state.renewals_by_generation.lock().unwrap().contains(&1));
        assert!(state.log_chunks_by_generation.lock().unwrap().contains(&1));

        stop1.cancel();
        server1.await.unwrap();

        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        logs.send(crate::upload::Stream::Stdout, b"during-restart\n".to_vec()).await;
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;

        let listener2 = tokio::net::TcpListener::bind(addr).await.unwrap();
        let (stop2, server2) = spawn_instance(listener2, std::sync::Arc::clone(&state));
        logs.send(crate::upload::Stream::Stdout, b"after-restart\n".to_vec()).await;

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            let gen2_renewed = state.renewals_by_generation.lock().unwrap().contains(&2);
            let gen2_logged = state.log_chunks_by_generation.lock().unwrap().contains(&2);
            if gen2_renewed && gen2_logged {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(
            state.renewals_by_generation.lock().unwrap().contains(&2),
            "expected worker to reconnect and renew lease on server generation 2"
        );
        assert!(
            state.log_chunks_by_generation.lock().unwrap().contains(&2),
            "expected worker to upload logs on server generation 2"
        );

        state.cancel_after_generation.store(2, std::sync::atomic::Ordering::SeqCst);
        let cause = tokio::time::timeout(std::time::Duration::from_secs(10), lease_task)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cause, crate::process::StopCause::Cancelled);

        drop(logs);
        let summary = tokio::time::timeout(std::time::Duration::from_secs(10), uploaded)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(summary.dropped_bytes, 0);
        assert_eq!(state.expired_leases.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(state.stale_log_rejections.load(std::sync::atomic::Ordering::SeqCst), 0);

        stop2.cancel();
        server2.await.unwrap();
    }

    #[tokio::test]
    async fn flake_checks_probe_handles_large_stderr_and_leaves_errors_unknown() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir =
            std::env::temp_dir().join(format!("garimpo-flake-probe-test-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&dir));
        std::fs::create_dir_all(&dir).unwrap();
        let shutdown = tokio_util::sync::CancellationToken::new();

        let sha = "a".repeat(40);
        let env = crate::secrets::ScrubbedEnv::build(
            &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            &dir,
            &dir,
            &std::collections::BTreeMap::new(),
            &[],
            true,
        );
        let missing_bin = crate::job::probe_root_flake_x86_64_linux_checks_with_binary(
            &dir,
            &sha,
            &env,
            &shutdown,
            "/nonexistent/nix",
        )
        .await;
        assert!(missing_bin.is_none());
        let noisy_ok = dir.join("fake-nix-ok.sh");
        std::fs::write(
            &noisy_ok,
            concat!(
                "#!/bin/sh\n",
                "awk 'BEGIN { for (i = 0; i < 600; i++) ",
                "print \"warning: verbose nix eval line \" i }' >&2\n",
                "printf 'true\\n'\n",
            ),
        )
        .unwrap();
        std::fs::set_permissions(&noisy_ok, std::fs::Permissions::from_mode(0o755)).unwrap();
        let noisy_ok_result = crate::job::probe_root_flake_x86_64_linux_checks_with_binary(
            &dir,
            &sha,
            &env,
            &shutdown,
            noisy_ok.to_str().unwrap(),
        )
        .await;
        assert!(matches!(noisy_ok_result, Some(crate::agent::FlakeProbeResult::Locked(true))));

        let noisy_missing = dir.join("fake-nix-missing.sh");
        std::fs::write(
            &noisy_missing,
            concat!(
                "#!/bin/sh\n",
                "awk 'BEGIN { for (i = 0; i < 600; i++) ",
                "print \"warning: verbose nix eval line \" i }' >&2\n",
                "echo \"error: flake does not provide attribute 'checks.x86_64-linux'\" >&2\n",
                "exit 1\n",
            ),
        )
        .unwrap();
        std::fs::set_permissions(&noisy_missing, std::fs::Permissions::from_mode(0o755)).unwrap();
        let noisy_missing_result = crate::job::probe_root_flake_x86_64_linux_checks_with_binary(
            &dir,
            &sha,
            &env,
            &shutdown,
            noisy_missing.to_str().unwrap(),
        )
        .await;
        assert!(noisy_missing_result.is_none());

        drop(std::fs::remove_dir_all(&dir));
    }

    #[tokio::test]
    async fn probe_uses_pinned_outputs_and_only_caches_locked_evaluations() {
        let root = std::env::temp_dir().join(format!("garimpo-probe-{}", uuid::Uuid::new_v4()));
        let source = root.join("source #1");
        std::fs::create_dir_all(&source).unwrap();
        git(&source, &["init", "--quiet"]);
        std::fs::write(
            source.join("flake.nix"),
            "{ outputs = _: { packages.x86_64-linux.checks.x86_64-linux.extra = {}; }; }",
        )
        .unwrap();
        git(&source, &["add", "flake.nix"]);
        git(&source, &["commit", "--quiet", "-m", "only packages"]);
        let locked = git(&source, &["rev-parse", "HEAD"]);

        std::fs::create_dir(source.join("dep")).unwrap();
        std::fs::write(source.join("dep/flake.nix"), "{ outputs = _: {}; }").unwrap();
        std::fs::write(
            source.join("flake.nix"),
            r#"{ inputs.dep.url = "path:./dep"; outputs = _: { checks.x86_64-linux.x = {}; }; }"#,
        )
        .unwrap();
        git(&source, &["add", "flake.nix", "dep"]);
        git(&source, &["commit", "--quiet", "-m", "unlocked input"]);
        let unlocked = git(&source, &["rev-parse", "HEAD"]);
        std::fs::remove_file(source.join("flake.nix")).unwrap();

        let runtime = crate::secrets::WorkerRuntimeEnv {
            nix_remote: Some(format!("local?root={}", root.join("store").display())),
            xdg_cache_home: Some(root.join("cache").display().to_string()),
            ..crate::secrets::WorkerRuntimeEnv::from_host_minimal()
        };
        let env = crate::secrets::ScrubbedEnv::build(
            &runtime,
            &root,
            &root,
            &std::collections::BTreeMap::new(),
            &[],
            true,
        );
        let shutdown = tokio_util::sync::CancellationToken::new();
        let probe = async |sha: &str| {
            crate::job::probe_root_flake_x86_64_linux_checks_with_binary(
                &source, sha, &env, &shutdown, "nix",
            )
            .await
        };
        assert!(matches!(
            probe(&locked).await,
            Some(crate::agent::FlakeProbeResult::Locked(false))
        ));
        assert!(matches!(
            probe(&unlocked).await,
            Some(crate::agent::FlakeProbeResult::Unlocked(true))
        ));
        crate::agent::remove_tree(&root).unwrap();
    }

    #[test]
    fn formats_elapsed_times() {
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_millis(1_250)), "1.2s");
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_secs(65)), "1m 05s");
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_secs(3_725)), "1h 02m 05s");
    }

    #[tokio::test]
    async fn the_tree_of_a_commit_stays_the_same_when_it_is_squashed() {
        let dir = std::env::temp_dir().join(format!("garimpo-head-tree-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "--initial-branch=main"]);
        git(&dir, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let empty = git(&dir, &["rev-parse", "HEAD"]);
        git(&dir, &["checkout", "-qb", "topic"]);
        for text in ["one", "two"] {
            std::fs::write(dir.join("file"), text).unwrap();
            git(&dir, &["add", "file"]);
            git(&dir, &["commit", "-qm", text]);
        }
        let topic = git(&dir, &["rev-parse", "HEAD"]);
        git(&dir, &["checkout", "-q", "main"]);
        git(&dir, &["merge", "-q", "--squash", "topic"]);
        git(&dir, &["commit", "-qm", "squashed"]);
        let squashed = git(&dir, &["rev-parse", "HEAD"]);
        assert_ne!(topic, squashed);

        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let env = [("PATH".to_owned(), runtime.path)];
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let mut trees = Vec::new();
        for head in [&topic, &squashed, &empty, &"f".repeat(40)] {
            trees.push(crate::job::find_head_tree(&dir, head, &env, &mut stopper).await.unwrap());
        }
        let expected = git(&dir, &["rev-parse", "topic^{tree}"]);
        assert_eq!(trees[0], Some(expected));
        assert_eq!(trees[1], trees[0]);
        assert!(trees[2].is_some());
        assert_ne!(trees[2], trees[0]);
        assert_eq!(trees[3], None, "an unknown commit has no tree, and the evaluation goes on");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn takes_only_full_lowercase_commits_and_builds_the_clone_url() {
        assert!(crate::job::is_commit(&"a".repeat(40)));
        assert!(!crate::job::is_commit(&"A".repeat(40)));
        assert!(!crate::job::is_commit("-uploadpack=evil"));
        assert!(!crate::job::is_commit(&"a".repeat(39)));
        assert_eq!(
            crate::job::clone_url("https://github.com", "lorenzolfm", "garimpo"),
            "https://github.com/lorenzolfm/garimpo.git"
        );
    }
    const CLONE_TOKEN: &str = "ghs_LeaseCloneToken0123456789abcdefABCDEF";
    const FILE_TOKEN: &str = "ghp_FileTokenTheServerDoesNotAccept012345";

    fn git(cwd: &std::path::Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(["-c", "user.name=garimpo", "-c", "user.email=garimpo@example.invalid"])
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", cwd)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    struct Request {
        method: String,
        path: String,
        query: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    fn read_request(stream: &std::net::TcpStream) -> Request {
        use std::io::BufRead as _;
        use std::io::Read as _;
        let mut reader = std::io::BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap().to_owned();
        let target = parts.next().unwrap();
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let (path, query) = (path.to_owned(), query.to_owned());
        let mut headers = Vec::new();
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            let header = line.trim_end();
            if header.is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').unwrap();
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
        let length = headers
            .iter()
            .find(|(name, _)| name == "content-length")
            .map_or(0, |(_, value)| value.parse().unwrap());
        assert!(!headers.iter().any(|(name, _)| name == "transfer-encoding"));
        let mut body = vec![0_u8; length];
        reader.read_exact(&mut body).unwrap();
        Request { method, path, query, headers, body }
    }

    fn serve_git(root: &std::path::Path, request: &Request) -> Vec<u8> {
        use std::io::Write as _;
        let mut command = std::process::Command::new("git");
        command
            .arg("http-backend")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_PROJECT_ROOT", root)
            .env("GIT_HTTP_EXPORT_ALL", "1")
            .env("REQUEST_METHOD", &request.method)
            .env("PATH_INFO", &request.path)
            .env("QUERY_STRING", &request.query)
            .env("CONTENT_LENGTH", request.body.len().to_string())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        for (name, value) in &request.headers {
            match name.as_str() {
                "content-type" => command.env("CONTENT_TYPE", value),
                other => {
                    command.env(format!("HTTP_{}", other.replace('-', "_").to_uppercase()), value)
                },
            };
        }
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(&request.body).unwrap();
        let output = child.wait_with_output().unwrap();
        let split = output.stdout.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(output.stdout[..split].to_vec()).unwrap();
        let mut status = "200 OK".to_owned();
        let mut response = Vec::new();
        for header in head.split("\r\n") {
            match header.strip_prefix("Status: ") {
                Some(value) => value.clone_into(&mut status),
                None => response.extend_from_slice(format!("{header}\r\n").as_bytes()),
            }
        }
        let mut whole = format!("HTTP/1.1 {status}\r\n").into_bytes();
        whole.append(&mut response);
        whole.extend_from_slice(b"Connection: close\r\n\r\n");
        whole.extend_from_slice(&output.stdout[split + 4..]);
        whole
    }

    struct ServerTrace {
        requests: std::sync::atomic::AtomicUsize,
        upload_pack_bodies: std::sync::Mutex<Vec<Vec<u8>>>,
    }

    impl ServerTrace {
        fn new() -> std::sync::Arc<Self> {
            std::sync::Arc::new(Self {
                requests: std::sync::atomic::AtomicUsize::new(0),
                upload_pack_bodies: std::sync::Mutex::new(Vec::new()),
            })
        }

        fn request_count(&self) -> usize {
            self.requests.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn upload_pack_bodies(&self) -> Vec<Vec<u8>> {
            self.upload_pack_bodies.lock().unwrap().clone()
        }
    }

    fn private_git_server(root: std::path::PathBuf) -> (String, std::sync::Arc<ServerTrace>) {
        use base64::Engine as _;
        use std::io::Write as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let expected = format!(
            "basic {}",
            base64::engine::general_purpose::STANDARD
                .encode(format!("x-access-token:{CLONE_TOKEN}"))
        );
        let trace = ServerTrace::new();
        let trace_clone = std::sync::Arc::clone(&trace);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let request = read_request(&stream);
                trace_clone.requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if request.path.ends_with("/git-upload-pack") {
                    trace_clone.upload_pack_bodies.lock().unwrap().push(request.body.clone());
                }
                let authorization = request
                    .headers
                    .iter()
                    .find(|(name, _)| name == "authorization")
                    .map(|(_, value)| value.clone());
                let response =
                    if authorization.is_some_and(|value| value.eq_ignore_ascii_case(&expected)) {
                        serve_git(&root, &request)
                    } else {
                        b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"git\"\r\n\
                      Content-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    };
                stream.write_all(&response).unwrap();
            }
        });
        (base, trace)
    }

    async fn logged(
        run: impl AsyncFnOnce(
            &crate::upload::Sender,
            &mut crate::process::Stopper,
        ) -> Option<crate::job::Ending>,
    ) -> (Option<crate::job::Ending>, String) {
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let ending = run(&logs, &mut stopper).await;
        drop(logs);
        let mut log = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log.extend_from_slice(&bytes);
        }
        (ending, String::from_utf8(log).unwrap())
    }

    async fn check_out_with_mirror(
        scratch: &std::path::Path,
        mirror_dir: std::path::PathBuf,
        mirror_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
        base: &str,
        sha: &str,
        auth: Option<&crate::secrets::GitCloneAuth>,
    ) -> (Option<crate::job::Ending>, String) {
        let dir = scratch.join("src");
        let env = crate::job::job_env(
            &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            scratch,
            scratch,
        );
        let checkout = crate::job::Checkout {
            url: crate::job::clone_url(base, "lorenzolfm", "private"),
            sha,
            base_sha: None,
            parent: scratch,
            dir: &dir,
            mirror: crate::job::MirrorCheckout { dir: mirror_dir, lock: mirror_lock },
            env: &env,
            auth,
            fetch_retry: crate::job::FetchRetryPolicy::DEFAULT,
        };
        logged(async |logs, stopper| crate::job::check_out(&checkout, logs, stopper).await).await
    }

    async fn check_out_into(
        scratch: &std::path::Path,
        base: &str,
        sha: &str,
        auth: Option<&crate::secrets::GitCloneAuth>,
    ) -> (Option<crate::job::Ending>, String) {
        check_out_with_mirror(
            scratch,
            scratch.join("mirror.git"),
            std::sync::Arc::new(tokio::sync::Mutex::new(())),
            base,
            sha,
            auth,
        )
        .await
    }

    async fn job_step(scratch: &std::path::Path, argv: &[&str]) -> String {
        let argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        let env = crate::job::job_env(
            &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            scratch,
            scratch,
        );
        let masker = std::sync::Arc::new(crate::secrets::SecretMasker::empty());
        let step = crate::process::Step {
            argv: &argv,
            cwd: &scratch.join("src"),
            env: &env,
            stdout: crate::upload::Stream::Stdout,
            stderr: crate::upload::Stream::Stderr,
            masker: &masker,
        };
        let (ending, log) = logged(async |logs, stopper| {
            let end = crate::process::run(&step, logs, stopper).await;
            assert!(
                matches!(end, crate::process::StepEnd::Exited { status, .. } if status.success())
            );
            None
        })
        .await;
        assert_eq!(ending, None);
        log
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn checks_out_a_private_repo_with_the_lease_clone_token_and_leaves_no_trace() {
        let scratch = std::env::temp_dir().join(format!("garimpo-job-{}", uuid::Uuid::new_v4()));
        let author = scratch.join("author");
        let root = scratch.join("root");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("README"), "private\n").unwrap();
        git(&author, &["add", "README"]);
        git(&author, &["commit", "--quiet", "-m", "private"]);
        let sha = git(&author, &["rev-parse", "HEAD"]);
        let served = root.join("lorenzolfm/private.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &served.to_string_lossy()],
        );
        git(&served, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        let (base, _trace) = private_git_server(root);

        let anonymous = scratch.join("anonymous");
        std::fs::create_dir(&anonymous).unwrap();
        assert!(crate::job::clone_auth(&base, None, None).unwrap().is_none());
        let (ending, log) = check_out_into(&anonymous, &base, &sha, None).await;
        assert!(
            matches!(
                ending,
                Some(crate::job::Ending::Complete(
                    crate::proto::complete_job_request::Outcome::Failed(_)
                ))
            ),
            "{ending:?}"
        );
        assert!(log.contains("could not read Username"), "{log}");

        let leased = scratch.join("leased");
        std::fs::create_dir(&leased).unwrap();
        let auth = crate::job::clone_auth(
            &base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            Some(FILE_TOKEN),
        )
        .unwrap()
        .unwrap();
        assert_eq!(auth.credential, crate::job::Credential::LeaseCloneToken);
        let (ending, log) = check_out_into(&leased, &base, &sha, Some(&auth.git)).await;
        assert_eq!(ending, None, "{log}");
        let source = leased.join("src");
        assert_eq!(std::fs::read_to_string(source.join("README")).unwrap(), "private\n");
        assert_eq!(git(&source, &["rev-parse", "HEAD"]), sha);

        let secrets = auth.git.mask_secrets();
        let [token, encoded] = secrets.each_ref().map(crate::secrets::SecretValue::expose);
        let step_log = job_step(
            &leased,
            &[
                "sh",
                "-c",
                "env; git config --list --show-origin; grep -r -F -l -e \"$1\" -e \"$2\" . || \
                 echo no token on disk",
                "sh",
                token,
                encoded,
            ],
        )
        .await;
        assert!(step_log.contains("HOME="), "{step_log}");
        assert!(step_log.contains("no token on disk"), "{step_log}");
        for leak in [token, encoded, FILE_TOKEN] {
            assert!(!log.contains(leak), "{log}");
            assert!(!step_log.contains(leak), "{step_log}");
        }
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn prefers_the_lease_clone_token_and_falls_back_to_the_token_file() {
        let leased = crate::job::clone_auth(
            "https://github.com",
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            Some(FILE_TOKEN),
        )
        .unwrap()
        .unwrap();
        assert_eq!(leased.credential, crate::job::Credential::LeaseCloneToken);
        assert_eq!(leased.git.token_secret().expose(), CLONE_TOKEN);

        let file =
            crate::job::clone_auth("https://github.com", None, Some(FILE_TOKEN)).unwrap().unwrap();
        assert_eq!(file.credential, crate::job::Credential::GithubTokenFile);
        assert_eq!(file.git.token_secret().expose(), FILE_TOKEN);

        assert!(crate::job::clone_auth("https://github.com", None, None).unwrap().is_none());
        assert!(
            crate::job::clone_auth(
                "file:///srv/git",
                Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
                Some(FILE_TOKEN),
            )
            .unwrap()
            .is_none()
        );
        assert!(
            crate::job::clone_auth(
                "https://github.com",
                Some(crate::secrets::SecretValue::new("ghs_bad token")),
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn complete_retry_action_strips_rejected_stats_once_and_stops_on_permanent_errors() {
        let invalid = tonic::Status::invalid_argument("stats.log_bytes_lost out of range");
        assert_eq!(
            crate::job::complete_retry_action(&invalid, true, 1, std::time::Duration::ZERO),
            crate::job::CompleteRetryAction::RetryWithoutStats,
        );
        assert_eq!(
            crate::job::complete_retry_action(&invalid, false, 1, std::time::Duration::ZERO),
            crate::job::CompleteRetryAction::Stop,
        );

        let stale = tonic::Status::failed_precondition("stale lease");
        assert_eq!(
            crate::job::complete_retry_action(&stale, true, 1, std::time::Duration::ZERO),
            crate::job::CompleteRetryAction::Stop,
        );

        let transient = tonic::Status::unavailable("server restarting");
        assert_eq!(
            crate::job::complete_retry_action(&transient, true, 1, std::time::Duration::ZERO),
            crate::job::CompleteRetryAction::RetryAfterBackoff(crate::job::REPORT_BACKOFF),
        );
        assert_eq!(
            crate::job::complete_retry_action(
                &transient,
                false,
                crate::job::REPORT_ATTEMPTS,
                std::time::Duration::ZERO
            ),
            crate::job::CompleteRetryAction::Stop,
        );
        assert_eq!(
            crate::job::complete_retry_action(&transient, false, 1, crate::job::REPORT_WINDOW),
            crate::job::CompleteRetryAction::Stop,
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn git_mirror_caches_same_commit_without_network_and_negotiates_incremental_deltas() {
        let scratch = std::env::temp_dir().join(format!("garimpo-mirror-{}", uuid::Uuid::new_v4()));
        let author = scratch.join("author");
        let root = scratch.join("root");
        let mirror_dir = scratch.join("shared-mirror.git");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();

        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("README"), "v1\n").unwrap();
        git(&author, &["add", "README"]);
        git(&author, &["commit", "--quiet", "-m", "v1"]);
        let sha1 = git(&author, &["rev-parse", "HEAD"]);

        std::fs::write(author.join("README"), "v2\n").unwrap();
        git(&author, &["add", "README"]);
        git(&author, &["commit", "--quiet", "-m", "v2"]);
        let sha2 = git(&author, &["rev-parse", "HEAD"]);

        let served = root.join("lorenzolfm/private.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &served.to_string_lossy()],
        );
        git(&served, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        let (base, trace) = private_git_server(root);
        let auth = crate::job::clone_auth(
            &base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            None,
        )
        .unwrap()
        .unwrap();
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));

        let job1 = scratch.join("job1");
        std::fs::create_dir(&job1).unwrap();
        let (ending, log) = check_out_with_mirror(
            &job1,
            mirror_dir.clone(),
            std::sync::Arc::clone(&lock),
            &base,
            &sha1,
            Some(&auth.git),
        )
        .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job1.join("src/README")).unwrap(), "v1\n");
        let after_first = trace.request_count();
        assert!(after_first > 0);

        let job2 = scratch.join("job2");
        std::fs::create_dir(&job2).unwrap();
        let (ending, log) = check_out_with_mirror(
            &job2,
            mirror_dir.clone(),
            std::sync::Arc::clone(&lock),
            &base,
            &sha1,
            Some(&auth.git),
        )
        .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job2.join("src/README")).unwrap(), "v1\n");
        assert_eq!(trace.request_count(), after_first, "cached commit must not hit remote");

        let bodies_before = trace.upload_pack_bodies().len();
        let job3 = scratch.join("job3");
        std::fs::create_dir(&job3).unwrap();
        let (ending, log) = check_out_with_mirror(
            &job3,
            mirror_dir.clone(),
            std::sync::Arc::clone(&lock),
            &base,
            &sha2,
            Some(&auth.git),
        )
        .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job3.join("src/README")).unwrap(), "v2\n");
        let bodies = trace.upload_pack_bodies();
        assert!(bodies.len() > bodies_before);
        let expected_have = format!("have {sha1}");
        assert!(
            bodies[bodies_before..]
                .iter()
                .any(|body| { String::from_utf8_lossy(body).contains(&expected_have) }),
            "incremental fetch must advertise cached commit via `have {sha1}`"
        );

        let mirror_config = std::fs::read_to_string(mirror_dir.join("config")).unwrap();
        for secret in auth.git.mask_secrets() {
            assert!(!mirror_config.contains(secret.expose()));
        }

        let preexisting = scratch.join("preexisting-mirror.git");
        git(&scratch, &["init", "--bare", "--quiet", &preexisting.to_string_lossy()]);
        let job4 = scratch.join("job4");
        std::fs::create_dir(&job4).unwrap();
        let (ending, log) = check_out_with_mirror(
            &job4,
            preexisting,
            std::sync::Arc::clone(&lock),
            &base,
            &sha2,
            Some(&auth.git),
        )
        .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job4.join("src/README")).unwrap(), "v2\n");

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test]
    async fn check_out_stops_while_waiting_for_mirror_lock() {
        let scratch = std::env::temp_dir().join(format!("garimpo-lock-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let dir = scratch.join("src");
        let env = crate::job::job_env(
            &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            &scratch,
            &scratch,
        );
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let held = lock.lock().await;
        let checkout = crate::job::Checkout {
            url: "https://example.invalid/owner/repo.git".to_owned(),
            sha: "0123456789abcdef0123456789abcdef01234567",
            base_sha: None,
            parent: &scratch,
            dir: &dir,
            mirror: crate::job::MirrorCheckout {
                dir: scratch.join("mirror.git"),
                lock: std::sync::Arc::clone(&lock),
            },
            env: &env,
            auth: None,
            fetch_retry: crate::job::FetchRetryPolicy::DEFAULT,
        };
        let shutdown = tokio_util::sync::CancellationToken::new();
        shutdown.cancel();
        let (logs, _receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            shutdown,
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let ending = crate::job::check_out(&checkout, &logs, &mut stopper).await;
        assert_eq!(ending, Some(crate::job::Ending::Abandon(crate::process::StopCause::Shutdown)));
        drop(held);
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn git_step_label_skips_config_and_git_dir_flags() {
        let fetch_argv: Vec<String> = [
            "git",
            "-c",
            "gc.autoDetach=false",
            "--git-dir",
            "/var/lib/garimpo-worker/cache/git/abc.git",
            "fetch",
            "--no-tags",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(crate::job::git_step_label(&fetch_argv), "git fetch");

        let checkout_argv: Vec<String> =
            ["git", "checkout", "--quiet", "--detach"].into_iter().map(str::to_owned).collect();
        assert_eq!(crate::job::git_step_label(&checkout_argv), "git checkout");
    }

    #[derive(Clone, Default)]
    struct MockJobBackend {
        completed: std::sync::Arc<std::sync::Mutex<Vec<crate::proto::CompleteJobRequest>>>,
        flake_reports:
            std::sync::Arc<std::sync::Mutex<Vec<crate::proto::ReportRunFlakeChecksRequest>>>,
        released: std::sync::Arc<std::sync::Mutex<Vec<crate::proto::ReleaseLeaseRequest>>>,
        down_until: Option<tokio::time::Instant>,
        caffeinate_pid_file: Option<std::path::PathBuf>,
        awake_at_completion: std::sync::Arc<std::sync::Mutex<Vec<bool>>>,
    }

    fn is_process_alive(pid_file: &std::path::Path) -> bool {
        let pid = std::fs::read_to_string(pid_file).unwrap().trim().parse().unwrap();
        let pid = rustix::process::Pid::from_raw(pid).unwrap();
        rustix::process::test_kill_process(pid).is_ok()
    }

    impl MockJobBackend {
        fn completed_requests(&self) -> Vec<crate::proto::CompleteJobRequest> {
            self.completed.lock().unwrap().clone()
        }

        fn flake_report_requests(&self) -> Vec<crate::proto::ReportRunFlakeChecksRequest> {
            self.flake_reports.lock().unwrap().clone()
        }

        fn released_requests(&self) -> Vec<crate::proto::ReleaseLeaseRequest> {
            self.released.lock().unwrap().clone()
        }
    }

    impl crate::job::JobBackend for MockJobBackend {
        fn start_lease(
            &self,
            _job_id: i64,
            _lease_id: i64,
            _ttl: std::time::Duration,
            _shutdown: &tokio_util::sync::CancellationToken,
        ) -> impl std::future::Future<Output = Result<(), crate::process::StopCause>> + Send
        {
            std::future::ready(Ok(()))
        }

        fn start_logs(
            &self,
            _job_id: i64,
            _lease_id: i64,
            _delivery: crate::upload::Delivery,
        ) -> (crate::upload::Sender, tokio::task::JoinHandle<crate::upload::Uploaded>) {
            let (sender, mut receiver) = crate::upload::channel();
            let handle = tokio::spawn(async move {
                while receiver.recv().await.is_some() {}
                crate::upload::Uploaded {
                    end: crate::upload::End::Uploaded,
                    dropped_bytes: 0,
                    duration: Some(std::time::Duration::from_millis(1)),
                }
            });
            (sender, handle)
        }

        fn start_lease_keeper(
            &self,
            _job_id: i64,
            _lease_id: i64,
            _ttl: std::time::Duration,
        ) -> tokio::task::JoinHandle<crate::process::StopCause> {
            tokio::spawn(std::future::pending())
        }

        fn send_complete_job(
            &self,
            request: crate::proto::CompleteJobRequest,
        ) -> impl std::future::Future<Output = crate::job::CompleteResult> + Send {
            self.completed.lock().unwrap().push(request);
            if let Some(pid_file) = &self.caffeinate_pid_file {
                self.awake_at_completion.lock().unwrap().push(is_process_alive(pid_file));
            }
            std::future::ready(
                if self.down_until.is_some_and(|up| tokio::time::Instant::now() < up) {
                    Err(tonic::Status::unavailable("connection refused"))
                } else {
                    Ok(crate::proto::CompleteJobResponse { job: None, run: None })
                },
            )
        }

        fn send_report_run_flake_checks(
            &self,
            request: crate::proto::ReportRunFlakeChecksRequest,
        ) -> impl std::future::Future<Output = crate::job::FlakeReportResult> + Send {
            self.flake_reports.lock().unwrap().push(request);
            std::future::ready(Ok(crate::proto::ReportRunFlakeChecksResponse { updated: true }))
        }

        fn send_release_lease(
            &self,
            request: crate::proto::ReleaseLeaseRequest,
        ) -> impl std::future::Future<Output = crate::job::ReleaseResult> + Send {
            self.released.lock().unwrap().push(request);
            std::future::ready(Ok(crate::proto::ReleaseLeaseResponse { job: None, run: None }))
        }
    }

    fn test_step_context(
        state_dir: &std::path::Path,
        git_base_url: String,
        command: Vec<String>,
        nix_binary: String,
    ) -> std::sync::Arc<crate::agent::Context> {
        let jobs_dir = state_dir.join(crate::agent::JOBS_DIR);
        let git_cache_dir =
            state_dir.join(crate::agent::CACHE_DIR).join(crate::agent::GIT_CACHE_DIR);
        std::fs::create_dir_all(&jobs_dir).unwrap();
        std::fs::create_dir_all(&git_cache_dir).unwrap();
        let channel = tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
        let token = crate::agent::Token::parse("test-worker-token").unwrap();
        let client = crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
            channel,
            crate::agent::bearer(&token),
        );
        let options = crate::options::RunOptions {
            role: crate::options::Role::Server(crate::node::Config::default()),
            pause_file: None,
            server: "http://127.0.0.1:1".to_owned(),
            name: "test-worker".to_owned(),
            state_dir: state_dir.to_path_buf(),
            token_file: None,
            github_token_file: None,
            max_concurrency: std::num::NonZeroU16::new(2).unwrap(),
            labels: Vec::new(),
            command,
            git_base_url,
            lease_ttl: std::time::Duration::from_secs(30),
            job_timeout: std::time::Duration::from_secs(60),
            nix_binary,
            nix_eval_jobs_binary: "nix-eval-jobs".to_owned(),
            nix_cores: None,
            nix_max_jobs: None,
            cache_url: None,
            bind_interface: None,
            bind_address: None,
            caffeinate_per_job: None,
            memory_ceiling_mib: crate::nix::HOMELAB_2_NIX_DAEMON_CEILING,
            ci_slot_memory_mib: crate::options::CI_SLOT_MEMORY_DEFAULT,
            batch: None,
            gate: None,
            nix_gc: None,
            nix_daemon_cgroup: None,
            nix_daemon_observer: None,
            owner_active_cmd: None,
            budget: None,
        };
        let slots = crate::slots::SlotPool::new(options.max_concurrency, false);
        let host = crate::HostInfo::detect().unwrap();
        let headroom =
            crate::headroom::HeadroomSampler::new(host.cpu_cores().get(), false, None, None);
        std::sync::Arc::new(crate::agent::Context {
            machine_watch: crate::agent::MachineWatch::Nothing,
            running_jobs: crate::workstation::RunningJobs::default(),
            prepares: crate::prepare::Prepares::default(),
            client,
            options,
            host,
            runtime_env: crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            nix_daemon: None,
            nix_roots: tokio::sync::Mutex::default(),
            heartbeat_wake: tokio::sync::Notify::new(),
            nix_daemon_health: crate::nix_daemon::DaemonHealth::default(),
            batch: None,
            poll_every: std::time::Duration::from_millis(50),
            jobs_dir,
            git_cache_dir,
            git_mirrors: crate::agent::GitMirrorLocks::default(),
            flake_checks: crate::agent::FlakeChecksCache::default(),
            flake_probe_permits: tokio::sync::Semaphore::new(
                crate::agent::FLAKE_PROBE_CONCURRENCY_MAX,
            ),
            flake_probes: crate::agent::FlakeProbeTasks::default(),
            local_work: crate::local_work::LocalWork::contain(),
            github_token: None,
            shutdown: tokio_util::sync::CancellationToken::new(),
            draining: std::sync::atomic::AtomicBool::new(false),
            dedicated_lanes: std::sync::atomic::AtomicBool::new(false),
            dedicated_lanes_wake: tokio::sync::Notify::new(),
            active_jobs: std::sync::atomic::AtomicU32::new(0),
            slots,
            gate: std::sync::Arc::new(crate::gate::GateController::new(None)),
            headroom,
            nix_gc: crate::nix_gc::NixGc::new(None),
            has_nix: false,
        })
    }

    fn test_context(
        scratch: &std::path::Path,
        git_base_url: String,
        nix_binary: String,
        nix_eval_jobs_binary: String,
    ) -> crate::agent::Context {
        let state_dir = scratch.join("state");
        let jobs_dir = state_dir.join(crate::agent::JOBS_DIR);
        let cache_dir = state_dir.join(crate::agent::CACHE_DIR);
        let git_cache_dir = cache_dir.join(crate::agent::GIT_CACHE_DIR);
        std::fs::create_dir_all(&jobs_dir).unwrap();
        std::fs::create_dir_all(&git_cache_dir).unwrap();
        let channel = tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
        let token = crate::agent::Token::parse("test-worker-token").unwrap();
        let client = crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
            channel,
            crate::agent::bearer(&token),
        );
        crate::agent::Context {
            machine_watch: crate::agent::MachineWatch::Nothing,
            running_jobs: crate::workstation::RunningJobs::default(),
            prepares: crate::prepare::Prepares::default(),
            client,
            options: crate::options::RunOptions {
                role: crate::options::Role::Server(crate::node::Config::default()),
                pause_file: None,
                server: "http://127.0.0.1:1".to_owned(),
                name: "test-worker".to_owned(),
                state_dir,
                token_file: None,
                github_token_file: None,
                max_concurrency: std::num::NonZeroU16::MIN,
                labels: vec!["homelab-2".to_owned()],
                command: vec!["true".to_owned()],
                git_base_url,
                lease_ttl: std::time::Duration::from_secs(30),
                job_timeout: std::time::Duration::from_secs(60),
                nix_binary,
                nix_eval_jobs_binary,
                nix_cores: None,
                nix_max_jobs: None,
                cache_url: None,
                bind_interface: None,
                bind_address: None,
                caffeinate_per_job: None,
                memory_ceiling_mib: crate::nix::HOMELAB_2_NIX_DAEMON_CEILING,
                ci_slot_memory_mib: crate::options::CI_SLOT_MEMORY_DEFAULT,
                batch: None,
                gate: None,
                nix_gc: None,
                nix_daemon_cgroup: None,
                nix_daemon_observer: None,
                owner_active_cmd: None,
                budget: None,
            },
            host: crate::HostInfo::detect().unwrap(),
            runtime_env: crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            nix_daemon: None,
            nix_roots: tokio::sync::Mutex::default(),
            heartbeat_wake: tokio::sync::Notify::new(),
            nix_daemon_health: crate::nix_daemon::DaemonHealth::default(),
            batch: None,
            poll_every: std::time::Duration::from_millis(50),
            jobs_dir,
            git_cache_dir,
            git_mirrors: crate::agent::GitMirrorLocks::default(),
            flake_checks: crate::agent::FlakeChecksCache::default(),
            flake_probe_permits: tokio::sync::Semaphore::new(
                crate::agent::FLAKE_PROBE_CONCURRENCY_MAX,
            ),
            flake_probes: crate::agent::FlakeProbeTasks::default(),
            local_work: crate::local_work::LocalWork::contain(),
            github_token: None,
            shutdown: tokio_util::sync::CancellationToken::new(),
            draining: std::sync::atomic::AtomicBool::new(false),
            dedicated_lanes: std::sync::atomic::AtomicBool::new(false),
            dedicated_lanes_wake: tokio::sync::Notify::new(),
            active_jobs: std::sync::atomic::AtomicU32::new(0),
            slots: crate::slots::SlotPool::new(std::num::NonZeroU16::MIN, false),
            gate: std::sync::Arc::new(crate::gate::GateController::new(None)),
            headroom: crate::headroom::HeadroomSampler::new(
                crate::HostInfo::detect().unwrap().cpu_cores().get(),
                false,
                None,
                None,
            ),
            nix_gc: crate::nix_gc::NixGc::new(None),
            has_nix: false,
        }
    }

    fn test_assignment(
        job_id: i64,
        lease_id: i64,
        run_id: i64,
        head_sha: &str,
        root_flake_has_x86_64_linux_checks: Option<bool>,
    ) -> crate::proto::LeasedJobAssignment {
        crate::proto::LeasedJobAssignment {
            expected_size: None,
            job: Some(crate::proto::Job {
                earlier_attempts: Vec::new(),
                failure_cause: 0,
                failure_line: None,
                retry_at: None,
                lost_on_workers: Vec::new(),
                lost_lease_terminal: false,
                id: job_id,
                run_id,
                name: "build".to_owned(),
                kind: i32::from(crate::proto::JobKind::Step),
                state: i32::from(crate::proto::JobState::Running),
                depends_on: Vec::new(),
                required_arch: i32::from(crate::proto::WorkerArch::X8664),
                required_labels: Vec::new(),
                spec_json: "{}".to_owned(),
                attempt: 1,
                max_attempts: 1,
                worker_id: Some(1),
                lease_id,
                lease_expires_at: None,
                exit_code: None,
                replaced_by_run_id: None,
                reused_from_run_id: None,
                wait_reason: None,
                placement: None,
                network_failure: false,
                measured_size: None,
                expected_size: None,
                summary_markdown: None,
                created_at: None,
                started_at: None,
                github_check_run_id: None,
                finished_at: None,
                updated_at: None,
                public_id: None,
            }),
            run: Some(crate::proto::Run {
                ci_schedule: None,
                failure_cause: 0,
                pr_sender_is_bot: None,
                pr_prior_human_push: None,
                activity: None,
                priority: i32::from(crate::proto::RunPriority::High),
                priority_reason: i32::from(crate::proto::RunPriorityReason::Push),
                id: run_id,
                project_id: 1,
                trigger_event: i32::from(crate::proto::RunTriggerEvent::Push),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: head_sha.to_owned(),
                base_sha: None,
                pr_number: None,
                actor: "tester".to_owned(),
                state: i32::from(crate::proto::RunState::Running),
                cancel_reason: None,
                superseded_by_run_id: None,
                version: 1,
                annotations_version: 0,
                created_at: None,
                started_at: None,
                finished_at: None,
                updated_at: None,
                root_flake_has_x86_64_linux_checks,
                public_id: None,
                inputs: std::collections::HashMap::new(),
            }),
            lease_id,
            lease_expires_at: None,
            secrets: Vec::new(),
            project: Some(crate::proto::Project {
                id: 1,
                slug: "flake-demo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "flake-demo".to_owned(),
                github_repo_id: None,
                installation_id: None,
                visibility: i32::from(crate::proto::ProjectVisibility::Public),
                trust_policy: None,
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                created_at: None,
                updated_at: None,
                managed_in_git: false,
                last_run_has_x86_64_linux_checks: None,
                mode: i32::from(crate::proto::ProjectMode::Gate),
                cache_name: None,
                default_branch: "main".to_owned(),
                config_sync_error: None,
                config_sync_error_at: None,
                hold_bot_pull_requests: false,
            }),
            clone_token: None,
            cache_push_name: None,
            cache_substituter: None,
            cache_machines: Vec::new(),
            assigned_cores: None,
            cache_upstream_public_keys: Vec::new(),
            cache_push_branches: Vec::new(),
            log_positions: true,
        }
    }

    #[test]
    fn cache_substitution_requires_a_matching_key_and_cache_url() {
        use base64::Engine as _;
        let mut lease = test_assignment(1, 2, 3, &"a".repeat(40), None);
        lease.project.as_mut().unwrap().cache_name = Some("main".to_owned());
        let encoded = base64::engine::general_purpose::STANDARD.encode([1; 32]);
        let url = "https://nix.example/cache/main";
        let key = format!("main:{encoded}");
        let config = |url: &str, public_key: &str| {
            let mut assignment = lease.clone();
            assignment.cache_substituter = Some(crate::proto::CacheSubstituter {
                url: url.to_owned(),
                public_key: public_key.to_owned(),
            });
            crate::job::substituter_config(&assignment, None)
        };
        let settings = config(url, &key).unwrap();
        assert!(settings.contains("require-sigs = true"));
        assert!(settings.contains("narinfo-cache-positive-ttl = 0"));
        assert!(settings.contains("narinfo-cache-negative-ttl = 0"));
        assert!(config("http://[::1]:8082/cache/main", &key).is_some());
        for invalid in [
            "file:///cache/main",
            "https://:8082/cache/main",
            "https://nix.example:65536/cache/main",
            "https://nix.example:bad/cache/main",
            "https://user@nix.example/cache/main",
            "https://nix.example/cache/other",
            "https://nix.example/cache/main?trusted=1",
            "https://nix.example/cache/main\nrequire-sigs = false",
        ] {
            assert_eq!(config(invalid, &key), None);
        }
        assert_eq!(config(url, &format!("other:{encoded}")), None);
        assert_eq!(config(url, "main:AAAA"), None);
        assert_eq!(config(url, &format!("{key}\nrequire-sigs = false")), None);
    }

    #[test]
    fn only_active_machines_of_the_leased_cache_become_substituters() {
        use base64::Engine as _;
        let mut lease = test_assignment(1, 2, 3, &"a".repeat(40), None);
        lease.project.as_mut().unwrap().cache_name = Some("main".to_owned());
        let key = |name: &str, seed: u8| {
            let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]).verifying_key();
            format!("{name}:{}", base64::engine::general_purpose::STANDARD.encode(key.to_bytes()))
        };
        let url = "https://nix.example/cache/main";
        lease.cache_substituter = Some(crate::proto::CacheSubstituter {
            url: url.to_owned(),
            public_key: key("main", 1),
        });
        let plain = crate::job::substituter_config(&lease, None).unwrap();
        let served =
            |url: &str| Some(crate::proto::cache_machine::Access::ServedUrl(url.to_owned()));
        let machine = crate::proto::CacheMachine {
            name: "desktop".to_owned(),
            public_key: key("desktop-1", 2),
            access: served(&format!("{url}/machines/desktop")),
        };
        lease.cache_machines = vec![machine.clone()];
        let config = crate::job::substituter_config(&lease, None).unwrap();
        let substituters = format!("extra-substituters = {url} {url}/machines/desktop\n");
        let keys = format!(
            "extra-trusted-public-keys = {} {}\nrequire-sigs = true\n",
            key("main", 1),
            key("desktop-1", 2)
        );
        assert!(config.starts_with(&format!("{substituters}{keys}")), "{config}");

        let origin = crate::machines::CacheOrigin::parse("https://cache.tail.ts.net").unwrap();
        let overridden = crate::job::substituter_config(&lease, Some(&origin)).unwrap();
        let expected_sub = "extra-substituters = https://cache.tail.ts.net/cache/main \
                            https://cache.tail.ts.net/cache/main/machines/desktop\n";
        assert!(overridden.starts_with(&format!("{expected_sub}{keys}")), "{overridden}");

        for access in [
            None,
            Some(crate::proto::cache_machine::Access::Unserved(())),
            Some(crate::proto::cache_machine::Access::Revoked(())),
            served(url),
            served("https://evil.example/machines/desktop"),
            served(&format!("{url}/machines/desktop https://evil.example")),
        ] {
            lease.cache_machines = vec![crate::proto::CacheMachine { access, ..machine.clone() }];
            assert_eq!(crate::job::substituter_config(&lease, None).as_ref(), Some(&plain));
        }
        let refused: [fn(&mut crate::proto::CacheMachine); 3] = [
            |machine| machine.name.push_str("\nrequire-sigs = false"),
            |machine| machine.public_key = machine.public_key.replace("desktop-1:", "main:"),
            |machine| machine.public_key = machine.public_key.replace("desktop-1:", "a b:"),
        ];
        for change in refused {
            let mut changed = machine.clone();
            change(&mut changed);
            lease.cache_machines = vec![changed];
            assert_eq!(crate::job::substituter_config(&lease, None).as_ref(), Some(&plain));
        }
    }

    #[test]
    fn nix_limits_populate_nix_config_with_or_without_cache_and_clamp_server_cores() {
        let nz = |n: u32| std::num::NonZeroU32::new(n);

        assert_eq!(crate::job::effective_nix_cores(nz(4), nz(8)), nz(4));
        assert_eq!(crate::job::effective_nix_cores(nz(4), nz(2)), nz(2));
        assert_eq!(crate::job::effective_nix_cores(nz(4), None), nz(4));
        assert_eq!(crate::job::effective_nix_cores(None, nz(6)), nz(6));
        assert_eq!(crate::job::effective_nix_cores(None, None), None);

        assert_eq!(
            crate::job::append_nix_config_limits(None, nz(4), nz(1)).as_deref(),
            Some("cores = 4\nmax-jobs = 1")
        );
        assert_eq!(
            crate::job::append_nix_config_limits(
                Some("extra-substituters = https://cache.tail.ts.net/cache/main".to_owned()),
                nz(2),
                nz(1),
            )
            .as_deref(),
            Some(
                "extra-substituters = https://cache.tail.ts.net/cache/main\ncores = 2\n\
                 max-jobs = 1"
            )
        );
        assert_eq!(crate::job::append_nix_config_limits(None, None, None), None);

        let runtime = crate::secrets::WorkerRuntimeEnv {
            nix_config: crate::job::append_nix_config_limits(None, nz(4), nz(1)),
            ..crate::secrets::WorkerRuntimeEnv::from_host_minimal()
        };
        let scrubbed = crate::secrets::ScrubbedEnv::build(
            &runtime,
            std::path::Path::new("/tmp/home"),
            std::path::Path::new("/tmp/tmp"),
            &std::collections::BTreeMap::new(),
            &[],
            true,
        );
        let vars: std::collections::BTreeMap<String, String> =
            scrubbed.into_vars().into_iter().collect();
        assert_eq!(vars.get("NIX_CONFIG").map(String::as_str), Some("cores = 4\nmax-jobs = 1"));
    }

    #[tokio::test]
    async fn sleep_inhibit_guard_only_requests_system_sleep_prevention_on_ac() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = crate::nix::TempDirGuard::create("garimpo-sleep-inhibit").unwrap();
        let marker = dir.path().join("started");
        let script = dir.path().join("fake-caffeinate");
        std::fs::write(
            &script,
            r#"#!/bin/sh
set -eu
cd "$(dirname "$0")"
printf '%s' "$*" > args
mv args started
exec sleep 60
"#,
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let noop = crate::job::SleepInhibitGuard::start(None).await;
        assert!(noop.child.is_none());
        noop.stop().await;

        for (on_ac, flags) in [(true, "-i -s"), (false, "-i")] {
            let guard = crate::job::SleepInhibitGuard::start_with_ac_power(&script, on_ac);
            let pid = guard.child.as_ref().and_then(tokio::process::Child::id).unwrap();
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
            while !marker.exists() && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            assert_eq!(
                std::fs::read_to_string(&marker).unwrap(),
                format!("{flags} -w {}", std::process::id())
            );
            guard.stop().await;
            let pid = rustix::process::Pid::from_raw(i32::try_from(pid).unwrap()).unwrap();
            assert_eq!(rustix::process::test_kill_process(pid), Err(rustix::io::Errno::SRCH));
            std::fs::remove_file(&marker).unwrap();
        }
    }

    #[test]
    fn cache_upload_requires_a_matching_lease_target_and_allowed_branch_push() {
        let target = |lease: &crate::proto::LeasedJobAssignment| {
            crate::job::cache_push_target(lease.clone())
        };
        let mut assignment = test_assignment(1, 2, 3, &"a".repeat(40), None);
        let project = assignment.project.as_mut().unwrap();
        project.cache_name = Some("builds".to_owned());
        project.default_branch = "trunk".to_owned();
        assignment.run.as_mut().unwrap().ref_name = "refs/heads/trunk".to_owned();
        assert_eq!(target(&assignment), None);
        assignment.cache_push_name = Some("other".to_owned());
        assert_eq!(target(&assignment), None);
        assignment.cache_push_name = Some("builds".to_owned());
        assert_eq!(target(&assignment).as_deref(), Some("builds"));

        for kind in [crate::proto::JobKind::Fuzz, crate::proto::JobKind::Mutation] {
            let mut batch = assignment.clone();
            batch.job.as_mut().unwrap().kind = i32::from(kind);
            assert_eq!(target(&batch), None);
        }
        let mut release = assignment.clone();
        release.run.as_mut().unwrap().ref_name = "refs/heads/release/v1".to_owned();
        assert_eq!(target(&release), None);
        release.cache_push_branches.push("release/v1".to_owned());
        assert_eq!(target(&release).as_deref(), Some("builds"));
        release.run.as_mut().unwrap().ref_name = "refs/tags/release/v1".to_owned();
        assert_eq!(target(&release), None);

        let mut mismatched = assignment.clone();
        mismatched.lease_id += 1;
        assert_eq!(crate::job::cache_push_target(mismatched), None);
        let mut mismatched = assignment.clone();
        mismatched.job.as_mut().unwrap().run_id += 1;
        assert_eq!(crate::job::cache_push_target(mismatched), None);
        let mut mismatched = assignment.clone();
        mismatched.run.as_mut().unwrap().project_id += 1;
        assert_eq!(crate::job::cache_push_target(mismatched), None);
        let mut pull_request = assignment.clone();
        pull_request.run.as_mut().unwrap().pr_number = Some(1);
        assert_eq!(crate::job::cache_push_target(pull_request), None);

        for name in [String::new(), "a..b".to_owned(), "a".repeat(65)] {
            let mut invalid = assignment.clone();
            invalid.project.as_mut().unwrap().cache_name = Some(name.clone());
            invalid.cache_push_name = Some(name);
            assert_eq!(crate::job::cache_push_target(invalid), None);
        }

        for (event, ref_name) in [
            (crate::proto::RunTriggerEvent::PullRequest, "refs/heads/trunk"),
            (crate::proto::RunTriggerEvent::PullRequest, "refs/pull/1/head"),
            (crate::proto::RunTriggerEvent::Push, "refs/heads/main"),
            (crate::proto::RunTriggerEvent::Push, "refs/tags/trunk"),
            (crate::proto::RunTriggerEvent::Manual, "refs/heads/trunk"),
        ] {
            let run = assignment.run.as_mut().unwrap();
            run.trigger_event = i32::from(event);
            run.ref_name = ref_name.to_owned();
            assert_eq!(target(&assignment), None);
        }
    }

    fn context_for_steps(
        root: &std::path::Path,
        ci_toml: &str,
    ) -> (std::sync::Arc<crate::agent::Context>, String) {
        let author = root.join("author");
        let repos = root.join("repos");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(repos.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("ci.toml"), ci_toml).unwrap();
        git(&author, &["add", "ci.toml"]);
        git(&author, &["commit", "--quiet", "-m", "steps"]);
        let sha = git(&author, &["rev-parse", "HEAD"]);
        let bare = repos.join("lorenzolfm/flake-demo.git");
        git(
            root,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
        );
        let context = test_step_context(
            &root.join("state"),
            format!("file://{}", repos.display()),
            vec!["true".to_owned()],
            "nix".to_owned(),
        );
        (context, sha)
    }

    fn step_assignment(
        job_id: i64,
        sha: &str,
        name: &str,
        declared: &[&str],
        sent: &[(&str, &str)],
    ) -> crate::proto::LeasedJobAssignment {
        let mut assignment = test_assignment(job_id, 1, 100 + job_id, sha, None);
        let job = assignment.job.as_mut().unwrap();
        name.clone_into(&mut job.name);
        job.spec_json =
            serde_json::json!({ "ci_toml_step": name, "secrets": declared }).to_string();
        assignment.secrets = sent
            .iter()
            .map(|(name, value)| crate::proto::ResolvedSecret {
                name: (*name).to_owned(),
                value: value.as_bytes().to_vec(),
            })
            .collect();
        assignment
    }

    #[test]
    fn a_deploy_worker_refuses_every_job_but_a_trusted_step_with_secrets() {
        let sha = "a".repeat(40);
        let deploy = || step_assignment(1, &sha, "deploy", &["TOKEN"], &[("TOKEN", "fake")]);
        let refusal = |change: &dyn Fn(&mut crate::proto::Job, &mut crate::proto::Run)| {
            let mut assignment = deploy();
            change(assignment.job.as_mut().unwrap(), assignment.run.as_mut().unwrap());
            crate::job::deploy_refusal(&assignment)
        };
        assert_eq!(refusal(&|_, _| {}), None);
        assert_eq!(refusal(&|_, run| run.ref_name = "refs/tags/v1".to_owned()), None);

        for kind in [
            crate::proto::JobKind::NixEval,
            crate::proto::JobKind::NixBuild,
            crate::proto::JobKind::Fuzz,
            crate::proto::JobKind::Mutation,
            crate::proto::JobKind::Unspecified,
        ] {
            let refused = refusal(&|job, _| job.kind = i32::from(kind));
            assert_eq!(refused, Some("the job is not a step"), "{kind:?}");
        }
        for spec in [
            "{}",
            "not json",
            r#"{"ci_toml_step":"deploy"}"#,
            r#"{"ci_toml_step":"deploy","secrets":[]}"#,
            r#"{"command":["true"]}"#,
            r#"{"command":["true"],"secrets":["TOKEN"]}"#,
        ] {
            let refused = refusal(&|job, _| spec.clone_into(&mut job.spec_json));
            assert_eq!(
                refused,
                Some("the job is not a ci.toml step that declares secrets"),
                "{spec}"
            );
        }
        let untrusted = Some("the job's run may not receive project secrets");
        let pull_request = i32::from(crate::proto::RunTriggerEvent::PullRequest);
        assert_eq!(refusal(&|_, run| run.trigger_event = pull_request), untrusted);
        assert_eq!(refusal(&|_, run| run.pr_number = Some(7)), untrusted);
        assert_eq!(refusal(&|_, run| run.ref_name = "refs/pull/7/head".to_owned()), untrusted);
        let mut nameless = deploy();
        nameless.run = None;
        assert!(crate::job::deploy_refusal(&nameless).is_some());
    }

    #[test]
    fn a_deploy_worker_prepares_only_a_step_with_secrets_of_a_push_to_the_default_branch() {
        let refusal = |change: &dyn Fn(
            &mut crate::proto::Job,
            &mut crate::proto::Run,
            &mut crate::proto::Project,
        )| {
            let crate::proto::LeasedJobAssignment { mut job, mut run, mut project, .. } =
                step_assignment(1, &"a".repeat(40), "deploy", &["TOKEN"], &[]);
            let job_id = job.as_ref().unwrap().id;
            change(job.as_mut().unwrap(), run.as_mut().unwrap(), project.as_mut().unwrap());
            let answer = crate::proto::GetPrepareResponse { job, run, project, clone_token: None };
            crate::job::accept_prepare(job_id, answer).err()
        };
        assert_eq!(refusal(&|_, _, _| {}), None);

        assert_eq!(refusal(&|job, _, _| job.id += 1), Some("the answer is about another job"));
        let build = i32::from(crate::proto::JobKind::NixBuild);
        assert_eq!(refusal(&|job, _, _| job.kind = build), Some("the job is not a step"));
        for spec in
            ["not json", r#"{"ci_toml_step":"deploy"}"#, r#"{"command":["true"],"secrets":["A"]}"#]
        {
            assert_eq!(
                refusal(&|job, _, _| spec.clone_into(&mut job.spec_json)),
                Some("the job is not a ci.toml step that declares secrets"),
                "{spec}"
            );
        }

        let untrusted = Some("the job's run is not a push to the project's default branch");
        for event in [
            crate::proto::RunTriggerEvent::PullRequest,
            crate::proto::RunTriggerEvent::Manual,
            crate::proto::RunTriggerEvent::Schedule,
            crate::proto::RunTriggerEvent::Unspecified,
        ] {
            let refused = refusal(&|_, run, _| run.trigger_event = i32::from(event));
            assert_eq!(refused, untrusted, "{event:?}");
        }
        for ref_name in ["refs/heads/release", "refs/heads/main2", "refs/tags/main", "main"] {
            let refused = refusal(&|_, run, _| ref_name.clone_into(&mut run.ref_name));
            assert_eq!(refused, untrusted, "{ref_name}");
        }
        assert_eq!(refusal(&|_, run, _| run.pr_number = Some(7)), untrusted);
        assert_eq!(refusal(&|_, _, project| project.default_branch.clear()), untrusted);
        assert_eq!(refusal(&|job, _, _| job.run_id += 1), untrusted);
        assert_eq!(refusal(&|_, _, project| project.id += 1), untrusted);
        let nothing = crate::proto::GetPrepareResponse::default();
        assert!(crate::job::accept_prepare(1, nothing).is_err());
    }

    #[test]
    fn the_outcome_of_a_prepare_command_hides_the_clone_token() {
        let token = crate::secrets::SecretValue::new("ghs_CloneTokenOfAPrepare0123");
        let masker = crate::secrets::SecretMasker::from_secrets([&token]).unwrap();
        let summary = || "git said ghs_CloneTokenOfAPrepare0123".to_owned();
        for ending in [crate::job::failed(None, summary()), crate::job::infra_failed(summary())] {
            assert_eq!(
                crate::job::prepare_outcome(ending, &masker, None),
                crate::prepare::Outcome::Failed("git said [REDACTED]".to_owned())
            );
        }
    }

    #[tokio::test]
    async fn a_worker_is_busy_while_a_prepare_command_runs() {
        let root = std::env::temp_dir().join(format!("garimpo-busy-{}", uuid::Uuid::new_v4()));
        let tool = || "nonexistent-tool".to_owned();
        let context = test_context(&root, "file:///nonexistent".to_owned(), tool(), tool());
        assert!(!context.is_busy());
        let preparation = context.prepares.choose(&[1]).unwrap();
        assert!(context.is_busy());
        drop(preparation);
        assert!(!context.is_busy());
        context.active_jobs.store(1, std::sync::atomic::Ordering::Relaxed);
        assert!(context.is_busy());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn a_deploy_worker_builds_with_the_public_nix_cache_only() {
        let root = std::env::temp_dir().join(format!("garimpo-deploy-{}", uuid::Uuid::new_v4()));
        let ci_toml = r#"
            [[steps]]
            name = "deploy"
            command = 'test -n "$TOKEN" && printf "config=%s\n" "$NIX_CONFIG"'
            secrets = ["TOKEN"]
        "#;
        let (mut context, sha) = context_for_steps(&root, ci_toml);
        std::sync::Arc::get_mut(&mut context).unwrap().options.role = crate::options::Role::Deploy;
        let mut assignment =
            step_assignment(1, &sha, "deploy", &["TOKEN"], &[("TOKEN", "fake-token")]);
        assignment.project.as_mut().unwrap().cache_name = Some("main".to_owned());
        assignment.cache_substituter = Some(crate::proto::CacheSubstituter {
            url: "http://cache.test/cache/main".to_owned(),
            public_key: format!("main:{}=", "A".repeat(43)),
        });
        assignment.cache_push_name = Some("main".to_owned());
        assignment.cache_upstream_public_keys = vec!["key".to_owned()];
        assignment.cache_machines = vec![crate::proto::CacheMachine {
            name: "desktop".to_owned(),
            public_key: format!("desktop-1:{}=", "A".repeat(43)),
            access: Some(crate::proto::cache_machine::Access::ServedUrl(
                "http://cache.test/cache/main/machines/desktop".to_owned(),
            )),
        }];
        let (ending, _, logs) = execute_assignment(&context, &assignment).await;
        assert!(
            matches!(
                ending,
                crate::job::Ending::Complete(
                    crate::proto::complete_job_request::Outcome::Succeeded(_)
                )
            ),
            "{logs}"
        );
        assert!(logs.contains("config=substituters = https://cache.nixos.org/"), "{logs}");
        assert!(!logs.contains("cache.test"), "{logs}");

        drop(std::fs::remove_dir_all(&root));
        crate::job::forget_caches(&mut assignment);
        assert!(assignment.cache_substituter.is_none());
        assert!(assignment.cache_push_name.is_none());
        assert_eq!(assignment.cache_upstream_public_keys, Vec::<String>::new());
        assert_eq!(assignment.cache_machines, Vec::new());
    }

    const ADVISORY_FETCH_FAILS: &str = concat!(
        "echo '2026-12-22 02:41:56 [ERROR] failed to fetch advisory database ",
        "https://github.com/RustSec/advisory-db with cli: failed to clone' >&2; ",
        "echo \"fatal: unable to access 'https://github.com/RustSec/advisory-db/': ",
        "Failed to connect to github.com:443 after 134028 ms\" >&2; ",
    );

    #[tokio::test]
    async fn a_step_that_only_failed_on_a_fetch_runs_again_and_the_log_says_so() {
        let root = std::env::temp_dir().join(format!("garimpo-refetch-{}", uuid::Uuid::new_v4()));
        let ci_toml = format!(
            "[[steps]]\nname = \"deny\"\ncommand = \"\"\"\n\
             echo 'one try' >> \"$GARIMPO_STEP_SUMMARY\"\n\
             if mkdir ../tried; then {ADVISORY_FETCH_FAILS}exit 1; fi\n\"\"\"\n"
        );
        let (context, sha) = context_for_steps(&root, &ci_toml);
        let assignment = step_assignment(1, &sha, "deny", &[], &[]);
        let (ending, _, logs) = execute_assignment(&context, &assignment).await;
        let crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
            succeeded,
        )) = ending
        else {
            panic!("expected the second try to pass, got {ending:?}, logs:\n{logs}");
        };
        let summary = succeeded.summary_markdown.unwrap();
        assert_eq!(summary.matches("one try").count(), 1, "{summary}");
        assert!(logs.contains("`step deny` try 1 failed: Failed to connect"), "{logs}");
        assert!(logs.contains("try 2 starts in 5s"), "{logs}");

        drop(std::fs::remove_dir_all(&root));
    }

    #[tokio::test]
    async fn a_step_that_may_not_run_again_is_marked_as_a_network_failure_but_runs_once() {
        let with_secret: (&str, &[&str], &[(&str, &str)]) =
            ("secrets = [\"TOKEN\"]", &["TOKEN"], &[("TOKEN", "fake-token")]);
        for (setting, planned, given) in [with_secret, ("safe_to_retry = false", &[], &[])] {
            let root =
                std::env::temp_dir().join(format!("garimpo-marked-{}", uuid::Uuid::new_v4()));
            let ci_toml = format!(
                "[[steps]]\nname = \"deploy\"\n{setting}\ncommand = \"\"\"\n\
                 echo deploying\n{ADVISORY_FETCH_FAILS}exit 1\n\"\"\"\n"
            );
            let (context, sha) = context_for_steps(&root, &ci_toml);
            let assignment = step_assignment(1, &sha, "deploy", planned, given);
            let (ending, _, logs) = execute_assignment(&context, &assignment).await;
            let crate::job::Ending::Complete(
                crate::proto::complete_job_request::Outcome::InfraFailed(failed),
            ) = ending
            else {
                panic!("{setting}: expected a network failure, got {ending:?}, logs:\n{logs}");
            };
            assert!(failed.network_failure, "{setting}");
            let summary = failed.summary_markdown.unwrap();
            assert!(
                summary.starts_with(
                    "Network failure: `step deploy` could not fetch the advisory database after \
                     1 try"
                ),
                "{setting}: {summary}"
            );
            assert_eq!(logs.matches("deploying").count(), 1, "{setting}: {logs}");

            drop(std::fs::remove_dir_all(&root));
        }
    }

    #[tokio::test]
    async fn a_step_with_secrets_keeps_its_summary_workspace_after_checkout_alone() {
        let root =
            std::env::temp_dir().join(format!("garimpo-secret-summary-{}", uuid::Uuid::new_v4()));
        let ci_toml = r#"
            [[steps]]
            name = "deploy"
            command = """
printf '## Deploy\n\nToken: %s\n' "$TOKEN" >> "$GARIMPO_STEP_SUMMARY"
printf 'Deployed with %s\n' "$TOKEN" > "$GARIMPO_ANNOTATIONS_DIR/success.deploy.md"
"""
            secrets = ["TOKEN"]
        "#;
        let (context, sha) = context_for_steps(&root, ci_toml);
        let assignment =
            step_assignment(1, &sha, "deploy", &["TOKEN"], &[("TOKEN", "top-secret-deploy-token")]);
        let (ending, _, logs) = execute_assignment(&context, &assignment).await;
        let crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
            succeeded,
        )) = ending
        else {
            panic!("expected step with secrets to succeed, got {ending:?}, logs:\n{logs}");
        };
        let summary = succeeded.summary_markdown.expect("distilled step summary");
        assert!(summary.contains("## Deploy"), "{summary}");
        assert!(summary.contains("#### [SUCCESS] `deploy`"), "{summary}");
        assert!(summary.contains("[REDACTED]"), "{summary}");
        assert!(!summary.contains("top-secret-deploy-token"), "{summary}");

        drop(std::fs::remove_dir_all(&root));
    }

    #[tokio::test]
    async fn only_a_step_that_replaces_its_deploy_worker_makes_that_worker_wait() {
        let ci_toml = r#"
            [[steps]]
            name = "deploy"
            command = 'echo "file=${GARIMPO_REPLACES_WORKER:-none}"'
            secrets = ["TOKEN"]
            [[steps]]
            name = "replace"
            command = 'touch "$GARIMPO_REPLACES_WORKER"; exit 3'
            secrets = ["TOKEN"]
        "#;
        let ordinary = || crate::options::Role::Server(crate::node::Config::default());
        for (role, step, waits) in [
            (ordinary(), "deploy", false),
            (ordinary(), "replace", false),
            (crate::options::Role::Deploy, "deploy", false),
            (crate::options::Role::Deploy, "replace", true),
        ] {
            let is_deploy_worker = role == crate::options::Role::Deploy;
            let scratch = crate::nix::TempDirGuard::create("garimpo-replaces-worker").unwrap();
            let (mut context, sha) = context_for_steps(scratch.path(), ci_toml);
            std::sync::Arc::get_mut(&mut context).unwrap().options.role = role;
            let assignment = step_assignment(1, &sha, step, &["TOKEN"], &[("TOKEN", "fake")]);
            let (_, _, logs) = execute_assignment(&context, &assignment).await;
            assert_eq!(context.gate.is_vetoed(), waits, "{logs}");
            assert_eq!(logs.contains("replaces this worker"), waits, "{logs}");
            if step == "deploy" {
                assert_eq!(logs.contains("file=none"), !is_deploy_worker, "{logs}");
            }
        }
    }

    #[tokio::test]
    async fn an_evaluation_fails_when_the_deploy_misses_a_step() {
        let ci_toml = r#"
[nix]
enabled = false
[[steps]]
name = "lint"
command = "true"
[[steps]]
name = "deploy"
command = "true"
secrets = ["TOKEN"]
when = { event = ["push"], branch = ["main"] }
"#;
        let root = crate::nix::TempDirGuard::create("garimpo-deploy-gates").unwrap();
        let (context, sha) = context_for_steps(root.path(), ci_toml);
        for (job_id, event, ref_name) in [
            (1, crate::proto::RunTriggerEvent::Push, "refs/heads/main"),
            (2, crate::proto::RunTriggerEvent::PullRequest, "refs/pull/7/head"),
        ] {
            let mut assignment = test_assignment(job_id, 1, 100 + job_id, &sha, None);
            assignment.job.as_mut().unwrap().kind = i32::from(crate::proto::JobKind::NixEval);
            let run = assignment.run.as_mut().unwrap();
            run.trigger_event = i32::from(event);
            ref_name.clone_into(&mut run.ref_name);
            let (ending, _, log) = execute_assignment(&context, &assignment).await;
            let (kind, _, text) = summary(&ending);
            assert_eq!(kind, "failed", "{log}");
            assert!(text.contains("step `deploy` has secrets"), "{text}");
            assert!(text.contains("does not need `lint`."), "{text}");
        }
    }

    #[tokio::test]
    async fn an_evaluation_reports_the_checks_that_nix_when_skips() {
        const CONDITIONS: &str = r#"
[nix.when."checks.{system}.boot"]
event = ["push"]
branch = ["main"]
[nix.when.worker]
paths = ["worker/**"]
"#;
        let scratch = crate::nix::TempDirGuard::create("garimpo-nix-when").unwrap();
        let root = scratch.path();
        let author = root.join("author");
        let repos = root.join("repos");
        std::fs::create_dir_all(author.join("worker")).unwrap();
        std::fs::create_dir_all(repos.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        let commit = |path: &str, text: &str| {
            std::fs::write(author.join(path), text).unwrap();
            git(&author, &["add", "--all"]);
            git(&author, &["commit", "--quiet", "-m", path]);
            git(&author, &["rev-parse", "HEAD"])
        };
        commit("flake.nix", "{ outputs = _: {}; }\n");
        let base = commit("ci.toml", CONDITIONS);
        let docs = commit("README.md", "docs\n");
        let code = commit("worker/main.rs", "fn main() {}\n");
        let misnamed = commit("ci.toml", &CONDITIONS.replace("}.boot", "}.bot"));
        let origin = repos.join("lorenzolfm/flake-demo.git");
        git(
            root,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &origin.to_string_lossy()],
        );
        git(&origin, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

        let host = crate::HostInfo::detect().unwrap().nix_system();
        let store = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let lines = ["boot", "lint", "worker"].map(|name| {
            let line = serde_json::json!({
                "attr": name,
                "drvPath": format!("{store}-{name}.drv"),
                "outputs": { "out": format!("{store}-{name}") },
                "system": host.as_str(),
            });
            format!("echo '{line}'\n")
        });
        let fake_eval = root.join("fake-eval");
        write_executable(&fake_eval, &format!("#!/bin/sh\n{}", lines.concat()));
        let server = spawn_mock_artifact_server().await;
        let mut context = test_context(
            &root.join("state"),
            format!("file://{}", repos.display()),
            "nix".to_owned(),
            fake_eval.display().to_string(),
        );
        context.client = server.client.clone();
        crate::nix::roots::install_fake_store(root, &mut context.runtime_env).unwrap();

        let pull = (crate::proto::RunTriggerEvent::PullRequest, "refs/pull/7/head");
        let push = (crate::proto::RunTriggerEvent::Push, "refs/heads/main");
        let missing = "1".repeat(40);
        let by_event = "skipping flake check `boot` (the run's event does not match when.event)";
        let by_paths = "skipping flake check `worker` (no changed file matches when.paths)";
        for (job_id, (event, ref_name), base, head, expected) in [
            (1, pull, &base, &docs, vec![by_event, by_paths]),
            (2, pull, &base, &code, vec![by_event]),
            (3, pull, &missing, &docs, vec![by_event]),
            (4, push, &base, &docs, vec![]),
        ] {
            let mut assignment = test_assignment(job_id, 1, 100 + job_id, head, Some(true));
            assignment.job.as_mut().unwrap().kind = i32::from(crate::proto::JobKind::NixEval);
            let run = assignment.run.as_mut().unwrap();
            run.base_sha = Some(base.clone());
            run.trigger_event = i32::from(event);
            ref_name.clone_into(&mut run.ref_name);
            let (ending, _, log) = execute_assignment(&context, &assignment).await;
            let (kind, _, text) = summary(&ending);
            assert_eq!(kind, "succeeded", "{job_id}: {text}\n{log}");
            let skipped: Vec<&str> =
                log.lines().filter_map(|line| Some(&line[line.find("skipping ")?..])).collect();
            assert_eq!(skipped, expected, "{job_id}: {log}");
            let queued = 3 - expected.len();
            assert!(log.contains(&format!("queued {queued} job(s): {queued} flake check(s)")));
            let reported = std::mem::take(&mut *server.state.reported.lock().unwrap());
            assert_eq!(reported.len(), 3, "{job_id}");
            let reasons = reported.iter().filter(|job| job.spec_json.contains("skip_reason"));
            assert_eq!(reasons.count(), expected.len(), "{job_id}");
        }

        let mut assignment = test_assignment(5, 1, 105, &misnamed, Some(true));
        assignment.job.as_mut().unwrap().kind = i32::from(crate::proto::JobKind::NixEval);
        let (ending, _, log) = execute_assignment(&context, &assignment).await;
        let (kind, _, text) = summary(&ending);
        assert_eq!(kind, "failed", "{log}");
        assert!(text.contains("nix.when names \"checks.{system}.bot\""), "{text}");
        assert!(server.state.reported.lock().unwrap().is_empty());
    }

    async fn execute_assignment(
        context: &crate::agent::Context,
        assignment: &crate::proto::LeasedJobAssignment,
    ) -> (crate::job::Ending, crate::job::ExecutionStats, String) {
        let job = assignment.job.clone().unwrap();
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let scratch = context.jobs_dir.join(format!("step-{}", job.id));
        let mut turn = context.local_work.share().await;
        let (ending, stats) = crate::job::execute(
            context,
            assignment,
            None,
            &job,
            &scratch,
            &mut turn,
            &logs,
            &mut stopper,
        )
        .await;
        let masked = crate::job::mask_ending(ending, &logs.masker());
        drop(logs);
        let mut log = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log.extend_from_slice(&bytes);
        }
        (masked, stats, String::from_utf8(log).unwrap())
    }

    #[cfg(target_os = "linux")]
    #[tokio::test(flavor = "multi_thread")]
    async fn gives_a_step_only_the_secrets_it_lists_and_masks_them() {
        const DEPLOY: &str = "fake-deploy-credential-01";
        const OTHER: &str = "fake-other-credential-02";
        let root = std::env::temp_dir().join(format!("garimpo-secrets-{}", uuid::Uuid::new_v4()));
        let (context, sha) = context_for_steps(
            &root,
            r#"
[[steps]]
name = "deploy"
secrets = ["DEPLOY_TOKEN"]
command = """
[ "$DEPLOY_TOKEN" = "fake-deploy-""credential-01" ] && echo GOT_IT
env | grep -c '^OTHER_TOKEN=' || echo NO_OTHER
printf 'split fake-deploy-'; sleep 0.3; printf 'credential-01 end\\n'
echo "::error file=ci.toml,line=1::leaked $DEPLOY_TOKEN"
exit 3
"""

[[steps]]
name = "lint"
command = "env | grep -E '^(DEPLOY|OTHER)_TOKEN=' || echo NO_SECRETS"
"#,
        );
        let sent = [("DEPLOY_TOKEN", DEPLOY), ("OTHER_TOKEN", OTHER)];

        let deploy = step_assignment(1, &sha, "deploy", &["DEPLOY_TOKEN"], &sent);
        let (ending, stats, log) = execute_assignment(&context, &deploy).await;
        assert_eq!(summary(&ending).1, Some(3), "{log}");
        assert!(log.contains("GOT_IT"), "{log}");
        assert!(log.contains("NO_OTHER"), "{log}");
        assert!(log.contains("split [REDACTED] end"), "{log}");
        assert!(!log.contains(DEPLOY), "{log}");
        let annotations = stats.summary_json.unwrap();
        assert!(annotations.contains("leaked [REDACTED]"), "{annotations}");
        assert!(!annotations.contains(DEPLOY), "{annotations}");
        let env = stats.executed.unwrap().env;
        assert!(env.iter().any(|(key, _)| key == "PATH"));
        assert!(env.iter().all(|(key, value)| key != "DEPLOY_TOKEN" && !value.contains(DEPLOY)));

        let lint = step_assignment(2, &sha, "lint", &[], &sent);
        let (ending, _, log) = execute_assignment(&context, &lint).await;
        assert_eq!(summary(&ending).0, "succeeded", "{log}");
        assert!(log.contains("NO_SECRETS"), "{log}");

        let missing = step_assignment(3, &sha, "deploy", &["DEPLOY_TOKEN"], &sent[1..]);
        let (ending, stats, log) = execute_assignment(&context, &missing).await;
        assert_eq!(
            summary(&ending).2,
            "Step `deploy` needs secret `DEPLOY_TOKEN`, which the project does not have for \
             `refs/heads/main`."
        );
        assert!(stats.build_duration.is_none());
        assert!(!log.contains("GOT_IT"), "{log}");

        let unplanned = step_assignment(4, &sha, "deploy", &[], &sent);
        let (ending, stats, _) = execute_assignment(&context, &unplanned).await;
        assert!(summary(&ending).2.contains("names other secrets"));
        assert!(stats.build_duration.is_none());

        let mut pull_request = step_assignment(5, &sha, "deploy", &["DEPLOY_TOKEN"], &sent);
        let run = pull_request.run.as_mut().unwrap();
        run.trigger_event = i32::from(crate::proto::RunTriggerEvent::PullRequest);
        let (ending, stats, _) = execute_assignment(&context, &pull_request).await;
        assert!(summary(&ending).2.contains("which a pull request run never gets"));
        assert!(stats.build_duration.is_none());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn masks_secrets_in_the_summary_of_every_outcome() {
        let secret = crate::secrets::SecretValue::new("fake-summary-credential");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let text = format!("Could not upload artifact `out/{}`.", secret.expose());
        for ending in [
            crate::job::failed(Some(1), text.clone()),
            crate::job::infra_failed(text.clone()),
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
                crate::proto::JobSucceededInput { summary_markdown: Some(text.clone()) },
            )),
        ] {
            let sent = format!("{:?}", crate::job::mask_ending(ending, &masker));
            assert!(sent.contains("out/[REDACTED]"), "{sent}");
            assert!(!sent.contains(secret.expose()), "{sent}");
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_pull_request_step_never_runs_beside_a_step_with_secrets() {
        async fn wait_for(path: std::path::PathBuf) {
            tokio::time::timeout(std::time::Duration::from_secs(30), async {
                while !path.exists() {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        }
        fn is_running(pid_file: &std::path::Path) -> bool {
            let pid = std::fs::read_to_string(pid_file).unwrap().trim().parse().unwrap();
            let pid = rustix::process::Pid::from_raw(pid).unwrap();
            rustix::process::test_kill_process(pid).is_ok()
        }

        let root = std::env::temp_dir().join(format!("garimpo-alone-{}", uuid::Uuid::new_v4()));
        let dir = root.display();
        let (context, sha) = context_for_steps(
            &root,
            &format!(
                r#"
[[steps]]
name = "pull-request"
command = ["bash", "-c", """
set -m
sleep 600 > /dev/null 2>&1 &
echo $! > {dir}/pr-orphan
touch {dir}/pr-started
while [ ! -e {dir}/pr-release ]; do sleep 0.05; done
touch {dir}/pr-ended
"""]

[[steps]]
name = "deploy"
secrets = ["DEPLOY_TOKEN"]
command = ["bash", "-c", """
touch {dir}/deploy-started
[ -e {dir}/pr-ended ] || exit 4
kill -0 $(cat {dir}/pr-orphan) 2> /dev/null && exit 5
set -m
sleep 600 > /dev/null 2>&1 &
echo $! > {dir}/deploy-orphan
"""]

[[steps]]
name = "late"
command = "touch {dir}/late-started"
"#
            ),
        );
        let backend = MockJobBackend::default();
        let start = |assignment: crate::proto::LeasedJobAssignment| {
            let context = std::sync::Arc::clone(&context);
            let backend = backend.clone();
            tokio::spawn(async move {
                let turn = context.local_work.share().await;
                crate::job::run_with_backend(&context, assignment, turn, backend).await;
            })
        };

        let mut pull_request = step_assignment(1, &sha, "pull-request", &[], &[]);
        let run = pull_request.run.as_mut().unwrap();
        run.trigger_event = i32::from(crate::proto::RunTriggerEvent::PullRequest);
        let pull_request = start(pull_request);
        wait_for(root.join("pr-started")).await;
        assert!(is_running(&root.join("pr-orphan")));

        let secret = [("DEPLOY_TOKEN", "fake-deploy-credential-01")];
        let deploy = start(step_assignment(2, &sha, "deploy", &["DEPLOY_TOKEN"], &secret));
        wait_for(context.jobs_dir.join("job-2-lease-1/src/ci.toml")).await;
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let late = start(step_assignment(3, &sha, "late", &[], &[]));
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert!(!root.join("deploy-started").exists());
        assert!(!root.join("late-started").exists());

        std::fs::write(root.join("pr-release"), "").unwrap();
        for job in [pull_request, deploy, late] {
            job.await.unwrap();
        }
        let completed = backend.completed_requests();
        assert_eq!(completed.len(), 3);
        for request in completed {
            assert!(
                matches!(
                    request.outcome,
                    Some(crate::proto::complete_job_request::Outcome::Succeeded(_))
                ),
                "{request:?}"
            );
        }
        assert!(root.join("late-started").exists());
        assert!(!is_running(&root.join("deploy-orphan")), "a step's process outlived its secrets");
        assert!(!context.jobs_dir.join("job-2-lease-1").exists());
        assert!(!context.shutdown.is_cancelled());

        std::fs::remove_dir_all(&root).unwrap();
    }

    fn setup_flake_bare_repo(root: &std::path::Path) -> (String, String) {
        let author = root.join("author");
        let repos = root.join("repos");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(repos.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        git(&author, &["add", "flake.nix"]);
        git(&author, &["commit", "--quiet", "-m", "init"]);
        let sha = git(&author, &["rev-parse", "HEAD"]);
        let bare = repos.join("lorenzolfm/flake-demo.git");
        git(
            root,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
        );
        (format!("file://{}", repos.display()), sha)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_job_keeps_the_machine_awake_until_its_result_is_reported() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = std::env::temp_dir().join(format!("garimpo-awake-job-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let (git_base, sha) = setup_flake_bare_repo(&root);
        let pid_file = root.join("caffeinate.pid");
        let caffeinate = root.join("fake-caffeinate");
        let script = format!("#!/bin/sh\necho $$ > '{}'\nexec sleep 60\n", pid_file.display());
        std::fs::write(&caffeinate, script).unwrap();
        std::fs::set_permissions(&caffeinate, std::fs::Permissions::from_mode(0o755)).unwrap();
        let wait = format!("while [ ! -s '{}' ]; do sleep 0.05; done", pid_file.display());
        let mut context = test_step_context(
            &root.join("state"),
            git_base,
            vec!["sh".to_owned(), "-c".to_owned(), wait],
            "/nonexistent/garimpo-no-nix".to_owned(),
        );
        std::sync::Arc::get_mut(&mut context).unwrap().options.caffeinate_per_job =
            Some(caffeinate);
        let backend = MockJobBackend {
            caffeinate_pid_file: Some(pid_file.clone()),
            ..MockJobBackend::default()
        };
        crate::job::run_with_backend(
            &context,
            test_assignment(10, 1, 100, &sha, None),
            context.local_work.share().await,
            backend.clone(),
        )
        .await;
        assert_eq!(*backend.awake_at_completion.lock().unwrap(), [true]);
        assert!(!is_process_alive(&pid_file));
        context.flake_probes.drain().await;
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn slow_nix_probe_runs_async_completes_fast_and_warms_worker_cache() {
        use std::os::unix::fs::PermissionsExt as _;

        let root =
            std::env::temp_dir().join(format!("garimpo-async-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let (git_base, sha) = setup_flake_bare_repo(&root);
        let calls_file = root.join("nix-calls.log");
        let release = root.join("release-probe");
        let fake_nix = root.join("fake-nix.sh");
        std::fs::write(
            &fake_nix,
            format!(
                "#!/bin/sh\nset -eu\nprintf '%s\\n' \"$6\" >> '{}'\n\
                 while [ ! -e '{}' ]; do sleep 0.05; done\nprintf 'true\\n'\n",
                calls_file.display(),
                release.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let state_dir = root.join("state");
        let context = test_step_context(
            &state_dir,
            git_base,
            vec!["rm".to_owned(), "flake.nix".to_owned()],
            fake_nix.to_string_lossy().into_owned(),
        );
        let backend = MockJobBackend::default();

        let job1 = test_assignment(10, 1, 100, &sha, None);
        crate::job::run_with_backend(
            &context,
            job1,
            context.local_work.share().await,
            backend.clone(),
        )
        .await;
        let overlapping = test_assignment(12, 3, 102, &sha, None);
        crate::job::run_with_backend(
            &context,
            overlapping,
            context.local_work.share().await,
            backend.clone(),
        )
        .await;
        let completed = backend.completed_requests();
        assert_eq!(completed.len(), 2);
        assert!(completed.iter().all(|request| {
            request.stats.as_ref().unwrap().root_flake_has_x86_64_linux_checks.is_none()
        }));
        assert_eq!(backend.flake_report_requests(), []);
        std::fs::write(&release, "").unwrap();
        context.flake_probes.drain().await;

        let mut reports = backend.flake_report_requests();
        reports.sort_by_key(|report| report.job_id);
        let receipts: Vec<_> = reports.iter().map(|r| (r.job_id, r.lease_id)).collect();
        assert_eq!(receipts, [(10, 1), (12, 3)]);
        assert!(reports.iter().all(|r| r.root_flake_has_x86_64_linux_checks == Some(true)));
        assert!(!context.jobs_dir.join("job-10-lease-1").exists());
        assert!(!context.jobs_dir.join("job-12-lease-3").exists());
        let calls = std::fs::read_to_string(&calls_file).unwrap();
        assert_eq!(calls.lines().count(), 1);
        assert!(calls.trim().starts_with("git+file://"));
        assert!(calls.trim().ends_with(&format!(".git?rev={sha}#.")));

        let job2 = test_assignment(11, 2, 101, &sha, None);
        crate::job::run_with_backend(
            &context,
            job2,
            context.local_work.share().await,
            backend.clone(),
        )
        .await;
        context.flake_probes.drain().await;

        let completed_reqs = backend.completed_requests();
        assert_eq!(completed_reqs.len(), 3);
        assert_eq!(
            completed_reqs[2].stats.as_ref().and_then(|s| s.root_flake_has_x86_64_linux_checks),
            Some(true)
        );
        assert_eq!(backend.flake_report_requests().len(), 2);
        let calls_after = std::fs::read_to_string(&calls_file).unwrap();
        assert_eq!(calls_after.lines().count(), 1, "cache hit must spawn zero nix processes");
        assert!(!context.jobs_dir.join("job-11-lease-2").exists());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn skips_nix_probe_when_assignment_run_already_has_flake_checks() {
        use std::os::unix::fs::PermissionsExt as _;

        let root =
            std::env::temp_dir().join(format!("garimpo-skip-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let (git_base, sha) = setup_flake_bare_repo(&root);
        let calls_file = root.join("nix-calls.log");
        let fake_nix = root.join("fake-nix.sh");
        std::fs::write(
            &fake_nix,
            format!("#!/bin/sh\necho called >> '{}'\nprintf 'true\\n'\n", calls_file.display()),
        )
        .unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let state_dir = root.join("state");
        let context = test_step_context(
            &state_dir,
            git_base,
            vec!["true".to_owned()],
            fake_nix.to_string_lossy().into_owned(),
        );
        let backend = MockJobBackend::default();

        let job = test_assignment(20, 1, 200, &sha, Some(true));
        crate::job::run_with_backend(
            &context,
            job,
            context.local_work.share().await,
            backend.clone(),
        )
        .await;
        context.flake_probes.drain().await;

        assert!(!calls_file.exists(), "known run flake checks must spawn zero nix processes");
        assert_eq!(backend.flake_report_requests(), []);
        assert!(!context.jobs_dir.join("job-20-lease-1").exists());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shutdown_cancels_running_background_probe_and_cleans_up_scratch() {
        use std::os::unix::fs::PermissionsExt as _;

        let root =
            std::env::temp_dir().join(format!("garimpo-shutdown-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let (git_base, sha) = setup_flake_bare_repo(&root);
        let started_marker = root.join("probe-started");
        let fake_nix = root.join("fake-nix-hang.sh");
        std::fs::write(
            &fake_nix,
            format!(
                "#!/bin/sh\ntouch '{}'\nsleep 30\nprintf 'true\\n'\n",
                started_marker.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let state_dir = root.join("state");
        let context = test_step_context(
            &state_dir,
            git_base,
            vec!["true".to_owned()],
            fake_nix.to_string_lossy().into_owned(),
        );
        let backend = MockJobBackend::default();

        let job = test_assignment(30, 1, 300, &sha, None);
        crate::job::run_with_backend(
            &context,
            job,
            context.local_work.share().await,
            backend.clone(),
        )
        .await;

        let wait_started = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !started_marker.exists() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(wait_started.is_ok(), "background probe did not start in time");

        let scratch = context.jobs_dir.join("job-30-lease-1");
        assert!(scratch.exists(), "scratch dir must be owned by running background probe");

        context.shutdown.cancel();
        tokio::time::timeout(std::time::Duration::from_secs(10), context.flake_probes.drain())
            .await
            .expect("shutdown must terminate a running probe before its 30s timeout");
        assert!(!scratch.exists(), "shutdown must remove transferred scratch dir");
        assert_eq!(backend.flake_report_requests(), []);

        std::fs::remove_dir_all(&root).unwrap();
    }

    fn write_executable(path: &std::path::Path, content: &str) {
        use std::os::unix::fs::PermissionsExt as _;

        std::fs::write(path, content).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetches_diverged_base_sha_exposes_garimpo_base_sha_and_blocks_secrets() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-base-sha-{}", uuid::Uuid::new_v4()));
        let author = scratch.join("author");
        let root = scratch.join("repos");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();

        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("common.txt"), "v1\n").unwrap();
        git(&author, &["add", "common.txt"]);
        git(&author, &["commit", "--quiet", "-m", "initial"]);

        git(&author, &["checkout", "--quiet", "-b", "pr-branch"]);
        std::fs::write(author.join("pr_only.txt"), "pr change\n").unwrap();
        std::fs::write(
            author.join("ci.toml"),
            concat!(
                "[[steps]]\n",
                "name = \"diff-check\"\n",
                "command = \"printf 'BASE=%s\\n' \\\"$GARIMPO_BASE_SHA\\\"; ",
                "git diff --name-only \\\"$GARIMPO_BASE_SHA...HEAD\\\" | LC_ALL=C sort; ",
                "env | grep -E '^(SUPER_SECRET|GARIMPO_WORKER_TOKEN)=' || echo NO_SECRETS\"\n",
                "\n",
                "[[steps]]\n",
                "name = \"wants-secret\"\n",
                "secrets = [\"SUPER_SECRET\"]\n",
                "command = \"echo should-never-run\"\n",
            ),
        )
        .unwrap();
        git(&author, &["add", "pr_only.txt", "ci.toml"]);
        git(&author, &["commit", "--quiet", "-m", "pr commit"]);
        let head_sha = git(&author, &["rev-parse", "HEAD"]);

        git(&author, &["checkout", "--quiet", "main"]);
        std::fs::write(author.join("main_diverged.txt"), "main moved ahead\n").unwrap();
        git(&author, &["add", "main_diverged.txt"]);
        git(&author, &["commit", "--quiet", "-m", "main diverged"]);
        let base_sha = git(&author, &["rev-parse", "HEAD"]);

        let bare = root.join("lorenzolfm/garimpo.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
        );
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

        let context = test_context(
            &scratch,
            format!("file://{}", root.display()),
            "nix".to_owned(),
            "nix-eval-jobs".to_owned(),
        );
        let project = crate::proto::Project {
            id: 1,
            slug: "garimpo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "garimpo".to_owned(),
            github_repo_id: Some(100),
            installation_id: Some(200),
            visibility: i32::from(crate::proto::ProjectVisibility::Private),
            mode: i32::from(crate::proto::ProjectMode::Gate),
            trust_policy: None,
            default_labels: vec!["homelab-2".to_owned()],
            config_override_toml: None,
            enabled: true,
            created_at: None,
            updated_at: None,
            managed_in_git: true,
            last_run_has_x86_64_linux_checks: None,
            cache_name: None,
            default_branch: "main".to_owned(),
            config_sync_error: None,
            config_sync_error_at: None,
            hold_bot_pull_requests: false,
        };
        let run = crate::proto::Run {
            ci_schedule: None,
            failure_cause: 0,
            id: 10,
            project_id: 1,
            trigger_event: i32::from(crate::proto::RunTriggerEvent::PullRequest),
            ref_name: "refs/pull/74/head".to_owned(),
            head_sha: head_sha.clone(),
            base_sha: Some(base_sha.clone()),
            pr_number: Some(74),
            actor: "lorenzolfm".to_owned(),
            state: i32::from(crate::proto::RunState::Running),
            cancel_reason: None,
            superseded_by_run_id: None,
            version: 1,
            annotations_version: 0,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            pr_sender_is_bot: None,
            pr_prior_human_push: None,
            activity: None,
            priority: i32::from(crate::proto::RunPriority::High),
            priority_reason: i32::from(crate::proto::RunPriorityReason::Push),
            root_flake_has_x86_64_linux_checks: None,
            public_id: None,
            inputs: std::collections::HashMap::new(),
        };
        let job = crate::proto::Job {
            earlier_attempts: Vec::new(),
            failure_cause: 0,
            failure_line: None,
            retry_at: None,
            lost_on_workers: Vec::new(),
            lost_lease_terminal: false,
            id: 20,
            run_id: 10,
            name: "diff-check".to_owned(),
            kind: i32::from(crate::proto::JobKind::Step),
            depends_on: Vec::new(),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: vec!["homelab-2".to_owned()],
            spec_json: r#"{"ci_toml_step":"diff-check"}"#.to_owned(),
            state: i32::from(crate::proto::JobState::Running),
            attempt: 1,
            max_attempts: 1,
            worker_id: Some(1),
            lease_id: 1,
            lease_expires_at: None,
            github_check_run_id: None,
            replaced_by_run_id: None,
            reused_from_run_id: None,
            wait_reason: None,
            placement: None,
            network_failure: false,
            measured_size: None,
            expected_size: None,
            summary_markdown: None,
            exit_code: None,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            public_id: None,
        };
        let assignment = crate::proto::LeasedJobAssignment {
            expected_size: None,
            job: Some(job.clone()),
            run: Some(run.clone()),
            project: Some(project.clone()),
            lease_id: 1,
            lease_expires_at: None,
            secrets: vec![crate::proto::ResolvedSecret {
                name: "SUPER_SECRET".to_owned(),
                value: b"must-never-reach-step".to_vec(),
            }],
            clone_token: None,
            cache_push_name: None,
            cache_substituter: None,
            cache_machines: Vec::new(),
            assigned_cores: None,
            cache_upstream_public_keys: Vec::new(),
            cache_push_branches: Vec::new(),
            log_positions: true,
        };

        let job_scratch = context.jobs_dir.join("step-diff");
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let (ending, stats) = crate::job::execute(
            &context,
            &assignment,
            None,
            &job,
            &job_scratch,
            &mut context.local_work.share().await,
            &logs,
            &mut stopper,
        )
        .await;
        drop(logs);
        let mut log_bytes = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log_bytes.extend_from_slice(&bytes);
        }
        let log_text = String::from_utf8(log_bytes).unwrap();
        assert_eq!(summary(&ending).0, "succeeded", "{log_text}");
        assert!(stats.checkout_duration.is_some());
        assert!(stats.build_duration.is_some());
        assert!(log_text.contains(&format!("BASE={base_sha}")), "{log_text}");
        assert!(log_text.contains("ci.toml\npr_only.txt\n"), "{log_text}");
        assert!(!log_text.contains("main_diverged.txt"), "{log_text}");
        assert!(log_text.contains("NO_SECRETS"), "{log_text}");
        assert!(!log_text.contains("must-never-reach-step"), "{log_text}");

        let secret_job = crate::proto::Job {
            id: 21,
            name: "wants-secret".to_owned(),
            spec_json: r#"{"ci_toml_step":"wants-secret","secrets":["SUPER_SECRET"]}"#.to_owned(),
            ..job
        };
        let secret_assignment = crate::proto::LeasedJobAssignment {
            expected_size: None,
            job: Some(secret_job.clone()),
            ..assignment
        };
        let secret_scratch = context.jobs_dir.join("step-secret");
        let (logs_s, mut receiver_s) = crate::upload::channel();
        let mut stopper_s = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let (secret_ending, _) = crate::job::execute(
            &context,
            &secret_assignment,
            None,
            &secret_job,
            &secret_scratch,
            &mut context.local_work.share().await,
            &logs_s,
            &mut stopper_s,
        )
        .await;
        drop(logs_s);
        while receiver_s.recv().await.is_some() {}
        let (kind, _, msg) = summary(&secret_ending);
        assert_eq!(kind, "failed");
        assert_eq!(
            msg,
            "Step `wants-secret` needs secret `SUPER_SECRET`, which a pull request run never gets."
        );
        assert!(!secret_scratch.exists(), "the step fails before its checkout");

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn plans_eval_jobs_for_flake_checks_and_ci_toml_steps_with_when_filters() {
        let host = crate::HostInfo::detect().unwrap().nix_system();
        let eval_job = crate::proto::Job {
            earlier_attempts: Vec::new(),
            failure_cause: 0,
            failure_line: None,
            retry_at: None,
            lost_on_workers: Vec::new(),
            lost_lease_terminal: false,
            id: 1,
            run_id: 1,
            name: "nix-eval".to_owned(),
            kind: i32::from(crate::proto::JobKind::NixEval),
            depends_on: Vec::new(),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: vec!["homelab-2".to_owned()],
            spec_json: "{}".to_owned(),
            state: i32::from(crate::proto::JobState::Running),
            attempt: 1,
            max_attempts: 1,
            worker_id: Some(1),
            lease_id: 1,
            lease_expires_at: None,
            github_check_run_id: None,
            replaced_by_run_id: None,
            reused_from_run_id: None,
            wait_reason: None,
            placement: None,
            network_failure: false,
            measured_size: None,
            expected_size: None,
            summary_markdown: None,
            exit_code: None,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            public_id: None,
        };
        let discovered = vec![
            crate::nix::DiscoveredNixJob {
                job_name: "fmtRust".to_owned(),
                short_name: "fmtRust".to_owned(),
                flake_attr: format!("checks.{host}.fmtRust"),
                drv_path: "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-fmtRust.drv".to_owned(),
                derivation_name: "fmtRust".to_owned(),
                system: host,
                outputs: std::collections::BTreeMap::from([(
                    "out".to_owned(),
                    "/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-fmtRust".to_owned(),
                )]),
                cache_status: crate::nix::EvalCacheStatus::Cached,
                rebuild: false,
                required_system_features: Vec::new(),
                timeout_secs: None,
                eval_stats: None,
            },
            crate::nix::DiscoveredNixJob {
                job_name: "clippy".to_owned(),
                short_name: "clippy".to_owned(),
                flake_attr: format!("checks.{host}.clippy"),
                drv_path: "/nix/store/cccccccccccccccccccccccccccccccc-clippy.drv".to_owned(),
                derivation_name: "clippy".to_owned(),
                system: host,
                outputs: std::collections::BTreeMap::new(),
                cache_status: crate::nix::EvalCacheStatus::NotBuilt,
                rebuild: false,
                required_system_features: Vec::new(),
                timeout_secs: None,
                eval_stats: None,
            },
        ];
        let config = crate::config::CiConfig::parse_toml(concat!(
            "[[steps]]\n",
            "name = \"lint\"\n",
            "command = \"nix run .#dev -- lint --against $GARIMPO_BASE_SHA\"\n",
            "labels = [\"fast\"]\n",
            "\n",
            "[[steps]]\n",
            "name = \"release\"\n",
            "command = \"echo release\"\n",
            "[steps.when]\n",
            "event = [\"push\"]\n",
            "branch = [\"main\"]\n",
            "\n",
            "[[steps]]\n",
            "name = \"post-gate\"\n",
            "needs = [\"clippy\", \"lint\"]\n",
            "env.GARIMPO_SKIP_IF_NEWER_READY = \"true\"\n",
            "env.GARIMPO_PREPARE = \"nix build .#deploy\"\n",
            "secrets = [\"DEPLOY_TOKEN\", \"API_KEY\"]\n",
            "safe_to_retry = true\n",
            "command = \"echo ok\"\n",
        ))
        .unwrap();
        let pr_ctx = crate::config::RunContext {
            ref_name: "refs/pull/74/head".to_owned(),
            event: crate::config::TriggerEvent::PullRequest,
            inputs: std::collections::BTreeMap::new(),
            schedule: None,
        };
        let planned = crate::job::plan_eval_jobs(
            &eval_job,
            &discovered,
            &config,
            &pr_ctx,
            &crate::changed_files::ChangedFiles::Unknown,
            &crate::check_conditions::Skips::new(),
            crate::reuse_key::Context { base_sha: None, publishes_builds: false },
        )
        .unwrap();
        assert_eq!(planned.nix_count, 2);
        assert_eq!(planned.step_count, 2);
        assert_eq!(planned.skipped_steps, vec!["release".to_owned()]);
        let names: Vec<&str> = planned.jobs.iter().map(|job| job.name.as_str()).collect();
        assert_eq!(names, vec!["fmtRust", "clippy", "lint", "post-gate"]);
        let lint = planned.jobs.iter().find(|job| job.name == "lint").unwrap();
        assert_eq!(lint.required_labels, vec!["homelab-2".to_owned(), "fast".to_owned()]);
        assert_eq!(lint.spec_json, r#"{"ci_toml_step":"lint"}"#);
        let post_gate = planned.jobs.iter().find(|job| job.name == "post-gate").unwrap();
        assert_eq!(post_gate.depends_on, vec!["clippy".to_owned(), "lint".to_owned()]);
        assert_eq!(post_gate.max_attempts, Some(1));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&post_gate.spec_json).unwrap(),
            serde_json::json!({
                "ci_toml_step": "post-gate",
                "prepare": true,
                "safe_to_retry": true,
                "secrets": ["DEPLOY_TOKEN", "API_KEY"],
                "skip_if_newer_ready": true,
            })
        );

        let paths_cfg = crate::config::CiConfig::parse_toml(
            r#"
[[steps]]
name = "ios"
command = "true"
max_attempts = 3
allow_failure = true
needs = ["tag-only"]
when.paths = ["ios/**"]
[[steps]]
name = "tag-only"
command = "true"
when.event = ["tag"]
[[steps]]
name = "tag-only-ios"
command = "true"
when = { event = ["tag"], paths = ["ios/**"] }
[[steps]]
name = "after-ios"
command = "true"
needs = ["ios"]
when.status = "always"
[[steps]]
name = "docs"
command = "true"
when.paths = ["docs/**"]
"#,
        )
        .unwrap();
        let changed = crate::changed_files::ChangedFiles::Known(vec!["docs/a.md".to_owned()]);
        let paths_planned = crate::job::plan_eval_jobs(
            &eval_job,
            &[],
            &paths_cfg,
            &pr_ctx,
            &changed,
            &crate::check_conditions::Skips::new(),
            crate::reuse_key::Context { base_sha: None, publishes_builds: false },
        )
        .unwrap();
        assert_eq!(paths_planned.path_skipped_steps, ["ios"]);
        assert_eq!(paths_planned.skipped_steps, ["tag-only", "after-ios", "tag-only-ios"]);
        assert_eq!(paths_planned.step_count, 1);
        let specs: Vec<(&str, &str)> = paths_planned
            .jobs
            .iter()
            .map(|job| (job.name.as_str(), job.spec_json.as_str()))
            .collect();
        assert_eq!(
            specs,
            [
                ("docs", r#"{"ci_toml_step":"docs"}"#),
                ("ios", r#"{"ci_toml_step":"ios","skip_reason":"paths"}"#),
            ]
        );
        assert_eq!(paths_planned.jobs[1].depends_on, Vec::<String>::new());

        let gated_cfg = crate::config::CiConfig::parse_toml(
            r#"
[[steps]]
name = "after-clippy"
command = "true"
needs = ["clippy"]
[[steps]]
name = "after-that"
command = "true"
needs = ["after-clippy"]
when.status = "always"
[[steps]]
name = "after-fmt"
command = "true"
needs = ["fmtRust"]
"#,
        )
        .unwrap();
        let check_skips = crate::check_conditions::Skips::from([(
            "clippy".to_owned(),
            crate::config::OutputSkip::Branch,
        )]);
        let gated = crate::job::plan_eval_jobs(
            &eval_job,
            &discovered,
            &gated_cfg,
            &pr_ctx,
            &crate::changed_files::ChangedFiles::Unknown,
            &check_skips,
            crate::reuse_key::Context { base_sha: None, publishes_builds: false },
        )
        .unwrap();
        assert_eq!((gated.nix_count, gated.step_count), (1, 1));
        assert_eq!(gated.skipped_steps, ["after-clippy", "after-that"]);
        let names: Vec<&str> = gated.jobs.iter().map(|job| job.name.as_str()).collect();
        assert_eq!(names, ["fmtRust", "clippy", "after-fmt"]);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&gated.jobs[1].spec_json).unwrap(),
            serde_json::json!({
                "flake_attr": format!("checks.{host}.clippy"),
                "skip_reason": "branch",
            })
        );

        let recovery_cfg = crate::config::CiConfig::parse_toml(concat!(
            "[nix]\n",
            "enabled = false\n",
            "[[steps]]\n",
            "name = \"no-deps\"\n",
            "when = { status = \"on_failure\" }\n",
            "command = \"echo unreachable\"\n",
            "[[steps]]\n",
            "name = \"flaky\"\n",
            "retries = 2\n",
            "allow_failure = true\n",
            "command = \"echo flaky\"\n",
            "[[steps]]\n",
            "name = \"on-fail\"\n",
            "needs = [\"flaky\"]\n",
            "when = { status = \"on_failure\" }\n",
            "command = \"echo fail\"\n",
            "[[steps]]\n",
            "name = \"cleanup\"\n",
            "needs = [\"flaky\"]\n",
            "when = { status = \"always\" }\n",
            "command = \"echo cleanup\"\n",
        ))
        .unwrap();
        let recovery_planned = crate::job::plan_eval_jobs(
            &eval_job,
            &[],
            &recovery_cfg,
            &pr_ctx,
            &crate::changed_files::ChangedFiles::Unknown,
            &crate::check_conditions::Skips::new(),
            crate::reuse_key::Context { base_sha: None, publishes_builds: false },
        )
        .unwrap();
        assert_eq!(recovery_planned.skipped_steps, ["no-deps"]);
        let flaky = recovery_planned.jobs.iter().find(|job| job.name == "flaky").unwrap();
        assert_eq!(flaky.max_attempts, Some(3));
        let flaky_spec: serde_json::Value = serde_json::from_str(&flaky.spec_json).unwrap();
        assert_eq!(flaky_spec["ci_toml_step"], "flaky");
        assert_eq!(flaky_spec["allow_failure"], true);
        assert_eq!(flaky_spec["retries"], 2);
        assert!(flaky_spec.get("when_status").is_none());

        let on_fail = recovery_planned.jobs.iter().find(|job| job.name == "on-fail").unwrap();
        assert_eq!(on_fail.max_attempts, Some(1));
        let on_fail_spec: serde_json::Value = serde_json::from_str(&on_fail.spec_json).unwrap();
        assert_eq!(on_fail_spec["when_status"], "on_failure");
        assert!(on_fail_spec.get("allow_failure").is_none());

        let cleanup = recovery_planned.jobs.iter().find(|job| job.name == "cleanup").unwrap();
        let cleanup_spec: serde_json::Value = serde_json::from_str(&cleanup.spec_json).unwrap();
        assert_eq!(cleanup_spec["when_status"], "always");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nix_build_selects_drv_fast_path_and_falls_back_to_flake_attr() {
        let host = crate::HostInfo::detect().unwrap().nix_system();
        let spec = crate::nix::NixBuildJobSpec {
            flake_ref: ".".to_owned(),
            flake_attr: format!("checks.{host}.fmtRust"),
            drv_path: "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-fmtRust.drv".to_owned(),
            derivation_name: "fmtRust".to_owned(),
            system: host.as_str().to_owned(),
            outputs: std::collections::BTreeMap::from([(
                "out".to_owned(),
                "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-fmtRust".to_owned(),
            )]),
            cache_status: crate::nix::EvalCacheStatus::NotBuilt,
            rebuild: false,
            required_system_features: Vec::new(),
            timeout_secs: None,
        };
        assert_eq!(
            crate::job::select_nix_build_plan(&spec, true, None),
            crate::job::NixBuildPlan::FromDrv {
                drv_path: spec.drv_path.clone(),
                args: vec![
                    "build".to_owned(),
                    "--no-link".to_owned(),
                    "--print-build-logs".to_owned(),
                    format!("{}^*", spec.drv_path),
                ],
            }
        );
        assert_eq!(
            crate::job::select_nix_build_plan(
                &spec,
                false,
                Some(std::num::NonZeroU32::new(2).unwrap()),
            ),
            crate::job::NixBuildPlan::FromFlake {
                flake_attr: spec.flake_attr.clone(),
                args: vec![
                    "build".to_owned(),
                    "--no-link".to_owned(),
                    "--print-build-logs".to_owned(),
                    "--cores".to_owned(),
                    "2".to_owned(),
                    format!(".#{}", spec.flake_attr),
                ],
            }
        );

        let scratch =
            std::env::temp_dir().join(format!("garimpo-nix-build-{}", uuid::Uuid::new_v4()));
        let author = scratch.join("author");
        let root = scratch.join("repos");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("flake.nix"), "{}\n").unwrap();
        git(&author, &["add", "flake.nix"]);
        git(&author, &["commit", "--quiet", "-m", "flake"]);
        let head_sha = git(&author, &["rev-parse", "HEAD"]);
        let bare = root.join("lorenzolfm/garimpo.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
        );
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

        let fake_nix = scratch.join("fake-nix");
        write_executable(&fake_nix, "#!/bin/sh\necho \"FAKE_NIX_ARGS:$*\"\ntest -f flake.nix\n");

        let mut context = test_context(
            &scratch,
            format!("file://{}", root.display()),
            fake_nix.display().to_string(),
            "nix-eval-jobs".to_owned(),
        );
        crate::nix::roots::install_fake_store(&scratch, &mut context.runtime_env).unwrap();
        std::fs::write(scratch.join("missing"), "").unwrap();
        let project = crate::proto::Project {
            id: 1,
            slug: "garimpo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "garimpo".to_owned(),
            github_repo_id: Some(100),
            installation_id: Some(200),
            visibility: i32::from(crate::proto::ProjectVisibility::Private),
            mode: i32::from(crate::proto::ProjectMode::Gate),
            trust_policy: None,
            default_labels: vec!["homelab-2".to_owned()],
            config_override_toml: None,
            enabled: true,
            created_at: None,
            updated_at: None,
            managed_in_git: true,
            last_run_has_x86_64_linux_checks: None,
            cache_name: None,
            default_branch: "main".to_owned(),
            config_sync_error: None,
            config_sync_error_at: None,
            hold_bot_pull_requests: false,
        };
        let run = crate::proto::Run {
            ci_schedule: None,
            failure_cause: 0,
            id: 11,
            project_id: 1,
            trigger_event: i32::from(crate::proto::RunTriggerEvent::PullRequest),
            ref_name: "refs/pull/74/head".to_owned(),
            head_sha,
            base_sha: None,
            pr_number: Some(74),
            actor: "lorenzolfm".to_owned(),
            state: i32::from(crate::proto::RunState::Running),
            cancel_reason: None,
            superseded_by_run_id: None,
            version: 1,
            annotations_version: 0,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            pr_sender_is_bot: None,
            pr_prior_human_push: None,
            activity: None,
            priority: i32::from(crate::proto::RunPriority::High),
            priority_reason: i32::from(crate::proto::RunPriorityReason::Push),
            root_flake_has_x86_64_linux_checks: None,
            public_id: None,
            inputs: std::collections::HashMap::new(),
        };
        let job = crate::proto::Job {
            earlier_attempts: Vec::new(),
            failure_cause: 0,
            failure_line: None,
            retry_at: None,
            lost_on_workers: Vec::new(),
            lost_lease_terminal: false,
            id: 30,
            run_id: 11,
            name: "fmtRust".to_owned(),
            kind: i32::from(crate::proto::JobKind::NixBuild),
            depends_on: Vec::new(),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: vec!["homelab-2".to_owned()],
            spec_json: serde_json::to_string(&spec).unwrap(),
            state: i32::from(crate::proto::JobState::Running),
            attempt: 1,
            max_attempts: 1,
            worker_id: Some(1),
            lease_id: 1,
            lease_expires_at: None,
            github_check_run_id: None,
            replaced_by_run_id: None,
            reused_from_run_id: None,
            wait_reason: None,
            placement: None,
            network_failure: false,
            measured_size: None,
            expected_size: None,
            summary_markdown: None,
            exit_code: None,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            public_id: None,
        };
        let assignment = crate::proto::LeasedJobAssignment {
            expected_size: None,
            job: Some(job.clone()),
            run: Some(run),
            project: Some(project),
            lease_id: 1,
            lease_expires_at: None,
            secrets: Vec::new(),
            clone_token: None,
            cache_push_name: None,
            cache_substituter: None,
            cache_machines: Vec::new(),
            assigned_cores: None,
            cache_upstream_public_keys: Vec::new(),
            cache_push_branches: Vec::new(),
            log_positions: true,
        };
        let job_scratch = context.jobs_dir.join("nix-build-fallback");
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let (ending, stats) = crate::job::execute(
            &context,
            &assignment,
            None,
            &job,
            &job_scratch,
            &mut context.local_work.share().await,
            &logs,
            &mut stopper,
        )
        .await;
        drop(logs);
        let mut log_bytes = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log_bytes.extend_from_slice(&bytes);
        }
        let log_text = String::from_utf8(log_bytes).unwrap();
        assert_eq!(summary(&ending).0, "succeeded", "{log_text}");
        assert!(
            log_text.contains(&format!(
                "FAKE_NIX_ARGS:build --no-link --print-build-logs .#checks.{host}.fmtRust"
            )),
            "{log_text}"
        );
        assert_eq!(stats.nix_builds, Some(crate::proto::NixBuildCounts { built: 1, cached: 0 }));
        assert!(stats.checkout_duration.is_some());
        let request = std::fs::read(job_scratch.join("tmp/path")).unwrap();
        assert!(request.starts_with(spec.outputs["out"].as_bytes()));
        assert!(stats.build_roots.is_some());
        assert!(stats.build_duration.is_some());

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn step_job_target_rejects_ambiguous_and_malformed_specs() {
        assert_eq!(
            crate::job::StepJobTarget::parse(""),
            Ok(crate::job::StepJobTarget::DefaultCommand)
        );
        assert_eq!(
            crate::job::StepJobTarget::parse("{}"),
            Ok(crate::job::StepJobTarget::DefaultCommand)
        );
        assert!(crate::job::StepJobTarget::parse(r#"{"ci_toml_step":"lint"}"#).is_ok());
        assert!(crate::job::StepJobTarget::parse(r#"{"command":["echo","ok"]}"#).is_ok());
        assert!(
            crate::job::StepJobTarget::parse(r#"{"ci_toml_step":"lint","command":["echo"]}"#)
                .is_err()
        );
        assert!(crate::job::StepJobTarget::parse(r#"{"ci_toml_step":""}"#).is_err());
        assert!(
            crate::job::StepJobTarget::parse(r#"{"ci_toml_step":"a","secrets":["K"]}"#).is_ok()
        );
        for undeliverable in [r#"{"command":["echo"],"secrets":["K"]}"#, r#"{"secrets":["K"]}"#] {
            let error = crate::job::StepJobTarget::parse(undeliverable).unwrap_err();
            assert!(error.contains("`secrets` needs `ci_toml_step`"), "{error}");
        }
        assert!(crate::job::StepJobTarget::parse(r#"{"command":[]}"#).is_err());
        assert!(crate::job::StepJobTarget::parse(r#"{"command":["   "]}"#).is_err());
    }

    #[test]
    fn project_trigger_override_keeps_repository_ci_steps() {
        let host = crate::HostInfo::detect().unwrap().nix_system();
        let source = crate::nix::TempDirGuard::create("garimpo-ci").unwrap();
        let ci = "[[steps]]\nname = 'repo'\ncommand = 'true'\n";
        std::fs::write(source.path().join("ci.toml"), ci).unwrap();
        let mut project = crate::proto::Project {
            slug: "elo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "elo".to_owned(),
            ..crate::proto::Project::default()
        };
        let load = |project: &crate::proto::Project| {
            crate::job::load_ci_config(source.path(), project, host)
        };
        let manifest = include_str!("../../examples/elo-garimpo.toml");
        project.config_override_toml = Some(manifest.to_owned());
        let crate::config::ConfigLoadOutcome::FromFile(config) = load(&project).unwrap() else {
            panic!("expected repository steps");
        };
        assert_eq!(config.steps[0].name.as_str(), "repo");
        project.config_override_toml = Some(ci.replace("repo", "inline"));
        let crate::config::ConfigLoadOutcome::FromFile(config) = load(&project).unwrap() else {
            panic!("expected inline steps");
        };
        assert_eq!(config.steps[0].name.as_str(), "inline");
        project.config_override_toml = Some("[unknown]".to_owned());
        assert!(load(&project).is_err());
        project.config_override_toml = Some(manifest.replace("lorenzolfm/", "someone/"));
        assert!(load(&project).is_err());
    }

    #[test]
    fn push_refs_select_tag_or_branch_steps() {
        let tag_run = crate::proto::Run {
            trigger_event: i32::from(crate::proto::RunTriggerEvent::Push),
            ref_name: "refs/tags/v1.2.3".to_owned(),
            ..crate::proto::Run::default()
        };
        let tag_context = crate::job::run_context_from_proto(&tag_run).unwrap();
        assert_eq!(tag_context.event, crate::config::TriggerEvent::Tag);
        assert_eq!(tag_context.ref_name, "refs/tags/v1.2.3");

        let release_run = crate::proto::Run {
            trigger_event: i32::from(crate::proto::RunTriggerEvent::Push),
            ref_name: "refs/heads/release/1.2".to_owned(),
            ..crate::proto::Run::default()
        };
        let release_context = crate::job::run_context_from_proto(&release_run).unwrap();
        assert_eq!(release_context.event, crate::config::TriggerEvent::Push);
        assert_eq!(release_context.ref_name, "refs/heads/release/1.2");

        let ci_toml = "\
[[steps]]
name = \"publish-tag\"
when.event = [\"tag\"]
command = \"true\"

[[steps]]
name = \"release-check\"
when.event = [\"push\"]
when.branch = [\"release/*\"]
command = \"true\"
";
        let config = crate::config::CiConfig::parse_toml(ci_toml).unwrap();
        assert!(config.steps[0].when.matches(&tag_context));
        assert!(!config.steps[0].when.matches(&release_context));
        assert!(!config.steps[1].when.matches(&tag_context));
        assert!(config.steps[1].when.matches(&release_context));
        let missing_tag = crate::proto::Run { ref_name: "refs/tags/".to_owned(), ..tag_run };
        assert!(crate::job::run_context_from_proto(&missing_tag).is_err());
    }

    #[test]
    fn rejects_unspecified_proto_enums_and_reserved_or_invalid_eval_job_names() {
        let host = crate::HostInfo::detect().unwrap().nix_system();
        let bad_run = crate::proto::Run {
            ci_schedule: None,
            failure_cause: 0,
            id: 1,
            project_id: 1,
            trigger_event: i32::from(crate::proto::RunTriggerEvent::Unspecified),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "a".repeat(40),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            state: i32::from(crate::proto::RunState::Running),
            cancel_reason: None,
            superseded_by_run_id: None,
            version: 1,
            annotations_version: 0,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            pr_sender_is_bot: None,
            pr_prior_human_push: None,
            activity: None,
            priority: i32::from(crate::proto::RunPriority::High),
            priority_reason: i32::from(crate::proto::RunPriorityReason::Push),
            root_flake_has_x86_64_linux_checks: None,
            public_id: None,
            inputs: std::collections::HashMap::new(),
        };
        assert!(crate::job::run_context_from_proto(&bad_run).is_err());

        let mut non_manual_inputs = std::collections::HashMap::new();
        non_manual_inputs.insert("env".to_owned(), "staging".to_owned());
        let nightly = crate::proto::Run {
            trigger_event: crate::proto::RunTriggerEvent::Schedule.into(),
            ref_name: "refs/heads/main".to_owned(),
            ci_schedule: Some(crate::proto::RunCiSchedule {
                name: Some("nightly".to_owned()),
                cron_expression: "0 1 * * *".to_owned(),
            }),
            ..crate::proto::Run::default()
        };
        let nightly_context = crate::job::run_context_from_proto(&nightly).unwrap();
        assert_eq!(nightly_context.schedule.as_deref(), Some("nightly"));
        let nightly_env = crate::job::build_step_context_env(
            &nightly_context,
            &nightly,
            &crate::proto::Job::default(),
            &crate::proto::Project::default(),
        );
        assert!(nightly_env.contains(&("GARIMPO_SCHEDULE", "nightly".to_owned())));
        let named_push = crate::proto::Run {
            trigger_event: crate::proto::RunTriggerEvent::Push.into(),
            ..nightly
        };
        assert!(crate::job::run_context_from_proto(&named_push).is_err());

        let push_with_inputs = crate::proto::Run {
            trigger_event: i32::from(crate::proto::RunTriggerEvent::Push),
            inputs: non_manual_inputs,
            ..bad_run.clone()
        };
        assert!(crate::job::run_context_from_proto(&push_with_inputs).is_err());

        let mut too_many_inputs = std::collections::HashMap::new();
        for index in 0..=project_config::DISPATCH_INPUTS_MAX {
            too_many_inputs.insert(format!("input_{index}"), "v".to_owned());
        }
        let manual_too_many = crate::proto::Run {
            trigger_event: i32::from(crate::proto::RunTriggerEvent::Manual),
            inputs: too_many_inputs,
            ..bad_run
        };
        assert!(crate::job::run_context_from_proto(&manual_too_many).is_err());

        assert!(
            crate::job::proto_worker_arch_from_step_arch(
                None,
                i32::from(crate::proto::WorkerArch::Unspecified),
            )
            .is_err()
        );

        let eval_job = crate::proto::Job {
            earlier_attempts: Vec::new(),
            failure_cause: 0,
            failure_line: None,
            retry_at: None,
            lost_on_workers: Vec::new(),
            lost_lease_terminal: false,
            id: 1,
            run_id: 1,
            name: "nix-eval".to_owned(),
            kind: i32::from(crate::proto::JobKind::NixEval),
            depends_on: Vec::new(),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: vec!["homelab-2".to_owned()],
            spec_json: "{}".to_owned(),
            state: i32::from(crate::proto::JobState::Running),
            attempt: 1,
            max_attempts: 1,
            worker_id: Some(1),
            lease_id: 1,
            lease_expires_at: None,
            github_check_run_id: None,
            replaced_by_run_id: None,
            reused_from_run_id: None,
            wait_reason: None,
            placement: None,
            network_failure: false,
            measured_size: None,
            expected_size: None,
            summary_markdown: None,
            exit_code: None,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            public_id: None,
        };
        let reserved_nix = vec![crate::nix::DiscoveredNixJob {
            job_name: "all".to_owned(),
            short_name: "all".to_owned(),
            flake_attr: format!("checks.{host}.all"),
            drv_path: "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-all.drv".to_owned(),
            derivation_name: "all".to_owned(),
            system: host,
            outputs: std::collections::BTreeMap::new(),
            cache_status: crate::nix::EvalCacheStatus::NotBuilt,
            rebuild: false,
            required_system_features: Vec::new(),
            timeout_secs: None,
            eval_stats: None,
        }];
        let empty_cfg = crate::config::CiConfig::zero_config_flake(host);
        let ctx = crate::config::RunContext::push("refs/heads/main");
        assert!(
            crate::job::plan_eval_jobs(
                &eval_job,
                &reserved_nix,
                &empty_cfg,
                &ctx,
                &crate::changed_files::ChangedFiles::Unknown,
                &crate::check_conditions::Skips::new(),
                crate::reuse_key::Context { base_sha: None, publishes_builds: false }
            )
            .is_err()
        );

        let reserved_step_cfg = crate::config::CiConfig::parse_toml(
            "[[steps]]\nname = \"all\"\ncommand = \"echo hi\"\n",
        )
        .unwrap();
        assert!(
            crate::job::plan_eval_jobs(
                &eval_job,
                &[],
                &reserved_step_cfg,
                &ctx,
                &crate::changed_files::ChangedFiles::Unknown,
                &crate::check_conditions::Skips::new(),
                crate::reuse_key::Context { base_sha: None, publishes_builds: false }
            )
            .is_err()
        );

        let leading_underscore_cfg = crate::config::CiConfig::parse_toml(
            "[[steps]]\nname = \"_internal\"\ncommand = \"echo hi\"\n",
        )
        .unwrap();
        assert!(
            crate::job::plan_eval_jobs(
                &eval_job,
                &[],
                &leading_underscore_cfg,
                &ctx,
                &crate::changed_files::ChangedFiles::Unknown,
                &crate::check_conditions::Skips::new(),
                crate::reuse_key::Context { base_sha: None, publishes_builds: false }
            )
            .is_err()
        );

        let bad_label_cfg = crate::config::CiConfig::parse_toml(
            "[[steps]]\nname = \"lint\"\nlabels = [\"-bad\"]\ncommand = \"echo hi\"\n",
        )
        .unwrap();
        assert!(
            crate::job::plan_eval_jobs(
                &eval_job,
                &[],
                &bad_label_cfg,
                &ctx,
                &crate::changed_files::ChangedFiles::Unknown,
                &crate::check_conditions::Skips::new(),
                crate::reuse_key::Context { base_sha: None, publishes_builds: false }
            )
            .is_err()
        );

        let mut clippy_nix = reserved_nix;
        clippy_nix[0].job_name = "clippy".to_owned();
        let group_cfg = crate::config::CiConfig::parse_toml(
            "[[steps]]\nname = \"clippy\"\ncommand = \"true\"\n[steps.matrix]\nos = [\"a\"]\n",
        )
        .unwrap();
        assert!(
            crate::job::plan_eval_jobs(
                &eval_job,
                &[],
                &group_cfg,
                &ctx,
                &crate::changed_files::ChangedFiles::Unknown,
                &crate::check_conditions::Skips::new(),
                crate::reuse_key::Context { base_sha: None, publishes_builds: false }
            )
            .is_ok()
        );
        let Err(error) = crate::job::plan_eval_jobs(
            &eval_job,
            &clippy_nix,
            &group_cfg,
            &ctx,
            &crate::changed_files::ChangedFiles::Unknown,
            &crate::check_conditions::Skips::new(),
            crate::reuse_key::Context { base_sha: None, publishes_builds: false },
        ) else {
            panic!("expected matrix group collision");
        };
        assert!(error.contains("matrix step `clippy` collides"), "{error}");
    }

    #[tokio::test]
    async fn detect_nix_daemon_failure_requires_configured_daemon_and_corroborates_ipc_errors() {
        let shutdown = tokio_util::sync::CancellationToken::new();
        let definite = b"error: Nix daemon disconnected unexpectedly (maybe it crashed?)\n";
        assert_eq!(crate::job::detect_nix_daemon_failure(None, &shutdown, definite).await, None);

        let id = uuid::Uuid::new_v4().as_simple().to_string();
        let dir = std::env::temp_dir().join(format!("nd-j-{}", &id[..10]));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = crate::nix_daemon::DaemonSocket::from_path(dir.join("s")).unwrap();
        let probe_err = missing.probe().await.unwrap_err();
        assert!(
            matches!(
                probe_err,
                crate::nix_daemon::DaemonProbeError::Connect { ref source, .. }
                    if source.kind() == std::io::ErrorKind::NotFound
            ),
            "{probe_err}"
        );

        assert!(matches!(
            crate::job::detect_nix_daemon_failure(Some(&missing), &shutdown, definite).await,
            Some(crate::nix_daemon::NixDaemonFailure::Disconnected(_))
        ));

        let ipc_err = b"error: reading from file: Connection reset by peer\n";
        assert!(matches!(
            crate::job::detect_nix_daemon_failure(Some(&missing), &shutdown, ipc_err).await,
            Some(crate::nix_daemon::NixDaemonFailure::Disconnected(_))
        ));

        let cancelled = tokio_util::sync::CancellationToken::new();
        cancelled.cancel();
        assert_eq!(
            crate::job::detect_nix_daemon_failure(Some(&missing), &cancelled, ipc_err).await,
            None
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn release_retry_action_stops_on_permanent_errors_and_retries_transient_ones() {
        for code in [
            tonic::Code::FailedPrecondition,
            tonic::Code::InvalidArgument,
            tonic::Code::Unauthenticated,
            tonic::Code::PermissionDenied,
            tonic::Code::Unimplemented,
        ] {
            assert_eq!(
                crate::job::release_retry_action(
                    &tonic::Status::new(code, "permanent"),
                    1,
                    std::time::Duration::ZERO
                ),
                crate::job::ReleaseRetryAction::Stop,
                "{code:?}"
            );
        }
        assert_eq!(
            crate::job::release_retry_action(
                &tonic::Status::unavailable("restarting"),
                1,
                std::time::Duration::ZERO
            ),
            crate::job::ReleaseRetryAction::RetryAfterBackoff(crate::job::REPORT_BACKOFF)
        );
        assert_eq!(
            crate::job::release_retry_action(
                &tonic::Status::unavailable("restarting"),
                crate::job::REPORT_ATTEMPTS,
                std::time::Duration::ZERO,
            ),
            crate::job::ReleaseRetryAction::Stop
        );
        assert_eq!(
            crate::job::ending_line(&crate::job::Ending::Abandon(
                crate::process::StopCause::Shutdown
            )),
            "stopped (Shutdown); releasing lease back to queue"
        );
    }

    #[test]
    fn resolve_ending_for_shutdown_requeues_failures_and_preserves_success() {
        let succeeded =
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
                crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
            ));
        let failed = crate::job::failed(None, "killed by signal 15".to_owned());
        let infra = crate::job::infra_failed("nix daemon stopped".to_owned());
        let timed_out =
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(
                crate::proto::JobTimedOutInput { summary_markdown: Some("timed out".to_owned()) },
            ));

        assert_eq!(crate::job::resolve_ending_for_shutdown(failed.clone(), false), failed);
        assert_eq!(crate::job::resolve_ending_for_shutdown(infra.clone(), false), infra);
        assert_eq!(crate::job::resolve_ending_for_shutdown(succeeded.clone(), true), succeeded);
        assert_eq!(crate::job::resolve_ending_for_shutdown(timed_out.clone(), true), timed_out);
        assert_eq!(
            crate::job::resolve_ending_for_shutdown(failed, true),
            crate::job::Ending::Abandon(crate::process::StopCause::Shutdown)
        );
        assert_eq!(
            crate::job::resolve_ending_for_shutdown(infra, true),
            crate::job::Ending::Abandon(crate::process::StopCause::Shutdown)
        );
    }

    #[test]
    fn default_fetch_retry_policy_grows_backoff_and_covers_at_least_fifteen_minutes() {
        let policy = crate::job::FetchRetryPolicy::DEFAULT;
        let waits: Vec<std::time::Duration> =
            (1..policy.max_attempts).map(|attempt| policy.backoff_for_attempt(attempt)).collect();
        assert_eq!(
            &waits[..6],
            &[
                std::time::Duration::from_secs(5),
                std::time::Duration::from_secs(10),
                std::time::Duration::from_secs(20),
                std::time::Duration::from_secs(40),
                std::time::Duration::from_secs(80),
                std::time::Duration::from_secs(120),
            ]
        );
        for pair in waits.windows(2) {
            assert!(pair[1] >= pair[0], "backoff must never decrease: {waits:?}");
        }
        let total_wait: std::time::Duration = waits.iter().copied().sum();
        assert!(
            total_wait >= std::time::Duration::from_mins(15),
            "total backoff wait {total_wait:?} must be at least 15 minutes"
        );
        assert!(policy.low_speed_time <= std::time::Duration::from_secs(30));
        assert!(policy.attempt_timeout <= std::time::Duration::from_secs(60));
        assert_eq!(crate::job::backoff_text(std::time::Duration::from_millis(50)), "50ms");
        assert_eq!(crate::job::backoff_text(std::time::Duration::from_secs(5)), "5s");
        assert_eq!(crate::job::backoff_text(std::time::Duration::from_secs(80)), "1m 20s");
        assert_eq!(crate::job::backoff_text(std::time::Duration::from_secs(120)), "2m");
    }

    #[test]
    fn classifies_transient_network_and_permanent_git_fetch_failures() {
        let secret = crate::secrets::SecretValue::new(CLONE_TOKEN);
        let auth =
            crate::secrets::GitCloneAuth::for_github_token("https://github.com", secret).unwrap();
        let mask_secrets = auth.mask_secrets();
        let masker = crate::secrets::SecretMasker::from_secrets(mask_secrets.iter()).unwrap();

        let transient_cases = [
            "fatal: unable to access 'https://github.com/o/r.git/': Failed to connect to \
             github.com port 443 after 20001 ms: Could not connect to server\n",
            "fatal: unable to access 'https://github.com/o/r.git/': Could not resolve host: \
             github.com\n",
            "fatal: unable to access 'https://github.com/o/r.git/': Operation too slow. Less \
             than 1 bytes/sec transferred the last 20 seconds\n",
            "fatal: unable to access 'https://github.com/o/r.git/': Recv failure: Connection \
             reset by peer\n",
            "fatal: unable to access 'https://github.com/o/r.git/': Empty reply from server\n",
            "fatal: unable to access 'https://github.com/o/r.git/': The requested URL returned \
             error: 500\n",
            "fatal: unable to access 'https://github.com/o/r.git/': The requested URL returned \
             error: 502\n",
            "fatal: unable to access 'https://github.com/o/r.git/': The requested URL returned \
             error: 503\n",
            "fatal: unable to access 'https://github.com/o/r.git/': The requested URL returned \
             error: 504\n",
            "error: RPC failed; HTTP 502 curl 22 The requested URL returned error: 502\n\
             fatal: expected flush after ref listing\n",
            "error: RPC failed; curl 56 Recv failure: Connection reset by peer\n\
             fatal: early EOF\n",
            "error: RPC failed; curl 16 Error in the HTTP2 framing layer\n",
            "fatal: the remote end hung up unexpectedly\n",
        ];
        for sample in transient_cases {
            assert!(
                matches!(
                    crate::job::classify_git_fetch_stderr(sample.as_bytes(), &masker),
                    crate::job::GitFetchFailure::TransientNetwork(_)
                ),
                "expected transient network classification for: {sample:?}"
            );
        }

        let permanent_cases = [
            "fatal: git upload-pack: not our ref 0123456789abcdef0123456789abcdef01234567\n\
             fatal: remote error: upload-pack: not our ref \
             0123456789abcdef0123456789abcdef01234567\n",
            "fatal: couldn't find remote ref refs/heads/missing\n",
            "error: Server does not allow request for unadvertised object deadbeef\n",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled\n",
            "fatal: Authentication failed for 'https://github.com/o/r.git/'\n",
            "fatal: unable to access 'https://github.com/o/r.git/': The requested URL returned \
             error: 401\n",
            "fatal: unable to access 'https://github.com/o/r.git/': The requested URL returned \
             error: 403\n",
            "fatal: repository 'https://github.com/o/r.git/' not found\n",
            "fatal: unable to access 'https://github.com/o/r.git/': The requested URL returned \
             error: 404\n",
            "HTTP/2 403\nfatal: the remote end hung up unexpectedly\n",
            "fatal: write error: No space left on device\n\
             fatal: the remote end hung up unexpectedly\n",
            "error: unable to write file /mirror/objects/tmp: Read-only file system\n",
            "fatal: unable to access 'https://github.com/o/r.git/': SSL certificate problem: \
             self-signed certificate\n",
        ];
        for sample in permanent_cases {
            assert_eq!(
                crate::job::classify_git_fetch_stderr(sample.as_bytes(), &masker),
                crate::job::GitFetchFailure::Permanent,
                "expected permanent classification for: {sample:?}"
            );
        }

        let unclassified_cases = [
            "",
            "fatal: unable to access 'https://github.com/org/ssl_read.git/': Unsupported \
             protocol\n",
            "fatal: unable to access 'https://github.com/org/ssl_connect.git/': Bad URL syntax\n",
        ];
        for sample in unclassified_cases {
            assert_eq!(
                crate::job::classify_git_fetch_stderr(sample.as_bytes(), &masker),
                crate::job::GitFetchFailure::Unclassified,
                "expected unclassified result for: {sample:?}"
            );
        }

        assert_eq!(
            crate::job::scrub_url_userinfo("https://github.com?email=a@b"),
            "https://github.com?email=a@b"
        );

        let encoded = mask_secrets[1].expose();
        let leaky_stderr = format!(
            "fatal: unable to access 'https://x-access-token:{CLONE_TOKEN}@github.com/o/r.git/': \
             Recv failure: Connection reset by peer (token={CLONE_TOKEN} auth={encoded})\n"
        );
        let crate::job::GitFetchFailure::TransientNetwork(reason) =
            crate::job::classify_git_fetch_stderr(leaky_stderr.as_bytes(), &masker)
        else {
            panic!("expected transient network error");
        };
        assert!(!reason.contains(CLONE_TOKEN), "{reason}");
        assert!(!reason.contains(encoded), "{reason}");
        assert!(reason.contains("Connection reset by peer"), "{reason}");

        let url_userinfo_stderr =
            b"fatal: https://user:other-secret@github.com/o/r.git/: Could not resolve host\n";
        let crate::job::GitFetchFailure::TransientNetwork(scrubbed_reason) =
            crate::job::classify_git_fetch_stderr(url_userinfo_stderr, &masker)
        else {
            panic!("expected transient network error");
        };
        assert!(!scrubbed_reason.contains("other-secret"), "{scrubbed_reason}");
        assert!(scrubbed_reason.contains("[REDACTED]@github.com"), "{scrubbed_reason}");

        let summary = crate::job::network_fetch_failure_summary(
            crate::job::FetchTarget::Commit,
            13,
            "16m 35s",
            &format!("Connection reset by peer ({CLONE_TOKEN} {encoded})"),
            &masker,
        );
        assert!(summary.contains("Network failure"), "{summary}");
        assert!(summary.contains("13 tries"), "{summary}");
        assert!(!summary.contains(CLONE_TOKEN), "{summary}");
        assert!(!summary.contains(encoded), "{summary}");
    }

    #[derive(Clone, Copy)]
    enum FaultAction {
        DropConnection,
        Http503,
        Hang(std::time::Duration),
    }

    fn flaky_private_git_server(
        root: std::path::PathBuf,
        faults: Vec<FaultAction>,
    ) -> (String, std::sync::Arc<ServerTrace>) {
        use base64::Engine as _;
        use std::io::Write as _;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let expected = format!(
            "basic {}",
            base64::engine::general_purpose::STANDARD
                .encode(format!("x-access-token:{CLONE_TOKEN}"))
        );
        let trace = ServerTrace::new();
        let trace_clone = std::sync::Arc::clone(&trace);
        let faults =
            std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(faults)));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let next_fault = faults.lock().unwrap().pop_front();
                if let Some(fault) = next_fault {
                    trace_clone.requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    match fault {
                        FaultAction::DropConnection => {
                            drop(stream);
                            continue;
                        },
                        FaultAction::Http503 => {
                            let _request = read_request(&stream);
                            let body = b"upstream unavailable";
                            let response = format!(
                                "HTTP/1.1 503 Service Unavailable\r\n\
                                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            drop(stream.write_all(response.as_bytes()));
                            drop(stream.write_all(body));
                            continue;
                        },
                        FaultAction::Hang(duration) => {
                            std::thread::spawn(move || {
                                std::thread::sleep(duration);
                                drop(stream);
                            });
                            continue;
                        },
                    }
                }
                let request = read_request(&stream);
                trace_clone.requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if request.path.ends_with("/git-upload-pack") {
                    trace_clone.upload_pack_bodies.lock().unwrap().push(request.body.clone());
                }
                let authorization = request
                    .headers
                    .iter()
                    .find(|(name, _)| name == "authorization")
                    .map(|(_, value)| value.clone());
                let response =
                    if authorization.is_some_and(|value| value.eq_ignore_ascii_case(&expected)) {
                        serve_git(&root, &request)
                    } else {
                        b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"git\"\r\n\
                          Content-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    };
                drop(stream.write_all(&response));
            }
        });
        (base, trace)
    }

    fn setup_private_bare_repo(scratch: &std::path::Path) -> (std::path::PathBuf, String, String) {
        let author = scratch.join("author");
        let root = scratch.join("root");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("README"), "v1\n").unwrap();
        git(&author, &["add", "README"]);
        git(&author, &["commit", "--quiet", "-m", "v1"]);
        let sha1 = git(&author, &["rev-parse", "HEAD"]);

        std::fs::write(author.join("README"), "v2\n").unwrap();
        git(&author, &["add", "README"]);
        git(&author, &["commit", "--quiet", "-m", "v2"]);
        let sha2 = git(&author, &["rev-parse", "HEAD"]);

        let served = root.join("lorenzolfm/private.git");
        git(
            scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &served.to_string_lossy()],
        );
        git(&served, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        (root, sha1, sha2)
    }

    fn fast_test_fetch_policy(
        max_attempts: u32,
        initial_backoff: std::time::Duration,
    ) -> crate::job::FetchRetryPolicy {
        crate::job::FetchRetryPolicy {
            max_attempts,
            min_total_duration: std::time::Duration::from_mins(1),
            initial_backoff,
            max_backoff: initial_backoff.saturating_mul(8),
            low_speed_limit: 1,
            low_speed_time: std::time::Duration::from_secs(1),
            attempt_timeout: std::time::Duration::from_secs(5),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn execute_retries_transient_network_fetch_failures_and_ends_green_without_leaking_token()
    {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-retry-green-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let (root, _sha1, sha2) = setup_private_bare_repo(&scratch);
        let (base, trace) = flaky_private_git_server(root, vec![FaultAction::Http503]);

        let context =
            test_context(&scratch, base.clone(), "nix".to_owned(), "nix-eval-jobs".to_owned());
        let project = crate::proto::Project {
            id: 1,
            slug: "private".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "private".to_owned(),
            github_repo_id: Some(100),
            installation_id: Some(200),
            visibility: i32::from(crate::proto::ProjectVisibility::Private),
            mode: i32::from(crate::proto::ProjectMode::Gate),
            trust_policy: None,
            default_labels: vec!["homelab-2".to_owned()],
            config_override_toml: None,
            enabled: true,
            created_at: None,
            updated_at: None,
            managed_in_git: true,
            last_run_has_x86_64_linux_checks: None,
            cache_name: None,
            default_branch: "main".to_owned(),
            config_sync_error: None,
            config_sync_error_at: None,
            hold_bot_pull_requests: false,
        };
        let run = crate::proto::Run {
            ci_schedule: None,
            failure_cause: 0,
            id: 1,
            project_id: 1,
            trigger_event: i32::from(crate::proto::RunTriggerEvent::Push),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: sha2,
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            state: i32::from(crate::proto::RunState::Running),
            cancel_reason: None,
            superseded_by_run_id: None,
            version: 1,
            annotations_version: 0,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            pr_sender_is_bot: None,
            pr_prior_human_push: None,
            activity: None,
            priority: i32::from(crate::proto::RunPriority::High),
            priority_reason: i32::from(crate::proto::RunPriorityReason::Push),
            root_flake_has_x86_64_linux_checks: None,
            public_id: None,
            inputs: std::collections::HashMap::new(),
        };
        let job = crate::proto::Job {
            earlier_attempts: Vec::new(),
            failure_cause: 0,
            failure_line: None,
            retry_at: None,
            lost_on_workers: Vec::new(),
            lost_lease_terminal: false,
            id: 1,
            run_id: 1,
            name: "build".to_owned(),
            kind: i32::from(crate::proto::JobKind::Step),
            depends_on: Vec::new(),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: vec!["homelab-2".to_owned()],
            spec_json: "{}".to_owned(),
            state: i32::from(crate::proto::JobState::Running),
            attempt: 1,
            max_attempts: 1,
            worker_id: Some(1),
            lease_id: 1,
            lease_expires_at: None,
            github_check_run_id: None,
            replaced_by_run_id: None,
            reused_from_run_id: None,
            wait_reason: None,
            placement: None,
            network_failure: false,
            measured_size: None,
            expected_size: None,
            summary_markdown: None,
            exit_code: None,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            public_id: None,
        };
        let assignment = crate::proto::LeasedJobAssignment {
            expected_size: None,
            job: Some(job.clone()),
            run: Some(run),
            project: Some(project),
            lease_id: 1,
            lease_expires_at: None,
            secrets: Vec::new(),
            clone_token: None,
            cache_push_name: None,
            cache_substituter: None,
            cache_machines: Vec::new(),
            assigned_cores: None,
            cache_upstream_public_keys: Vec::new(),
            cache_push_branches: Vec::new(),
            log_positions: true,
        };
        let auth_check = crate::job::clone_auth(
            &base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            None,
        )
        .unwrap()
        .unwrap();
        let mask_secrets = auth_check.git.mask_secrets();
        let job_scratch = context.jobs_dir.join("retry-green");
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let (ending, _stats) = crate::job::execute(
            &context,
            &assignment,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            &job,
            &job_scratch,
            &mut context.local_work.share().await,
            &logs,
            &mut stopper,
        )
        .await;
        drop(logs);
        let mut log_bytes = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log_bytes.extend_from_slice(&bytes);
        }
        let log_text = String::from_utf8(log_bytes).unwrap();
        assert_eq!(summary(&ending).0, "succeeded", "{log_text}");
        assert!(trace.request_count() >= 2, "expected retry after initial 503");
        assert!(
            log_text.contains("[garimpo-worker] git fetch try 1 failed:"),
            "missing retry log line: {log_text}"
        );
        assert!(log_text.contains("503"), "missing failure reason in retry log line: {log_text}");
        assert!(
            log_text.contains("try 2 starts in 5s"),
            "missing next try delay in retry log line: {log_text}"
        );
        assert!(
            log_text.contains("[garimpo-worker] git fetch try 2 succeeded"),
            "missing recovery log line: {log_text}"
        );
        for secret in mask_secrets {
            assert!(!log_text.contains(secret.expose()), "credential leaked in logs: {log_text}");
        }
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn retries_commit_and_base_fetches_and_reports_network_failure() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-retry-matrix-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let (root, sha1, sha2) = setup_private_bare_repo(&scratch);
        let (base, trace) = flaky_private_git_server(
            root,
            vec![
                FaultAction::DropConnection,
                FaultAction::Http503,
                FaultAction::Hang(std::time::Duration::from_secs(10)),
            ],
        );
        let auth = crate::job::clone_auth(
            &base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            None,
        )
        .unwrap()
        .unwrap();
        let mask_secrets = auth.git.mask_secrets();
        let mirror_dir = scratch.join("mirror.git");
        let mirror_lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let env = crate::job::job_env(
            &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            &scratch,
            &scratch,
        );

        let job_dir = scratch.join("job-head");
        std::fs::create_dir(&job_dir).unwrap();
        let checkout = crate::job::Checkout {
            url: crate::job::clone_url(&base, "lorenzolfm", "private"),
            sha: &sha2,
            base_sha: None,
            parent: &job_dir,
            dir: &job_dir.join("src"),
            mirror: crate::job::MirrorCheckout {
                dir: mirror_dir.clone(),
                lock: std::sync::Arc::clone(&mirror_lock),
            },
            env: &env,
            auth: Some(&auth.git),
            fetch_retry: fast_test_fetch_policy(5, std::time::Duration::from_millis(20)),
        };
        let (ending, log) =
            logged(async |logs, stopper| crate::job::check_out(&checkout, logs, stopper).await)
                .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job_dir.join("src/README")).unwrap(), "v2\n");
        assert!(log.contains("git fetch try 1 failed:"), "{log}");
        assert!(log.contains("try 2 starts in 20ms"), "{log}");
        assert!(log.contains("git fetch try 2 failed:"), "{log}");
        assert!(log.contains("try 3 starts in 40ms"), "{log}");
        assert!(log.contains("git fetch try 3 failed:"), "{log}");
        assert!(log.contains("try 4 starts in 80ms"), "{log}");
        assert!(log.contains("git fetch try 4 succeeded"), "{log}");
        assert!(trace.request_count() >= 4);
        for secret in &mask_secrets {
            assert!(!log.contains(secret.expose()), "{log}");
        }

        let author = scratch.join("author");
        git(&author, &["checkout", "--quiet", "-b", "base-only", &sha1]);
        std::fs::write(author.join("BASE"), "diverged-base\n").unwrap();
        git(&author, &["add", "BASE"]);
        git(&author, &["commit", "--quiet", "-m", "diverged-base"]);
        let diverged_base_sha = git(&author, &["rev-parse", "HEAD"]);
        git(
            &author,
            &[
                "push",
                "--quiet",
                &scratch.join("root/lorenzolfm/private.git").to_string_lossy(),
                "base-only",
            ],
        );

        let (base_flaky, _) = flaky_private_git_server(
            scratch.join("root"),
            vec![FaultAction::Http503, FaultAction::DropConnection],
        );
        let base_auth = crate::job::clone_auth(
            &base_flaky,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            None,
        )
        .unwrap()
        .unwrap();
        let base_job = scratch.join("job-base");
        std::fs::create_dir(&base_job).unwrap();
        let base_checkout = crate::job::Checkout {
            url: crate::job::clone_url(&base_flaky, "lorenzolfm", "private"),
            sha: &sha2,
            base_sha: Some(&diverged_base_sha),
            parent: &base_job,
            dir: &base_job.join("src"),
            mirror: crate::job::MirrorCheckout {
                dir: mirror_dir,
                lock: std::sync::Arc::clone(&mirror_lock),
            },
            env: &env,
            auth: Some(&base_auth.git),
            fetch_retry: fast_test_fetch_policy(5, std::time::Duration::from_millis(20)),
        };
        let (base_ending, base_log) = logged(async |logs, stopper| {
            crate::job::check_out(&base_checkout, logs, stopper).await
        })
        .await;
        assert_eq!(base_ending, None, "{base_log}");
        assert_eq!(git(&base_job.join("src"), &["cat-file", "-t", &diverged_base_sha]), "commit");
        assert!(base_log.contains("git fetch (base commit) try 1 failed:"), "{base_log}");
        assert!(base_log.contains("git fetch (base commit) try 2 failed:"), "{base_log}");
        assert!(base_log.contains("git fetch (base commit) try 3 succeeded"), "{base_log}");

        let closed_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_base = format!("http://{}", closed_listener.local_addr().unwrap());
        drop(closed_listener);
        let closed_auth = crate::job::clone_auth(
            &closed_base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            None,
        )
        .unwrap()
        .unwrap();
        let closed_job = scratch.join("job-closed");
        std::fs::create_dir(&closed_job).unwrap();
        let closed_checkout = crate::job::Checkout {
            url: crate::job::clone_url(&closed_base, "lorenzolfm", "private"),
            sha: &sha2,
            base_sha: None,
            parent: &closed_job,
            dir: &closed_job.join("src"),
            mirror: crate::job::MirrorCheckout {
                dir: scratch.join("closed-mirror.git"),
                lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            },
            env: &env,
            auth: Some(&closed_auth.git),
            fetch_retry: fast_test_fetch_policy(3, std::time::Duration::from_millis(15)),
        };
        let (closed_ending, closed_log) = logged(async |logs, stopper| {
            crate::job::check_out(&closed_checkout, logs, stopper).await
        })
        .await;
        let Some(crate::job::Ending::Complete(
            crate::proto::complete_job_request::Outcome::InfraFailed(infra),
        )) = closed_ending
        else {
            panic!("expected InfraFailed after exhausting retries, got {closed_ending:?}");
        };
        let summary_text = infra.summary_markdown.unwrap();
        assert!(summary_text.contains("Network failure"), "{summary_text}");
        assert!(summary_text.contains("3 tries"), "{summary_text}");
        assert!(closed_log.contains("git fetch try 1 failed:"), "{closed_log}");
        assert!(closed_log.contains("git fetch try 2 failed:"), "{closed_log}");
        assert!(closed_log.contains("git fetch try 3 failed:"), "{closed_log}");
        assert!(closed_log.contains("giving up after"), "{closed_log}");
        for secret in closed_auth.git.mask_secrets() {
            assert!(!closed_log.contains(secret.expose()), "{closed_log}");
            assert!(!summary_text.contains(secret.expose()), "{summary_text}");
        }

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn missing_commit_and_refused_credentials_fail_on_the_first_try() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-no-retry-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let (root, _sha1, sha2) = setup_private_bare_repo(&scratch);
        let (base, trace) = private_git_server(root);
        let valid_auth = crate::job::clone_auth(
            &base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            None,
        )
        .unwrap()
        .unwrap();
        let env = crate::job::job_env(
            &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            &scratch,
            &scratch,
        );

        let missing_sha = "0123456789abcdef0123456789abcdef01234567";
        let missing_job = scratch.join("missing");
        std::fs::create_dir(&missing_job).unwrap();
        let missing_checkout = crate::job::Checkout {
            url: crate::job::clone_url(&base, "lorenzolfm", "private"),
            sha: missing_sha,
            base_sha: None,
            parent: &missing_job,
            dir: &missing_job.join("src"),
            mirror: crate::job::MirrorCheckout {
                dir: scratch.join("missing-mirror.git"),
                lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            },
            env: &env,
            auth: Some(&valid_auth.git),
            fetch_retry: fast_test_fetch_policy(5, std::time::Duration::from_millis(20)),
        };
        let (ending, log) = logged(async |logs, stopper| {
            crate::job::check_out(&missing_checkout, logs, stopper).await
        })
        .await;
        assert!(
            matches!(
                ending,
                Some(crate::job::Ending::Complete(
                    crate::proto::complete_job_request::Outcome::Failed(_)
                ))
            ),
            "missing commit must fail immediately as Failed, got {ending:?}"
        );
        assert_eq!(trace.upload_pack_bodies().len(), 1, "missing commit must not be retried");
        assert!(!log.contains("starts in"), "missing commit must not log retries: {log}");

        let before_auth_fail = trace.request_count();
        let bad_auth =
            crate::job::clone_auth(&base, Some(crate::secrets::SecretValue::new(FILE_TOKEN)), None)
                .unwrap()
                .unwrap();
        let bad_auth_job = scratch.join("bad-auth");
        std::fs::create_dir(&bad_auth_job).unwrap();
        let bad_auth_checkout = crate::job::Checkout {
            url: crate::job::clone_url(&base, "lorenzolfm", "private"),
            sha: &sha2,
            base_sha: None,
            parent: &bad_auth_job,
            dir: &bad_auth_job.join("src"),
            mirror: crate::job::MirrorCheckout {
                dir: scratch.join("bad-auth-mirror.git"),
                lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            },
            env: &env,
            auth: Some(&bad_auth.git),
            fetch_retry: fast_test_fetch_policy(5, std::time::Duration::from_millis(20)),
        };
        let (auth_ending, auth_log) = logged(async |logs, stopper| {
            crate::job::check_out(&bad_auth_checkout, logs, stopper).await
        })
        .await;
        assert!(
            matches!(
                auth_ending,
                Some(crate::job::Ending::Complete(
                    crate::proto::complete_job_request::Outcome::Failed(_)
                ))
            ),
            "refused credentials must fail immediately as Failed, got {auth_ending:?}"
        );
        assert_eq!(
            trace.request_count(),
            before_auth_fail + 1,
            "refused credentials must not be retried"
        );
        assert!(!auth_log.contains("starts in"), "{auth_log}");

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancelling_shutting_down_or_timing_out_ends_fetch_retry_wait_at_once() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-retry-stop-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let closed_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_base = format!("http://{}", closed_listener.local_addr().unwrap());
        drop(closed_listener);
        let env = crate::job::job_env(
            &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            &scratch,
            &scratch,
        );
        let sha = "a".repeat(40);
        let long_wait_policy = fast_test_fetch_policy(5, std::time::Duration::from_secs(30));

        let (logs, mut receiver) = crate::upload::channel();
        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
        let keeper =
            tokio::spawn(
                async move { cancel_rx.await.unwrap_or(crate::process::StopCause::Cancelled) },
            );
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            keeper,
        );
        let cancel_job = scratch.join("cancel");
        std::fs::create_dir(&cancel_job).unwrap();
        let cancel_checkout = crate::job::Checkout {
            url: crate::job::clone_url(&closed_base, "lorenzolfm", "private"),
            sha: &sha,
            base_sha: None,
            parent: &cancel_job,
            dir: &cancel_job.join("src"),
            mirror: crate::job::MirrorCheckout {
                dir: scratch.join("cancel-mirror.git"),
                lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            },
            env: &env,
            auth: None,
            fetch_retry: long_wait_policy,
        };
        let cancel_trigger = tokio::spawn(async move {
            let mut seen = String::new();
            while let Some((_, bytes, _)) = receiver.recv().await {
                seen.push_str(&String::from_utf8_lossy(&bytes));
                if seen.contains("try 2 starts in 30s") {
                    cancel_tx.send(crate::process::StopCause::Cancelled).unwrap();
                    break;
                }
            }
            while receiver.recv().await.is_some() {}
        });
        let started = tokio::time::Instant::now();
        let ending = crate::job::check_out(&cancel_checkout, &logs, &mut stopper).await;
        drop(logs);
        cancel_trigger.await.unwrap();
        assert_eq!(ending, Some(crate::job::Ending::Abandon(crate::process::StopCause::Cancelled)));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "cancel must interrupt 30s retry wait at once, took {:?}",
            started.elapsed()
        );

        let (logs, mut receiver) = crate::upload::channel();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let shutdown_clone = shutdown.clone();
        let mut stopper = crate::process::Stopper::new(
            shutdown,
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let shutdown_job = scratch.join("shutdown");
        std::fs::create_dir(&shutdown_job).unwrap();
        let shutdown_checkout = crate::job::Checkout {
            url: crate::job::clone_url(&closed_base, "lorenzolfm", "private"),
            sha: &sha,
            base_sha: None,
            parent: &shutdown_job,
            dir: &shutdown_job.join("src"),
            mirror: crate::job::MirrorCheckout {
                dir: scratch.join("shutdown-mirror.git"),
                lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            },
            env: &env,
            auth: None,
            fetch_retry: long_wait_policy,
        };
        let shutdown_trigger = tokio::spawn(async move {
            let mut seen = String::new();
            while let Some((_, bytes, _)) = receiver.recv().await {
                seen.push_str(&String::from_utf8_lossy(&bytes));
                if seen.contains("try 2 starts in 30s") {
                    shutdown_clone.cancel();
                    break;
                }
            }
            while receiver.recv().await.is_some() {}
        });
        let started = tokio::time::Instant::now();
        let ending = crate::job::check_out(&shutdown_checkout, &logs, &mut stopper).await;
        drop(logs);
        shutdown_trigger.await.unwrap();
        assert_eq!(ending, Some(crate::job::Ending::Abandon(crate::process::StopCause::Shutdown)));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));

        let (logs, mut receiver) = crate::upload::channel();
        let job_timeout = std::time::Duration::from_millis(300);
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            job_timeout,
            tokio::spawn(std::future::pending()),
        );
        let timeout_job = scratch.join("timeout");
        std::fs::create_dir(&timeout_job).unwrap();
        let timeout_checkout = crate::job::Checkout {
            url: crate::job::clone_url(&closed_base, "lorenzolfm", "private"),
            sha: &sha,
            base_sha: None,
            parent: &timeout_job,
            dir: &timeout_job.join("src"),
            mirror: crate::job::MirrorCheckout {
                dir: scratch.join("timeout-mirror.git"),
                lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            },
            env: &env,
            auth: None,
            fetch_retry: long_wait_policy,
        };
        let drain = tokio::spawn(async move { while receiver.recv().await.is_some() {} });
        let started = tokio::time::Instant::now();
        let ending = crate::job::check_out(&timeout_checkout, &logs, &mut stopper).await;
        drop(logs);
        drain.await.unwrap();
        assert!(
            matches!(
                ending,
                Some(crate::job::Ending::Complete(
                    crate::proto::complete_job_request::Outcome::TimedOut(_)
                ))
            ),
            "expected TimedOut, got {ending:?}"
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(5));

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetch_retry_releases_mirror_lock_while_waiting_for_next_try() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-retry-lock-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let (root, sha1, sha2) = setup_private_bare_repo(&scratch);
        let (good_base, _trace) = private_git_server(root);
        let good_auth = crate::job::clone_auth(
            &good_base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            None,
        )
        .unwrap()
        .unwrap();
        let mirror_dir = scratch.join("shared-mirror.git");
        let mirror_lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));

        let warm_dir = scratch.join("warm");
        std::fs::create_dir(&warm_dir).unwrap();
        let (warm_ending, warm_log) = check_out_with_mirror(
            &warm_dir,
            mirror_dir.clone(),
            std::sync::Arc::clone(&mirror_lock),
            &good_base,
            &sha1,
            Some(&good_auth.git),
        )
        .await;
        assert_eq!(warm_ending, None, "{warm_log}");

        let closed_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_base = format!("http://{}", closed_listener.local_addr().unwrap());
        drop(closed_listener);

        let (logs_a, mut receiver_a) = crate::upload::channel();
        let (waiting_tx, waiting_rx) = tokio::sync::oneshot::channel::<()>();
        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
        let keeper_a =
            tokio::spawn(
                async move { cancel_rx.await.unwrap_or(crate::process::StopCause::Cancelled) },
            );
        let waiter_task = tokio::spawn(async move {
            let mut seen = String::new();
            let mut waiting_tx = Some(waiting_tx);
            while let Some((_, bytes, _)) = receiver_a.recv().await {
                seen.push_str(&String::from_utf8_lossy(&bytes));
                if seen.contains("try 2 starts in 30s")
                    && let Some(tx) = waiting_tx.take()
                {
                    tx.send(()).unwrap();
                }
            }
        });

        let waiting_dir = scratch.join("job-a");
        std::fs::create_dir(&waiting_dir).unwrap();
        let env_a = crate::job::job_env(
            &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
            &waiting_dir,
            &waiting_dir,
        );
        let mirror_dir_a = mirror_dir.clone();
        let mirror_lock_a = std::sync::Arc::clone(&mirror_lock);
        let sha2_owned = sha2.clone();
        let job_a = tokio::spawn(async move {
            let mut stopper = crate::process::Stopper::new(
                tokio_util::sync::CancellationToken::new(),
                std::time::Duration::from_mins(1),
                keeper_a,
            );
            let checkout = crate::job::Checkout {
                url: crate::job::clone_url(&closed_base, "lorenzolfm", "private"),
                sha: &sha2_owned,
                base_sha: None,
                parent: &waiting_dir,
                dir: &waiting_dir.join("src"),
                mirror: crate::job::MirrorCheckout { dir: mirror_dir_a, lock: mirror_lock_a },
                env: &env_a,
                auth: None,
                fetch_retry: fast_test_fetch_policy(5, std::time::Duration::from_secs(30)),
            };
            let ending = crate::job::check_out(&checkout, &logs_a, &mut stopper).await;
            drop(logs_a);
            ending
        });

        tokio::time::timeout(std::time::Duration::from_secs(5), waiting_rx)
            .await
            .expect("job A did not enter retry wait in time")
            .unwrap();

        let cached_dir = scratch.join("job-b");
        std::fs::create_dir(&cached_dir).unwrap();
        let started_b = tokio::time::Instant::now();
        let (ending_b, log_b) = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            check_out_with_mirror(
                &cached_dir,
                mirror_dir,
                std::sync::Arc::clone(&mirror_lock),
                &good_base,
                &sha1,
                Some(&good_auth.git),
            ),
        )
        .await
        .expect("job B was blocked by job A holding the mirror lock during retry wait");
        assert_eq!(ending_b, None, "{log_b}");
        assert_eq!(std::fs::read_to_string(cached_dir.join("src/README")).unwrap(), "v1\n");
        assert!(started_b.elapsed() < std::time::Duration::from_secs(5));

        cancel_tx.send(crate::process::StopCause::Cancelled).unwrap();
        let ending_a = tokio::time::timeout(std::time::Duration::from_secs(5), job_a)
            .await
            .expect("job A did not stop after cancel")
            .unwrap();
        assert_eq!(
            ending_a,
            Some(crate::job::Ending::Abandon(crate::process::StopCause::Cancelled))
        );
        waiter_task.await.unwrap();
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn fuzz_run_spec_preserves_target_limits_and_container_isolation() {
        let project = crate::proto::Project {
            id: 7,
            slug: "fuzzdemo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "fuzzdemo".to_owned(),
            ..Default::default()
        };
        let run = crate::proto::Run {
            id: 11,
            project_id: 7,
            trigger_event: i32::from(crate::proto::RunTriggerEvent::Manual),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            actor: "lorenzolfm".to_owned(),
            state: i32::from(crate::proto::RunState::Running),
            ..Default::default()
        };
        let public_id = uuid::Uuid::from_u128(0x0195_0000_0000_7000_8000_0000_0000_0253);
        let spec_json = serde_json::json!({
            "target": "cbor_reader",
            "image": "ghcr.io/lorenzolfm/fuzzdemo:latest",
            "binary": "/usr/local/bin/fuzz_cbor_reader",
            "seed_corpus_dir": "/seeds/cbor_reader",
            "dictionary": "/dict/cbor_reader.dict",
            "max_len": 4096,
            "timeout_seconds": 10,
            "duration_seconds": 900,
            "cpu_millicores": 1500,
            "memory_mib": 2048,
        })
        .to_string();
        let job = crate::proto::Job {
            id: 42,
            public_id: Some(public_id.to_string()),
            run_id: 11,
            name: "fuzz:cbor_reader".to_owned(),
            kind: i32::from(crate::proto::JobKind::Fuzz),
            state: i32::from(crate::proto::JobState::Leased),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: vec!["homelab".to_owned()],
            spec_json,
            attempt: 1,
            max_attempts: 1,
            worker_id: Some(3),
            ..Default::default()
        };

        let spec = crate::job::build_batch_run_spec(&job, &run, &project, 1).unwrap();
        assert_eq!(spec.run_id, public_id);
        assert_eq!(spec.target_name, "cbor_reader");
        assert_eq!(spec.command, ["garimpo-job-run", "/usr/local/bin/fuzz_cbor_reader"]);
        assert_eq!(spec.args, ["-max_len=4096", "-timeout=10"]);
        assert!(
            !spec
                .args
                .iter()
                .any(|arg| arg == "-max_total_time" || arg.starts_with("-max_total_time=")),
            "garimpo-job-run injects -max_total_time from GARIMPO_TIME_BUDGET_SECONDS and \
             rejects caller overrides",
        );
        assert_eq!(spec.cpu_millicores.get(), 1500);
        assert_eq!(spec.memory_mib.get(), 2048);
        assert_eq!(spec.deadline_seconds.get(), 900);
        assert_eq!(spec.seed_corpus_dir.as_deref(), Some("/seeds/cbor_reader"));
        assert_eq!(spec.dictionary.as_deref(), Some("/dict/cbor_reader.dict"));

        let podman_args = runner::build_podman_run_args(
            &spec,
            &runner::PodmanRunnerConfig::new(std::path::PathBuf::from("/var/lib/garimpo-data")),
        )
        .unwrap();
        assert!(podman_args.contains(&"--network=none".to_owned()));
        assert!(podman_args.contains(&"--read-only".to_owned()));
        assert!(podman_args.contains(&"--cap-drop=ALL".to_owned()));
        assert!(podman_args.contains(&"--security-opt=no-new-privileges:true".to_owned()));
        assert!(podman_args.contains(&"--user=65532:65532".to_owned()));
        assert!(podman_args.contains(&"--cpus=1.500".to_owned()));
        assert!(podman_args.contains(&"--memory=2048m".to_owned()));
        assert!(podman_args.contains(&"GARIMPO_SEED_CORPUS_DIR=/seeds/cbor_reader".to_owned()));
        assert!(podman_args.contains(&"GARIMPO_DICT_PATH=/dict/cbor_reader.dict".to_owned()));

        let k8s_manifest =
            runner::build_job_manifest(&spec, &runner::K8sRunnerConfig::default()).unwrap();
        assert_eq!(
            k8s_manifest["spec"]["activeDeadlineSeconds"],
            900 + runner::k8s_manifest::ACTIVE_DEADLINE_GRACE_SECONDS,
        );
        let container = &k8s_manifest["spec"]["template"]["spec"]["containers"][0];
        assert_eq!(container["securityContext"]["readOnlyRootFilesystem"], true);
        assert_eq!(container["securityContext"]["allowPrivilegeEscalation"], false);
        assert_eq!(
            container["securityContext"]["capabilities"]["drop"],
            serde_json::json!(["ALL"])
        );
        assert_eq!(container["resources"]["limits"]["cpu"], "1500m");
        assert_eq!(container["resources"]["limits"]["memory"], "2048Mi");
        let env = container["env"].as_array().unwrap();
        assert!(env.iter().any(|entry| {
            entry["name"] == "GARIMPO_DICT_PATH" && entry["value"] == "/dict/cbor_reader.dict"
        }));
        assert!(env.iter().any(|entry| {
            entry["name"] == "GARIMPO_SEED_CORPUS_DIR" && entry["value"] == "/seeds/cbor_reader"
        }));
        assert!(env.iter().any(|entry| {
            entry["name"] == "GARIMPO_TIME_BUDGET_SECONDS" && entry["value"] == "900"
        }));
    }

    #[test]
    fn never_started_job_fails_with_the_kubernetes_reason_in_its_summary() {
        let job = crate::proto::Job {
            id: 1,
            kind: i32::from(crate::proto::JobKind::Fuzz),
            spec_json: r#"{"target":"totp_codes","image":"ghcr.io/lorenzolfm/garimpo-fuzz:main",
                "binary":"/targets/totp_codes"}"#
                .to_owned(),
            ..Default::default()
        };
        let run = crate::proto::Run {
            id: 1,
            project_id: 1,
            head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            ..Default::default()
        };
        let project =
            crate::proto::Project { id: 1, slug: "garimpo".to_owned(), ..Default::default() };
        let parsed = crate::job::parse_batch_job_spec(&job, &run, &project, 1).unwrap();
        let block = runner::StartBlock::new("ImagePullBackOff", Some("401 Unauthorized"));

        let ending =
            crate::job::never_started(&parsed.spec, std::time::Duration::from_secs(122), &block);

        assert_eq!(
            summary(&ending),
            (
                "failed",
                None,
                concat!(
                    "Fuzz target `totp_codes` never started, gave up after 2m 02s: ",
                    "ImagePullBackOff: 401 Unauthorized",
                )
                .to_owned(),
            ),
        );
    }

    #[test]
    fn refused_batch_job_ends_as_failed_with_reason_not_infra_failed() {
        let job = crate::proto::Job {
            id: 2,
            kind: i32::from(crate::proto::JobKind::Mutation),
            spec_json: concat!(
                r#"{"target":"garimpo-mutants","#,
                r#""image":"ghcr.io/lorenzolfm/garimpo-mutants:main","#,
                r#""cpu_millicores":2000,"memory_mib":1536}"#,
            )
            .to_owned(),
            ..Default::default()
        };
        let run = crate::proto::Run {
            id: 2,
            project_id: 1,
            head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            ..Default::default()
        };
        let project =
            crate::proto::Project { id: 1, slug: "garimpo".to_owned(), ..Default::default() };
        let parsed = crate::job::parse_batch_job_spec(&job, &run, &project, 1).unwrap();
        let refused = crate::batch::BatchError::Runner(runner::RunnerError::JobRefused {
            status: 422,
            reason: "Invalid".to_owned(),
            message: "Batch requests must equal limits and fit the garimpo-batch CPU and \
                      memory quota."
                .to_owned(),
        });

        let ending = crate::job::classify_batch_error(
            &parsed.spec,
            std::time::Duration::from_millis(40),
            &refused,
        );
        assert_eq!(
            summary(&ending),
            (
                "failed",
                None,
                concat!(
                    "Mutation target `garimpo-mutants` batch Job was refused by the cluster ",
                    "(HTTP 422 Invalid): Batch requests must equal limits and fit the ",
                    "garimpo-batch CPU and memory quota.",
                )
                .to_owned(),
            ),
        );

        let transient = crate::batch::BatchError::Runner(runner::RunnerError::KubernetesApi {
            status: 500,
            reason: "InternalError".to_owned(),
            message: "etcd timeout".to_owned(),
        });
        let infra = crate::job::classify_batch_error(
            &parsed.spec,
            std::time::Duration::from_millis(40),
            &transient,
        );
        assert!(matches!(
            infra,
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::InfraFailed(
                _
            ))
        ));

        let dirty = crate::batch::BatchError::Runner(runner::RunnerError::JobRefused {
            status: 403,
            reason: "Forbidden\0\nExtra".to_owned(),
            message: format!("line one\0\nline two {}", "é".repeat(4_000)),
        });
        let sanitized = crate::job::classify_batch_error(
            &parsed.spec,
            std::time::Duration::from_millis(40),
            &dirty,
        );
        let (state, code, text) = summary(&sanitized);
        assert_eq!(state, "failed");
        assert_eq!(code, None);
        assert!(text.len() <= crate::job::BATCH_REFUSAL_SUMMARY_BYTES_MAX);
        assert!(!text.contains('\0'));
        assert!(!text.contains('\n'));
        assert!(text.contains("(HTTP 403 Forbidden Extra): line one line two"));
    }

    #[test]
    fn fuzz_spec_rejects_zero_limits_and_derives_distinct_run_ids_and_retry_codes() {
        let project =
            crate::proto::Project { id: 7, slug: "fuzzdemo".to_owned(), ..Default::default() };
        let run = crate::proto::Run {
            id: 11,
            project_id: 7,
            head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            ..Default::default()
        };
        let mut job = crate::proto::Job {
            id: 2,
            public_id: None,
            run_id: 11,
            name: "fuzz:cbor_reader".to_owned(),
            kind: i32::from(crate::proto::JobKind::Fuzz),
            spec_json: serde_json::json!({
                "binary": "/usr/local/bin/fuzz_cbor_reader",
                "max_len": 0,
            })
            .to_string(),
            ..Default::default()
        };
        assert!(crate::job::build_batch_run_spec(&job, &run, &project, 1).is_err());

        job.spec_json = serde_json::json!({
            "binary": "/usr/local/bin/fuzz_cbor_reader",
            "timeout_seconds": 0,
        })
        .to_string();
        assert!(crate::job::build_batch_run_spec(&job, &run, &project, 1).is_err());

        let fallback_lease_1 = crate::job::batch_run_id(&job, 1);
        let fallback_lease_2 = crate::job::batch_run_id(&job, 2);
        assert!(!fallback_lease_1.is_nil());
        assert!(!fallback_lease_2.is_nil());
        assert_ne!(fallback_lease_1, fallback_lease_2);

        let public_id = uuid::Uuid::from_u128(0x0195_0000_0000_7000_8000_0000_0000_0253);
        job.public_id = Some(public_id.to_string());
        assert_eq!(crate::job::batch_run_id(&job, 1), public_id);
        let retry_id = crate::job::batch_run_id(&job, 2);
        assert_ne!(retry_id, public_id);
        assert!(!retry_id.is_nil());

        assert_eq!(
            crate::job::upload_artifact_retry_action(
                &tonic::Status::already_exists("dup"),
                1,
                std::time::Duration::ZERO
            ),
            crate::job::CompleteRetryAction::Stop,
        );
        assert_eq!(
            crate::job::upload_artifact_retry_action(
                &tonic::Status::resource_exhausted("too big"),
                1,
                std::time::Duration::ZERO
            ),
            crate::job::CompleteRetryAction::Stop,
        );
        assert!(matches!(
            crate::job::upload_artifact_retry_action(
                &tonic::Status::unavailable("down"),
                1,
                std::time::Duration::ZERO
            ),
            crate::job::CompleteRetryAction::RetryAfterBackoff(_),
        ));
    }

    #[test]
    fn parse_batch_job_spec_enforces_mutation_diff_bounds_mode_and_scope() {
        let project =
            crate::proto::Project { id: 7, slug: "fuzzdemo".to_owned(), ..Default::default() };
        let base_sha = "1".repeat(40);
        let run = crate::proto::Run {
            id: 11,
            project_id: 7,
            head_sha: "2".repeat(40),
            base_sha: Some(base_sha.clone()),
            ..Default::default()
        };
        let make_job = |kind: crate::proto::JobKind, spec: serde_json::Value| crate::proto::Job {
            id: 5,
            run_id: 11,
            name: "mutation-diff".to_owned(),
            kind: i32::from(kind),
            spec_json: spec.to_string(),
            ..Default::default()
        };

        let default_diff = make_job(
            crate::proto::JobKind::Mutation,
            serde_json::json!({
                "mode": "diff",
                "target": "demo-mutants",
                "image": "ghcr.io/lorenzolfm/demo-mutants:main",
            }),
        );
        let parsed = crate::job::parse_batch_job_spec(&default_diff, &run, &project, 1).unwrap();
        assert!(!parsed.allows_overrun);
        assert_eq!(
            parsed.spec.deadline_seconds.get(),
            project_config::MUTATION_DIFF_TIMEOUT_SECONDS_DEFAULT,
        );
        assert_eq!(parsed.diff_request.unwrap().base_sha, base_sha);

        let fuzz_with_mode = make_job(
            crate::proto::JobKind::Fuzz,
            serde_json::json!({
                "mode": "diff",
                "binary": "/targets/foo",
            }),
        );
        assert!(crate::job::parse_batch_job_spec(&fuzz_with_mode, &run, &project, 1).is_err());

        let unknown_mode = make_job(
            crate::proto::JobKind::Mutation,
            serde_json::json!({ "mode": "full", "image": "ghcr.io/lorenzolfm/demo:main" }),
        );
        assert!(crate::job::parse_batch_job_spec(&unknown_mode, &run, &project, 1).is_err());

        let zero_base = make_job(
            crate::proto::JobKind::Mutation,
            serde_json::json!({
                "mode": "diff",
                "base_sha": "0".repeat(40),
                "image": "ghcr.io/lorenzolfm/demo:main",
            }),
        );
        assert!(crate::job::parse_batch_job_spec(&zero_base, &run, &project, 1).is_err());

        let bad_scope = make_job(
            crate::proto::JobKind::Mutation,
            serde_json::json!({
                "mode": "diff",
                "image": "ghcr.io/lorenzolfm/demo:main",
                "scope": ["--in-diff", "/tmp/evil.diff"],
            }),
        );
        assert!(crate::job::parse_batch_job_spec(&bad_scope, &run, &project, 1).is_err());
    }

    #[test]
    fn mutation_batch_spec_injects_shard_and_preserves_explicit_scope_shard() {
        let project =
            crate::proto::Project { id: 7, slug: "mutdemo".to_owned(), ..Default::default() };
        let run = crate::proto::Run {
            id: 11,
            project_id: 7,
            head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            ..Default::default()
        };
        let make_job = |spec: serde_json::Value| crate::proto::Job {
            id: 42,
            public_id: None,
            run_id: 11,
            name: "mutation:core".to_owned(),
            kind: i32::from(crate::proto::JobKind::Mutation),
            spec_json: spec.to_string(),
            ..Default::default()
        };

        let sharded = make_job(serde_json::json!({
            "target": "core",
            "image": "ghcr.io/lorenzolfm/mutdemo:latest",
            "package": "core",
            "scope": ["--jobs", "2"],
            "shard_index": 3,
            "shard_count": 7,
            "duration_seconds": 3600,
        }));
        let spec = crate::job::build_batch_run_spec(&sharded, &run, &project, 1).unwrap();
        assert_eq!(spec.command, ["garimpo-job-run", "cargo", "mutants"]);
        assert_eq!(spec.args, ["--package", "core", "--shard", "3/7", "--jobs", "2"]);

        let single_shard = make_job(serde_json::json!({
            "image": "ghcr.io/lorenzolfm/mutdemo:latest",
            "shard_index": 0,
            "shard_count": 1,
        }));
        let spec = crate::job::build_batch_run_spec(&single_shard, &run, &project, 1).unwrap();
        assert_eq!(spec.args, ["--shard", "0/1"]);

        let explicit_split = make_job(serde_json::json!({
            "image": "ghcr.io/lorenzolfm/mutdemo:latest",
            "package": "core",
            "scope": ["--shard", "1/4", "--jobs", "2"],
            "shard_index": 3,
            "shard_count": 7,
        }));
        let spec = crate::job::build_batch_run_spec(&explicit_split, &run, &project, 1).unwrap();
        assert_eq!(spec.args, ["--package", "core", "--shard", "1/4", "--jobs", "2"]);

        let explicit_eq = make_job(serde_json::json!({
            "image": "ghcr.io/lorenzolfm/mutdemo:latest",
            "scope": ["--shard=2/5"],
            "shard_index": 3,
            "shard_count": 7,
        }));
        let spec = crate::job::build_batch_run_spec(&explicit_eq, &run, &project, 1).unwrap();
        assert_eq!(spec.args, ["--shard=2/5"]);

        let after_double_dash = make_job(serde_json::json!({
            "image": "ghcr.io/lorenzolfm/mutdemo:latest",
            "scope": ["--jobs", "2", "--", "--shard", "ignored"],
            "shard_index": 4,
            "shard_count": 7,
        }));
        let spec = crate::job::build_batch_run_spec(&after_double_dash, &run, &project, 1).unwrap();
        assert_eq!(spec.args, ["--shard", "4/7", "--jobs", "2", "--", "--shard", "ignored"]);

        let unsharded = make_job(serde_json::json!({
            "image": "ghcr.io/lorenzolfm/mutdemo:latest",
            "scope": ["--jobs", "2"],
        }));
        let spec = crate::job::build_batch_run_spec(&unsharded, &run, &project, 1).unwrap();
        assert_eq!(spec.args, ["--jobs", "2"]);

        for invalid in [
            serde_json::json!({ "shard_index": 0 }),
            serde_json::json!({ "shard_count": 7 }),
            serde_json::json!({ "shard_index": 0, "shard_count": 0 }),
            serde_json::json!({ "shard_index": 0, "shard_count": 32 }),
            serde_json::json!({ "shard_index": 7, "shard_count": 7 }),
            serde_json::json!({ "shard_index": 8, "shard_count": 7 }),
        ] {
            let job = make_job(invalid);
            assert!(crate::job::build_batch_run_spec(&job, &run, &project, 1).is_err());
        }
    }

    #[test]
    fn parse_batch_job_spec_honours_allow_overrun_only_for_non_diff_mutation_jobs() {
        let project =
            crate::proto::Project { id: 7, slug: "mutdemo".to_owned(), ..Default::default() };
        let base_sha = "1111111111111111111111111111111111111111";
        let run = crate::proto::Run {
            id: 11,
            project_id: 7,
            head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            base_sha: Some(base_sha.to_owned()),
            ..Default::default()
        };
        let make_job = |kind: crate::proto::JobKind, spec: serde_json::Value| crate::proto::Job {
            id: 42,
            public_id: None,
            run_id: 11,
            name: "mutation:core".to_owned(),
            kind: i32::from(kind),
            spec_json: spec.to_string(),
            ..Default::default()
        };

        let allow = make_job(
            crate::proto::JobKind::Mutation,
            serde_json::json!({
                "image": "ghcr.io/lorenzolfm/mutdemo:latest",
                "duration_seconds": 600,
                "overrun_policy": "allow_overrun",
            }),
        );
        let parsed_allow = crate::job::parse_batch_job_spec(&allow, &run, &project, 1).unwrap();
        assert!(parsed_allow.allows_overrun);
        assert_eq!(parsed_allow.window_deadline_seconds.get(), 600);
        assert_eq!(parsed_allow.spec.deadline_seconds, runner::spec::DEFAULT_MAX_DEADLINE_SECONDS,);

        let kill = make_job(
            crate::proto::JobKind::Mutation,
            serde_json::json!({
                "image": "ghcr.io/lorenzolfm/mutdemo:latest",
                "duration_seconds": 600,
                "overrun_policy": "kill_at_end",
            }),
        );
        let parsed_kill = crate::job::parse_batch_job_spec(&kill, &run, &project, 1).unwrap();
        assert!(!parsed_kill.allows_overrun);
        assert_eq!(parsed_kill.spec.deadline_seconds.get(), 600);

        let diff_with_allow = make_job(
            crate::proto::JobKind::Mutation,
            serde_json::json!({
                "mode": "diff",
                "image": "ghcr.io/lorenzolfm/mutdemo:latest",
                "duration_seconds": 300,
                "overrun_policy": "allow_overrun",
            }),
        );
        let parsed_diff =
            crate::job::parse_batch_job_spec(&diff_with_allow, &run, &project, 1).unwrap();
        assert!(!parsed_diff.allows_overrun);
        assert_eq!(parsed_diff.spec.deadline_seconds.get(), 300);

        let zero_duration = make_job(
            crate::proto::JobKind::Mutation,
            serde_json::json!({
                "image": "ghcr.io/lorenzolfm/mutdemo:latest",
                "duration_seconds": 0,
                "overrun_policy": "allow_overrun",
            }),
        );
        assert!(crate::job::parse_batch_job_spec(&zero_duration, &run, &project, 1).is_err());
    }

    #[test]
    fn batch_slot_hold_derives_from_memory_or_explicit_override() {
        let slot_mem = std::num::NonZeroU32::new(2_048).unwrap();
        let max_conc = std::num::NonZeroU16::new(4).unwrap();
        let make = |kind: crate::proto::JobKind, name: &str, spec: serde_json::Value| {
            crate::proto::LeasedJobAssignment {
                expected_size: None,
                job: Some(crate::proto::Job {
                    id: 1,
                    name: name.to_owned(),
                    kind: i32::from(kind),
                    spec_json: spec.to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            }
        };

        let ci = make(crate::proto::JobKind::NixBuild, "clippy", serde_json::json!({}));
        assert_eq!(crate::job::batch_slot_hold_for_assignment(&ci, slot_mem, max_conc), None);

        let fuzz_1g = make(
            crate::proto::JobKind::Fuzz,
            "fuzz:assertion",
            serde_json::json!({ "target": "assertion", "memory_mib": 1024 }),
        );
        assert_eq!(
            crate::job::batch_slot_hold_for_assignment(&fuzz_1g, slot_mem, max_conc),
            Some((0, "fuzz:assertion".to_owned())),
        );

        let mut_4g = make(
            crate::proto::JobKind::Mutation,
            "mutation:garimpo-mutants",
            serde_json::json!({ "target": "garimpo-mutants", "memory_mib": 4096 }),
        );
        assert_eq!(
            crate::job::batch_slot_hold_for_assignment(&mut_4g, slot_mem, max_conc),
            Some((2, "mutation:garimpo-mutants".to_owned())),
        );

        let mut_override = make(
            crate::proto::JobKind::Mutation,
            "mutation:garimpo-mutants",
            serde_json::json!({
                "target": "garimpo-mutants",
                "memory_mib": 4096,
                "ci_slot_weight": 3,
            }),
        );
        assert_eq!(
            crate::job::batch_slot_hold_for_assignment(&mut_override, slot_mem, max_conc),
            Some((3, "mutation:garimpo-mutants".to_owned())),
        );

        let mut_zero_override = make(
            crate::proto::JobKind::Mutation,
            "mutation:garimpo-mutants",
            serde_json::json!({
                "target": "garimpo-mutants",
                "memory_mib": 4096,
                "ci_slot_weight": 0,
            }),
        );
        assert_eq!(
            crate::job::batch_slot_hold_for_assignment(&mut_zero_override, slot_mem, max_conc),
            Some((0, "mutation:garimpo-mutants".to_owned())),
        );
    }

    #[test]
    fn annotations_summary_json_from_tails_combines_streams_and_masks_secrets() {
        let secret = crate::secrets::SecretValue::new("ghp_TopSecretValue123456");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let stdout = b"::warning file=src/lib.rs,line=4::warn ghp_TopSecretValue123456";
        let stderr = b"error[E0425]: cannot find value\n  --> src/main.rs:9:2\n";
        let json = crate::job::annotations_summary_json_from_tails(stdout, stderr, &masker)
            .expect("annotations summary_json");
        assert!(!json.contains("ghp_TopSecretValue123456"));
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let items = parsed["annotations"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["path"], "src/main.rs");
        assert_eq!(items[0]["annotation_level"], "failure");
        assert_eq!(items[1]["path"], "src/lib.rs");
        assert_eq!(items[1]["annotation_level"], "warning");

        let empty = crate::job::annotations_summary_json_from_tails(b"all good\n", b"", &masker);
        assert!(empty.is_none());
    }

    #[test]
    fn annotations_summary_json_from_tails_skips_the_cut_first_line_of_a_full_tail() {
        let mut tail = b"rc/cut.rs:1:1: error: cut\nsrc/whole.rs:2:1: error: whole\n".to_vec();
        tail.resize(crate::process::STDERR_TAIL_BYTES_MAX, b'x');
        let masker = crate::secrets::SecretMasker::empty();
        let json = crate::job::annotations_summary_json_from_tails(b"", &tail, &masker)
            .expect("annotations summary_json");
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let items = parsed["annotations"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["path"], "src/whole.rs");
    }

    #[test]
    fn plans_eval_jobs_for_matrix_steps_with_arch_routing_and_fan_in_limits() {
        let eval_job = crate::proto::Job {
            earlier_attempts: Vec::new(),
            failure_cause: 0,
            failure_line: None,
            retry_at: None,
            lost_on_workers: Vec::new(),
            lost_lease_terminal: false,
            id: 1,
            run_id: 1,
            name: "nix-eval".to_owned(),
            kind: i32::from(crate::proto::JobKind::NixEval),
            depends_on: Vec::new(),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: vec!["homelab-2".to_owned()],
            spec_json: "{}".to_owned(),
            state: i32::from(crate::proto::JobState::Running),
            attempt: 1,
            max_attempts: 1,
            worker_id: Some(1),
            lease_id: 1,
            lease_expires_at: None,
            github_check_run_id: None,
            replaced_by_run_id: None,
            reused_from_run_id: None,
            wait_reason: None,
            placement: None,
            network_failure: false,
            measured_size: None,
            expected_size: None,
            summary_markdown: None,
            exit_code: None,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            public_id: None,
        };
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "test"
arch = "{matrix.arch}"
labels = ["tier-{matrix.profile}"]
command = "echo {matrix.arch}-{matrix.profile}"
[steps.matrix]
arch = ["x86_64-linux", "aarch64-linux", "aarch64-darwin"]
profile = ["debug", "release"]
exclude = [{ arch = "aarch64-darwin", profile = "release" }]

[[steps]]
name = "publish"
needs = ["test"]
command = "echo publish"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let planned = crate::job::plan_eval_jobs(
            &eval_job,
            &[],
            &config,
            &crate::config::RunContext::push("refs/heads/main"),
            &crate::changed_files::ChangedFiles::Unknown,
            &crate::check_conditions::Skips::new(),
            crate::reuse_key::Context { base_sha: None, publishes_builds: false },
        )
        .unwrap();
        assert_eq!(planned.step_count, 6);
        assert_eq!(planned.jobs.len(), 6);

        let x86_debug = planned.jobs.iter().find(|j| j.name == "test/x86_64-linux/debug").unwrap();
        assert_eq!(
            x86_debug.required_arch,
            Some(crate::proto::WorkerArchInput {
                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
            })
        );
        assert_eq!(x86_debug.required_labels, vec!["homelab-2", "tier-debug"]);

        let darwin_debug =
            planned.jobs.iter().find(|j| j.name == "test/aarch64-darwin/debug").unwrap();
        assert_eq!(
            darwin_debug.required_arch,
            Some(crate::proto::WorkerArchInput {
                arch: Some(crate::proto::worker_arch_input::Arch::Aarch64(())),
            })
        );

        let publish = planned.jobs.iter().find(|j| j.name == "publish").unwrap();
        assert_eq!(
            publish.depends_on,
            vec![
                "test/x86_64-linux/debug",
                "test/x86_64-linux/release",
                "test/aarch64-linux/debug",
                "test/aarch64-linux/release",
                "test/aarch64-darwin/debug",
            ]
        );

        let mut wide_values = Vec::with_capacity(crate::job::JOB_DEPENDENCIES_MAX + 1);
        for i in 0..=crate::job::JOB_DEPENDENCIES_MAX {
            wide_values.push(format!("\"v{i}\""));
        }
        let wide_toml = format!(
            "[nix]\nenabled = false\n\n[[steps]]\nname = \"fan\"\ncommand = \"true\"\n\
             [steps.matrix]\nid = [{}]\n\n[[steps]]\nname = \"join\"\nneeds = [\"fan\"]\n\
             command = \"true\"\n",
            wide_values.join(", "),
        );
        let wide_cfg = crate::config::CiConfig::parse_toml(&wide_toml).unwrap();
        let Err(err) = crate::job::plan_eval_jobs(
            &eval_job,
            &[],
            &wide_cfg,
            &crate::config::RunContext::push("refs/heads/main"),
            &crate::changed_files::ChangedFiles::Unknown,
            &crate::check_conditions::Skips::new(),
            crate::reuse_key::Context { base_sha: None, publishes_builds: false },
        ) else {
            panic!("expected fan-in limit error");
        };
        assert!(err.contains("exceeding maximum"), "{err}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn executes_expanded_matrix_ci_toml_step_with_interpolated_env_and_command() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-matrix-step-{}", uuid::Uuid::new_v4()));
        let root = scratch.join("origin");
        let author = scratch.join("author");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        git(&author, &["config", "user.email", "test@example.com"]);
        git(&author, &["config", "user.name", "Test"]);

        let host = crate::HostInfo::detect().unwrap().nix_system();
        let ci_toml = format!(
            "[nix]\nenabled = false\n\n[[steps]]\nname = \"matrix-echo\"\n\
             arch = \"{{matrix.arch}}\"\n\
             env = {{ PROFILE = \"{{matrix.profile}}\" }}\n\
             command = \"printf 'RUN=%s:%s\\n' \\\"{{matrix.arch}}\\\" \\\"$PROFILE\\\"\"\n\
             [steps.matrix]\narch = [\"{host}\"]\nprofile = [\"debug\", \"release\"]\n"
        );
        std::fs::write(author.join("ci.toml"), ci_toml).unwrap();
        git(&author, &["add", "ci.toml"]);
        git(&author, &["commit", "--quiet", "-m", "add matrix ci.toml"]);
        let head_sha = git(&author, &["rev-parse", "HEAD"]);

        let bare = root.join("lorenzolfm/garimpo.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
        );
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

        let context = test_context(
            &scratch,
            format!("file://{}", root.display()),
            "nix".to_owned(),
            "nix-eval-jobs".to_owned(),
        );
        let project = crate::proto::Project {
            id: 1,
            slug: "garimpo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "garimpo".to_owned(),
            github_repo_id: Some(100),
            installation_id: Some(200),
            visibility: i32::from(crate::proto::ProjectVisibility::Private),
            mode: i32::from(crate::proto::ProjectMode::Gate),
            trust_policy: None,
            default_labels: vec!["homelab-2".to_owned()],
            config_override_toml: None,
            enabled: true,
            created_at: None,
            updated_at: None,
            managed_in_git: true,
            last_run_has_x86_64_linux_checks: None,
            cache_name: None,
            default_branch: "main".to_owned(),
            config_sync_error: None,
            config_sync_error_at: None,
            hold_bot_pull_requests: false,
        };
        let run = crate::proto::Run {
            ci_schedule: None,
            failure_cause: 0,
            id: 10,
            project_id: 1,
            trigger_event: i32::from(crate::proto::RunTriggerEvent::Push),
            ref_name: "refs/heads/main".to_owned(),
            head_sha,
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            state: i32::from(crate::proto::RunState::Running),
            cancel_reason: None,
            superseded_by_run_id: None,
            version: 1,
            annotations_version: 0,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            pr_sender_is_bot: None,
            pr_prior_human_push: None,
            activity: None,
            priority: i32::from(crate::proto::RunPriority::High),
            priority_reason: i32::from(crate::proto::RunPriorityReason::Push),
            root_flake_has_x86_64_linux_checks: None,
            public_id: None,
            inputs: std::collections::HashMap::new(),
        };
        let expanded_step = format!("matrix-echo/{host}/release");
        let job = crate::proto::Job {
            earlier_attempts: Vec::new(),
            failure_cause: 0,
            failure_line: None,
            retry_at: None,
            lost_on_workers: Vec::new(),
            lost_lease_terminal: false,
            id: 21,
            run_id: 10,
            name: expanded_step.clone(),
            kind: i32::from(crate::proto::JobKind::Step),
            depends_on: Vec::new(),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: vec!["homelab-2".to_owned()],
            spec_json: serde_json::json!({ "ci_toml_step": expanded_step }).to_string(),
            state: i32::from(crate::proto::JobState::Running),
            attempt: 1,
            max_attempts: 1,
            worker_id: Some(1),
            lease_id: 1,
            lease_expires_at: None,
            github_check_run_id: None,
            replaced_by_run_id: None,
            reused_from_run_id: None,
            wait_reason: None,
            placement: None,
            network_failure: false,
            measured_size: None,
            expected_size: None,
            summary_markdown: None,
            exit_code: None,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            public_id: None,
        };
        let assignment = crate::proto::LeasedJobAssignment {
            expected_size: None,
            job: Some(job.clone()),
            run: Some(run),
            project: Some(project),
            lease_id: 1,
            lease_expires_at: None,
            secrets: Vec::new(),
            clone_token: None,
            cache_push_name: None,
            cache_substituter: None,
            cache_machines: Vec::new(),
            assigned_cores: None,
            cache_upstream_public_keys: Vec::new(),
            cache_push_branches: Vec::new(),
            log_positions: true,
        };

        let job_scratch = context.jobs_dir.join("matrix-release");
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let (ending, _stats) = crate::job::execute(
            &context,
            &assignment,
            None,
            &job,
            &job_scratch,
            &mut context.local_work.share().await,
            &logs,
            &mut stopper,
        )
        .await;
        drop(logs);
        let mut log_bytes = Vec::new();
        while let Some((_, bytes, _)) = receiver.recv().await {
            log_bytes.extend_from_slice(&bytes);
        }
        let log_text = String::from_utf8(log_bytes).unwrap();
        assert_eq!(summary(&ending).0, "succeeded", "{log_text}");
        assert!(log_text.contains(&format!("RUN={host}:release")), "{log_text}");
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn builds_step_context_env_and_forwards_container_keys() {
        let project = crate::proto::Project {
            id: 1,
            slug: "garimpo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "garimpo".to_owned(),
            github_repo_id: Some(100),
            installation_id: Some(200),
            visibility: i32::from(crate::proto::ProjectVisibility::Private),
            mode: i32::from(crate::proto::ProjectMode::Gate),
            trust_policy: None,
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
            created_at: None,
            updated_at: None,
            managed_in_git: true,
            last_run_has_x86_64_linux_checks: None,
            cache_name: None,
            default_branch: "main".to_owned(),
            config_sync_error: None,
            config_sync_error_at: None,
            hold_bot_pull_requests: false,
        };
        let mut run = crate::proto::Run {
            ci_schedule: None,
            failure_cause: 0,
            id: 42,
            project_id: 1,
            trigger_event: i32::from(crate::proto::RunTriggerEvent::PullRequest),
            ref_name: "refs/pull/74/head".to_owned(),
            head_sha: "a".repeat(40),
            base_sha: Some("b".repeat(40)),
            pr_number: Some(74),
            actor: "lorenzolfm".to_owned(),
            state: i32::from(crate::proto::RunState::Running),
            cancel_reason: None,
            superseded_by_run_id: None,
            version: 1,
            annotations_version: 0,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            pr_sender_is_bot: None,
            pr_prior_human_push: None,
            activity: None,
            priority: i32::from(crate::proto::RunPriority::High),
            priority_reason: i32::from(crate::proto::RunPriorityReason::Push),
            root_flake_has_x86_64_linux_checks: None,
            public_id: Some("run-public-42".to_owned()),
            inputs: std::collections::HashMap::new(),
        };
        let mut job = crate::proto::Job {
            earlier_attempts: Vec::new(),
            failure_cause: 0,
            failure_line: None,
            retry_at: None,
            lost_on_workers: Vec::new(),
            lost_lease_terminal: false,
            id: 99,
            run_id: 42,
            name: "lint".to_owned(),
            kind: i32::from(crate::proto::JobKind::Step),
            depends_on: Vec::new(),
            required_arch: i32::from(crate::proto::WorkerArch::X8664),
            required_labels: Vec::new(),
            spec_json: "{}".to_owned(),
            state: i32::from(crate::proto::JobState::Running),
            attempt: 2,
            max_attempts: 3,
            worker_id: Some(1),
            lease_id: 1,
            lease_expires_at: None,
            github_check_run_id: None,
            replaced_by_run_id: None,
            reused_from_run_id: None,
            wait_reason: None,
            placement: None,
            network_failure: false,
            measured_size: None,
            expected_size: None,
            summary_markdown: None,
            exit_code: None,
            created_at: None,
            started_at: None,
            finished_at: None,
            updated_at: None,
            public_id: Some("job-public-99".to_owned()),
        };

        let run_context = crate::job::run_context_from_proto(&run).unwrap();
        let pr_vars: std::collections::BTreeMap<&str, String> =
            crate::job::build_step_context_env(&run_context, &run, &job, &project)
                .into_iter()
                .collect();
        assert_eq!(pr_vars.get("GARIMPO_SHA").map(String::as_str), Some("a".repeat(40).as_str()));
        assert_eq!(pr_vars.get("GARIMPO_REF").map(String::as_str), Some("refs/pull/74/head"));
        assert_eq!(pr_vars.get("GARIMPO_REF_NAME").map(String::as_str), Some("refs/pull/74/head"));
        assert_eq!(pr_vars.get("GARIMPO_EVENT").map(String::as_str), Some("pull_request"));
        assert_eq!(pr_vars.get("GARIMPO_PR_NUMBER").map(String::as_str), Some("74"));
        assert_eq!(pr_vars.get("GARIMPO_RUN_ID").map(String::as_str), Some("run-public-42"));
        assert_eq!(pr_vars.get("GARIMPO_JOB_ID").map(String::as_str), Some("job-public-99"));
        assert_eq!(pr_vars.get("GARIMPO_JOB_NAME").map(String::as_str), Some("lint"));
        assert_eq!(pr_vars.get("GARIMPO_JOB_ATTEMPT").map(String::as_str), Some("2"));
        assert_eq!(pr_vars.get("GARIMPO_ACTOR").map(String::as_str), Some("lorenzolfm"));
        assert_eq!(
            pr_vars.get("GARIMPO_REPOSITORY").map(String::as_str),
            Some("lorenzolfm/garimpo")
        );
        assert_eq!(pr_vars.get("GARIMPO_PROJECT_SLUG").map(String::as_str), Some("garimpo"));
        assert_eq!(pr_vars.get("GARIMPO_DEFAULT_BRANCH").map(String::as_str), Some("main"));

        let container_cfg = crate::config::CiConfig::parse_toml(
            r#"
[[steps]]
name = "lint"
command = ["true"]
[steps.env]
CUSTOM_FLAG = "1"
[steps.sandbox]
mode = "container"
image = "alpine:3.21"
"#,
        )
        .unwrap();
        let built = crate::job::build_step_context_env(&run_context, &run, &job, &project);
        let empty_inputs = std::collections::BTreeMap::new();
        let empty_secret_keys = std::collections::BTreeSet::new();
        let forwarded = crate::job::step_forwarded_env_keys(
            &container_cfg.steps[0],
            &empty_inputs,
            &empty_secret_keys,
            &[],
            run.base_sha.as_deref(),
            &built,
        );
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let exec_cfg =
            crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env);
        let invocation = crate::step::build_step_invocation_with_summary(
            &container_cfg.steps[0],
            std::path::Path::new("/tmp/repo"),
            &exec_cfg,
            &forwarded,
            None,
        );
        for key in [
            "CUSTOM_FLAG",
            "CI",
            "GARIMPO",
            "GARIMPO_BASE_SHA",
            "GARIMPO_SHA",
            "GARIMPO_REF",
            "GARIMPO_REF_NAME",
            "GARIMPO_EVENT",
            "GARIMPO_PR_NUMBER",
            "GARIMPO_RUN_ID",
            "GARIMPO_JOB_ID",
            "GARIMPO_JOB_NAME",
            "GARIMPO_JOB_ATTEMPT",
            "GARIMPO_ACTOR",
            "GARIMPO_REPOSITORY",
            "GARIMPO_PROJECT_SLUG",
            "GARIMPO_DEFAULT_BRANCH",
        ] {
            assert!(
                invocation.args.windows(2).any(|pair| pair[0] == "--env" && pair[1] == key),
                "expected --env {key} in {:?}",
                invocation.args
            );
        }

        run.ref_name.clear();
        run.pr_number = None;
        run.actor.clear();
        run.public_id = None;
        job.public_id = None;
        let mut minimal_project = project;
        minimal_project.github_owner.clear();
        minimal_project.slug.clear();
        minimal_project.default_branch.clear();

        let minimal_context = crate::job::run_context_from_proto(&run).unwrap();
        let minimal_vars: std::collections::BTreeMap<&str, String> =
            crate::job::build_step_context_env(&minimal_context, &run, &job, &minimal_project)
                .into_iter()
                .collect();
        assert_eq!(minimal_vars.get("GARIMPO_EVENT").map(String::as_str), Some("pull_request"));
        assert!(!minimal_vars.contains_key("GARIMPO_REF"));
        assert!(!minimal_vars.contains_key("GARIMPO_REF_NAME"));
        assert!(!minimal_vars.contains_key("GARIMPO_PR_NUMBER"));
        assert!(!minimal_vars.contains_key("GARIMPO_ACTOR"));
        assert!(!minimal_vars.contains_key("GARIMPO_REPOSITORY"));
        assert!(!minimal_vars.contains_key("GARIMPO_PROJECT_SLUG"));
        assert!(!minimal_vars.contains_key("GARIMPO_DEFAULT_BRANCH"));
        assert_eq!(minimal_vars.get("GARIMPO_RUN_ID").map(String::as_str), Some("42"));
        assert_eq!(minimal_vars.get("GARIMPO_JOB_ID").map(String::as_str), Some("99"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn command_job_fails_when_the_run_has_no_trigger_event() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-no-event-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let context = test_context(
            &scratch,
            format!("file://{}", scratch.display()),
            "nix".to_owned(),
            "nix-eval-jobs".to_owned(),
        );
        let job = crate::proto::Job {
            id: 20,
            run_id: 10,
            name: "no-event".to_owned(),
            kind: i32::from(crate::proto::JobKind::Step),
            spec_json: serde_json::json!({ "command": ["true"] }).to_string(),
            ..Default::default()
        };
        let assignment = crate::proto::LeasedJobAssignment {
            job: Some(job.clone()),
            run: Some(crate::proto::Run {
                id: 10,
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "a".repeat(40),
                ..Default::default()
            }),
            project: Some(crate::proto::Project {
                id: 1,
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                ..Default::default()
            }),
            lease_id: 1,
            ..Default::default()
        };
        let (logs, _receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let (ending, _stats) = crate::job::execute(
            &context,
            &assignment,
            None,
            &job,
            &context.jobs_dir.join("no-event"),
            &mut context.local_work.share().await,
            &logs,
            &mut stopper,
        )
        .await;
        let (outcome, _, reason) = summary(&ending);
        assert_eq!(outcome, "failed", "{reason}");
        assert!(reason.contains("unspecified or unknown trigger_event"), "{reason}");
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn execute_step_exports_builtin_context_vars_across_events_and_targets() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-context-vars-{}", uuid::Uuid::new_v4()));
        let author = scratch.join("author");
        let root = scratch.join("repos");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();

        let dump_cmd = concat!(
            "printf 'CI=%s\\n' \"${CI:-<unset>}\"; ",
            "printf 'GARIMPO=%s\\n' \"${GARIMPO:-<unset>}\"; ",
            "printf 'SHA=%s\\n' \"${GARIMPO_SHA:-<unset>}\"; ",
            "printf 'REF=%s\\n' \"${GARIMPO_REF:-<unset>}\"; ",
            "printf 'REF_NAME=%s\\n' \"${GARIMPO_REF_NAME:-<unset>}\"; ",
            "printf 'EVENT=%s\\n' \"${GARIMPO_EVENT:-<unset>}\"; ",
            "printf 'PR=%s\\n' \"${GARIMPO_PR_NUMBER:-<unset>}\"; ",
            "printf 'RUN_ID=%s\\n' \"${GARIMPO_RUN_ID:-<unset>}\"; ",
            "printf 'JOB_ID=%s\\n' \"${GARIMPO_JOB_ID:-<unset>}\"; ",
            "printf 'JOB_NAME=%s\\n' \"${GARIMPO_JOB_NAME:-<unset>}\"; ",
            "printf 'ATTEMPT=%s\\n' \"${GARIMPO_JOB_ATTEMPT:-<unset>}\"; ",
            "printf 'ACTOR=%s\\n' \"${GARIMPO_ACTOR:-<unset>}\"; ",
            "printf 'REPO=%s\\n' \"${GARIMPO_REPOSITORY:-<unset>}\"; ",
            "printf 'SLUG=%s\\n' \"${GARIMPO_PROJECT_SLUG:-<unset>}\"; ",
            "printf 'DEFAULT_BRANCH=%s\\n' \"${GARIMPO_DEFAULT_BRANCH:-<unset>}\"; ",
            "printf 'BASE=%s\\n' \"${GARIMPO_BASE_SHA:-<unset>}\"",
        );

        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(
            author.join("ci.toml"),
            format!("[[steps]]\nname = \"dump\"\ncommand = {dump_cmd:?}\n"),
        )
        .unwrap();
        git(&author, &["add", "ci.toml"]);
        git(&author, &["commit", "--quiet", "-m", "initial"]);
        let base_sha = git(&author, &["rev-parse", "HEAD"]);
        std::fs::write(author.join("second.txt"), "two\n").unwrap();
        git(&author, &["add", "second.txt"]);
        git(&author, &["commit", "--quiet", "-m", "second"]);
        let head_sha = git(&author, &["rev-parse", "HEAD"]);

        let bare = root.join("lorenzolfm/garimpo.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
        );
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

        let mut context = test_context(
            &scratch,
            format!("file://{}", root.display()),
            "nix".to_owned(),
            "nix-eval-jobs".to_owned(),
        );
        context.options.command = vec!["/bin/sh".to_owned(), "-c".to_owned(), dump_cmd.to_owned()];

        let project = crate::proto::Project {
            id: 1,
            slug: "garimpo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "garimpo".to_owned(),
            github_repo_id: Some(100),
            installation_id: Some(200),
            visibility: i32::from(crate::proto::ProjectVisibility::Private),
            mode: i32::from(crate::proto::ProjectMode::Gate),
            trust_policy: None,
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
            created_at: None,
            updated_at: None,
            managed_in_git: true,
            last_run_has_x86_64_linux_checks: None,
            cache_name: None,
            default_branch: "main".to_owned(),
            config_sync_error: None,
            config_sync_error_at: None,
            hold_bot_pull_requests: false,
        };

        let cases = [
            (
                "push-step",
                crate::proto::RunTriggerEvent::Push,
                "refs/heads/main",
                "main",
                "push",
                None,
                None,
                serde_json::json!({ "ci_toml_step": "dump" }).to_string(),
            ),
            (
                "tag-step",
                crate::proto::RunTriggerEvent::Push,
                "refs/tags/v1.0.0",
                "v1.0.0",
                "tag",
                None,
                None,
                serde_json::json!({ "ci_toml_step": "dump" }).to_string(),
            ),
            (
                "pr-step",
                crate::proto::RunTriggerEvent::PullRequest,
                "refs/pull/74/head",
                "refs/pull/74/head",
                "pull_request",
                Some(74_u32),
                Some(base_sha.as_str()),
                serde_json::json!({ "ci_toml_step": "dump" }).to_string(),
            ),
            (
                "manual-cmd",
                crate::proto::RunTriggerEvent::Manual,
                "refs/heads/release",
                "release",
                "workflow_dispatch",
                None,
                None,
                serde_json::json!({ "command": ["/bin/sh", "-c", dump_cmd] }).to_string(),
            ),
            (
                "schedule-default",
                crate::proto::RunTriggerEvent::Schedule,
                "refs/heads/main",
                "main",
                "schedule",
                None,
                None,
                "{}".to_owned(),
            ),
        ];

        for (case_name, trigger, ref_name, expected_ref_name, expected_event, pr_num, base, spec) in
            cases
        {
            let run = crate::proto::Run {
                ci_schedule: None,
                failure_cause: 0,
                id: 10,
                project_id: 1,
                trigger_event: i32::from(trigger),
                ref_name: ref_name.to_owned(),
                head_sha: head_sha.clone(),
                base_sha: base.map(str::to_owned),
                pr_number: pr_num,
                actor: "lorenzolfm".to_owned(),
                state: i32::from(crate::proto::RunState::Running),
                cancel_reason: None,
                superseded_by_run_id: None,
                version: 1,
                annotations_version: 0,
                created_at: None,
                started_at: None,
                finished_at: None,
                updated_at: None,
                pr_sender_is_bot: None,
                pr_prior_human_push: None,
                activity: None,
                priority: i32::from(crate::proto::RunPriority::High),
                priority_reason: i32::from(crate::proto::RunPriorityReason::Push),
                root_flake_has_x86_64_linux_checks: None,
                public_id: None,
                inputs: std::collections::HashMap::new(),
            };
            let job = crate::proto::Job {
                earlier_attempts: Vec::new(),
                failure_cause: 0,
                failure_line: None,
                retry_at: None,
                lost_on_workers: Vec::new(),
                lost_lease_terminal: false,
                id: 20,
                run_id: 10,
                name: case_name.to_owned(),
                kind: i32::from(crate::proto::JobKind::Step),
                depends_on: Vec::new(),
                required_arch: i32::from(crate::proto::WorkerArch::X8664),
                required_labels: Vec::new(),
                spec_json: spec,
                state: i32::from(crate::proto::JobState::Running),
                attempt: 2,
                max_attempts: 3,
                worker_id: Some(1),
                lease_id: 1,
                lease_expires_at: None,
                github_check_run_id: None,
                replaced_by_run_id: None,
                reused_from_run_id: None,
                wait_reason: None,
                placement: None,
                network_failure: false,
                measured_size: None,
                expected_size: None,
                summary_markdown: None,
                exit_code: None,
                created_at: None,
                started_at: None,
                finished_at: None,
                updated_at: None,
                public_id: None,
            };
            let assignment = crate::proto::LeasedJobAssignment {
                expected_size: None,
                job: Some(job.clone()),
                run: Some(run),
                project: Some(project.clone()),
                lease_id: 1,
                lease_expires_at: None,
                secrets: Vec::new(),
                clone_token: None,
                cache_push_name: None,
                cache_substituter: None,
                cache_machines: Vec::new(),
                assigned_cores: None,
                cache_upstream_public_keys: Vec::new(),
                cache_push_branches: Vec::new(),
                log_positions: true,
            };
            let job_scratch = context.jobs_dir.join(case_name);
            let (logs, mut receiver) = crate::upload::channel();
            let mut stopper = crate::process::Stopper::new(
                tokio_util::sync::CancellationToken::new(),
                std::time::Duration::from_mins(1),
                tokio::spawn(std::future::pending()),
            );
            let (ending, _stats) = crate::job::execute(
                &context,
                &assignment,
                None,
                &job,
                &job_scratch,
                &mut context.local_work.share().await,
                &logs,
                &mut stopper,
            )
            .await;
            drop(logs);
            let mut log_bytes = Vec::new();
            while let Some((_, bytes, _)) = receiver.recv().await {
                log_bytes.extend_from_slice(&bytes);
            }
            let log_text = String::from_utf8(log_bytes).unwrap();
            assert_eq!(summary(&ending).0, "succeeded", "{case_name}: {log_text}");
            assert!(log_text.contains("CI=true\n"), "{case_name}: {log_text}");
            assert!(log_text.contains("GARIMPO=true\n"), "{case_name}: {log_text}");
            assert!(log_text.contains(&format!("SHA={head_sha}\n")), "{case_name}: {log_text}");
            assert!(log_text.contains(&format!("REF={ref_name}\n")), "{case_name}: {log_text}");
            assert!(
                log_text.contains(&format!("REF_NAME={expected_ref_name}\n")),
                "{case_name}: {log_text}"
            );
            assert!(
                log_text.contains(&format!("EVENT={expected_event}\n")),
                "{case_name}: {log_text}"
            );
            let expected_pr = pr_num.map_or_else(|| "<unset>".to_owned(), |n| n.to_string());
            assert!(log_text.contains(&format!("PR={expected_pr}\n")), "{case_name}: {log_text}");
            assert!(log_text.contains("RUN_ID=10\n"), "{case_name}: {log_text}");
            assert!(log_text.contains("JOB_ID=20\n"), "{case_name}: {log_text}");
            assert!(
                log_text.contains(&format!("JOB_NAME={case_name}\n")),
                "{case_name}: {log_text}"
            );
            assert!(log_text.contains("ATTEMPT=2\n"), "{case_name}: {log_text}");
            assert!(log_text.contains("ACTOR=lorenzolfm\n"), "{case_name}: {log_text}");
            assert!(log_text.contains("REPO=lorenzolfm/garimpo\n"), "{case_name}: {log_text}");
            assert!(log_text.contains("SLUG=garimpo\n"), "{case_name}: {log_text}");
            assert!(log_text.contains("DEFAULT_BRANCH=main\n"), "{case_name}: {log_text}");
            let expected_base = base.unwrap_or("<unset>");
            assert!(
                log_text.contains(&format!("BASE={expected_base}\n")),
                "{case_name}: {log_text}"
            );
        }

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nix_eval_releases_lease_with_refund_attempt_when_no_nix_root_is_free() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-eval-no-roots-{}", uuid::Uuid::new_v4()));
        let root = scratch.join("origin");
        let author = scratch.join("author");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        git(&author, &["config", "user.email", "test@example.com"]);
        git(&author, &["config", "user.name", "Test"]);
        std::fs::write(author.join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        git(&author, &["add", "flake.nix"]);
        git(&author, &["commit", "--quiet", "-m", "add flake"]);
        let head_sha = git(&author, &["rev-parse", "HEAD"]);

        let bare = root.join("lorenzolfm/garimpo.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
        );
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

        let bin_dir = scratch.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let fake_eval = bin_dir.join("nix-eval-jobs");
        let host = crate::HostInfo::detect().unwrap().nix_system();
        let drv_path = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-check.drv";
        let out_path = "/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-check";
        let started_marker = scratch.join("eval-started");
        let release_gate = scratch.join("eval-continue");
        std::fs::write(
            &fake_eval,
            format!(
                "#!/bin/sh\nset -eu\ntouch \"{}\"\nwhile [ ! -f \"{}\" ]; do sleep 0.02; done\n\
                 printf '{{\"attr\":\"checks.{host}.unit\",\"attrPath\":[\"checks\",\"{host}\",\
                 \"unit\"],\"drvPath\":\"{drv_path}\",\"outputs\":{{\"out\":\"{out_path}\"}},\
                 \"system\":\"{host}\",\"cacheStatus\":\"notBuilt\"}}\\n'\n",
                started_marker.display(),
                release_gate.display(),
            ),
        )
        .unwrap();
        std::fs::set_permissions(
            &fake_eval,
            <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o755),
        )
        .unwrap();

        let mut context = test_context(
            &scratch,
            format!("file://{}", root.display()),
            "nix".to_owned(),
            fake_eval.display().to_string(),
        );
        crate::nix::roots::install_fake_store(&bin_dir, &mut context.runtime_env).unwrap();
        let context = std::sync::Arc::new(context);

        let low_max = i64::try_from(crate::nix::roots::ROOTED_RUNS_LOW_MAX).unwrap();
        {
            let mut roots = context.nix_roots.lock().await;
            for id in 1..=low_max {
                let held = roots
                    .reserve(
                        1,
                        crate::nix::roots::RootPriority::Low,
                        crate::nix::roots::GcRoots::default(),
                    )
                    .unwrap();
                roots.retain(id, held);
            }
        }

        let make_assignment = |job_id: i64, lease_id: i64, run_id: i64| {
            let project = crate::proto::Project {
                id: 1,
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: Some(100),
                installation_id: Some(200),
                visibility: i32::from(crate::proto::ProjectVisibility::Private),
                mode: i32::from(crate::proto::ProjectMode::Gate),
                trust_policy: None,
                default_labels: vec!["homelab-2".to_owned()],
                config_override_toml: None,
                enabled: true,
                created_at: None,
                updated_at: None,
                managed_in_git: true,
                last_run_has_x86_64_linux_checks: None,
                cache_name: None,
                default_branch: "main".to_owned(),
                config_sync_error: None,
                config_sync_error_at: None,
                hold_bot_pull_requests: false,
            };
            let run = crate::proto::Run {
                ci_schedule: None,
                failure_cause: 0,
                id: run_id,
                project_id: 1,
                trigger_event: i32::from(crate::proto::RunTriggerEvent::PullRequest),
                ref_name: "refs/pull/42/head".to_owned(),
                head_sha: head_sha.clone(),
                base_sha: None,
                pr_number: Some(42),
                actor: "example-bot[bot]".to_owned(),
                state: i32::from(crate::proto::RunState::Running),
                cancel_reason: None,
                superseded_by_run_id: None,
                version: 1,
                annotations_version: 0,
                created_at: None,
                started_at: None,
                finished_at: None,
                updated_at: None,
                pr_sender_is_bot: Some(true),
                pr_prior_human_push: None,
                activity: None,
                priority: i32::from(crate::proto::RunPriority::Low),
                priority_reason: i32::from(crate::proto::RunPriorityReason::BotSender),
                root_flake_has_x86_64_linux_checks: None,
                public_id: None,
                inputs: std::collections::HashMap::new(),
            };
            let job = crate::proto::Job {
                earlier_attempts: Vec::new(),
                failure_cause: 0,
                failure_line: None,
                retry_at: None,
                lost_on_workers: Vec::new(),
                lost_lease_terminal: false,
                id: job_id,
                run_id,
                name: "nix-eval".to_owned(),
                kind: i32::from(crate::proto::JobKind::NixEval),
                depends_on: Vec::new(),
                required_arch: i32::from(crate::proto::WorkerArch::X8664),
                required_labels: vec!["homelab-2".to_owned()],
                spec_json: "{}".to_owned(),
                state: i32::from(crate::proto::JobState::Running),
                attempt: 1,
                max_attempts: 3,
                worker_id: Some(1),
                lease_id,
                lease_expires_at: None,
                github_check_run_id: None,
                replaced_by_run_id: None,
                reused_from_run_id: None,
                wait_reason: None,
                placement: None,
                network_failure: false,
                measured_size: None,
                expected_size: None,
                summary_markdown: None,
                exit_code: None,
                created_at: None,
                started_at: None,
                finished_at: None,
                updated_at: None,
                public_id: None,
            };
            crate::proto::LeasedJobAssignment {
                expected_size: None,
                job: Some(job),
                run: Some(run),
                project: Some(project),
                lease_id,
                lease_expires_at: None,
                secrets: Vec::new(),
                clone_token: None,
                cache_push_name: None,
                cache_substituter: None,
                cache_machines: Vec::new(),
                assigned_cores: None,
                cache_upstream_public_keys: Vec::new(),
                cache_push_branches: Vec::new(),
                log_positions: true,
            }
        };

        let backend = MockJobBackend::default();
        let outcome = crate::job::run_with_backend(
            &context,
            make_assignment(501, 7, 100),
            context.local_work.share().await,
            backend.clone(),
        )
        .await;
        assert_eq!(outcome, crate::job::RunOutcome::RequeuedNoNixRoots);
        assert_eq!(backend.completed_requests(), []);
        assert_eq!(
            backend.released_requests(),
            vec![crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: 501,
                lease_id: 7,
                refund_attempt: true,
                require_build_slot: false,
                gate_release: None,
                disk_free_mib: None,
            }]
        );
        assert!(!started_marker.exists());

        {
            let mut roots = context.nix_roots.lock().await;
            let snapshot = roots.snapshot();
            roots.release(&snapshot, &[low_max]);
        }

        let race_backend = MockJobBackend::default();
        let race_context = std::sync::Arc::clone(&context);
        let race_task = tokio::spawn({
            let assignment = make_assignment(502, 8, 101);
            let backend = race_backend.clone();
            async move {
                let turn = race_context.local_work.share().await;
                crate::job::run_with_backend(&race_context, assignment, turn, backend).await
            }
        });

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while !started_marker.exists() {
            assert!(tokio::time::Instant::now() < deadline, "fake nix-eval-jobs did not start");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        {
            let mut roots = context.nix_roots.lock().await;
            let held = roots
                .reserve(
                    1,
                    crate::nix::roots::RootPriority::Low,
                    crate::nix::roots::GcRoots::default(),
                )
                .unwrap();
            roots.retain(low_max, held);
        }
        std::fs::write(&release_gate, "go\n").unwrap();

        let race_outcome = race_task.await.unwrap();
        assert_eq!(race_outcome, crate::job::RunOutcome::RequeuedNoNixRoots);
        assert_eq!(race_backend.completed_requests(), []);
        assert_eq!(
            race_backend.released_requests(),
            vec![crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: 502,
                lease_id: 8,
                refund_attempt: true,
                require_build_slot: false,
                gate_release: None,
                disk_free_mib: None,
            }]
        );

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test]
    async fn cached_only_mode_handles_local_hit_bounded_fetch_and_demotions() {
        use std::os::unix::fs::PermissionsExt as _;

        let scratch =
            std::env::temp_dir().join(format!("garimpo-cached-build-lane-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&scratch));
        let bin_dir = scratch.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();

        let fake_nix = bin_dir.join("nix");
        let args_log = scratch.join("nix-args.log");
        let mode_file = scratch.join("nix-mode");
        std::fs::write(
            &fake_nix,
            format!(
                "#!/bin/sh\nset -eu\n\
                 printf '%s\\n' \"$*\" >> '{}'\n\
                 mode=$(cat '{}')\n\
                 case \"$mode\" in\n\
                   forbid)\n\
                     echo 'nix should not be invoked for local hit' >&2\n\
                     exit 99\n\
                     ;;\n\
                   small-fetch)\n\
                     case \"$*\" in\n\
                       *--dry-run*)\n\
                         echo 'this path will be fetched (1.5 MiB download, 4.0 MiB unpacked):' \
                           >&2\n\
                         echo '  /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-clippy-out' >&2\n\
                         exit 0\n\
                         ;;\n\
                       *--max-jobs\\ 0*)\n\
                         echo 'copying path \
                           /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-clippy-out'\n\
                         exit 0\n\
                         ;;\n\
                       *)\n\
                         echo 'cached fetch must pass --max-jobs 0' >&2\n\
                         exit 98\n\
                         ;;\n\
                     esac\n\
                     ;;\n\
                   too-large)\n\
                     echo 'these 10 paths will be fetched \
                       (300.0 MiB download, 1.5 GiB unpacked):' >&2\n\
                     exit 0\n\
                     ;;\n\
                   needs-build)\n\
                     echo 'this derivation will be built:' >&2\n\
                     echo '  /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-clippy.drv' >&2\n\
                     exit 0\n\
                     ;;\n\
                   huge-stderr)\n\
                     dd if=/dev/zero bs=4096 count=140 2>/dev/null | tr '\\0' ' ' >&2\n\
                     exit 0\n\
                     ;;\n\
                 esac\n",
                args_log.display(),
                mode_file.display(),
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut context = test_context(
            &scratch,
            "file:///unused".to_owned(),
            fake_nix.display().to_string(),
            "nix-eval-jobs".to_owned(),
        );
        crate::nix::roots::install_fake_store(&bin_dir, &mut context.runtime_env).unwrap();
        let context = std::sync::Arc::new(context);
        let host = context.host.nix_system();
        let drv_path = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-clippy.drv";
        let out_path = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-clippy-out";

        let make_assignment = |job_id: i64, lease_id: i64, cache_status, rebuild| {
            let mut outputs = std::collections::BTreeMap::new();
            outputs.insert("out".to_owned(), out_path.to_owned());
            let spec = crate::nix::NixBuildJobSpec {
                flake_ref: ".".to_owned(),
                flake_attr: format!("checks.{host}.clippy"),
                drv_path: drv_path.to_owned(),
                derivation_name: "clippy".to_owned(),
                system: host.as_str().to_owned(),
                outputs,
                cache_status,
                rebuild,
                required_system_features: Vec::new(),
                timeout_secs: None,
            };
            let mut assignment = test_assignment(job_id, lease_id, 77, &"a".repeat(40), None);
            let job = assignment.job.as_mut().unwrap();
            job.name = "clippy".to_owned();
            job.kind = i32::from(crate::proto::JobKind::NixBuild);
            job.spec_json = serde_json::to_string(&spec).unwrap();
            assignment
        };

        std::fs::write(bin_dir.join("present-paths"), format!("{drv_path}\n{out_path}\n")).unwrap();
        std::fs::write(&mode_file, "forbid").unwrap();
        let local_backend = MockJobBackend::default();
        let local_outcome = crate::job::run_with_backend_in_mode(
            &context,
            make_assignment(601, 1, crate::nix::EvalCacheStatus::Local, false),
            context.local_work.share().await,
            crate::job::BuildSlotMode::CachedOnly,
            local_backend.clone(),
        )
        .await;
        assert_eq!(local_outcome, crate::job::RunOutcome::Finished);
        assert!(!args_log.exists(), "local store hit must not spawn nix build");
        assert_eq!(local_backend.released_requests(), []);
        let completed = local_backend.completed_requests();
        assert_eq!(completed.len(), 1);
        assert_eq!(
            completed[0].stats.as_ref().and_then(|s| s.nix_builds),
            Some(crate::proto::NixBuildCounts { built: 0, cached: 1 })
        );
        let Some(crate::proto::complete_job_request::Outcome::Succeeded(ref ok)) =
            completed[0].outcome
        else {
            panic!("expected Succeeded outcome");
        };
        let summary_text = ok.summary_markdown.as_deref().unwrap();
        assert!(summary_text.contains("cached locally"), "{summary_text}");
        assert!(summary_text.contains(out_path), "{summary_text}");

        std::fs::write(bin_dir.join("present-paths"), format!("{drv_path}\n")).unwrap();
        std::fs::write(&mode_file, "small-fetch").unwrap();
        let fetch_backend = MockJobBackend::default();
        let fetch_outcome = crate::job::run_with_backend_in_mode(
            &context,
            make_assignment(602, 2, crate::nix::EvalCacheStatus::Cached, false),
            context.local_work.share().await,
            crate::job::BuildSlotMode::CachedOnly,
            fetch_backend.clone(),
        )
        .await;
        assert_eq!(fetch_outcome, crate::job::RunOutcome::Finished);
        assert_eq!(fetch_backend.released_requests(), []);
        let fetch_completed = fetch_backend.completed_requests();
        assert_eq!(fetch_completed.len(), 1);
        assert_eq!(
            fetch_completed[0].stats.as_ref().and_then(|s| s.nix_builds),
            Some(crate::proto::NixBuildCounts { built: 0, cached: 1 })
        );
        let Some(crate::proto::complete_job_request::Outcome::Succeeded(ref ok)) =
            fetch_completed[0].outcome
        else {
            panic!("expected Succeeded outcome for bounded fetch");
        };
        let fetch_summary = ok.summary_markdown.as_deref().unwrap();
        assert!(fetch_summary.contains("cached, fetched"), "{fetch_summary}");
        assert!(fetch_summary.contains(out_path), "{fetch_summary}");

        for (job_id, lease_id, mode, rebuild) in [
            (603, 3, "too-large", false),
            (604, 4, "needs-build", false),
            (605, 5, "forbid", true),
            (606, 6, "huge-stderr", false),
        ] {
            std::fs::write(&mode_file, mode).unwrap();
            let demote_backend = MockJobBackend::default();
            let outcome = crate::job::run_with_backend_in_mode(
                &context,
                make_assignment(job_id, lease_id, crate::nix::EvalCacheStatus::Cached, rebuild),
                context.local_work.share().await,
                crate::job::BuildSlotMode::CachedOnly,
                demote_backend.clone(),
            )
            .await;
            assert_eq!(outcome, crate::job::RunOutcome::RequeuedNeedsBuildSlot);
            assert_eq!(demote_backend.completed_requests(), []);
            assert_eq!(
                demote_backend.released_requests(),
                vec![crate::proto::ReleaseLeaseRequest {
                    shed: false,
                    job_id,
                    lease_id,
                    refund_attempt: true,
                    require_build_slot: true,
                    gate_release: None,
                    disk_free_mib: None,
                }]
            );
        }

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[derive(Clone)]
    enum MockDownload {
        Serve { delay: std::time::Duration },
        Corrupt { attempts: u32 },
        Fail(tonic::Status),
        Hang,
    }

    impl MockDownload {
        const PROMPT: Self = Self::Serve { delay: std::time::Duration::ZERO };
    }

    #[derive(Clone, Default)]
    enum MockUploads {
        #[default]
        Accept,
        Reject,
        Hang,
        HangExceptFailing {
            relative_path: String,
        },
    }

    #[derive(Clone)]
    struct MockArtifactEntry {
        listed: crate::proto::UpstreamJobArtifact,
        payload: Vec<u8>,
        download: MockDownload,
    }

    #[derive(Default)]
    struct MockArtifactServerState {
        lease_calls: std::sync::atomic::AtomicUsize,
        fail_leases: std::sync::atomic::AtomicBool,
        by_step: std::sync::Mutex<
            std::collections::HashMap<String, Vec<crate::proto::UpstreamJobArtifact>>,
        >,
        by_id: std::sync::Mutex<std::collections::HashMap<String, MockArtifactEntry>>,
        list_calls: std::sync::Mutex<std::collections::HashMap<String, usize>>,
        get_calls: std::sync::Mutex<std::collections::HashMap<String, u32>>,
        reported: std::sync::Mutex<Vec<crate::proto::NewJobInput>>,
        uploads: std::sync::Mutex<MockUploads>,
        uploaded: std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
        together: std::sync::OnceLock<tokio::sync::Barrier>,
        active_gets: std::sync::atomic::AtomicUsize,
        active_uploads: std::sync::atomic::AtomicUsize,
        max_active_gets: std::sync::atomic::AtomicUsize,
        max_active_uploads: std::sync::atomic::AtomicUsize,
        get_started: tokio::sync::Notify,
        upload_started: tokio::sync::Notify,
    }

    impl MockArtifactServerState {
        fn lease_count(&self) -> usize {
            self.lease_calls.load(std::sync::atomic::Ordering::Relaxed)
        }

        fn add_file_artifact(
            &self,
            step: &str,
            artifact_name: Option<&str>,
            file_path: &str,
            executable: bool,
            payload: &[u8],
            download: MockDownload,
        ) -> crate::proto::UpstreamJobArtifact {
            use sha2::Digest as _;

            let planned = crate::step_artifacts::PlannedStepArtifact::File {
                name: artifact_name.map(test_artifact_name),
                path: file_path.to_owned(),
            };
            let metadata = crate::step_artifacts::StepArtifactMetadata {
                step: step.to_owned(),
                artifact_name: artifact_name.map(str::to_owned),
                content: crate::step_artifacts::StepArtifactContent::File {
                    path: file_path.to_owned(),
                    executable,
                },
            };
            let listed = crate::proto::UpstreamJobArtifact {
                public_id: uuid::Uuid::new_v4().to_string(),
                job_name: step.to_owned(),
                relative_path: planned.relative_path(1),
                size_bytes: u64::try_from(payload.len()).unwrap(),
                sha256: sha2::Sha256::digest(payload).to_vec(),
                metadata_json: serde_json::to_string(&metadata).unwrap(),
            };
            self.by_step.lock().unwrap().entry(step.to_owned()).or_default().push(listed.clone());
            self.by_id.lock().unwrap().insert(
                listed.public_id.clone(),
                MockArtifactEntry { listed: listed.clone(), payload: payload.to_vec(), download },
            );
            listed
        }

        fn answer_together(&self, transfers: usize) {
            self.together.set(tokio::sync::Barrier::new(transfers)).unwrap();
        }

        async fn wait_for_the_others(&self) {
            if let Some(together) = self.together.get() {
                together.wait().await;
            }
        }

        fn list_count(&self, step: &str) -> usize {
            self.list_calls.lock().unwrap().get(step).copied().unwrap_or(0)
        }

        fn get_count(&self, public_id: &str) -> u32 {
            self.get_calls.lock().unwrap().get(public_id).copied().unwrap_or(0)
        }
    }

    async fn wait_until_idle(active: &std::sync::atomic::AtomicUsize) {
        tokio::time::timeout(std::time::Duration::from_secs(30), async {
            while active.load(std::sync::atomic::Ordering::SeqCst) > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    struct ActiveCounterGuard<'a> {
        counter: &'a std::sync::atomic::AtomicUsize,
    }

    impl<'a> ActiveCounterGuard<'a> {
        fn enter(
            counter: &'a std::sync::atomic::AtomicUsize,
            max_counter: &std::sync::atomic::AtomicUsize,
        ) -> Self {
            let current = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            max_counter.fetch_max(current, std::sync::atomic::Ordering::SeqCst);
            Self { counter }
        }
    }

    impl Drop for ActiveCounterGuard<'_> {
        fn drop(&mut self) {
            self.counter.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[derive(Clone)]
    struct MockArtifactService {
        state: std::sync::Arc<MockArtifactServerState>,
    }

    impl tonic::server::NamedService for MockArtifactService {
        const NAME: &'static str = "garimpo.v1.WorkerService";
    }

    struct ReportSvc(std::sync::Arc<MockArtifactServerState>);

    impl tonic::server::UnaryService<crate::proto::ReportEvalJobsRequest> for ReportSvc {
        type Response = crate::proto::ReportEvalJobsResponse;
        type Future = tonic::codegen::BoxFuture<tonic::Response<Self::Response>, tonic::Status>;

        fn call(
            &mut self,
            request: tonic::Request<crate::proto::ReportEvalJobsRequest>,
        ) -> Self::Future {
            let state = std::sync::Arc::clone(&self.0);
            Box::pin(async move {
                let reported = request.into_inner().jobs;
                let jobs = vec![crate::proto::Job::default(); reported.len()];
                *state.reported.lock().unwrap() = reported;
                Ok(tonic::Response::new(crate::proto::ReportEvalJobsResponse { jobs }))
            })
        }
    }

    struct ListSvc(std::sync::Arc<MockArtifactServerState>);

    impl tonic::server::UnaryService<crate::proto::ListUpstreamArtifactsRequest> for ListSvc {
        type Response = crate::proto::ListUpstreamArtifactsResponse;
        type Future = tonic::codegen::BoxFuture<tonic::Response<Self::Response>, tonic::Status>;

        fn call(
            &mut self,
            request: tonic::Request<crate::proto::ListUpstreamArtifactsRequest>,
        ) -> Self::Future {
            let state = std::sync::Arc::clone(&self.0);
            Box::pin(async move {
                let step = request.into_inner().upstream_job_name;
                *state.list_calls.lock().unwrap().entry(step.clone()).or_insert(0) += 1;
                let artifacts =
                    state.by_step.lock().unwrap().get(&step).cloned().unwrap_or_default();
                Ok(tonic::Response::new(crate::proto::ListUpstreamArtifactsResponse { artifacts }))
            })
        }
    }

    type MockGetStream = std::pin::Pin<
        Box<
            dyn tokio_stream::Stream<
                    Item = Result<crate::proto::GetUpstreamArtifactResponse, tonic::Status>,
                > + Send
                + 'static,
        >,
    >;

    struct GetUpstreamSvc(std::sync::Arc<MockArtifactServerState>);

    impl tonic::server::ServerStreamingService<crate::proto::GetUpstreamArtifactRequest>
        for GetUpstreamSvc
    {
        type Response = crate::proto::GetUpstreamArtifactResponse;
        type ResponseStream = MockGetStream;
        type Future =
            tonic::codegen::BoxFuture<tonic::Response<Self::ResponseStream>, tonic::Status>;

        fn call(
            &mut self,
            request: tonic::Request<crate::proto::GetUpstreamArtifactRequest>,
        ) -> Self::Future {
            let state = std::sync::Arc::clone(&self.0);
            Box::pin(async move {
                let artifact_uuid = request.into_inner().artifact_uuid;
                let attempt = {
                    let mut calls = state.get_calls.lock().unwrap();
                    let entry = calls.entry(artifact_uuid.clone()).or_insert(0);
                    *entry += 1;
                    *entry
                };
                let entry = state.by_id.lock().unwrap().get(&artifact_uuid).cloned();
                let Some(entry) = entry else {
                    return Err(tonic::Status::not_found("artifact not found"));
                };
                let (tx, rx) = tokio::sync::mpsc::channel(8);
                let state_task = std::sync::Arc::clone(&state);
                tokio::spawn(async move {
                    let _guard = ActiveCounterGuard::enter(
                        &state_task.active_gets,
                        &state_task.max_active_gets,
                    );
                    state_task.get_started.notify_waiters();
                    state_task.wait_for_the_others().await;
                    let mut payload = entry.payload;
                    match entry.download {
                        MockDownload::Serve { delay } => tokio::time::sleep(delay).await,
                        MockDownload::Corrupt { attempts } => {
                            if attempt <= attempts {
                                payload[0] ^= 0xff;
                            }
                        },
                        MockDownload::Fail(status) => {
                            drop(tx.send(Err(status)).await);
                            return;
                        },
                        MockDownload::Hang => {
                            tx.closed().await;
                            return;
                        },
                    }
                    if tx
                        .send(Ok(crate::proto::GetUpstreamArtifactResponse {
                            payload: Some(
                                crate::proto::get_upstream_artifact_response::Payload::Artifact(
                                    entry.listed,
                                ),
                            ),
                        }))
                        .await
                        .is_err()
                    {
                        return;
                    }
                    for chunk in payload.chunks(crate::job::ARTIFACT_UPLOAD_CHUNK_BYTES) {
                        if tx
                            .send(Ok(crate::proto::GetUpstreamArtifactResponse {
                                payload: Some(
                                    crate::proto::get_upstream_artifact_response::Payload::Chunk(
                                        chunk.to_vec(),
                                    ),
                                ),
                            }))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                });
                let stream: MockGetStream =
                    Box::pin(tokio_stream::wrappers::ReceiverStream::new(rx));
                Ok(tonic::Response::new(stream))
            })
        }
    }

    struct UploadArtifactSvc(std::sync::Arc<MockArtifactServerState>);

    impl tonic::server::ClientStreamingService<crate::proto::UploadJobArtifactRequest>
        for UploadArtifactSvc
    {
        type Response = crate::proto::UploadJobArtifactResponse;
        type Future = tonic::codegen::BoxFuture<tonic::Response<Self::Response>, tonic::Status>;

        fn call(
            &mut self,
            request: tonic::Request<tonic::Streaming<crate::proto::UploadJobArtifactRequest>>,
        ) -> Self::Future {
            let state = std::sync::Arc::clone(&self.0);
            Box::pin(async move {
                let _guard =
                    ActiveCounterGuard::enter(&state.active_uploads, &state.max_active_uploads);
                state.upload_started.notify_waiters();
                let mut stream = request.into_inner();
                let mut path = String::new();
                let mut bytes = Vec::new();
                while let Some(message) = stream.message().await? {
                    match message.payload {
                        Some(crate::proto::upload_job_artifact_request::Payload::Metadata(
                            meta,
                        )) => {
                            path = meta.relative_path;
                        },
                        Some(crate::proto::upload_job_artifact_request::Payload::Chunk(chunk)) => {
                            bytes.extend_from_slice(&chunk);
                        },
                        None => {},
                    }
                }
                state.wait_for_the_others().await;
                let uploads = state.uploads.lock().unwrap().clone();
                match uploads {
                    MockUploads::Accept => {},
                    MockUploads::Reject => {
                        return Err(tonic::Status::invalid_argument("rejected test upload"));
                    },
                    MockUploads::HangExceptFailing { relative_path } if relative_path == path => {
                        return Err(tonic::Status::invalid_argument("rejected test artifact"));
                    },
                    MockUploads::Hang | MockUploads::HangExceptFailing { .. } => {
                        std::future::pending::<()>().await;
                    },
                }
                state.uploaded.lock().unwrap().insert(path, bytes);
                Ok(tonic::Response::new(crate::proto::UploadJobArtifactResponse {
                    artifact_public_id: uuid::Uuid::new_v4().to_string(),
                    outcome: Some(crate::proto::upload_job_artifact_response::Outcome::Created(())),
                }))
            })
        }
    }

    impl tonic::codegen::Service<tonic::codegen::http::Request<tonic::body::Body>>
        for MockArtifactService
    {
        type Response = tonic::codegen::http::Response<tonic::body::Body>;
        type Error = std::convert::Infallible;
        type Future = tonic::codegen::BoxFuture<Self::Response, Self::Error>;

        fn poll_ready(
            &mut self,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Result<(), Self::Error>> {
            std::task::Poll::Ready(Ok(()))
        }

        fn call(&mut self, req: tonic::codegen::http::Request<tonic::body::Body>) -> Self::Future {
            let state = std::sync::Arc::clone(&self.state);
            match req.uri().path() {
                "/garimpo.v1.WorkerService/LeaseJob" => Box::pin(async move {
                    let lease = tower::service_fn(
                        move |_: tonic::Request<crate::proto::LeaseJobRequest>| {
                            state.lease_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let response = if state
                                .fail_leases
                                .load(std::sync::atomic::Ordering::Relaxed)
                            {
                                Err(tonic::Status::unavailable("restarting"))
                            } else {
                                Ok(tonic::Response::new(crate::proto::LeaseJobResponse::default()))
                            };
                            std::future::ready(response)
                        },
                    );
                    let mut grpc = tonic::server::Grpc::new(tonic_prost::ProstCodec::default());
                    Ok(grpc.unary(lease, req).await)
                }),
                "/garimpo.v1.WorkerService/ReportEvalJobs" => Box::pin(async move {
                    let mut grpc = tonic::server::Grpc::new(tonic_prost::ProstCodec::default());
                    Ok(grpc.unary(ReportSvc(state), req).await)
                }),
                "/garimpo.v1.WorkerService/ListUpstreamArtifacts" => Box::pin(async move {
                    let mut grpc = tonic::server::Grpc::new(tonic_prost::ProstCodec::default());
                    Ok(grpc.unary(ListSvc(state), req).await)
                }),
                "/garimpo.v1.WorkerService/GetUpstreamArtifact" => Box::pin(async move {
                    let mut grpc = tonic::server::Grpc::new(tonic_prost::ProstCodec::default());
                    Ok(grpc.server_streaming(GetUpstreamSvc(state), req).await)
                }),
                "/garimpo.v1.WorkerService/UploadJobArtifact" => Box::pin(async move {
                    let mut grpc = tonic::server::Grpc::new(tonic_prost::ProstCodec::default());
                    Ok(grpc.client_streaming(UploadArtifactSvc(state), req).await)
                }),
                _ => Box::pin(async move {
                    Ok(tonic::Status::unimplemented("unimplemented mock RPC").into_http())
                }),
            }
        }
    }

    struct MockArtifactHarness {
        client: crate::agent::Client,
        state: std::sync::Arc<MockArtifactServerState>,
        server: tokio::task::JoinHandle<()>,
    }

    impl Drop for MockArtifactHarness {
        fn drop(&mut self) {
            self.server.abort();
        }
    }

    async fn spawn_mock_artifact_server() -> MockArtifactHarness {
        use tokio_stream::StreamExt as _;

        let state = std::sync::Arc::new(MockArtifactServerState::default());
        let service = MockArtifactService { state: std::sync::Arc::clone(&state) };
        let (client_end, server_end) = tokio::io::duplex(1024 * 1024);
        let incoming =
            tokio_stream::once(Ok::<_, std::io::Error>(server_end)).chain(tokio_stream::pending());
        let server = tokio::spawn(async move {
            drop(
                tonic::transport::Server::builder()
                    .add_service(service)
                    .serve_with_incoming(incoming)
                    .await,
            );
        });
        let mut client_end = Some(client_end);
        let channel = tonic::transport::Endpoint::from_static("http://mock")
            .connect_with_connector(tower::service_fn(move |_| {
                let connection = client_end.take().map(hyper_util::rt::TokioIo::new);
                std::future::ready(connection.ok_or("the mock server takes one connection"))
            }))
            .await
            .unwrap();
        let token = crate::agent::Token::parse("test-worker-token").unwrap();
        let client = crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
            channel,
            crate::agent::bearer(&token),
        );
        MockArtifactHarness { client, state, server }
    }

    fn polling_context(
        scratch: &std::path::Path,
        harness: &MockArtifactHarness,
        batch: bool,
    ) -> std::sync::Arc<crate::agent::Context> {
        let mut context = test_context(scratch, String::new(), String::new(), String::new());
        context.client = harness.client.clone();
        context.gate =
            std::sync::Arc::new(crate::gate::GateController::with_power_check(None, || {
                crate::macos_power::MacosPowerState::FullWake
            }));
        context.poll_every = crate::agent::POLL_EVERY;
        context.options.max_concurrency = std::num::NonZeroU16::new(2).unwrap();
        let pollers = std::num::NonZeroU16::new(crate::options::BUDGET_MAX_JOBS_MAX).unwrap();
        context.slots = crate::slots::SlotPool::with_poller_cap(
            context.options.max_concurrency,
            pollers,
            batch,
        );
        std::sync::Arc::new(context)
    }

    #[tokio::test(start_paused = true)]
    async fn dark_wake_blocks_leasing_until_the_power_monitor_observes_full_wake() {
        let harness = spawn_mock_artifact_server().await;
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-dark-wake").unwrap();
        let mut context = polling_context(scratch.path(), &harness, false);
        let sleeping = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let probe = std::sync::Arc::clone(&sleeping);
        std::sync::Arc::get_mut(&mut context).unwrap().gate =
            std::sync::Arc::new(crate::gate::GateController::with_power_check(None, move || {
                if probe.load(std::sync::atomic::Ordering::Relaxed) {
                    crate::macos_power::MacosPowerState::DarkWake
                } else {
                    crate::macos_power::MacosPowerState::FullWake
                }
            }));
        assert!(context.gate.is_configured());
        let monitor = tokio::spawn(crate::agent::gate_monitor(std::sync::Arc::clone(&context)));
        let slot = tokio::spawn(crate::agent::slot(std::sync::Arc::clone(&context), 0));
        tokio::time::sleep(context.poll_every).await;

        let state = context.gate.current_veto().unwrap().to_proto();
        assert_eq!(state.kind, i32::from(crate::proto::WorkerGateKind::Power));
        assert!(state.reason.contains("Dark Wake"));
        assert_eq!(harness.state.lease_count(), 0);

        sleeping.store(false, std::sync::atomic::Ordering::Relaxed);
        tokio::time::sleep(crate::gate::GATE_INTERVAL_DEFAULT).await;
        assert!(!context.gate.is_vetoed());
        assert!(harness.state.lease_count() > 0);
        context.shutdown.cancel();
        slot.await.unwrap().unwrap();
        monitor.await.unwrap();
    }

    async fn check_slot_polling(fail: bool, interval: std::time::Duration) {
        let harness = spawn_mock_artifact_server().await;
        harness.state.fail_leases.store(fail, std::sync::atomic::Ordering::Relaxed);
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-poll").unwrap();
        let context = polling_context(scratch.path(), &harness, false);
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..crate::options::BUDGET_MAX_JOBS_MAX {
            tasks.spawn(crate::agent::slot(std::sync::Arc::clone(&context), index));
        }

        let tick = std::time::Duration::from_millis(1);
        tokio::time::sleep(interval.checked_sub(tick).unwrap()).await;
        assert_eq!(harness.state.lease_count(), 2);
        assert!(context.local_work.try_exclusive().is_some());
        tokio::time::sleep(tick * 2).await;
        assert_eq!(harness.state.lease_count(), 4);

        context.slots.set_ci_concurrency_limit(3);
        tokio::time::sleep(interval / 4).await;
        assert_eq!(harness.state.lease_count(), 5);
        context.slots.set_ci_concurrency_limit(1);
        tokio::time::sleep(interval).await;
        assert_eq!(harness.state.lease_count(), 6);

        let shutdown = tokio::time::Instant::now();
        context.shutdown.cancel();
        while let Some(result) = tasks.join_next().await {
            result.unwrap().unwrap();
        }
        assert!(shutdown.elapsed().is_zero());
    }

    #[tokio::test(start_paused = true)]
    async fn idle_slots_poll_once_per_permit() {
        check_slot_polling(false, crate::agent::POLL_EVERY).await;
    }

    #[tokio::test(start_paused = true)]
    async fn failing_slots_poll_once_per_permit() {
        check_slot_polling(true, crate::agent::RETRY_AFTER).await;
    }

    #[tokio::test(start_paused = true)]
    async fn draining_after_acquisition_releases_the_turn_but_keeps_the_permit() {
        let harness = spawn_mock_artifact_server().await;
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-drain-poll").unwrap();
        let context = polling_context(scratch.path(), &harness, false);
        assert_eq!(context.slots.set_ci_concurrency_limit(1), Some(1));

        let maintenance = context.local_work.try_exclusive().unwrap();
        let task = tokio::spawn(crate::agent::slot(std::sync::Arc::clone(&context), 0));
        tokio::time::sleep(context.poll_every / 2).await;
        assert!(context.slots.try_acquire_lease_permit().is_none());
        context.draining.store(true, std::sync::atomic::Ordering::Relaxed);
        drop(maintenance);

        tokio::time::sleep(context.poll_every / 2).await;
        assert_eq!(harness.state.lease_count(), 0);
        assert!(context.local_work.try_exclusive().is_some());
        assert!(context.slots.try_acquire_lease_permit().is_none());

        context.shutdown.cancel();
        task.await.unwrap().unwrap();
        assert!(context.slots.try_acquire_lease_permit().is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn batch_can_hold_a_ci_slot_while_both_pollers_pause() {
        let harness = spawn_mock_artifact_server().await;
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-batch-poll").unwrap();
        let context = polling_context(scratch.path(), &harness, true);
        let mut tasks = tokio::task::JoinSet::new();
        for index in 0..2 {
            tasks.spawn(crate::agent::slot(std::sync::Arc::clone(&context), index));
        }
        tokio::time::sleep(context.poll_every / 2).await;
        assert_eq!(harness.state.lease_count(), 2);
        let mut batch = context.slots.try_acquire_lease_permit().unwrap();
        assert!(context.slots.try_acquire_lease_permit().is_none());
        assert_eq!(batch.into_batch(1, "mutation"), 1);
        assert_eq!(context.slots.blocked_snapshot().blocked_ci_slots, 1);
        tokio::time::sleep(context.poll_every).await;
        assert_eq!(harness.state.lease_count(), 3);

        drop(batch);
        assert_eq!(context.slots.blocked_snapshot().blocked_ci_slots, 0);
        tokio::time::sleep(context.poll_every / 4).await;
        assert_eq!(harness.state.lease_count(), 4);
        context.shutdown.cancel();
        while let Some(result) = tasks.join_next().await {
            result.unwrap().unwrap();
        }
    }

    fn test_step_name(name: &str) -> crate::config::StepName {
        crate::config::StepName::parse(name).unwrap()
    }

    fn test_artifact_name(name: &str) -> crate::config::ArtifactName {
        crate::config::ArtifactName::parse("test", name).unwrap()
    }

    fn test_artifact_target(path: &str) -> crate::config::ArtifactTargetPath {
        crate::config::ArtifactTargetPath::parse("test", path).unwrap()
    }

    fn test_artifact_pattern(pattern: &str) -> crate::config::ArtifactPathPattern {
        crate::config::ArtifactPathPattern::parse("build", pattern).unwrap()
    }

    fn test_job_for_artifacts(id: i64, attempt: u32) -> crate::proto::Job {
        let mut assignment = test_assignment(id, 1, 77, &"a".repeat(40), None);
        let mut job = assignment.job.take().unwrap();
        job.attempt = attempt;
        job
    }

    #[tokio::test]
    async fn download_step_artifacts_deduplicates_upstream_step_listings() {
        let harness = spawn_mock_artifact_server().await;
        for (step, name, path, payload) in [
            ("build", "bin", "app", "binary-bytes"),
            ("build", "docs", "readme.txt", "docs-bytes"),
            ("lint", "report", "lint.txt", "lint-ok"),
        ] {
            harness.state.add_file_artifact(
                step,
                Some(name),
                path,
                false,
                payload.as_bytes(),
                MockDownload::PROMPT,
            );
        }

        let scratch =
            std::env::temp_dir().join(format!("garimpo-dl-dedup-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let (logs, _rx) = crate::upload::channel();
        let downloads = vec![
            crate::config::ArtifactDownloadSpec {
                from: test_step_name("build"),
                name: Some(test_artifact_name("bin")),
                path: Some(test_artifact_target("out/bin")),
            },
            crate::config::ArtifactDownloadSpec {
                from: test_step_name("build"),
                name: Some(test_artifact_name("docs")),
                path: Some(test_artifact_target("out/docs")),
            },
            crate::config::ArtifactDownloadSpec {
                from: test_step_name("lint"),
                name: None,
                path: Some(test_artifact_target("out/lint")),
            },
        ];

        crate::job::download_step_artifacts(&harness.client, 10, 20, &scratch, &downloads, &logs)
            .await
            .unwrap();

        assert_eq!(harness.state.list_count("build"), 1);
        assert_eq!(harness.state.list_count("lint"), 1);
        assert_eq!(std::fs::read(scratch.join("out/bin/app")).unwrap(), b"binary-bytes");
        assert_eq!(std::fs::read(scratch.join("out/docs/readme.txt")).unwrap(), b"docs-bytes");
        assert_eq!(std::fs::read(scratch.join("out/lint/lint.txt")).unwrap(), b"lint-ok");

        let missing = vec![
            crate::config::ArtifactDownloadSpec {
                from: test_step_name("build"),
                name: Some(test_artifact_name("bin")),
                path: None,
            },
            crate::config::ArtifactDownloadSpec {
                from: test_step_name("build"),
                name: Some(test_artifact_name("missing")),
                path: None,
            },
        ];
        let error =
            crate::job::download_step_artifacts(&harness.client, 10, 20, &scratch, &missing, &logs)
                .await
                .unwrap_err();
        assert_eq!(error, "Required upstream artifact `missing` from step `build` was not found.");
        assert_eq!(harness.state.list_count("build"), 2);

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test]
    async fn download_step_artifacts_preserves_last_rule_wins_order_and_permissions() {
        use std::os::unix::fs::PermissionsExt as _;

        let harness = spawn_mock_artifact_server().await;
        for (name, executable, payload, delay_ms) in [
            ("first", false, "first-version", 80),
            ("second", true, "second-version-exec", 20),
            ("third", false, "third-version-final", 0),
        ] {
            let delay = std::time::Duration::from_millis(delay_ms);
            harness.state.add_file_artifact(
                "build",
                Some(name),
                "tool.sh",
                executable,
                payload.as_bytes(),
                MockDownload::Serve { delay },
            );
        }
        let into_merged = |name| crate::config::ArtifactDownloadSpec {
            from: test_step_name("build"),
            name: Some(test_artifact_name(name)),
            path: Some(test_artifact_target("merged")),
        };
        let (logs, _rx) = crate::upload::channel();

        for (names, payload, mode) in [
            (vec!["first", "second", "third"], "third-version-final", 0o644),
            (vec!["first", "second"], "second-version-exec", 0o755),
        ] {
            let workspace =
                std::env::temp_dir().join(format!("garimpo-dl-order-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&workspace).unwrap();
            let downloads: Vec<_> = names.into_iter().map(into_merged).collect();

            crate::job::download_step_artifacts(
                &harness.client,
                11,
                21,
                &workspace,
                &downloads,
                &logs,
            )
            .await
            .unwrap();

            let merged = workspace.join("merged/tool.sh");
            assert_eq!(std::fs::read(&merged).unwrap(), payload.as_bytes());
            assert_eq!(std::fs::metadata(&merged).unwrap().permissions().mode() & 0o777, mode);
            std::fs::remove_dir_all(&workspace).unwrap();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn download_upstream_step_artifact_retries_corrupted_sha256_and_fails_on_exhaustion() {
        let harness = spawn_mock_artifact_server().await;
        let payload = vec![0x5a_u8; 256 * 1024];
        let recoverable = harness.state.add_file_artifact(
            "build",
            Some("flaky"),
            "blob.bin",
            false,
            &payload,
            MockDownload::Corrupt { attempts: 1 },
        );

        let got =
            crate::job::download_upstream_step_artifact(&harness.client, 12, 22, &recoverable)
                .await
                .unwrap();
        assert_eq!(got, payload);
        assert_eq!(harness.state.get_count(&recoverable.public_id), 2);

        let always_corrupt = harness.state.add_file_artifact(
            "build",
            Some("broken"),
            "blob.bin",
            false,
            &payload,
            MockDownload::Corrupt { attempts: u32::MAX },
        );

        let status =
            crate::job::download_upstream_step_artifact(&harness.client, 12, 22, &always_corrupt)
                .await
                .unwrap_err();
        assert_eq!(status.code(), tonic::Code::DataLoss);
        assert!(status.message().contains("SHA-256"), "{}", status.message());
        assert!(harness.state.get_count(&always_corrupt.public_id) > 1);
    }

    #[test]
    fn a_downloaded_artifact_is_hashed_on_the_blocking_pool() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let harness = spawn_mock_artifact_server().await;
            let artifact = harness.state.add_file_artifact(
                "build",
                None,
                "blob.bin",
                false,
                b"blob",
                MockDownload::PROMPT,
            );
            let (release, released) = std::sync::mpsc::channel::<()>();
            let only_blocking_thread = tokio::task::spawn_blocking(move || released.recv());
            let mut download = std::pin::pin!(crate::job::download_upstream_step_artifact(
                &harness.client,
                12,
                22,
                &artifact,
            ));

            let while_occupied =
                tokio::time::timeout(std::time::Duration::from_millis(500), &mut download).await;
            assert!(while_occupied.is_err(), "hashed on the runtime's own thread");

            release.send(()).unwrap();
            only_blocking_thread.await.unwrap().unwrap();
            assert_eq!(download.await.unwrap(), b"blob");
            assert_eq!(harness.state.get_count(&artifact.public_id), 1);
        });
    }

    #[tokio::test]
    async fn step_artifacts_transfer_at_most_four_at_a_time() {
        let transfers_max = crate::job::STEP_ARTIFACT_TRANSFER_CONCURRENCY;
        let harness = spawn_mock_artifact_server().await;
        harness.state.answer_together(transfers_max);
        let scratch =
            std::env::temp_dir().join(format!("garimpo-transfers-{}", uuid::Uuid::new_v4()));
        let (produced, fetched) = (scratch.join("produced"), scratch.join("fetched"));
        std::fs::create_dir_all(&produced).unwrap();
        std::fs::create_dir_all(&fetched).unwrap();
        let mut payloads = std::collections::BTreeMap::new();
        for index in 0..transfers_max * 2 {
            let file = format!("file-{index}.bin");
            let payload = vec![u8::try_from(index).unwrap(); 100_000 + index];
            std::fs::write(produced.join(&file), &payload).unwrap();
            harness.state.add_file_artifact(
                "build",
                None,
                &file,
                false,
                &payload,
                MockDownload::PROMPT,
            );
            payloads.insert(format!("step-artifacts/attempt-1/files/{file}"), payload);
        }
        let (logs, _rx) = crate::upload::channel();

        let transfers = async {
            let rules = vec![crate::config::ArtifactUploadSpec {
                name: None,
                paths: vec![test_artifact_pattern("file-*.bin")],
                when: crate::config::StepWhenStatus::OnSuccess,
            }];
            let job = test_job_for_artifacts(16, 1);
            let client = &harness.client;
            crate::job::upload_step_artifacts(client, &job, 26, &produced, "build", rules, &logs)
                .await
                .unwrap();
            let downloads = [crate::config::ArtifactDownloadSpec {
                from: test_step_name("build"),
                name: None,
                path: None,
            }];
            crate::job::download_step_artifacts(client, 17, 27, &fetched, &downloads, &logs)
                .await
                .unwrap();
        };
        tokio::time::timeout(std::time::Duration::from_secs(60), transfers)
            .await
            .expect("a full set of transfers runs together");

        let peak = |active: &std::sync::atomic::AtomicUsize| {
            active.load(std::sync::atomic::Ordering::SeqCst)
        };
        assert_eq!(peak(&harness.state.max_active_uploads), transfers_max);
        assert_eq!(peak(&harness.state.max_active_gets), transfers_max);
        assert_eq!(*harness.state.uploaded.lock().unwrap(), payloads);
        for (relative_path, payload) in &payloads {
            let file = relative_path.rsplit_once('/').unwrap().1;
            assert_eq!(std::fs::read(fetched.join(file)).unwrap(), *payload);
        }
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test]
    async fn download_step_artifacts_aborts_in_flight_tasks_on_error_and_cancellation() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-dl-abort-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let (logs, _rx) = crate::upload::channel();
        let downloads = vec![crate::config::ArtifactDownloadSpec {
            from: test_step_name("build"),
            name: None,
            path: None,
        }];
        let add = |harness: &MockArtifactHarness, path: &str, download: MockDownload| {
            harness.state.add_file_artifact("build", None, path, false, b"x", download);
        };

        let harness = spawn_mock_artifact_server().await;
        harness.state.answer_together(crate::job::STEP_ARTIFACT_TRANSFER_CONCURRENCY);
        add(&harness, "a.txt", MockDownload::Fail(tonic::Status::not_found("gone")));
        for path in ["b.txt", "c.txt", "d.txt"] {
            add(&harness, path, MockDownload::Hang);
        }
        let error = crate::job::download_step_artifacts(
            &harness.client,
            13,
            23,
            &scratch,
            &downloads,
            &logs,
        )
        .await
        .unwrap_err();
        assert!(error.contains("Could not download artifact"), "{error}");
        wait_until_idle(&harness.state.active_gets).await;

        let cancel_harness = spawn_mock_artifact_server().await;
        for path in ["w.txt", "x.txt", "y.txt", "z.txt"] {
            add(&cancel_harness, path, MockDownload::Hang);
        }
        let all_started = async {
            while cancel_harness.state.active_gets.load(std::sync::atomic::Ordering::SeqCst) < 4 {
                cancel_harness.state.get_started.notified().await;
            }
        };
        tokio::select! {
            biased;
            () = all_started => {},
            ended = crate::job::download_step_artifacts(
                &cancel_harness.client,
                14,
                24,
                &scratch,
                &downloads,
                &logs,
            ) => panic!("hung downloads ended: {ended:?}"),
        }
        wait_until_idle(&cancel_harness.state.active_gets).await;

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    async fn run_limited_build(
        timeout_secs: Option<crate::config::JobTimeout>,
        build: &str,
    ) -> (crate::proto::complete_job_request::Outcome, std::path::PathBuf) {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-time-limit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let fake_nix = scratch.join("fake-nix");
        write_executable(&fake_nix, &format!("#!/bin/sh\n{build}\n"));
        let mut context = test_context(
            &scratch,
            "file:///unused".to_owned(),
            fake_nix.display().to_string(),
            "nix-eval-jobs".to_owned(),
        );
        crate::nix::roots::install_fake_store(&scratch, &mut context.runtime_env).unwrap();
        let drv_path = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-slow.drv";
        std::fs::write(scratch.join("present-paths"), format!("{drv_path}\n")).unwrap();
        let host = context.host.nix_system();
        let context = std::sync::Arc::new(context);
        let spec = crate::nix::NixBuildJobSpec {
            flake_ref: ".".to_owned(),
            flake_attr: format!("checks.{host}.slow"),
            drv_path: drv_path.to_owned(),
            derivation_name: "slow".to_owned(),
            system: host.as_str().to_owned(),
            outputs: std::collections::BTreeMap::from([(
                "out".to_owned(),
                "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-slow".to_owned(),
            )]),
            cache_status: crate::nix::EvalCacheStatus::NotBuilt,
            rebuild: false,
            required_system_features: Vec::new(),
            timeout_secs,
        };
        let mut assignment = test_assignment(701, 1, 78, &"a".repeat(40), None);
        let job = assignment.job.as_mut().unwrap();
        job.kind = i32::from(crate::proto::JobKind::NixBuild);
        job.spec_json = serde_json::to_string(&spec).unwrap();
        let backend = MockJobBackend::default();
        let turn = context.local_work.share().await;
        let outcome =
            crate::job::run_with_backend(&context, assignment, turn, backend.clone()).await;
        assert_eq!(outcome, crate::job::RunOutcome::Finished);
        assert_eq!(backend.released_requests(), []);
        let mut completed = backend.completed_requests();
        assert_eq!(completed.len(), 1);
        (completed.remove(0).outcome.unwrap(), scratch)
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_build_past_its_limit_times_out_with_its_last_lines_and_leaves_no_process() {
        let limit = crate::config::JobTimeout::try_from(2).ok();
        let build = "echo waiting for a child >&2\nsleep 600 &\necho $! > \"$0-child\"\nwait";
        let (outcome, scratch) = Box::pin(run_limited_build(limit, build)).await;
        let crate::proto::complete_job_request::Outcome::TimedOut(input) = outcome else {
            panic!("expected a timeout, got {outcome:?}");
        };
        let summary = input.summary_markdown.unwrap();
        assert!(summary.starts_with("Stopped at the time limit of 2.0s."), "{summary}");
        assert!(summary.contains("\nwaiting for a child\n"), "{summary}");
        let child = std::fs::read_to_string(scratch.join("fake-nix-child")).unwrap();
        let stat = std::path::Path::new("/proc").join(child.trim()).join("stat");
        let is_dead = |state: &str| state.is_empty() || state.contains(") Z ");
        let mut state = std::fs::read_to_string(&stat).unwrap_or_default();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while !is_dead(&state) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            state = std::fs::read_to_string(&stat).unwrap_or_default();
        }
        assert!(is_dead(&state), "the build left a process: {state}");
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test]
    async fn upload_step_artifacts_aborts_in_flight_tasks_on_error_and_cancellation() {
        let scratch =
            std::env::temp_dir().join(format!("garimpo-ul-abort-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        for index in 0..4_usize {
            std::fs::write(scratch.join(format!("file-{index}.bin")), vec![0x11_u8; 4096]).unwrap();
        }
        let rules = vec![crate::config::ArtifactUploadSpec {
            name: None,
            paths: vec![test_artifact_pattern("file-*.bin")],
            when: crate::config::StepWhenStatus::OnSuccess,
        }];
        let job = test_job_for_artifacts(15, 1);
        let (logs, _rx) = crate::upload::channel();

        let harness = spawn_mock_artifact_server().await;
        harness.state.answer_together(crate::job::STEP_ARTIFACT_TRANSFER_CONCURRENCY);
        *harness.state.uploads.lock().unwrap() = MockUploads::HangExceptFailing {
            relative_path: "step-artifacts/attempt-1/files/file-0.bin".to_owned(),
        };

        let error = crate::job::upload_step_artifacts(
            &harness.client,
            &job,
            25,
            &scratch,
            "build",
            rules.clone(),
            &logs,
        )
        .await
        .unwrap_err();
        assert!(error.contains("Could not upload artifact"), "{error}");
        wait_until_idle(&harness.state.active_uploads).await;

        let cancel_harness = spawn_mock_artifact_server().await;
        *cancel_harness.state.uploads.lock().unwrap() = MockUploads::Hang;
        let cancel = tokio_util::sync::CancellationToken::new();
        let cancel_trigger = cancel.clone();
        let state_ref = std::sync::Arc::clone(&cancel_harness.state);
        tokio::spawn(async move {
            while state_ref.active_uploads.load(std::sync::atomic::Ordering::SeqCst) < 4 {
                state_ref.upload_started.notified().await;
            }
            cancel_trigger.cancel();
        });
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(5),
            tokio::spawn(async move {
                cancel.cancelled().await;
                crate::process::StopCause::Cancelled
            }),
        );
        let success =
            crate::job::exited(std::os::unix::process::ExitStatusExt::from_raw(0), "true", "1s");
        let upload = crate::job::upload_step_artifacts(
            &cancel_harness.client,
            &job,
            26,
            &scratch,
            "build",
            rules,
            &logs,
        );
        let ending = crate::job::finish_step_artifacts(upload, success, &logs, &mut stopper).await;
        assert_eq!(ending, crate::job::Ending::Abandon(crate::process::StopCause::Cancelled));
        wait_until_idle(&cancel_harness.state.active_uploads).await;

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test]
    async fn a_build_under_its_limit_is_unaffected() {
        for limit in [None, crate::config::JobTimeout::try_from(60).ok()] {
            let (outcome, scratch) = Box::pin(run_limited_build(limit, "echo built >&2")).await;
            assert!(
                matches!(outcome, crate::proto::complete_job_request::Outcome::Succeeded(_)),
                "{outcome:?}"
            );
            std::fs::remove_dir_all(&scratch).unwrap();
        }
    }

    #[tokio::test]
    async fn a_step_past_its_limit_says_the_limit_of_the_step() {
        let root =
            std::env::temp_dir().join(format!("garimpo-step-limit-{}", uuid::Uuid::new_v4()));
        let ci_toml = r#"
            [[steps]]
            name = "slow"
            command = "echo started; sleep 600"
            timeout_secs = 1
        "#;
        let (context, sha) = context_for_steps(&root, ci_toml);
        let assignment = step_assignment(1, &sha, "slow", &[], &[]);
        let (ending, _, log) = execute_assignment(&context, &assignment).await;
        assert!(
            matches!(
                ending,
                crate::job::Ending::Complete(
                    crate::proto::complete_job_request::Outcome::TimedOut(_)
                )
            ),
            "{ending:?}: {log}"
        );
        assert_eq!(
            crate::job::ending_line(&ending),
            "timed out: Stopped at the time limit of 1.0s."
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn batch_context(scratch: &std::path::Path) -> crate::agent::Context {
        let mut context = test_context(
            scratch,
            "https://github.com".to_owned(),
            "nix".to_owned(),
            "nix-eval-jobs".to_owned(),
        );
        let data_dir = scratch.join("data");
        let mut config = runner::LocalRunnerConfig::new(scratch.join("runs"));
        config.shared_data_dir = Some(data_dir.clone());
        config.path = Some(crate::secrets::WorkerRuntimeEnv::from_host_minimal().path);
        context.batch = Some(crate::agent::BatchRuntime {
            runner: crate::batch::BatchRunner::Local(runner::LocalRunner::new(config).unwrap()),
            data_dir,
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(50)),
            budget: runner::ResourceBudget::default(),
            corpus_locks: crate::corpus_merge::CorpusLocks::default(),
            minimization_policy: artifacts::corpus::MinimizationPolicy::default(),
        });
        context
    }

    fn mutation_context(scratch: &std::path::Path) -> (crate::agent::Context, runner::RunSpec) {
        let context = batch_context(scratch);
        let spec = runner::RunSpec {
            run_id: uuid::Uuid::new_v4(),
            project_slug: "elo".to_owned(),
            target_name: "elo-mutants".to_owned(),
            kind: runner::RunKind::Mutation,
            image: "ghcr.io/lorenzolfm/elo-mutants:main".to_owned(),
            command: vec!["garimpo-job-run".to_owned()],
            args: Vec::new(),
            env: std::collections::BTreeMap::new(),
            commit_ref: "main".to_owned(),
            cpu_millicores: std::num::NonZeroU32::new(2_000).unwrap(),
            memory_mib: std::num::NonZeroU32::new(4_096).unwrap(),
            deadline_seconds: std::num::NonZeroU32::new(3_600).unwrap(),
            data_mount_path: "/data".to_owned(),
            seed_corpus_dir: None,
            dictionary: None,
        };
        (context, spec)
    }

    fn mutation_report(
        state: runner::JobState,
        stopped_by: Option<crate::process::StopCause>,
    ) -> crate::batch::StreamedBatchReport {
        crate::batch::StreamedBatchReport {
            handle: "garimpo-run".to_owned(),
            state,
            stopped_by,
            logs: String::new(),
            corpus_dir: String::new(),
            corpus_scan: None,
            crashes: Vec::new(),
            libfuzzer_report: None,
        }
    }

    #[tokio::test]
    async fn a_mutation_run_that_tested_nothing_goes_back_to_the_queue_when_the_worker_stops_it() {
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-mutation-stop").unwrap();
        let (context, spec) = mutation_context(scratch.path());
        let elapsed = std::time::Duration::from_secs(60);
        let reports =
            scratch.path().join("data").join(format!("projects/elo/reports/{}", spec.run_id));
        let baseline = r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"}]}"#;
        for outcomes in [None, Some(baseline)] {
            if let Some(outcomes) = outcomes {
                std::fs::create_dir_all(&reports).unwrap();
                std::fs::write(reports.join("mutants.json"), "[{},{}]").unwrap();
                std::fs::write(reports.join("outcomes.json"), outcomes).unwrap();
            }
            for cause in [
                crate::process::StopCause::GateVetoed,
                crate::process::StopCause::Shutdown,
                crate::process::StopCause::LeaseLost,
            ] {
                let batch = mutation_report(runner::JobState::Cancelled, Some(cause));
                let (ending, _) =
                    crate::job::finish_mutation(&context, 7, 1, &spec, &batch, elapsed, None, None)
                        .await;
                assert_eq!(ending, crate::job::Ending::Abandon(cause));
            }
        }
    }

    #[tokio::test]
    async fn a_stopped_mutation_run_says_what_stopped_it() {
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-mutation-reason").unwrap();
        let (context, spec) = mutation_context(scratch.path());
        let running = context.running_jobs.register(
            &context.gate.job_cancel_token(),
            7,
            crate::workstation::Lane::Batch,
            None,
        );
        running.cancel_token().shed(crate::gate::GateVeto {
            kind: crate::proto::WorkerGateKind::Process,
            reason: "process `obs` is running".to_owned(),
        });
        let reason = |cause| crate::job::batch_stop_reason(&context, 7, cause);
        assert_eq!(
            reason(crate::process::StopCause::GateVetoed).as_deref(),
            Some("Stopped early by the worker: process `obs` is running."),
        );
        assert_eq!(
            reason(crate::process::StopCause::Shutdown).as_deref(),
            Some("Stopped early: the worker shut down."),
        );
        assert_eq!(reason(crate::process::StopCause::TimedOut), None);

        let crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
            failed,
        )) = crate::job::out_of_memory_ending(&spec, "Tested 3 of 9.")
        else {
            panic!("a run without enough memory fails");
        };
        assert_eq!(
            failed.summary_markdown.as_deref(),
            Some(
                "The kernel stopped the run: it needed more than its 4096 MiB of memory. \
                 Tested 3 of 9."
            ),
        );
    }

    #[test]
    fn parse_batch_job_spec_dispatches_stryker_and_preserves_cargo_mutants() {
        let project = crate::proto::Project {
            id: 1,
            slug: "garimpo".to_owned(),
            default_branch: "main".to_owned(),
            ..Default::default()
        };
        let run = crate::proto::Run {
            id: 10,
            head_sha: "1111111111111111111111111111111111111111".to_owned(),
            ..Default::default()
        };
        let stryker_job = crate::proto::Job {
            id: 42,
            kind: crate::proto::JobKind::Mutation.into(),
            name: "mutation:frontend".to_owned(),
            spec_json: serde_json::json!({
                "target": "frontend",
                "image": "ghcr.io/lorenzolfm/garimpo-stryker:main",
                "tool": "stryker",
                "directory": "frontend/",
                "scope": ["--concurrency", "2"],
            })
            .to_string(),
            ..Default::default()
        };
        let stryker_spec =
            crate::job::build_batch_run_spec(&stryker_job, &run, &project, 1).unwrap();
        assert_eq!(stryker_spec.command, vec!["garimpo-job-run", "stryker", "run"]);
        assert_eq!(stryker_spec.args, vec!["--concurrency", "2"]);
        assert_eq!(
            stryker_spec.env.get("GARIMPO_MUTATION_TOOL").map(String::as_str),
            Some("stryker")
        );
        assert_eq!(
            stryker_spec.env.get("GARIMPO_MUTATION_DIR").map(String::as_str),
            Some("frontend")
        );
        assert!(!stryker_spec.env.contains_key("CARGO_NET_OFFLINE"));

        let cargo_job = crate::proto::Job {
            id: 43,
            kind: crate::proto::JobKind::Mutation.into(),
            name: "mutation:core".to_owned(),
            spec_json: serde_json::json!({
                "target": "core",
                "image": "ghcr.io/lorenzolfm/garimpo-mutants:main",
                "package": "artifacts",
                "scope": ["--in-place-is-not-here"],
            })
            .to_string(),
            ..Default::default()
        };
        let cargo_spec = crate::job::build_batch_run_spec(&cargo_job, &run, &project, 1).unwrap();
        assert_eq!(cargo_spec.command, vec!["garimpo-job-run", "cargo", "mutants"]);
        assert_eq!(cargo_spec.args, vec!["--package", "artifacts", "--in-place-is-not-here"]);
        assert_eq!(cargo_spec.env.get("CARGO_NET_OFFLINE").map(String::as_str), Some("true"));
        assert!(!cargo_spec.env.contains_key("GARIMPO_MUTATION_TOOL"));
        assert!(!cargo_spec.env.contains_key("GARIMPO_MUTATION_DIR"));

        let forbidden_stryker = crate::proto::Job {
            spec_json: serde_json::json!({
                "target": "frontend",
                "image": "ghcr.io/lorenzolfm/garimpo-stryker:main",
                "tool": "stryker",
                "scope": ["--reporters=html"],
            })
            .to_string(),
            ..stryker_job.clone()
        };
        assert!(crate::job::build_batch_run_spec(&forbidden_stryker, &run, &project, 1).is_err());

        let sharded_stryker = crate::proto::Job {
            spec_json: serde_json::json!({
                "target": "frontend",
                "image": "ghcr.io/lorenzolfm/garimpo-stryker:main",
                "tool": "stryker",
                "shard_index": 0,
                "shard_count": 4,
            })
            .to_string(),
            ..stryker_job.clone()
        };
        assert!(crate::job::build_batch_run_spec(&sharded_stryker, &run, &project, 1).is_err());

        let smuggled_env = crate::proto::Job {
            spec_json: serde_json::json!({
                "target": "core",
                "image": "ghcr.io/lorenzolfm/garimpo-mutants:main",
                "env": { "GARIMPO_MUTATION_TOOL": "stryker" },
            })
            .to_string(),
            ..cargo_job
        };
        assert!(crate::job::build_batch_run_spec(&smuggled_env, &run, &project, 1).is_err());

        let positional_stryker = crate::proto::Job {
            spec_json: serde_json::json!({
                "target": "frontend",
                "image": "ghcr.io/lorenzolfm/garimpo-stryker:main",
                "tool": "stryker",
                "scope": ["evil.config.mjs"],
            })
            .to_string(),
            ..stryker_job
        };
        assert!(crate::job::build_batch_run_spec(&positional_stryker, &run, &project, 1).is_err());
    }

    #[test]
    fn parse_batch_job_spec_clears_fuzz_binary_when_command_overrides_it() {
        let project =
            crate::proto::Project { id: 1, slug: "garimpo".to_owned(), ..Default::default() };
        let run = crate::proto::Run {
            id: 10,
            head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            ..Default::default()
        };
        let with_binary_only = crate::proto::Job {
            id: 100,
            public_id: Some(uuid::Uuid::new_v4().to_string()),
            name: "fuzz:parser".to_owned(),
            kind: i32::from(crate::proto::JobKind::Fuzz),
            spec_json: serde_json::json!({
                "target": "parser",
                "image": "ghcr.io/lorenzolfm/garimpo-fuzz:main",
                "binary": "/targets/parser",
            })
            .to_string(),
            ..Default::default()
        };
        let parsed_binary =
            crate::job::parse_batch_job_spec(&with_binary_only, &run, &project, 1).unwrap();
        assert_eq!(parsed_binary.fuzz_binary.as_deref(), Some("/targets/parser"));

        let with_command_override = crate::proto::Job {
            spec_json: serde_json::json!({
                "target": "parser",
                "image": "ghcr.io/lorenzolfm/garimpo-fuzz:main",
                "binary": "/targets/parser",
                "command": ["/usr/local/bin/custom-wrapper"],
            })
            .to_string(),
            ..with_binary_only
        };
        let parsed_override =
            crate::job::parse_batch_job_spec(&with_command_override, &run, &project, 1).unwrap();
        assert_eq!(parsed_override.fuzz_binary, None);
    }

    #[tokio::test]
    async fn execute_batch_interrupts_corpus_lock_wait_on_shutdown() {
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-corpus-lock-stop").unwrap();
        let (context, _) = mutation_context(scratch.path());
        let held_lock = context.batch.as_ref().unwrap().corpus_locks.for_target("garimpo", "t1");
        let _guard = held_lock.lock().await;

        let project =
            crate::proto::Project { id: 1, slug: "garimpo".to_owned(), ..Default::default() };
        let run = crate::proto::Run {
            id: 2,
            head_sha: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            ..Default::default()
        };
        let job = crate::proto::Job {
            id: 3,
            public_id: Some(uuid::Uuid::new_v4().to_string()),
            name: "fuzz:t1".to_owned(),
            kind: i32::from(crate::proto::JobKind::Fuzz),
            spec_json: serde_json::json!({
                "target": "t1",
                "image": "ghcr.io/lorenzolfm/garimpo-fuzz:main",
                "binary": "/targets/t1",
            })
            .to_string(),
            ..Default::default()
        };
        let shutdown = tokio_util::sync::CancellationToken::new();
        let mut stopper = crate::process::Stopper::new(
            shutdown.clone(),
            std::time::Duration::from_secs(60),
            tokio::spawn(std::future::pending()),
        );
        let (logs, _rx) = crate::upload::channel();
        let work = crate::local_work::LocalWork::contain();
        let mut turn = work.share().await;
        shutdown.cancel();

        let (ending, _) = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            crate::job::execute_batch(
                &context,
                1,
                None,
                &job,
                &run,
                &project,
                scratch.path(),
                &mut turn,
                &logs,
                &mut stopper,
            ),
        )
        .await
        .expect("execute_batch must not hang on corpus lock after shutdown");
        assert_eq!(ending, crate::job::Ending::Abandon(crate::process::StopCause::Shutdown));
    }

    #[tokio::test]
    async fn oom_killed_mutation_with_unreadable_outcomes_still_reports_memory_limit() {
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-mutation-oom").unwrap();
        let (context, mut spec) = mutation_context(scratch.path());
        spec.memory_mib = std::num::NonZeroU32::new(1_536).unwrap();
        let reports =
            scratch.path().join("data").join(format!("projects/elo/reports/{}", spec.run_id));
        std::fs::create_dir_all(&reports).unwrap();
        std::fs::write(reports.join("outcomes.json"), "{not-valid-json}").unwrap();

        let batch = mutation_report(
            runner::JobState::Failed { exit_code: Some(137), reason: "OOMKilled".to_owned() },
            None,
        );
        let (ending, _) = crate::job::finish_mutation(
            &context,
            7,
            1,
            &spec,
            &batch,
            std::time::Duration::from_mins(16),
            None,
            None,
        )
        .await;
        let crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
            failed,
        )) = ending
        else {
            panic!("expected Failed ending for OOMKilled mutation run, got {ending:?}");
        };
        let summary = failed.summary_markdown.expect("OOMKilled summary must be present");
        assert!(summary.contains("1536 MiB"), "{summary}");
        assert!(summary.contains("Mutation report unavailable:"), "{summary}");
        assert!(!summary.contains("invalid batch spec"), "{summary}");
    }

    #[test]
    fn oom_killed_fuzz_target_reports_memory_limit_and_corpus_summary() {
        let spec = fuzz_spec();
        let state =
            runner::JobState::Failed { exit_code: Some(137), reason: "OOMKilled".to_owned() };
        let crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
            failed,
        )) = crate::job::fuzz_terminal_ending(&spec, &state, "4m 12s", "12 files, 1024 bytes")
        else {
            panic!("expected Failed ending for OOMKilled fuzz run");
        };
        assert_eq!(failed.exit_code, None);
        let summary = failed.summary_markdown.expect("OOMKilled summary must be present");
        assert!(summary.contains("1536 MiB"), "{summary}");
        assert!(summary.contains("fuzz_parser"), "{summary}");
        assert!(summary.contains("4m 12s"), "{summary}");
        assert!(summary.contains("12 files, 1024 bytes"), "{summary}");
    }

    fn fuzz_spec() -> runner::RunSpec {
        runner::RunSpec {
            run_id: uuid::Uuid::new_v4(),
            project_slug: "garimpo".to_owned(),
            target_name: "fuzz_parser".to_owned(),
            kind: runner::RunKind::Fuzz,
            image: "ghcr.io/lorenzolfm/garimpo-fuzz:main".to_owned(),
            command: vec!["garimpo-job-run".to_owned()],
            args: Vec::new(),
            env: std::collections::BTreeMap::new(),
            commit_ref: "main".to_owned(),
            cpu_millicores: std::num::NonZeroU32::new(1_000).unwrap(),
            memory_mib: std::num::NonZeroU32::new(1_536).unwrap(),
            deadline_seconds: std::num::NonZeroU32::new(600).unwrap(),
            data_mount_path: "/data".to_owned(),
            seed_corpus_dir: None,
            dictionary: None,
        }
    }

    fn sample_collected_crash() -> crate::batch::CollectedCrash {
        use sha2::Digest as _;

        let payload = b"crash-input".to_vec();
        let sha256: [u8; 32] = sha2::Sha256::digest(&payload).into();
        let sha256_hex = crate::batch::format_sha256_hex(&sha256);
        crate::batch::CollectedCrash {
            relative_path: "projects/garimpo/crashes/run-1/crash-deadbeef".to_owned(),
            filename: "crash-deadbeef".to_owned(),
            size_bytes: u64::try_from(payload.len()).unwrap(),
            sha256,
            sha256_hex,
            kind: artifacts::libfuzzer::CrashKind::Crash,
            payload,
        }
    }

    fn fuzz_report(
        state: runner::JobState,
        stopped_by: Option<crate::process::StopCause>,
        crashes: Vec<crate::batch::CollectedCrash>,
    ) -> crate::batch::StreamedBatchReport {
        crate::batch::StreamedBatchReport {
            handle: "garimpo-fuzz-run".to_owned(),
            state,
            stopped_by,
            logs: String::new(),
            corpus_dir: "projects/garimpo/corpus/fuzz_parser".to_owned(),
            corpus_scan: matches!(stopped_by, None | Some(crate::process::StopCause::TimedOut))
                .then_some(crate::batch::CorpusScan {
                    files: 4,
                    total_bytes: 256,
                    truncated: false,
                }),
            crashes,
            libfuzzer_report: None,
        }
    }

    #[tokio::test]
    async fn finish_fuzz_timeout_upload_failure_fails_closed_only_when_crashes_exist() {
        let scratch =
            crate::nix::TempDirGuard::create("garimpo-worker-fuzz-timeout-upload").unwrap();
        let harness = spawn_mock_artifact_server().await;
        *harness.state.uploads.lock().unwrap() = MockUploads::Reject;
        let mut context = batch_context(scratch.path());
        context.client = harness.client.clone();
        let spec = fuzz_spec();
        let elapsed = std::time::Duration::from_secs(60);
        let limit = std::time::Duration::from_secs(60);

        let with_crash = fuzz_report(
            runner::JobState::TimedOut,
            Some(crate::process::StopCause::TimedOut),
            vec![sample_collected_crash()],
        );
        let (ending, stats) =
            crate::job::finish_fuzz(&context, 10, 1, &spec, &with_crash, elapsed, limit).await;
        assert!(
            matches!(ending, crate::job::Ending::CrashUploadFailed(_)),
            "expected InfraFailed when timeout crash upload fails, got {ending:?}",
        );
        assert!(stats.summary_json.is_none());

        let without_crash = fuzz_report(
            runner::JobState::TimedOut,
            Some(crate::process::StopCause::TimedOut),
            Vec::new(),
        );
        let (ending, stats) =
            crate::job::finish_fuzz(&context, 10, 1, &spec, &without_crash, elapsed, limit).await;
        assert!(
            matches!(
                ending,
                crate::job::Ending::Complete(
                    crate::proto::complete_job_request::Outcome::TimedOut(_)
                )
            ),
            "expected TimedOut when upload fails without crashes, got {ending:?}",
        );
        assert!(stats.summary_json.is_some());
    }

    #[tokio::test]
    async fn finish_fuzz_timeout_keeps_reproducer_and_measured_corpus_on_success() {
        let scratch = crate::nix::TempDirGuard::create("garimpo-fuzz-timeout-ok").unwrap();
        let harness = spawn_mock_artifact_server().await;
        let mut context = batch_context(scratch.path());
        context.client = harness.client.clone();
        let report = fuzz_report(
            runner::JobState::TimedOut,
            Some(crate::process::StopCause::TimedOut),
            vec![sample_collected_crash()],
        );
        let limit = std::time::Duration::from_secs(60);
        let (ending, stats) =
            crate::job::finish_fuzz(&context, 10, 1, &fuzz_spec(), &report, limit, limit).await;
        let crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Crashed(
            crashed,
        )) = ending
        else {
            panic!("expected Crashed, got {ending:?}");
        };
        assert_eq!(crashed.exit_code, None);
        assert!(crashed.summary_markdown.unwrap().contains("before timing out"));
        let json: serde_json::Value = serde_json::from_str(&stats.summary_json.unwrap()).unwrap();
        assert_eq!(json["corpus_files"], 4);
        assert_eq!(json["corpus_total_bytes"], 256);
        assert_eq!(json["crash_count"], 1);
        let uploaded = harness.state.uploaded.lock().unwrap();
        assert_eq!(uploaded.len(), 2);
        assert_eq!(uploaded[&report.crashes[0].relative_path], report.crashes[0].payload);
        assert!(uploaded.contains_key(&format!("{}/summary.json", report.corpus_dir)));
    }

    #[tokio::test(start_paused = true)]
    async fn finish_fuzz_bounds_the_wait_for_a_stalled_salvage_upload() {
        let scratch = crate::nix::TempDirGuard::create("garimpo-fuzz-stalled").unwrap();
        let harness = spawn_mock_artifact_server().await;
        *harness.state.uploads.lock().unwrap() = MockUploads::Hang;
        let mut context = batch_context(scratch.path());
        context.client = harness.client.clone();
        let report = fuzz_report(
            runner::JobState::Cancelled,
            Some(crate::process::StopCause::Shutdown),
            vec![sample_collected_crash()],
        );
        let start = tokio::time::Instant::now();
        let limit = std::time::Duration::from_secs(60);
        let (ending, stats) =
            crate::job::finish_fuzz(&context, 10, 1, &fuzz_spec(), &report, limit, limit).await;
        assert_eq!(start.elapsed(), crate::job::FUZZ_SALVAGE_UPLOAD_TIMEOUT);
        assert!(matches!(ending, crate::job::Ending::CrashUploadFailed(_)));
        assert!(stats.summary_json.is_none());
        assert!(harness.state.uploaded.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn finish_fuzz_salvages_crashes_on_gate_veto_and_shutdown_without_corpus_summary() {
        for cause in [crate::process::StopCause::GateVetoed, crate::process::StopCause::Shutdown] {
            let scratch =
                crate::nix::TempDirGuard::create("garimpo-worker-fuzz-salvage-ok").unwrap();
            let harness = spawn_mock_artifact_server().await;
            let mut context = batch_context(scratch.path());
            context.client = harness.client.clone();
            let running = context.running_jobs.register(
                &context.gate.job_cancel_token(),
                11,
                crate::workstation::Lane::Batch,
                None,
            );
            if cause == crate::process::StopCause::GateVetoed {
                running.cancel_token().shed(crate::gate::GateVeto {
                    kind: crate::proto::WorkerGateKind::Process,
                    reason: "process `obs` is running".to_owned(),
                });
            }

            let spec = fuzz_spec();
            let crash = sample_collected_crash();
            let crash_path = crash.relative_path.clone();
            let report = fuzz_report(runner::JobState::Cancelled, Some(cause), vec![crash]);
            let (ending, stats) = crate::job::finish_fuzz(
                &context,
                11,
                1,
                &spec,
                &report,
                std::time::Duration::from_secs(20),
                std::time::Duration::from_secs(600),
            )
            .await;
            let crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Crashed(
                crashed,
            )) = ending
            else {
                panic!("expected Crashed outcome for salvaged {cause:?}, got {ending:?}");
            };
            assert_eq!(crashed.exit_code, None);
            let summary = crashed.summary_markdown.expect("crashed summary must be present");
            assert!(summary.contains("fuzz_parser"), "{summary}");
            assert!(!summary.contains("corpus:"), "{summary}");
            match cause {
                crate::process::StopCause::GateVetoed => {
                    assert!(summary.contains("process `obs` is running"), "{summary}");
                },
                crate::process::StopCause::Shutdown => {
                    assert!(summary.contains("the worker shut down"), "{summary}");
                },
                _ => unreachable!(),
            }
            let json: serde_json::Value =
                serde_json::from_str(&stats.summary_json.unwrap()).unwrap();
            assert_eq!(json["crash_count"], 1);
            assert_eq!(json["crashes"][0]["relative_path"], crash_path);
            for key in ["corpus_dir", "corpus_files", "corpus_total_bytes", "corpus_scan_truncated"]
            {
                assert!(json.get(key).is_none(), "{key} in {json}");
            }

            let uploaded: Vec<String> =
                harness.state.uploaded.lock().unwrap().keys().cloned().collect();
            assert_eq!(uploaded, vec![crash_path]);
        }
    }

    #[tokio::test]
    async fn rejected_crash_upload_on_stop_reports_infrastructure_failure_instead_of_releasing() {
        for cause in [crate::process::StopCause::Shutdown, crate::process::StopCause::GateVetoed] {
            let scratch = crate::nix::TempDirGuard::create("garimpo-fuzz-rejected").unwrap();
            let mut context = batch_context(scratch.path());
            let harness = spawn_mock_artifact_server().await;
            *harness.state.uploads.lock().unwrap() = MockUploads::Reject;
            context.client = harness.client.clone();
            let batch = context.batch.as_ref().unwrap();
            let mut assignment = test_assignment(42, 1, 7, &"a".repeat(40), None);
            let job = assignment.job.as_mut().unwrap();
            job.kind = i32::from(crate::proto::JobKind::Fuzz);
            job.spec_json = serde_json::json!({
                "target": "parser",
                "image": "example.com/fuzz:main",
                "command": ["/bin/sh", "-c", concat!(
                    "dir=$GARIMPO_DATA_DIR/projects/flake-demo/crashes/$GARIMPO_RUN_ID\n",
                    "printf boom > \"$dir/crash-input\" && exec sleep 60"
                )],
            })
            .to_string();
            let run_id = crate::job::batch_run_id(job, 1);
            let path =
                batch.data_dir.join(format!("projects/flake-demo/crashes/{run_id}/crash-input"));
            let context = std::sync::Arc::new(context);
            let backend = MockJobBackend::default();
            let work = crate::local_work::LocalWork::contain();
            let run = crate::job::run_with_backend(
                &context,
                assignment,
                work.share().await,
                backend.clone(),
            );
            let stop = async {
                for _ in 0..500 {
                    if tokio::fs::read(&path).await.is_ok_and(|bytes| bytes == b"boom") {
                        if cause == crate::process::StopCause::Shutdown {
                            context.shutdown.cancel();
                        } else {
                            assert!(context.gate.set_pause(Some(crate::gate::GateVeto {
                                kind: crate::proto::WorkerGateKind::Process,
                                reason: "worker paused".to_owned(),
                            })));
                        }
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                panic!("no crash at {path:?}, completions {:?}", backend.completed_requests());
            };
            let (outcome, ()) = tokio::join!(run, stop);
            assert_eq!(outcome, crate::job::RunOutcome::Finished);
            assert!(backend.released_requests().is_empty(), "{cause:?}");
            let requests = backend.completed_requests();
            assert_eq!(requests.len(), 1);
            assert!(requests[0].summary_json.is_none());
            let Some(crate::proto::complete_job_request::Outcome::InfraFailed(failure)) =
                &requests[0].outcome
            else {
                panic!("expected infrastructure failure, got {requests:?}");
            };
            assert!(failure.summary_markdown.as_ref().unwrap().contains("rejected test upload"));
        }
    }

    #[tokio::test]
    async fn finish_fuzz_salvage_upload_failure_fails_closed_and_empty_or_other_causes_abandon() {
        let scratch = crate::nix::TempDirGuard::create("garimpo-worker-fuzz-salvage-fail").unwrap();
        let harness = spawn_mock_artifact_server().await;
        *harness.state.uploads.lock().unwrap() = MockUploads::Reject;
        let mut context = batch_context(scratch.path());
        context.client = harness.client.clone();
        let spec = fuzz_spec();
        let elapsed = std::time::Duration::from_secs(15);
        let limit = std::time::Duration::from_secs(600);

        for cause in [crate::process::StopCause::GateVetoed, crate::process::StopCause::Shutdown] {
            let with_crash = fuzz_report(
                runner::JobState::Cancelled,
                Some(cause),
                vec![sample_collected_crash()],
            );
            let (ending, stats) =
                crate::job::finish_fuzz(&context, 12, 1, &spec, &with_crash, elapsed, limit).await;
            assert!(
                matches!(ending, crate::job::Ending::CrashUploadFailed(_)),
                "expected InfraFailed when salvage upload fails for {cause:?}, got {ending:?}",
            );
            assert!(stats.summary_json.is_none());

            let without_crash = fuzz_report(runner::JobState::Cancelled, Some(cause), Vec::new());
            let (ending, stats) =
                crate::job::finish_fuzz(&context, 12, 1, &spec, &without_crash, elapsed, limit)
                    .await;
            assert_eq!(ending, crate::job::Ending::Abandon(cause));
            assert!(stats.summary_json.is_none());
            assert!(stats.build_duration.is_none());
        }

        for cause in [crate::process::StopCause::Cancelled, crate::process::StopCause::LeaseLost] {
            let with_crash = fuzz_report(
                runner::JobState::Cancelled,
                Some(cause),
                vec![sample_collected_crash()],
            );
            let (ending, stats) =
                crate::job::finish_fuzz(&context, 12, 1, &spec, &with_crash, elapsed, limit).await;
            assert_eq!(ending, crate::job::Ending::Abandon(cause));
            assert!(stats.summary_json.is_none());
            assert!(stats.build_duration.is_none());
        }
        assert!(harness.state.uploaded.lock().unwrap().is_empty());
    }
}
