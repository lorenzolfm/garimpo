pub const NAR_UPLOAD_DURATION: &str = "garimpo.nar.upload.duration";
pub const NAR_UPLOAD_THROUGHPUT: &str = "garimpo.nar.upload.throughput";
pub const ATTR_UPLOAD_PHASE: &str = "upload.phase";

pub const JOBS: &str = "garimpo.jobs";
pub const RUNS: &str = "garimpo.runs";
pub const JOBS_LEASES_OVERDUE: &str = "garimpo.jobs.leases.overdue";
pub const WORKERS: &str = "garimpo.workers";
pub const JOBS_COMPLETED: &str = "garimpo.jobs.completed";
pub const JOBS_OUT_OF_MEMORY: &str = "garimpo.jobs.out_of_memory";
pub const JOB_QUEUE_WAIT: &str = "garimpo.job.queue.wait";
pub const JOB_RUN_DURATION: &str = "garimpo.job.run.duration";
pub const GITHUB_WEBHOOKS: &str = "garimpo.github.webhooks";
pub const GITHUB_WEBHOOKS_RECOVERED: &str = "garimpo.github.webhooks.recovered";
pub const GITHUB_CHECK_RUN_FAILURES: &str = "garimpo.github.check_run.failures";
pub const GITHUB_PULL_REQUESTS: &str = "garimpo.github.pull_requests";
pub const WORKER_NIX_BUILDS: &str = "garimpo.worker.nix.builds";
pub const WORKER_EVAL_CACHE: &str = "garimpo.worker.eval.cache";
pub const WORKER_PHASE_DURATION: &str = "garimpo.worker.phase.duration";
pub const WORKER_LOG_BYTES_LOST: &str = "garimpo.worker.log.bytes_lost";
pub const WORKER_CI_SLOTS_BLOCKED: &str = "garimpo.worker.ci_slots.blocked";
pub const WORKER_HEADROOM_CORES_FREE: &str = "garimpo.worker.headroom.cores_free";
pub const WORKER_HEADROOM_MEMORY_AVAILABLE: &str = "garimpo.worker.headroom.memory_available";
pub const WORKER_HEADROOM_DISK_FREE: &str = "garimpo.worker.headroom.disk_free";
pub const WORKER_HEADROOM_OWNER_ACTIVE: &str = "garimpo.worker.headroom.owner_active";
pub const WORKER_HEADROOM_AGE: &str = "garimpo.worker.headroom.age";
pub const JOB_PEAK_MEMORY: &str = "garimpo.job.peak_memory";
pub const JOB_CPU_TIME: &str = "garimpo.job.cpu_time";
pub const JOB_CPU_CORES: &str = "garimpo.job.cpu_cores";
pub const SENTINEL_SWEEPS: &str = "garimpo.sentinel.sweeps";
pub const SENTINEL_PROBE_FAILURES: &str = "garimpo.sentinel.probe.failures";
pub const SENTINEL_BUDGET_REFUSALS: &str = "garimpo.sentinel.budget.refusals";
pub const SENTINEL_GITHUB_WRITES: &str = "garimpo.sentinel.github.writes";
pub const SENTINEL_FINDINGS: &str = "garimpo.sentinel.findings";
pub const SENTINEL_SUGGESTIONS_WAITING: &str = "garimpo.sentinel.suggestions.waiting";
pub const SENTINEL_SUGGESTIONS_LAST_DAY: &str = "garimpo.sentinel.suggestions.last_day";
pub const SENTINEL_PAUSED: &str = "garimpo.sentinel.paused";
pub const SENTINEL_OUTCOMES: &str = "garimpo.sentinel.outcomes";
pub const SENTINEL_PRECISION: &str = "garimpo.sentinel.precision";
pub const SENTINEL_TIME_TO_ACTION: &str = "garimpo.sentinel.time_to_action";
pub const SENTINEL_FIXES: &str = "garimpo.sentinel.fixes";

pub const ATTR_PROJECT_SLUG: &str = "project.slug";
pub const ATTR_CHECK_NAME: &str = "check.name";
pub const ATTR_WORKER_NAME: &str = "worker.name";
pub const ATTR_JOB_STATE: &str = "job.state";
pub const ATTR_FAILURE_CAUSE: &str = "failure.cause";
pub const ATTR_JOB_RETRIED: &str = "job.retried";
pub const ATTR_RUN_STATE: &str = "run.state";
pub const ATTR_JOB_KIND: &str = "job.kind";
pub const ATTR_WORKER_ARCH: &str = "worker.arch";
pub const ATTR_WORKER_STATUS: &str = "worker.status";
pub const ATTR_DISK_MOUNT: &str = "disk.mount";
pub const ATTR_WEBHOOK_RESULT: &str = "webhook.result";
pub const ATTR_CHECK_RUN_STAGE: &str = "check_run.stage";
pub const ATTR_NIX_BUILD_RESULT: &str = "nix.build.result";
pub const ATTR_EVAL_CACHE_STATUS: &str = "eval.cache.status";
pub const ATTR_WORKER_PHASE: &str = "worker.phase";
pub const ATTR_PULL_REQUEST_AUTHOR: &str = "pull_request.author";
pub const ATTR_PULL_REQUEST_STATE: &str = "pull_request.state";
pub const ATTR_SENTINEL_TRIGGER: &str = "sentinel.trigger";
pub const ATTR_SENTINEL_RESULT: &str = "sentinel.result";
pub const ATTR_SENTINEL_BUDGET: &str = "sentinel.budget";
pub const ATTR_SENTINEL_WRITE: &str = "sentinel.write";
pub const ATTR_SENTINEL_STATE: &str = "sentinel.state";
pub const ATTR_SENTINEL_OUTCOME: &str = "sentinel.outcome";
pub const ATTR_SENTINEL_FIX: &str = "sentinel.fix";

pub const QUEUE_WAIT_BUCKETS: [f64; 13] =
    [0.1, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0];

pub const JOB_RUN_DURATION_BUCKETS: [f64; 13] =
    [1.0, 5.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0, 1800.0, 3600.0, 7200.0, 14400.0];

pub const WORKER_PHASE_DURATION_BUCKETS: [f64; 16] = [
    0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
    14400.0,
];

pub const JOB_PEAK_MEMORY_BUCKETS: [f64; 13] = [
    16.0, 32.0, 64.0, 128.0, 256.0, 512.0, 1024.0, 2048.0, 4096.0, 8192.0, 16384.0, 32768.0,
    65536.0,
];

pub const JOB_CPU_TIME_BUCKETS: [f64; 12] =
    [0.1, 0.5, 1.0, 5.0, 15.0, 30.0, 60.0, 180.0, 600.0, 1800.0, 3600.0, 14400.0];

pub const JOB_CPU_CORES_BUCKETS: [f64; 10] = [0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0];

pub const WORKER_NIX_BUILDS_MAX: u32 = 65_536;
pub const WORKER_EVAL_DERIVATIONS_MAX: u32 = 65_536;
pub const WORKER_PHASE_DURATION_MAX: std::time::Duration = std::time::Duration::from_hours(48);
pub const WORKER_LOG_BYTES_LOST_MAX: u64 = 16 * 1024 * 1024 * 1024;

pub const SHOWN_JOBS_MAX: usize = 2048;
pub const SHOWN_PULL_REQUESTS_MAX: usize =
    database::queries::pull_requests::COUNTED_PULL_REQUEST_ROWS_MAX;
pub const OVERDUE_LEASE_AFTER: database::queries::metrics::OverdueAfter =
    database::queries::metrics::OverdueAfter::new(std::time::Duration::from_secs(60));

const fn buckets_are_strictly_increasing_positive(buckets: &[f64]) -> bool {
    if buckets.is_empty() {
        return false;
    }
    let mut index = 0;
    while index < buckets.len() {
        let value = buckets[index];
        if !value.is_finite() || value <= 0.0 {
            return false;
        }
        if index > 0 && value <= buckets[index - 1] {
            return false;
        }
        index += 1;
    }
    true
}

const _: () = assert!(buckets_are_strictly_increasing_positive(&QUEUE_WAIT_BUCKETS));
const _: () = assert!(buckets_are_strictly_increasing_positive(&JOB_RUN_DURATION_BUCKETS));
const _: () = assert!(buckets_are_strictly_increasing_positive(&WORKER_PHASE_DURATION_BUCKETS));
const _: () = assert!(buckets_are_strictly_increasing_positive(&JOB_PEAK_MEMORY_BUCKETS));
const _: () = assert!(buckets_are_strictly_increasing_positive(&JOB_CPU_TIME_BUCKETS));
const _: () = assert!(buckets_are_strictly_increasing_positive(&JOB_CPU_CORES_BUCKETS));
const _: () = assert!(WORKER_NIX_BUILDS_MAX > 0);
const _: () = assert!(WORKER_EVAL_DERIVATIONS_MAX > 0);
const _: () = assert!(WORKER_PHASE_DURATION_MAX.as_secs() > 0);
const _: () = assert!(WORKER_LOG_BYTES_LOST_MAX > 0);
#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const assert against usize where From is not const"
)]
const _: () =
    assert!(SHOWN_JOBS_MAX >= database::queries::metrics::COUNTED_JOB_GROUPS_MAX.get() as usize);
const _: () = assert!(OVERDUE_LEASE_AFTER.get().as_secs() == 60);
const _: () = assert!(OVERDUE_LEASE_AFTER.get().subsec_nanos() == 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookResult {
    Accepted,
    Deduplicated,
    Duplicate,
    Ignored,
    Rejected,
    InvalidSignature,
    BadRequest,
    Error,
}

impl WebhookResult {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Deduplicated => "deduplicated",
            Self::Duplicate => "duplicate",
            Self::Ignored => "ignored",
            Self::Rejected => "rejected",
            Self::InvalidSignature => "invalid_signature",
            Self::BadRequest => "bad_request",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobQueueWait<'a> {
    pub project_slug: &'a database::types::ProjectSlug,
    pub check_name: &'a database::types::JobName,
    pub worker_name: &'a database::types::WorkerName,
    pub queued_at: time::OffsetDateTime,
    pub leased_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckRunTarget<'a> {
    pub project_slug: &'a database::types::ProjectSlug,
    pub check_name: &'a database::types::JobName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerExecution<'a> {
    pub worker_name: &'a database::types::WorkerName,
    pub started_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalJob<'a> {
    pub project_slug: &'a database::types::ProjectSlug,
    pub check_name: &'a database::types::JobName,
    pub state: database::types::TerminalJobState,
    pub failure_cause: Option<database::types::FailureCause>,
    pub retried: Option<database::types::RetryKind>,
    pub execution: Option<WorkerExecution<'a>>,
    pub finished_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NixBuildResult {
    Built,
    Cached,
}

impl NixBuildResult {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Built => "built",
            Self::Cached => "cached",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalCacheStatus {
    Local,
    Cached,
    NotBuilt,
    Unknown,
}

impl EvalCacheStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Cached => "cached",
            Self::NotBuilt => "not_built",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerPhase {
    Checkout,
    Eval,
    Build,
    Upload,
}

impl WorkerPhase {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checkout => "checkout",
            Self::Eval => "eval",
            Self::Build => "build",
            Self::Upload => "upload",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerStatsError {
    NixBuildsOutOfRange { total: u64, max: u32 },
    EvalCacheCountsOutOfRange { total: u64, max: u32 },
    PhaseDurationOutOfRange { duration: std::time::Duration, max: std::time::Duration },
    LogBytesLostOutOfRange { bytes: u64, max: u64 },
}

impl std::fmt::Display for WorkerStatsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::NixBuildsOutOfRange { total, max } => {
                write!(formatter, "nix_builds total {total} exceeds maximum {max}")
            },
            Self::EvalCacheCountsOutOfRange { total, max } => {
                write!(formatter, "eval_cache_status total {total} exceeds maximum {max}")
            },
            Self::PhaseDurationOutOfRange { duration, max } => {
                write!(formatter, "phase duration {duration:?} exceeds maximum {max:?}")
            },
            Self::LogBytesLostOutOfRange { bytes, max } => {
                write!(formatter, "log_bytes_lost {bytes} exceeds maximum {max}")
            },
        }
    }
}

impl std::error::Error for WorkerStatsError {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NixBuildCounts {
    built: u32,
    cached: u32,
}

impl NixBuildCounts {
    pub fn try_new(built: u32, cached: u32) -> Result<Self, WorkerStatsError> {
        let total = u64::from(built) + u64::from(cached);
        if total > u64::from(WORKER_NIX_BUILDS_MAX) {
            return Err(WorkerStatsError::NixBuildsOutOfRange {
                total,
                max: WORKER_NIX_BUILDS_MAX,
            });
        }
        Ok(Self { built, cached })
    }

    #[must_use]
    pub const fn built(self) -> u32 {
        self.built
    }

    #[must_use]
    pub const fn cached(self) -> u32 {
        self.cached
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EvalCacheStatusCounts {
    local: u32,
    cached: u32,
    not_built: u32,
    unknown: u32,
}

impl EvalCacheStatusCounts {
    pub fn try_new(
        local: u32,
        cached: u32,
        not_built: u32,
        unknown: u32,
    ) -> Result<Self, WorkerStatsError> {
        let total =
            u64::from(local) + u64::from(cached) + u64::from(not_built) + u64::from(unknown);
        if total > u64::from(WORKER_EVAL_DERIVATIONS_MAX) {
            return Err(WorkerStatsError::EvalCacheCountsOutOfRange {
                total,
                max: WORKER_EVAL_DERIVATIONS_MAX,
            });
        }
        Ok(Self { local, cached, not_built, unknown })
    }

    #[must_use]
    pub const fn local(self) -> u32 {
        self.local
    }

    #[must_use]
    pub const fn cached(self) -> u32 {
        self.cached
    }

    #[must_use]
    pub const fn not_built(self) -> u32 {
        self.not_built
    }

    #[must_use]
    pub const fn unknown(self) -> u32 {
        self.unknown
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhaseDuration(std::time::Duration);

impl PhaseDuration {
    pub fn try_new(duration: std::time::Duration) -> Result<Self, WorkerStatsError> {
        if duration > WORKER_PHASE_DURATION_MAX {
            return Err(WorkerStatsError::PhaseDurationOutOfRange {
                duration,
                max: WORKER_PHASE_DURATION_MAX,
            });
        }
        Ok(Self(duration))
    }

    #[must_use]
    pub const fn as_duration(self) -> std::time::Duration {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogBytesLost(u64);

impl LogBytesLost {
    pub const fn try_new(bytes: u64) -> Result<Self, WorkerStatsError> {
        if bytes > WORKER_LOG_BYTES_LOST_MAX {
            return Err(WorkerStatsError::LogBytesLostOutOfRange {
                bytes,
                max: WORKER_LOG_BYTES_LOST_MAX,
            });
        }
        Ok(Self(bytes))
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkerJobStats {
    pub nix_builds: Option<NixBuildCounts>,
    pub eval_cache_status: Option<EvalCacheStatusCounts>,
    pub checkout_duration: Option<PhaseDuration>,
    pub eval_duration: Option<PhaseDuration>,
    pub build_duration: Option<PhaseDuration>,
    pub upload_duration: Option<PhaseDuration>,
    pub log_bytes_lost: Option<LogBytesLost>,
    pub resources: Option<database::queries::job_resources::JobResourceUsage>,
}

impl WorkerJobStats {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.nix_builds.is_none()
            && self.eval_cache_status.is_none()
            && self.checkout_duration.is_none()
            && self.eval_duration.is_none()
            && self.build_duration.is_none()
            && self.upload_duration.is_none()
            && self.log_bytes_lost.is_none()
            && self.resources.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobResourceMetricTarget<'a> {
    pub project_slug: &'a database::types::ProjectSlug,
    pub job_kind: database::types::JobKind,
    pub required_arch: database::types::WorkerArch,
    pub worker_name: &'a database::types::WorkerName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerStatsTarget<'a> {
    pub worker_name: &'a database::types::WorkerName,
    pub project_slug: &'a database::types::ProjectSlug,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnedWorkerStatsTarget {
    pub(crate) worker_name: database::types::WorkerName,
    pub(crate) project_slug: database::types::ProjectSlug,
}

impl OwnedWorkerStatsTarget {
    #[must_use]
    pub(crate) const fn as_target(&self) -> WorkerStatsTarget<'_> {
        WorkerStatsTarget { worker_name: &self.worker_name, project_slug: &self.project_slug }
    }
}

struct Instruments {
    nar_upload_duration: opentelemetry::metrics::Histogram<f64>,
    nar_upload_throughput: opentelemetry::metrics::Histogram<f64>,
    jobs_completed: opentelemetry::metrics::Counter<u64>,
    jobs_out_of_memory: opentelemetry::metrics::Counter<u64>,
    job_queue_wait: opentelemetry::metrics::Histogram<f64>,
    job_run_duration: opentelemetry::metrics::Histogram<f64>,
    github_webhooks: opentelemetry::metrics::Counter<u64>,
    github_webhooks_recovered: opentelemetry::metrics::Counter<u64>,
    github_check_run_failures: opentelemetry::metrics::Counter<u64>,
    worker_nix_builds: opentelemetry::metrics::Counter<u64>,
    worker_eval_cache: opentelemetry::metrics::Counter<u64>,
    worker_phase_duration: opentelemetry::metrics::Histogram<f64>,
    worker_log_bytes_lost: opentelemetry::metrics::Counter<u64>,
    job_peak_memory: opentelemetry::metrics::Histogram<f64>,
    job_cpu_time: opentelemetry::metrics::Histogram<f64>,
    job_cpu_cores: opentelemetry::metrics::Histogram<f64>,
    sentinel_sweeps: opentelemetry::metrics::Counter<u64>,
    sentinel_probe_failures: opentelemetry::metrics::Counter<u64>,
    sentinel_budget_refusals: opentelemetry::metrics::Counter<u64>,
    sentinel_github_writes: opentelemetry::metrics::Counter<u64>,
}

fn instruments() -> &'static Instruments {
    static INSTRUMENTS: std::sync::OnceLock<Instruments> = std::sync::OnceLock::new();
    INSTRUMENTS.get_or_init(|| {
        let meter = opentelemetry::global::meter(crate::SERVICE_NAME);
        let nar_upload_duration = meter
            .f64_histogram(NAR_UPLOAD_DURATION)
            .with_description("Elapsed time per phase of a successful NAR upload")
            .with_unit("s")
            .with_boundaries(vec![
                0.0001, 0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 7.5, 10.0,
                15.0, 30.0, 60.0, 120.0, 300.0, 600.0,
            ])
            .build();
        let nar_upload_throughput = meter
            .f64_histogram(NAR_UPLOAD_THROUGHPUT)
            .with_description("Compressed bytes received per second of NAR transfer")
            .with_unit("By/s")
            .with_boundaries((16..=32).map(|power| 2.0_f64.powi(power)).collect())
            .build();
        let jobs_completed = meter
            .u64_counter(JOBS_COMPLETED)
            .with_description(
                "Jobs that reached a terminal state, by project, check, worker, and final state",
            )
            .with_unit("{job}")
            .build();
        let jobs_out_of_memory = meter
            .u64_counter(JOBS_OUT_OF_MEMORY)
            .with_description("Job attempts whose Nix daemon the kernel killed for its memory")
            .with_unit("{job}")
            .build();
        let job_queue_wait = meter
            .f64_histogram(JOB_QUEUE_WAIT)
            .with_description("Time a job spent queued before being leased by a worker")
            .with_unit("s")
            .with_boundaries(QUEUE_WAIT_BUCKETS.to_vec())
            .build();
        let job_run_duration = meter
            .f64_histogram(JOB_RUN_DURATION)
            .with_description("Time a job spent running from start to finish")
            .with_unit("s")
            .with_boundaries(JOB_RUN_DURATION_BUCKETS.to_vec())
            .build();
        let github_webhooks = meter
            .u64_counter(GITHUB_WEBHOOKS)
            .with_description("GitHub webhook deliveries processed, by result and project")
            .with_unit("{delivery}")
            .build();
        let github_webhooks_recovered = meter
            .u64_counter(GITHUB_WEBHOOKS_RECOVERED)
            .with_description(
                "Missed GitHub webhook deliveries recovered from GitHub, by result and project",
            )
            .with_unit("{delivery}")
            .build();
        let github_check_run_failures = meter
            .u64_counter(GITHUB_CHECK_RUN_FAILURES)
            .with_description(
                "GitHub Check Run report attempts that failed, by project, check, and stage",
            )
            .with_unit("{failure}")
            .build();
        let worker_nix_builds = meter
            .u64_counter(WORKER_NIX_BUILDS)
            .with_description(
                "Nix builds completed on workers, split by built vs served from cache",
            )
            .with_unit("{build}")
            .build();
        let worker_eval_cache = meter
            .u64_counter(WORKER_EVAL_CACHE)
            .with_description("Nix derivations evaluated on workers, by eval cache status")
            .with_unit("{derivation}")
            .build();
        let worker_phase_duration = meter
            .f64_histogram(WORKER_PHASE_DURATION)
            .with_description("Duration of worker execution phases (checkout, eval, build, upload)")
            .with_unit("s")
            .with_boundaries(WORKER_PHASE_DURATION_BUCKETS.to_vec())
            .build();
        let worker_log_bytes_lost = meter
            .u64_counter(WORKER_LOG_BYTES_LOST)
            .with_description("Job log bytes dropped on workers before reaching the server")
            .with_unit("By")
            .build();
        let job_peak_memory = meter
            .f64_histogram(JOB_PEAK_MEMORY)
            .with_description(
                "Measured peak memory per job attempt, by project, job kind, arch, and worker",
            )
            .with_unit("MiBy")
            .with_boundaries(JOB_PEAK_MEMORY_BUCKETS.to_vec())
            .build();
        let job_cpu_time = meter
            .f64_histogram(JOB_CPU_TIME)
            .with_description(
                "Measured CPU time per job attempt, by project, job kind, arch, and worker",
            )
            .with_unit("s")
            .with_boundaries(JOB_CPU_TIME_BUCKETS.to_vec())
            .build();
        let job_cpu_cores = meter
            .f64_histogram(JOB_CPU_CORES)
            .with_description(
                "Measured average CPU cores used per job attempt, by project, job kind, arch, \
                 and worker",
            )
            .with_unit("{core}")
            .with_boundaries(JOB_CPU_CORES_BUCKETS.to_vec())
            .build();
        let sentinel_sweeps = meter
            .u64_counter(SENTINEL_SWEEPS)
            .with_unit("{sweep}")
            .with_description("Sentinel sweeps, by what started them and how they ended")
            .build();
        let sentinel_probe_failures = meter
            .u64_counter(SENTINEL_PROBE_FAILURES)
            .with_unit("{probe}")
            .with_description("Probes that failed in a Sentinel sweep")
            .build();
        let sentinel_budget_refusals = meter
            .u64_counter(SENTINEL_BUDGET_REFUSALS)
            .with_unit("{suggestion}")
            .with_description(
                "Suggestions that a Sentinel sweep held back, by the budget that was spent",
            )
            .build();
        let sentinel_github_writes = meter
            .u64_counter(SENTINEL_GITHUB_WRITES)
            .with_unit("{write}")
            .with_description(
                "Suggestions that a person filed and Sentinel delivered to GitHub, by kind and \
                 result",
            )
            .build();
        Instruments {
            nar_upload_duration,
            nar_upload_throughput,
            jobs_completed,
            jobs_out_of_memory,
            job_queue_wait,
            job_run_duration,
            github_webhooks,
            github_webhooks_recovered,
            github_check_run_failures,
            worker_nix_builds,
            worker_eval_cache,
            worker_phase_duration,
            worker_log_bytes_lost,
            job_peak_memory,
            job_cpu_time,
            job_cpu_cores,
            sentinel_sweeps,
            sentinel_probe_failures,
            sentinel_budget_refusals,
            sentinel_github_writes,
        }
    })
}

pub fn record_sentinel_sweep(
    trigger: crate::sentinel::Trigger,
    outcome: &Result<crate::sentinel::SweepSummary, crate::sentinel::SweepError>,
) {
    let trigger = match trigger {
        crate::sentinel::Trigger::Schedule => "schedule",
        crate::sentinel::Trigger::Person => "person",
    };
    let result = match outcome {
        Ok(_) => "finished",
        Err(crate::sentinel::SweepError::Paused) => "paused",
        Err(crate::sentinel::SweepError::AlreadyRunning) => "already_running",
        Err(crate::sentinel::SweepError::TimedOut) => "timed_out",
        Err(crate::sentinel::SweepError::Database(_) | crate::sentinel::SweepError::Ledger(_)) => {
            "failed"
        },
    };
    let metrics = instruments();
    metrics.sentinel_sweeps.add(
        1,
        &[
            opentelemetry::KeyValue::new(ATTR_SENTINEL_TRIGGER, trigger),
            opentelemetry::KeyValue::new(ATTR_SENTINEL_RESULT, result),
        ],
    );
    let Ok(summary) = outcome else {
        return;
    };
    metrics.sentinel_probe_failures.add(u64::from(summary.probe_failures), &[]);
    for (budget, refused) in &summary.refusals {
        metrics.sentinel_budget_refusals.add(
            u64::from(*refused),
            &[opentelemetry::KeyValue::new(ATTR_SENTINEL_BUDGET, *budget)],
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SentinelWriteResult {
    Written,
    Refused,
}

pub(crate) fn record_sentinel_github_write(
    kind: sentinel::triage::SuggestionKind,
    result: SentinelWriteResult,
) {
    let write = match kind {
        sentinel::triage::SuggestionKind::Open => "open",
        sentinel::triage::SuggestionKind::Comment => "comment",
        sentinel::triage::SuggestionKind::Reopen => "reopen",
        sentinel::triage::SuggestionKind::Quiet => "quiet",
    };
    let result = match result {
        SentinelWriteResult::Written => "written",
        SentinelWriteResult::Refused => "refused",
    };
    instruments().sentinel_github_writes.add(
        1,
        &[
            opentelemetry::KeyValue::new(ATTR_SENTINEL_WRITE, write),
            opentelemetry::KeyValue::new(ATTR_SENTINEL_RESULT, result),
        ],
    );
}

#[must_use]
fn duration_seconds(start: time::OffsetDateTime, end: time::OffsetDateTime) -> f64 {
    let raw = (end - start).as_seconds_f64();
    assert!(raw.is_finite(), "timestamp delta must be finite");
    if raw < 0.0 {
        tracing::warn!(
            %start,
            %end,
            delta_seconds = raw,
            "clamped negative metric duration to zero"
        );
        return 0.0;
    }
    raw
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnedWorkerExecution {
    pub(crate) worker_name: database::types::WorkerName,
    pub(crate) started_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TerminalJobEvent {
    pub(crate) project_slug: database::types::ProjectSlug,
    pub(crate) check_name: database::types::JobName,
    pub(crate) state: database::types::TerminalJobState,
    pub(crate) failure_cause: Option<database::types::FailureCause>,
    pub(crate) retried: Option<database::types::RetryKind>,
    pub(crate) execution: Option<OwnedWorkerExecution>,
    pub(crate) finished_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TerminalJobLookup {
    pub(crate) check_name: database::types::JobName,
    pub(crate) state: database::types::TerminalJobState,
    pub(crate) failure_cause: Option<database::types::FailureCause>,
    pub(crate) retried: Option<database::types::RetryKind>,
    pub(crate) worker: Option<database::queries::ci_runs::TerminatedJobWorker>,
    pub(crate) finished_at: time::OffsetDateTime,
}

pub(crate) fn record_terminal_events(events: &[TerminalJobEvent]) {
    for event in events {
        let execution = event.execution.as_ref().map(|exec| WorkerExecution {
            worker_name: &exec.worker_name,
            started_at: exec.started_at,
        });
        record_job_terminal(TerminalJob {
            project_slug: &event.project_slug,
            check_name: &event.check_name,
            state: event.state,
            failure_cause: event.failure_cause,
            retried: event.retried,
            execution,
            finished_at: event.finished_at,
        });
    }
}

fn collect_worker_ids(
    items: impl Iterator<Item = Option<database::types::WorkerId>>,
) -> std::collections::BTreeSet<database::types::WorkerId> {
    items.flatten().collect()
}

async fn resolve_worker_names(
    connection: &mut database::ReadConnection<'_>,
    worker_ids: &std::collections::BTreeSet<database::types::WorkerId>,
) -> Result<database::queries::metrics::WorkerNameById, database::Error> {
    if worker_ids.is_empty() {
        return Ok(database::queries::metrics::WorkerNameById::new());
    }
    let ids: Vec<database::types::WorkerId> = worker_ids.iter().copied().collect();
    let worker_names =
        database::queries::metrics::get_worker_names_by_ids(connection, &ids).await?;
    assert_eq!(worker_names.len(), worker_ids.len(), "every job worker_id must exist in workers");
    assert!(
        worker_ids.iter().all(|id| worker_names.contains_key(id)),
        "resolved worker_names must contain every requested worker_id",
    );
    Ok(worker_names)
}

fn resolve_execution(
    worker: Option<database::queries::ci_runs::TerminatedJobWorker>,
    worker_names: &database::queries::metrics::WorkerNameById,
) -> Option<OwnedWorkerExecution> {
    worker.map(|assigned| {
        let Some(worker_name) = worker_names.get(&assigned.worker_id) else {
            unreachable!("job worker_id {} references an existing worker row", *assigned.worker_id);
        };
        OwnedWorkerExecution { worker_name: worker_name.clone(), started_at: assigned.started_at }
    })
}

fn build_terminal_events<'a>(
    items: impl ExactSizeIterator<Item = (&'a database::types::ProjectSlug, &'a TerminalJobLookup)>,
    worker_names: &database::queries::metrics::WorkerNameById,
) -> Vec<TerminalJobEvent> {
    let expected_count = items.len();
    let events: Vec<TerminalJobEvent> = items
        .map(|(project_slug, job)| TerminalJobEvent {
            project_slug: project_slug.clone(),
            check_name: job.check_name.clone(),
            state: job.state,
            failure_cause: job.failure_cause,
            retried: job.retried,
            execution: resolve_execution(job.worker, worker_names),
            finished_at: job.finished_at,
        })
        .collect();
    assert_eq!(events.len(), expected_count);
    events
}

pub(crate) async fn resolve_project_terminal_events(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    jobs: &[TerminalJobLookup],
) -> Result<Vec<TerminalJobEvent>, database::Error> {
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    let project_slug = database::queries::metrics::get_project_slug(connection, project_id).await?;
    let worker_ids = collect_worker_ids(jobs.iter().map(|job| job.worker.map(|w| w.worker_id)));
    let worker_names = resolve_worker_names(connection, &worker_ids).await?;
    Ok(build_terminal_events(jobs.iter().map(|job| (&project_slug, job)), &worker_names))
}

pub(crate) async fn resolve_completed_job_metrics(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    worker_id: database::types::WorkerId,
    jobs: &[TerminalJobLookup],
) -> Result<(Vec<TerminalJobEvent>, OwnedWorkerStatsTarget), database::Error> {
    assert!(!jobs.is_empty(), "completed job must include the primary job lookup");
    let project_slug = database::queries::metrics::get_project_slug(connection, project_id).await?;
    let worker_ids = collect_worker_ids(
        std::iter::once(Some(worker_id))
            .chain(jobs.iter().map(|job| job.worker.map(|w| w.worker_id))),
    );
    let worker_names = resolve_worker_names(connection, &worker_ids).await?;
    let Some(worker_name) = worker_names.get(&worker_id).cloned() else {
        unreachable!("worker_id {} was included in worker_ids query", *worker_id);
    };
    let events = build_terminal_events(jobs.iter().map(|job| (&project_slug, job)), &worker_names);
    let worker_target = OwnedWorkerStatsTarget { worker_name, project_slug };
    Ok((events, worker_target))
}

pub(crate) async fn resolve_run_terminal_events(
    connection: &mut database::WriteConnection<'_>,
    jobs: &[(database::types::RunId, TerminalJobLookup)],
) -> Result<Vec<TerminalJobEvent>, database::Error> {
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    let run_ids: Vec<database::types::RunId> = jobs
        .iter()
        .map(|(run_id, _)| *run_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let project_slugs: database::queries::metrics::ProjectSlugByRun =
        database::queries::metrics::get_project_slugs_by_run_ids(connection, &run_ids).await?;
    assert_eq!(project_slugs.len(), run_ids.len(), "every job run_id must resolve to a project");
    let worker_ids =
        collect_worker_ids(jobs.iter().map(|(_, job)| job.worker.map(|w| w.worker_id)));
    let worker_names = resolve_worker_names(connection, &worker_ids).await?;
    Ok(build_terminal_events(
        jobs.iter().map(|(run_id, job)| {
            let Some(project_slug) = project_slugs.get(run_id) else {
                unreachable!(
                    "terminated job run_id {} references an existing run and project",
                    **run_id
                );
            };
            (project_slug, job)
        }),
        &worker_names,
    ))
}

pub(crate) async fn resolve_terminated_events(
    connection: &mut database::WriteConnection<'_>,
    terminated: &[database::queries::ci_runs::TerminatedJobRef],
) -> Result<Vec<TerminalJobEvent>, database::Error> {
    let lookups: Vec<(database::types::RunId, TerminalJobLookup)> = terminated
        .iter()
        .map(|job| {
            (
                job.run_id,
                TerminalJobLookup {
                    check_name: job.job_name.clone(),
                    state: job.state,
                    failure_cause: job.failure_cause,
                    retried: None,
                    worker: job.worker,
                    finished_at: job.finished_at,
                },
            )
        })
        .collect();
    resolve_run_terminal_events(connection, &lookups).await
}

pub(crate) async fn resolve_retried_events(
    connection: &mut database::WriteConnection<'_>,
    retried: &[database::queries::retries::RetriedAttempt],
) -> Result<Vec<TerminalJobEvent>, database::Error> {
    let lookups: Vec<(database::types::RunId, TerminalJobLookup)> = retried
        .iter()
        .map(|attempt| {
            (
                attempt.run_id,
                TerminalJobLookup {
                    check_name: attempt.job_name.clone(),
                    state: attempt.state,
                    failure_cause: Some(attempt.cause),
                    retried: Some(attempt.kind),
                    worker: Some(database::queries::ci_runs::TerminatedJobWorker {
                        worker_id: attempt.worker_id,
                        started_at: None,
                    }),
                    finished_at: attempt.retried_at,
                },
            )
        })
        .collect();
    resolve_run_terminal_events(connection, &lookups).await
}

pub fn record_nar_upload(
    bytes: u64,
    transfer: std::time::Duration,
    receive: std::time::Duration,
    backpressure: std::time::Duration,
    writer: &crate::nix_cache::NarTimings,
) {
    assert!(bytes > 0);
    assert!(bytes <= crate::nix_cache::CACHE_NAR_BYTES_MAX);
    let metrics = instruments();
    for (phase, duration) in [
        ("transfer", transfer),
        ("receive", receive),
        ("backpressure", backpressure),
        ("storage", writer.storage),
        ("verify", writer.verification),
    ] {
        metrics.nar_upload_duration.record(
            duration.as_secs_f64(),
            &[opentelemetry::KeyValue::new(ATTR_UPLOAD_PHASE, phase)],
        );
    }
    if !transfer.is_zero() {
        #[expect(
            clippy::as_conversions,
            clippy::cast_precision_loss,
            reason = "compressed uploads are limited to 4 GiB, exactly representable in f64"
        )]
        let rate = bytes as f64 / transfer.as_secs_f64();
        metrics.nar_upload_throughput.record(rate, &[]);
    }
}

pub fn record_job_queue_wait(wait: JobQueueWait<'_>) {
    let seconds = duration_seconds(wait.queued_at, wait.leased_at);
    let attributes = [
        opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, wait.project_slug.as_str().to_owned()),
        opentelemetry::KeyValue::new(ATTR_CHECK_NAME, wait.check_name.as_str().to_owned()),
        opentelemetry::KeyValue::new(ATTR_WORKER_NAME, wait.worker_name.as_str().to_owned()),
    ];
    instruments().job_queue_wait.record(seconds, &attributes);
}

pub fn record_job_terminal(job: TerminalJob<'_>) {
    let mut attributes = Vec::with_capacity(6);
    attributes
        .push(opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, (**job.project_slug).to_owned()));
    attributes.push(opentelemetry::KeyValue::new(ATTR_CHECK_NAME, (**job.check_name).to_owned()));
    attributes.push(opentelemetry::KeyValue::new(ATTR_JOB_STATE, job.state.as_str()));
    let started_at = if let Some(execution) = job.execution {
        attributes.push(opentelemetry::KeyValue::new(
            ATTR_WORKER_NAME,
            (**execution.worker_name).to_owned(),
        ));
        execution.started_at
    } else {
        None
    };
    let metrics = instruments();
    if let Some(started_at) = started_at {
        let seconds = duration_seconds(started_at, job.finished_at);
        metrics.job_run_duration.record(seconds, &attributes);
    }
    if let Some(cause) = job.failure_cause {
        attributes.push(opentelemetry::KeyValue::new(ATTR_FAILURE_CAUSE, cause.as_str()));
    }
    if let Some(retried) = job.retried {
        attributes.push(opentelemetry::KeyValue::new(ATTR_JOB_RETRIED, retried.as_str()));
    }
    metrics.jobs_completed.add(1, &attributes);
}

pub fn record_job_out_of_memory(
    worker_name: &database::types::WorkerName,
    check_name: &database::types::JobName,
) {
    let attributes = [
        opentelemetry::KeyValue::new(ATTR_WORKER_NAME, worker_name.as_str().to_owned()),
        opentelemetry::KeyValue::new(ATTR_CHECK_NAME, check_name.as_str().to_owned()),
    ];
    instruments().jobs_out_of_memory.add(1, &attributes);
}

fn webhook_attributes(
    result: WebhookResult,
    project_slug: Option<&database::types::ProjectSlug>,
) -> Vec<opentelemetry::KeyValue> {
    let mut attributes = Vec::with_capacity(2);
    attributes.push(opentelemetry::KeyValue::new(ATTR_WEBHOOK_RESULT, result.as_str()));
    if let Some(project_slug) = project_slug {
        attributes.push(opentelemetry::KeyValue::new(
            ATTR_PROJECT_SLUG,
            project_slug.as_str().to_owned(),
        ));
    }
    attributes
}

pub fn record_webhook_delivery(
    result: WebhookResult,
    project_slug: Option<&database::types::ProjectSlug>,
) {
    instruments().github_webhooks.add(1, &webhook_attributes(result, project_slug));
}

pub fn record_webhook_recovery(
    result: WebhookResult,
    project_slug: Option<&database::types::ProjectSlug>,
) {
    instruments().github_webhooks_recovered.add(1, &webhook_attributes(result, project_slug));
}

pub fn record_check_run_failure(
    target: Option<CheckRunTarget<'_>>,
    stage: crate::github::CheckRunStage,
) {
    let mut attributes = Vec::with_capacity(3);
    attributes.push(opentelemetry::KeyValue::new(ATTR_CHECK_RUN_STAGE, stage.as_str()));
    if let Some(target) = target {
        attributes.push(opentelemetry::KeyValue::new(
            ATTR_PROJECT_SLUG,
            target.project_slug.as_str().to_owned(),
        ));
        attributes.push(opentelemetry::KeyValue::new(
            ATTR_CHECK_NAME,
            target.check_name.as_str().to_owned(),
        ));
    }
    instruments().github_check_run_failures.add(1, &attributes);
}

pub fn record_worker_job_stats(target: WorkerStatsTarget<'_>, stats: &WorkerJobStats) {
    if stats.is_empty() {
        return;
    }
    let metrics = instruments();
    let worker_name = (**target.worker_name).to_owned();
    let project_slug = (**target.project_slug).to_owned();

    if let Some(builds) = stats.nix_builds {
        assert!(
            u64::from(builds.built()) + u64::from(builds.cached())
                <= u64::from(WORKER_NIX_BUILDS_MAX),
            "validated NixBuildCounts must stay within WORKER_NIX_BUILDS_MAX",
        );
        for (result, count) in
            [(NixBuildResult::Built, builds.built()), (NixBuildResult::Cached, builds.cached())]
        {
            if count > 0 {
                let attributes = [
                    opentelemetry::KeyValue::new(ATTR_WORKER_NAME, worker_name.clone()),
                    opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug.clone()),
                    opentelemetry::KeyValue::new(ATTR_NIX_BUILD_RESULT, result.as_str()),
                ];
                metrics.worker_nix_builds.add(u64::from(count), &attributes);
            }
        }
    }

    if let Some(eval_cache) = stats.eval_cache_status {
        assert!(
            u64::from(eval_cache.local())
                + u64::from(eval_cache.cached())
                + u64::from(eval_cache.not_built())
                + u64::from(eval_cache.unknown())
                <= u64::from(WORKER_EVAL_DERIVATIONS_MAX),
            "validated EvalCacheStatusCounts must stay within WORKER_EVAL_DERIVATIONS_MAX",
        );
        for (status, count) in [
            (EvalCacheStatus::Local, eval_cache.local()),
            (EvalCacheStatus::Cached, eval_cache.cached()),
            (EvalCacheStatus::NotBuilt, eval_cache.not_built()),
            (EvalCacheStatus::Unknown, eval_cache.unknown()),
        ] {
            if count > 0 {
                let attributes = [
                    opentelemetry::KeyValue::new(ATTR_WORKER_NAME, worker_name.clone()),
                    opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug.clone()),
                    opentelemetry::KeyValue::new(ATTR_EVAL_CACHE_STATUS, status.as_str()),
                ];
                metrics.worker_eval_cache.add(u64::from(count), &attributes);
            }
        }
    }

    for (phase, duration) in [
        (WorkerPhase::Checkout, stats.checkout_duration),
        (WorkerPhase::Eval, stats.eval_duration),
        (WorkerPhase::Build, stats.build_duration),
        (WorkerPhase::Upload, stats.upload_duration),
    ] {
        if let Some(duration) = duration {
            assert!(
                duration.as_duration() <= WORKER_PHASE_DURATION_MAX,
                "validated PhaseDuration must stay within WORKER_PHASE_DURATION_MAX",
            );
            let seconds = duration.as_duration().as_secs_f64();
            assert!(seconds.is_finite(), "phase duration must be finite");
            assert!(seconds >= 0.0, "phase duration must be non-negative");
            let attributes = [
                opentelemetry::KeyValue::new(ATTR_WORKER_NAME, worker_name.clone()),
                opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug.clone()),
                opentelemetry::KeyValue::new(ATTR_WORKER_PHASE, phase.as_str()),
            ];
            metrics.worker_phase_duration.record(seconds, &attributes);
        }
    }

    if let Some(bytes_lost) = stats.log_bytes_lost {
        assert!(
            bytes_lost.get() <= WORKER_LOG_BYTES_LOST_MAX,
            "validated LogBytesLost must stay within WORKER_LOG_BYTES_LOST_MAX",
        );
        if bytes_lost.get() > 0 {
            let attributes = [
                opentelemetry::KeyValue::new(ATTR_WORKER_NAME, worker_name),
                opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug),
            ];
            metrics.worker_log_bytes_lost.add(bytes_lost.get(), &attributes);
        }
    }
}

pub fn record_job_resource_usage(
    target: JobResourceMetricTarget<'_>,
    usage: &database::queries::job_resources::JobResourceUsage,
) {
    if usage.peak_memory_mib().is_none()
        && usage.cpu_time_ms().is_none()
        && usage.cpu_cores_millicores().is_none()
    {
        return;
    }
    let attributes = [
        opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, (**target.project_slug).to_owned()),
        opentelemetry::KeyValue::new(ATTR_JOB_KIND, target.job_kind.as_str()),
        opentelemetry::KeyValue::new(ATTR_WORKER_ARCH, target.required_arch.as_str()),
        opentelemetry::KeyValue::new(ATTR_WORKER_NAME, (**target.worker_name).to_owned()),
    ];
    let metrics = instruments();
    if let Some(peak_mib) = usage.peak_memory_mib() {
        let value = f64::from(*peak_mib);
        assert!(value.is_finite() && value > 0.0);
        metrics.job_peak_memory.record(value, &attributes);
    }
    if let Some(cpu_ms) = usage.cpu_time_ms() {
        #[expect(
            clippy::as_conversions,
            clippy::cast_precision_loss,
            reason = "cpu_time_ms is bounded by JOB_CPU_TIME_MS_MAX (< 2^33), exact in f64"
        )]
        let seconds = (*cpu_ms as f64) / 1000.0;
        assert!(seconds.is_finite() && seconds > 0.0);
        metrics.job_cpu_time.record(seconds, &attributes);
    }
    if let Some(cores_mc) = usage.cpu_cores_millicores() {
        let cores = f64::from(*cores_mc) / 1000.0;
        assert!(cores.is_finite() && cores > 0.0);
        metrics.job_cpu_cores.record(cores, &attributes);
    }
}

pub type JobGaugePoint =
    (database::types::ProjectSlug, database::types::JobName, database::types::JobState);

#[must_use]
pub fn job_gauge_points(
    counts: database::queries::metrics::JobCounts,
    shown: &std::collections::BTreeSet<JobGaugePoint>,
) -> std::collections::BTreeMap<JobGaugePoint, u64> {
    assert!(shown.len() <= SHOWN_JOBS_MAX);
    let database::queries::metrics::JobCounts { groups, more } = counts;
    let mut points: std::collections::BTreeMap<JobGaugePoint, u64> = if more {
        std::collections::BTreeMap::new()
    } else {
        shown.iter().map(|point| (point.clone(), 0)).collect()
    };
    for database::queries::metrics::JobStateCount { project_slug, job_name, state, jobs } in groups
    {
        points.insert((project_slug, job_name, state), jobs);
    }
    points
}

#[must_use]
pub fn job_gauge_held(
    points: &std::collections::BTreeMap<JobGaugePoint, u64>,
    shown: &std::collections::BTreeSet<JobGaugePoint>,
) -> std::collections::BTreeSet<JobGaugePoint> {
    assert!(shown.len() <= SHOWN_JOBS_MAX);
    let mut held: std::collections::BTreeSet<JobGaugePoint> = points
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(point, _)| point.clone())
        .take(SHOWN_JOBS_MAX)
        .collect();
    let remaining = SHOWN_JOBS_MAX.saturating_sub(held.len());
    if remaining > 0 {
        held.extend(
            shown.iter().filter(|point| !points.contains_key(*point)).take(remaining).cloned(),
        );
    }
    assert!(held.len() <= SHOWN_JOBS_MAX);
    held
}

#[must_use]
pub fn worker_gauge_points(
    counts: &[database::queries::metrics::WorkerStatusCount],
) -> std::collections::BTreeMap<database::types::WorkerStatus, u64> {
    assert!(counts.len() <= database::types::WorkerStatus::ALL.len());
    let mut points: std::collections::BTreeMap<database::types::WorkerStatus, u64> =
        database::types::WorkerStatus::ALL.iter().copied().map(|status| (status, 0)).collect();
    for &database::queries::metrics::WorkerStatusCount { status, workers } in counts {
        points.insert(status, workers);
    }
    assert_eq!(points.len(), database::types::WorkerStatus::ALL.len());
    points
}

#[must_use]
pub fn worker_blocked_ci_slots_points(
    workers: &[database::queries::metrics::WorkerBlockedCiSlots],
    shown: &std::collections::BTreeSet<database::types::WorkerName>,
) -> std::collections::BTreeMap<database::types::WorkerName, u64> {
    assert!(workers.len() <= usize::from(database::queries::metrics::COUNTED_WORKERS_MAX));
    let mut points: std::collections::BTreeMap<database::types::WorkerName, u64> =
        shown.iter().map(|name| (name.clone(), 0)).collect();
    for entry in workers {
        points.insert(entry.worker_name.clone(), entry.blocked_ci_slots);
    }
    points
}

pub type PullRequestGaugePoint = (
    database::types::ProjectSlug,
    database::queries::pull_requests::PullRequestAuthorLabel,
    database::types::PullRequestState,
);

#[must_use]
pub fn pull_request_gauge_points(
    counts: &[database::queries::pull_requests::PullRequestAuthorCount],
    shown: &std::collections::BTreeSet<PullRequestGaugePoint>,
) -> std::collections::BTreeMap<PullRequestGaugePoint, u64> {
    assert!(shown.len() <= SHOWN_PULL_REQUESTS_MAX);
    assert!(counts.len() <= SHOWN_PULL_REQUESTS_MAX);
    let mut points: std::collections::BTreeMap<PullRequestGaugePoint, u64> =
        shown.iter().map(|point| (point.clone(), 0)).collect();
    for entry in counts {
        points.insert(
            (entry.project_slug.clone(), entry.author.clone(), entry.state),
            entry.pull_requests,
        );
    }
    assert!(points.len() <= shown.len() + counts.len());
    points
}

pub type RunGaugePoint = (database::types::ProjectSlug, database::types::RunState);

#[must_use]
pub fn run_gauge_points(
    counts: &[database::queries::metrics::RunStateCount],
    shown: &std::collections::BTreeSet<RunGaugePoint>,
) -> std::collections::BTreeMap<RunGaugePoint, u64> {
    let groups_max = usize::from(database::queries::metrics::COUNTED_RUN_GROUPS_MAX.get());
    assert!(counts.len() <= groups_max);
    assert!(shown.len() <= groups_max);
    let mut points: std::collections::BTreeMap<RunGaugePoint, u64> =
        shown.iter().map(|point| (point.clone(), 0)).collect();
    for entry in counts {
        assert!(!entry.state.is_terminal());
        let runs = u64::try_from(entry.runs).unwrap_or_else(|_| unreachable!("{}", entry.runs));
        points.insert((entry.project_slug.clone(), entry.state), runs);
    }
    points
}

pub struct DomainGauges {
    jobs: opentelemetry::metrics::Gauge<u64>,
    runs: opentelemetry::metrics::Gauge<u64>,
    leases_overdue: opentelemetry::metrics::Gauge<u64>,
    workers: opentelemetry::metrics::Gauge<u64>,
    worker_ci_slots_blocked: opentelemetry::metrics::Gauge<u64>,
    pull_requests: opentelemetry::metrics::Gauge<u64>,
    sentinel_findings: opentelemetry::metrics::Gauge<u64>,
    sentinel_suggestions_waiting: opentelemetry::metrics::Gauge<u64>,
    sentinel_suggestions_last_day: opentelemetry::metrics::Gauge<u64>,
    sentinel_paused: opentelemetry::metrics::Gauge<u64>,
    sentinel_outcomes: opentelemetry::metrics::Gauge<u64>,
    sentinel_precision: opentelemetry::metrics::Gauge<f64>,
    sentinel_time_to_action: opentelemetry::metrics::Gauge<f64>,
    sentinel_fixes: opentelemetry::metrics::Gauge<u64>,
    headroom_state:
        std::sync::Arc<std::sync::Mutex<Vec<database::queries::metrics::WorkerHeadroomMetric>>>,
    _headroom_cores_free: opentelemetry::metrics::ObservableGauge<f64>,
    _headroom_memory_available: opentelemetry::metrics::ObservableGauge<u64>,
    _headroom_disk_free: opentelemetry::metrics::ObservableGauge<u64>,
    _headroom_owner_active: opentelemetry::metrics::ObservableGauge<u64>,
    _headroom_age: opentelemetry::metrics::ObservableGauge<u64>,
    shown_jobs: std::collections::BTreeSet<JobGaugePoint>,
    shown_runs: std::collections::BTreeSet<RunGaugePoint>,
    shown_workers: std::collections::BTreeSet<database::types::WorkerName>,
    shown_pull_requests: std::collections::BTreeSet<PullRequestGaugePoint>,
}

impl Drop for DomainGauges {
    fn drop(&mut self) {
        self.headroom_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }
}

impl Default for DomainGauges {
    fn default() -> Self {
        Self::new()
    }
}

impl DomainGauges {
    #[must_use]
    pub fn new() -> Self {
        let meter = opentelemetry::global::meter(crate::SERVICE_NAME);
        let jobs = meter
            .u64_gauge(JOBS)
            .with_unit("{job}")
            .with_description(
                "Jobs currently stored in the database, by project, check, and state, \
                 from the leader alone",
            )
            .build();
        let runs = meter
            .u64_gauge(RUNS)
            .with_unit("{run}")
            .with_description(
                "Runs that have not finished, by project and state, from the leader alone",
            )
            .build();
        let leases_overdue = meter
            .u64_gauge(JOBS_LEASES_OVERDUE)
            .with_unit("{job}")
            .with_description(
                "Jobs whose active lease is more than a minute past its expiry, \
                 from the leader alone",
            )
            .build();
        let workers = meter
            .u64_gauge(WORKERS)
            .with_unit("{worker}")
            .with_description(
                "Workers currently registered in the database, by status, from the leader alone",
            )
            .build();
        let worker_ci_slots_blocked = meter
            .u64_gauge(WORKER_CI_SLOTS_BLOCKED)
            .with_unit("{slot}")
            .with_description(
                "CI slots currently held by a running batch job on each worker, \
                 from the leader alone",
            )
            .build();
        let pull_requests = meter
            .u64_gauge(GITHUB_PULL_REQUESTS)
            .with_unit("{pull_request}")
            .with_description(
                "GitHub pull requests per project, author (top 8 plus other), and state, \
                 from the leader alone",
            )
            .build();
        let sentinel_findings = meter
            .u64_gauge(SENTINEL_FINDINGS)
            .with_unit("{finding}")
            .with_description("Sentinel findings, by state, from the leader alone")
            .build();
        let sentinel_suggestions_waiting = meter
            .u64_gauge(SENTINEL_SUGGESTIONS_WAITING)
            .with_unit("{suggestion}")
            .with_description("Sentinel suggestions that wait for a person, from the leader alone")
            .build();
        let sentinel_suggestions_last_day = meter
            .u64_gauge(SENTINEL_SUGGESTIONS_LAST_DAY)
            .with_unit("{suggestion}")
            .with_description(
                "Sentinel suggestions made in the last 24 hours and not withdrawn, which the daily \
                 budget counts, from the leader alone",
            )
            .build();
        let sentinel_paused = meter
            .u64_gauge(SENTINEL_PAUSED)
            .with_unit("{state}")
            .with_description("Whether Sentinel is paused (1) or not (0), from the leader alone")
            .build();
        let sentinel_outcomes = meter
            .u64_gauge(SENTINEL_OUTCOMES)
            .with_unit("{finding}")
            .with_description(
                "Findings that Sentinel raised in the last 28 days, by what people did with them, \
                 from the leader alone",
            )
            .build();
        let sentinel_precision = meter
            .f64_gauge(SENTINEL_PRECISION)
            .with_unit("1")
            .with_description(
                "Share of the decided findings of the last 28 days that someone acted on, from \
                 the leader alone",
            )
            .build();
        let sentinel_time_to_action = meter
            .f64_gauge(SENTINEL_TIME_TO_ACTION)
            .with_unit("s")
            .with_description(
                "Median time from raising a finding to acting on it in the last 28 days, from \
                 the leader alone",
            )
            .build();
        let sentinel_fixes = meter
            .u64_gauge(SENTINEL_FIXES)
            .with_unit("{fix}")
            .with_description(
                "Fixes of the last 28 days, by what happened to their signal, from the leader \
                 alone",
            )
            .build();
        let headroom_state: std::sync::Arc<
            std::sync::Mutex<Vec<database::queries::metrics::WorkerHeadroomMetric>>,
        > = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let cores_state = std::sync::Arc::clone(&headroom_state);
        let headroom_cores_free = meter
            .f64_observable_gauge(WORKER_HEADROOM_CORES_FREE)
            .with_unit("{core}")
            .with_description(
                "Fresh live CPU cores free per worker (omitted when stale or unknown)",
            )
            .with_callback(move |observer| {
                let guard = cores_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                for entry in guard.iter() {
                    if let database::queries::ci_workers::LiveWorkerHeadroom::Fresh {
                        headroom, ..
                    } = entry.live
                        && let Some(cores_mc) = headroom.cores_free_millicores()
                    {
                        observer.observe(
                            f64::from(*cores_mc) / 1000.0,
                            &[opentelemetry::KeyValue::new(
                                ATTR_WORKER_NAME,
                                (*entry.worker_name).to_owned(),
                            )],
                        );
                    }
                }
            })
            .build();
        let mem_state = std::sync::Arc::clone(&headroom_state);
        let headroom_memory_available = meter
            .u64_observable_gauge(WORKER_HEADROOM_MEMORY_AVAILABLE)
            .with_unit("MiBy")
            .with_description(
                "Fresh live memory available per worker in MiB (omitted when stale or unknown)",
            )
            .with_callback(move |observer| {
                let guard = mem_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                for entry in guard.iter() {
                    if let database::queries::ci_workers::LiveWorkerHeadroom::Fresh {
                        headroom, ..
                    } = entry.live
                        && let Some(mem_mib) = headroom.memory_available_mib()
                        && let Ok(value) = u64::try_from(*mem_mib)
                    {
                        observer.observe(
                            value,
                            &[opentelemetry::KeyValue::new(
                                ATTR_WORKER_NAME,
                                (*entry.worker_name).to_owned(),
                            )],
                        );
                    }
                }
            })
            .build();
        let disk_state = std::sync::Arc::clone(&headroom_state);
        let headroom_disk_free = meter
            .u64_observable_gauge(WORKER_HEADROOM_DISK_FREE)
            .with_unit("MiBy")
            .with_description(
                "Fresh live free disk space per worker and mount in MiB \
                 (omitted when stale or unknown)",
            )
            .with_callback(move |observer| {
                let guard = disk_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                for entry in guard.iter() {
                    if let database::queries::ci_workers::LiveWorkerHeadroom::Fresh {
                        headroom,
                        ..
                    } = entry.live
                    {
                        if let Some(root) = headroom.root_disk_free_mib()
                            && let Ok(value) = u64::try_from(*root)
                        {
                            observer.observe(
                                value,
                                &[
                                    opentelemetry::KeyValue::new(
                                        ATTR_WORKER_NAME,
                                        (*entry.worker_name).to_owned(),
                                    ),
                                    opentelemetry::KeyValue::new(ATTR_DISK_MOUNT, "root"),
                                ],
                            );
                        }
                        if let Some(nix_store) = headroom.nix_store_disk_free_mib()
                            && let Ok(value) = u64::try_from(*nix_store)
                        {
                            observer.observe(
                                value,
                                &[
                                    opentelemetry::KeyValue::new(
                                        ATTR_WORKER_NAME,
                                        (*entry.worker_name).to_owned(),
                                    ),
                                    opentelemetry::KeyValue::new(ATTR_DISK_MOUNT, "nix_store"),
                                ],
                            );
                        }
                    }
                }
            })
            .build();
        let owner_state = std::sync::Arc::clone(&headroom_state);
        let headroom_owner_active = meter
            .u64_observable_gauge(WORKER_HEADROOM_OWNER_ACTIVE)
            .with_unit("{state}")
            .with_description(
                "Whether a worker's owner is active (1) or away (0) when headroom is fresh",
            )
            .with_callback(move |observer| {
                let guard = owner_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                for entry in guard.iter() {
                    if let database::queries::ci_workers::LiveWorkerHeadroom::Fresh {
                        headroom, ..
                    } = entry.live
                        && let Some(owner_active) = headroom.owner_active()
                    {
                        observer.observe(
                            u64::from(owner_active),
                            &[opentelemetry::KeyValue::new(
                                ATTR_WORKER_NAME,
                                (*entry.worker_name).to_owned(),
                            )],
                        );
                    }
                }
            })
            .build();
        let age_state = std::sync::Arc::clone(&headroom_state);
        let headroom_age = meter
            .u64_observable_gauge(WORKER_HEADROOM_AGE)
            .with_unit("s")
            .with_description("Seconds since each worker last reported live headroom")
            .with_callback(move |observer| {
                let guard = age_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                for entry in guard.iter() {
                    let age_seconds = match entry.live {
                        database::queries::ci_workers::LiveWorkerHeadroom::Unknown => continue,
                        database::queries::ci_workers::LiveWorkerHeadroom::Stale {
                            age_seconds,
                            ..
                        }
                        | database::queries::ci_workers::LiveWorkerHeadroom::Fresh {
                            age_seconds,
                            ..
                        } => age_seconds,
                    };
                    observer.observe(
                        age_seconds,
                        &[opentelemetry::KeyValue::new(
                            ATTR_WORKER_NAME,
                            (*entry.worker_name).to_owned(),
                        )],
                    );
                }
            })
            .build();
        Self {
            jobs,
            runs,
            leases_overdue,
            workers,
            worker_ci_slots_blocked,
            pull_requests,
            sentinel_findings,
            sentinel_suggestions_waiting,
            sentinel_suggestions_last_day,
            sentinel_paused,
            sentinel_outcomes,
            sentinel_precision,
            sentinel_time_to_action,
            sentinel_fixes,
            headroom_state,
            _headroom_cores_free: headroom_cores_free,
            _headroom_memory_available: headroom_memory_available,
            _headroom_disk_free: headroom_disk_free,
            _headroom_owner_active: headroom_owner_active,
            _headroom_age: headroom_age,
            shown_jobs: std::collections::BTreeSet::new(),
            shown_runs: std::collections::BTreeSet::new(),
            shown_workers: std::collections::BTreeSet::new(),
            shown_pull_requests: std::collections::BTreeSet::new(),
        }
    }

    fn record_scorecard(&self, scorecard: &sentinel::learn::Scorecard) {
        let sentinel::learn::Tallies { raised: _, acted, dismissed, ignored, undecided } =
            scorecard.total;
        for (outcome, count) in [
            ("acted", acted),
            ("dismissed", dismissed),
            ("ignored", ignored),
            ("undecided", undecided),
        ] {
            let attributes = [opentelemetry::KeyValue::new(ATTR_SENTINEL_OUTCOME, outcome)];
            self.sentinel_outcomes.record(u64::from(count), &attributes);
        }
        if let Some(precision) = scorecard.total.precision() {
            self.sentinel_precision.record(precision, &[]);
        }
        if let Some(minutes) = scorecard.minutes_to_action {
            self.sentinel_time_to_action.record(f64::from(minutes) * 60.0, &[]);
        }
        let sentinel::learn::Fixes { gone, reduced, unchanged, too_early, unknown } =
            scorecard.fixes;
        for (fix, count) in [
            ("gone", gone),
            ("reduced", reduced),
            ("unchanged", unchanged),
            ("too_early", too_early),
            ("unknown", unknown),
        ] {
            let attributes = [opentelemetry::KeyValue::new(ATTR_SENTINEL_FIX, fix)];
            self.sentinel_fixes.record(u64::from(count), &attributes);
        }
    }

    fn record_sentinel(
        &self,
        findings: &[database::queries::sentinel::FindingStateCount],
        status: &crate::sentinel::suggestions::Status,
    ) {
        for state in database::types::sentinel::SentinelFindingState::ALL.iter().copied() {
            let counted = findings.iter().find(|group| group.state == state);
            let count = counted.map_or(0, |group| {
                u64::try_from(group.count).unwrap_or_else(|_| unreachable!("{}", group.count))
            });
            self.sentinel_findings
                .record(count, &[opentelemetry::KeyValue::new(ATTR_SENTINEL_STATE, state.label())]);
        }
        self.sentinel_suggestions_waiting.record(u64::from(status.waiting), &[]);
        self.sentinel_suggestions_last_day.record(u64::from(status.suggested_last_day.all), &[]);
        self.sentinel_paused.record(u64::from(status.control.paused()), &[]);
    }

    pub fn record(
        &mut self,
        jobs: database::queries::metrics::JobCounts,
        runs: &[database::queries::metrics::RunStateCount],
        workers: &[database::queries::metrics::WorkerStatusCount],
        blocked_slots: &[database::queries::metrics::WorkerBlockedCiSlots],
        headroom: &[database::queries::metrics::WorkerHeadroomMetric],
        overdue_leases: database::queries::metrics::OverdueJobLeases,
        pull_requests: &[database::queries::pull_requests::PullRequestAuthorCount],
    ) {
        if jobs.more {
            tracing::warn!("more job state groups exist than the gauge counts");
        }
        let job_points = job_gauge_points(jobs, &self.shown_jobs);
        for ((project_slug, check_name, state), count) in &job_points {
            let attributes = [
                opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, (**project_slug).to_owned()),
                opentelemetry::KeyValue::new(ATTR_CHECK_NAME, (**check_name).to_owned()),
                opentelemetry::KeyValue::new(ATTR_JOB_STATE, state.as_str()),
            ];
            self.jobs.record(*count, &attributes);
        }
        self.shown_jobs = job_gauge_held(&job_points, &self.shown_jobs);

        for ((project_slug, state), count) in run_gauge_points(runs, &self.shown_runs) {
            let attributes = [
                opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, (*project_slug).to_owned()),
                opentelemetry::KeyValue::new(ATTR_RUN_STATE, state.as_str()),
            ];
            self.runs.record(count, &attributes);
        }
        self.shown_runs =
            runs.iter().map(|entry| (entry.project_slug.clone(), entry.state)).collect();

        self.leases_overdue.record(overdue_leases.count(), &[]);
        match overdue_leases {
            database::queries::metrics::OverdueJobLeases::None => {},
            database::queries::metrics::OverdueJobLeases::Some {
                count,
                oldest_overdue_seconds,
            } => {
                tracing::warn!(
                    overdue_leases = count.get(),
                    oldest_overdue_seconds,
                    "job leases are more than a minute past their expiry"
                );
            },
        }

        let worker_points = worker_gauge_points(workers);
        for (status, count) in worker_points {
            let attributes = [opentelemetry::KeyValue::new(ATTR_WORKER_STATUS, status.as_str())];
            self.workers.record(count, &attributes);
        }

        let blocked_points = worker_blocked_ci_slots_points(blocked_slots, &self.shown_workers);
        for (worker_name, count) in &blocked_points {
            let attributes =
                [opentelemetry::KeyValue::new(ATTR_WORKER_NAME, (**worker_name).to_owned())];
            self.worker_ci_slots_blocked.record(*count, &attributes);
        }
        self.shown_workers = blocked_slots
            .iter()
            .map(|entry| entry.worker_name.clone())
            .take(usize::from(database::queries::metrics::COUNTED_WORKERS_MAX))
            .collect();

        let pr_points = pull_request_gauge_points(pull_requests, &self.shown_pull_requests);
        for ((project_slug, author, state), count) in &pr_points {
            let attributes = [
                opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, (**project_slug).to_owned()),
                opentelemetry::KeyValue::new(ATTR_PULL_REQUEST_AUTHOR, author.as_str().to_owned()),
                opentelemetry::KeyValue::new(ATTR_PULL_REQUEST_STATE, state.as_str()),
            ];
            self.pull_requests.record(*count, &attributes);
        }
        self.shown_pull_requests = pull_requests
            .iter()
            .map(|entry| (entry.project_slug.clone(), entry.author.clone(), entry.state))
            .take(SHOWN_PULL_REQUESTS_MAX)
            .collect();

        let mut guard =
            self.headroom_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.clear();
        guard.extend(
            headroom
                .iter()
                .take(usize::from(database::queries::metrics::COUNTED_WORKERS_MAX))
                .cloned(),
        );
    }
}

pub async fn sample_domain_gauges(
    pool: &database::Pool,
    gauges: &mut DomainGauges,
) -> Result<(), database::Error> {
    let (counts, sentinel) = pool
        .read(async move |connection| {
            let jobs = database::queries::metrics::count_jobs_by_state(connection).await?;
            let runs = database::queries::metrics::count_unfinished_runs(connection).await?;
            let workers = database::queries::metrics::count_workers_by_status(connection).await?;
            let blocked_slots =
                database::queries::metrics::list_worker_blocked_ci_slots(connection).await?;
            let headroom = database::queries::metrics::list_worker_headroom(connection).await?;
            let overdue_leases = database::queries::metrics::count_overdue_job_leases(
                connection,
                OVERDUE_LEASE_AFTER,
            )
            .await?;
            let pull_requests =
                database::queries::pull_requests::count_pull_requests_by_author(connection).await?;
            let findings = database::queries::sentinel::count_findings_by_state(connection).await?;
            let status = crate::sentinel::suggestions::load_status(connection).await?;
            let counts =
                (jobs, runs, workers, blocked_slots, headroom, overdue_leases, pull_requests);
            let scorecard = crate::sentinel::learning::load_scorecard(connection).await?;
            Ok((counts, (findings, status, scorecard)))
        })
        .await?;
    let (jobs, runs, workers, blocked_slots, headroom, overdue_leases, pull_requests) = counts;
    let (findings, status, scorecard) = sentinel;
    gauges.record_sentinel(&findings, &status);
    if let Some(scorecard) = &scorecard {
        gauges.record_scorecard(scorecard);
    }
    gauges.record(jobs, &runs, &workers, &blocked_slots, &headroom, overdue_leases, &pull_requests);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_run_gauge_keeps_held_runs_apart_and_zeroes_what_left() {
        let count = |state, runs| database::queries::metrics::RunStateCount {
            project_slug: slug("garimpo"),
            state,
            runs,
        };
        let held = (slug("garimpo"), database::types::RunState::Held);
        let waiting = (slug("garimpo"), database::types::RunState::Waiting);
        let shown = std::collections::BTreeSet::from([waiting.clone()]);
        let points =
            crate::metrics::run_gauge_points(&[count(database::types::RunState::Held, 3)], &shown);
        assert_eq!(points, std::collections::BTreeMap::from([(held, 3), (waiting, 0)]));
    }

    fn slug(value: &str) -> database::types::ProjectSlug {
        value.parse().unwrap()
    }

    fn job_name(value: &str) -> database::types::JobName {
        value.parse().unwrap()
    }

    #[test]
    fn job_gauge_zeros_points_that_dropped_to_zero_and_keeps_overflow_points() {
        let group =
            |project: &str, name: &str, state, jobs| database::queries::metrics::JobStateCount {
                project_slug: slug(project),
                job_name: job_name(name),
                state,
                jobs,
            };
        let before = std::collections::BTreeSet::from([
            (slug("garimpo"), job_name("clippy"), database::types::JobState::Queued),
            (slug("garimpo"), job_name("clippy"), database::types::JobState::Running),
        ]);
        let counts = database::queries::metrics::JobCounts {
            groups: vec![group("garimpo", "clippy", database::types::JobState::Succeeded, 1)],
            more: false,
        };
        let points = crate::metrics::job_gauge_points(counts, &before);
        assert_eq!(
            points,
            std::collections::BTreeMap::from([
                ((slug("garimpo"), job_name("clippy"), database::types::JobState::Queued), 0),
                ((slug("garimpo"), job_name("clippy"), database::types::JobState::Running), 0),
                ((slug("garimpo"), job_name("clippy"), database::types::JobState::Succeeded), 1),
            ])
        );
        let held = crate::metrics::job_gauge_held(&points, &before);
        assert_eq!(
            held,
            std::collections::BTreeSet::from([(
                slug("garimpo"),
                job_name("clippy"),
                database::types::JobState::Succeeded,
            )])
        );

        let overflow = database::queries::metrics::JobCounts {
            groups: vec![group("garimpo", "clippy", database::types::JobState::Queued, 2)],
            more: true,
        };
        let overflow_points = crate::metrics::job_gauge_points(overflow, &before);
        assert_eq!(
            overflow_points,
            std::collections::BTreeMap::from([(
                (slug("garimpo"), job_name("clippy"), database::types::JobState::Queued),
                2,
            )])
        );
        assert_eq!(crate::metrics::job_gauge_held(&overflow_points, &before), before);
    }

    #[test]
    fn job_gauge_held_caps_retained_series_under_repeated_overflow() {
        let mut shown = std::collections::BTreeSet::new();
        for index in 0..crate::metrics::SHOWN_JOBS_MAX {
            shown.insert((
                slug("garimpo"),
                job_name(&format!("old-{index}")),
                database::types::JobState::Succeeded,
            ));
        }
        let fresh = (slug("garimpo"), job_name("fresh-job"), database::types::JobState::Running);
        let points = std::collections::BTreeMap::from([(fresh.clone(), 3)]);
        let held = crate::metrics::job_gauge_held(&points, &shown);
        assert_eq!(held.len(), crate::metrics::SHOWN_JOBS_MAX);
        assert!(held.contains(&fresh));
    }

    #[test]
    fn worker_gauge_always_emits_all_five_statuses() {
        let counts = [database::queries::metrics::WorkerStatusCount {
            status: database::types::WorkerStatus::Online,
            workers: 3,
        }];
        let points = crate::metrics::worker_gauge_points(&counts);
        assert_eq!(
            points,
            std::collections::BTreeMap::from([
                (database::types::WorkerStatus::Online, 3),
                (database::types::WorkerStatus::Offline, 0),
                (database::types::WorkerStatus::Draining, 0),
                (database::types::WorkerStatus::Revoked, 0),
                (database::types::WorkerStatus::Gated, 0),
            ])
        );
    }

    #[test]
    fn worker_blocked_ci_slots_gauge_zeroes_removed_workers() {
        let w1: database::types::WorkerName = "homelab-2".parse().unwrap();
        let w2: database::types::WorkerName = "desktop".parse().unwrap();
        let shown = std::collections::BTreeSet::from([w1.clone(), w2.clone()]);
        let current = [database::queries::metrics::WorkerBlockedCiSlots {
            worker_name: w1.clone(),
            blocked_ci_slots: 2,
        }];
        let points = crate::metrics::worker_blocked_ci_slots_points(&current, &shown);
        assert_eq!(points, std::collections::BTreeMap::from([(w1, 2), (w2, 0)]));
    }

    fn author_label(raw: &str) -> database::queries::pull_requests::PullRequestAuthorLabel {
        database::queries::pull_requests::PullRequestAuthorLabel::from_author(
            database::types::PullRequestAuthor::try_from(raw).unwrap(),
        )
    }

    #[test]
    fn pull_request_gauge_zeros_dropped_author_series() {
        let shown = std::collections::BTreeSet::from([
            (
                slug("palheiro"),
                author_label("dropped-author"),
                database::types::PullRequestState::Open,
            ),
            (
                slug("palheiro"),
                author_label("example-bot[bot]"),
                database::types::PullRequestState::Open,
            ),
        ]);
        let current = [
            database::queries::pull_requests::PullRequestAuthorCount {
                project_slug: slug("palheiro"),
                author: author_label("example-bot[bot]"),
                state: database::types::PullRequestState::Open,
                pull_requests: 53,
            },
            database::queries::pull_requests::PullRequestAuthorCount {
                project_slug: slug("palheiro"),
                author: database::queries::pull_requests::PullRequestAuthorLabel::other(),
                state: database::types::PullRequestState::Merged,
                pull_requests: 4,
            },
        ];
        let points = crate::metrics::pull_request_gauge_points(&current, &shown);
        assert_eq!(
            points,
            std::collections::BTreeMap::from([
                (
                    (
                        slug("palheiro"),
                        author_label("dropped-author"),
                        database::types::PullRequestState::Open,
                    ),
                    0,
                ),
                (
                    (
                        slug("palheiro"),
                        author_label("example-bot[bot]"),
                        database::types::PullRequestState::Open,
                    ),
                    53,
                ),
                (
                    (
                        slug("palheiro"),
                        database::queries::pull_requests::PullRequestAuthorLabel::other(),
                        database::types::PullRequestState::Merged,
                    ),
                    4,
                ),
            ])
        );
    }

    #[test]
    fn duration_seconds_clamps_negative_skew_to_zero() {
        let t0 = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(100);
        let t1 = t0 + time::Duration::milliseconds(2500);
        assert!((crate::metrics::duration_seconds(t0, t1) - 2.5).abs() < 1e-9);
        assert!((crate::metrics::duration_seconds(t1, t0) - 0.0).abs() < 1e-9);
    }

    #[test]
    fn worker_stats_constructors_enforce_bounds() {
        let builds =
            crate::metrics::NixBuildCounts::try_new(crate::metrics::WORKER_NIX_BUILDS_MAX, 0)
                .unwrap();
        assert_eq!(builds.built(), crate::metrics::WORKER_NIX_BUILDS_MAX);
        assert_eq!(builds.cached(), 0);
        assert!(
            crate::metrics::NixBuildCounts::try_new(crate::metrics::WORKER_NIX_BUILDS_MAX, 1)
                .is_err()
        );
        assert!(crate::metrics::NixBuildCounts::try_new(u32::MAX, u32::MAX).is_err());

        let eval = crate::metrics::EvalCacheStatusCounts::try_new(
            1,
            2,
            3,
            crate::metrics::WORKER_EVAL_DERIVATIONS_MAX - 6,
        )
        .unwrap();
        assert_eq!(eval.local(), 1);
        assert_eq!(eval.cached(), 2);
        assert_eq!(eval.not_built(), 3);
        assert!(
            crate::metrics::EvalCacheStatusCounts::try_new(
                crate::metrics::WORKER_EVAL_DERIVATIONS_MAX,
                1,
                0,
                0,
            )
            .is_err()
        );

        assert!(
            crate::metrics::PhaseDuration::try_new(crate::metrics::WORKER_PHASE_DURATION_MAX)
                .is_ok()
        );
        let overflow_err = crate::metrics::PhaseDuration::try_new(
            crate::metrics::WORKER_PHASE_DURATION_MAX + std::time::Duration::from_nanos(1),
        )
        .unwrap_err();
        let message = overflow_err.to_string();
        assert!(message.contains("172800.000000001s"), "{message}");
        assert!(message.contains("172800s"), "{message}");

        assert!(
            crate::metrics::LogBytesLost::try_new(crate::metrics::WORKER_LOG_BYTES_LOST_MAX)
                .is_ok()
        );
        assert!(
            crate::metrics::LogBytesLost::try_new(crate::metrics::WORKER_LOG_BYTES_LOST_MAX + 1)
                .is_err()
        );
    }

    #[test]
    fn build_terminal_events_returns_empty_for_empty_input() {
        let worker_names = database::queries::metrics::WorkerNameById::new();
        let events = crate::metrics::build_terminal_events(std::iter::empty(), &worker_names);
        assert_eq!(events, Vec::new());
    }

    #[test]
    fn build_terminal_events_maps_workers_projects_and_fields() {
        let worker_a = database::types::WorkerId::try_from(1).unwrap();
        let worker_b = database::types::WorkerId::try_from(2).unwrap();
        let name_a: database::types::WorkerName = "homelab-1".parse().unwrap();
        let name_b: database::types::WorkerName = "desktop".parse().unwrap();
        let worker_names = database::queries::metrics::WorkerNameById::from([
            (worker_a, name_a.clone()),
            (worker_b, name_b.clone()),
        ]);

        let t0 = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_000);
        let t1 = t0 + time::Duration::seconds(15);
        let t2 = t0 + time::Duration::seconds(42);
        let t3 = t0 + time::Duration::seconds(90);

        let project_alpha = slug("alpha");
        let project_beta = slug("beta");

        let lookups = [
            (
                &project_alpha,
                crate::metrics::TerminalJobLookup {
                    check_name: job_name("clippy"),
                    state: database::types::TerminalJobState::Succeeded,
                    failure_cause: None,
                    retried: None,
                    worker: Some(database::queries::ci_runs::TerminatedJobWorker {
                        worker_id: worker_a,
                        started_at: Some(t0),
                    }),
                    finished_at: t1,
                },
            ),
            (
                &project_beta,
                crate::metrics::TerminalJobLookup {
                    check_name: job_name("test"),
                    state: database::types::TerminalJobState::Failed,
                    failure_cause: Some(database::types::FailureCause::Network),
                    retried: Some(database::types::RetryKind::Automatic),
                    worker: Some(database::queries::ci_runs::TerminatedJobWorker {
                        worker_id: worker_b,
                        started_at: None,
                    }),
                    finished_at: t2,
                },
            ),
            (
                &project_alpha,
                crate::metrics::TerminalJobLookup {
                    check_name: job_name("fmt"),
                    state: database::types::TerminalJobState::Cancelled,
                    failure_cause: Some(database::types::FailureCause::Dependency),
                    retried: None,
                    worker: None,
                    finished_at: t3,
                },
            ),
        ];

        let events = crate::metrics::build_terminal_events(
            lookups.iter().map(|(project_slug, job)| (*project_slug, job)),
            &worker_names,
        );

        assert_eq!(
            events,
            vec![
                crate::metrics::TerminalJobEvent {
                    project_slug: project_alpha.clone(),
                    check_name: job_name("clippy"),
                    state: database::types::TerminalJobState::Succeeded,
                    failure_cause: None,
                    retried: None,
                    execution: Some(crate::metrics::OwnedWorkerExecution {
                        worker_name: name_a,
                        started_at: Some(t0),
                    }),
                    finished_at: t1,
                },
                crate::metrics::TerminalJobEvent {
                    project_slug: project_beta,
                    check_name: job_name("test"),
                    state: database::types::TerminalJobState::Failed,
                    failure_cause: Some(database::types::FailureCause::Network),
                    retried: Some(database::types::RetryKind::Automatic),
                    execution: Some(crate::metrics::OwnedWorkerExecution {
                        worker_name: name_b,
                        started_at: None,
                    }),
                    finished_at: t2,
                },
                crate::metrics::TerminalJobEvent {
                    project_slug: project_alpha,
                    check_name: job_name("fmt"),
                    state: database::types::TerminalJobState::Cancelled,
                    failure_cause: Some(database::types::FailureCause::Dependency),
                    retried: None,
                    execution: None,
                    finished_at: t3,
                },
            ]
        );
    }

    #[test]
    #[should_panic = "references an existing worker row"]
    fn build_terminal_events_panics_when_worker_name_is_missing() {
        let missing_worker = database::types::WorkerId::try_from(99).unwrap();
        let worker_names = database::queries::metrics::WorkerNameById::new();
        let project = slug("alpha");
        let lookup = crate::metrics::TerminalJobLookup {
            check_name: job_name("clippy"),
            state: database::types::TerminalJobState::Failed,
            failure_cause: Some(database::types::FailureCause::Code),
            retried: None,
            worker: Some(database::queries::ci_runs::TerminatedJobWorker {
                worker_id: missing_worker,
                started_at: None,
            }),
            finished_at: time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_000),
        };
        let _ = crate::metrics::build_terminal_events(
            std::iter::once((&project, &lookup)),
            &worker_names,
        );
    }
}
