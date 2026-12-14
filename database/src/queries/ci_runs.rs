use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LEASE_TTL_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const LEASE_TTL_MAX: std::time::Duration = std::time::Duration::from_hours(1);
pub const LEASE_TTL_DEFAULT: std::time::Duration = std::time::Duration::from_secs(60);
pub const RUN_JOBS_MAX: u16 = 512;
pub const LOG_CHUNKS_PAGE_MAX: u16 = 256;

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
    Push { base_sha: Option<crate::types::Commit> },
    PullRequest { pr_number: crate::types::PositiveInteger, base_sha: crate::types::Commit },
    Manual { base_sha: Option<crate::types::Commit> },
    Schedule { base_sha: Option<crate::types::Commit> },
    Idle { base_sha: Option<crate::types::Commit> },
}

impl RunTrigger {
    #[must_use]
    pub const fn event(&self) -> crate::types::RunTriggerEvent {
        match self {
            Self::Push { .. } => crate::types::RunTriggerEvent::Push,
            Self::PullRequest { .. } => crate::types::RunTriggerEvent::PullRequest,
            Self::Manual { .. } => crate::types::RunTriggerEvent::Manual,
            Self::Schedule { .. } => crate::types::RunTriggerEvent::Schedule,
            Self::Idle { .. } => crate::types::RunTriggerEvent::Idle,
        }
    }

    #[must_use]
    pub const fn base_sha(&self) -> Option<&crate::types::Commit> {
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
        reason: crate::types::RunCancelReason,
    },
}

impl RunLifecycle {
    #[must_use]
    pub const fn state(self) -> crate::types::RunState {
        match self {
            Self::Pending => crate::types::RunState::Pending,
            Self::Running { .. } => crate::types::RunState::Running,
            Self::Succeeded { .. } => crate::types::RunState::Succeeded,
            Self::Failed { .. } => crate::types::RunState::Failed,
            Self::Cancelled { .. } => crate::types::RunState::Cancelled,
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
    pub ref_name: crate::types::GitRefName,
    pub head_sha: crate::types::Commit,
    pub actor: crate::types::GithubActor,
    pub lifecycle: RunLifecycle,
    pub version: crate::types::PositiveBigint,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct RunRow {
    id: crate::types::RunId,
    project_id: crate::types::ProjectId,
    trigger_event: crate::types::RunTriggerEvent,
    ref_name: crate::types::GitRefName,
    head_sha: crate::types::Commit,
    base_sha: Option<crate::types::Commit>,
    pr_number: Option<crate::types::PositiveInteger>,
    actor: crate::types::GithubActor,
    state: crate::types::RunState,
    cancel_reason: Option<crate::types::RunCancelReason>,
    version: crate::types::PositiveBigint,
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
            state,
            cancel_reason,
            version,
            created_at,
            started_at,
            finished_at,
            updated_at,
        } = row;
        let corrupt = |message: String| {
            crate::Error::Query(diesel::result::Error::DeserializationError(message.into()))
        };
        let trigger = match (trigger_event, pr_number, base_sha) {
            (crate::types::RunTriggerEvent::Push, None, base_sha) => RunTrigger::Push { base_sha },
            (crate::types::RunTriggerEvent::PullRequest, Some(pr_number), Some(base_sha))
                if ref_name.as_str().starts_with("refs/pull/") =>
            {
                RunTrigger::PullRequest { pr_number, base_sha }
            },
            (crate::types::RunTriggerEvent::Manual, None, base_sha) => {
                RunTrigger::Manual { base_sha }
            },
            (crate::types::RunTriggerEvent::Schedule, None, base_sha) => {
                RunTrigger::Schedule { base_sha }
            },
            (crate::types::RunTriggerEvent::Idle, None, base_sha) => RunTrigger::Idle { base_sha },
            _ => return Err(corrupt(format!("run {} has inconsistent trigger fields", *id))),
        };
        let lifecycle = match (state, started_at, finished_at, cancel_reason) {
            (crate::types::RunState::Pending, None, None, None) => RunLifecycle::Pending,
            (crate::types::RunState::Running, Some(started_at), None, None) => {
                RunLifecycle::Running { started_at }
            },
            (crate::types::RunState::Succeeded, Some(started_at), Some(finished_at), None) => {
                RunLifecycle::Succeeded { started_at, finished_at }
            },
            (crate::types::RunState::Failed, Some(started_at), Some(finished_at), None) => {
                RunLifecycle::Failed { started_at, finished_at }
            },
            (crate::types::RunState::Cancelled, started_at, Some(finished_at), Some(reason)) => {
                RunLifecycle::Cancelled { started_at, finished_at, reason }
            },
            _ => return Err(corrupt(format!("run {} has inconsistent state={state:?}", *id))),
        };
        Ok(Self {
            id,
            project_id,
            trigger,
            ref_name,
            head_sha,
            actor,
            lifecycle,
            version,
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
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Failed {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        exit_code: Option<std::num::NonZeroI32>,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Cancelled {
        leased_by: Option<(crate::types::WorkerId, crate::types::LeaseId)>,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    TimedOut {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    WorkerLost {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Crashed {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
        exit_code: Option<i32>,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Incomplete {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: time::OffsetDateTime,
        finished_at: time::OffsetDateTime,
        exit_code: Option<i32>,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Preempted {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
}

impl JobLifecycle {
    #[must_use]
    pub const fn state(&self) -> crate::types::JobState {
        match self {
            Self::Queued { .. } => crate::types::JobState::Queued,
            Self::Leased { .. } => crate::types::JobState::Leased,
            Self::Running { .. } => crate::types::JobState::Running,
            Self::Stopping { .. } => crate::types::JobState::Stopping,
            Self::Succeeded { .. } => crate::types::JobState::Succeeded,
            Self::Failed { .. } => crate::types::JobState::Failed,
            Self::Cancelled { .. } => crate::types::JobState::Cancelled,
            Self::TimedOut { .. } => crate::types::JobState::TimedOut,
            Self::WorkerLost { .. } => crate::types::JobState::WorkerLost,
            Self::Crashed { .. } => crate::types::JobState::Crashed,
            Self::Incomplete { .. } => crate::types::JobState::Incomplete,
            Self::Preempted { .. } => crate::types::JobState::Preempted,
        }
    }

    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        self.state().is_terminal()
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
    pub run_id: crate::types::RunId,
    pub name: crate::types::JobName,
    pub kind: crate::types::JobKind,
    pub depends_on: crate::types::ci::JobDependencies,
    pub required_arch: crate::types::WorkerArch,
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
    run_id: crate::types::RunId,
    name: crate::types::JobName,
    kind: crate::types::JobKind,
    depends_on: crate::types::ci::JobDependencies,
    required_arch: crate::types::WorkerArch,
    required_labels: crate::types::ci::Labels,
    spec_json: crate::types::ci::JobSpecJson,
    state: crate::types::JobState,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    worker_id: Option<crate::types::WorkerId>,
    lease_id: crate::types::NonNegativeBigint,
    lease_expires_at: Option<time::OffsetDateTime>,
    github_check_run_id: Option<crate::types::PositiveBigint>,
    summary_markdown: Option<crate::types::SummaryMarkdown>,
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
        let lifecycle = match state {
            crate::types::JobState::Queued => {
                if worker_id.is_some()
                    || lease_expires_at.is_some()
                    || started_at.is_some()
                    || finished_at.is_some()
                    || exit_code.is_some()
                    || summary_markdown.is_some()
                    || *attempt >= max_attempts.get()
                {
                    return Err(corrupt(format!("queued job {} has lease/result fields", *id)));
                }
                JobLifecycle::Queued { last_lease_id: positive_lease }
            },
            crate::types::JobState::Leased => {
                let (
                    Some(worker_id),
                    Some(lease_id),
                    Some(lease_expires_at),
                    None,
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
                    return Err(corrupt(format!("leased job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("leased job {} has attempt 0", *id)));
                }
                JobLifecycle::Leased { worker_id, lease_id, lease_expires_at }
            },
            crate::types::JobState::Running => {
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
                if *attempt == 0 {
                    return Err(corrupt(format!("running job {} has attempt 0", *id)));
                }
                JobLifecycle::Running { worker_id, lease_id, lease_expires_at, started_at }
            },
            crate::types::JobState::Stopping => {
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
            crate::types::JobState::Succeeded => {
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
            crate::types::JobState::Failed => {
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
            crate::types::JobState::Cancelled => {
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
            crate::types::JobState::TimedOut => {
                let (Some(worker_id), Some(lease_id), None, Some(finished_at), None) =
                    (worker_id, positive_lease, lease_expires_at, finished_at, exit_code)
                else {
                    return Err(corrupt(format!("timed_out job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("timed_out job {} has attempt 0", *id)));
                }
                JobLifecycle::TimedOut {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    summary_markdown,
                }
            },
            crate::types::JobState::WorkerLost => {
                let (Some(worker_id), Some(lease_id), None, Some(finished_at), None) =
                    (worker_id, positive_lease, lease_expires_at, finished_at, exit_code)
                else {
                    return Err(corrupt(format!(
                        "worker_lost job {} has inconsistent fields",
                        *id
                    )));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("worker_lost job {} has attempt 0", *id)));
                }
                JobLifecycle::WorkerLost {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    summary_markdown,
                }
            },
            crate::types::JobState::Crashed => {
                if kind != crate::types::JobKind::Fuzz {
                    return Err(corrupt(format!("crashed job {} is not a fuzz job", *id)));
                }
                let (Some(worker_id), Some(lease_id), None, Some(started_at), Some(finished_at)) =
                    (worker_id, positive_lease, lease_expires_at, started_at, finished_at)
                else {
                    return Err(corrupt(format!("crashed job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("crashed job {} has attempt 0", *id)));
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
            crate::types::JobState::Incomplete => {
                if kind != crate::types::JobKind::Mutation {
                    return Err(corrupt(format!("incomplete job {} is not a mutation job", *id)));
                }
                let (Some(worker_id), Some(lease_id), None, Some(started_at), Some(finished_at)) =
                    (worker_id, positive_lease, lease_expires_at, started_at, finished_at)
                else {
                    return Err(corrupt(format!("incomplete job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("incomplete job {} has attempt 0", *id)));
                }
                JobLifecycle::Incomplete {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    exit_code,
                    summary_markdown,
                }
            },
            crate::types::JobState::Preempted => {
                let (Some(worker_id), Some(lease_id), None, Some(finished_at), None) =
                    (worker_id, positive_lease, lease_expires_at, finished_at, exit_code)
                else {
                    return Err(corrupt(format!("preempted job {} has inconsistent fields", *id)));
                };
                if *attempt == 0 {
                    return Err(corrupt(format!("preempted job {} has attempt 0", *id)));
                }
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
    pub name: crate::types::JobName,
    pub kind: crate::types::JobKind,
    pub depends_on: crate::types::ci::JobDependencies,
    pub required_arch: crate::types::WorkerArch,
    pub required_labels: crate::types::ci::Labels,
    pub spec_json: crate::types::ci::JobSpecJson,
    pub max_attempts: crate::types::ci::MaxAttempts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRunInput {
    pub project_id: crate::types::ProjectId,
    pub trigger: RunTrigger,
    pub ref_name: crate::types::GitRefName,
    pub head_sha: crate::types::Commit,
    pub actor: crate::types::GithubActor,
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

fn validate_dag(
    existing: &[(crate::types::JobName, crate::types::ci::JobDependencies)],
    incoming: &[NewJobSpec],
) -> bool {
    if incoming.is_empty() || existing.len() + incoming.len() > usize::from(RUN_JOBS_MAX) {
        return false;
    }
    let mut edges: std::collections::BTreeMap<&str, Vec<&str>> = std::collections::BTreeMap::new();
    for (name, deps) in existing {
        edges.insert(
            name.as_str(),
            deps.as_slice().iter().map(crate::types::JobName::as_str).collect(),
        );
    }
    for job in incoming {
        if edges.contains_key(job.name.as_str()) {
            return false;
        }
        edges.insert(
            job.name.as_str(),
            job.depends_on.as_slice().iter().map(crate::types::JobName::as_str).collect(),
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

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ProjectRunEligibilityRow {
    enabled: bool,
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
        Some(ProjectRunEligibilityRow { enabled: true, installation_id: None }) => {
            return Ok(CreateRunOutcome::AppNotInstalled);
        },
        Some(ProjectRunEligibilityRow { enabled: true, installation_id: Some(_) }) => {},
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
            crate::schema::runs::state.eq(crate::types::RunState::Pending),
            crate::schema::runs::cancel_reason.eq(None::<crate::types::RunCancelReason>),
            crate::schema::runs::version.eq(one),
            crate::schema::runs::created_at.eq(now),
            crate::schema::runs::started_at.eq(None::<time::OffsetDateTime>),
            crate::schema::runs::finished_at.eq(None::<time::OffsetDateTime>),
            crate::schema::runs::updated_at.eq(now),
        ))
        .returning(RunRow::as_select())
        .get_one(connection)
        .await?;
    let run = RunRecord::from_row(run_row)?;
    let zero_attempt =
        crate::types::NonNegativeSmallint::try_from(0).unwrap_or_else(|_| unreachable!());
    let zero_lease =
        crate::types::NonNegativeBigint::try_from(0).unwrap_or_else(|_| unreachable!());
    let empty_summary = serde_json::json!({});
    let mut jobs = Vec::with_capacity(input.jobs.len());
    for job in &input.jobs {
        let job_public_id = crate::types::Uuidv7::new(now);
        let row: JobRow = diesel::insert_into(crate::schema::jobs::table)
            .values((
                crate::schema::jobs::public_id.eq(job_public_id),
                crate::schema::jobs::run_id.eq(run.id),
                crate::schema::jobs::target_id.eq(None::<crate::types::TargetId>),
                crate::schema::jobs::name.eq(&job.name),
                crate::schema::jobs::kind.eq(job.kind),
                crate::schema::jobs::depends_on.eq(&job.depends_on),
                crate::schema::jobs::required_arch.eq(job.required_arch),
                crate::schema::jobs::required_labels.eq(&job.required_labels),
                crate::schema::jobs::spec_json.eq(&job.spec_json),
                crate::schema::jobs::state.eq(crate::types::JobState::Queued),
                crate::schema::jobs::attempt.eq(zero_attempt),
                crate::schema::jobs::max_attempts.eq(job.max_attempts),
                crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::lease_id.eq(zero_lease),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::github_check_run_id.eq(None::<crate::types::PositiveBigint>),
                crate::schema::jobs::summary_markdown.eq(None::<crate::types::SummaryMarkdown>),
                crate::schema::jobs::summary_json.eq(&empty_summary),
                crate::schema::jobs::exit_code.eq(None::<i32>),
                crate::schema::jobs::created_at.eq(now),
                crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::finished_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        jobs.push(JobRecord::from_row(row)?);
    }
    notify_run_changed(connection, run.id).await?;
    Ok(CreateRunOutcome::Created(Box::new(RunWithJobs { run, jobs })))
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
    limit: std::num::NonZeroU16,
) -> Result<Vec<RunRecord>, crate::Error> {
    let rows: Vec<RunRow> = match project_id {
        Some(project_id) => {
            crate::schema::runs::table
                .filter(crate::schema::runs::project_id.eq(project_id))
                .select(RunRow::as_select())
                .order((crate::schema::runs::created_at.desc(), crate::schema::runs::id.desc()))
                .load_up_to(connection, limit)
                .await?
        },
        None => {
            crate::schema::runs::table
                .select(RunRow::as_select())
                .order((crate::schema::runs::created_at.desc(), crate::schema::runs::id.desc()))
                .load_up_to(connection, limit)
                .await?
        },
    };
    rows.into_iter().map(RunRecord::from_row).collect()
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
    reason: crate::types::RunCancelReason,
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
    reason: crate::types::RunCancelReason,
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
                .eq_any([crate::types::RunState::Pending, crate::types::RunState::Running]),
        ),
    )
    .set((
        crate::schema::runs::state.eq(crate::types::RunState::Cancelled),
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
                crate::types::JobState::Queued,
                crate::types::JobState::Leased,
                crate::types::JobState::Running,
                crate::types::JobState::Stopping,
            ]),
        ),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
        crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::finished_at.eq(Some(now.get())),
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
pub struct LeasedJob {
    pub job: JobRecord,
    pub run: RunRecord,
    pub worker_name: crate::types::WorkerName,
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
struct JobDependencyStateRow {
    state: crate::types::JobState,
    finished_at: Option<time::OffsetDateTime>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Diesel projection of workers table capability and control columns"
)]
#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerLeaseEligibilityRow {
    name: crate::types::WorkerName,
    status: crate::types::WorkerStatus,
    arch: crate::types::WorkerArch,
    cap_nix: bool,
    cap_nix_eval_jobs: bool,
    labels: crate::types::ci::Labels,
    max_concurrency: crate::types::ci::MaxConcurrency,
    paused: bool,
    accepting_work: bool,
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
    if worker.status != crate::types::WorkerStatus::Online
        || worker.paused
        || !worker.accepting_work
    {
        return Ok(LeaseJobOutcome::WorkerNotEligible);
    }
    let active_leases: i64 = crate::schema::jobs::table
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::JobState::Leased,
            crate::types::JobState::Running,
            crate::types::JobState::Stopping,
        ]))
        .count()
        .load_one(connection)
        .await?;
    if active_leases >= i64::from(worker.max_concurrency.get()) {
        return Ok(LeaseJobOutcome::AtCapacity);
    }

    let candidate_limit = std::num::NonZeroU16::new(RUN_JOBS_MAX).unwrap_or_else(|| unreachable!());
    let candidates: Vec<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
        .filter(crate::schema::jobs::required_arch.eq(worker.arch))
        .select(JobRow::as_select())
        .order((crate::schema::jobs::created_at.asc(), crate::schema::jobs::id.asc()))
        .load_up_to(connection, candidate_limit)
        .await?;

    let mut chosen = None;
    let mut run_states: std::collections::BTreeMap<crate::types::RunId, crate::types::RunState> =
        std::collections::BTreeMap::new();
    for candidate in candidates {
        let capability_ok = match candidate.kind {
            crate::types::JobKind::NixEval => worker.cap_nix_eval_jobs,
            crate::types::JobKind::NixBuild => worker.cap_nix,
            crate::types::JobKind::Step => true,
            crate::types::JobKind::Fuzz | crate::types::JobKind::Mutation => false,
        };
        if !capability_ok {
            continue;
        }
        if !worker.labels.contains_all(&candidate.required_labels) {
            continue;
        }
        let run_state = if let Some(&cached) = run_states.get(&candidate.run_id) {
            cached
        } else {
            let loaded: crate::types::RunState = crate::schema::runs::table
                .filter(crate::schema::runs::id.eq(candidate.run_id))
                .select(crate::schema::runs::state)
                .load_one(connection)
                .await?;
            run_states.insert(candidate.run_id, loaded);
            loaded
        };
        if !matches!(run_state, crate::types::RunState::Pending | crate::types::RunState::Running) {
            continue;
        }
        let mut deps_finished_at = None;
        if !candidate.depends_on.as_slice().is_empty() {
            let dep_rows: Vec<JobDependencyStateRow> = crate::schema::jobs::table
                .filter(crate::schema::jobs::run_id.eq(candidate.run_id))
                .filter(crate::schema::jobs::name.eq_any(candidate.depends_on.as_slice()))
                .select(JobDependencyStateRow::as_select())
                .load_at_most(connection, RUN_JOBS_MAX)
                .await?;
            let all_succeeded = dep_rows.len() == candidate.depends_on.as_slice().len()
                && dep_rows.iter().all(|row| row.state == crate::types::JobState::Succeeded);
            if !all_succeeded {
                continue;
            }
            deps_finished_at = dep_rows.iter().filter_map(|row| row.finished_at).max();
            assert!(
                deps_finished_at.is_some(),
                "succeeded dependency jobs must have finished_at set"
            );
        }
        chosen = Some((candidate, deps_finished_at));
        break;
    }

    let Some((candidate, deps_finished_at)) = chosen else {
        return Ok(LeaseJobOutcome::NoEligibleJob);
    };

    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(candidate.run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_one(connection)
        .await?;
    if !matches!(run_row.state, crate::types::RunState::Pending | crate::types::RunState::Running) {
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
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued)),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::Leased),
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
    let next_version = next_run_version(run_row.version)?;
    let updated_run_row = if run_row.state == crate::types::RunState::Pending {
        diesel::update(
            crate::schema::runs::table
                .filter(crate::schema::runs::id.eq(job.run_id))
                .filter(crate::schema::runs::state.eq(crate::types::RunState::Pending)),
        )
        .set((
            crate::schema::runs::state.eq(crate::types::RunState::Running),
            crate::schema::runs::started_at.eq(Some(now.get())),
            crate::schema::runs::version.eq(next_version),
            crate::schema::runs::updated_at.eq(now),
        ))
        .returning(RunRow::as_select())
        .get_one(connection)
        .await?
    } else {
        diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(job.run_id)))
            .set((
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?
    };
    let run = RunRecord::from_row(updated_run_row)?;
    notify_run_changed(connection, run.id).await?;
    Ok(LeaseJobOutcome::Leased(Box::new(LeasedJob {
        job,
        run,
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
        started: Option<crate::types::RunTriggerEvent>,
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
        let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
            .filter(crate::schema::jobs::lease_id.eq(lease_id))
            .select(crate::schema::jobs::run_id)
            .load_at_most_one(connection)
            .await?;
        let Some(run_id) = run_id else {
            return Ok(RenewLeaseOutcome::StaleLease);
        };
        let run_row: RunRow = crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .select(RunRow::as_select())
            .for_update()
            .load_one(connection)
            .await?;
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
    if current.state == crate::types::JobState::Cancelled {
        return Ok(RenewLeaseOutcome::Cancelled);
    }
    let Some(existing_expiry) = current.lease_expires_at else {
        return Ok(RenewLeaseOutcome::StaleLease);
    };
    if existing_expiry <= now.get() {
        return Ok(RenewLeaseOutcome::StaleLease);
    }
    let next_expiry = existing_expiry.max(now.get() + lease_ttl.get());
    if mark_running && current.state == crate::types::JobState::Leased {
        let run_row = locked_run.unwrap_or_else(|| unreachable!("locked_run set for mark_running"));
        let updated: JobRow = diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(crate::schema::jobs::state.eq(crate::types::JobState::Leased))
                .filter(crate::schema::jobs::lease_expires_at.gt(now)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::JobState::Running),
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
    if !matches!(current.state, crate::types::JobState::Leased | crate::types::JobState::Running) {
        return Ok(RenewLeaseOutcome::StaleLease);
    }
    let updated: JobRow = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
            .filter(crate::schema::jobs::lease_id.eq(lease_id))
            .filter(
                crate::schema::jobs::state
                    .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
            )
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
    Inserted(Vec<JobRecord>),
    StaleLease,
    NotEvalJob,
    InvalidDag,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct JobNameDepsRow {
    name: crate::types::JobName,
    depends_on: crate::types::ci::JobDependencies,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct JobReconcileRow {
    id: crate::types::JobId,
    name: crate::types::JobName,
    depends_on: crate::types::ci::JobDependencies,
    state: crate::types::JobState,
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
struct WorkerActiveJobRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    name: crate::types::JobName,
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
    state: crate::types::JobState,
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
    let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(eval_job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .select(crate::schema::jobs::run_id)
        .load_at_most_one(connection)
        .await?;
    let Some(run_id) = run_id else {
        return Ok(ReportEvalJobsOutcome::StaleLease);
    };
    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_one(connection)
        .await?;
    let eval_row: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(eval_job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Running))
        .filter(crate::schema::jobs::lease_expires_at.gt(now))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(eval_row) = eval_row else {
        return Ok(ReportEvalJobsOutcome::StaleLease);
    };
    if eval_row.kind != crate::types::JobKind::NixEval {
        return Ok(ReportEvalJobsOutcome::NotEvalJob);
    }
    let existing_rows: Vec<JobNameDepsRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(eval_row.run_id))
        .select(JobNameDepsRow::as_select())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    let existing_pairs: Vec<(crate::types::JobName, crate::types::ci::JobDependencies)> =
        existing_rows.into_iter().map(|row| (row.name, row.depends_on)).collect();
    if !validate_dag(&existing_pairs, new_jobs) {
        return Ok(ReportEvalJobsOutcome::InvalidDag);
    }
    let zero_attempt =
        crate::types::NonNegativeSmallint::try_from(0).unwrap_or_else(|_| unreachable!());
    let zero_lease =
        crate::types::NonNegativeBigint::try_from(0).unwrap_or_else(|_| unreachable!());
    let empty_summary = serde_json::json!({});
    let mut inserted = Vec::with_capacity(new_jobs.len());
    for job in new_jobs {
        let job_public_id = crate::types::Uuidv7::new(now);
        let row: JobRow = diesel::insert_into(crate::schema::jobs::table)
            .values((
                crate::schema::jobs::public_id.eq(job_public_id),
                crate::schema::jobs::run_id.eq(eval_row.run_id),
                crate::schema::jobs::target_id.eq(None::<crate::types::TargetId>),
                crate::schema::jobs::name.eq(&job.name),
                crate::schema::jobs::kind.eq(job.kind),
                crate::schema::jobs::depends_on.eq(&job.depends_on),
                crate::schema::jobs::required_arch.eq(job.required_arch),
                crate::schema::jobs::required_labels.eq(&job.required_labels),
                crate::schema::jobs::spec_json.eq(&job.spec_json),
                crate::schema::jobs::state.eq(crate::types::JobState::Queued),
                crate::schema::jobs::attempt.eq(zero_attempt),
                crate::schema::jobs::max_attempts.eq(job.max_attempts),
                crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::lease_id.eq(zero_lease),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::github_check_run_id.eq(None::<crate::types::PositiveBigint>),
                crate::schema::jobs::summary_markdown.eq(None::<crate::types::SummaryMarkdown>),
                crate::schema::jobs::summary_json.eq(&empty_summary),
                crate::schema::jobs::exit_code.eq(None::<i32>),
                crate::schema::jobs::created_at.eq(now),
                crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::finished_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        inserted.push(JobRecord::from_row(row)?);
    }
    bump_run_version_locked(connection, &run_row).await?;
    Ok(ReportEvalJobsOutcome::Inserted(inserted))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobCompletion {
    Succeeded {
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Failed {
        exit_code: Option<std::num::NonZeroI32>,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Cancelled {
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    TimedOut {
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminatedJobWorker {
    pub worker_id: crate::types::WorkerId,
    pub started_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminatedJobRef {
    pub job_id: crate::types::JobId,
    pub run_id: crate::types::RunId,
    pub job_name: crate::types::JobName,
    pub state: crate::types::TerminalJobState,
    pub worker: Option<TerminatedJobWorker>,
    pub finished_at: time::OffsetDateTime,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CompleteJobOutcome {
    Completed { job: Box<JobRecord>, run: Box<RunRecord>, cascaded: Vec<TerminatedJobRef> },
    StaleLease,
}

pub async fn complete_job(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    completion: &JobCompletion,
) -> Result<CompleteJobOutcome, crate::Error> {
    let now = connection.now();
    let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .select(crate::schema::jobs::run_id)
        .load_at_most_one(connection)
        .await?;
    let Some(run_id) = run_id else {
        return Ok(CompleteJobOutcome::StaleLease);
    };
    let run_row: RunRow = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_one(connection)
        .await?;
    let (target_state, exit_code, summary_markdown, require_running) = match completion {
        JobCompletion::Succeeded { summary_markdown } => {
            (crate::types::JobState::Succeeded, Some(0), summary_markdown.as_ref(), true)
        },
        JobCompletion::Failed { exit_code, summary_markdown } => (
            crate::types::JobState::Failed,
            exit_code.map(std::num::NonZeroI32::get),
            summary_markdown.as_ref(),
            false,
        ),
        JobCompletion::Cancelled { summary_markdown } => {
            (crate::types::JobState::Cancelled, None, summary_markdown.as_ref(), false)
        },
        JobCompletion::TimedOut { summary_markdown } => {
            (crate::types::JobState::TimedOut, None, summary_markdown.as_ref(), false)
        },
    };
    let updated: Option<JobRow> = if require_running {
        diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(crate::schema::jobs::state.eq(crate::types::JobState::Running))
                .filter(crate::schema::jobs::lease_expires_at.gt(now)),
        )
        .set((
            crate::schema::jobs::state.eq(target_state),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::exit_code.eq(exit_code),
            crate::schema::jobs::summary_markdown.eq(summary_markdown),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .returning(JobRow::as_select())
        .get_at_most_one(connection)
        .await?
    } else {
        diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(
                    crate::schema::jobs::state
                        .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
                )
                .filter(crate::schema::jobs::lease_expires_at.gt(now)),
        )
        .set((
            crate::schema::jobs::state.eq(target_state),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::exit_code.eq(exit_code),
            crate::schema::jobs::summary_markdown.eq(summary_markdown),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .returning(JobRow::as_select())
        .get_at_most_one(connection)
        .await?
    };
    let Some(row) = updated else {
        return Ok(CompleteJobOutcome::StaleLease);
    };
    let job = JobRecord::from_row(row)?;
    let (run, cascaded) = reconcile_run_state_locked(connection, run_row).await?;
    Ok(CompleteJobOutcome::Completed { job: Box::new(job), run: Box::new(run), cascaded })
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReleaseUnstartedLeaseOutcome {
    Requeued,
    WorkerLost { terminated: Vec<TerminatedJobRef> },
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
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Leased))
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
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Leased))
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
                .filter(crate::schema::jobs::state.eq(crate::types::JobState::Leased)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::JobState::Queued),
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
                .filter(crate::schema::jobs::state.eq(crate::types::JobState::Leased)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::JobState::WorkerLost),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
        let (_, cascade_cancelled) = reconcile_run_state_locked(connection, run_row).await?;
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
        Ok(ReleaseUnstartedLeaseOutcome::WorkerLost { terminated })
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

enum ExpireLeaseDetailed {
    Requeued(
        #[cfg_attr(
            not(feature = "testing"),
            expect(dead_code, reason = "read by expire_lease under the testing feature")
        )]
        Box<JobRecord>,
    ),
    WorkerLost {
        job: Box<JobRecord>,
        run: Box<RunRecord>,
        cascaded: Vec<TerminatedJobRef>,
    },
    NotExpiredOrStale,
}

#[cfg(feature = "testing")]
pub async fn expire_lease(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<ExpireLeaseOutcome, crate::Error> {
    Ok(match expire_lease_detailed(connection, job_id, lease_id).await? {
        ExpireLeaseDetailed::Requeued(job) => ExpireLeaseOutcome::Requeued(job),
        ExpireLeaseDetailed::WorkerLost { job, run, .. } => {
            ExpireLeaseOutcome::WorkerLost { job, run }
        },
        ExpireLeaseDetailed::NotExpiredOrStale => ExpireLeaseOutcome::NotExpiredOrStale,
    })
}

async fn expire_lease_detailed(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<ExpireLeaseDetailed, crate::Error> {
    let now = connection.now();
    let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .select(crate::schema::jobs::run_id)
        .load_at_most_one(connection)
        .await?;
    let Some(run_id) = run_id else {
        return Ok(ExpireLeaseDetailed::NotExpiredOrStale);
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
                .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
        )
        .filter(crate::schema::jobs::lease_expires_at.le(now))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(row) = row else {
        return Ok(ExpireLeaseDetailed::NotExpiredOrStale);
    };
    if *row.attempt < row.max_attempts.get() {
        let requeued: JobRow = diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(
                    crate::schema::jobs::state
                        .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
                ),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::JobState::Queued),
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
        bump_run_version_locked(connection, &run_row).await?;
        Ok(ExpireLeaseDetailed::Requeued(Box::new(job)))
    } else {
        let lost: JobRow = diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(job_id))
                .filter(crate::schema::jobs::lease_id.eq(lease_id))
                .filter(
                    crate::schema::jobs::state
                        .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
                ),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::JobState::WorkerLost),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .returning(JobRow::as_select())
        .get_one(connection)
        .await?;
        let job = JobRecord::from_row(lost)?;
        let (run, cascaded) = reconcile_run_state_locked(connection, run_row).await?;
        Ok(ExpireLeaseDetailed::WorkerLost { job: Box::new(job), run: Box::new(run), cascaded })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiredLeases {
    pub total: usize,
    pub terminated: Vec<TerminatedJobRef>,
}

pub async fn expire_stale_leases_detailed(
    connection: &mut crate::WriteConnection<'_>,
    batch: std::num::NonZeroU16,
) -> Result<ExpiredLeases, crate::Error> {
    let now = connection.now();
    let mut expired: Vec<ExpiredLeaseRow> = crate::schema::jobs::table
        .filter(
            crate::schema::jobs::state
                .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
        )
        .filter(crate::schema::jobs::lease_expires_at.le(now))
        .select(ExpiredLeaseRow::as_select())
        .order(crate::schema::jobs::lease_expires_at.asc())
        .load_page(connection, batch)
        .await?
        .into_rows();
    expired.sort_by_key(|row| (row.run_id, row.id));
    let mut total = 0;
    let mut terminated = Vec::new();
    for ExpiredLeaseRow { id: job_id, lease_id, .. } in expired {
        match expire_lease_detailed(connection, job_id, lease_id).await? {
            ExpireLeaseDetailed::Requeued(_) => {
                total += 1;
            },
            ExpireLeaseDetailed::WorkerLost { job, run, cascaded } => {
                total += 1;
                let JobLifecycle::WorkerLost { worker_id, started_at, finished_at, .. } =
                    job.lifecycle
                else {
                    unreachable!("WorkerLost variant holds JobLifecycle::WorkerLost");
                };
                terminated.push(TerminatedJobRef {
                    job_id: job.id,
                    run_id: job.run_id,
                    job_name: job.name,
                    state: crate::types::TerminalJobState::WorkerLost,
                    worker: Some(TerminatedJobWorker { worker_id, started_at }),
                    finished_at,
                    trigger_event: run.trigger.event(),
                    github_check_run_id: job.github_check_run_id,
                });
                terminated.extend(cascaded);
            },
            ExpireLeaseDetailed::NotExpiredOrStale => {},
        }
    }
    Ok(ExpiredLeases { total, terminated })
}

pub(crate) async fn release_worker_leases(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<Vec<TerminatedJobRef>, crate::Error> {
    let now = connection.now();
    let active: Vec<WorkerActiveJobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(
            crate::schema::jobs::state
                .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
        )
        .select(WorkerActiveJobRow::as_select())
        .order((crate::schema::jobs::run_id.asc(), crate::schema::jobs::id.asc()))
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    if active.is_empty() {
        return Ok(Vec::new());
    }
    let mut by_run: std::collections::BTreeMap<crate::types::RunId, Vec<WorkerActiveJobRow>> =
        std::collections::BTreeMap::new();
    for job in active {
        by_run.entry(job.run_id).or_default().push(job);
    }
    let mut terminated = Vec::new();
    for (run_id, jobs) in by_run {
        let run_row: RunRow = crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .select(RunRow::as_select())
            .for_update()
            .load_one(connection)
            .await?;
        let trigger_event = run_row.trigger_event;
        for job in jobs {
            if *job.attempt < job.max_attempts.get() {
                diesel::update(
                    crate::schema::jobs::table
                        .filter(crate::schema::jobs::id.eq(job.id))
                        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                        .filter(crate::schema::jobs::lease_id.eq(job.lease_id))
                        .filter(crate::schema::jobs::state.eq_any([
                            crate::types::JobState::Leased,
                            crate::types::JobState::Running,
                        ])),
                )
                .set((
                    crate::schema::jobs::state.eq(crate::types::JobState::Queued),
                    crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
                    crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                    crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
                    crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
                    crate::schema::jobs::updated_at.eq(now),
                ))
                .execute_one(connection)
                .await?;
            } else {
                let started_at: Option<time::OffsetDateTime> = diesel::update(
                    crate::schema::jobs::table
                        .filter(crate::schema::jobs::id.eq(job.id))
                        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                        .filter(crate::schema::jobs::lease_id.eq(job.lease_id))
                        .filter(crate::schema::jobs::state.eq_any([
                            crate::types::JobState::Leased,
                            crate::types::JobState::Running,
                        ])),
                )
                .set((
                    crate::schema::jobs::state.eq(crate::types::JobState::WorkerLost),
                    crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                    crate::schema::jobs::finished_at.eq(Some(now.get())),
                    crate::schema::jobs::updated_at.eq(now),
                ))
                .returning(crate::schema::jobs::started_at)
                .get_one(connection)
                .await?;
                terminated.push(TerminatedJobRef {
                    job_id: job.id,
                    run_id,
                    job_name: job.name,
                    state: crate::types::TerminalJobState::WorkerLost,
                    worker: Some(TerminatedJobWorker { worker_id, started_at }),
                    finished_at: now.get(),
                    trigger_event,
                    github_check_run_id: job.github_check_run_id,
                });
            }
        }
        let (_, cascade_cancelled) = reconcile_run_state_locked(connection, run_row).await?;
        terminated.extend(cascade_cancelled);
    }
    Ok(terminated)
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
    if !row.state.is_terminal() || row.state == crate::types::JobState::Succeeded {
        return Ok(RerunJobOutcome::NotRerunnable);
    }
    assert_ne!(
        run_row.state,
        crate::types::RunState::Succeeded,
        "a succeeded run cannot hold a non-succeeded job"
    );
    if !row.depends_on.as_slice().is_empty() {
        let dep_states: Vec<crate::types::JobState> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(run_id))
            .filter(crate::schema::jobs::name.eq_any(row.depends_on.as_slice()))
            .select(crate::schema::jobs::state)
            .load_at_most(connection, RUN_JOBS_MAX)
            .await?;
        let any_dead_dep = dep_states.len() != row.depends_on.as_slice().len()
            || dep_states
                .iter()
                .any(|state| state.is_terminal() && *state != crate::types::JobState::Succeeded);
        if any_dead_dep {
            return Ok(RerunJobOutcome::BlockedByDependency);
        }
    }
    let needed = (*row.attempt).saturating_add(1).max(row.max_attempts.get());
    let Ok(next_max_attempts) = crate::types::ci::MaxAttempts::try_new(needed) else {
        return Ok(RerunJobOutcome::MaxAttemptsReached);
    };
    let requeued: JobRow = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::state.eq(row.state)),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::Queued),
        crate::schema::jobs::max_attempts.eq(next_max_attempts),
        crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
        crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::finished_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::exit_code.eq(None::<i32>),
        crate::schema::jobs::summary_markdown.eq(None::<crate::types::SummaryMarkdown>),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_select())
    .get_one(connection)
    .await?;
    let job = JobRecord::from_row(requeued)?;

    let next_version = next_run_version(run_row.version)?;
    let run_row = if matches!(
        run_row.state,
        crate::types::RunState::Failed | crate::types::RunState::Cancelled
    ) {
        let reopened_state = if run_row.started_at.is_some() {
            crate::types::RunState::Running
        } else {
            crate::types::RunState::Pending
        };
        diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(job.run_id)))
            .set((
                crate::schema::runs::state.eq(reopened_state),
                crate::schema::runs::cancel_reason.eq(None::<crate::types::RunCancelReason>),
                crate::schema::runs::finished_at.eq(None::<time::OffsetDateTime>),
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?
    } else {
        diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(job.run_id)))
            .set((
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?
    };
    let run = RunRecord::from_row(run_row)?;
    notify_run_changed(connection, run.id).await?;
    Ok(RerunJobOutcome::Requeued { job: Box::new(job), run: Box::new(run) })
}

async fn bump_run_version_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
) -> Result<RunRecord, crate::Error> {
    let now = connection.now();
    let next_version = next_run_version(run_row.version)?;
    let updated: RunRow =
        diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(run_row.id)))
            .set((
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?;
    notify_run_changed(connection, run_row.id).await?;
    RunRecord::from_row(updated)
}

async fn reconcile_run_state_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: RunRow,
) -> Result<(RunRecord, Vec<TerminatedJobRef>), crate::Error> {
    let now = connection.now();
    let run_id = run_row.id;
    let trigger_event = run_row.trigger_event;
    let next_version = next_run_version(run_row.version)?;
    if run_row.state != crate::types::RunState::Running {
        let updated: RunRow =
            diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(run_id)))
                .set((
                    crate::schema::runs::version.eq(next_version),
                    crate::schema::runs::updated_at.eq(now),
                ))
                .returning(RunRow::as_select())
                .get_one(connection)
                .await?;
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
        .filter(|job| job.state.is_terminal() && job.state != crate::types::JobState::Succeeded)
        .map(|job| job.name.as_str().to_owned())
        .collect();
    let mut blocked_ids: Vec<crate::types::JobId> = Vec::new();
    let mut cascade_cancelled: Vec<TerminatedJobRef> = Vec::new();
    for _ in 0..jobs.len() {
        let mut newly_dead = false;
        for job in &mut jobs {
            if job.state != crate::types::JobState::Queued {
                continue;
            }
            let has_dead_dep =
                job.depends_on.as_slice().iter().any(|dep| dead_names.contains(dep.as_str()));
            if has_dead_dep {
                job.state = crate::types::JobState::Cancelled;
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
                .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .execute_exact(connection, blocked_ids.len())
        .await?;
    }
    let any_active = jobs.iter().any(|job| !job.state.is_terminal());
    let updated: RunRow = if any_active {
        diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(run_id)))
            .set((
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?
    } else if jobs.iter().all(|job| job.state == crate::types::JobState::Succeeded) {
        diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(run_id)))
            .set((
                crate::schema::runs::state.eq(crate::types::RunState::Succeeded),
                crate::schema::runs::finished_at.eq(Some(now.get())),
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?
    } else {
        diesel::update(crate::schema::runs::table.filter(crate::schema::runs::id.eq(run_id)))
            .set((
                crate::schema::runs::state.eq(crate::types::RunState::Failed),
                crate::schema::runs::finished_at.eq(Some(now.get())),
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::updated_at.eq(now),
            ))
            .returning(RunRow::as_select())
            .get_one(connection)
            .await?
    };
    notify_run_changed(connection, run_id).await?;
    Ok((RunRecord::from_row(updated)?, cascade_cancelled))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLogChunk {
    pub job_id: crate::types::JobId,
    pub seq: crate::types::NonNegativeBigint,
    pub stream: crate::types::JobLogStream,
    pub data: crate::types::ci::JobLogChunkData,
    pub byte_offset: crate::types::NonNegativeInteger,
    pub created_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks, check_for_backend(diesel::pg::Pg))]
struct JobLogChunkRow {
    job_id: crate::types::JobId,
    seq: crate::types::NonNegativeBigint,
    stream: crate::types::JobLogStream,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppendedLogChunk {
    pub seq: crate::types::NonNegativeBigint,
    pub byte_offset: crate::types::NonNegativeInteger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum AppendLogChunkOutcome {
    Appended(AppendedLogChunk),
    StaleLease,
    ByteCapExceeded {
        last_seq: Option<crate::types::NonNegativeBigint>,
        total_bytes: crate::types::NonNegativeInteger,
    },
}

pub async fn append_log_chunk(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    stream: crate::types::JobLogStream,
    data: &crate::types::ci::JobLogChunkData,
) -> Result<AppendLogChunkOutcome, crate::Error> {
    let now = connection.now();
    let fenced: Option<crate::types::JobId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(
            crate::schema::jobs::state
                .eq(crate::types::JobState::Leased)
                .or(crate::schema::jobs::state.eq(crate::types::JobState::Running)),
        )
        .filter(crate::schema::jobs::lease_expires_at.gt(now))
        .select(crate::schema::jobs::id)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    if fenced.is_none() {
        return Ok(AppendLogChunkOutcome::StaleLease);
    }
    let last: Option<JobLogChunkRow> = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .select(JobLogChunkRow::as_select())
        .order(crate::schema::job_log_chunks::seq.desc())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next();
    let (prev_seq, next_seq_raw, next_offset_raw) = match last {
        None => (None, 0_i64, 0_i32),
        Some(prev) => {
            let prev_len = i32::try_from(prev.data.as_bytes().len())
                .unwrap_or_else(|_| unreachable!("log chunk max size 65536 fits in i32"));
            (
                Some(prev.seq),
                (*prev.seq).saturating_add(1),
                (*prev.byte_offset).saturating_add(prev_len),
            )
        },
    };
    let chunk_len = i32::try_from(data.as_bytes().len())
        .unwrap_or_else(|_| unreachable!("log chunk max size 65536 fits in i32"));
    if next_offset_raw.saturating_add(chunk_len) > crate::types::ci::JOB_LOG_TOTAL_BYTES_MAX {
        let total_bytes = crate::types::NonNegativeInteger::try_from(next_offset_raw)
            .unwrap_or_else(|_| unreachable!("byte offset is non-negative"));
        return Ok(AppendLogChunkOutcome::ByteCapExceeded { last_seq: prev_seq, total_bytes });
    }
    let seq =
        crate::types::NonNegativeBigint::try_from(next_seq_raw).unwrap_or_else(|_| unreachable!());
    let byte_offset = crate::types::NonNegativeInteger::try_from(next_offset_raw)
        .unwrap_or_else(|_| unreachable!());
    diesel::insert_into(crate::schema::job_log_chunks::table)
        .values((
            crate::schema::job_log_chunks::job_id.eq(job_id),
            crate::schema::job_log_chunks::seq.eq(seq),
            crate::schema::job_log_chunks::stream.eq(stream),
            crate::schema::job_log_chunks::data.eq(data),
            crate::schema::job_log_chunks::byte_offset.eq(byte_offset),
            crate::schema::job_log_chunks::created_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
    Ok(AppendLogChunkOutcome::Appended(AppendedLogChunk { seq, byte_offset }))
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
    let rows: Vec<JobLogChunkRow> = match after_seq {
        Some(after_seq) => {
            crate::schema::job_log_chunks::table
                .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
                .filter(crate::schema::job_log_chunks::seq.gt(after_seq))
                .select(JobLogChunkRow::as_select())
                .order(crate::schema::job_log_chunks::seq.asc())
                .load_up_to(connection, limit)
                .await?
        },
        None => {
            crate::schema::job_log_chunks::table
                .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
                .select(JobLogChunkRow::as_select())
                .order(crate::schema::job_log_chunks::seq.asc())
                .load_up_to(connection, limit)
                .await?
        },
    };
    Ok(rows.into_iter().map(JobLogChunk::from).collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLogCursor {
    pub job_state: crate::types::JobState,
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
    let mut out = Vec::with_capacity(states.len());
    for JobIdRunStateRow { id: job_id, run_id, state: job_state } in states {
        let Some(&run_version) = run_versions.get(&run_id) else {
            continue;
        };
        let latest_seq: Option<crate::types::NonNegativeBigint> =
            crate::schema::job_log_chunks::table
                .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
                .select(crate::schema::job_log_chunks::seq)
                .order(crate::schema::job_log_chunks::seq.desc())
                .load_up_to(connection, std::num::NonZeroU16::MIN)
                .await?
                .into_iter()
                .next();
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobCheckContext {
    pub project: crate::queries::ci_projects::Project,
    pub run: RunRecord,
    pub job: JobRecord,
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
    Ok(Some(JobCheckContext { project, run, job }))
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
