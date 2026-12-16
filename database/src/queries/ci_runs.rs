use crate::Run as _;
use diesel::PgExpressionMethods as _;
use diesel::expression::IntoSql as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::github_run_refs::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::github_ref_heads::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::github_ref_heads::table, crate::schema::github_run_refs::table);

pub const LEASE_TTL_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const LEASE_TTL_MAX: std::time::Duration = std::time::Duration::from_hours(1);
pub const LEASE_TTL_DEFAULT: std::time::Duration = std::time::Duration::from_secs(60);
pub const RUN_JOBS_MAX: u16 = 512;
pub const LIST_RUNS_LIMIT_MAX: u16 = 250;
pub const LOG_CHUNKS_PAGE_MAX: u16 = 256;
pub const LOG_CHUNKS_APPEND_MAX: u16 = 64;
const SUPERSEDED_RUNS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(64).unwrap();

const _: () = assert!(LIST_RUNS_LIMIT_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseTtl(std::time::Duration);

impl LeaseTtl {
    pub fn try_new(duration: std::time::Duration) -> Result<Self, crate::types::ci::InvalidValue> {
        if duration < LEASE_TTL_MIN || duration > LEASE_TTL_MAX {
            return Err(crate::types::ci::InvalidValue::new("lease TTL must be in 1s..=1h"));
        }
        if duration.subsec_nanos() % 1_000 != 0 {
            return Err(crate::types::ci::InvalidValue::new(
                "lease TTL must have microsecond precision",
            ));
        }
        Ok(Self(duration))
    }

    #[must_use]
    pub const fn get(self) -> std::time::Duration {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunTrigger {
    Push { base_sha: Option<crate::types::ci::GitCommit> },
    PullRequest { pr_number: crate::types::PositiveInteger, base_sha: crate::types::ci::GitCommit },
    Manual { base_sha: Option<crate::types::ci::GitCommit> },
    Schedule { base_sha: Option<crate::types::ci::GitCommit> },
    Idle { base_sha: Option<crate::types::ci::GitCommit> },
}

impl RunTrigger {
    #[must_use]
    pub const fn event(&self) -> crate::types::ci::RunTriggerEvent {
        match self {
            Self::Push { .. } => crate::types::ci::RunTriggerEvent::Push,
            Self::PullRequest { .. } => crate::types::ci::RunTriggerEvent::PullRequest,
            Self::Manual { .. } => crate::types::ci::RunTriggerEvent::Manual,
            Self::Schedule { .. } => crate::types::ci::RunTriggerEvent::Schedule,
            Self::Idle { .. } => crate::types::ci::RunTriggerEvent::Idle,
        }
    }

    #[must_use]
    pub const fn base_sha(&self) -> Option<&crate::types::ci::GitCommit> {
        match self {
            Self::Push { base_sha }
            | Self::Manual { base_sha }
            | Self::Schedule { base_sha }
            | Self::Idle { base_sha } => base_sha.as_ref(),
            Self::PullRequest { base_sha, .. } => Some(base_sha),
        }
    }

    #[must_use]
    pub const fn pr_number(&self) -> Option<crate::types::PositiveInteger> {
        match self {
            Self::PullRequest { pr_number, .. } => Some(*pr_number),
            Self::Push { .. } | Self::Manual { .. } | Self::Schedule { .. } | Self::Idle { .. } => {
                None
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunLifecycle {
    Pending,
    Running {
        started_at: time::OffsetDateTime,
    },
    Succeeded {
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
    },
    Failed {
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
    },
    Cancelled {
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        reason: crate::types::ci::RunCancelReason,
    },
}

impl RunLifecycle {
    #[must_use]
    pub const fn state(self) -> crate::types::ci::RunState {
        match self {
            Self::Pending => crate::types::ci::RunState::Pending,
            Self::Running { .. } => crate::types::ci::RunState::Running,
            Self::Succeeded { .. } => crate::types::ci::RunState::Succeeded,
            Self::Failed { .. } => crate::types::ci::RunState::Failed,
            Self::Cancelled { .. } => crate::types::ci::RunState::Cancelled,
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded { .. } | Self::Failed { .. } | Self::Cancelled { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    pub id: crate::types::RunId,
    pub project_id: crate::types::ProjectId,
    pub trigger: RunTrigger,
    pub ref_name: crate::types::ci::GitRefName,
    pub head_sha: crate::types::ci::GitCommit,
    pub actor: crate::types::ci::GithubActor,
    pub priority: crate::types::ci::RunPriority,
    pub lifecycle: RunLifecycle,
    pub version: crate::types::PositiveBigint,
    pub root_flake_has_x86_64_linux_checks: Option<bool>,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct RunRow {
    id: crate::types::RunId,
    project_id: crate::types::ProjectId,
    trigger_event: crate::types::ci::RunTriggerEvent,
    ref_name: crate::types::ci::GitRefName,
    head_sha: crate::types::ci::GitCommit,
    base_sha: Option<crate::types::ci::GitCommit>,
    pr_number: Option<crate::types::PositiveInteger>,
    actor: crate::types::ci::GithubActor,
    priority: crate::types::ci::RunPriority,
    state: crate::types::ci::RunState,
    cancel_reason: Option<crate::types::ci::RunCancelReason>,
    version: crate::types::PositiveBigint,
    root_flake_has_x86_64_linux_checks: Option<bool>,
    github_check_run_id: Option<crate::types::PositiveBigint>,
    created_at: time::OffsetDateTime,
    started_at: Option<time::OffsetDateTime>,
    finished_at: Option<time::OffsetDateTime>,
    updated_at: time::OffsetDateTime,
}

impl RunRecord {
    fn from_row(row: RunRow) -> Result<Self, crate::Error> {
        let RunRow {
            id,
            project_id,
            trigger_event,
            ref_name,
            head_sha,
            base_sha,
            pr_number,
            actor,
            priority,
            state,
            cancel_reason,
            version,
            root_flake_has_x86_64_linux_checks,
            github_check_run_id,
            created_at,
            started_at,
            finished_at,
            updated_at,
        } = row;
        let corrupt = |message: String| {
            crate::Error::Query(diesel::result::Error::DeserializationError(message.into()))
        };
        let trigger = match (trigger_event, pr_number, base_sha) {
            (crate::types::ci::RunTriggerEvent::Push, None, base_sha) => {
                RunTrigger::Push { base_sha }
            },
            (crate::types::ci::RunTriggerEvent::PullRequest, Some(pr_number), Some(base_sha))
                if ref_name.as_str().starts_with("refs/pull/") =>
            {
                RunTrigger::PullRequest { pr_number, base_sha }
            },
            (crate::types::ci::RunTriggerEvent::Manual, None, base_sha) => {
                RunTrigger::Manual { base_sha }
            },
            (crate::types::ci::RunTriggerEvent::Schedule, None, base_sha) => {
                RunTrigger::Schedule { base_sha }
            },
            (crate::types::ci::RunTriggerEvent::Idle, None, base_sha) => {
                RunTrigger::Idle { base_sha }
            },
            _ => return Err(corrupt(format!("run {} has inconsistent trigger fields", *id))),
        };
        let lifecycle = match (state, started_at, finished_at, cancel_reason) {
            (crate::types::ci::RunState::Pending, None, None, None) => RunLifecycle::Pending,
            (crate::types::ci::RunState::Running, Some(started_at), None, None) => {
                RunLifecycle::Running { started_at }
            },
            (crate::types::ci::RunState::Succeeded, Some(started_at), Some(finished_at), None) => {
                RunLifecycle::Succeeded { started_at, finished_at }
            },
            (crate::types::ci::RunState::Failed, Some(started_at), Some(finished_at), None) => {
                RunLifecycle::Failed { started_at, finished_at }
            },
            (
                crate::types::ci::RunState::Cancelled,
                started_at,
                Some(finished_at),
                Some(reason),
            ) => RunLifecycle::Cancelled { started_at, finished_at, reason },
            _ => return Err(corrupt(format!("run {} has inconsistent state={state:?}", *id))),
        };
        Ok(Self {
            id,
            project_id,
            trigger,
            ref_name,
            head_sha,
            actor,
            priority,
            lifecycle,
            version,
            root_flake_has_x86_64_linux_checks,
            github_check_run_id,
            created_at,
            updated_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobLifecycle {
    Queued {
        last_lease_id: Option<crate::types::LeaseId>,
    },
    Leased {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        lease_expires_at: time::OffsetDateTime,
    },
    Running {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        lease_expires_at: time::OffsetDateTime,
        started_at: time::OffsetDateTime,
    },
    Stopping {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        lease_expires_at: time::OffsetDateTime,
        started_at: time::OffsetDateTime,
        stopping_at: time::OffsetDateTime,
    },
    Succeeded {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    Failed {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        exit_code: Option<std::num::NonZeroI32>,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    Cancelled {
        leased_by: Option<(crate::types::WorkerId, crate::types::LeaseId)>,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    TimedOut {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    WorkerLost {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    Crashed {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
        exit_code: Option<i32>,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    Incomplete {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    Preempted {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
}

impl JobLifecycle {
    #[must_use]
    pub const fn state(&self) -> crate::types::ci::JobState {
        match self {
            Self::Queued { .. } => crate::types::ci::JobState::Queued,
            Self::Leased { .. } => crate::types::ci::JobState::Leased,
            Self::Running { .. } => crate::types::ci::JobState::Running,
            Self::Stopping { .. } => crate::types::ci::JobState::Stopping,
            Self::Succeeded { .. } => crate::types::ci::JobState::Succeeded,
            Self::Failed { .. } => crate::types::ci::JobState::Failed,
            Self::Cancelled { .. } => crate::types::ci::JobState::Cancelled,
            Self::TimedOut { .. } => crate::types::ci::JobState::TimedOut,
            Self::WorkerLost { .. } => crate::types::ci::JobState::WorkerLost,
            Self::Crashed { .. } => crate::types::ci::JobState::Crashed,
            Self::Incomplete { .. } => crate::types::ci::JobState::Incomplete,
            Self::Preempted { .. } => crate::types::ci::JobState::Preempted,
        }
    }

    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Succeeded { .. }
                | Self::Failed { .. }
                | Self::Cancelled { .. }
                | Self::TimedOut { .. }
                | Self::WorkerLost { .. }
                | Self::Crashed { .. }
                | Self::Incomplete { .. }
                | Self::Preempted { .. }
        )
    }

    #[must_use]
    pub const fn active_lease(&self) -> Option<(crate::types::WorkerId, crate::types::LeaseId)> {
        match self {
            Self::Leased { worker_id, lease_id, .. }
            | Self::Running { worker_id, lease_id, .. }
            | Self::Stopping { worker_id, lease_id, .. } => Some((*worker_id, *lease_id)),
            Self::Queued { .. }
            | Self::Succeeded { .. }
            | Self::Failed { .. }
            | Self::Cancelled { .. }
            | Self::TimedOut { .. }
            | Self::WorkerLost { .. }
            | Self::Crashed { .. }
            | Self::Incomplete { .. }
            | Self::Preempted { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRecord {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
    pub run_id: crate::types::RunId,
    pub name: crate::types::ci::JobName,
    pub kind: crate::types::ci::JobKind,
    pub depends_on: crate::types::ci::JobDependencies,
    pub required_arch: crate::types::ci::WorkerArch,
    pub required_labels: crate::types::ci::Labels,
    pub spec_json: crate::types::ci::JobSpecJson,
    pub lifecycle: JobLifecycle,
    pub attempt: crate::types::NonNegativeSmallint,
    pub max_attempts: crate::types::ci::MaxAttempts,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct JobRow {
    id: crate::types::JobId,
    public_id: crate::types::Uuidv7,
    run_id: crate::types::RunId,
    name: crate::types::ci::JobName,
    kind: crate::types::ci::JobKind,
    depends_on: crate::types::ci::JobDependencies,
    required_arch: crate::types::ci::WorkerArch,
    required_labels: crate::types::ci::Labels,
    spec_json: crate::types::ci::JobSpecJson,
    state: crate::types::ci::JobState,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    worker_id: Option<crate::types::WorkerId>,
    lease_id: crate::types::NonNegativeBigint,
    lease_expires_at: Option<time::OffsetDateTime>,
    github_check_run_id: Option<crate::types::PositiveBigint>,
    summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    exit_code: Option<i32>,
    created_at: time::OffsetDateTime,
    started_at: Option<time::OffsetDateTime>,
    stopping_at: Option<time::OffsetDateTime>,
    finished_at: Option<time::OffsetDateTime>,
    updated_at: time::OffsetDateTime,
}

impl JobRecord {
    fn from_row(row: JobRow) -> Result<Self, crate::Error> {
        let JobRow {
            id,
            public_id,
            run_id,
            name,
            kind,
            depends_on,
            required_arch,
            required_labels,
            spec_json,
            state,
            attempt,
            max_attempts,
            worker_id,
            lease_id,
            lease_expires_at,
            github_check_run_id,
            summary_markdown,
            exit_code,
            created_at,
            started_at,
            stopping_at,
            finished_at,
            updated_at,
        } = row;
        let corrupt = |message: String| {
            crate::Error::Query(diesel::result::Error::DeserializationError(message.into()))
        };
        if *attempt > max_attempts.get() {
            return Err(corrupt(format!("job {} has attempt > max_attempts", *id)));
        }
        let positive_lease = if *lease_id > 0 {
            Some(
                crate::types::LeaseId::try_from(*lease_id)
                    .map_err(|error| corrupt(format!("job {}: {error}", *id)))?,
            )
        } else {
            None
        };
        let parse_terminated_lease = |label: &'static str| {
            let (Some(worker_id), Some(lease_id), None, Some(finished_at), None) =
                (worker_id, positive_lease, lease_expires_at, finished_at, exit_code)
            else {
                return Err(corrupt(format!("{label} job {} has inconsistent fields", *id)));
            };
            if *attempt == 0 {
                return Err(corrupt(format!("{label} job {} has attempt 0", *id)));
            }
            Ok((worker_id, lease_id, finished_at))
        };
        let lifecycle = match state {
            crate::types::ci::JobState::Queued => {
                if worker_id.is_some()
                    || lease_expires_at.is_some()
                    || started_at.is_some()
                    || stopping_at.is_some()
                    || finished_at.is_some()
                    || exit_code.is_some()
                    || summary_markdown.is_some()
                    || *attempt >= max_attempts.get()
                {
                    return Err(corrupt(format!("queued job {} has lease/result fields", *id)));
                }
                JobLifecycle::Queued { last_lease_id: positive_lease }
            },
            crate::types::ci::JobState::Leased => {
                let (
                    Some(worker_id),
                    Some(lease_id),
                    Some(lease_expires_at),
                    None,
                    None,
                    None,
                    None,
                    None,
                ) = (
                    worker_id,
                    positive_lease,
                    lease_expires_at,
                    started_at,
                    stopping_at,
                    finished_at,
                    exit_code,
                    summary_markdown,
                )
                else {
                    return Err(corrupt(format!("leased job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("leased job {} has attempt 0", *id)));
                }
                JobLifecycle::Leased { worker_id, lease_id, lease_expires_at }
            },
            crate::types::ci::JobState::Running => {
                let (
                    Some(worker_id),
                    Some(lease_id),
                    Some(lease_expires_at),
                    Some(started_at),
                    None,
                    None,
                    None,
                ) = (
                    worker_id,
                    positive_lease,
                    lease_expires_at,
                    started_at,
                    finished_at,
                    exit_code,
                    summary_markdown,
                )
                else {
                    return Err(corrupt(format!("running job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 || stopping_at.is_some() {
                    return Err(corrupt(format!(
                        "running job {} has invalid attempt/stopping",
                        *id
                    )));
                }
                JobLifecycle::Running { worker_id, lease_id, lease_expires_at, started_at }
            },
            crate::types::ci::JobState::Stopping => {
                let (
                    Some(worker_id),
                    Some(lease_id),
                    Some(lease_expires_at),
                    Some(started_at),
                    Some(stopping_at),
                    None,
                    None,
                ) = (
                    worker_id,
                    positive_lease,
                    lease_expires_at,
                    started_at,
                    stopping_at,
                    finished_at,
                    exit_code,
                )
                else {
                    return Err(corrupt(format!("stopping job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("stopping job {} has attempt 0", *id)));
                }
                JobLifecycle::Stopping {
                    worker_id,
                    lease_id,
                    lease_expires_at,
                    started_at,
                    stopping_at,
                }
            },
            crate::types::ci::JobState::Succeeded => {
                let (
                    Some(worker_id),
                    Some(lease_id),
                    None,
                    Some(started_at),
                    Some(finished_at),
                    Some(0),
                ) = (
                    worker_id,
                    positive_lease,
                    lease_expires_at,
                    started_at,
                    finished_at,
                    exit_code,
                )
                else {
                    return Err(corrupt(format!("succeeded job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("succeeded job {} has attempt 0", *id)));
                }
                JobLifecycle::Succeeded {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    summary_markdown,
                }
            },
            crate::types::ci::JobState::Failed => {
                let (Some(worker_id), Some(lease_id), None, Some(finished_at)) =
                    (worker_id, positive_lease, lease_expires_at, finished_at)
                else {
                    return Err(corrupt(format!("failed job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("failed job {} has attempt 0", *id)));
                }
                let exit_code = match exit_code {
                    Some(0) => {
                        return Err(corrupt(format!("failed job {} has exit_code 0", *id)));
                    },
                    Some(code) => std::num::NonZeroI32::new(code),
                    None => None,
                };
                JobLifecycle::Failed {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    exit_code,
                    summary_markdown,
                }
            },
            crate::types::ci::JobState::Cancelled => {
                let (None, Some(finished_at), None) = (lease_expires_at, finished_at, exit_code)
                else {
                    return Err(corrupt(format!("cancelled job {} has inconsistent fields", *id)));
                };
                let leased_by = match (worker_id, positive_lease) {
                    (Some(worker_id), Some(lease_id)) if *attempt > 0 => {
                        Some((worker_id, lease_id))
                    },
                    (None, _) if started_at.is_none() => None,
                    _ => {
                        return Err(corrupt(format!(
                            "cancelled job {} has inconsistent worker/lease",
                            *id,
                        )));
                    },
                };
                JobLifecycle::Cancelled { leased_by, started_at, finished_at, summary_markdown }
            },
            crate::types::ci::JobState::TimedOut => {
                let (worker_id, lease_id, finished_at) = parse_terminated_lease("timed_out")?;
                JobLifecycle::TimedOut {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    summary_markdown,
                }
            },
            crate::types::ci::JobState::WorkerLost => {
                let (worker_id, lease_id, finished_at) = parse_terminated_lease("worker_lost")?;
                JobLifecycle::WorkerLost {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    summary_markdown,
                }
            },
            crate::types::ci::JobState::Crashed => {
                let (Some(worker_id), Some(lease_id), None, Some(started_at), Some(finished_at)) =
                    (worker_id, positive_lease, lease_expires_at, started_at, finished_at)
                else {
                    return Err(corrupt(format!("crashed job {} has inconsistent fields", *id)));
                };
                if kind != crate::types::ci::JobKind::Fuzz || *attempt == 0 {
                    return Err(corrupt(format!("crashed job {} has invalid kind/attempt", *id)));
                }
                JobLifecycle::Crashed {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    exit_code,
                    summary_markdown,
                }
            },
            crate::types::ci::JobState::Incomplete => {
                let (Some(worker_id), Some(lease_id), None, Some(started_at), Some(finished_at)) =
                    (worker_id, positive_lease, lease_expires_at, started_at, finished_at)
                else {
                    return Err(corrupt(format!("incomplete job {} has inconsistent fields", *id)));
                };
                if kind != crate::types::ci::JobKind::Mutation || *attempt == 0 {
                    return Err(corrupt(format!(
                        "incomplete job {} has invalid kind/attempt",
                        *id
                    )));
                }
                JobLifecycle::Incomplete {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    summary_markdown,
                }
            },
            crate::types::ci::JobState::Preempted => {
                let (worker_id, lease_id, finished_at) = parse_terminated_lease("preempted")?;
                JobLifecycle::Preempted {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    summary_markdown,
                }
            },
        };
        Ok(Self {
            id,
            public_id,
            run_id,
            name,
            kind,
            depends_on,
            required_arch,
            required_labels,
            spec_json,
            lifecycle,
            attempt,
            max_attempts,
            github_check_run_id,
            created_at,
            updated_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWithJobs {
    pub run: RunRecord,
    pub jobs: Vec<JobRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewJobSpec {
    pub name: crate::types::ci::JobName,
    pub kind: crate::types::ci::JobKind,
    pub depends_on: crate::types::ci::JobDependencies,
    pub required_arch: crate::types::ci::WorkerArch,
    pub required_labels: crate::types::ci::Labels,
    pub spec_json: crate::types::ci::JobSpecJson,
    pub max_attempts: crate::types::ci::MaxAttempts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRunInput {
    pub project_id: crate::types::ProjectId,
    pub trigger: RunTrigger,
    pub ref_name: crate::types::ci::GitRefName,
    pub head_sha: crate::types::ci::GitCommit,
    pub actor: crate::types::ci::GithubActor,
    pub jobs: Vec<NewJobSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CreateRunOutcome {
    Created(Box<RunWithJobs>),
    ProjectNotFound,
    ProjectDisabled,
    AppNotInstalled,
    InvalidTriggerRef,
    InvalidDag,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Unvisited,
    Visiting,
    Visited,
}

const RESERVED_AGGREGATE_JOB_NAME: &str = "all";

fn validate_dag(
    existing: &[(crate::types::ci::JobName, crate::types::ci::JobDependencies)],
    incoming: &[NewJobSpec],
) -> bool {
    if incoming.is_empty() || existing.len() + incoming.len() > usize::from(RUN_JOBS_MAX) {
        return false;
    }
    let mut edges: std::collections::BTreeMap<&str, Vec<&str>> = std::collections::BTreeMap::new();
    for (name, deps) in existing {
        edges.insert(
            name.as_str(),
            deps.as_slice().iter().map(crate::types::ci::JobName::as_str).collect(),
        );
    }
    for job in incoming {
        if job.name.as_str() == RESERVED_AGGREGATE_JOB_NAME || edges.contains_key(job.name.as_str())
        {
            return false;
        }
        edges.insert(
            job.name.as_str(),
            job.depends_on.as_slice().iter().map(crate::types::ci::JobName::as_str).collect(),
        );
    }
    for deps in edges.values() {
        for dep in deps {
            if !edges.contains_key(dep) {
                return false;
            }
        }
    }
    let mut state: std::collections::BTreeMap<&str, VisitState> = std::collections::BTreeMap::new();
    for &node in edges.keys() {
        if state.get(node).copied().unwrap_or(VisitState::Unvisited) != VisitState::Unvisited {
            continue;
        }
        let mut stack = vec![(node, 0usize)];
        state.insert(node, VisitState::Visiting);
        while let Some((current, next_index)) = stack.pop() {
            let deps = edges.get(current).map_or(&[][..], Vec::as_slice);
            if let Some(&dep) = deps.get(next_index) {
                stack.push((current, next_index + 1));
                match state.get(dep).copied().unwrap_or(VisitState::Unvisited) {
                    VisitState::Unvisited => {
                        state.insert(dep, VisitState::Visiting);
                        stack.push((dep, 0));
                    },
                    VisitState::Visiting => return false,
                    VisitState::Visited => {},
                }
            } else {
                state.insert(current, VisitState::Visited);
            }
        }
    }
    true
}

fn next_run_version(
    current: crate::types::PositiveBigint,
) -> Result<crate::types::PositiveBigint, crate::Error> {
    let next = (*current).checked_add(1).ok_or_else(|| {
        crate::Error::Query(diesel::result::Error::DeserializationError(
            "run version overflow".into(),
        ))
    })?;
    Ok(crate::types::PositiveBigint::try_from(next)
        .unwrap_or_else(|_| unreachable!("positive + 1 is positive")))
}

async fn notify_run_changed(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<(), crate::Error> {
    let payload = format!("run {}", *run_id);
    crate::listen::notify(connection, crate::listen::Channel::Watch, &payload).await
}

async fn insert_queued_jobs(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    specs: &[NewJobSpec],
) -> Result<Vec<JobRecord>, crate::Error> {
    assert!(!specs.is_empty(), "insert_queued_jobs requires at least one job");
    assert!(
        specs.len() <= usize::from(RUN_JOBS_MAX),
        "insert_queued_jobs exceeded RUN_JOBS_MAX: {}",
        specs.len(),
    );
    let now = connection.now();
    let zero_attempt =
        crate::types::NonNegativeSmallint::try_from(0).unwrap_or_else(|_| unreachable!());
    let zero_lease =
        crate::types::NonNegativeBigint::try_from(0).unwrap_or_else(|_| unreachable!());
    let empty_summary = serde_json::json!({});
    let rows: Vec<_> = specs
        .iter()
        .map(|job| {
            let job_public_id = crate::types::Uuidv7::new(now);
            (
                crate::schema::jobs::public_id.eq(job_public_id),
                crate::schema::jobs::run_id.eq(run_id),
                crate::schema::jobs::target_id.eq(None::<crate::types::TargetId>),
                crate::schema::jobs::name.eq(&job.name),
                crate::schema::jobs::kind.eq(job.kind),
                crate::schema::jobs::depends_on.eq(&job.depends_on),
                crate::schema::jobs::required_arch.eq(job.required_arch),
                crate::schema::jobs::required_labels.eq(&job.required_labels),
                crate::schema::jobs::spec_json.eq(&job.spec_json),
                crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued),
                crate::schema::jobs::attempt.eq(zero_attempt),
                crate::schema::jobs::max_attempts.eq(job.max_attempts),
                crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::lease_id.eq(zero_lease),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::github_check_run_id.eq(None::<crate::types::PositiveBigint>),
                crate::schema::jobs::summary_markdown.eq(None::<crate::types::ci::SummaryMarkdown>),
                crate::schema::jobs::summary_json.eq(&empty_summary),
                crate::schema::jobs::exit_code.eq(None::<i32>),
                crate::schema::jobs::created_at.eq(now),
                crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::finished_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::updated_at.eq(now),
            )
        })
        .collect();
    let count =
        u16::try_from(rows.len()).unwrap_or_else(|_| unreachable!("checked <= RUN_JOBS_MAX"));
    let inserted: Vec<JobRow> = diesel::insert_into(crate::schema::jobs::table)
        .values(rows)
        .returning(JobRow::as_select())
        .get_exact(connection, count)
        .await?;
    let jobs: Vec<JobRecord> =
        inserted.into_iter().map(JobRecord::from_row).collect::<Result<_, _>>()?;
    assert_eq!(jobs.len(), specs.len());
    Ok(jobs)
}

async fn lock_run_for_worker_lease(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<Option<RunRow>, crate::Error> {
    let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .select(crate::schema::jobs::run_id)
        .load_at_most_one(connection)
        .await?;
    let Some(run_id) = run_id else {
        return Ok(None);
    };
    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_one(connection)
        .await?;
    assert_eq!(run_row.id, run_id);
    Ok(Some(run_row))
}

#[derive(Clone, Copy)]
struct ActiveJobLease {
    job_id: crate::types::JobId,
    worker_id: crate::types::WorkerId,
    lease_id: crate::types::LeaseId,
    state: crate::types::ci::JobState,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
}

#[must_use]
enum LeaseReleaseOutcome {
    Requeued(#[cfg(feature = "testing")] Box<JobRecord>),
    WorkerLost(Box<JobRecord>),
}

async fn release_or_lose_job_lease(
    connection: &mut crate::WriteConnection<'_>,
    lease: ActiveJobLease,
) -> Result<LeaseReleaseOutcome, crate::Error> {
    assert!(*lease.attempt > 0, "active lease must have positive attempt");
    assert!(
        *lease.attempt <= lease.max_attempts.get(),
        "attempt {} exceeds max_attempts {}",
        *lease.attempt,
        lease.max_attempts.get(),
    );
    let now = connection.now();
    let target = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(lease.job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(lease.worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease.lease_id))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::ci::JobState::Leased,
            crate::types::ci::JobState::Running,
            crate::types::ci::JobState::Stopping,
        ]));
    if lease.state != crate::types::ci::JobState::Stopping
        && *lease.attempt < lease.max_attempts.get()
    {
        let requeued: JobRow = diesel::update(target)
            .set((
                crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued),
                crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        let job = JobRecord::from_row(requeued)?;
        assert_eq!(job.id, lease.job_id);
        assert_eq!(job.lifecycle.state(), crate::types::ci::JobState::Queued);
        #[cfg(feature = "testing")]
        {
            Ok(LeaseReleaseOutcome::Requeued(Box::new(job)))
        }
        #[cfg(not(feature = "testing"))]
        {
            Ok(LeaseReleaseOutcome::Requeued())
        }
    } else {
        let lost: JobRow = diesel::update(target)
            .set((
                crate::schema::jobs::state.eq(crate::types::ci::JobState::WorkerLost),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::finished_at.eq(Some(now.get())),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        let job = JobRecord::from_row(lost)?;
        assert_eq!(job.id, lease.job_id);
        assert_eq!(job.lifecycle.state(), crate::types::ci::JobState::WorkerLost);
        Ok(LeaseReleaseOutcome::WorkerLost(Box::new(job)))
    }
}

async fn update_run_version_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
) -> Result<RunRow, crate::Error> {
    assert_ne!(
        run_row.state,
        crate::types::ci::RunState::Succeeded,
        "cannot bump version of succeeded run {}",
        *run_row.id,
    );
    let now = connection.now();
    let next_version = next_run_version(run_row.version)?;
    let updated: RunRow = diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_row.id))
            .filter(crate::schema::runs::version.eq(run_row.version)),
    )
    .set((crate::schema::runs::version.eq(next_version), crate::schema::runs::updated_at.eq(now)))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;
    assert_eq!(updated.id, run_row.id);
    assert_eq!(updated.version, next_version);
    Ok(updated)
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ProjectRunEligibilityRow {
    enabled: bool,
    github_repo_id: Option<crate::types::PositiveBigint>,
    installation_id: Option<crate::types::PositiveBigint>,
}

pub async fn create_run(
    connection: &mut crate::WriteConnection<'_>,
    input: &CreateRunInput,
) -> Result<CreateRunOutcome, crate::Error> {
    if matches!(input.trigger, RunTrigger::PullRequest { .. })
        && !input.ref_name.as_str().starts_with("refs/pull/")
    {
        return Ok(CreateRunOutcome::InvalidTriggerRef);
    }
    if !validate_dag(&[], &input.jobs) {
        return Ok(CreateRunOutcome::InvalidDag);
    }
    let project_state: Option<ProjectRunEligibilityRow> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(input.project_id))
        .select(ProjectRunEligibilityRow::as_select())
        .load_at_most_one(connection)
        .await?;
    match project_state {
        None => return Ok(CreateRunOutcome::ProjectNotFound),
        Some(ProjectRunEligibilityRow { enabled: false, .. }) => {
            return Ok(CreateRunOutcome::ProjectDisabled);
        },
        Some(
            ProjectRunEligibilityRow { enabled: true, installation_id: None, .. }
            | ProjectRunEligibilityRow { enabled: true, github_repo_id: None, .. },
        ) => {
            return Ok(CreateRunOutcome::AppNotInstalled);
        },
        Some(ProjectRunEligibilityRow {
            enabled: true,
            github_repo_id: Some(_),
            installation_id: Some(_),
        }) => {},
    }
    let now = connection.now();
    let one = crate::types::PositiveBigint::try_from(1).unwrap_or_else(|_| unreachable!());
    let run_public_id = crate::types::Uuidv7::new(now);
    let run_row: RunRow = diesel::insert_into(crate::schema::runs::table)
        .values((
            crate::schema::runs::public_id.eq(run_public_id),
            crate::schema::runs::project_id.eq(input.project_id),
            crate::schema::runs::trigger_event.eq(input.trigger.event()),
            crate::schema::runs::ref_name.eq(&input.ref_name),
            crate::schema::runs::head_sha.eq(&input.head_sha),
            crate::schema::runs::base_sha.eq(input.trigger.base_sha()),
            crate::schema::runs::pr_number.eq(input.trigger.pr_number()),
            crate::schema::runs::actor.eq(&input.actor),
            crate::schema::runs::state.eq(crate::types::ci::RunState::Pending),
            crate::schema::runs::cancel_reason.eq(None::<crate::types::ci::RunCancelReason>),
            crate::schema::runs::version.eq(one),
            crate::schema::runs::github_check_run_id.eq(None::<crate::types::PositiveBigint>),
            crate::schema::runs::created_at.eq(now),
            crate::schema::runs::started_at.eq(None::<time::OffsetDateTime>),
            crate::schema::runs::finished_at.eq(None::<time::OffsetDateTime>),
            crate::schema::runs::updated_at.eq(now),
        ))
        .returning(RunRow::as_select())
        .get_one(connection)
        .await?;
    let run = RunRecord::from_row(run_row)?;
    let jobs = insert_queued_jobs(connection, run.id, &input.jobs).await?;
    notify_run_changed(connection, run.id).await?;
    Ok(CreateRunOutcome::Created(Box::new(RunWithJobs { run, jobs })))
}

pub async fn find_matching_webhook_run(
    connection: &mut crate::ReadConnection<'_>,
    input: &CreateRunInput,
) -> Result<Option<crate::types::RunId>, crate::Error> {
    let event = input.trigger.event();
    if !event.is_github_webhook() {
        return Ok(None);
    }
    let run_id: Option<crate::types::RunId> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(input.project_id))
        .filter(crate::schema::runs::head_sha.eq(&input.head_sha))
        .filter(crate::schema::runs::trigger_event.eq(event))
        .filter(crate::schema::runs::ref_name.eq(&input.ref_name))
        .filter(crate::schema::runs::base_sha.is_not_distinct_from(input.trigger.base_sha()))
        .filter(crate::schema::runs::pr_number.is_not_distinct_from(input.trigger.pr_number()))
        .select(crate::schema::runs::id)
        .order(crate::schema::runs::id.asc())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next();
    Ok(run_id)
}

pub async fn get_run(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<RunWithJobs>, crate::Error> {
    let run_row: Option<RunRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(run_row) = run_row else {
        return Ok(None);
    };
    let run = RunRecord::from_row(run_row)?;
    let job_rows: Vec<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .select(JobRow::as_select())
        .order(crate::schema::jobs::id.asc())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    let jobs: Vec<JobRecord> =
        job_rows.into_iter().map(JobRecord::from_row).collect::<Result<_, _>>()?;
    Ok(Some(RunWithJobs { run, jobs }))
}

const WATCH_RUNS_BATCH_MAX: usize = 64;

#[expect(
    clippy::as_conversions,
    reason = "widening u16 bounds in const assert where From is not const"
)]
const _: () = assert!(WATCH_RUNS_BATCH_MAX * (RUN_JOBS_MAX as usize) <= (u16::MAX as usize));

pub async fn read_runs_for_watch(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<RunWithJobs>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(
        u16::try_from(run_ids.len()).is_ok(),
        "read_runs_for_watch exceeded u16::MAX keys: {}",
        run_ids.len()
    );
    let limit =
        u16::try_from(run_ids.len()).unwrap_or_else(|_| unreachable!("checked <= u16::MAX"));
    let run_rows: Vec<RunRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq_any(run_ids))
        .select(RunRow::as_select())
        .load_at_most(connection, limit)
        .await?;
    let mut jobs_by_run: std::collections::BTreeMap<crate::types::RunId, Vec<JobRecord>> =
        std::collections::BTreeMap::new();
    for chunk in run_rows.chunks(WATCH_RUNS_BATCH_MAX) {
        let batch_ids: Vec<crate::types::RunId> = chunk.iter().map(|row| row.id).collect();
        let jobs_limit = u16::try_from(batch_ids.len())
            .unwrap_or_else(|_| unreachable!("chunk <= WATCH_RUNS_BATCH_MAX"))
            .checked_mul(RUN_JOBS_MAX)
            .unwrap_or_else(|| unreachable!("WATCH_RUNS_BATCH_MAX * RUN_JOBS_MAX <= u16::MAX"));
        let job_rows: Vec<JobRow> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq_any(&batch_ids))
            .select(JobRow::as_select())
            .order((crate::schema::jobs::run_id.asc(), crate::schema::jobs::id.asc()))
            .load_at_most(connection, jobs_limit)
            .await?;
        for job_row in job_rows {
            let job = JobRecord::from_row(job_row)?;
            jobs_by_run.entry(job.run_id).or_default().push(job);
        }
    }
    let mut results = Vec::with_capacity(run_rows.len());
    for run_row in run_rows {
        let run = RunRecord::from_row(run_row)?;
        let jobs = jobs_by_run.remove(&run.id).unwrap_or_default();
        results.push(RunWithJobs { run, jobs });
    }
    Ok(results)
}

pub async fn list_runs(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    before_id: Option<crate::types::RunId>,
    limit: std::num::NonZeroU16,
) -> Result<crate::Page<RunRecord>, crate::Error> {
    assert!(
        limit.get() <= LIST_RUNS_LIMIT_MAX,
        "list_runs limit {} exceeds {}",
        limit.get(),
        LIST_RUNS_LIMIT_MAX,
    );
    let mut query = crate::schema::runs::table
        .select(RunRow::as_select())
        .order(crate::schema::runs::id.desc())
        .into_boxed();
    if let Some(project_id) = project_id {
        query = query.filter(crate::schema::runs::project_id.eq(project_id));
    }
    if let Some(cursor) = before_id {
        query = query.filter(crate::schema::runs::id.lt(cursor));
    }
    let page: crate::Page<RunRow> = query.load_page(connection, limit).await?;
    assert!(page.rows().len() <= usize::from(limit.get()));
    if page.more_after().is_some() {
        assert_eq!(page.rows().len(), usize::from(limit.get()));
    }
    if let (Some(cursor), Some(first)) = (before_id, page.rows().first()) {
        assert!(first.id < cursor, "first run id must be below cursor");
    }
    for pair in page.rows().windows(2) {
        assert!(pair[0].id > pair[1].id, "runs must be strictly descending by id");
    }
    page.try_map(RunRecord::from_row)
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CancelRunOutcome {
    Cancelled(Box<RunWithJobs>),
    AlreadyTerminal,
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CancelRunDetailedOutcome {
    Cancelled { run: Box<RunWithJobs>, newly_cancelled: Vec<JobRecord> },
    AlreadyTerminal,
    NotFound,
}

#[cfg(feature = "testing")]
pub async fn cancel_run(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    reason: crate::types::ci::RunCancelReason,
) -> Result<CancelRunOutcome, crate::Error> {
    Ok(match cancel_run_detailed(connection, run_id, reason).await? {
        CancelRunDetailedOutcome::Cancelled { run, .. } => CancelRunOutcome::Cancelled(run),
        CancelRunDetailedOutcome::AlreadyTerminal => CancelRunOutcome::AlreadyTerminal,
        CancelRunDetailedOutcome::NotFound => CancelRunOutcome::NotFound,
    })
}

pub async fn cancel_run_detailed(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    reason: crate::types::ci::RunCancelReason,
) -> Result<CancelRunDetailedOutcome, crate::Error> {
    cancel_run_with_summary(connection, run_id, reason, None).await
}

async fn cancel_run_with_summary(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    reason: crate::types::ci::RunCancelReason,
    summary: Option<&crate::types::ci::SummaryMarkdown>,
) -> Result<CancelRunDetailedOutcome, crate::Error> {
    let now = connection.now();
    let run_row: Option<RunRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(run_row) = run_row else {
        return Ok(CancelRunDetailedOutcome::NotFound);
    };
    let run = RunRecord::from_row(run_row)?;
    if run.lifecycle.is_terminal() {
        return Ok(CancelRunDetailedOutcome::AlreadyTerminal);
    }
    let next_version = next_run_version(run.version)?;
    let updated_run_row: RunRow = diesel::update(
        crate::schema::runs::table.filter(crate::schema::runs::id.eq(run_id)).filter(
            crate::schema::runs::state
                .eq_any([crate::types::ci::RunState::Pending, crate::types::ci::RunState::Running]),
        ),
    )
    .set((
        crate::schema::runs::state.eq(crate::types::ci::RunState::Cancelled),
        crate::schema::runs::cancel_reason.eq(Some(reason)),
        crate::schema::runs::finished_at.eq(Some(now.get())),
        crate::schema::runs::version.eq(next_version),
        crate::schema::runs::updated_at.eq(now),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;

    let cancelled_rows: Vec<JobRow> = diesel::update(
        crate::schema::jobs::table.filter(crate::schema::jobs::run_id.eq(run_id)).filter(
            crate::schema::jobs::state.eq_any([
                crate::types::ci::JobState::Queued,
                crate::types::ci::JobState::Leased,
                crate::types::ci::JobState::Running,
                crate::types::ci::JobState::Stopping,
            ]),
        ),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::ci::JobState::Cancelled),
        crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::finished_at.eq(Some(now.get())),
        summary.map(|summary| crate::schema::jobs::summary_markdown.eq(Some(summary))),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_select())
    .get_at_most(connection, RUN_JOBS_MAX)
    .await?;
    let newly_cancelled: Vec<JobRecord> =
        cancelled_rows.into_iter().map(JobRecord::from_row).collect::<Result<_, _>>()?;

    let job_rows: Vec<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .select(JobRow::as_select())
        .order(crate::schema::jobs::id.asc())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    assert!(newly_cancelled.len() <= job_rows.len(), "cancelled more jobs than exist in run");
    let jobs: Vec<JobRecord> =
        job_rows.into_iter().map(JobRecord::from_row).collect::<Result<_, _>>()?;
    notify_run_changed(connection, run_id).await?;
    Ok(CancelRunDetailedOutcome::Cancelled {
        run: Box::new(RunWithJobs { run: RunRecord::from_row(updated_run_row)?, jobs }),
        newly_cancelled,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupersededRun {
    pub run: Box<RunWithJobs>,
    pub newly_cancelled: Vec<JobRecord>,
    pub jobs_to_neutralize: Vec<crate::types::JobId>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct WebhookRunRef {
    id: crate::types::RunId,
    project_id: crate::types::ProjectId,
    trigger_event: crate::types::ci::RunTriggerEvent,
    ref_name: crate::types::ci::GitRefName,
    head_sha: crate::types::ci::GitCommit,
    pr_number: Option<crate::types::PositiveInteger>,
    #[diesel(select_expression = crate::schema::projects::default_branch)]
    default_branch: crate::types::NonEmptyText,
}

const HEADS_REF_PREFIX: &str = "refs/heads/";
const BRANCH_REF_MAX_BYTES: usize = HEADS_REF_PREFIX.len() + 255;
const OPEN_PRS_PER_BRANCH_MAX: usize = 256;

const _: () = assert!(BRANCH_REF_MAX_BYTES > HEADS_REF_PREFIX.len());
const _: () = assert!(OPEN_PRS_PER_BRANCH_MAX > 0);

fn assert_branch_ref(branch_ref: &str) {
    assert!(branch_ref.starts_with(HEADS_REF_PREFIX));
    assert!(branch_ref.len() > HEADS_REF_PREFIX.len());
    assert!(branch_ref.len() <= BRANCH_REF_MAX_BYTES);
}

pub async fn branch_has_open_pull_request(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    branch_ref: &str,
) -> Result<bool, crate::Error> {
    assert_branch_ref(branch_ref);
    let found: Vec<crate::types::PositiveInteger> = crate::schema::github_open_pull_requests::table
        .filter(crate::schema::github_open_pull_requests::project_id.eq(project_id))
        .filter(crate::schema::github_open_pull_requests::head_ref.eq(branch_ref))
        .select(crate::schema::github_open_pull_requests::pr_number)
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    Ok(!found.is_empty())
}

pub async fn record_open_pull_request(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    pr_number: crate::types::PositiveInteger,
    head_ref: Option<&str>,
) -> Result<(), crate::Error> {
    let remembered: Option<String> = if head_ref.is_none() {
        let pr_ref = format!("refs/pull/{}/head", *pr_number);
        let found: Option<String> = crate::schema::github_ref_heads::table
            .find((project_id, pr_ref.as_str()))
            .select(crate::schema::github_ref_heads::source_ref)
            .load_at_most_one(connection)
            .await?;
        found.filter(|source| source.starts_with(HEADS_REF_PREFIX))
    } else {
        None
    };
    let Some(resolved_ref) = head_ref.or(remembered.as_deref()) else {
        return Ok(());
    };
    assert_branch_ref(resolved_ref);
    upsert_open_pull_request(connection, project_id, pr_number, resolved_ref).await
}

async fn upsert_open_pull_request(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    pr_number: crate::types::PositiveInteger,
    head_ref: &str,
) -> Result<(), crate::Error> {
    assert_branch_ref(head_ref);
    diesel::insert_into(crate::schema::github_open_pull_requests::table)
        .values((
            crate::schema::github_open_pull_requests::project_id.eq(project_id),
            crate::schema::github_open_pull_requests::pr_number.eq(pr_number),
            crate::schema::github_open_pull_requests::head_ref.eq(head_ref),
        ))
        .on_conflict((
            crate::schema::github_open_pull_requests::project_id,
            crate::schema::github_open_pull_requests::pr_number,
        ))
        .do_update()
        .set(
            crate::schema::github_open_pull_requests::head_ref
                .eq(diesel::upsert::excluded(crate::schema::github_open_pull_requests::head_ref)),
        )
        .execute_one(connection)
        .await?;
    Ok(())
}

pub async fn close_open_pull_request(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    pr_number: crate::types::PositiveInteger,
) -> Result<(), crate::Error> {
    let deleted = diesel::delete(
        crate::schema::github_open_pull_requests::table
            .filter(crate::schema::github_open_pull_requests::project_id.eq(project_id))
            .filter(crate::schema::github_open_pull_requests::pr_number.eq(pr_number)),
    )
    .execute_at_most(connection, 1)
    .await?;
    assert!(deleted <= 1);
    Ok(())
}

pub async fn close_open_pull_requests_for_branch(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    branch_ref: &str,
) -> Result<(), crate::Error> {
    assert_branch_ref(branch_ref);
    let deleted = diesel::delete(
        crate::schema::github_open_pull_requests::table
            .filter(crate::schema::github_open_pull_requests::project_id.eq(project_id))
            .filter(crate::schema::github_open_pull_requests::head_ref.eq(branch_ref)),
    )
    .execute_at_most(connection, OPEN_PRS_PER_BRANCH_MAX)
    .await?;
    assert!(deleted <= OPEN_PRS_PER_BRANCH_MAX);
    Ok(())
}

pub async fn uncover_push_run(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<(), crate::Error> {
    let deleted = diesel::delete(
        crate::schema::github_covered_push_runs::table
            .filter(crate::schema::github_covered_push_runs::push_run_id.eq(run_id)),
    )
    .execute_at_most(connection, 1)
    .await?;
    assert!(deleted <= 1);
    Ok(())
}

async fn is_push_run_covered_by_pr(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<bool, crate::Error> {
    let found: Option<crate::types::RunId> = crate::schema::github_covered_push_runs::table
        .find(run_id)
        .select(crate::schema::github_covered_push_runs::pr_run_id)
        .load_at_most_one(connection)
        .await?;
    Ok(found.is_some())
}

async fn cancel_same_commit_push_runs_for_pr(
    connection: &mut crate::WriteConnection<'_>,
    replacing: &WebhookRunRef,
    source_ref: &str,
    pr_number: crate::types::PositiveInteger,
) -> Result<Vec<SupersededRun>, crate::Error> {
    assert_eq!(replacing.trigger_event, crate::types::ci::RunTriggerEvent::PullRequest);
    assert_branch_ref(source_ref);
    let default_ref = format!("{HEADS_REF_PREFIX}{}", &*replacing.default_branch);
    assert_ne!(source_ref, default_ref);
    let Ok(push_ref_name) = crate::types::ci::GitRefName::parse(source_ref) else {
        return Ok(Vec::new());
    };
    let now = connection.now();
    let push_run_ids: Vec<crate::types::RunId> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(replacing.project_id))
        .filter(crate::schema::runs::trigger_event.eq(crate::types::ci::RunTriggerEvent::Push))
        .filter(crate::schema::runs::ref_name.eq(&push_ref_name))
        .filter(crate::schema::runs::head_sha.eq(&replacing.head_sha))
        .filter(
            crate::schema::runs::state
                .eq_any([crate::types::ci::RunState::Pending, crate::types::ci::RunState::Running]),
        )
        .select(crate::schema::runs::id)
        .order(crate::schema::runs::id.asc())
        .load_up_to(connection, SUPERSEDED_RUNS_MAX)
        .await?;
    if push_run_ids.is_empty() {
        return Ok(Vec::new());
    }
    let summary = crate::types::ci::SummaryMarkdown::parse(format!(
        "Superseded by run #{} for pull request #{}.",
        *replacing.id, *pr_number,
    ))
    .unwrap_or_else(|error| unreachable!("PR superseded summary is short text: {error}"));
    let mut superseded = Vec::with_capacity(push_run_ids.len());
    for push_run_id in push_run_ids {
        let run_row: RunRow = crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(push_run_id))
            .select(RunRow::as_select())
            .for_update()
            .load_one(connection)
            .await?;
        assert!(
            matches!(
                run_row.state,
                crate::types::ci::RunState::Pending | crate::types::ci::RunState::Running
            ),
            "push run {} was active earlier in this serializable transaction",
            *push_run_id,
        );
        let inserted = diesel::insert_into(crate::schema::github_covered_push_runs::table)
            .values((
                crate::schema::github_covered_push_runs::push_run_id.eq(push_run_id),
                crate::schema::github_covered_push_runs::pr_run_id.eq(replacing.id),
            ))
            .on_conflict(crate::schema::github_covered_push_runs::push_run_id)
            .do_nothing()
            .execute_at_most(connection, 1)
            .await?;
        let newly_covered = inserted == 1;
        let cancelled_rows: Vec<JobRow> = diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::run_id.eq(push_run_id))
                .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::ci::JobState::Cancelled),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::summary_markdown.eq(Some(&summary)),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .returning(JobRow::as_select())
        .get_at_most(connection, RUN_JOBS_MAX)
        .await?;
        let newly_cancelled: Vec<JobRecord> =
            cancelled_rows.into_iter().map(JobRecord::from_row).collect::<Result<_, _>>()?;
        for job in &newly_cancelled {
            assert!(
                matches!(job.lifecycle, JobLifecycle::Cancelled { leased_by: None, .. }),
                "superseded queued push job {} must not have been leased",
                *job.id,
            );
        }
        let job_rows: Vec<JobRow> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(push_run_id))
            .select(JobRow::as_select())
            .order(crate::schema::jobs::id.asc())
            .load_at_most(connection, RUN_JOBS_MAX)
            .await?;
        let jobs: Vec<JobRecord> =
            job_rows.into_iter().map(JobRecord::from_row).collect::<Result<_, _>>()?;
        let any_active = jobs.iter().any(|job| !job.lifecycle.is_terminal());
        let jobs_to_neutralize: Vec<crate::types::JobId> = if newly_covered {
            jobs.iter()
                .filter(|job| {
                    if !job.lifecycle.is_terminal() || job.github_check_run_id.is_none() {
                        return false;
                    }
                    if matches!(job.lifecycle, JobLifecycle::Succeeded { .. }) {
                        return false;
                    }
                    if !any_active && matches!(job.lifecycle, JobLifecycle::Cancelled { .. }) {
                        return false;
                    }
                    !newly_cancelled.iter().any(|cancelled| cancelled.id == job.id)
                })
                .map(|job| job.id)
                .collect()
        } else {
            Vec::new()
        };
        if !any_active {
            let next_version = next_run_version(run_row.version)?;
            let updated_run_row: RunRow = diesel::update(
                crate::schema::runs::table
                    .filter(crate::schema::runs::id.eq(push_run_id))
                    .filter(crate::schema::runs::state.eq(run_row.state))
                    .filter(crate::schema::runs::version.eq(run_row.version)),
            )
            .set((
                crate::schema::runs::state.eq(crate::types::ci::RunState::Cancelled),
                crate::schema::runs::cancel_reason
                    .eq(Some(crate::types::ci::RunCancelReason::Superseded)),
                crate::schema::runs::finished_at.eq(Some(now.get())),
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?;
            assert_eq!(updated_run_row.state, crate::types::ci::RunState::Cancelled);
            assert_eq!(updated_run_row.version, next_version);
            notify_run_changed(connection, push_run_id).await?;
            superseded.push(SupersededRun {
                run: Box::new(RunWithJobs { run: RunRecord::from_row(updated_run_row)?, jobs }),
                newly_cancelled,
                jobs_to_neutralize,
            });
        } else if !newly_cancelled.is_empty() {
            let updated_run_row = update_run_version_locked(connection, &run_row).await?;
            notify_run_changed(connection, push_run_id).await?;
            superseded.push(SupersededRun {
                run: Box::new(RunWithJobs { run: RunRecord::from_row(updated_run_row)?, jobs }),
                newly_cancelled,
                jobs_to_neutralize,
            });
        } else if !jobs_to_neutralize.is_empty() {
            superseded.push(SupersededRun {
                run: Box::new(RunWithJobs { run: RunRecord::from_row(run_row)?, jobs }),
                newly_cancelled,
                jobs_to_neutralize,
            });
        }
    }
    Ok(superseded)
}

async fn record_webhook_ref(
    connection: &mut crate::WriteConnection<'_>,
    run: &WebhookRunRef,
    event_ref: &str,
    source: &str,
) -> Result<(), crate::Error> {
    let mut observed = vec![(source, Some(&run.head_sha))];
    if event_ref != source {
        observed.push((event_ref, None));
    }
    let tips: Vec<_> = observed
        .iter()
        .map(|&(name, sha)| {
            (
                crate::schema::github_ref_heads::project_id.eq(run.project_id),
                crate::schema::github_ref_heads::ref_name.eq(name),
                crate::schema::github_ref_heads::source_ref.eq(source),
                crate::schema::github_ref_heads::head_sha.eq(sha),
            )
        })
        .collect();
    diesel::insert_into(crate::schema::github_ref_heads::table)
        .values(&tips)
        .on_conflict((
            crate::schema::github_ref_heads::project_id,
            crate::schema::github_ref_heads::ref_name,
        ))
        .do_update()
        .set((
            crate::schema::github_ref_heads::source_ref
                .eq(diesel::upsert::excluded(crate::schema::github_ref_heads::source_ref)),
            crate::schema::github_ref_heads::head_sha
                .eq(diesel::upsert::excluded(crate::schema::github_ref_heads::head_sha)),
        ))
        .execute_exact(connection, tips.len())
        .await?;

    let additional_refs: Vec<_> = observed
        .into_iter()
        .filter(|&(name, _)| name != run.ref_name.as_str())
        .map(|(name, _)| {
            (
                crate::schema::github_run_refs::run_id.eq(run.id),
                crate::schema::github_run_refs::ref_name.eq(name),
            )
        })
        .collect();
    if !additional_refs.is_empty() {
        diesel::insert_into(crate::schema::github_run_refs::table)
            .values(&additional_refs)
            .on_conflict_do_nothing()
            .execute_at_most(connection, additional_refs.len())
            .await?;
    }
    Ok(())
}

pub async fn observe_webhook_ref(
    connection: &mut crate::WriteConnection<'_>,
    replacing_run_id: crate::types::RunId,
    event_ref: &crate::types::ci::GitRefName,
    source_ref: Option<&str>,
) -> Result<Vec<SupersededRun>, crate::Error> {
    let replacing = crate::schema::runs::table
        .inner_join(crate::schema::projects::table)
        .filter(crate::schema::runs::id.eq(replacing_run_id))
        .filter(
            crate::schema::runs::trigger_event
                .eq_any(crate::types::ci::RunTriggerEvent::GITHUB_WEBHOOK),
        )
        .select(WebhookRunRef::as_select())
        .load_one(connection)
        .await?;
    let event_ref = event_ref.as_str();
    let remembered_source: Option<String> =
        if source_ref.is_none() && event_ref.starts_with("refs/pull/") {
            crate::schema::github_ref_heads::table
                .find((replacing.project_id, event_ref))
                .select(crate::schema::github_ref_heads::source_ref)
                .load_at_most_one(connection)
                .await?
        } else {
            None
        };
    let source = source_ref.or(remembered_source.as_deref()).unwrap_or(event_ref);
    record_webhook_ref(connection, &replacing, event_ref, source).await?;
    if replacing.trigger_event == crate::types::ci::RunTriggerEvent::PullRequest
        && let Some(pr_number) = replacing.pr_number
        && source.starts_with("refs/heads/")
    {
        upsert_open_pull_request(connection, replacing.project_id, pr_number, source).await?;
    }
    let default_ref = format!("refs/heads/{}", &*replacing.default_branch);
    if source == default_ref {
        return Ok(Vec::new());
    }

    let source_head = diesel::alias!(crate::schema::github_ref_heads as source_head);
    let affected_names = crate::schema::github_ref_heads::table
        .filter(crate::schema::github_ref_heads::project_id.eq(replacing.project_id))
        .filter(crate::schema::github_ref_heads::source_ref.eq(source))
        .select(crate::schema::github_ref_heads::ref_name);
    let affected_runs = crate::schema::github_run_refs::table
        .filter(crate::schema::github_run_refs::ref_name.eq_any(affected_names))
        .select(crate::schema::github_run_refs::run_id);
    let moved_head = crate::schema::github_ref_heads::table
        .inner_join(
            source_head.on(source_head
                .field(crate::schema::github_ref_heads::project_id)
                .eq(crate::schema::github_ref_heads::project_id)
                .and(
                    source_head
                        .field(crate::schema::github_ref_heads::ref_name)
                        .eq(crate::schema::github_ref_heads::source_ref),
                )),
        )
        .filter(crate::schema::github_ref_heads::project_id.eq(replacing.project_id))
        .filter(
            crate::schema::github_ref_heads::ref_name.eq(crate::schema::github_run_refs::ref_name),
        )
        .filter(
            source_head
                .field(crate::schema::github_ref_heads::head_sha)
                .ne(crate::schema::runs::head_sha.nullable()),
        );
    let run_refs = crate::schema::github_run_refs::table
        .filter(crate::schema::github_run_refs::run_id.eq(crate::schema::runs::id));
    let protected_refs = run_refs.filter(
        crate::schema::github_run_refs::ref_name
            .eq(default_ref)
            .or(diesel::dsl::not(diesel::dsl::exists(moved_head))),
    );
    let queued_run_ids: Vec<crate::types::RunId> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(replacing.project_id))
        .filter(crate::schema::runs::head_sha.ne(&replacing.head_sha))
        .filter(crate::schema::runs::id.eq_any(affected_runs))
        .filter(diesel::dsl::not(diesel::dsl::exists(protected_refs)))
        .filter(crate::schema::runs::id.lt(replacing_run_id))
        .filter(
            crate::schema::runs::trigger_event
                .eq_any(crate::types::ci::RunTriggerEvent::GITHUB_WEBHOOK),
        )
        .filter(
            crate::schema::runs::state
                .eq_any([crate::types::ci::RunState::Pending, crate::types::ci::RunState::Running]),
        )
        .filter(diesel::dsl::not(diesel::dsl::exists(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::run_id.eq(crate::schema::runs::id))
                .filter(crate::schema::jobs::state.eq_any([
                    crate::types::ci::JobState::Leased,
                    crate::types::ci::JobState::Running,
                    crate::types::ci::JobState::Stopping,
                ])),
        )))
        .select(crate::schema::runs::id)
        .order(crate::schema::runs::id.asc())
        .load_up_to(connection, SUPERSEDED_RUNS_MAX)
        .await?;
    let summary = crate::types::ci::SummaryMarkdown::parse(format!(
        "Superseded by run #{} for newer commit `{}`.",
        *replacing_run_id,
        replacing.head_sha.as_str(),
    ))
    .unwrap_or_else(|error| unreachable!("superseded summary is short text: {error}"));
    let mut superseded = Vec::with_capacity(queued_run_ids.len());
    for run_id in queued_run_ids {
        let outcome = cancel_run_with_summary(
            connection,
            run_id,
            crate::types::ci::RunCancelReason::Superseded,
            Some(&summary),
        )
        .await?;
        let CancelRunDetailedOutcome::Cancelled { run, newly_cancelled } = outcome else {
            unreachable!("run {} was active earlier in this serializable transaction", *run_id);
        };
        for job in &newly_cancelled {
            assert!(
                matches!(job.lifecycle, JobLifecycle::Cancelled { leased_by: None, .. }),
                "superseded job {} must not have been leased",
                *job.id,
            );
        }
        superseded.push(SupersededRun { run, newly_cancelled, jobs_to_neutralize: Vec::new() });
    }
    if replacing.trigger_event == crate::types::ci::RunTriggerEvent::PullRequest
        && let Some(pr_number) = replacing.pr_number
        && source.starts_with("refs/heads/")
    {
        superseded.extend(
            cancel_same_commit_push_runs_for_pr(connection, &replacing, source, pr_number).await?,
        );
    }
    Ok(superseded)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeasedJob {
    pub job: JobRecord,
    pub run: RunRecord,
    pub run_started: bool,
    pub worker_name: crate::types::ci::WorkerName,
    pub queued_at: time::OffsetDateTime,
    pub lease_id: crate::types::LeaseId,
    pub lease_expires_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum LeaseJobOutcome {
    Leased(Box<LeasedJob>),
    NoEligibleJob,
    WorkerNotEligible,
    AtCapacity,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct SucceededDependencyRow {
    run_id: crate::types::RunId,
    name: crate::types::ci::JobName,
    finished_at: Option<time::OffsetDateTime>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Diesel projection of workers table capability and control columns"
)]
#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerLeaseEligibilityRow {
    name: crate::types::ci::WorkerName,
    status: crate::types::ci::WorkerStatus,
    arch: crate::types::ci::WorkerArch,
    cap_nix: bool,
    cap_nix_eval_jobs: bool,
    cap_fuzz: Option<bool>,
    labels: crate::types::ci::Labels,
    max_concurrency: crate::types::ci::MaxConcurrency,
    paused: bool,
    accepting_work: bool,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct ActiveJobKindRow {
    kind: crate::types::ci::JobKind,
}

const BATCH_CONCURRENCY_MAX: usize = 1;

async fn find_eligible_candidate(
    connection: &mut crate::WriteConnection<'_>,
    worker: &WorkerLeaseEligibilityRow,
    candidates: Vec<JobRow>,
) -> Result<Option<(JobRow, Option<time::OffsetDateTime>)>, crate::Error> {
    assert!(candidates.len() <= usize::from(RUN_JOBS_MAX));
    assert_eq!(worker.status, crate::types::ci::WorkerStatus::Online);
    assert!(!worker.paused);
    assert!(worker.accepting_work);
    let mut dep_candidates: Vec<JobRow> = Vec::new();
    let mut fallback_no_deps: Option<JobRow> = None;
    for candidate in candidates {
        assert_eq!(candidate.state, crate::types::ci::JobState::Queued);
        assert_eq!(candidate.required_arch, worker.arch);
        let capability_ok = match candidate.kind {
            crate::types::ci::JobKind::NixEval => worker.cap_nix_eval_jobs,
            crate::types::ci::JobKind::NixBuild => worker.cap_nix,
            crate::types::ci::JobKind::Step => true,
            crate::types::ci::JobKind::Fuzz => worker.cap_fuzz.unwrap_or(false),
            crate::types::ci::JobKind::Mutation => false,
        };
        if !capability_ok {
            continue;
        }
        if !worker.labels.contains_all(&candidate.required_labels) {
            continue;
        }
        if candidate.depends_on.as_slice().is_empty() {
            fallback_no_deps = Some(candidate);
            break;
        }
        dep_candidates.push(candidate);
    }
    if dep_candidates.is_empty() {
        return Ok(fallback_no_deps.map(|candidate| (candidate, None)));
    }
    let mut dep_names_by_run: std::collections::BTreeMap<
        crate::types::RunId,
        std::collections::BTreeSet<&crate::types::ci::JobName>,
    > = std::collections::BTreeMap::new();
    for candidate in &dep_candidates {
        let names = dep_names_by_run.entry(candidate.run_id).or_default();
        for dep_name in candidate.depends_on.as_slice() {
            names.insert(dep_name);
        }
    }
    let run_ids: Vec<crate::types::RunId> = dep_names_by_run.keys().copied().collect();
    let mut succeeded_deps: std::collections::BTreeMap<
        crate::types::RunId,
        std::collections::BTreeMap<crate::types::ci::JobName, time::OffsetDateTime>,
    > = std::collections::BTreeMap::new();
    for batch_run_ids in run_ids.chunks(WATCH_RUNS_BATCH_MAX) {
        let mut batch_dep_names: std::collections::BTreeSet<&crate::types::ci::JobName> =
            std::collections::BTreeSet::new();
        for run_id in batch_run_ids {
            if let Some(names) = dep_names_by_run.get(run_id) {
                batch_dep_names.extend(names.iter().copied());
            }
        }
        let dep_names_vec: Vec<&crate::types::ci::JobName> = batch_dep_names.into_iter().collect();
        assert_ne!(dep_names_vec.len(), 0);
        let jobs_limit = u16::try_from(batch_run_ids.len())
            .unwrap_or_else(|_| unreachable!("chunk <= WATCH_RUNS_BATCH_MAX"))
            .checked_mul(RUN_JOBS_MAX)
            .unwrap_or_else(|| unreachable!("WATCH_RUNS_BATCH_MAX * RUN_JOBS_MAX <= u16::MAX"));
        let dep_rows: Vec<SucceededDependencyRow> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq_any(batch_run_ids))
            .filter(crate::schema::jobs::name.eq_any(&dep_names_vec))
            .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Succeeded))
            .select(SucceededDependencyRow::as_select())
            .load_at_most(connection, jobs_limit)
            .await?;
        for row in dep_rows {
            let finished_at = row.finished_at.unwrap_or_else(|| {
                unreachable!("succeeded dependency jobs must have finished_at set")
            });
            let previous =
                succeeded_deps.entry(row.run_id).or_default().insert(row.name, finished_at);
            assert!(previous.is_none(), "jobs (run_id, name) must be unique");
        }
    }
    for candidate in dep_candidates {
        assert_ne!(candidate.depends_on.as_slice(), []);
        let Some(run_deps) = succeeded_deps.get(&candidate.run_id) else {
            continue;
        };
        if !candidate.depends_on.as_slice().iter().all(|name| run_deps.contains_key(name)) {
            continue;
        }
        let deps_finished_at = candidate
            .depends_on
            .as_slice()
            .iter()
            .map(|name| *run_deps.get(name).unwrap_or_else(|| unreachable!()))
            .max();
        assert!(deps_finished_at.is_some());
        return Ok(Some((candidate, deps_finished_at)));
    }
    Ok(fallback_no_deps.map(|candidate| (candidate, None)))
}

async fn load_queued_candidates(
    connection: &mut crate::WriteConnection<'_>,
    worker_arch: crate::types::ci::WorkerArch,
    mode: crate::types::ProjectMode,
    kinds: &[crate::types::ci::JobKind],
    limit: std::num::NonZeroU16,
) -> Result<Vec<JobRow>, crate::Error> {
    assert!(limit.get() <= RUN_JOBS_MAX);
    assert!(!kinds.is_empty(), "load_queued_candidates requires at least one job kind");
    let priority = diesel::dsl::case_when(
        crate::schema::jobs::created_at.lt(connection.now().get() - time::Duration::HOUR),
        crate::types::ci::RunPriority::High.into_sql::<crate::schema::sql_types::RunPriority>(),
    )
    .otherwise(crate::schema::runs::priority);
    let base = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued))
        .filter(crate::schema::jobs::kind.eq_any(kinds))
        .filter(crate::schema::jobs::required_arch.eq(worker_arch))
        .filter(
            crate::schema::runs::state
                .eq_any([crate::types::ci::RunState::Pending, crate::types::ci::RunState::Running]),
        )
        .order((
            priority.asc(),
            crate::schema::jobs::created_at.asc(),
            crate::schema::jobs::id.asc(),
        ));
    let rows = match mode {
        crate::types::ProjectMode::Gate => {
            base.filter(
                crate::schema::projects::mode
                    .is_null()
                    .or(crate::schema::projects::mode.eq(crate::types::ProjectMode::Gate)),
            )
            .select(JobRow::as_select())
            .load_up_to(connection, limit)
            .await?
        },
        crate::types::ProjectMode::Shadow => {
            base.filter(crate::schema::projects::mode.eq(crate::types::ProjectMode::Shadow))
                .select(JobRow::as_select())
                .load_up_to(connection, limit)
                .await?
        },
    };
    assert!(rows.len() <= usize::from(limit.get()));
    Ok(rows)
}

async fn find_eligible_for_kinds(
    connection: &mut crate::WriteConnection<'_>,
    worker: &WorkerLeaseEligibilityRow,
    kinds: &[crate::types::ci::JobKind],
    limit: std::num::NonZeroU16,
) -> Result<Option<(JobRow, Option<time::OffsetDateTime>)>, crate::Error> {
    let gating_candidates = load_queued_candidates(
        connection,
        worker.arch,
        crate::types::ProjectMode::Gate,
        kinds,
        limit,
    )
    .await?;
    if let Some(candidate) = find_eligible_candidate(connection, worker, gating_candidates).await? {
        return Ok(Some(candidate));
    }
    let shadow_candidates = load_queued_candidates(
        connection,
        worker.arch,
        crate::types::ProjectMode::Shadow,
        kinds,
        limit,
    )
    .await?;
    find_eligible_candidate(connection, worker, shadow_candidates).await
}

pub async fn lease_next_job(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_ttl: LeaseTtl,
) -> Result<LeaseJobOutcome, crate::Error> {
    let now = connection.now();
    let worker: Option<WorkerLeaseEligibilityRow> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(WorkerLeaseEligibilityRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(worker) = worker else {
        return Ok(LeaseJobOutcome::WorkerNotEligible);
    };
    if worker.status != crate::types::ci::WorkerStatus::Online
        || worker.paused
        || !worker.accepting_work
    {
        return Ok(LeaseJobOutcome::WorkerNotEligible);
    }
    let active_states = [
        crate::types::ci::JobState::Leased,
        crate::types::ci::JobState::Running,
        crate::types::ci::JobState::Stopping,
    ];
    let active_kinds: Vec<ActiveJobKindRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::state.eq_any(active_states))
        .select(ActiveJobKindRow::as_select())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    let active_ci_leases = active_kinds.iter().filter(|row| !row.kind.is_batch()).count();
    let active_batch_leases = active_kinds.iter().filter(|row| row.kind.is_batch()).count();
    let ci_limit = usize::try_from(worker.max_concurrency.get())
        .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"));
    let has_ci_capacity = active_ci_leases < ci_limit;
    let has_batch_capacity =
        worker.cap_fuzz.unwrap_or(false) && active_batch_leases < BATCH_CONCURRENCY_MAX;
    if !has_ci_capacity && !has_batch_capacity {
        return Ok(LeaseJobOutcome::AtCapacity);
    }

    let candidate_limit = std::num::NonZeroU16::new(RUN_JOBS_MAX).unwrap_or_else(|| unreachable!());
    let ci_candidate = find_eligible_for_kinds(
        connection,
        &worker,
        &crate::types::ci::JobKind::CI,
        candidate_limit,
    )
    .await?;
    let chosen = if let Some(ci_job) = ci_candidate {
        if has_ci_capacity {
            Some(ci_job)
        } else {
            return Ok(LeaseJobOutcome::AtCapacity);
        }
    } else if has_batch_capacity {
        find_eligible_for_kinds(
            connection,
            &worker,
            &[crate::types::ci::JobKind::Fuzz],
            candidate_limit,
        )
        .await?
    } else {
        None
    };

    let Some((candidate, deps_finished_at)) = chosen else {
        if !has_ci_capacity {
            return Ok(LeaseJobOutcome::AtCapacity);
        }
        return Ok(LeaseJobOutcome::NoEligibleJob);
    };

    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(candidate.run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_one(connection)
        .await?;
    if !matches!(
        run_row.state,
        crate::types::ci::RunState::Pending | crate::types::ci::RunState::Running
    ) {
        return Ok(LeaseJobOutcome::NoEligibleJob);
    }

    let base_queued_at = if *candidate.attempt == 0 && candidate.github_check_run_id.is_some() {
        candidate.created_at
    } else {
        candidate.updated_at
    };
    let queued_at =
        deps_finished_at.map_or(base_queued_at, |finished| base_queued_at.max(finished));
    let next_lease_raw = (*candidate.lease_id).checked_add(1).ok_or_else(|| {
        crate::Error::Query(diesel::result::Error::DeserializationError("lease_id overflow".into()))
    })?;
    let next_lease_id =
        crate::types::LeaseId::try_from(next_lease_raw).unwrap_or_else(|_| unreachable!());
    let next_lease_stored = crate::types::NonNegativeBigint::try_from(next_lease_raw)
        .unwrap_or_else(|_| unreachable!());
    let next_attempt_raw = (*candidate.attempt).checked_add(1).ok_or_else(|| {
        crate::Error::Query(diesel::result::Error::DeserializationError("attempt overflow".into()))
    })?;
    let next_attempt = crate::types::NonNegativeSmallint::try_from(next_attempt_raw)
        .unwrap_or_else(|_| unreachable!());
    let lease_expires_at = now.get() + lease_ttl.get();

    let leased_row: Option<JobRow> = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(candidate.id))
            .filter(crate::schema::jobs::lease_id.eq(candidate.lease_id))
            .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued)),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::ci::JobState::Leased),
        crate::schema::jobs::attempt.eq(next_attempt),
        crate::schema::jobs::worker_id.eq(Some(worker_id)),
        crate::schema::jobs::lease_id.eq(next_lease_stored),
        crate::schema::jobs::lease_expires_at.eq(Some(lease_expires_at)),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_select())
    .get_at_most_one(connection)
    .await?;

    let Some(leased_row) = leased_row else {
        return Ok(LeaseJobOutcome::NoEligibleJob);
    };
    let job = JobRecord::from_row(leased_row)?;
    assert_eq!(job.run_id, run_row.id);
    let run_started = run_row.state == crate::types::ci::RunState::Pending;
    let updated_run_row = if run_started {
        let next_version = next_run_version(run_row.version)?;
        diesel::update(
            crate::schema::runs::table
                .filter(crate::schema::runs::id.eq(job.run_id))
                .filter(crate::schema::runs::state.eq(crate::types::ci::RunState::Pending)),
        )
        .set((
            crate::schema::runs::state.eq(crate::types::ci::RunState::Running),
            crate::schema::runs::started_at.eq(Some(now.get())),
            crate::schema::runs::version.eq(next_version),
            crate::schema::runs::updated_at.eq(now),
        ))
        .returning(RunRow::as_select())
        .get_one(connection)
        .await?
    } else {
        update_run_version_locked(connection, &run_row).await?
    };
    let run = RunRecord::from_row(updated_run_row)?;
    notify_run_changed(connection, run.id).await?;
    Ok(LeaseJobOutcome::Leased(Box::new(LeasedJob {
        job,
        run,
        run_started,
        worker_name: worker.name,
        queued_at,
        lease_id: next_lease_id,
        lease_expires_at,
    })))
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RenewLeaseOutcome {
    Renewed {
        job: Box<JobRecord>,
        lease_expires_at: time::OffsetDateTime,
        started: Option<crate::types::ci::RunTriggerEvent>,
    },
    Cancelled,
    StaleLease,
}

pub async fn renew_lease(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    lease_ttl: LeaseTtl,
    mark_running: bool,
) -> Result<RenewLeaseOutcome, crate::Error> {
    let now = connection.now();
    let locked_run = if mark_running {
        let Some(run_row) =
            lock_run_for_worker_lease(connection, worker_id, job_id, lease_id).await?
        else {
            return Ok(RenewLeaseOutcome::StaleLease);
        };
        Some(run_row)
    } else {
        None
    };
    let current: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(current) = current else {
        return Ok(RenewLeaseOutcome::StaleLease);
    };
    if matches!(
        current.state,
        crate::types::ci::JobState::Cancelled | crate::types::ci::JobState::Stopping
    ) {
        return Ok(RenewLeaseOutcome::Cancelled);
    }
    let Some(existing_expiry) = current.lease_expires_at else {
        return Ok(RenewLeaseOutcome::StaleLease);
    };
    if existing_expiry <= now.get() {
        return Ok(RenewLeaseOutcome::StaleLease);
    }
    let next_expiry = existing_expiry.max(now.get() + lease_ttl.get());
    if mark_running && current.state == crate::types::ci::JobState::Leased {
        let run_row = locked_run.unwrap_or_else(|| unreachable!("locked_run set for mark_running"));
        let updated: JobRow = diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Leased))
                .filter(crate::schema::jobs::lease_expires_at.gt(now)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::ci::JobState::Running),
            crate::schema::jobs::started_at.eq(Some(now.get())),
            crate::schema::jobs::lease_expires_at.eq(Some(next_expiry)),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .returning(JobRow::as_select())
        .get_one(connection)
        .await?;
        let job = JobRecord::from_row(updated)?;
        let trigger_event = run_row.trigger_event;
        bump_run_version_locked(connection, &run_row).await?;
        return Ok(RenewLeaseOutcome::Renewed {
            job: Box::new(job),
            lease_expires_at: next_expiry,
            started: Some(trigger_event),
        });
    }
    if !matches!(
        current.state,
        crate::types::ci::JobState::Leased | crate::types::ci::JobState::Running
    ) {
        return Ok(RenewLeaseOutcome::StaleLease);
    }
    let updated: JobRow =
        diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(crate::schema::jobs::state.eq_any([
                    crate::types::ci::JobState::Leased,
                    crate::types::ci::JobState::Running,
                ]))
                .filter(crate::schema::jobs::lease_expires_at.gt(now)),
        )
        .set((
            crate::schema::jobs::lease_expires_at.eq(Some(next_expiry)),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .returning(JobRow::as_select())
        .get_one(connection)
        .await?;
    Ok(RenewLeaseOutcome::Renewed {
        job: Box::new(JobRecord::from_row(updated)?),
        lease_expires_at: next_expiry,
        started: None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReportEvalJobsOutcome {
    Inserted { jobs: Vec<JobRecord>, run: Box<RunRecord> },
    AlreadyReported { jobs: Vec<JobRecord>, run: Box<RunRecord> },
    Superseded { run: Box<RunRecord> },
    StaleLease,
    NotEvalJob,
    InvalidDag,
}

fn match_idempotent_eval_jobs(
    existing_rows: Vec<JobRow>,
    eval_job_name: &crate::types::ci::JobName,
    new_jobs: &[NewJobSpec],
) -> Result<Result<Vec<JobRecord>, Vec<JobRow>>, crate::Error> {
    if new_jobs.is_empty() {
        return Ok(Err(existing_rows));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut matched_indices = Vec::with_capacity(new_jobs.len());
    for spec in new_jobs {
        if spec.name == *eval_job_name || !seen.insert(spec.name.as_str()) {
            return Ok(Err(existing_rows));
        }
        let Some((index, existing)) =
            existing_rows.iter().enumerate().find(|(_, row)| row.name == spec.name)
        else {
            return Ok(Err(existing_rows));
        };
        let same_spec = existing.kind == spec.kind
            && existing.depends_on == spec.depends_on
            && existing.required_arch == spec.required_arch
            && existing.required_labels == spec.required_labels
            && existing.spec_json == spec.spec_json
            && existing.max_attempts.get() >= spec.max_attempts.get();
        if !same_spec {
            return Ok(Err(existing_rows));
        }
        matched_indices.push(index);
    }
    let mut slots: Vec<Option<JobRow>> = existing_rows.into_iter().map(Some).collect();
    let mut matched = Vec::with_capacity(matched_indices.len());
    for index in matched_indices {
        let Some(row) = slots[index].take() else {
            unreachable!("matched_indices are unique because seen rejects duplicate names");
        };
        matched.push(JobRecord::from_row(row)?);
    }
    assert_eq!(matched.len(), new_jobs.len());
    Ok(Ok(matched))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct JobReconcileRow {
    id: crate::types::JobId,
    name: crate::types::ci::JobName,
    kind: crate::types::ci::JobKind,
    depends_on: crate::types::ci::JobDependencies,
    state: crate::types::ci::JobState,
    github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct ExpiredLeaseRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    lease_id: crate::types::LeaseId,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct LockedExpiredLeaseRow {
    id: crate::types::JobId,
    name: crate::types::ci::JobName,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    worker_id: Option<crate::types::WorkerId>,
    lease_id: crate::types::LeaseId,
    lease_expires_at: Option<time::OffsetDateTime>,
    github_check_run_id: Option<crate::types::PositiveBigint>,
    started_at: Option<time::OffsetDateTime>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct WorkerActiveJobRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    name: crate::types::ci::JobName,
    state: crate::types::ci::JobState,
    lease_id: crate::types::LeaseId,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct JobIdRunStateRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    state: crate::types::ci::JobState,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct RunIdVersionRow {
    id: crate::types::RunId,
    version: crate::types::PositiveBigint,
}

pub async fn report_eval_jobs(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    eval_job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    new_jobs: &[NewJobSpec],
) -> Result<ReportEvalJobsOutcome, crate::Error> {
    let now = connection.now();
    let Some(run_row) =
        lock_run_for_worker_lease(connection, worker_id, eval_job_id, lease_id).await?
    else {
        return Ok(ReportEvalJobsOutcome::StaleLease);
    };
    let eval_row: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(eval_job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Running))
        .filter(crate::schema::jobs::lease_expires_at.gt(now))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(eval_row) = eval_row else {
        return Ok(ReportEvalJobsOutcome::StaleLease);
    };
    if eval_row.kind != crate::types::ci::JobKind::NixEval {
        return Ok(ReportEvalJobsOutcome::NotEvalJob);
    }
    if run_row.trigger_event == crate::types::ci::RunTriggerEvent::Push
        && is_push_run_covered_by_pr(connection, run_row.id).await?
    {
        let run = RunRecord::from_row(run_row)?;
        return Ok(ReportEvalJobsOutcome::Superseded { run: Box::new(run) });
    }
    let existing_rows: Vec<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(eval_row.run_id))
        .select(JobRow::as_select())
        .order(crate::schema::jobs::id.asc())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    let existing_rows = match match_idempotent_eval_jobs(existing_rows, &eval_row.name, new_jobs)? {
        Ok(matched) => {
            let run = RunRecord::from_row(run_row)?;
            return Ok(ReportEvalJobsOutcome::AlreadyReported {
                jobs: matched,
                run: Box::new(run),
            });
        },
        Err(existing_rows) => existing_rows,
    };
    let existing_pairs: Vec<(crate::types::ci::JobName, crate::types::ci::JobDependencies)> =
        existing_rows.into_iter().map(|row| (row.name, row.depends_on)).collect();
    if !validate_dag(&existing_pairs, new_jobs) {
        return Ok(ReportEvalJobsOutcome::InvalidDag);
    }
    let inserted = insert_queued_jobs(connection, eval_row.run_id, new_jobs).await?;
    let run = bump_run_version_locked(connection, &run_row).await?;
    Ok(ReportEvalJobsOutcome::Inserted { jobs: inserted, run: Box::new(run) })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobCompletion {
    Succeeded {
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    Failed {
        exit_code: Option<std::num::NonZeroI32>,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    Cancelled {
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    TimedOut {
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    InfraFailed {
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
    Crashed {
        exit_code: Option<i32>,
        summary_markdown: Option<crate::types::ci::SummaryMarkdown>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminatedJobWorker {
    pub worker_id: crate::types::WorkerId,
    pub started_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminatedRunRef {
    pub run_id: crate::types::RunId,
    pub trigger_event: crate::types::ci::RunTriggerEvent,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminatedJobRef {
    pub job_id: crate::types::JobId,
    pub run_id: crate::types::RunId,
    pub job_name: crate::types::ci::JobName,
    pub state: crate::types::TerminalJobState,
    pub worker: Option<TerminatedJobWorker>,
    pub finished_at: time::OffsetDateTime,
    pub trigger_event: crate::types::ci::RunTriggerEvent,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CompleteJobOutcome {
    Completed { job: Box<JobRecord>, run: Box<RunRecord>, cascaded: Vec<TerminatedJobRef> },
    Requeued { job: Box<JobRecord>, run: Box<RunRecord> },
    StaleLease,
}

const DEFAULT_INFRA_FAILURE_SUMMARY: &str =
    "Infrastructure failure: worker could not complete job.";

async fn complete_infra_failed_job(
    connection: &mut crate::WriteConnection<'_>,
    run_row: RunRow,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    summary_markdown: Option<&crate::types::ci::SummaryMarkdown>,
) -> Result<CompleteJobOutcome, crate::Error> {
    let now = connection.now();
    let active_row: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::ci::JobState::Leased,
            crate::types::ci::JobState::Running,
            crate::types::ci::JobState::Stopping,
        ]))
        .filter(crate::schema::jobs::lease_expires_at.gt(now))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(active_row) = active_row else {
        return Ok(CompleteJobOutcome::StaleLease);
    };
    let active = JobRecord::from_row(active_row)?;
    assert_eq!(
        run_row.state,
        crate::types::ci::RunState::Running,
        "active lease for job {} must belong to a running run",
        *job_id,
    );
    assert!(*active.attempt > 0, "active lease must have positive attempt");
    assert!(
        *active.attempt <= active.max_attempts.get(),
        "attempt {} exceeds max_attempts {}",
        *active.attempt,
        active.max_attempts.get(),
    );
    let target = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::ci::JobState::Leased,
            crate::types::ci::JobState::Running,
            crate::types::ci::JobState::Stopping,
        ]))
        .filter(crate::schema::jobs::lease_expires_at.gt(now));
    if active.lifecycle.state() != crate::types::ci::JobState::Stopping
        && *active.attempt < active.max_attempts.get()
    {
        let requeued: JobRow = diesel::update(target)
            .set((
                crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued),
                crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        let job = JobRecord::from_row(requeued)?;
        assert_eq!(job.id, job_id);
        assert_eq!(job.lifecycle.state(), crate::types::ci::JobState::Queued);
        let run = bump_run_version_locked(connection, &run_row).await?;
        return Ok(CompleteJobOutcome::Requeued { job: Box::new(job), run: Box::new(run) });
    }
    let summary = match summary_markdown {
        Some(summary) => summary.clone(),
        None => crate::types::ci::SummaryMarkdown::parse(DEFAULT_INFRA_FAILURE_SUMMARY.to_owned())
            .unwrap_or_else(|_| unreachable!("static infra failure summary is valid")),
    };
    let lost: JobRow = diesel::update(target)
        .set((
            crate::schema::jobs::state.eq(crate::types::ci::JobState::WorkerLost),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::exit_code.eq(None::<i32>),
            crate::schema::jobs::summary_markdown.eq(Some(&summary)),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .returning(JobRow::as_select())
        .get_one(connection)
        .await?;
    let job = JobRecord::from_row(lost)?;
    assert_eq!(job.id, job_id);
    assert_eq!(job.lifecycle.state(), crate::types::ci::JobState::WorkerLost);
    let (run, cascaded) = reconcile_run_state_locked(connection, run_row, None).await?;
    Ok(CompleteJobOutcome::Completed { job: Box::new(job), run: Box::new(run), cascaded })
}

#[cfg(feature = "testing")]
pub async fn complete_job(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    completion: &JobCompletion,
    root_flake_has_x86_64_linux_checks: Option<bool>,
) -> Result<CompleteJobOutcome, crate::Error> {
    complete_job_with_summary(
        connection,
        worker_id,
        job_id,
        lease_id,
        completion,
        None,
        root_flake_has_x86_64_linux_checks,
    )
    .await
}

pub async fn complete_job_with_summary(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    completion: &JobCompletion,
    summary_json: Option<&serde_json::Value>,
    root_flake_has_x86_64_linux_checks: Option<bool>,
) -> Result<CompleteJobOutcome, crate::Error> {
    assert!(
        summary_json.is_none_or(serde_json::Value::is_object),
        "job summary_json must be a JSON object"
    );
    let now = connection.now();
    let Some(run_row) = lock_run_for_worker_lease(connection, worker_id, job_id, lease_id).await?
    else {
        return Ok(CompleteJobOutcome::StaleLease);
    };
    let (target_state, exit_code, summary_markdown, allowed_states, required_kind): (
        crate::types::ci::JobState,
        Option<i32>,
        Option<&crate::types::ci::SummaryMarkdown>,
        &[crate::types::ci::JobState],
        Option<crate::types::ci::JobKind>,
    ) = match completion {
        JobCompletion::InfraFailed { summary_markdown } => {
            return complete_infra_failed_job(
                connection,
                run_row,
                worker_id,
                job_id,
                lease_id,
                summary_markdown.as_ref(),
            )
            .await;
        },
        JobCompletion::Succeeded { summary_markdown } => (
            crate::types::ci::JobState::Succeeded,
            Some(0),
            summary_markdown.as_ref(),
            &[crate::types::ci::JobState::Running, crate::types::ci::JobState::Stopping],
            None,
        ),
        JobCompletion::Failed { exit_code, summary_markdown } => (
            crate::types::ci::JobState::Failed,
            exit_code.map(std::num::NonZeroI32::get),
            summary_markdown.as_ref(),
            &[
                crate::types::ci::JobState::Leased,
                crate::types::ci::JobState::Running,
                crate::types::ci::JobState::Stopping,
            ],
            None,
        ),
        JobCompletion::Cancelled { summary_markdown } => (
            crate::types::ci::JobState::Cancelled,
            None,
            summary_markdown.as_ref(),
            &[
                crate::types::ci::JobState::Leased,
                crate::types::ci::JobState::Running,
                crate::types::ci::JobState::Stopping,
            ],
            None,
        ),
        JobCompletion::TimedOut { summary_markdown } => (
            crate::types::ci::JobState::TimedOut,
            None,
            summary_markdown.as_ref(),
            &[
                crate::types::ci::JobState::Leased,
                crate::types::ci::JobState::Running,
                crate::types::ci::JobState::Stopping,
            ],
            None,
        ),
        JobCompletion::Crashed { exit_code, summary_markdown } => (
            crate::types::ci::JobState::Crashed,
            *exit_code,
            summary_markdown.as_ref(),
            &[crate::types::ci::JobState::Running, crate::types::ci::JobState::Stopping],
            Some(crate::types::ci::JobKind::Fuzz),
        ),
    };
    assert_ne!(allowed_states, []);
    let allowed_kinds: &[crate::types::ci::JobKind] = match required_kind {
        Some(crate::types::ci::JobKind::Fuzz) => &[crate::types::ci::JobKind::Fuzz],
        Some(crate::types::ci::JobKind::Mutation) => &[crate::types::ci::JobKind::Mutation],
        Some(crate::types::ci::JobKind::NixEval) => &[crate::types::ci::JobKind::NixEval],
        Some(crate::types::ci::JobKind::NixBuild) => &[crate::types::ci::JobKind::NixBuild],
        Some(crate::types::ci::JobKind::Step) => &[crate::types::ci::JobKind::Step],
        None => crate::types::ci::JobKind::ALL,
    };
    let updated: Option<JobRow> = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
            .filter(crate::schema::jobs::lease_id.eq(lease_id))
            .filter(crate::schema::jobs::state.eq_any(allowed_states))
            .filter(crate::schema::jobs::kind.eq_any(allowed_kinds))
            .filter(crate::schema::jobs::lease_expires_at.gt(now)),
    )
    .set((
        crate::schema::jobs::state.eq(target_state),
        crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::finished_at.eq(Some(now.get())),
        crate::schema::jobs::exit_code.eq(exit_code),
        crate::schema::jobs::summary_markdown.eq(summary_markdown),
        summary_json.map(|value| crate::schema::jobs::summary_json.eq(value)),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_select())
    .get_at_most_one(connection)
    .await?;
    let Some(row) = updated else {
        return Ok(CompleteJobOutcome::StaleLease);
    };
    let job = JobRecord::from_row(row)?;
    assert_eq!(job.lifecycle.state(), target_state);
    let (run, cascaded) =
        reconcile_run_state_locked(connection, run_row, root_flake_has_x86_64_linux_checks).await?;
    Ok(CompleteJobOutcome::Completed { job: Box::new(job), run: Box::new(run), cascaded })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum ReportRunFlakeChecksOutcome {
    Updated,
    Unchanged,
}

pub async fn report_run_flake_checks(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    root_flake_has_x86_64_linux_checks: bool,
) -> Result<ReportRunFlakeChecksOutcome, crate::Error> {
    let now = connection.now();
    let completed =
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
            .filter(crate::schema::jobs::lease_id.eq(lease_id))
            .filter(crate::schema::jobs::state.eq_any([
                crate::types::ci::JobState::Succeeded,
                crate::types::ci::JobState::Failed,
            ]))
            .select(crate::schema::jobs::run_id);
    let run_row: Option<RunRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq_any(completed))
        .filter(crate::schema::runs::root_flake_has_x86_64_linux_checks.is_null())
        .filter(crate::schema::runs::started_at.is_not_null())
        .select(RunRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(run_row) = run_row else {
        return Ok(ReportRunFlakeChecksOutcome::Unchanged);
    };
    let run_id = run_row.id;
    let next_version = next_run_version(run_row.version)?;
    let updated: RunRow = diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .filter(crate::schema::runs::version.eq(run_row.version))
            .filter(crate::schema::runs::root_flake_has_x86_64_linux_checks.is_null())
            .filter(crate::schema::runs::started_at.is_not_null()),
    )
    .set((
        crate::schema::runs::root_flake_has_x86_64_linux_checks
            .eq(Some(root_flake_has_x86_64_linux_checks)),
        crate::schema::runs::version.eq(next_version),
        crate::schema::runs::updated_at.eq(now),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;
    assert_eq!(updated.id, run_id);
    assert_eq!(updated.version, next_version);
    assert_eq!(
        updated.root_flake_has_x86_64_linux_checks,
        Some(root_flake_has_x86_64_linux_checks)
    );
    assert!(updated.started_at.is_some());
    notify_run_changed(connection, run_id).await?;
    Ok(ReportRunFlakeChecksOutcome::Updated)
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReleaseLeaseOutcome {
    Requeued { job: Box<JobRecord>, run: Box<RunRecord> },
    WorkerLost { job: Box<JobRecord>, run: Box<RunRecord>, cascaded: Vec<TerminatedJobRef> },
    StaleLease,
}

pub async fn release_lease(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<ReleaseLeaseOutcome, crate::Error> {
    let now = connection.now();
    let Some(run_row) = lock_run_for_worker_lease(connection, worker_id, job_id, lease_id).await?
    else {
        return Ok(ReleaseLeaseOutcome::StaleLease);
    };
    let active_row: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::ci::JobState::Leased,
            crate::types::ci::JobState::Running,
            crate::types::ci::JobState::Stopping,
        ]))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(active_row) = active_row else {
        return Ok(ReleaseLeaseOutcome::StaleLease);
    };
    let active = JobRecord::from_row(active_row)?;
    assert_eq!(
        run_row.state,
        crate::types::ci::RunState::Running,
        "active lease for job {} must belong to a running run",
        *job_id,
    );
    assert!(*active.attempt > 0, "active lease must have positive attempt");
    assert!(
        *active.attempt <= active.max_attempts.get(),
        "attempt {} exceeds max_attempts {}",
        *active.attempt,
        active.max_attempts.get(),
    );
    let target = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::ci::JobState::Leased,
            crate::types::ci::JobState::Running,
            crate::types::ci::JobState::Stopping,
        ]));
    let needed = (*active.attempt).saturating_add(1).max(active.max_attempts.get());
    if active.lifecycle.state() != crate::types::ci::JobState::Stopping
        && let Ok(next_max_attempts) = crate::types::ci::MaxAttempts::try_new(needed)
    {
        let requeued: JobRow = diesel::update(target)
            .set((
                crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued),
                crate::schema::jobs::max_attempts.eq(next_max_attempts),
                crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        let job = JobRecord::from_row(requeued)?;
        assert_eq!(job.id, job_id);
        assert_eq!(job.lifecycle.state(), crate::types::ci::JobState::Queued);
        assert_eq!(job.max_attempts, next_max_attempts);
        assert!(
            *job.attempt < job.max_attempts.get(),
            "requeued job {} must remain leasable (attempt {} < max_attempts {})",
            *job_id,
            *job.attempt,
            job.max_attempts.get(),
        );
        let run = bump_run_version_locked(connection, &run_row).await?;
        Ok(ReleaseLeaseOutcome::Requeued { job: Box::new(job), run: Box::new(run) })
    } else {
        assert!(
            active.lifecycle.state() == crate::types::ci::JobState::Stopping
                || *active.attempt == crate::types::ci::JOB_MAX_ATTEMPTS_MAX,
            "release_lease may only mark worker_lost when stopping or attempt reaches the cap",
        );
        let lost: JobRow = diesel::update(target)
            .set((
                crate::schema::jobs::state.eq(crate::types::ci::JobState::WorkerLost),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::finished_at.eq(Some(now.get())),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        let job = JobRecord::from_row(lost)?;
        assert_eq!(job.id, job_id);
        assert_eq!(job.lifecycle.state(), crate::types::ci::JobState::WorkerLost);
        let (run, cascaded) = reconcile_run_state_locked(connection, run_row, None).await?;
        Ok(ReleaseLeaseOutcome::WorkerLost { job: Box::new(job), run: Box::new(run), cascaded })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReleaseUnstartedLeaseOutcome {
    Requeued,
    WorkerLost { terminated: Vec<TerminatedJobRef>, terminated_run: Option<TerminatedRunRef> },
    NotLeased,
}

pub async fn release_unstarted_lease(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<ReleaseUnstartedLeaseOutcome, crate::Error> {
    let now = connection.now();
    let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Leased))
        .select(crate::schema::jobs::run_id)
        .load_at_most_one(connection)
        .await?;
    let Some(run_id) = run_id else {
        return Ok(ReleaseUnstartedLeaseOutcome::NotLeased);
    };
    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_one(connection)
        .await?;
    let row: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Leased))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(row) = row else {
        return Ok(ReleaseUnstartedLeaseOutcome::NotLeased);
    };
    let needed = (*row.attempt).saturating_add(1).max(row.max_attempts.get());
    if let Ok(next_max_attempts) = crate::types::ci::MaxAttempts::try_new(needed) {
        diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Leased)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued),
            crate::schema::jobs::max_attempts.eq(next_max_attempts),
            crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
        bump_run_version_locked(connection, &run_row).await?;
        Ok(ReleaseUnstartedLeaseOutcome::Requeued)
    } else {
        let trigger_event = run_row.trigger_event;
        diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Leased)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::ci::JobState::WorkerLost),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
        let (reconciled_run, cascade_cancelled) =
            reconcile_run_state_locked(connection, run_row, None).await?;
        let terminated_run = reconciled_run.lifecycle.is_terminal().then_some(TerminatedRunRef {
            run_id: reconciled_run.id,
            trigger_event: reconciled_run.trigger.event(),
            github_check_run_id: reconciled_run.github_check_run_id,
        });
        let mut terminated = Vec::with_capacity(1 + cascade_cancelled.len());
        terminated.push(TerminatedJobRef {
            job_id: row.id,
            run_id: row.run_id,
            job_name: row.name,
            state: crate::types::TerminalJobState::WorkerLost,
            worker: Some(TerminatedJobWorker { worker_id, started_at: None }),
            finished_at: now.get(),
            trigger_event,
            github_check_run_id: row.github_check_run_id,
        });
        terminated.extend(cascade_cancelled);
        Ok(ReleaseUnstartedLeaseOutcome::WorkerLost { terminated, terminated_run })
    }
}

#[cfg(feature = "testing")]
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ExpireLeaseOutcome {
    Requeued(Box<JobRecord>),
    WorkerLost { job: Box<JobRecord>, run: Box<RunRecord> },
    NotExpiredOrStale,
}

#[cfg(feature = "testing")]
pub async fn expire_lease(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<ExpireLeaseOutcome, crate::Error> {
    let now = connection.now();
    let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .select(crate::schema::jobs::run_id)
        .load_at_most_one(connection)
        .await?;
    let Some(run_id) = run_id else {
        return Ok(ExpireLeaseOutcome::NotExpiredOrStale);
    };
    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_one(connection)
        .await?;
    let row: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(
            crate::schema::jobs::state
                .eq_any([crate::types::ci::JobState::Leased, crate::types::ci::JobState::Running]),
        )
        .filter(crate::schema::jobs::lease_expires_at.le(now))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(row) = row else {
        return Ok(ExpireLeaseOutcome::NotExpiredOrStale);
    };
    let active = JobRecord::from_row(row)?;
    let Some((worker_id, active_lease_id)) = active.lifecycle.active_lease() else {
        unreachable!("query filtered jobs to leased or running state");
    };
    assert_eq!(active_lease_id, lease_id);
    match release_or_lose_job_lease(
        connection,
        ActiveJobLease {
            job_id,
            worker_id,
            lease_id,
            state: active.lifecycle.state(),
            attempt: active.attempt,
            max_attempts: active.max_attempts,
        },
    )
    .await?
    {
        LeaseReleaseOutcome::Requeued(job) => {
            bump_run_version_locked(connection, &run_row).await?;
            Ok(ExpireLeaseOutcome::Requeued(job))
        },
        LeaseReleaseOutcome::WorkerLost(job) => {
            let (run, _) = reconcile_run_state_locked(connection, run_row, None).await?;
            Ok(ExpireLeaseOutcome::WorkerLost { job, run: Box::new(run) })
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpiredLeaseDetail {
    pub job_id: crate::types::JobId,
    pub run_id: crate::types::RunId,
    pub expired_for: std::time::Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiredLeases {
    pub details: Vec<ExpiredLeaseDetail>,
    pub terminated: Vec<TerminatedJobRef>,
    pub terminated_runs: Vec<TerminatedRunRef>,
}

impl ExpiredLeases {
    #[must_use]
    pub const fn total(&self) -> usize {
        self.details.len()
    }
}

pub async fn expire_stale_leases_detailed(
    connection: &mut crate::WriteConnection<'_>,
    batch: std::num::NonZeroU16,
) -> Result<ExpiredLeases, crate::Error> {
    let now = connection.now();
    let expired: Vec<ExpiredLeaseRow> = crate::schema::jobs::table
        .filter(
            crate::schema::jobs::state
                .eq_any([crate::types::ci::JobState::Leased, crate::types::ci::JobState::Running]),
        )
        .filter(crate::schema::jobs::lease_expires_at.le(now))
        .select(ExpiredLeaseRow::as_select())
        .order(crate::schema::jobs::lease_expires_at.asc())
        .load_page(connection, batch)
        .await?
        .into_rows();
    if expired.is_empty() {
        return Ok(ExpiredLeases {
            details: Vec::new(),
            terminated: Vec::new(),
            terminated_runs: Vec::new(),
        });
    }
    let mut by_run: std::collections::BTreeMap<
        crate::types::RunId,
        std::collections::BTreeMap<crate::types::JobId, crate::types::LeaseId>,
    > = std::collections::BTreeMap::new();
    for row in expired {
        by_run.entry(row.run_id).or_default().insert(row.id, row.lease_id);
    }
    let mut updated_total = 0;
    let mut details = Vec::new();
    let mut terminated = Vec::new();
    let mut terminated_runs = Vec::new();
    for (run_id, expected_leases) in by_run {
        let run_row: RunRow = crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .select(RunRow::as_select())
            .for_update()
            .load_one(connection)
            .await?;
        let job_ids: Vec<crate::types::JobId> = expected_leases.keys().copied().collect();
        let locked_rows: Vec<LockedExpiredLeaseRow> =
            crate::schema::jobs::table
                .filter(crate::schema::jobs::run_id.eq(run_id))
                .filter(crate::schema::jobs::id.eq_any(&job_ids))
                .filter(crate::schema::jobs::state.eq_any([
                    crate::types::ci::JobState::Leased,
                    crate::types::ci::JobState::Running,
                ]))
                .filter(crate::schema::jobs::lease_expires_at.le(now))
                .select(LockedExpiredLeaseRow::as_select())
                .order(crate::schema::jobs::id.asc())
                .for_update()
                .load_at_most(connection, RUN_JOBS_MAX)
                .await?;
        let mut requeue_ids: Vec<crate::types::JobId> = Vec::new();
        let mut lost_ids: Vec<crate::types::JobId> = Vec::new();
        let mut lost_terminated: Vec<TerminatedJobRef> = Vec::new();
        let trigger_event = run_row.trigger_event;
        for row in locked_rows {
            if expected_leases.get(&row.id) != Some(&row.lease_id) {
                continue;
            }
            let lease_expires_at = row.lease_expires_at.ok_or_else(|| {
                crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!("expired job {} has no lease_expires_at", *row.id).into(),
                ))
            })?;
            let expired_for = std::time::Duration::try_from(now.get() - lease_expires_at)
                .unwrap_or_else(|_| unreachable!("filtered lease_expires_at <= now"));
            if *row.attempt < row.max_attempts.get() {
                requeue_ids.push(row.id);
                details.push(ExpiredLeaseDetail { job_id: row.id, run_id, expired_for });
            } else {
                let worker_id = row.worker_id.ok_or_else(|| {
                    crate::Error::Query(diesel::result::Error::DeserializationError(
                        format!("expired job {} has no worker_id", *row.id).into(),
                    ))
                })?;
                lost_ids.push(row.id);
                details.push(ExpiredLeaseDetail { job_id: row.id, run_id, expired_for });
                lost_terminated.push(TerminatedJobRef {
                    job_id: row.id,
                    run_id,
                    job_name: row.name,
                    state: crate::types::TerminalJobState::WorkerLost,
                    worker: Some(TerminatedJobWorker { worker_id, started_at: row.started_at }),
                    finished_at: now.get(),
                    trigger_event,
                    github_check_run_id: row.github_check_run_id,
                });
            }
        }
        if requeue_ids.is_empty() && lost_ids.is_empty() {
            continue;
        }
        if !requeue_ids.is_empty() {
            diesel::update(
                crate::schema::jobs::table
                    .filter(crate::schema::jobs::id.eq_any(&requeue_ids))
                    .filter(crate::schema::jobs::state.eq_any([
                        crate::types::ci::JobState::Leased,
                        crate::types::ci::JobState::Running,
                    ])),
            )
            .set((
                crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued),
                crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .execute_exact(connection, requeue_ids.len())
            .await?;
            updated_total += requeue_ids.len();
        }
        if !lost_ids.is_empty() {
            diesel::update(
                crate::schema::jobs::table
                    .filter(crate::schema::jobs::id.eq_any(&lost_ids))
                    .filter(crate::schema::jobs::state.eq_any([
                        crate::types::ci::JobState::Leased,
                        crate::types::ci::JobState::Running,
                    ])),
            )
            .set((
                crate::schema::jobs::state.eq(crate::types::ci::JobState::WorkerLost),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::finished_at.eq(Some(now.get())),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .execute_exact(connection, lost_ids.len())
            .await?;
            updated_total += lost_ids.len();
        }
        if lost_ids.is_empty() {
            bump_run_version_locked(connection, &run_row).await?;
        } else {
            let (reconciled_run, cascaded) =
                reconcile_run_state_locked(connection, run_row, None).await?;
            terminated.extend(lost_terminated);
            terminated.extend(cascaded);
            if reconciled_run.lifecycle.is_terminal() {
                terminated_runs.push(TerminatedRunRef {
                    run_id: reconciled_run.id,
                    trigger_event: reconciled_run.trigger.event(),
                    github_check_run_id: reconciled_run.github_check_run_id,
                });
            }
        }
    }
    assert_eq!(details.len(), updated_total);
    assert!(details.len() <= usize::from(batch.get()));
    Ok(ExpiredLeases { details, terminated, terminated_runs })
}

pub(crate) async fn release_worker_leases(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<(Vec<TerminatedJobRef>, Vec<TerminatedRunRef>), crate::Error> {
    let active: Vec<WorkerActiveJobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::ci::JobState::Leased,
            crate::types::ci::JobState::Running,
            crate::types::ci::JobState::Stopping,
        ]))
        .select(WorkerActiveJobRow::as_select())
        .order((crate::schema::jobs::run_id.asc(), crate::schema::jobs::id.asc()))
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    if active.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut by_run: std::collections::BTreeMap<crate::types::RunId, Vec<WorkerActiveJobRow>> =
        std::collections::BTreeMap::new();
    for job in active {
        by_run.entry(job.run_id).or_default().push(job);
    }
    let mut terminated = Vec::new();
    let mut terminated_runs = Vec::new();
    for (run_id, jobs) in by_run {
        let run_row: RunRow = crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .select(RunRow::as_select())
            .for_update()
            .load_one(connection)
            .await?;
        let trigger_event = run_row.trigger_event;
        for job in jobs {
            match release_or_lose_job_lease(
                connection,
                ActiveJobLease {
                    job_id: job.id,
                    worker_id,
                    lease_id: job.lease_id,
                    state: job.state,
                    attempt: job.attempt,
                    max_attempts: job.max_attempts,
                },
            )
            .await?
            {
                LeaseReleaseOutcome::Requeued(..) => {},
                LeaseReleaseOutcome::WorkerLost(lost) => {
                    let JobLifecycle::WorkerLost { started_at, finished_at, .. } = lost.lifecycle
                    else {
                        unreachable!("WorkerLost outcome holds JobLifecycle::WorkerLost");
                    };
                    terminated.push(TerminatedJobRef {
                        job_id: job.id,
                        run_id,
                        job_name: job.name,
                        state: crate::types::TerminalJobState::WorkerLost,
                        worker: Some(TerminatedJobWorker { worker_id, started_at }),
                        finished_at,
                        trigger_event,
                        github_check_run_id: job.github_check_run_id,
                    });
                },
            }
        }
        let (reconciled_run, cascade_cancelled) =
            reconcile_run_state_locked(connection, run_row, None).await?;
        terminated.extend(cascade_cancelled);
        if reconciled_run.lifecycle.is_terminal() {
            terminated_runs.push(TerminatedRunRef {
                run_id: reconciled_run.id,
                trigger_event: reconciled_run.trigger.event(),
                github_check_run_id: reconciled_run.github_check_run_id,
            });
        }
    }
    Ok((terminated, terminated_runs))
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RerunJobOutcome {
    Requeued { job: Box<JobRecord>, run: Box<RunRecord> },
    NotFound,
    NotRerunnable,
    BlockedByDependency,
    MaxAttemptsReached,
}

pub async fn rerun_job(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<RerunJobOutcome, crate::Error> {
    let now = connection.now();
    let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(crate::schema::jobs::run_id)
        .load_at_most_one(connection)
        .await?;
    let Some(run_id) = run_id else {
        return Ok(RerunJobOutcome::NotFound);
    };
    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_one(connection)
        .await?;
    let row: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(row) = row else {
        return Ok(RerunJobOutcome::NotFound);
    };
    if !matches!(
        row.state,
        crate::types::ci::JobState::Failed
            | crate::types::ci::JobState::Cancelled
            | crate::types::ci::JobState::TimedOut
            | crate::types::ci::JobState::WorkerLost
            | crate::types::ci::JobState::Crashed
            | crate::types::ci::JobState::Incomplete
            | crate::types::ci::JobState::Preempted
    ) {
        return Ok(RerunJobOutcome::NotRerunnable);
    }
    assert_ne!(
        run_row.state,
        crate::types::ci::RunState::Succeeded,
        "a succeeded run cannot hold a non-succeeded job"
    );
    if !row.depends_on.as_slice().is_empty() {
        let dep_states: Vec<crate::types::ci::JobState> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(run_id))
            .filter(crate::schema::jobs::name.eq_any(row.depends_on.as_slice()))
            .select(crate::schema::jobs::state)
            .load_at_most(connection, RUN_JOBS_MAX)
            .await?;
        let any_dead_dep = dep_states.len() != row.depends_on.as_slice().len()
            || dep_states.iter().any(|state| {
                matches!(
                    state,
                    crate::types::ci::JobState::Failed
                        | crate::types::ci::JobState::Cancelled
                        | crate::types::ci::JobState::TimedOut
                        | crate::types::ci::JobState::WorkerLost
                        | crate::types::ci::JobState::Crashed
                        | crate::types::ci::JobState::Incomplete
                        | crate::types::ci::JobState::Preempted
                )
            });
        if any_dead_dep {
            return Ok(RerunJobOutcome::BlockedByDependency);
        }
    }
    let needed = (*row.attempt).saturating_add(1).max(row.max_attempts.get());
    let Ok(next_max_attempts) = crate::types::ci::MaxAttempts::try_new(needed) else {
        return Ok(RerunJobOutcome::MaxAttemptsReached);
    };
    let empty_summary = serde_json::json!({});
    let requeued: JobRow = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::state.eq(row.state)),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued),
        crate::schema::jobs::max_attempts.eq(next_max_attempts),
        crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
        crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::finished_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::exit_code.eq(None::<i32>),
        crate::schema::jobs::summary_markdown.eq(None::<crate::types::ci::SummaryMarkdown>),
        crate::schema::jobs::summary_json.eq(&empty_summary),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_select())
    .get_one(connection)
    .await?;
    let job = JobRecord::from_row(requeued)?;
    assert_eq!(job.run_id, run_row.id);

    let run_row = if matches!(
        run_row.state,
        crate::types::ci::RunState::Failed | crate::types::ci::RunState::Cancelled
    ) {
        let next_version = next_run_version(run_row.version)?;
        let reopened_state = if run_row.started_at.is_some() {
            crate::types::ci::RunState::Running
        } else {
            crate::types::ci::RunState::Pending
        };
        diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(job.run_id)))
            .set((
                crate::schema::runs::state.eq(reopened_state),
                crate::schema::runs::cancel_reason.eq(None::<crate::types::ci::RunCancelReason>),
                crate::schema::runs::finished_at.eq(None::<time::OffsetDateTime>),
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?
    } else {
        update_run_version_locked(connection, &run_row).await?
    };
    let run = RunRecord::from_row(run_row)?;
    notify_run_changed(connection, run.id).await?;
    Ok(RerunJobOutcome::Requeued { job: Box::new(job), run: Box::new(run) })
}

async fn bump_run_version_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
) -> Result<RunRecord, crate::Error> {
    let updated = update_run_version_locked(connection, run_row).await?;
    notify_run_changed(connection, run_row.id).await?;
    RunRecord::from_row(updated)
}

async fn reconcile_run_state_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: RunRow,
    observed_flake_checks: Option<bool>,
) -> Result<(RunRecord, Vec<TerminatedJobRef>), crate::Error> {
    let now = connection.now();
    let run_id = run_row.id;
    let trigger_event = run_row.trigger_event;
    let next_version = next_run_version(run_row.version)?;
    let next_flake_checks = run_row.root_flake_has_x86_64_linux_checks.or(observed_flake_checks);
    if run_row.state != crate::types::ci::RunState::Running {
        assert_ne!(
            run_row.state,
            crate::types::ci::RunState::Succeeded,
            "cannot reconcile succeeded run {}",
            *run_id,
        );
        let updated: RunRow = diesel::update(
            crate::schema::runs::table
                .filter(crate::schema::runs::id.eq(run_id))
                .filter(crate::schema::runs::version.eq(run_row.version)),
        )
        .set((
            crate::schema::runs::version.eq(next_version),
            crate::schema::runs::root_flake_has_x86_64_linux_checks.eq(next_flake_checks),
            crate::schema::runs::updated_at.eq(now),
        ))
        .returning(RunRow::as_select())
        .get_one(connection)
        .await?;
        assert_eq!(updated.id, run_id);
        assert_eq!(updated.version, next_version);
        notify_run_changed(connection, run_id).await?;
        return Ok((RunRecord::from_row(updated)?, Vec::new()));
    }
    let mut jobs: Vec<JobReconcileRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .select(JobReconcileRow::as_select())
        .order(crate::schema::jobs::id.asc())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    assert!(!jobs.is_empty(), "run {} has no jobs to reconcile", *run_id);
    let mut dead_names: std::collections::BTreeSet<String> = jobs
        .iter()
        .filter(|job| {
            matches!(
                job.state,
                crate::types::ci::JobState::Failed
                    | crate::types::ci::JobState::Cancelled
                    | crate::types::ci::JobState::TimedOut
                    | crate::types::ci::JobState::WorkerLost
                    | crate::types::ci::JobState::Crashed
                    | crate::types::ci::JobState::Incomplete
                    | crate::types::ci::JobState::Preempted
            )
        })
        .map(|job| job.name.as_str().to_owned())
        .collect();
    let mut blocked_ids: Vec<crate::types::JobId> = Vec::new();
    let mut cascade_cancelled: Vec<TerminatedJobRef> = Vec::new();
    for _ in 0..jobs.len() {
        let mut newly_dead = false;
        for job in &mut jobs {
            if job.state != crate::types::ci::JobState::Queued {
                continue;
            }
            let has_dead_dep =
                job.depends_on.as_slice().iter().any(|dep| dead_names.contains(dep.as_str()));
            if has_dead_dep {
                job.state = crate::types::ci::JobState::Cancelled;
                dead_names.insert(job.name.as_str().to_owned());
                blocked_ids.push(job.id);
                cascade_cancelled.push(TerminatedJobRef {
                    job_id: job.id,
                    run_id,
                    job_name: job.name.clone(),
                    state: crate::types::TerminalJobState::Cancelled,
                    worker: None,
                    finished_at: now.get(),
                    trigger_event,
                    github_check_run_id: job.github_check_run_id,
                });
                newly_dead = true;
            }
        }
        if !newly_dead {
            break;
        }
    }
    if !blocked_ids.is_empty() {
        diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq_any(&blocked_ids))
                .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Queued)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::ci::JobState::Cancelled),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .execute_exact(connection, blocked_ids.len())
        .await?;
    }
    let any_active = jobs.iter().any(|job| {
        matches!(
            job.state,
            crate::types::ci::JobState::Queued
                | crate::types::ci::JobState::Leased
                | crate::types::ci::JobState::Running
                | crate::types::ci::JobState::Stopping
        )
    });
    if any_active {
        let updated: RunRow = diesel::update(
            crate::schema::runs::table
                .filter(crate::schema::runs::id.eq(run_id))
                .filter(crate::schema::runs::state.eq(crate::types::ci::RunState::Running))
                .filter(crate::schema::runs::version.eq(run_row.version)),
        )
        .set((
            crate::schema::runs::version.eq(next_version),
            crate::schema::runs::root_flake_has_x86_64_linux_checks.eq(next_flake_checks),
            crate::schema::runs::updated_at.eq(now),
        ))
        .returning(RunRow::as_select())
        .get_one(connection)
        .await?;
        assert_eq!(updated.id, run_id);
        assert_eq!(updated.version, next_version);
        notify_run_changed(connection, run_id).await?;
        return Ok((RunRecord::from_row(updated)?, cascade_cancelled));
    }
    let any_failed = jobs.iter().any(|job| {
        matches!(
            job.state,
            crate::types::ci::JobState::Failed
                | crate::types::ci::JobState::TimedOut
                | crate::types::ci::JobState::WorkerLost
                | crate::types::ci::JobState::Crashed
                | crate::types::ci::JobState::Incomplete
                | crate::types::ci::JobState::Preempted
        )
    });
    let all_succeeded = jobs.iter().all(|job| job.state == crate::types::ci::JobState::Succeeded);
    let covered = !any_failed
        && run_row.trigger_event == crate::types::ci::RunTriggerEvent::Push
        && is_push_run_covered_by_pr(connection, run_row.id).await?;
    let (final_state, cancel_reason) = if all_succeeded {
        let eval_only_superseded =
            covered && jobs.len() == 1 && jobs[0].kind == crate::types::ci::JobKind::NixEval;
        if eval_only_superseded {
            (
                crate::types::ci::RunState::Cancelled,
                Some(crate::types::ci::RunCancelReason::Superseded),
            )
        } else {
            (crate::types::ci::RunState::Succeeded, None)
        }
    } else if !any_failed && covered {
        (crate::types::ci::RunState::Cancelled, Some(crate::types::ci::RunCancelReason::Superseded))
    } else {
        (crate::types::ci::RunState::Failed, None)
    };
    let updated: RunRow = diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .filter(crate::schema::runs::state.eq(crate::types::ci::RunState::Running))
            .filter(crate::schema::runs::version.eq(run_row.version)),
    )
    .set((
        crate::schema::runs::state.eq(final_state),
        crate::schema::runs::cancel_reason.eq(cancel_reason),
        crate::schema::runs::finished_at.eq(Some(now.get())),
        crate::schema::runs::version.eq(next_version),
        crate::schema::runs::root_flake_has_x86_64_linux_checks.eq(next_flake_checks),
        crate::schema::runs::updated_at.eq(now),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;
    assert_eq!(updated.id, run_id);
    assert_eq!(updated.version, next_version);
    notify_run_changed(connection, run_id).await?;
    Ok((RunRecord::from_row(updated)?, cascade_cancelled))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLogChunk {
    pub job_id: crate::types::JobId,
    pub seq: crate::types::NonNegativeBigint,
    pub stream: crate::types::ci::JobLogStream,
    pub data: crate::types::ci::JobLogChunkData,
    pub byte_offset: crate::types::NonNegativeInteger,
    pub created_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks, check_for_backend(diesel::pg::Pg))]
struct JobLogChunkRow {
    job_id: crate::types::JobId,
    seq: crate::types::NonNegativeBigint,
    stream: crate::types::ci::JobLogStream,
    data: crate::types::ci::JobLogChunkData,
    byte_offset: crate::types::NonNegativeInteger,
    created_at: time::OffsetDateTime,
}

impl From<JobLogChunkRow> for JobLogChunk {
    fn from(row: JobLogChunkRow) -> Self {
        Self {
            job_id: row.job_id,
            seq: row.seq,
            stream: row.stream,
            data: row.data,
            byte_offset: row.byte_offset,
            created_at: row.created_at,
        }
    }
}

type JobLogChunkOctetLength =
    crate::queries::sql_functions::chunk_octet_length<crate::schema::job_log_chunks::data>;
type JobLogMaxSeq =
    crate::queries::sql_functions::max_non_negative_bigint<crate::schema::job_log_chunks::seq>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks, check_for_backend(diesel::pg::Pg))]
struct JobLogTailMetaRow {
    seq: crate::types::NonNegativeBigint,
    byte_offset: crate::types::NonNegativeInteger,
    #[diesel(
        select_expression = crate::queries::sql_functions::chunk_octet_length(
            crate::schema::job_log_chunks::data
        )
    )]
    #[diesel(select_expression_type = JobLogChunkOctetLength)]
    data_len: i32,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks, check_for_backend(diesel::pg::Pg))]
struct JobLogLatestSeqRow {
    job_id: crate::types::JobId,
    #[diesel(
        select_expression = crate::queries::sql_functions::max_non_negative_bigint(
            crate::schema::job_log_chunks::seq
        )
    )]
    #[diesel(select_expression_type = JobLogMaxSeq)]
    latest_seq: Option<crate::types::NonNegativeBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogChunkInput {
    pub stream: crate::types::ci::JobLogStream,
    pub data: crate::types::ci::JobLogChunkData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppendedLogChunks {
    pub chunks_accepted: u64,
    pub last_seq: Option<crate::types::NonNegativeBigint>,
    pub total_bytes: crate::types::NonNegativeInteger,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum AppendLogChunksOutcome {
    Appended(AppendedLogChunks),
    StaleLease,
}

pub async fn append_log_chunks(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    chunks: &[LogChunkInput],
) -> Result<AppendLogChunksOutcome, crate::Error> {
    assert!(!chunks.is_empty(), "append_log_chunks requires at least one chunk");
    assert!(
        chunks.len() <= usize::from(LOG_CHUNKS_APPEND_MAX),
        "append_log_chunks exceeded LOG_CHUNKS_APPEND_MAX: {}",
        chunks.len()
    );
    let now = connection.now();
    let fenced: Option<crate::types::JobId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::ci::JobState::Leased,
            crate::types::ci::JobState::Running,
            crate::types::ci::JobState::Stopping,
        ]))
        .filter(crate::schema::jobs::lease_expires_at.gt(now))
        .select(crate::schema::jobs::id)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    if fenced.is_none() {
        return Ok(AppendLogChunksOutcome::StaleLease);
    }
    let last: Option<JobLogTailMetaRow> = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .select(JobLogTailMetaRow::as_select())
        .order(crate::schema::job_log_chunks::seq.desc())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next();
    let (mut last_seq, mut next_seq_raw, mut next_offset_raw) = match last {
        None => (None, 0_i64, 0_i32),
        Some(prev) => (
            Some(prev.seq),
            (*prev.seq).saturating_add(1),
            (*prev.byte_offset).saturating_add(prev.data_len),
        ),
    };
    let mut rows = Vec::with_capacity(chunks.len());
    let mut truncated = false;
    for chunk in chunks {
        let chunk_len = i32::try_from(chunk.data.as_bytes().len())
            .unwrap_or_else(|_| unreachable!("log chunk max size 65536 fits in i32"));
        if next_offset_raw.saturating_add(chunk_len) > crate::types::ci::JOB_LOG_TOTAL_BYTES_MAX {
            truncated = true;
            break;
        }
        let seq = crate::types::NonNegativeBigint::try_from(next_seq_raw)
            .unwrap_or_else(|_| unreachable!());
        let byte_offset = crate::types::NonNegativeInteger::try_from(next_offset_raw)
            .unwrap_or_else(|_| unreachable!());
        rows.push((
            crate::schema::job_log_chunks::job_id.eq(job_id),
            crate::schema::job_log_chunks::seq.eq(seq),
            crate::schema::job_log_chunks::stream.eq(chunk.stream),
            crate::schema::job_log_chunks::data.eq(&chunk.data),
            crate::schema::job_log_chunks::byte_offset.eq(byte_offset),
            crate::schema::job_log_chunks::created_at.eq(now),
        ));
        last_seq = Some(seq);
        next_seq_raw = next_seq_raw.saturating_add(1);
        next_offset_raw = next_offset_raw.saturating_add(chunk_len);
    }
    let accepted = rows.len();
    if accepted > 0 {
        diesel::insert_into(crate::schema::job_log_chunks::table)
            .values(rows)
            .execute_exact(connection, accepted)
            .await?;
    }
    let chunks_accepted =
        u64::try_from(accepted).unwrap_or_else(|_| unreachable!("batch len fits in u64"));
    let total_bytes = crate::types::NonNegativeInteger::try_from(next_offset_raw)
        .unwrap_or_else(|_| unreachable!("byte offset is non-negative"));
    Ok(AppendLogChunksOutcome::Appended(AppendedLogChunks {
        chunks_accepted,
        last_seq,
        total_bytes,
        truncated,
    }))
}

pub async fn job_exists(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<bool, crate::Error> {
    let found: Option<crate::types::JobId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(crate::schema::jobs::id)
        .load_at_most_one(connection)
        .await?;
    Ok(found.is_some())
}

pub async fn read_log_chunks(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    after_seq: Option<crate::types::NonNegativeBigint>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<JobLogChunk>, crate::Error> {
    read_log_page(connection, job_id, after_seq, limit, None).await
}

async fn read_log_page(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    after_seq: Option<crate::types::NonNegativeBigint>,
    limit: std::num::NonZeroU16,
    attempt: Option<&FinishedTestJob>,
) -> Result<Vec<JobLogChunk>, crate::Error> {
    let mut query = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .order(crate::schema::job_log_chunks::seq.asc())
        .select(JobLogChunkRow::as_select())
        .into_boxed();
    if let Some(seq) = after_seq {
        query = query.filter(crate::schema::job_log_chunks::seq.gt(seq));
    }
    if let Some(job) = attempt {
        if let Some(first) = job.first_log_seq {
            query = query.filter(crate::schema::job_log_chunks::seq.ge(first));
        } else if *job.attempt > 1 {
            let Some(start) = job.started_at else { return Ok(Vec::new()) };
            query = query
                .filter(crate::schema::job_log_chunks::created_at.between(start, job.finished_at));
        }
    }
    let rows = query.load_up_to(connection, limit).await?;
    Ok(rows.into_iter().map(JobLogChunk::from).collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLogCursor {
    pub job_state: crate::types::ci::JobState,
    pub run_version: crate::types::PositiveBigint,
    pub latest_seq: Option<crate::types::NonNegativeBigint>,
}

pub async fn read_job_log_cursors(
    connection: &mut crate::ReadConnection<'_>,
    job_ids: &[crate::types::JobId],
) -> Result<Vec<(crate::types::JobId, JobLogCursor)>, crate::Error> {
    if job_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(
        u16::try_from(job_ids.len()).is_ok(),
        "read_job_log_cursors exceeded u16::MAX keys: {}",
        job_ids.len()
    );
    let limit =
        u16::try_from(job_ids.len()).unwrap_or_else(|_| unreachable!("checked <= u16::MAX"));
    let states: Vec<JobIdRunStateRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq_any(job_ids))
        .select(JobIdRunStateRow::as_select())
        .load_at_most(connection, limit)
        .await?;
    let mut run_ids: Vec<crate::types::RunId> = states.iter().map(|row| row.run_id).collect();
    run_ids.sort_unstable();
    run_ids.dedup();
    let run_limit = u16::try_from(run_ids.len())
        .unwrap_or_else(|_| unreachable!("run_ids.len() <= states.len()"));
    let run_versions: std::collections::BTreeMap<
        crate::types::RunId,
        crate::types::PositiveBigint,
    > = if run_ids.is_empty() {
        std::collections::BTreeMap::new()
    } else {
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq_any(&run_ids))
            .select(RunIdVersionRow::as_select())
            .load_at_most(connection, run_limit)
            .await?
            .into_iter()
            .map(|row| (row.id, row.version))
            .collect()
    };
    let state_job_ids: Vec<crate::types::JobId> = states.iter().map(|row| row.id).collect();
    let latest_seqs: std::collections::BTreeMap<
        crate::types::JobId,
        crate::types::NonNegativeBigint,
    > = if state_job_ids.is_empty() {
        std::collections::BTreeMap::new()
    } else {
        let seq_limit = u16::try_from(state_job_ids.len())
            .unwrap_or_else(|_| unreachable!("state_job_ids.len() <= limit"));
        crate::schema::job_log_chunks::table
            .filter(crate::schema::job_log_chunks::job_id.eq_any(&state_job_ids))
            .group_by(crate::schema::job_log_chunks::job_id)
            .select(JobLogLatestSeqRow::as_select())
            .load_at_most(connection, seq_limit)
            .await?
            .into_iter()
            .filter_map(|row| row.latest_seq.map(|seq| (row.job_id, seq)))
            .collect()
    };
    let mut out = Vec::with_capacity(states.len());
    for JobIdRunStateRow { id: job_id, run_id, state: job_state } in states {
        let Some(&run_version) = run_versions.get(&run_id) else {
            continue;
        };
        let latest_seq = latest_seqs.get(&job_id).copied();
        out.push((job_id, JobLogCursor { job_state, run_version, latest_seq }));
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum SetCheckRunIdOutcome {
    Updated,
    AlreadySet(crate::types::PositiveBigint),
    NotFound,
}

pub async fn set_job_github_check_run_id(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    check_run_id: crate::types::PositiveBigint,
) -> Result<SetCheckRunIdOutcome, crate::Error> {
    let now = connection.now();
    let existing: Option<Option<crate::types::PositiveBigint>> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(crate::schema::jobs::github_check_run_id)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(current) = existing else {
        return Ok(SetCheckRunIdOutcome::NotFound);
    };
    if let Some(existing_id) = current {
        return Ok(SetCheckRunIdOutcome::AlreadySet(existing_id));
    }
    diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::github_check_run_id.is_null()),
    )
    .set((
        crate::schema::jobs::github_check_run_id.eq(Some(check_run_id)),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .execute_one(connection)
    .await?;
    Ok(SetCheckRunIdOutcome::Updated)
}

pub async fn set_run_github_check_run_id(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    check_run_id: crate::types::PositiveBigint,
) -> Result<SetCheckRunIdOutcome, crate::Error> {
    let now = connection.now();
    let existing: Option<Option<crate::types::PositiveBigint>> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(crate::schema::runs::github_check_run_id)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(current) = existing else {
        return Ok(SetCheckRunIdOutcome::NotFound);
    };
    if let Some(existing_id) = current {
        return Ok(SetCheckRunIdOutcome::AlreadySet(existing_id));
    }
    diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .filter(crate::schema::runs::github_check_run_id.is_null()),
    )
    .set((
        crate::schema::runs::github_check_run_id.eq(Some(check_run_id)),
        crate::schema::runs::updated_at.eq(now),
    ))
    .execute_one(connection)
    .await?;
    Ok(SetCheckRunIdOutcome::Updated)
}

pub async fn is_job_terminal(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<bool, crate::Error> {
    let state: Option<crate::types::ci::JobState> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(crate::schema::jobs::state)
        .load_at_most_one(connection)
        .await?;
    Ok(state.is_some_and(crate::types::ci::JobState::is_terminal))
}

pub async fn is_run_terminal(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<bool, crate::Error> {
    let state: Option<crate::types::ci::RunState> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(crate::schema::runs::state)
        .load_at_most_one(connection)
        .await?;
    Ok(state.is_some_and(crate::types::ci::RunState::is_terminal))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCheckContext {
    pub project: crate::queries::ci_projects::Project,
    pub run: RunRecord,
    pub jobs: Vec<JobRecord>,
    pub covered_by_pull_request: bool,
}

pub async fn get_run_check_context(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<RunCheckContext>, crate::Error> {
    let Some(run_with_jobs) = get_run(connection, run_id).await? else {
        return Ok(None);
    };
    let project =
        crate::queries::ci_projects::get_project(connection, run_with_jobs.run.project_id).await?;
    assert_eq!(project.id, run_with_jobs.run.project_id);
    let covered_by_pull_request = run_with_jobs.run.trigger.event()
        == crate::types::ci::RunTriggerEvent::Push
        && is_push_run_covered_by_pr(connection, run_with_jobs.run.id).await?;
    Ok(Some(RunCheckContext {
        project,
        run: run_with_jobs.run,
        jobs: run_with_jobs.jobs,
        covered_by_pull_request,
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobCheckContext {
    pub project: crate::queries::ci_projects::Project,
    pub run: RunRecord,
    pub job: JobRecord,
    pub covered_by_pull_request: bool,
}

pub async fn get_job_check_context(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<Option<JobCheckContext>, crate::Error> {
    let job_row: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(JobRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(job_row) = job_row else {
        return Ok(None);
    };
    let job = JobRecord::from_row(job_row)?;
    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(job.run_id))
        .select(RunRow::as_select())
        .load_one(connection)
        .await?;
    let run = RunRecord::from_row(run_row)?;
    let project = crate::queries::ci_projects::get_project(connection, run.project_id).await?;
    let covered_by_pull_request = run.trigger.event() == crate::types::ci::RunTriggerEvent::Push
        && is_push_run_covered_by_pr(connection, run.id).await?;
    Ok(Some(JobCheckContext { project, run, job, covered_by_pull_request }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTail {
    pub bytes: Vec<u8>,
    pub truncated: bool,
}

const LOG_TAIL_PAGES_MAX: u16 = 64;

pub async fn read_log_tail(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    max_bytes: usize,
) -> Result<LogTail, crate::Error> {
    assert!(max_bytes > 0);
    let page_size = std::num::NonZeroU16::new(LOG_CHUNKS_PAGE_MAX)
        .unwrap_or_else(|| unreachable!("LOG_CHUNKS_PAGE_MAX is non-zero"));
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut total_bytes: usize = 0;
    let mut truncated = false;
    let mut before_seq: Option<crate::types::NonNegativeBigint> = None;

    for _ in 0..LOG_TAIL_PAGES_MAX {
        let rows: Vec<JobLogChunkRow> = match before_seq {
            Some(cursor) => {
                crate::schema::job_log_chunks::table
                    .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
                    .filter(crate::schema::job_log_chunks::seq.lt(cursor))
                    .select(JobLogChunkRow::as_select())
                    .order(crate::schema::job_log_chunks::seq.desc())
                    .load_up_to(connection, page_size)
                    .await?
            },
            None => {
                crate::schema::job_log_chunks::table
                    .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
                    .select(JobLogChunkRow::as_select())
                    .order(crate::schema::job_log_chunks::seq.desc())
                    .load_up_to(connection, page_size)
                    .await?
            },
        };
        if rows.is_empty() {
            break;
        }
        let fetched_full_page = rows.len() == usize::from(LOG_CHUNKS_PAGE_MAX);
        for row in rows {
            before_seq = Some(row.seq);
            let chunk = row.data.into_vec();
            let remaining = max_bytes.saturating_sub(total_bytes);
            if chunk.len() > remaining {
                if remaining > 0 {
                    let start = chunk.len() - remaining;
                    chunks.push(chunk[start..].to_vec());
                    total_bytes += remaining;
                }
                truncated = true;
                break;
            }
            total_bytes += chunk.len();
            chunks.push(chunk);
        }
        if truncated {
            break;
        }
        if !fetched_full_page {
            break;
        }
        if let Some(cursor) = before_seq
            && *cursor == 0
        {
            break;
        }
    }
    if !truncated && before_seq.is_some_and(|cursor| *cursor > 0) {
        truncated = true;
    }

    chunks.reverse();
    let mut bytes = Vec::with_capacity(total_bytes);
    for chunk in chunks {
        bytes.extend_from_slice(&chunk);
    }
    assert!(bytes.len() <= max_bytes);
    Ok(LogTail { bytes, truncated })
}

#[derive(Clone, Debug, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
pub struct FinishedTestJob {
    id: crate::types::JobId,
    attempt: crate::types::NonNegativeSmallint,
    run_id: crate::types::RunId,
    #[diesel(select_expression = crate::schema::runs::project_id)]
    #[diesel(select_expression_type = crate::schema::runs::project_id)]
    project_id: crate::types::ProjectId,
    name: crate::types::ci::JobName,
    kind: crate::types::ci::JobKind,
    required_arch: crate::types::ci::WorkerArch,
    first_log_seq: Option<crate::types::NonNegativeBigint>,
    started_at: Option<time::OffsetDateTime>,
    #[diesel(select_expression = crate::schema::jobs::finished_at.assume_not_null())]
    #[diesel(select_expression_type = diesel::dsl::AssumeNotNull<crate::schema::jobs::finished_at>)]
    finished_at: time::OffsetDateTime,
}

pub async fn read_attempt_log_chunks(
    connection: &mut crate::ReadConnection<'_>,
    job: &FinishedTestJob,
    after_seq: Option<crate::types::NonNegativeBigint>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<JobLogChunk>, crate::Error> {
    read_log_page(connection, job.id, after_seq, limit, Some(job)).await
}

pub async fn finished_test_job(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    attempt: crate::types::NonNegativeSmallint,
) -> Result<Option<FinishedTestJob>, crate::Error> {
    if *attempt == 0 {
        return Ok(None);
    }
    crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::attempt.eq(attempt))
        .filter(crate::schema::jobs::finished_at.is_not_null())
        .select(FinishedTestJob::as_select())
        .load_at_most_one(connection)
        .await
}

pub const MAIN_TEST_JOBS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(3).unwrap();

pub async fn earlier_main_test_jobs(
    connection: &mut crate::ReadConnection<'_>,
    job: &FinishedTestJob,
) -> Result<Vec<FinishedTestJob>, crate::Error> {
    let main = crate::types::ci::GitRefName::parse("refs/heads/main")
        .unwrap_or_else(|_| unreachable!("main is a valid branch ref"));
    crate::schema::runs::table
        .inner_join(
            crate::schema::jobs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::runs::project_id.eq(job.project_id))
        .filter(crate::schema::runs::ref_name.eq(main))
        .filter(crate::schema::runs::id.lt(job.run_id))
        .filter(crate::schema::jobs::name.eq(&job.name))
        .filter(crate::schema::jobs::kind.eq(job.kind))
        .filter(crate::schema::jobs::required_arch.eq(job.required_arch))
        .filter(crate::schema::jobs::state.eq(crate::types::ci::JobState::Succeeded))
        .filter(crate::schema::jobs::started_at.is_not_null())
        .filter(crate::schema::jobs::finished_at.le(job.started_at))
        .order(crate::schema::runs::id.desc())
        .select(FinishedTestJob::as_select())
        .load_up_to(connection, MAIN_TEST_JOBS_MAX)
        .await
}
