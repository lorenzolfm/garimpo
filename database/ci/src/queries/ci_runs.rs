use crate::Run as _;
use diesel::PgAnyJsonExpressionMethods as _;
use diesel::PgArrayExpressionMethods as _;
use diesel::PgExpressionMethods as _;
use diesel::expression::IntoSql as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const LEASE_TTL_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const LEASE_TTL_MAX: std::time::Duration = std::time::Duration::from_hours(1);
pub const LEASE_TTL_DEFAULT: std::time::Duration = std::time::Duration::from_secs(60);
pub const RUN_JOBS_MAX: u16 = 512;
pub const LIST_RUNS_LIMIT_MAX: u16 = 250;
pub const LOG_CHUNKS_PAGE_MAX: u16 = 256;
pub const LOG_CHUNKS_APPEND_MAX: u16 = 64;
const LOG_CHUNKS_APPEND_MAX_NZ: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(LOG_CHUNKS_APPEND_MAX).unwrap();
const LOG_OFFSET_MAX: i64 = i64::MAX / 2;
const SUPERSEDED_RUNS_PAGE: std::num::NonZeroU16 = std::num::NonZeroU16::new(64).unwrap();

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
pub struct RunCiSchedule {
    pub name: Option<crate::types::NonEmptyText>,
    pub cron_expression: crate::types::NonEmptyText,
}

macro_rules! run_trigger_enum {
    (
        pub enum $name:ident {
            PullRequest { $sender_field:ident: $sender_type:ty } $(,)?
        }
    ) => {
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub enum $name {
            Push {
                base_sha: Option<crate::types::Commit>,
            },
            PullRequest {
                $sender_field: $sender_type,
                pr_number: crate::types::PositiveInteger,
                base_sha: crate::types::Commit,
            },
            Manual {
                base_sha: Option<crate::types::Commit>,
                inputs: crate::types::ci::RunInputs,
            },
            Schedule {
                base_sha: Option<crate::types::Commit>,
                ci_schedule: Option<RunCiSchedule>,
            },
            Idle {
                base_sha: Option<crate::types::Commit>,
            },
        }

        impl $name {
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
                    | Self::Manual { base_sha, .. }
                    | Self::Schedule { base_sha, .. }
                    | Self::Idle { base_sha } => base_sha.as_ref(),
                    Self::PullRequest { base_sha, .. } => Some(base_sha),
                }
            }

            #[must_use]
            pub const fn pr_number(&self) -> Option<crate::types::PositiveInteger> {
                match self {
                    Self::PullRequest { pr_number, .. } => Some(*pr_number),
                    Self::Push { .. }
                    | Self::Manual { .. }
                    | Self::Schedule { .. }
                    | Self::Idle { .. } => None,
                }
            }

            #[must_use]
            pub const fn inputs(&self) -> Option<&crate::types::ci::RunInputs> {
                match self {
                    Self::Manual { inputs, .. } => Some(inputs),
                    Self::Push { .. }
                    | Self::PullRequest { .. }
                    | Self::Schedule { .. }
                    | Self::Idle { .. } => None,
                }
            }

            #[must_use]
            pub const fn ci_schedule(&self) -> Option<&RunCiSchedule> {
                match self {
                    Self::Schedule { ci_schedule, .. } => ci_schedule.as_ref(),
                    Self::Push { .. }
                    | Self::PullRequest { .. }
                    | Self::Manual { .. }
                    | Self::Idle { .. } => None,
                }
            }
        }
    };
}

run_trigger_enum!(
    pub enum RunTrigger {
        PullRequest { sender_is_bot: Option<bool> },
    }
);

impl RunTrigger {
    #[must_use]
    pub const fn pr_sender_is_bot(&self) -> Option<bool> {
        match self {
            Self::PullRequest { sender_is_bot, .. } => *sender_is_bot,
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunCancellation {
    UserRequested,
    Superseded { by_run_id: Option<crate::types::RunId> },
    Timeout,
    Untrusted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunLifecycle {
    Held,
    Pending,
    Waiting {
        started_at: time::OffsetDateTime,
    },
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
        cause: Option<crate::types::FailureCause>,
    },
    Cancelled {
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        reason: RunCancellation,
    },
}

impl RunLifecycle {
    #[must_use]
    pub const fn superseded_by(self) -> Option<crate::types::RunId> {
        match self {
            Self::Cancelled { reason: RunCancellation::Superseded { by_run_id }, .. } => by_run_id,
            _ => None,
        }
    }

    #[must_use]
    pub const fn failure_cause(self) -> Option<crate::types::FailureCause> {
        match self {
            Self::Failed { cause, .. } => cause,
            _ => None,
        }
    }

    #[must_use]
    pub const fn state(self) -> crate::types::RunState {
        match self {
            Self::Held => crate::types::RunState::Held,
            Self::Pending => crate::types::RunState::Pending,
            Self::Waiting { .. } => crate::types::RunState::Waiting,
            Self::Running { .. } => crate::types::RunState::Running,
            Self::Succeeded { .. } => crate::types::RunState::Succeeded,
            Self::Failed { .. } => crate::types::RunState::Failed,
            Self::Cancelled { .. } => crate::types::RunState::Cancelled,
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        self.state().is_terminal()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordedPullRequestSender {
    Human,
    Bot { prior_human_push: bool },
    Unknown { prior_human_push: bool },
}

run_trigger_enum!(
    pub enum RecordedRunTrigger {
        PullRequest { sender: RecordedPullRequestSender },
    }
);

impl RecordedRunTrigger {
    #[must_use]
    pub const fn pr_sender_is_bot(&self) -> Option<bool> {
        match self {
            Self::PullRequest { sender: RecordedPullRequestSender::Human, .. } => Some(false),
            Self::PullRequest { sender: RecordedPullRequestSender::Bot { .. }, .. } => Some(true),
            Self::PullRequest { sender: RecordedPullRequestSender::Unknown { .. }, .. }
            | Self::Push { .. }
            | Self::Manual { .. }
            | Self::Schedule { .. }
            | Self::Idle { .. } => None,
        }
    }

    #[must_use]
    pub const fn pr_prior_human_push(&self) -> bool {
        match self {
            Self::PullRequest {
                sender:
                    RecordedPullRequestSender::Bot { prior_human_push }
                    | RecordedPullRequestSender::Unknown { prior_human_push },
                ..
            } => *prior_human_push,
            Self::PullRequest { sender: RecordedPullRequestSender::Human, .. }
            | Self::Push { .. }
            | Self::Manual { .. }
            | Self::Schedule { .. }
            | Self::Idle { .. } => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunActivity {
    pub held: std::time::Duration,
    pub waiting: std::time::Duration,
    pub running: std::time::Duration,
    pub since: time::OffsetDateTime,
    pub released_at: Option<time::OffsetDateTime>,
}

impl RunActivity {
    #[must_use]
    pub const fn starting_at(since: time::OffsetDateTime) -> Self {
        Self {
            held: std::time::Duration::ZERO,
            waiting: std::time::Duration::ZERO,
            running: std::time::Duration::ZERO,
            since,
            released_at: None,
        }
    }

    pub(crate) fn from_columns(
        held: crate::types::NonNegativeBigint,
        waiting: crate::types::NonNegativeBigint,
        running: crate::types::NonNegativeBigint,
        since: time::OffsetDateTime,
        released_at: Option<time::OffsetDateTime>,
    ) -> Self {
        let duration = |micros: crate::types::NonNegativeBigint| {
            std::time::Duration::from_micros(
                u64::try_from(*micros)
                    .unwrap_or_else(|_| unreachable!("a non-negative bigint fits in u64")),
            )
        };
        Self {
            held: duration(held),
            waiting: duration(waiting),
            running: duration(running),
            since,
            released_at,
        }
    }

    #[must_use]
    pub fn measured_at(self, state: crate::types::RunState, now: time::OffsetDateTime) -> Self {
        let elapsed = std::time::Duration::try_from(now - self.since).unwrap_or_default();
        let mut measured = self;
        match state {
            crate::types::RunState::Held => measured.held += elapsed,
            crate::types::RunState::Pending | crate::types::RunState::Waiting => {
                measured.waiting += elapsed;
            },
            crate::types::RunState::Running => measured.running += elapsed,
            crate::types::RunState::Succeeded
            | crate::types::RunState::Failed
            | crate::types::RunState::Cancelled => return self,
        }
        measured.since = self.since.max(now);
        measured
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    pub id: crate::types::RunId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub trigger: RecordedRunTrigger,
    pub ref_name: crate::types::GitRefName,
    pub head_sha: crate::types::Commit,
    pub actor: crate::types::GithubActor,
    pub priority: crate::types::ci::RunPriority,
    pub lifecycle: RunLifecycle,
    pub activity: RunActivity,
    pub version: crate::types::PositiveBigint,
    pub annotations_version: crate::types::NonNegativeBigint,
    pub root_flake_has_x86_64_linux_checks: Option<bool>,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct RunRow {
    id: crate::types::RunId,
    public_id: crate::types::Uuidv7,
    project_id: crate::types::ProjectId,
    trigger_event: crate::types::RunTriggerEvent,
    ref_name: crate::types::GitRefName,
    head_sha: crate::types::Commit,
    base_sha: Option<crate::types::Commit>,
    pr_number: Option<crate::types::PositiveInteger>,
    pr_sender_is_bot: Option<bool>,
    pr_prior_human_push: Option<crate::types::Tautology>,
    actor: crate::types::GithubActor,
    priority: crate::types::ci::RunPriority,
    state: crate::types::RunState,
    cancel_reason: Option<crate::types::RunCancelReason>,
    superseded_by_run_id: Option<crate::types::RunId>,
    version: crate::types::PositiveBigint,
    annotations_version: crate::types::NonNegativeBigint,
    root_flake_has_x86_64_linux_checks: Option<bool>,
    github_check_run_id: Option<crate::types::PositiveBigint>,
    created_at: time::OffsetDateTime,
    started_at: Option<time::OffsetDateTime>,
    finished_at: Option<time::OffsetDateTime>,
    updated_at: time::OffsetDateTime,
    inputs_json: Option<crate::types::ci::RunInputs>,
    ci_schedule_name: Option<crate::types::NonEmptyText>,
    ci_schedule_cron: Option<crate::types::NonEmptyText>,
    held_micros: crate::types::NonNegativeBigint,
    waiting_micros: crate::types::NonNegativeBigint,
    running_micros: crate::types::NonNegativeBigint,
    state_since: time::OffsetDateTime,
    released_at: Option<time::OffsetDateTime>,
    #[diesel(select_expression = database_schema::sql_functions::run_cause())]
    #[diesel(select_expression_type = database_schema::sql_functions::RunCause)]
    failure_cause: Option<crate::types::FailureCause>,
}

impl RunRecord {
    #[must_use]
    pub const fn priority_reason(&self) -> crate::types::ci::RunPriorityReason {
        crate::types::ci::RunPriorityReason::for_run(
            self.trigger.event(),
            self.priority,
            self.trigger.pr_sender_is_bot(),
            self.trigger.pr_prior_human_push(),
        )
    }

    fn from_row(row: RunRow) -> Result<Self, crate::Error> {
        let RunRow {
            id,
            public_id,
            project_id,
            trigger_event,
            ref_name,
            head_sha,
            base_sha,
            pr_number,
            pr_sender_is_bot,
            pr_prior_human_push,
            actor,
            priority,
            state,
            cancel_reason,
            superseded_by_run_id,
            version,
            annotations_version,
            root_flake_has_x86_64_linux_checks,
            github_check_run_id,
            created_at,
            started_at,
            finished_at,
            updated_at,
            inputs_json,
            ci_schedule_name,
            ci_schedule_cron,
            held_micros,
            waiting_micros,
            running_micros,
            state_since,
            released_at,
            failure_cause,
        } = row;
        let corrupt = |message: String| {
            crate::Error::Query(diesel::result::Error::DeserializationError(message.into()))
        };
        let pr_prior_human_push = pr_prior_human_push.is_some();
        let ci_schedule = match (trigger_event, ci_schedule_name, ci_schedule_cron) {
            (_, None, None) => None,
            (crate::types::RunTriggerEvent::Schedule, name, Some(cron_expression)) => {
                Some(RunCiSchedule { name, cron_expression })
            },
            _ => return Err(corrupt(format!("run {} has an inconsistent CI schedule", *id))),
        };
        let trigger = match (
            trigger_event,
            pr_number,
            base_sha,
            inputs_json,
            pr_sender_is_bot,
            pr_prior_human_push,
        ) {
            (crate::types::RunTriggerEvent::Push, None, base_sha, None, None, false) => {
                RecordedRunTrigger::Push { base_sha }
            },
            (
                crate::types::RunTriggerEvent::PullRequest,
                Some(pr_number),
                Some(base_sha),
                None,
                Some(false),
                false,
            ) if ref_name.as_str().starts_with("refs/pull/")
                && priority != crate::types::ci::RunPriority::Low =>
            {
                RecordedRunTrigger::PullRequest {
                    pr_number,
                    base_sha,
                    sender: RecordedPullRequestSender::Human,
                }
            },
            (
                crate::types::RunTriggerEvent::PullRequest,
                Some(pr_number),
                Some(base_sha),
                None,
                Some(true),
                prior_human_push,
            ) if ref_name.as_str().starts_with("refs/pull/")
                && (!prior_human_push || priority != crate::types::ci::RunPriority::Low) =>
            {
                RecordedRunTrigger::PullRequest {
                    pr_number,
                    base_sha,
                    sender: RecordedPullRequestSender::Bot { prior_human_push },
                }
            },
            (
                crate::types::RunTriggerEvent::PullRequest,
                Some(pr_number),
                Some(base_sha),
                None,
                None,
                prior_human_push,
            ) if ref_name.as_str().starts_with("refs/pull/")
                && (!prior_human_push || priority != crate::types::ci::RunPriority::Low) =>
            {
                RecordedRunTrigger::PullRequest {
                    pr_number,
                    base_sha,
                    sender: RecordedPullRequestSender::Unknown { prior_human_push },
                }
            },
            (crate::types::RunTriggerEvent::Manual, None, base_sha, None, None, false) => {
                RecordedRunTrigger::Manual {
                    base_sha,
                    inputs: crate::types::ci::RunInputs::empty(),
                }
            },
            (crate::types::RunTriggerEvent::Manual, None, base_sha, Some(inputs), None, false)
                if !inputs.is_empty() =>
            {
                RecordedRunTrigger::Manual { base_sha, inputs }
            },
            (crate::types::RunTriggerEvent::Schedule, None, base_sha, None, None, false) => {
                RecordedRunTrigger::Schedule { base_sha, ci_schedule }
            },
            (crate::types::RunTriggerEvent::Idle, None, base_sha, None, None, false) => {
                RecordedRunTrigger::Idle { base_sha }
            },
            _ => return Err(corrupt(format!("run {} has inconsistent trigger fields", *id))),
        };
        let cancellation = match (cancel_reason, superseded_by_run_id) {
            (None, None) => None,
            (Some(crate::types::RunCancelReason::UserRequested), None) => {
                Some(RunCancellation::UserRequested)
            },
            (Some(crate::types::RunCancelReason::Superseded), by_run_id) => {
                Some(RunCancellation::Superseded { by_run_id })
            },
            (Some(crate::types::RunCancelReason::Timeout), None) => Some(RunCancellation::Timeout),
            (Some(crate::types::RunCancelReason::Untrusted), None) => {
                Some(RunCancellation::Untrusted)
            },
            _ => return Err(corrupt(format!("run {} has an invalid replacement", *id))),
        };
        let lifecycle = match (state, started_at, finished_at, cancellation) {
            (crate::types::RunState::Held, None, None, None) => RunLifecycle::Held,
            (crate::types::RunState::Pending, None, None, None) => RunLifecycle::Pending,
            (crate::types::RunState::Waiting, Some(started_at), None, None) => {
                RunLifecycle::Waiting { started_at }
            },
            (crate::types::RunState::Running, Some(started_at), None, None) => {
                RunLifecycle::Running { started_at }
            },
            (crate::types::RunState::Succeeded, Some(started_at), Some(finished_at), None) => {
                RunLifecycle::Succeeded { started_at, finished_at }
            },
            (crate::types::RunState::Failed, Some(started_at), Some(finished_at), None) => {
                RunLifecycle::Failed { started_at, finished_at, cause: failure_cause }
            },
            (crate::types::RunState::Cancelled, started_at, Some(finished_at), Some(reason)) => {
                RunLifecycle::Cancelled { started_at, finished_at, reason }
            },
            _ => return Err(corrupt(format!("run {} has inconsistent state={state:?}", *id))),
        };
        Ok(Self {
            id,
            public_id,
            project_id,
            trigger,
            ref_name,
            head_sha,
            actor,
            priority,
            lifecycle,
            activity: RunActivity::from_columns(
                held_micros,
                waiting_micros,
                running_micros,
                state_since,
                released_at,
            ),
            version,
            annotations_version,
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
        retry_at: Option<time::OffsetDateTime>,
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
    Reused {
        source_run_id: crate::types::RunId,
        finished_at: time::OffsetDateTime,
    },
    Failed {
        worker_id: crate::types::WorkerId,
        lease_id: crate::types::LeaseId,
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        exit_code: Option<std::num::NonZeroI32>,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Refused {
        finished_at: time::OffsetDateTime,
        summary_markdown: crate::types::SummaryMarkdown,
    },
    Skipped {
        reason: SkipReason,
        finished_at: time::OffsetDateTime,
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
        reason: WorkerLostReason,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerLostReason {
    LeaseLost { summary_markdown: Option<crate::types::SummaryMarkdown> },
    InfraFailed { summary_markdown: crate::types::SummaryMarkdown },
    NetworkFailed { summary_markdown: crate::types::SummaryMarkdown },
}

impl WorkerLostReason {
    #[must_use]
    pub const fn summary_markdown(&self) -> Option<&crate::types::SummaryMarkdown> {
        match self {
            Self::LeaseLost { summary_markdown } => summary_markdown.as_ref(),
            Self::InfraFailed { summary_markdown } | Self::NetworkFailed { summary_markdown } => {
                Some(summary_markdown)
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    Condition,
    Event,
    Branch,
    Paths,
    Replaced(crate::types::RunId),
}

impl SkipReason {
    #[must_use]
    pub fn describe(self) -> String {
        match self {
            Self::Replaced(id) => return format!("Replaced by run #{}.", *id),
            Self::Condition => "The step condition did not match.",
            Self::Event => "The run's event does not match when.event.",
            Self::Branch => "The run's branch does not match when.branch.",
            Self::Paths => "No changed file matches when.paths.",
        }
        .to_owned()
    }

    pub(super) fn of(
        kind: crate::types::JobKind,
        spec_json: &serde_json::Value,
        replacement: Option<crate::types::RunId>,
    ) -> Self {
        if let Some(id) = replacement {
            return Self::Replaced(id);
        }
        planned_skip(kind, spec_json).unwrap_or(Self::Condition)
    }
}

#[must_use]
pub fn describe_reuse(source_run_id: crate::types::RunId) -> String {
    format!("Reused from run #{}, which passed on the same tree.", *source_run_id)
}

impl JobLifecycle {
    #[must_use]
    pub const fn state(&self) -> crate::types::JobState {
        match self {
            Self::Queued { .. } => crate::types::JobState::Queued,
            Self::Leased { .. } => crate::types::JobState::Leased,
            Self::Running { .. } => crate::types::JobState::Running,
            Self::Stopping { .. } => crate::types::JobState::Stopping,
            Self::Succeeded { .. } | Self::Reused { .. } => crate::types::JobState::Succeeded,
            Self::Failed { .. } | Self::Refused { .. } => crate::types::JobState::Failed,
            Self::Skipped { .. } | Self::Cancelled { .. } => crate::types::JobState::Cancelled,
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
            | Self::Reused { .. }
            | Self::Failed { .. }
            | Self::Refused { .. }
            | Self::Skipped { .. }
            | Self::Cancelled { .. }
            | Self::TimedOut { .. }
            | Self::WorkerLost { .. }
            | Self::Crashed { .. }
            | Self::Incomplete { .. }
            | Self::Preempted { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutationDiffSpec {
    pub fail_on_survivor: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobMatrixSpec {
    pub group: crate::types::JobName,
    pub fail_fast: bool,
    pub max_parallel: Option<crate::types::PositiveSmallint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRecord {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
    pub run_id: crate::types::RunId,
    pub name: crate::types::JobName,
    pub kind: crate::types::JobKind,
    pub depends_on: crate::types::ci::JobDependencies,
    pub required_arch: crate::types::WorkerArch,
    pub required_labels: crate::types::ci::Labels,
    pub spec_json: crate::types::ci::JobSpecJson,
    pub matrix: Option<JobMatrixSpec>,
    pub lifecycle: JobLifecycle,
    pub attempt: crate::types::NonNegativeSmallint,
    pub max_attempts: crate::types::ci::MaxAttempts,
    pub automatic_retries: Option<crate::types::PositiveSmallint>,
    pub lost_on_workers: Option<crate::types::ci::LostWorkers>,
    pub placement: Option<crate::types::NonEmptyText>,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
    pub failure_cause: Option<crate::types::FailureCause>,
    pub failure_line: Option<crate::types::NonEmptyText>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

impl JobRecord {
    #[must_use]
    pub fn is_allowed_failure(&self) -> bool {
        self.lifecycle.state().is_step_failure()
            && is_ci_toml_step(self.kind, self.spec_json.as_value())
            && self.spec_json.as_value().get("allow_failure")
                == Some(&serde_json::Value::Bool(true))
    }

    #[must_use]
    pub fn is_deploy(&self) -> bool {
        is_ci_toml_deploy_step(self.kind, self.spec_json.as_value())
    }

    #[must_use]
    pub fn declared_secrets(&self) -> Vec<&str> {
        declared_ci_toml_secrets(self.kind, self.spec_json.as_value())
    }

    #[must_use]
    pub const fn retry_at(&self) -> Option<time::OffsetDateTime> {
        if let JobLifecycle::Queued { retry_at, .. } = self.lifecycle { retry_at } else { None }
    }

    #[must_use]
    pub const fn ended_by_lost_lease(&self) -> bool {
        matches!(
            self.lifecycle,
            JobLifecycle::WorkerLost { reason: WorkerLostReason::LeaseLost { .. }, .. }
        )
    }

    #[must_use]
    pub const fn failed_on_the_network(&self) -> bool {
        matches!(
            self.lifecycle,
            JobLifecycle::WorkerLost { reason: WorkerLostReason::NetworkFailed { .. }, .. }
        )
    }

    #[must_use]
    pub fn mutation_diff_spec(&self) -> Option<MutationDiffSpec> {
        if self.kind != crate::types::JobKind::Mutation {
            return None;
        }
        let spec = self.spec_json.as_value();
        if spec.get("mode").and_then(serde_json::Value::as_str) != Some("diff") {
            return None;
        }
        let fail_on_survivor =
            spec.get("fail_on_survivor").and_then(serde_json::Value::as_bool).unwrap_or(false);
        Some(MutationDiffSpec { fail_on_survivor })
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct JobRow {
    id: crate::types::JobId,
    public_id: crate::types::Uuidv7,
    run_id: crate::types::RunId,
    name: crate::types::JobName,
    kind: crate::types::JobKind,
    depends_on: crate::types::ci::JobDependencies,
    required_arch: crate::types::WorkerArch,
    required_labels: crate::types::ci::Labels,
    spec_json: crate::types::ci::JobSpecJson,
    matrix_group: Option<crate::types::JobName>,
    matrix_fail_fast: Option<bool>,
    matrix_max_parallel: Option<crate::types::PositiveSmallint>,
    replaced_by_run_id: Option<crate::types::RunId>,
    reused_from_run_id: Option<crate::types::RunId>,
    condition_skipped: Option<crate::types::Tautology>,
    state: crate::types::JobState,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    retry_at: Option<time::OffsetDateTime>,
    automatic_retries: Option<crate::types::PositiveSmallint>,
    lost_on_workers: Option<crate::types::ci::LostWorkers>,
    lost_lease_terminal: Option<crate::types::Tautology>,
    network_failure: Option<crate::types::Tautology>,
    worker_id: Option<crate::types::WorkerId>,
    lease_lane: Option<crate::types::JobLeaseLane>,
    require_build_slot: Option<crate::types::Tautology>,
    leased_expected_memory_mib: Option<crate::types::PositiveInteger>,
    leased_expected_cores_millicores: Option<crate::types::PositiveInteger>,
    placement: Option<crate::types::NonEmptyText>,
    lease_id: crate::types::NonNegativeBigint,
    lease_expires_at: Option<time::OffsetDateTime>,
    github_check_run_id: Option<crate::types::PositiveBigint>,
    summary_markdown: Option<crate::types::SummaryMarkdown>,
    exit_code: Option<i32>,
    failure_cause: Option<crate::types::FailureCause>,
    failure_line: Option<crate::types::NonEmptyText>,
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
            matrix_group,
            matrix_fail_fast,
            matrix_max_parallel,
            replaced_by_run_id,
            reused_from_run_id,
            condition_skipped,
            state,
            attempt,
            max_attempts,
            retry_at,
            automatic_retries,
            lost_on_workers,
            lost_lease_terminal,
            network_failure,
            worker_id,
            lease_lane,
            require_build_slot,
            leased_expected_memory_mib,
            leased_expected_cores_millicores,
            placement,
            lease_id,
            lease_expires_at,
            github_check_run_id,
            summary_markdown,
            exit_code,
            failure_cause,
            failure_line,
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
        if let Some(lane) = lease_lane {
            if worker_id.is_none() {
                return Err(corrupt(format!("job {} has lease_lane without worker_id", *id)));
            }
            if !lane.allows_kind(kind) {
                return Err(corrupt(format!(
                    "job {} has incompatible lease_lane {:?} for kind {:?}",
                    *id, lane, kind
                )));
            }
        }
        if require_build_slot.is_some()
            && (kind != crate::types::JobKind::NixBuild
                || lease_lane == Some(crate::types::JobLeaseLane::CachedBuild))
        {
            return Err(corrupt(format!("job {} has invalid require_build_slot state", *id)));
        }
        match (leased_expected_memory_mib, leased_expected_cores_millicores) {
            (None, None) => {},
            (Some(mem), Some(cores))
                if worker_id.is_some()
                    && matches!(
                        lease_lane,
                        Some(crate::types::JobLeaseLane::Build | crate::types::JobLeaseLane::Batch)
                    )
                    && *mem <= crate::queries::ci_workers::WORKER_BUDGET_MEMORY_MIB_MAX
                    && *cores <= crate::queries::ci_workers::WORKER_BUDGET_CORES_MILLICORES_MAX => {
            },
            _ => {
                return Err(corrupt(format!("job {} has invalid leased_expected_* columns", *id)));
            },
        }
        if lost_lease_terminal.is_some()
            && (state != crate::types::JobState::WorkerLost
                || (lost_on_workers.is_none() && !kind.is_batch())
                || summary_markdown.is_none())
        {
            return Err(corrupt(format!("job {} has invalid lost_lease_terminal fields", *id)));
        }
        if network_failure.is_some()
            && (state != crate::types::JobState::WorkerLost
                || lost_lease_terminal.is_some()
                || summary_markdown.is_none())
        {
            return Err(corrupt(format!("job {} has invalid network_failure fields", *id)));
        }
        if failure_cause.is_some_and(|cause| !cause.fits(state)) {
            return Err(corrupt(format!("job {} has a failure cause as {state}", *id)));
        }
        if retry_at.is_some() && state != crate::types::JobState::Queued {
            return Err(corrupt(format!("job {} has retry_at as {state}", *id)));
        }
        if let Some(ref lost) = lost_on_workers {
            if kind.is_batch() {
                return Err(corrupt(format!("batch job {} has lost_on_workers", *id)));
            }
            if *lease_id == 0 {
                return Err(corrupt(format!("job {} has lost_on_workers without lease_id", *id)));
            }
            let attempts = usize::try_from(*attempt)
                .unwrap_or_else(|_| unreachable!("NonNegativeSmallint is non-negative"));
            if attempts < lost.len() {
                return Err(corrupt(format!("job {} lost more leases than attempts", *id)));
            }
            if matches!(
                state,
                crate::types::JobState::Leased
                    | crate::types::JobState::Running
                    | crate::types::JobState::Stopping
            ) && attempts <= lost.len()
            {
                return Err(corrupt(format!(
                    "active job {} has attempt {} <= lost_on_workers len {}",
                    *id,
                    attempts,
                    lost.len(),
                )));
            }
            if lost.len() > crate::types::ci::LOST_LEASE_REQUEUES_MAX
                && (state != crate::types::JobState::WorkerLost || lost_lease_terminal.is_none())
            {
                return Err(corrupt(format!(
                    "job {} exceeded lost-lease limit without terminal lost-lease state",
                    *id,
                )));
            }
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
            crate::types::JobState::Queued => {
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
                if retry_at.is_some() && *attempt == 0 {
                    return Err(corrupt(format!("job {} has retry_at before an attempt", *id)));
                }
                JobLifecycle::Queued { last_lease_id: positive_lease, retry_at }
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
                if *attempt == 0 || stopping_at.is_some() {
                    return Err(corrupt(format!(
                        "running job {} has invalid attempt/stopping",
                        *id
                    )));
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
            crate::types::JobState::Succeeded if let Some(source_run_id) = reused_from_run_id => {
                let (None, None, None, None, Some(finished_at), None, None) = (
                    worker_id,
                    positive_lease,
                    lease_expires_at,
                    started_at,
                    finished_at,
                    exit_code,
                    summary_markdown,
                ) else {
                    return Err(corrupt(format!("reused job {} has worker output", *id)));
                };
                JobLifecycle::Reused { source_run_id, finished_at }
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
            crate::types::JobState::Failed if worker_id.is_none() => {
                let (
                    crate::types::JobKind::Step,
                    None,
                    None,
                    Some(finished_at),
                    None,
                    Some(summary_markdown),
                ) = (kind, lease_expires_at, started_at, finished_at, exit_code, summary_markdown)
                else {
                    return Err(corrupt(format!("refused job {} has inconsistent fields", *id)));
                };
                JobLifecycle::Refused { finished_at, summary_markdown }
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
                if condition_skipped.is_some() {
                    if leased_by.is_some() || summary_markdown.is_some() {
                        return Err(corrupt(format!("skipped job {} has worker output", *id)));
                    }
                    JobLifecycle::Skipped {
                        reason: SkipReason::of(kind, spec_json.as_value(), replaced_by_run_id),
                        finished_at,
                    }
                } else {
                    JobLifecycle::Cancelled { leased_by, started_at, finished_at, summary_markdown }
                }
            },
            crate::types::JobState::TimedOut => {
                let (worker_id, lease_id, finished_at) = parse_terminated_lease("timed_out")?;
                JobLifecycle::TimedOut {
                    worker_id,
                    lease_id,
                    started_at,
                    finished_at,
                    summary_markdown,
                }
            },
            crate::types::JobState::WorkerLost => {
                let (worker_id, lease_id, finished_at) = parse_terminated_lease("worker_lost")?;
                let reason = if lost_lease_terminal.is_some() {
                    WorkerLostReason::LeaseLost { summary_markdown }
                } else if let Some(summary) = summary_markdown {
                    if network_failure.is_some() {
                        WorkerLostReason::NetworkFailed { summary_markdown: summary }
                    } else {
                        WorkerLostReason::InfraFailed { summary_markdown: summary }
                    }
                } else {
                    WorkerLostReason::LeaseLost { summary_markdown: None }
                };
                JobLifecycle::WorkerLost { worker_id, lease_id, started_at, finished_at, reason }
            },
            crate::types::JobState::Crashed => {
                let (Some(worker_id), Some(lease_id), None, Some(started_at), Some(finished_at)) =
                    (worker_id, positive_lease, lease_expires_at, started_at, finished_at)
                else {
                    return Err(corrupt(format!("crashed job {} has inconsistent fields", *id)));
                };
                if kind != crate::types::JobKind::Fuzz || *attempt == 0 {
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
            crate::types::JobState::Incomplete => {
                let (Some(worker_id), Some(lease_id), None, Some(started_at), Some(finished_at)) =
                    (worker_id, positive_lease, lease_expires_at, started_at, finished_at)
                else {
                    return Err(corrupt(format!("incomplete job {} has inconsistent fields", *id)));
                };
                if kind != crate::types::JobKind::Mutation || *attempt == 0 {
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
            crate::types::JobState::Preempted => {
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
        let matrix = match (matrix_group, matrix_fail_fast, matrix_max_parallel) {
            (None, None, None) => None,
            (Some(group), Some(fail_fast), max_parallel) => {
                Some(JobMatrixSpec { group, fail_fast, max_parallel })
            },
            _ => {
                return Err(corrupt(format!("job {} has inconsistent matrix fields", *id)));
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
            matrix,
            lifecycle,
            attempt,
            max_attempts,
            automatic_retries,
            lost_on_workers,
            placement,
            github_check_run_id,
            failure_cause,
            failure_line,
            created_at,
            updated_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAnnotationRecord {
    pub id: crate::types::RunAnnotationId,
    pub run_id: crate::types::RunId,
    pub job_id: crate::types::JobId,
    pub context: crate::types::AnnotationContext,
    pub style: crate::types::AnnotationStyle,
    pub markdown: crate::types::AnnotationMarkdown,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertRunAnnotationInput {
    pub context: crate::types::AnnotationContext,
    pub style: crate::types::AnnotationStyle,
    pub markdown: crate::types::AnnotationMarkdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpsertRunAnnotationsOutcome {
    Stored(Vec<RunAnnotationRecord>),
    StaleLease,
    LimitExceeded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWithJobs {
    pub run: RunRecord,
    pub jobs: Vec<JobRecord>,
    pub deploy_waits: DeployWaits,
    pub wait_reasons: JobWaitReasons,
    pub measured_sizes: crate::queries::job_resources::JobMeasuredSizes,
    pub expected_sizes: crate::queries::job_resources::JobExpectedSizes,
    pub annotations: Vec<RunAnnotationRecord>,
    pub earlier_attempts: crate::queries::retries::EarlierAttempts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedRun {
    pub run: RunRecord,
    pub jobs: Vec<JobRecord>,
    pub deploy_waits: DeployWaits,
    pub wait_reasons: JobWaitReasons,
    pub measured_sizes: crate::queries::job_resources::JobMeasuredSizes,
    pub expected_sizes: crate::queries::job_resources::JobExpectedSizes,
    pub earlier_attempts: crate::queries::retries::EarlierAttempts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAnnotationsSnapshot {
    pub annotations: Vec<RunAnnotationRecord>,
    pub annotations_version: crate::types::NonNegativeBigint,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobAttemptResourceReport {
    pub usage: crate::queries::job_resources::JobResourceUsage,
    pub from_cache: bool,
}

pub type DeployWaits = std::collections::BTreeSet<crate::types::JobId>;
pub type JobWaitReasons = std::collections::BTreeMap<crate::types::JobId, String>;

pub const GATE_RELEASE_HOLD_AFTER: i16 = 2;

const _: () = assert!(GATE_RELEASE_HOLD_AFTER >= 2);

pub const SHED_HOLD_FIRST: time::Duration = time::Duration::minutes(10);
pub const SHED_HOLD_DOUBLINGS_MAX: i16 = 4;

const _: () = assert!(SHED_HOLD_FIRST.is_positive());
const _: () = assert!(SHED_HOLD_DOUBLINGS_MAX > 0);

#[must_use]
pub fn shed_hold(release_count: crate::types::PositiveSmallint) -> time::Duration {
    let doublings = (*release_count - 1).min(SHED_HOLD_DOUBLINGS_MAX);
    assert!(doublings >= 0);
    let hold = SHED_HOLD_FIRST * 2_i32.pow(u32::from(doublings.unsigned_abs()));
    assert!(hold >= SHED_HOLD_FIRST);
    hold
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateStop {
    Everything,
    Shed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateReleaseInput {
    stop: GateStop,
    kind: crate::types::WorkerGateKind,
    reason: crate::types::ci::GateReason,
    disk_free_mib: Option<crate::types::NonNegativeBigint>,
}

impl GateReleaseInput {
    pub fn try_new(
        stop: GateStop,
        kind: crate::types::WorkerGateKind,
        reason: crate::types::ci::GateReason,
        disk_free_mib: Option<crate::types::NonNegativeBigint>,
    ) -> Result<Self, crate::types::ci::InvalidValue> {
        if kind != crate::types::WorkerGateKind::Disk && disk_free_mib.is_some() {
            return Err(crate::types::ci::InvalidValue::new(
                "disk_free_mib is only valid for disk gate releases",
            ));
        }
        Ok(Self { stop, kind, reason, disk_free_mib })
    }

    #[must_use]
    pub const fn stop(&self) -> GateStop {
        self.stop
    }

    #[must_use]
    pub const fn kind(&self) -> crate::types::WorkerGateKind {
        self.kind
    }

    #[must_use]
    pub const fn reason(&self) -> &crate::types::ci::GateReason {
        &self.reason
    }

    #[must_use]
    pub const fn disk_free_mib(&self) -> Option<crate::types::NonNegativeBigint> {
        self.disk_free_mib
    }
}

pub(crate) fn declared_ci_toml_secrets(
    kind: crate::types::JobKind,
    spec_json: &serde_json::Value,
) -> Vec<&str> {
    if !is_ci_toml_step(kind, spec_json) {
        return Vec::new();
    }
    let names = spec_json.get("secrets").and_then(serde_json::Value::as_array);
    names.into_iter().flatten().filter_map(serde_json::Value::as_str).collect()
}

#[must_use]
pub(crate) fn is_ci_toml_deploy_step(
    kind: crate::types::JobKind,
    spec_json: &serde_json::Value,
) -> bool {
    !declared_ci_toml_secrets(kind, spec_json).is_empty()
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_worker_gate_releases)]
pub struct JobWorkerGateRelease {
    pub job_id: crate::types::JobId,
    pub worker_id: crate::types::WorkerId,
    pub gate_kind: crate::types::WorkerGateKind,
    pub reason: crate::types::ci::GateReason,
    pub release_count: crate::types::PositiveSmallint,
    pub held_at: Option<time::OffsetDateTime>,
    pub baseline_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    pub updated_at: time::OffsetDateTime,
    pub held_until: Option<time::OffsetDateTime>,
}

impl JobWorkerGateRelease {
    #[must_use]
    pub fn is_held(&self, now: time::OffsetDateTime) -> bool {
        self.held_at.is_some() && self.held_until.is_none_or(|until| until > now)
    }

    fn describe_hold(&self, now: time::OffsetDateTime) -> String {
        assert!(self.is_held(now));
        let Some(until) = self.held_until else {
            return format!("after {} gate releases", *self.release_count);
        };
        let minutes_left = (until - now).whole_seconds().unsigned_abs().div_ceil(60);
        assert!(minutes_left > 0);
        format!("for {minutes_left} more min after it was shed")
    }
}

type HoldApplies = diesel::dsl::And<
    diesel::dsl::IsNotNull<crate::schema::job_worker_gate_releases::held_at>,
    diesel::dsl::Or<
        diesel::dsl::IsNull<crate::schema::job_worker_gate_releases::held_until>,
        diesel::dsl::Gt<crate::schema::job_worker_gate_releases::held_until, time::OffsetDateTime>,
        diesel::sql_types::Nullable<diesel::sql_types::Bool>,
    >,
    diesel::sql_types::Nullable<diesel::sql_types::Bool>,
>;

pub(super) fn hold_applies(now: time::OffsetDateTime) -> HoldApplies {
    crate::schema::job_worker_gate_releases::held_at.is_not_null().and(
        crate::schema::job_worker_gate_releases::held_until
            .is_null()
            .or(crate::schema::job_worker_gate_releases::held_until.gt(now)),
    )
}

#[derive(Debug, Clone)]
pub struct JobWaitTarget {
    pub id: crate::types::JobId,
    pub kind: crate::types::JobKind,
    pub state: crate::types::JobState,
    pub required_arch: crate::types::WorkerArch,
    pub required_labels: crate::types::ci::Labels,
    pub is_deploy: bool,
    pub retry_at: Option<time::OffsetDateTime>,
    pub lost_on_workers: Option<crate::types::ci::LostWorkers>,
}

fn format_retry_backoff_duration(
    retry_at: time::OffsetDateTime,
    now: time::OffsetDateTime,
) -> String {
    let seconds = (retry_at - now).whole_seconds().max(1);
    let minutes = seconds / 60;
    let rem_seconds = seconds % 60;
    if minutes > 0 { format!("{minutes}m {rem_seconds:02}s") } else { format!("{rem_seconds}s") }
}

pub(super) fn describe_lost_lease_wait(lost: &crate::types::ci::LostWorkers) -> String {
    let names: Vec<&str> = lost.as_slice().iter().map(crate::types::WorkerName::as_str).collect();
    let count = lost.len();
    let max = crate::types::ci::LOST_LEASE_REQUEUES_MAX;
    format!(
        "lost lease on {} — requeued {count}/{max}, preferring fallback worker",
        names.join(", "),
    )
}

pub(super) fn worker_matches_job(
    worker: &crate::queries::ci_workers::Worker,
    kind: crate::types::JobKind,
    required_arch: crate::types::WorkerArch,
    required_labels: &crate::types::ci::Labels,
    is_deploy: bool,
) -> bool {
    if worker.target.arch() != required_arch {
        return false;
    }
    if !worker.labels.contains_all(required_labels) {
        return false;
    }
    if worker.labels.reserve_for_deploys() != is_deploy {
        return false;
    }
    match kind {
        crate::types::JobKind::NixEval => worker.capabilities.nix_eval_jobs(),
        crate::types::JobKind::NixBuild => worker.capabilities.nix(),
        crate::types::JobKind::Step => true,
        crate::types::JobKind::Fuzz | crate::types::JobKind::Mutation => worker.capabilities.fuzz(),
    }
}

fn worker_matches_job_target(
    worker: &crate::queries::ci_workers::Worker,
    job: &JobWaitTarget,
) -> bool {
    worker_matches_job(worker, job.kind, job.required_arch, &job.required_labels, job.is_deploy)
}

#[must_use]
pub fn compute_job_wait_reasons(
    jobs: &[JobWaitTarget],
    releases: &[JobWorkerGateRelease],
    workers: &[crate::queries::ci_workers::Worker],
    refusals: &std::collections::BTreeSet<(crate::types::JobId, crate::types::WorkerId)>,
    now: time::OffsetDateTime,
) -> JobWaitReasons {
    assert!(workers.len() <= usize::from(crate::queries::ci_workers::ACTIVE_BATCH_WORKERS_MAX));
    let mut result = JobWaitReasons::new();
    let workers_by_id: std::collections::BTreeMap<
        crate::types::WorkerId,
        &crate::queries::ci_workers::Worker,
    > = workers.iter().map(|worker| (worker.id, worker)).collect();
    let mut releases_by_job: std::collections::BTreeMap<
        crate::types::JobId,
        Vec<&JobWorkerGateRelease>,
    > = std::collections::BTreeMap::new();
    for release in releases {
        releases_by_job.entry(release.job_id).or_default().push(release);
    }
    for job in jobs {
        if job.state != crate::types::JobState::Queued {
            continue;
        }
        if let Some(retry_at) = job.retry_at.filter(|&deadline| deadline > now) {
            let remaining = format_retry_backoff_duration(retry_at, now);
            let reason = match job.lost_on_workers.as_ref() {
                Some(lost) => format!(
                    "retry backoff — next attempt in {remaining} ({})",
                    describe_lost_lease_wait(lost),
                ),
                None => format!("retry backoff — next attempt in {remaining}"),
            };
            result.insert(job.id, reason);
            continue;
        }
        let job_releases = releases_by_job.get(&job.id).map_or(&[][..], Vec::as_slice);
        let mut held_by_worker: std::collections::BTreeMap<
            crate::types::WorkerId,
            &JobWorkerGateRelease,
        > = std::collections::BTreeMap::new();
        for &release in job_releases {
            if !release.is_held(now) {
                continue;
            }
            held_by_worker
                .entry(release.worker_id)
                .and_modify(|current| {
                    if (release.updated_at, release.gate_kind)
                        > (current.updated_at, current.gate_kind)
                    {
                        *current = release;
                    }
                })
                .or_insert(release);
        }
        let matching: Vec<&crate::queries::ci_workers::Worker> = workers
            .iter()
            .filter(|worker| worker_matches_job_target(worker, job))
            .filter(|worker| !refusals.contains(&(job.id, worker.id)))
            .collect();
        let has_available = matching.iter().any(|worker| {
            worker.lifecycle.is_schedulable() && !held_by_worker.contains_key(&worker.id)
        });
        if !has_available {
            let gated_parts: Vec<String> = matching
                .iter()
                .filter_map(|worker| {
                    let gate = worker.lifecycle.gate()?;
                    let mut entry = format!("{}: {}", worker.name.as_str(), gate.reason.as_str());
                    if let Some(hold) = held_by_worker.get(&worker.id) {
                        entry.push_str(" (held ");
                        entry.push_str(&hold.describe_hold(now));
                        entry.push(')');
                    }
                    Some(entry)
                })
                .collect();
            if !gated_parts.is_empty() {
                result.insert(job.id, format!("waiting for {}", gated_parts.join("; ")));
                continue;
            }
            let held_parts: Vec<String> = matching
                .iter()
                .filter_map(|worker| {
                    let hold = held_by_worker.get(&worker.id)?;
                    Some(format!(
                        "{} {} ({})",
                        worker.name.as_str(),
                        hold.describe_hold(now),
                        hold.reason.as_str()
                    ))
                })
                .collect();
            if !held_parts.is_empty() {
                result.insert(job.id, format!("held from {}", held_parts.join("; ")));
                continue;
            }
        }
        if let Some(latest_hold) = job_releases
            .iter()
            .copied()
            .filter(|release| release.is_held(now))
            .max_by_key(|release| (release.updated_at, *release.worker_id))
        {
            let worker_name = workers_by_id
                .get(&latest_hold.worker_id)
                .map_or("worker", |worker| worker.name.as_str());
            result.insert(
                job.id,
                format!(
                    "held from {worker_name} {} ({})",
                    latest_hold.describe_hold(now),
                    latest_hold.reason.as_str()
                ),
            );
        } else if let Some(latest_release) = job_releases
            .iter()
            .copied()
            .max_by_key(|release| (release.updated_at, *release.worker_id))
        {
            let worker_name = workers_by_id
                .get(&latest_release.worker_id)
                .map_or("worker", |worker| worker.name.as_str());
            result.insert(
                job.id,
                format!("released by {worker_name}: {}", latest_release.reason.as_str()),
            );
        }
    }
    result
}

const DEPENDENCY_NAMES_SHOWN_MAX: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
enum UnreadyReason {
    RunHeld,
    DependenciesUnfinished(Vec<crate::types::JobName>),
    SecretsRefused,
}

impl UnreadyReason {
    fn describe(&self) -> String {
        match self {
            Self::RunHeld => "run is held — waiting for a person to release it".to_owned(),
            Self::DependenciesUnfinished(unfinished) => describe_dependency_wait(unfinished),
            Self::SecretsRefused => "secrets are not allowed for this run".to_owned(),
        }
    }
}

fn describe_dependency_wait(unfinished: &[crate::types::JobName]) -> String {
    if unfinished.is_empty() {
        return "waiting for upstream dependencies".to_owned();
    }
    let shown: Vec<&str> = unfinished
        .iter()
        .take(DEPENDENCY_NAMES_SHOWN_MAX)
        .map(crate::types::JobName::as_str)
        .collect();
    let noun = if unfinished.len() == 1 { "job" } else { "jobs" };
    let hidden = unfinished.len() - shown.len();
    let more = if hidden > 0 { format!(" and {hidden} more") } else { String::new() };
    format!("waiting for {noun} {}{more}", shown.join(", "))
}

fn resolve_job_wait_reasons(
    targets: &[JobWaitTarget],
    unready: &std::collections::BTreeMap<crate::types::JobId, UnreadyReason>,
    releases: &[JobWorkerGateRelease],
    workers: &[crate::queries::ci_workers::Worker],
    placement: crate::queries::placement::PlacementWaits,
    now: time::OffsetDateTime,
) -> JobWaitReasons {
    let mut reasons = JobWaitReasons::new();
    let mut ready: Vec<JobWaitTarget> = Vec::with_capacity(targets.len());
    for job in targets {
        if job.state != crate::types::JobState::Queued {
            continue;
        }
        match unready.get(&job.id) {
            Some(reason) => {
                reasons.insert(job.id, reason.describe());
            },
            None => ready.push(job.clone()),
        }
    }
    let gates = compute_job_wait_reasons(&ready, releases, workers, &placement.refusals, now);
    for (job_id, reason) in gates.into_iter().chain(placement.reasons) {
        reasons.entry(job_id).or_insert(reason);
    }
    for job in &ready {
        reasons.entry(job.id).or_insert_with(|| "waiting for next worker poll".to_owned());
    }
    reasons
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct QueuedJobWaitMetaRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    depends_on: crate::types::ci::JobDependencies,
    #[diesel(select_expression = crate::schema::runs::state)]
    run_state: crate::types::RunState,
    #[diesel(
        select_expression = job_queued_at().is_not_null(),
        select_expression_type = diesel::dsl::IsNotNull<JobQueuedAt>,
    )]
    dependencies_ready: bool,
    #[diesel(
        select_expression = declares_secrets(),
        select_expression_type = diesel::dsl::NotEq<JobSecretNames, Vec<String>>,
    )]
    declares_secrets: bool,
    #[diesel(
        select_expression = run_may_receive_secrets(),
        select_expression_type = RunMayReceiveSecrets,
    )]
    may_receive_secrets: bool,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct UnfinishedDependencyRow {
    run_id: crate::types::RunId,
    name: crate::types::JobName,
}

async fn load_unready_reasons(
    connection: &mut crate::ReadConnection<'_>,
    queued_ids: &[crate::types::JobId],
) -> Result<std::collections::BTreeMap<crate::types::JobId, UnreadyReason>, crate::Error> {
    let mut rows = Vec::new();
    for chunk in queued_ids.chunks(usize::from(RUN_JOBS_MAX)) {
        let batch: Vec<QueuedJobWaitMetaRow> = crate::schema::runs::table
            .inner_join(
                crate::schema::jobs::table
                    .on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
            )
            .filter(crate::schema::jobs::id.eq_any(chunk))
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
            .select(QueuedJobWaitMetaRow::as_select())
            .load_at_most(connection, RUN_JOBS_MAX)
            .await?;
        rows.extend(batch);
    }
    let blocked_run_ids: Vec<crate::types::RunId> = rows
        .iter()
        .filter(|row| {
            row.run_state != crate::types::RunState::Held
                && !row.dependencies_ready
                && !row.depends_on.as_slice().is_empty()
        })
        .map(|row| row.run_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut unfinished_by_run: std::collections::BTreeMap<
        crate::types::RunId,
        std::collections::BTreeSet<crate::types::JobName>,
    > = std::collections::BTreeMap::new();
    for chunk in blocked_run_ids.chunks(WATCH_RUNS_BATCH_MAX) {
        let batch_size = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk <= WATCH_RUNS_BATCH_MAX"));
        let limit = batch_size
            .checked_mul(RUN_JOBS_MAX)
            .unwrap_or_else(|| unreachable!("WATCH_RUNS_BATCH_MAX * RUN_JOBS_MAX <= u16::MAX"));
        let pending: Vec<UnfinishedDependencyRow> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq_any(chunk))
            .filter(crate::schema::jobs::finished_at.is_null())
            .select(UnfinishedDependencyRow::as_select())
            .load_at_most(connection, limit)
            .await?;
        for dep in pending {
            unfinished_by_run.entry(dep.run_id).or_default().insert(dep.name);
        }
    }
    let mut reasons = std::collections::BTreeMap::new();
    for row in rows {
        if row.run_state == crate::types::RunState::Held {
            reasons.insert(row.id, UnreadyReason::RunHeld);
        } else if !row.dependencies_ready {
            let unfinished = unfinished_by_run.get(&row.run_id);
            let dependencies = row
                .depends_on
                .as_slice()
                .iter()
                .filter(|name| unfinished.is_some_and(|names| names.contains(*name)))
                .cloned()
                .collect();
            reasons.insert(row.id, UnreadyReason::DependenciesUnfinished(dependencies));
        } else if row.declares_secrets && !row.may_receive_secrets {
            reasons.insert(row.id, UnreadyReason::SecretsRefused);
        }
    }
    Ok(reasons)
}

const JOB_GATE_RELEASES_LOAD_MAX: u16 = 4_096;

const JOB_GATE_RELEASES_LOAD_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(JOB_GATE_RELEASES_LOAD_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

pub async fn load_job_wait_reasons(
    connection: &mut crate::ReadConnection<'_>,
    targets: &[JobWaitTarget],
) -> Result<JobWaitReasons, crate::Error> {
    let queued_ids: Vec<crate::types::JobId> = targets
        .iter()
        .filter(|job| job.state == crate::types::JobState::Queued)
        .map(|job| job.id)
        .collect();
    if queued_ids.is_empty() {
        return Ok(JobWaitReasons::new());
    }
    let unready = load_unready_reasons(connection, &queued_ids).await?;
    let mut releases = Vec::new();
    for chunk in queued_ids.chunks(usize::from(RUN_JOBS_MAX)) {
        let batch: Vec<JobWorkerGateRelease> = crate::schema::job_worker_gate_releases::table
            .filter(crate::schema::job_worker_gate_releases::job_id.eq_any(chunk))
            .select(JobWorkerGateRelease::as_select())
            .order((
                crate::schema::job_worker_gate_releases::job_id.asc(),
                crate::schema::job_worker_gate_releases::updated_at.desc(),
            ))
            .load_up_to(connection, JOB_GATE_RELEASES_LOAD_MAX_NZ)
            .await?;
        releases.extend(batch);
    }
    let workers = crate::queries::ci_workers::list_non_revoked_workers(connection).await?;
    let mut ready = Vec::new();
    let mut deploys = Vec::new();
    for chunk in queued_ids.chunks(usize::from(RUN_JOBS_MAX)) {
        let rows: Vec<ReadyJobRow> = crate::schema::runs::table
            .inner_join(
                crate::schema::jobs::table
                    .on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
            )
            .filter(crate::schema::jobs::id.eq_any(chunk))
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
            .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
            .filter(job_ready(connection.now().get()))
            .filter(declares_no_secrets().or(run_may_receive_secrets()))
            .select(ReadyJobRow::as_select())
            .load_at_most(connection, RUN_JOBS_MAX)
            .await?;
        for row in rows {
            let spec = row.spec_json.as_value();
            if is_ci_toml_deploy_step(row.job.kind, spec) {
                deploys.push(row.job);
                continue;
            }
            let lane = match row.lane.lane() {
                crate::types::JobLeaseLane::NixEval => {
                    crate::queries::placement::ReadyLane::NixEval
                },
                crate::types::JobLeaseLane::CachedBuild => {
                    crate::queries::placement::ReadyLane::CachedBuild
                },
                crate::types::JobLeaseLane::Build => crate::queries::placement::ReadyLane::Build,
                crate::types::JobLeaseLane::Batch => crate::queries::placement::ReadyLane::Batch {
                    size: batch_spec_size(spec),
                    lane_request: BatchLaneRequest::from_spec(spec),
                },
            };
            ready.push(crate::queries::placement::ReadyJob { placement: row.job, lane });
        }
    }
    let waits =
        crate::queries::placement::load_placement_waits(connection, &ready, &deploys, &workers)
            .await?;
    let now = connection.now().get();
    Ok(resolve_job_wait_reasons(targets, &unready, &releases, &workers, waits, now))
}

type SpecText = diesel::dsl::Nullable<
    diesel::dsl::RetrieveAsText<crate::schema::jobs::spec_json, &'static str>,
>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
pub(super) struct JobLaneRow {
    pub(super) kind: crate::types::JobKind,
    pub(super) require_build_slot: Option<crate::types::Tautology>,
    #[diesel(
        select_expression = crate::schema::jobs::spec_json
            .retrieve_as_text("cache_status")
            .nullable(),
        select_expression_type = SpecText,
    )]
    pub(super) cache_status: Option<String>,
    #[diesel(
        select_expression = crate::schema::jobs::spec_json
            .retrieve_as_text("rebuild")
            .nullable(),
        select_expression_type = SpecText,
    )]
    pub(super) rebuild: Option<String>,
}

impl JobLaneRow {
    pub(super) fn lane(&self) -> crate::types::JobLeaseLane {
        let cached = matches!(self.cache_status.as_deref(), Some("local" | "cached"));
        let rebuild = self.rebuild.as_deref() == Some("true");
        match self.kind {
            crate::types::JobKind::NixEval => crate::types::JobLeaseLane::NixEval,
            crate::types::JobKind::NixBuild
                if cached && !rebuild && self.require_build_slot.is_none() =>
            {
                crate::types::JobLeaseLane::CachedBuild
            },
            crate::types::JobKind::NixBuild | crate::types::JobKind::Step => {
                crate::types::JobLeaseLane::Build
            },
            crate::types::JobKind::Fuzz | crate::types::JobKind::Mutation => {
                crate::types::JobLeaseLane::Batch
            },
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct ReadyJobRow {
    #[diesel(embed)]
    job: crate::queries::placement::PlacementJob,
    #[diesel(embed)]
    lane: JobLaneRow,
    spec_json: crate::types::ci::JobSpecJson,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct BatchLaneRequest {
    cpu_millicores: Option<std::num::NonZeroU64>,
    memory_mib: Option<std::num::NonZeroU64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BatchLaneOverflow {
    Cpu {
        requested: std::num::NonZeroU64,
        max: crate::types::PositiveInteger,
    },
    Memory {
        requested: std::num::NonZeroU64,
        max: crate::types::PositiveInteger,
    },
    Both {
        requested_cpu: std::num::NonZeroU64,
        max_cpu: crate::types::PositiveInteger,
        requested_mem: std::num::NonZeroU64,
        max_mem: crate::types::PositiveInteger,
    },
}

impl BatchLaneRequest {
    pub(super) fn from_spec(spec: &serde_json::Value) -> Self {
        let positive = |key: &str| {
            let value = spec.get(key)?;
            if let Some(integer) = value.as_u64() {
                return std::num::NonZeroU64::new(integer);
            }
            if let Some(float) = value.as_f64()
                && float.is_finite()
                && float > f64::from(i32::MAX)
            {
                return Some(std::num::NonZeroU64::MAX);
            }
            None
        };
        Self { cpu_millicores: positive("cpu_millicores"), memory_mib: positive("memory_mib") }
    }

    pub(super) fn overflow(
        self,
        lane: crate::types::ci::BatchLaneCapacity,
    ) -> Option<BatchLaneOverflow> {
        let max_cpu = u64::try_from(*lane.max_cpu_millicores)
            .unwrap_or_else(|_| unreachable!("PositiveInteger > 0"));
        let max_mem = u64::try_from(*lane.max_memory_mib)
            .unwrap_or_else(|_| unreachable!("PositiveInteger > 0"));
        let cpu_over = self.cpu_millicores.filter(|cpu| cpu.get() > max_cpu);
        let mem_over = self.memory_mib.filter(|mem| mem.get() > max_mem);
        match (cpu_over, mem_over) {
            (Some(requested_cpu), Some(requested_mem)) => Some(BatchLaneOverflow::Both {
                requested_cpu,
                max_cpu: lane.max_cpu_millicores,
                requested_mem,
                max_mem: lane.max_memory_mib,
            }),
            (Some(requested), None) => {
                Some(BatchLaneOverflow::Cpu { requested, max: lane.max_cpu_millicores })
            },
            (None, Some(requested)) => {
                Some(BatchLaneOverflow::Memory { requested, max: lane.max_memory_mib })
            },
            (None, None) => None,
        }
    }

    pub(super) fn fits(self, lane: crate::types::ci::BatchLaneCapacity) -> bool {
        self.overflow(lane).is_none()
    }
}

fn batch_spec_size(spec: &serde_json::Value) -> Option<scheduler::PlacementHeadroom> {
    let read = |key: &str, max: i32| {
        let value = spec.get(key)?.as_u64()?;
        let max = u32::try_from(max).unwrap_or_else(|_| unreachable!("budget maximums fit u32"));
        u32::try_from(value).ok().filter(|value| (1..=max).contains(value))
    };
    Some(scheduler::PlacementHeadroom {
        memory_mib: read("memory_mib", crate::queries::ci_workers::WORKER_BUDGET_MEMORY_MIB_MAX)?,
        cores_millicores: read(
            "cpu_millicores",
            crate::queries::ci_workers::WORKER_BUDGET_CORES_MILLICORES_MAX,
        )?,
    })
}

fn wait_targets_for_records(jobs: &[JobRecord]) -> Vec<JobWaitTarget> {
    jobs.iter()
        .filter(|job| job.lifecycle.state() == crate::types::JobState::Queued)
        .map(|job| JobWaitTarget {
            id: job.id,
            kind: job.kind,
            state: job.lifecycle.state(),
            required_arch: job.required_arch,
            required_labels: job.required_labels.clone(),
            is_deploy: job.is_deploy(),
            retry_at: job.retry_at(),
            lost_on_workers: job.lost_on_workers.clone(),
        })
        .collect()
}

async fn job_wait_reasons_for_records(
    connection: &mut crate::ReadConnection<'_>,
    jobs: &[JobRecord],
) -> Result<JobWaitReasons, crate::Error> {
    let targets = wait_targets_for_records(jobs);
    load_job_wait_reasons(connection, &targets).await
}

async fn load_job_sizes_for_records(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    jobs: &[JobRecord],
) -> Result<
    (
        crate::queries::job_resources::JobMeasuredSizes,
        crate::queries::job_resources::JobExpectedSizes,
    ),
    crate::Error,
> {
    let measured_targets: Vec<(crate::types::JobId, crate::types::NonNegativeSmallint)> =
        jobs.iter().map(|job| (job.id, job.attempt)).collect();
    let expected_keys: Vec<(crate::types::JobName, crate::types::WorkerArch)> =
        jobs.iter().map(|job| (job.name.clone(), job.required_arch)).collect();
    let measured =
        crate::queries::job_resources::load_measured_sizes_for_jobs(connection, &measured_targets)
            .await?;
    let expected =
        crate::queries::job_resources::load_expected_sizes(connection, project_id, &expected_keys)
            .await?;
    Ok((measured, expected))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct ProjectDefaultBranchRow {
    default_branch: crate::types::NonEmptyText,
}

async fn run_is_default_branch(
    connection: &mut crate::ReadConnection<'_>,
    run_row: &RunRow,
) -> Result<bool, crate::Error> {
    if run_row.trigger_event == crate::types::RunTriggerEvent::PullRequest {
        return Ok(false);
    }
    let row: ProjectDefaultBranchRow = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(run_row.project_id))
        .select(ProjectDefaultBranchRow::as_select())
        .load_one(connection)
        .await?;
    let expected_ref = format!("refs/heads/{}", &*row.default_branch);
    Ok(run_row.ref_name.as_str() == expected_ref)
}

fn resolve_wall_time_ms(
    reported: Option<crate::types::PositiveBigint>,
    started_at: Option<time::OffsetDateTime>,
    finished_at: time::OffsetDateTime,
) -> Option<crate::types::PositiveBigint> {
    if reported.is_some() {
        return reported;
    }
    let started = started_at?;
    let delta_ms = (finished_at - started).whole_milliseconds();
    if delta_ms <= 0 {
        return None;
    }
    let bounded = i64::try_from(delta_ms)
        .unwrap_or(crate::queries::job_resources::JOB_WALL_TIME_MS_MAX)
        .min(crate::queries::job_resources::JOB_WALL_TIME_MS_MAX);
    crate::types::PositiveBigint::try_from(bounded).ok()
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
    pub matrix: Option<JobMatrixSpec>,
    pub reuse_key: Option<crate::types::Sha256Digest>,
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
pub struct CreatedWebhookRun {
    pub run: RunRecord,
    pub jobs: Vec<JobRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CreateWebhookRunOutcome {
    Created(Box<CreatedWebhookRun>),
    ProjectNotFound,
    ProjectDisabled,
    AppNotInstalled,
    InvalidTriggerRef,
    InvalidDag,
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
const CACHE_STATUS_KEY: &str = "cache_status";
const SETTING_NAME_CHARS_MAX: usize = 64;
const SKIP_REASON_KEY: &str = "skip_reason";
const SKIP_REASON_EVENT: &str = "event";
const SKIP_REASON_BRANCH: &str = "branch";
const SKIP_REASON_PATHS: &str = "paths";

fn validate_dag(
    existing: &[(crate::types::JobName, crate::types::ci::JobDependencies)],
    incoming: &[NewJobSpec],
) -> bool {
    if incoming.is_empty() || existing.len() + incoming.len() > usize::from(RUN_JOBS_MAX) {
        return false;
    }
    let mut edges = std::collections::BTreeMap::new();
    for (name, deps) in existing {
        edges.insert(name.as_str(), deps.as_slice());
    }
    for job in incoming {
        if !job.valid_step_policy()
            || job.name.as_str() == RESERVED_AGGREGATE_JOB_NAME
            || edges.insert(job.name.as_str(), job.depends_on.as_slice()).is_some()
        {
            return false;
        }
    }
    dependency_order(&edges).is_some()
}

fn dependency_order<'a>(
    edges: &std::collections::BTreeMap<&'a str, &'a [crate::types::JobName]>,
) -> Option<Vec<&'a str>> {
    assert!(edges.len() <= usize::from(RUN_JOBS_MAX));
    let mut order = Vec::with_capacity(edges.len());
    let mut state: std::collections::BTreeMap<&str, VisitState> = std::collections::BTreeMap::new();
    for &node in edges.keys() {
        if state.get(node).copied().unwrap_or(VisitState::Unvisited) != VisitState::Unvisited {
            continue;
        }
        let mut stack = vec![(node, 0usize)];
        state.insert(node, VisitState::Visiting);
        while let Some((current, next_index)) = stack.pop() {
            let deps = edges.get(current)?;
            if let Some(dep) = deps.get(next_index) {
                let dep = dep.as_str();
                stack.push((current, next_index + 1));
                match state.get(dep).copied().unwrap_or(VisitState::Unvisited) {
                    VisitState::Unvisited => {
                        state.insert(dep, VisitState::Visiting);
                        stack.push((dep, 0));
                    },
                    VisitState::Visiting => return None,
                    VisitState::Visited => {},
                }
            } else {
                state.insert(current, VisitState::Visited);
                order.push(current);
            }
        }
    }
    assert_eq!(order.len(), edges.len());
    Some(order)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "the update of the run's version must say if its annotations changed"]
enum AnnotationsChange {
    Unchanged,
    Changed,
}

impl AnnotationsChange {
    const fn or(self, other: Self) -> Self {
        match self {
            Self::Unchanged => other,
            Self::Changed => Self::Changed,
        }
    }

    fn next_version(
        self,
        current: crate::types::NonNegativeBigint,
    ) -> Result<crate::types::NonNegativeBigint, crate::Error> {
        match self {
            Self::Unchanged => Ok(current),
            Self::Changed => {
                let next = (*current).checked_add(1).ok_or_else(|| {
                    crate::Error::Query(diesel::result::Error::DeserializationError(
                        "run annotations_version overflow".into(),
                    ))
                })?;
                Ok(crate::types::NonNegativeBigint::try_from(next)
                    .unwrap_or_else(|_| unreachable!("non-negative + 1 is non-negative")))
            },
        }
    }
}

async fn notify_run_changed(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<(), crate::Error> {
    let payload = format!("run {}", *run_id);
    crate::listen::notify(connection, crate::listen::Channel::Watch, &payload).await
}

async fn insert_jobs(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    specs: &[NewJobSpec],
    reuse: Option<&crate::queries::reuse::Reuse>,
) -> Result<Vec<JobRecord>, crate::Error> {
    assert!(!specs.is_empty(), "insert_jobs requires at least one job");
    assert!(
        specs.len() <= usize::from(RUN_JOBS_MAX),
        "insert_jobs exceeded RUN_JOBS_MAX: {}",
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
            let source_run_id = reuse.and_then(|reuse| reuse.source_of(&job.name));
            let (state, condition_skipped, finished_at) = if job.is_planned_skip() {
                assert!(source_run_id.is_none(), "a planned skip has no result to reuse");
                (crate::types::JobState::Cancelled, Some(crate::types::Tautology), Some(now.get()))
            } else if source_run_id.is_some() {
                (crate::types::JobState::Succeeded, None, Some(now.get()))
            } else {
                (crate::types::JobState::Queued, None, None)
            };
            let (matrix_group, matrix_fail_fast, matrix_max_parallel) = match &job.matrix {
                Some(matrix) => (Some(&matrix.group), Some(matrix.fail_fast), matrix.max_parallel),
                None => (None, None, None),
            };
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
                crate::schema::jobs::matrix_group.eq(matrix_group),
                crate::schema::jobs::matrix_fail_fast.eq(matrix_fail_fast),
                crate::schema::jobs::matrix_max_parallel.eq(matrix_max_parallel),
                crate::schema::jobs::state.eq(state),
                crate::schema::jobs::condition_skipped.eq(condition_skipped),
                crate::schema::jobs::reuse_key.eq(job.reuse_key),
                crate::schema::jobs::reused_from_run_id.eq(source_run_id),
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
                crate::schema::jobs::finished_at.eq(finished_at),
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

const LEASED_JOB_STATES: [crate::types::JobState; 3] = [
    crate::types::JobState::Leased,
    crate::types::JobState::Running,
    crate::types::JobState::Stopping,
];

struct ActiveJobLease {
    job_id: crate::types::JobId,
    kind: crate::types::JobKind,
    spec_json: crate::types::ci::JobSpecJson,
    worker_id: crate::types::WorkerId,
    worker_name: crate::types::WorkerName,
    worker_last_heartbeat_at: time::OffsetDateTime,
    state: crate::types::JobState,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    automatic_retries: Option<crate::types::PositiveSmallint>,
    lost_on_workers: Option<crate::types::ci::LostWorkers>,
}

const _: () = assert!(
    64 + crate::types::ci::LOST_WORKERS_MAX * (crate::types::SLUG_SIZE_MAX + 4)
        <= crate::types::SUMMARY_MARKDOWN_BYTES_MAX
);

#[must_use]
pub fn lost_lease_summary_text(lost: &crate::types::ci::LostWorkers) -> String {
    let slice = lost.as_slice();
    assert_ne!(slice, []);
    assert!(slice.len() <= crate::types::ci::LOST_WORKERS_MAX);
    match slice {
        [] => unreachable!("LostWorkers always has at least one worker"),
        [worker] => format!("Lost its worker lease on `{}`.", worker.as_str()),
        workers => {
            let names: Vec<String> =
                workers.iter().map(|name| format!("`{}`", name.as_str())).collect();
            format!("Lost its worker lease {} times on {}.", workers.len(), names.join(", "))
        },
    }
}

fn lost_lease_summary(lost: &crate::types::ci::LostWorkers) -> crate::types::SummaryMarkdown {
    crate::types::SummaryMarkdown::try_from(lost_lease_summary_text(lost))
        .unwrap_or_else(|error| unreachable!("at most three worker names fit: {error}"))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct WorkerLastSeenRow {
    name: crate::types::WorkerName,
    last_heartbeat_at: time::OffsetDateTime,
}

fn format_lost_batch_summary(
    worker: Option<(&crate::types::WorkerName, time::OffsetDateTime)>,
) -> crate::types::SummaryMarkdown {
    let text = match worker {
        Some((name, seen)) => {
            let seen = seen.to_offset(time::UtcOffset::UTC);
            format!(
                "`{}` did not report this run's results; it last reported at {} {:02}:{:02} UTC.",
                name.as_str(),
                seen.date(),
                seen.hour(),
                seen.minute(),
            )
        },
        None => "No worker reported this run's results.".to_owned(),
    };
    crate::types::SummaryMarkdown::try_from(text)
        .unwrap_or_else(|error| unreachable!("a worker name and a time are short: {error}"))
}

pub(super) async fn lost_batch_summary(
    connection: &mut crate::ReadConnection<'_>,
    worker_id: Option<crate::types::WorkerId>,
) -> Result<crate::types::SummaryMarkdown, crate::Error> {
    let worker: Option<WorkerLastSeenRow> = match worker_id {
        Some(id) => {
            crate::schema::workers::table
                .find(id)
                .select(WorkerLastSeenRow::as_select())
                .load_at_most_one(connection)
                .await?
        },
        None => None,
    };
    Ok(format_lost_batch_summary(worker.as_ref().map(|row| (&row.name, row.last_heartbeat_at))))
}

struct JobCase<ST, V> {
    whens: Vec<(Vec<crate::types::JobId>, V)>,
    otherwise: V,
    _sql_type: std::marker::PhantomData<ST>,
}

impl<ST, V: PartialEq> JobCase<ST, V> {
    fn from_entries<I>(entries: I) -> Self
    where
        I: IntoIterator<Item = (crate::types::JobId, V)>,
    {
        let mut cases: Vec<(Vec<crate::types::JobId>, V)> = Vec::new();
        for (job_id, value) in entries {
            if let Some((ids, _)) = cases.iter_mut().find(|(_, existing)| existing == &value) {
                ids.push(job_id);
            } else {
                cases.push((vec![job_id], value));
            }
        }
        let Some((_, otherwise)) = cases.pop() else {
            unreachable!("JobCase requires at least one entry");
        };
        Self { whens: cases, otherwise, _sql_type: std::marker::PhantomData }
    }
}

impl<ST, V> diesel::expression::Expression for JobCase<ST, V>
where
    ST: diesel::sql_types::SqlType + diesel::sql_types::SingleValue,
{
    type SqlType = ST;
}

impl<ST, V> diesel::expression::ValidGrouping<()> for JobCase<ST, V> {
    type IsAggregate = diesel::expression::is_aggregate::No;
}

impl<ST, V> diesel::AppearsOnTable<crate::schema::jobs::table> for JobCase<ST, V> where
    Self: diesel::expression::Expression
{
}

impl<ST, V> diesel::SelectableExpression<crate::schema::jobs::table> for JobCase<ST, V> where
    Self: diesel::AppearsOnTable<crate::schema::jobs::table>
{
}

impl<ST, V> diesel::query_builder::QueryId for JobCase<ST, V> {
    type QueryId = ();
    const HAS_STATIC_QUERY_ID: bool = false;
}

impl<ST, V> diesel::query_builder::QueryFragment<diesel::pg::Pg> for JobCase<ST, V>
where
    ST: diesel::sql_types::SqlType + diesel::sql_types::SingleValue,
    diesel::pg::Pg: diesel::sql_types::HasSqlType<ST>,
    V: diesel::serialize::ToSql<ST, diesel::pg::Pg>,
{
    fn walk_ast<'b>(
        &'b self,
        mut out: diesel::query_builder::AstPass<'_, 'b, diesel::pg::Pg>,
    ) -> diesel::QueryResult<()> {
        out.unsafe_to_cache_prepared();
        if self.whens.is_empty() {
            return out.push_bind_param::<ST, V>(&self.otherwise);
        }
        out.push_sql("CASE");
        for (ids, value) in &self.whens {
            out.push_sql(" WHEN ");
            diesel::query_builder::QueryFragment::<diesel::pg::Pg>::walk_ast(
                &crate::schema::jobs::id,
                out.reborrow(),
            )?;
            out.push_sql(" = ANY(");
            out.push_bind_param::<
                diesel::sql_types::Array<diesel::sql_types::BigInt>,
                [crate::types::JobId],
            >(ids.as_slice())?;
            out.push_sql(") THEN ");
            out.push_bind_param::<ST, V>(value)?;
        }
        out.push_sql(" ELSE ");
        out.push_bind_param::<ST, V>(&self.otherwise)?;
        out.push_sql(" END");
        Ok(())
    }
}

type JobLeaseReset = (
    diesel::dsl::Eq<crate::schema::jobs::state, crate::types::JobState>,
    diesel::dsl::Eq<crate::schema::jobs::worker_id, Option<crate::types::WorkerId>>,
    diesel::dsl::Eq<crate::schema::jobs::lease_lane, Option<crate::types::JobLeaseLane>>,
    diesel::dsl::Eq<
        crate::schema::jobs::leased_expected_memory_mib,
        Option<crate::types::PositiveInteger>,
    >,
    diesel::dsl::Eq<crate::schema::jobs::placement, Option<crate::types::NonEmptyText>>,
    diesel::dsl::Eq<
        crate::schema::jobs::leased_expected_cores_millicores,
        Option<crate::types::PositiveInteger>,
    >,
    diesel::dsl::Eq<
        crate::schema::jobs::reserved_cores_millicores,
        Option<crate::types::PositiveInteger>,
    >,
    diesel::dsl::Eq<
        crate::schema::jobs::aged_lease_priority,
        Option<crate::types::ci::RunPriority>,
    >,
    diesel::dsl::Eq<crate::schema::jobs::lease_expires_at, Option<time::OffsetDateTime>>,
    diesel::dsl::Eq<crate::schema::jobs::started_at, Option<time::OffsetDateTime>>,
    diesel::dsl::Eq<crate::schema::jobs::stopping_at, Option<time::OffsetDateTime>>,
    diesel::dsl::Eq<crate::schema::jobs::updated_at, crate::TransactionAt>,
);

fn requeue_lease_reset(now: crate::TransactionAt) -> JobLeaseReset {
    (
        crate::schema::jobs::state.eq(crate::types::JobState::Queued),
        crate::schema::jobs::worker_id.eq(None::<crate::types::WorkerId>),
        crate::schema::jobs::lease_lane.eq(None::<crate::types::JobLeaseLane>),
        crate::schema::jobs::leased_expected_memory_mib.eq(None::<crate::types::PositiveInteger>),
        crate::schema::jobs::placement.eq(None::<crate::types::NonEmptyText>),
        crate::schema::jobs::leased_expected_cores_millicores
            .eq(None::<crate::types::PositiveInteger>),
        crate::schema::jobs::reserved_cores_millicores.eq(None::<crate::types::PositiveInteger>),
        crate::schema::jobs::aged_lease_priority.eq(None::<crate::types::ci::RunPriority>),
        crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::started_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::updated_at.eq(now),
    )
}

struct LeaseRequeue {
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    kind: crate::types::RetryKind,
    automatic_retries: Option<crate::types::PositiveSmallint>,
    lost_on_workers: Option<crate::types::ci::LostWorkers>,
    worker_id: crate::types::WorkerId,
    worker_name: crate::types::WorkerName,
}

impl LeaseRequeue {
    fn avoided_worker(&self) -> Option<crate::types::WorkerId> {
        (self.kind == crate::types::RetryKind::Automatic).then_some(self.worker_id)
    }
}

struct LeaseLoss {
    lost_on_workers: Option<crate::types::ci::LostWorkers>,
    summary_markdown: crate::types::SummaryMarkdown,
}

enum LeaseRelease {
    Requeue(LeaseRequeue),
    Lose(LeaseLoss),
}

fn decide_lease_release(
    lease: ActiveJobLease,
    budget: &mut crate::queries::retries::Budget,
) -> LeaseRelease {
    assert!(*lease.attempt > 0, "active lease must have positive attempt");
    assert!(
        *lease.attempt <= lease.max_attempts.get(),
        "attempt {} exceeds max_attempts {}",
        *lease.attempt,
        lease.max_attempts.get(),
    );
    let stopping = lease.state == crate::types::JobState::Stopping;
    if lease.kind.is_batch() {
        assert!(lease.lost_on_workers.is_none(), "batch jobs never record lost_on_workers");
        return if !stopping && *lease.attempt < lease.max_attempts.get() {
            LeaseRelease::Requeue(LeaseRequeue {
                attempt: lease.attempt,
                max_attempts: lease.max_attempts,
                kind: crate::types::RetryKind::Setting,
                automatic_retries: None,
                lost_on_workers: None,
                worker_id: lease.worker_id,
                worker_name: lease.worker_name,
            })
        } else {
            LeaseRelease::Lose(LeaseLoss {
                lost_on_workers: None,
                summary_markdown: format_lost_batch_summary(Some((
                    &lease.worker_name,
                    lease.worker_last_heartbeat_at,
                ))),
            })
        };
    }
    let lost_so_far = lease.lost_on_workers.as_ref().map_or(0, crate::types::ci::LostWorkers::len);
    let attempts = usize::try_from(*lease.attempt)
        .unwrap_or_else(|_| unreachable!("NonNegativeSmallint is non-negative"));
    assert!(lost_so_far <= crate::types::ci::LOST_LEASE_REQUEUES_MAX);
    assert!(attempts > lost_so_far, "active lease must exceed prior lost leases");
    let next_lost =
        crate::types::ci::LostWorkers::with_lost(lease.lost_on_workers, lease.worker_name.clone());
    let mut refusal = None;
    if !stopping && lost_so_far < crate::types::ci::LOST_LEASE_REQUEUES_MAX {
        let raised_max = lease
            .max_attempts
            .get()
            .checked_add(1)
            .and_then(|next| crate::types::ci::MaxAttempts::try_new(next).ok())
            .unwrap_or(lease.max_attempts);
        let failed = crate::queries::retries::FailedAttempt {
            kind: lease.kind,
            spec_json: lease.spec_json.as_value(),
            state: lease.state,
            cause: crate::types::FailureCause::Infrastructure,
            automatic_retries: lease.automatic_retries,
        };
        let decision = if *lease.attempt < raised_max.get() {
            crate::queries::retries::decide(&failed, budget)
        } else {
            crate::queries::retries::Decision::No(None)
        };
        let requeue = match decision {
            crate::queries::retries::Decision::Retry(retry) => {
                Some((raised_max, crate::types::RetryKind::Automatic, Some(retry.count)))
            },
            crate::queries::retries::Decision::No(refused) => {
                refusal = refused;
                (*lease.attempt < lease.max_attempts.get()).then_some((
                    lease.max_attempts,
                    crate::types::RetryKind::Setting,
                    lease.automatic_retries,
                ))
            },
        };
        if let Some((max_attempts, kind, automatic_retries)) = requeue {
            return LeaseRelease::Requeue(LeaseRequeue {
                attempt: lease.attempt,
                max_attempts,
                kind,
                automatic_retries,
                lost_on_workers: Some(next_lost),
                worker_id: lease.worker_id,
                worker_name: lease.worker_name,
            });
        }
    }
    let lost_summary = lost_lease_summary(&next_lost);
    let summary_markdown = match refusal {
        None => lost_summary,
        Some(refusal) => refusal.add_to(Some(&lost_summary)),
    };
    LeaseRelease::Lose(LeaseLoss { lost_on_workers: Some(next_lost), summary_markdown })
}

struct RequeuedLeases {
    jobs: Vec<JobRecord>,
    retried: Vec<crate::queries::retries::RetriedAttempt>,
    annotations: AnnotationsChange,
}

async fn requeue_run_job_leases(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    mut requeues: std::collections::BTreeMap<crate::types::JobId, LeaseRequeue>,
) -> Result<RequeuedLeases, crate::Error> {
    let now = connection.now();
    let job_ids: Vec<crate::types::JobId> = requeues.keys().copied().collect();
    let expected_count =
        u16::try_from(job_ids.len()).unwrap_or_else(|_| unreachable!("bounded by RUN_JOBS_MAX"));
    let max_attempts =
        JobCase::<diesel::dsl::SqlTypeOf<crate::schema::jobs::max_attempts>, _>::from_entries(
            requeues.iter().map(|(id, requeue)| (*id, requeue.max_attempts)),
        );
    let lost_on_workers =
        JobCase::<diesel::dsl::SqlTypeOf<crate::schema::jobs::lost_on_workers>, _>::from_entries(
            requeues.iter().map(|(id, requeue)| (*id, requeue.lost_on_workers.clone())),
        );
    let automatic_retries =
        JobCase::<diesel::dsl::SqlTypeOf<crate::schema::jobs::automatic_retries>, _>::from_entries(
            requeues.iter().map(|(id, requeue)| (*id, requeue.automatic_retries)),
        );
    let avoid_worker_id =
        JobCase::<diesel::dsl::SqlTypeOf<crate::schema::jobs::avoid_worker_id>, _>::from_entries(
            requeues.iter().map(|(id, requeue)| (*id, requeue.avoided_worker())),
        );
    let avoid_until = now.get() + crate::queries::retries::AVOID_WORKER_FOR;
    let avoid_worker_until = JobCase::<
        diesel::dsl::SqlTypeOf<crate::schema::jobs::avoid_worker_until>,
        _,
    >::from_entries(
        requeues.iter().map(|(id, requeue)| (*id, requeue.avoided_worker().map(|_| avoid_until))),
    );
    let rows: Vec<JobRow> = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(run_id))
            .filter(crate::schema::jobs::id.eq_any(&job_ids))
            .filter(crate::schema::jobs::state.eq_any(LEASED_JOB_STATES)),
    )
    .set((
        requeue_lease_reset(now),
        crate::schema::jobs::max_attempts.eq(max_attempts),
        crate::schema::jobs::lost_on_workers.eq(lost_on_workers),
        crate::schema::jobs::automatic_retries.eq(automatic_retries),
        crate::schema::jobs::avoid_worker_id.eq(avoid_worker_id),
        crate::schema::jobs::avoid_worker_until.eq(avoid_worker_until),
    ))
    .returning(JobRow::as_select())
    .get_exact(connection, expected_count)
    .await?;
    let annotations = clear_job_annotations(connection, &job_ids).await?;
    let jobs: Vec<JobRecord> =
        rows.into_iter().map(JobRecord::from_row).collect::<Result<_, _>>()?;
    let mut records = Vec::with_capacity(jobs.len());
    let mut retried = Vec::with_capacity(jobs.len());
    for job in &jobs {
        let Some(requeue) = requeues.remove(&job.id) else {
            unreachable!("the update returns each requeued job once");
        };
        assert_eq!(job.lifecycle.state(), crate::types::JobState::Queued);
        assert_eq!(job.attempt, requeue.attempt);
        assert_eq!(job.max_attempts, requeue.max_attempts);
        assert_eq!(job.automatic_retries, requeue.automatic_retries);
        assert_eq!(job.lost_on_workers, requeue.lost_on_workers);
        let lost_here = crate::types::ci::LostWorkers::with_lost(None, requeue.worker_name);
        records.push(crate::queries::retries::NewRetry {
            job_id: job.id,
            attempt: job.attempt,
            kind: requeue.kind,
            cause: crate::types::FailureCause::Infrastructure,
            line: crate::queries::retries::first_line(Some(&lost_lease_summary(&lost_here))),
            worker_id: requeue.worker_id,
        });
        retried.push(crate::queries::retries::RetriedAttempt {
            job_id: job.id,
            run_id,
            job_name: job.name.clone(),
            state: crate::types::TerminalJobState::WorkerLost,
            cause: crate::types::FailureCause::Infrastructure,
            kind: requeue.kind,
            worker_id: requeue.worker_id,
            retried_at: now.get(),
        });
    }
    assert!(requeues.is_empty());
    crate::queries::retries::record(connection, &records).await?;
    Ok(RequeuedLeases { jobs, retried, annotations })
}

async fn lose_run_job_leases(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    mut losses: std::collections::BTreeMap<crate::types::JobId, LeaseLoss>,
) -> Result<Vec<JobRecord>, crate::Error> {
    let now = connection.now();
    let job_ids: Vec<crate::types::JobId> = losses.keys().copied().collect();
    let expected_count =
        u16::try_from(job_ids.len()).unwrap_or_else(|_| unreachable!("bounded by RUN_JOBS_MAX"));
    let lost_on_workers =
        JobCase::<diesel::dsl::SqlTypeOf<crate::schema::jobs::lost_on_workers>, _>::from_entries(
            losses.iter().map(|(id, loss)| (*id, loss.lost_on_workers.clone())),
        );
    let summaries =
        JobCase::<diesel::dsl::SqlTypeOf<crate::schema::jobs::summary_markdown>, _>::from_entries(
            losses.iter().map(|(id, loss)| (*id, Some(loss.summary_markdown.clone()))),
        );
    let rows: Vec<JobRow> = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(run_id))
            .filter(crate::schema::jobs::id.eq_any(&job_ids))
            .filter(crate::schema::jobs::state.eq_any(LEASED_JOB_STATES)),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::WorkerLost),
        crate::schema::jobs::failure_cause.eq(Some(crate::types::FailureCause::Infrastructure)),
        crate::schema::jobs::lost_on_workers.eq(lost_on_workers),
        crate::schema::jobs::lost_lease_terminal.eq(Some(crate::types::Tautology)),
        crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::finished_at.eq(Some(now.get())),
        crate::schema::jobs::summary_markdown.eq(summaries),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_select())
    .get_exact(connection, expected_count)
    .await?;
    let jobs: Vec<JobRecord> =
        rows.into_iter().map(JobRecord::from_row).collect::<Result<_, _>>()?;
    for job in &jobs {
        let Some(loss) = losses.remove(&job.id) else {
            unreachable!("the update returns each lost job once");
        };
        let JobLifecycle::WorkerLost {
            reason: WorkerLostReason::LeaseLost { summary_markdown },
            ..
        } = &job.lifecycle
        else {
            unreachable!("a lost lease ends the job as WorkerLost by LeaseLost");
        };
        assert_eq!(summary_markdown.as_ref(), Some(&loss.summary_markdown));
        assert_eq!(job.lost_on_workers, loss.lost_on_workers);
    }
    assert!(losses.is_empty());
    Ok(jobs)
}

struct ReleasedLeases {
    jobs: std::collections::BTreeMap<crate::types::JobId, JobRecord>,
    retried: Vec<crate::queries::retries::RetriedAttempt>,
    annotations: AnnotationsChange,
}

async fn release_or_lose_run_job_leases(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
    leases: Vec<ActiveJobLease>,
) -> Result<ReleasedLeases, crate::Error> {
    let run_id = run_row.id;
    assert!(!leases.is_empty(), "release_or_lose_run_job_leases requires at least one lease");
    assert!(
        leases.len() <= usize::from(RUN_JOBS_MAX),
        "release_or_lose_run_job_leases exceeded RUN_JOBS_MAX",
    );
    let lease_count = leases.len();
    let mut budget =
        crate::queries::retries::Budget::load(connection, run_id, run_row.project_id).await?;
    let mut requeues = std::collections::BTreeMap::new();
    let mut losses = std::collections::BTreeMap::new();
    for lease in leases {
        let job_id = lease.job_id;
        match decide_lease_release(lease, &mut budget) {
            LeaseRelease::Requeue(requeue) => {
                assert!(requeues.insert(job_id, requeue).is_none());
            },
            LeaseRelease::Lose(loss) => {
                assert!(losses.insert(job_id, loss).is_none());
            },
        }
    }
    let mut released = Vec::with_capacity(lease_count);
    let mut retried = Vec::new();
    let mut annotations = AnnotationsChange::Unchanged;
    if !requeues.is_empty() {
        let RequeuedLeases { jobs, retried: attempts, annotations: cleared } =
            requeue_run_job_leases(connection, run_id, requeues).await?;
        released.extend(jobs);
        retried.extend(attempts);
        annotations = cleared;
    }
    if !losses.is_empty() {
        released.extend(lose_run_job_leases(connection, run_id, losses).await?);
    }
    let jobs: std::collections::BTreeMap<crate::types::JobId, JobRecord> =
        released.into_iter().map(|job| (job.id, job)).collect();
    assert_eq!(jobs.len(), lease_count);
    assert!(retried.len() <= lease_count);
    Ok(ReleasedLeases { jobs, retried, annotations })
}

async fn update_run_version_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
    annotations: AnnotationsChange,
) -> Result<RunRow, crate::Error> {
    assert_ne!(
        run_row.state,
        crate::types::RunState::Succeeded,
        "cannot bump version of succeeded run {}",
        *run_row.id,
    );
    let now = connection.now();
    let next_version = next_run_version(run_row.version)?;
    let next_annotations_version = annotations.next_version(run_row.annotations_version)?;
    let updated: RunRow = diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_row.id))
            .filter(crate::schema::runs::version.eq(run_row.version)),
    )
    .set((
        crate::schema::runs::version.eq(next_version),
        crate::schema::runs::annotations_version.eq(next_annotations_version),
        crate::schema::runs::updated_at.eq(now),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;
    assert_eq!(updated.id, run_row.id);
    assert_eq!(updated.version, next_version);
    assert_eq!(updated.annotations_version, next_annotations_version);
    Ok(updated)
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct ProjectRunEligibilityRow {
    enabled: bool,
    github_repo_id: Option<crate::types::PositiveBigint>,
    installation_id: Option<crate::types::PositiveBigint>,
    hold_bot_pull_requests: Option<crate::types::Tautology>,
}

pub async fn create_run(
    connection: &mut crate::WriteConnection<'_>,
    input: &CreateRunInput,
) -> Result<CreateRunOutcome, crate::Error> {
    let CreatedWebhookRun { run, jobs } =
        match insert_run_core(connection, input, crate::types::WebhookRole::Independent).await? {
            CreateWebhookRunOutcome::Created(created) => *created,
            CreateWebhookRunOutcome::ProjectNotFound => {
                return Ok(CreateRunOutcome::ProjectNotFound);
            },
            CreateWebhookRunOutcome::ProjectDisabled => {
                return Ok(CreateRunOutcome::ProjectDisabled);
            },
            CreateWebhookRunOutcome::AppNotInstalled => {
                return Ok(CreateRunOutcome::AppNotInstalled);
            },
            CreateWebhookRunOutcome::InvalidTriggerRef => {
                return Ok(CreateRunOutcome::InvalidTriggerRef);
            },
            CreateWebhookRunOutcome::InvalidDag => return Ok(CreateRunOutcome::InvalidDag),
        };
    let deploy_waits = steps_waiting_for_deploy_worker(connection, &jobs).await?;
    let wait_reasons = job_wait_reasons_for_records(connection, &jobs).await?;
    let (measured_sizes, expected_sizes) =
        load_job_sizes_for_records(connection, run.project_id, &jobs).await?;
    Ok(CreateRunOutcome::Created(Box::new(RunWithJobs {
        run,
        jobs,
        deploy_waits,
        wait_reasons,
        measured_sizes,
        expected_sizes,
        annotations: Vec::new(),
        earlier_attempts: crate::queries::retries::EarlierAttempts::new(),
    })))
}

pub async fn create_webhook_run(
    connection: &mut crate::WriteConnection<'_>,
    input: &CreateRunInput,
) -> Result<CreateWebhookRunOutcome, crate::Error> {
    assert!(input.trigger.event().is_github_webhook());
    insert_run_core(connection, input, crate::types::WebhookRole::Primary).await.map_err(|error| {
        match error {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::UniqueViolation,
                info,
            )) if info.constraint_name() == Some("runs_one_webhook_per_commit") => {
                crate::Error::Query(diesel::result::Error::DatabaseError(
                    diesel::result::DatabaseErrorKind::SerializationFailure,
                    info,
                ))
            },
            other => other,
        }
    })
}

async fn insert_run_core(
    connection: &mut crate::WriteConnection<'_>,
    input: &CreateRunInput,
    webhook_role: crate::types::WebhookRole,
) -> Result<CreateWebhookRunOutcome, crate::Error> {
    if matches!(input.trigger, RunTrigger::PullRequest { .. })
        && !input.ref_name.as_str().starts_with("refs/pull/")
    {
        return Ok(CreateWebhookRunOutcome::InvalidTriggerRef);
    }
    if input.jobs.iter().any(NewJobSpec::is_planned_skip) || !validate_dag(&[], &input.jobs) {
        return Ok(CreateWebhookRunOutcome::InvalidDag);
    }
    let project_state: Option<ProjectRunEligibilityRow> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(input.project_id))
        .select(ProjectRunEligibilityRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let hold = match project_state {
        None => return Ok(CreateWebhookRunOutcome::ProjectNotFound),
        Some(ProjectRunEligibilityRow { enabled: false, .. }) => {
            return Ok(CreateWebhookRunOutcome::ProjectDisabled);
        },
        Some(
            ProjectRunEligibilityRow { enabled: true, installation_id: None, .. }
            | ProjectRunEligibilityRow { enabled: true, github_repo_id: None, .. },
        ) => {
            return Ok(CreateWebhookRunOutcome::AppNotInstalled);
        },
        Some(ProjectRunEligibilityRow {
            enabled: true,
            github_repo_id: Some(_),
            installation_id: Some(_),
            hold_bot_pull_requests,
        }) => hold_bot_pull_requests.is_some(),
    };
    let state = if hold
        && webhook_role == crate::types::WebhookRole::Primary
        && input.trigger.pr_sender_is_bot() == Some(true)
    {
        crate::types::RunState::Held
    } else {
        crate::types::RunState::Pending
    };
    let now = connection.now();
    let one = crate::types::PositiveBigint::try_from(1).unwrap_or_else(|_| unreachable!());
    let zero_annotations =
        crate::types::NonNegativeBigint::try_from(0).unwrap_or_else(|_| unreachable!());
    let run_public_id = crate::types::Uuidv7::new(now);
    let inputs_json = input.trigger.inputs().filter(|inputs| !inputs.is_empty());
    if let Some(inputs) = inputs_json {
        assert_ne!(inputs.as_map().len(), 0);
    }
    let ci_schedule = input.trigger.ci_schedule();
    let run_row: RunRow = diesel::insert_into(crate::schema::runs::table)
        .values((
            crate::schema::runs::public_id.eq(run_public_id),
            crate::schema::runs::project_id.eq(input.project_id),
            crate::schema::runs::trigger_event.eq(input.trigger.event()),
            crate::schema::runs::webhook_role.eq(Some(webhook_role)),
            crate::schema::runs::ref_name.eq(&input.ref_name),
            crate::schema::runs::head_sha.eq(&input.head_sha),
            crate::schema::runs::base_sha.eq(input.trigger.base_sha()),
            crate::schema::runs::pr_number.eq(input.trigger.pr_number()),
            crate::schema::runs::pr_sender_is_bot.eq(input.trigger.pr_sender_is_bot()),
            crate::schema::runs::actor.eq(&input.actor),
            crate::schema::runs::state.eq(state),
            crate::schema::runs::cancel_reason.eq(None::<crate::types::RunCancelReason>),
            crate::schema::runs::version.eq(one),
            crate::schema::runs::annotations_version.eq(zero_annotations),
            crate::schema::runs::github_check_run_id.eq(None::<crate::types::PositiveBigint>),
            crate::schema::runs::created_at.eq(now),
            crate::schema::runs::started_at.eq(None::<time::OffsetDateTime>),
            crate::schema::runs::finished_at.eq(None::<time::OffsetDateTime>),
            crate::schema::runs::updated_at.eq(now),
            crate::schema::runs::inputs_json.eq(inputs_json),
            crate::schema::runs::ci_schedule_name
                .eq(ci_schedule.and_then(|schedule| schedule.name.as_ref())),
            crate::schema::runs::ci_schedule_cron
                .eq(ci_schedule.map(|schedule| &schedule.cron_expression)),
        ))
        .returning(RunRow::as_select())
        .get_one(connection)
        .await?;
    let run = RunRecord::from_row(run_row)?;
    assert_eq!(run.project_id, input.project_id);
    assert_eq!(run.head_sha, input.head_sha);
    if matches!(
        run.trigger,
        RecordedRunTrigger::PullRequest { sender: RecordedPullRequestSender::Human, .. }
    ) {
        assert_ne!(run.priority, crate::types::ci::RunPriority::Low);
        assert!(!run.trigger.pr_prior_human_push());
    }
    if run.trigger.pr_prior_human_push() {
        assert_ne!(run.priority, crate::types::ci::RunPriority::Low);
    }
    let jobs = insert_jobs(connection, run.id, &input.jobs, None).await?;
    notify_run_changed(connection, run.id).await?;
    Ok(CreateWebhookRunOutcome::Created(Box::new(CreatedWebhookRun { run, jobs })))
}

pub async fn find_matching_webhook_run(
    connection: &mut crate::ReadConnection<'_>,
    input: &CreateRunInput,
) -> Result<Option<crate::types::RunId>, crate::Error> {
    if !input.trigger.event().is_github_webhook() {
        return Ok(None);
    }
    let run_id: Option<crate::types::RunId> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(input.project_id))
        .filter(crate::schema::runs::head_sha.eq(&input.head_sha))
        .filter(
            crate::schema::runs::trigger_event
                .eq_any(crate::types::RunTriggerEvent::GITHUB_WEBHOOK),
        )
        .filter(crate::schema::runs::state.ne(crate::types::RunState::Cancelled))
        .filter(
            crate::schema::runs::webhook_role
                .is_distinct_from(Some(crate::types::WebhookRole::Independent)),
        )
        .select(crate::schema::runs::id)
        .order((crate::schema::runs::webhook_role.asc(), crate::schema::runs::id.asc()))
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next();
    Ok(run_id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldRunLookup {
    Commit(crate::types::Commit),
    PullRequest(crate::types::PositiveInteger),
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs)]
pub struct HeldRun {
    pub id: crate::types::RunId,
    pub created_at: time::OffsetDateTime,
}

pub async fn find_held_run(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    lookup: HeldRunLookup,
) -> Result<Option<HeldRun>, crate::Error> {
    let mut query = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::state.eq(crate::types::RunState::Held))
        .select(HeldRun::as_select())
        .order(crate::schema::runs::id.desc())
        .into_boxed();
    query = match lookup {
        HeldRunLookup::Commit(head_sha) => query.filter(crate::schema::runs::head_sha.eq(head_sha)),
        HeldRunLookup::PullRequest(pr_number) => {
            query.filter(crate::schema::runs::pr_number.eq(Some(pr_number)))
        },
    };
    Ok(query.load_up_to(connection, std::num::NonZeroU16::MIN).await?.into_iter().next())
}

enum UnstartedRunChange {
    Hold,
    Release(HeldRunStart),
}

async fn move_unstarted_run(
    connection: &mut crate::WriteConnection<'_>,
    row: &RunRow,
    change: UnstartedRunChange,
) -> Result<(), crate::Error> {
    let (from, to, vouched_by_person) = match change {
        UnstartedRunChange::Hold => {
            (crate::types::RunState::Pending, crate::types::RunState::Held, None)
        },
        UnstartedRunChange::Release(HeldRunStart::ByPerson) => (
            crate::types::RunState::Held,
            crate::types::RunState::Pending,
            Some(crate::types::Tautology),
        ),
        UnstartedRunChange::Release(HeldRunStart::ByWebhook) => {
            (crate::types::RunState::Held, crate::types::RunState::Pending, None)
        },
    };
    assert_eq!(row.state, from);
    assert!(row.released_at.is_none());
    assert_eq!(row.pr_sender_is_bot, Some(true));
    let now = connection.now();
    let next_version = next_run_version(row.version)?;
    diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(row.id))
            .filter(crate::schema::runs::state.eq(from))
            .filter(crate::schema::runs::version.eq(row.version)),
    )
    .set((
        crate::schema::runs::state.eq(to),
        crate::schema::runs::vouched_by_person.eq(vouched_by_person),
        crate::schema::runs::version.eq(next_version),
        crate::schema::runs::updated_at.eq(now),
    ))
    .execute_exact(connection, 1)
    .await?;
    notify_run_changed(connection, row.id).await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldRunStart {
    ByPerson,
    ByWebhook,
}

pub async fn release_held_run(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    start: HeldRunStart,
) -> Result<Option<RunWithJobs>, crate::Error> {
    let row: Option<RunRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .filter(crate::schema::runs::state.eq(crate::types::RunState::Held))
        .select(RunRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    move_unstarted_run(connection, &row, UnstartedRunChange::Release(start)).await?;
    let released = get_run(connection, run_id)
        .await?
        .unwrap_or_else(|| unreachable!("run {} is locked in this transaction", *run_id));
    assert_eq!(released.run.lifecycle, RunLifecycle::Pending);
    assert_ne!(released.run.priority, crate::types::ci::RunPriority::Low);
    assert!(released.run.activity.released_at.is_some());
    Ok(Some(released))
}

const HOLD_RUNS_PAGE: std::num::NonZeroU16 = std::num::NonZeroU16::new(64).unwrap();

pub async fn hold_pending_bot_runs(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<RunWithJobs>, crate::Error> {
    let mut held = Vec::new();
    loop {
        let rows: Vec<RunRow> = crate::schema::runs::table
            .filter(crate::schema::runs::project_id.eq(project_id))
            .filter(crate::schema::runs::state.eq(crate::types::RunState::Pending))
            .filter(
                crate::schema::runs::trigger_event.eq(crate::types::RunTriggerEvent::PullRequest),
            )
            .filter(crate::schema::runs::pr_sender_is_bot.eq(Some(true)))
            .filter(crate::schema::runs::released_at.is_null())
            .select(RunRow::as_select())
            .order(crate::schema::runs::id.asc())
            .for_update()
            .load_up_to(connection, HOLD_RUNS_PAGE)
            .await?;
        for row in &rows {
            move_unstarted_run(connection, row, UnstartedRunChange::Hold).await?;
            let run = get_run(connection, row.id)
                .await?
                .unwrap_or_else(|| unreachable!("run {} is locked in this transaction", *row.id));
            assert_eq!(run.run.lifecycle, RunLifecycle::Held);
            held.push(run);
        }
        if rows.len() < usize::from(HOLD_RUNS_PAGE.get()) {
            return Ok(held);
        }
    }
}

pub async fn find_job_by_github_check_run_id(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    github_check_run_id: crate::types::PositiveBigint,
    head_sha: &crate::types::Commit,
) -> Result<Option<crate::types::JobId>, crate::Error> {
    crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::head_sha.eq(head_sha))
        .filter(crate::schema::jobs::github_check_run_id.eq(github_check_run_id))
        .select(crate::schema::jobs::id)
        .load_at_most_one(connection)
        .await
}

pub async fn find_run_by_github_check_run_id(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    github_check_run_id: crate::types::PositiveBigint,
    head_sha: &crate::types::Commit,
) -> Result<Option<crate::types::RunId>, crate::Error> {
    crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::head_sha.eq(head_sha))
        .filter(crate::schema::runs::github_check_run_id.eq(github_check_run_id))
        .select(crate::schema::runs::id)
        .load_at_most_one(connection)
        .await
}

pub async fn find_latest_github_run_by_head_sha(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    head_sha: &crate::types::Commit,
) -> Result<Option<crate::types::RunId>, crate::Error> {
    let run_id: Option<crate::types::RunId> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::head_sha.eq(head_sha))
        .filter(
            crate::schema::runs::trigger_event
                .eq_any(crate::types::RunTriggerEvent::GITHUB_WEBHOOK),
        )
        .select(crate::schema::runs::id)
        .order(crate::schema::runs::id.desc())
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
    let deploy_waits = steps_waiting_for_deploy_worker(connection, &jobs).await?;
    let wait_reasons = job_wait_reasons_for_records(connection, &jobs).await?;
    let (measured_sizes, expected_sizes) =
        load_job_sizes_for_records(connection, run.project_id, &jobs).await?;
    let annotations = list_run_annotations(connection, run_id).await?;
    let earlier_attempts = crate::queries::retries::of_runs(connection, &[run_id]).await?;
    Ok(Some(RunWithJobs {
        run,
        jobs,
        deploy_waits,
        wait_reasons,
        measured_sizes,
        expected_sizes,
        annotations,
        earlier_attempts,
    }))
}

const WATCH_RUNS_BATCH_MAX: usize = 64;

#[expect(
    clippy::as_conversions,
    reason = "widening u16 bounds in const assert where From is not const"
)]
const _: () = {
    assert!(WATCH_RUNS_BATCH_MAX * (RUN_JOBS_MAX as usize) <= (u16::MAX as usize));
};

pub async fn read_runs_for_watch(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<WatchedRun>, crate::Error> {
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
    let mut all_earlier_attempts = crate::queries::retries::EarlierAttempts::new();
    for chunk in run_rows.chunks(WATCH_RUNS_BATCH_MAX) {
        let batch_ids: Vec<crate::types::RunId> = chunk.iter().map(|row| row.id).collect();
        let batch_size = u16::try_from(batch_ids.len())
            .unwrap_or_else(|_| unreachable!("chunk <= WATCH_RUNS_BATCH_MAX"));
        let jobs_limit = batch_size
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
        all_earlier_attempts
            .extend(crate::queries::retries::of_runs(connection, &batch_ids).await?);
    }
    let all_targets: Vec<JobWaitTarget> =
        jobs_by_run.values().flat_map(|jobs| wait_targets_for_records(jobs)).collect();
    let mut all_wait_reasons = load_job_wait_reasons(connection, &all_targets).await?;
    let all_measured_targets: Vec<(crate::types::JobId, crate::types::NonNegativeSmallint)> =
        jobs_by_run
            .values()
            .flat_map(|jobs| jobs.iter().map(|job| (job.id, job.attempt)))
            .collect();
    let mut all_measured_sizes = crate::queries::job_resources::load_measured_sizes_for_jobs(
        connection,
        &all_measured_targets,
    )
    .await?;
    let mut expected_keys_by_project: std::collections::BTreeMap<
        crate::types::ProjectId,
        std::collections::BTreeSet<(crate::types::JobName, crate::types::WorkerArch)>,
    > = std::collections::BTreeMap::new();
    for run_row in &run_rows {
        if let Some(jobs) = jobs_by_run.get(&run_row.id) {
            let entry = expected_keys_by_project.entry(run_row.project_id).or_default();
            for job in jobs {
                entry.insert((job.name.clone(), job.required_arch));
            }
        }
    }
    let mut expected_sizes_by_project: std::collections::BTreeMap<
        crate::types::ProjectId,
        crate::queries::job_resources::JobExpectedSizes,
    > = std::collections::BTreeMap::new();
    for (project_id, keys) in expected_keys_by_project {
        let key_vec: Vec<(crate::types::JobName, crate::types::WorkerArch)> =
            keys.into_iter().collect();
        let mut merged = crate::queries::job_resources::JobExpectedSizes::new();
        for chunk in key_vec.chunks(crate::queries::job_resources::EXPECTED_SIZE_KEYS_BATCH_MAX) {
            let loaded =
                crate::queries::job_resources::load_expected_sizes(connection, project_id, chunk)
                    .await?;
            merged.extend(loaded);
        }
        expected_sizes_by_project.insert(project_id, merged);
    }
    let mut results = Vec::with_capacity(run_rows.len());
    for run_row in run_rows {
        let run = RunRecord::from_row(run_row)?;
        let jobs = jobs_by_run.remove(&run.id).unwrap_or_default();
        let deploy_waits = steps_waiting_for_deploy_worker(connection, &jobs).await?;
        let mut wait_reasons = JobWaitReasons::new();
        let mut measured_sizes = crate::queries::job_resources::JobMeasuredSizes::new();
        let mut expected_sizes = crate::queries::job_resources::JobExpectedSizes::new();
        let mut earlier_attempts = crate::queries::retries::EarlierAttempts::new();
        let project_expected = expected_sizes_by_project.get(&run.project_id);
        for job in &jobs {
            if let Some(attempts) = all_earlier_attempts.remove(&job.id) {
                earlier_attempts.insert(job.id, attempts);
            }
            if let Some(reason) = all_wait_reasons.remove(&job.id) {
                wait_reasons.insert(job.id, reason);
            }
            if let Some(usage) = all_measured_sizes.remove(&job.id) {
                measured_sizes.insert(job.id, usage);
            }
            if let Some(expected_map) = project_expected
                && let Some(expected) = expected_map.get(&(job.name.clone(), job.required_arch))
            {
                expected_sizes.insert((job.name.clone(), job.required_arch), *expected);
            }
        }
        results.push(WatchedRun {
            run,
            jobs,
            deploy_waits,
            wait_reasons,
            measured_sizes,
            expected_sizes,
            earlier_attempts,
        });
    }
    Ok(results)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunListFilters {
    pub project_id: Option<crate::types::ProjectId>,
    pub state: Option<crate::types::RunState>,
    pub ref_name: Option<crate::types::GitRefName>,
    pub trigger_event: Option<crate::types::RunTriggerEvent>,
    pub actor: Option<crate::types::GithubActor>,
    pub head_sha: Option<crate::types::CommitPrefix>,
}

pub async fn list_runs(
    connection: &mut crate::ReadConnection<'_>,
    filters: &RunListFilters,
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
    if let Some(project_id) = filters.project_id {
        query = query.filter(crate::schema::runs::project_id.eq(project_id));
    }
    if let Some(state) = filters.state {
        query = query.filter(crate::schema::runs::state.eq(state));
    }
    if let Some(ref_name) = &filters.ref_name {
        query = query.filter(crate::schema::runs::ref_name.eq(ref_name));
    }
    if let Some(trigger_event) = filters.trigger_event {
        query = query.filter(crate::schema::runs::trigger_event.eq(trigger_event));
    }
    if let Some(actor) = &filters.actor {
        query = query.filter(crate::schema::runs::actor.eq(actor));
    }
    if let Some(head_sha) = &filters.head_sha {
        if let Some(exact) = head_sha.exact() {
            query = query.filter(crate::schema::runs::head_sha.eq(exact));
        } else {
            let (lower, upper) = head_sha.range();
            query = query
                .filter(crate::schema::runs::head_sha.ge(lower))
                .filter(crate::schema::runs::head_sha.le(upper));
        }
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
    apply_cancellation(connection, run_id, Cancellation::Requested(reason)).await
}

enum Cancellation<'a> {
    Requested(crate::types::RunCancelReason),
    SupersededBy { run_id: crate::types::RunId, summary: &'a crate::types::SummaryMarkdown },
}

async fn apply_cancellation(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    cancellation: Cancellation<'_>,
) -> Result<CancelRunDetailedOutcome, crate::Error> {
    let (reason, replacement, summary) = match cancellation {
        Cancellation::Requested(reason) => (reason, None, None),
        Cancellation::SupersededBy { run_id, summary } => {
            (crate::types::RunCancelReason::Superseded, Some(run_id), Some(summary))
        },
    };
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
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .filter(crate::schema::runs::state.eq_any(crate::types::RunState::UNFINISHED)),
    )
    .set((
        crate::schema::runs::state.eq(crate::types::RunState::Cancelled),
        crate::schema::runs::cancel_reason.eq(Some(reason)),
        crate::schema::runs::superseded_by_run_id.eq(replacement),
        crate::schema::runs::finished_at.eq(Some(now.get())),
        crate::schema::runs::version.eq(next_version),
        crate::schema::runs::updated_at.eq(now),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;

    assert_eq!(updated_run_row.superseded_by_run_id, replacement);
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
        crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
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
    let annotations = list_run_annotations_write(connection, run_id).await?;
    let run = RunRecord::from_row(updated_run_row)?;
    let (measured_sizes, expected_sizes) =
        load_job_sizes_for_records(connection, run.project_id, &jobs).await?;
    let earlier_attempts = crate::queries::retries::of_runs(connection, &[run_id]).await?;
    notify_run_changed(connection, run_id).await?;
    Ok(CancelRunDetailedOutcome::Cancelled {
        run: Box::new(RunWithJobs {
            run,
            jobs,
            deploy_waits: DeployWaits::new(),
            wait_reasons: JobWaitReasons::new(),
            measured_sizes,
            expected_sizes,
            annotations,
            earlier_attempts,
        }),
        newly_cancelled,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupersededRun {
    pub run: Box<RunWithJobs>,
    pub newly_cancelled: Vec<JobRecord>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct WebhookRunRef {
    id: crate::types::RunId,
    project_id: crate::types::ProjectId,
    ref_name: crate::types::GitRefName,
    head_sha: crate::types::Commit,
    #[diesel(select_expression = crate::schema::projects::default_branch)]
    default_branch: crate::types::NonEmptyText,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::github_ref_heads)]
struct WebhookHead {
    head_sha: Option<crate::types::Commit>,
    previous_sha: Option<crate::types::Commit>,
}

pub struct WebhookRefUpdate {
    project_id: crate::types::ProjectId,
    event_ref: crate::types::GitRefName,
    source: String,
    head_sha: crate::types::Commit,
    previous_sha: Option<crate::types::Commit>,
    follows_tip: bool,
}

pub async fn record_commit_push(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    head_sha: &crate::types::Commit,
    pusher: crate::types::CommitPusher,
) -> Result<(), crate::Error> {
    let now = connection.now();
    let inserted = diesel::insert_into(crate::schema::commit_pushes::table)
        .values((
            crate::schema::commit_pushes::project_id.eq(project_id),
            crate::schema::commit_pushes::head_sha.eq(head_sha),
            crate::schema::commit_pushes::pusher.eq(pusher),
            crate::schema::commit_pushes::recorded_at.eq(now),
        ))
        .on_conflict_do_nothing()
        .execute_at_most(connection, 1)
        .await?;
    assert!(inserted <= 1);
    Ok(())
}

pub async fn record_pr_human_push(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    pr_number: crate::types::PositiveInteger,
) -> Result<(), crate::Error> {
    let inserted = diesel::insert_into(crate::schema::github_pr_human_pushes::table)
        .values((
            crate::schema::github_pr_human_pushes::project_id.eq(project_id),
            crate::schema::github_pr_human_pushes::pr_number.eq(pr_number),
        ))
        .on_conflict_do_nothing()
        .execute_at_most(connection, 1)
        .await?;
    assert!(inserted <= 1);
    Ok(())
}

pub async fn clear_pr_human_push(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    pr_number: crate::types::PositiveInteger,
) -> Result<(), crate::Error> {
    let deleted = diesel::delete(
        crate::schema::github_pr_human_pushes::table
            .filter(crate::schema::github_pr_human_pushes::project_id.eq(project_id))
            .filter(crate::schema::github_pr_human_pushes::pr_number.eq(pr_number)),
    )
    .execute_at_most(connection, 1)
    .await?;
    assert!(deleted <= 1);
    Ok(())
}

pub async fn prepare_webhook_ref(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    event_ref: &crate::types::GitRefName,
    source_ref: Option<&str>,
    head_sha: crate::types::Commit,
    before: Option<crate::types::Commit>,
) -> Result<Option<WebhookRefUpdate>, crate::Error> {
    let name = event_ref.as_str();
    let source = match source_ref {
        Some(source) => source.to_owned(),
        None if name.starts_with("refs/pull/") => crate::schema::github_ref_heads::table
            .find((project_id, name))
            .select(crate::schema::github_ref_heads::source_ref)
            .load_at_most_one(connection)
            .await?
            .unwrap_or_else(|| name.to_owned()),
        None => name.to_owned(),
    };
    let tip = crate::schema::github_ref_heads::table
        .find((project_id, &source))
        .select(WebhookHead::as_select())
        .load_at_most_one(connection)
        .await?;
    let current = tip.as_ref().and_then(|tip| tip.head_sha);
    let previous = tip.and_then(|tip| tip.previous_sha);
    let before = before.filter(|sha| *sha != head_sha);
    let follows_tip = before.is_some() && before == current;
    if before.is_some() && !follows_tip && previous == Some(head_sha) {
        return Ok(None);
    }
    let previous_sha = if current == Some(head_sha) { previous.or(before) } else { before };
    Ok(Some(WebhookRefUpdate {
        project_id,
        event_ref: event_ref.clone(),
        source,
        head_sha,
        previous_sha,
        follows_tip,
    }))
}

async fn record_webhook_ref(
    connection: &mut crate::WriteConnection<'_>,
    run: &WebhookRunRef,
    update: &WebhookRefUpdate,
) -> Result<bool, crate::Error> {
    assert_eq!(run.project_id, update.project_id);
    assert_eq!(run.head_sha, update.head_sha);
    let event_ref = update.event_ref.as_str();
    let source = update.source.as_str();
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
                crate::schema::github_ref_heads::previous_sha.eq(sha.and(update.previous_sha)),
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
            crate::schema::github_ref_heads::previous_sha
                .eq(diesel::upsert::excluded(crate::schema::github_ref_heads::previous_sha)),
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
    if additional_refs.is_empty() {
        assert_eq!(run.ref_name.as_str(), source);
        return Ok(false);
    }
    assert!(additional_refs.len() <= tips.len());
    let added = diesel::insert_into(crate::schema::github_run_refs::table)
        .values(&additional_refs)
        .on_conflict_do_nothing()
        .execute_at_most(connection, additional_refs.len())
        .await?;
    Ok(added == tips.len())
}

pub trait SupersessionReporter {
    fn report(
        &mut self,
        connection: &mut crate::WriteConnection<'_>,
        cancelled: SupersededRun,
    ) -> impl Future<Output = Result<(), crate::Error>> + Send;
}

pub async fn observe_webhook_ref(
    connection: &mut crate::WriteConnection<'_>,
    replacing_run_id: crate::types::RunId,
    update: WebhookRefUpdate,
    reporter: &mut impl SupersessionReporter,
) -> Result<(), crate::Error> {
    let replacing = crate::schema::runs::table
        .inner_join(crate::schema::projects::table)
        .filter(crate::schema::runs::id.eq(replacing_run_id))
        .filter(
            crate::schema::runs::trigger_event
                .eq_any(crate::types::RunTriggerEvent::GITHUB_WEBHOOK),
        )
        .select(WebhookRunRef::as_select())
        .load_one(connection)
        .await?;
    let new_refs = record_webhook_ref(connection, &replacing, &update).await?;
    let moved = new_refs || update.follows_tip;
    let summary = crate::types::SummaryMarkdown::try_from(format!(
        "Superseded by run #{} for newer commit `{}`.",
        *replacing_run_id,
        replacing.head_sha.as_str(),
    ))
    .unwrap_or_else(|error| unreachable!("superseded summary is short text: {error}"));
    let mut after = None;
    loop {
        let page = superseded_run_ids(connection, &replacing, &update.source, moved, after).await?;
        for &run_id in page.rows() {
            assert!(after.is_none_or(|cursor| run_id > cursor));
            assert_ne!(run_id, replacing.id);
            let outcome = apply_cancellation(
                connection,
                run_id,
                Cancellation::SupersededBy { run_id: replacing.id, summary: &summary },
            )
            .await?;
            let CancelRunDetailedOutcome::Cancelled { run, newly_cancelled } = outcome else {
                unreachable!("run {} was active in this serializable transaction", *run_id);
            };
            reporter.report(connection, SupersededRun { run, newly_cancelled }).await?;
            after = Some(run_id);
        }
        let Some(last) = page.more_after() else {
            return Ok(());
        };
        assert_eq!(Some(*last), after);
    }
}

async fn superseded_run_ids(
    connection: &mut crate::ReadConnection<'_>,
    replacing: &WebhookRunRef,
    source: &str,
    moved: bool,
    after: Option<crate::types::RunId>,
) -> Result<crate::Page<crate::types::RunId>, crate::Error> {
    let default_ref = format!("refs/heads/{}", &*replacing.default_branch);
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
        )
        .filter(
            source_head
                .field(crate::schema::github_ref_heads::ref_name)
                .ne(default_ref)
                .or(crate::schema::runs::state
                    .eq_any([crate::types::RunState::Held, crate::types::RunState::Pending])),
        );
    let protected_refs = crate::schema::github_run_refs::table
        .filter(crate::schema::github_run_refs::run_id.eq(crate::schema::runs::id))
        .filter(diesel::dsl::not(diesel::dsl::exists(moved_head)));
    crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(replacing.project_id))
        .filter(crate::schema::runs::id.gt(after.as_deref().copied().unwrap_or(0)))
        .filter(crate::schema::runs::head_sha.ne(&replacing.head_sha))
        .filter(crate::schema::runs::id.eq_any(affected_runs))
        .filter(diesel::dsl::not(diesel::dsl::exists(protected_refs)))
        .filter(
            moved
                .into_sql::<diesel::sql_types::Bool>()
                .or(crate::schema::runs::id.lt(replacing.id)),
        )
        .filter(
            crate::schema::runs::trigger_event
                .eq_any(crate::types::RunTriggerEvent::GITHUB_WEBHOOK),
        )
        .filter(
            crate::schema::runs::webhook_role
                .is_distinct_from(Some(crate::types::WebhookRole::Independent)),
        )
        .filter(crate::schema::runs::state.eq_any(crate::types::RunState::UNFINISHED))
        .select(crate::schema::runs::id)
        .order(crate::schema::runs::id.asc())
        .load_page(connection, SUPERSEDED_RUNS_PAGE)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeasedJob {
    pub job: JobRecord,
    pub run: RunRecord,
    pub run_started: bool,
    pub worker_name: crate::types::WorkerName,
    pub queued_at: time::OffsetDateTime,
    pub lease_id: crate::types::LeaseId,
    pub lease_lane: crate::types::JobLeaseLane,
    pub lease_expires_at: time::OffsetDateTime,
    pub budget_footprint: Option<LeasedFootprint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeasedFootprint {
    pub expected_memory_mib: crate::types::PositiveInteger,
    pub expected_cores_millicores: crate::types::PositiveInteger,
    pub assigned_cores: std::num::NonZeroU32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LeaseRequestLane {
    #[default]
    Any,
    Build,
    NixEval,
    CachedBuild,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum LeaseJobOutcome {
    Leased(Box<LeasedJob>),
    NoEligibleJob,
    WorkerNotEligible,
    AtCapacity,
}

pub(crate) type JobStepPolicy = database_schema::sql_functions::job_step_policy<
    crate::schema::jobs::kind,
    crate::schema::jobs::spec_json,
>;

fn job_step_policy() -> JobStepPolicy {
    database_schema::sql_functions::job_step_policy(
        crate::schema::jobs::kind,
        crate::schema::jobs::spec_json,
    )
}

pub(crate) type JobQueuedAt = database_schema::sql_functions::job_queued_at<
    crate::schema::jobs::run_id,
    crate::schema::jobs::depends_on,
    JobStepPolicy,
    crate::schema::jobs::attempt,
    crate::schema::jobs::github_check_run_id,
    crate::schema::jobs::created_at,
    database_schema::sql_functions::greatest_with_optional_timestamp<
        crate::schema::jobs::updated_at,
        crate::schema::jobs::retry_at,
    >,
>;

pub(crate) fn job_queued_at() -> JobQueuedAt {
    database_schema::sql_functions::job_queued_at(
        crate::schema::jobs::run_id,
        crate::schema::jobs::depends_on,
        job_step_policy(),
        crate::schema::jobs::attempt,
        crate::schema::jobs::github_check_run_id,
        crate::schema::jobs::created_at,
        database_schema::sql_functions::greatest_with_optional_timestamp(
            crate::schema::jobs::updated_at,
            crate::schema::jobs::retry_at,
        ),
    )
}

pub(crate) type JobReady = diesel::dsl::And<
    diesel::dsl::IsNotNull<JobQueuedAt>,
    diesel::dsl::Or<
        diesel::dsl::IsNull<crate::schema::jobs::retry_at>,
        diesel::dsl::Le<crate::schema::jobs::retry_at, time::OffsetDateTime>,
    >,
>;

pub(crate) fn job_ready(now: time::OffsetDateTime) -> JobReady {
    job_queued_at()
        .is_not_null()
        .and(crate::schema::jobs::retry_at.is_null().or(crate::schema::jobs::retry_at.le(now)))
}

pub(crate) type JobSecretNames = database_schema::sql_functions::job_secret_names<
    crate::schema::jobs::kind,
    crate::schema::jobs::spec_json,
>;

fn job_secret_names() -> JobSecretNames {
    database_schema::sql_functions::job_secret_names(
        crate::schema::jobs::kind,
        crate::schema::jobs::spec_json,
    )
}

pub(crate) type RunMayReceiveSecrets = database_schema::sql_functions::run_may_receive_secrets<
    crate::schema::runs::project_id,
    crate::schema::runs::trigger_event,
    crate::schema::runs::ref_name,
    JobSecretNames,
>;

pub(crate) fn run_may_receive_secrets() -> RunMayReceiveSecrets {
    database_schema::sql_functions::run_may_receive_secrets(
        crate::schema::runs::project_id,
        crate::schema::runs::trigger_event,
        crate::schema::runs::ref_name,
        job_secret_names(),
    )
}

pub(crate) fn declares_secrets() -> diesel::dsl::NotEq<JobSecretNames, Vec<String>> {
    job_secret_names().ne(Vec::new())
}

pub(crate) fn declares_no_secrets() -> diesel::dsl::Eq<JobSecretNames, Vec<String>> {
    job_secret_names().eq(Vec::new())
}

async fn steps_waiting_for_deploy_worker(
    connection: &mut crate::ReadConnection<'_>,
    jobs: &[JobRecord],
) -> Result<DeployWaits, crate::Error> {
    assert!(jobs.len() <= usize::from(RUN_JOBS_MAX));
    let queued: Vec<crate::types::JobId> = jobs
        .iter()
        .filter(|job| matches!(job.lifecycle, JobLifecycle::Queued { .. }))
        .filter(|job| job.is_deploy())
        .map(|job| job.id)
        .collect();
    if queued.is_empty() {
        return Ok(DeployWaits::new());
    }
    let waiting: Vec<crate::types::JobId> = crate::schema::runs::table
        .inner_join(
            crate::schema::jobs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::jobs::id.eq_any(&queued))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
        .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
        .filter(job_ready(connection.now().get()))
        .filter(run_may_receive_secrets())
        .select(crate::schema::jobs::id)
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    Ok(waiting.into_iter().collect())
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs)]
pub struct DeployWait {
    pub id: crate::types::JobId,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
    #[diesel(select_expression = crate::schema::runs::github_check_run_id)]
    pub run_github_check_run_id: Option<crate::types::PositiveBigint>,
}

pub async fn deploy_waits_begun_by(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
    changed: &[crate::types::JobName],
) -> Result<Vec<DeployWait>, crate::Error> {
    assert_ne!(changed, []);
    let dependencies: Vec<&str> = changed.iter().map(crate::types::JobName::as_str).collect();
    crate::schema::runs::table
        .inner_join(
            crate::schema::jobs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::runs::id.eq(run_id))
        .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
        .filter(
            crate::schema::jobs::name
                .eq_any(changed)
                .or(crate::schema::jobs::depends_on.overlaps_with(dependencies)),
        )
        .filter(job_ready(connection.now().get()))
        .filter(run_may_receive_secrets())
        .select(DeployWait::as_select())
        .order(crate::schema::jobs::id.asc())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await
}

pub const WAITING_PREPARES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(8).unwrap();

pub async fn list_waiting_prepares(
    connection: &mut crate::ReadConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<Vec<crate::types::JobId>, crate::Error> {
    let deployer: Option<WorkerLeaseEligibilityRow> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .filter(crate::schema::workers::status.eq(crate::types::WorkerStatus::Online))
        .filter(crate::schema::workers::paused.eq(false))
        .filter(crate::schema::workers::accepting_work.eq(true))
        .filter(crate::schema::workers::labels.contains(vec![Some(crate::types::ci::DEPLOY_LABEL)]))
        .select(WorkerLeaseEligibilityRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(deployer) = deployer else {
        return Ok(Vec::new());
    };
    crate::schema::runs::table
        .inner_join(
            crate::schema::jobs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::projects::id.eq(crate::schema::runs::project_id)),
        )
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
        .filter(crate::schema::jobs::required_arch.eq(deployer.arch))
        .filter(crate::schema::jobs::required_labels.is_contained_by(&deployer.labels))
        .filter(crate::schema::jobs::spec_json.retrieve_as_text("prepare").eq("true"))
        .filter(declares_secrets())
        .filter(run_may_receive_secrets())
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::runs::trigger_event.eq(crate::types::RunTriggerEvent::Push))
        .filter(crate::schema::runs::ref_name.eq(database_schema::sql_functions::branch_ref_name(
            "refs/heads/",
            crate::schema::projects::default_branch,
        )))
        .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
        .filter(database_schema::sql_functions::worker_accepts_commit(
            deployer.code_rule,
            deployer.code_projects.as_ref(),
            crate::schema::runs::project_id,
            crate::schema::runs::head_sha,
        ))
        .filter(database_schema::sql_functions::ready_successor(crate::schema::jobs::id).is_null())
        .select(crate::schema::jobs::id)
        .order((crate::schema::runs::id.asc(), crate::schema::jobs::id.asc()))
        .load_up_to(connection, WAITING_PREPARES_MAX)
        .await
}

const FUZZ_LEASE_OVERHEAD_SECONDS: u32 = scheduler::DEFAULT_FUZZ_OVERHEAD_SECONDS;

fn fuzz_lease_grace_period() -> scheduler::GracePeriod {
    scheduler::GracePeriod::from_seconds(scheduler::DEFAULT_GRACE_PERIOD_SECONDS)
        .unwrap_or_else(|_| unreachable!("default grace period is valid"))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct EligibleJob {
    id: crate::types::JobId,
    kind: crate::types::JobKind,
    attempt: crate::types::NonNegativeSmallint,
    lease_id: crate::types::NonNegativeBigint,
    matrix_group: Option<crate::types::JobName>,
    matrix_max_parallel: Option<crate::types::PositiveSmallint>,
    #[diesel(embed)]
    placement: crate::queries::placement::PlacementJob,
    #[diesel(embed)]
    run: RunRow,
    #[diesel(
        select_expression = job_queued_at().assume_not_null(),
        select_expression_type = diesel::dsl::AssumeNotNull<JobQueuedAt>,
    )]
    queued_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::slots)]
struct ActiveFuzzSlotWindow {
    starts_at: time::OffsetDateTime,
    ends_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct JobSpecRow {
    spec_json: serde_json::Value,
    target_id: Option<crate::types::TargetId>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct JobIdSpecRow {
    id: crate::types::JobId,
    spec_json: serde_json::Value,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Diesel projection of workers table capability and control columns"
)]
#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct WorkerLeaseEligibilityRow {
    name: crate::types::WorkerName,
    status: crate::types::WorkerStatus,
    arch: crate::types::WorkerArch,
    cap_nix: bool,
    cap_nix_eval_jobs: bool,
    cap_fuzz: Option<bool>,
    batch_max_cpu_millicores: Option<crate::types::PositiveInteger>,
    batch_max_memory_mib: Option<crate::types::PositiveInteger>,
    labels: crate::types::ci::Labels,
    max_concurrency: crate::types::ci::MaxConcurrency,
    blocked_ci_slots: Option<crate::types::PositiveSmallint>,
    paused: bool,
    accepting_work: bool,
    fallback: Option<crate::types::Tautology>,
    last_ci_lease_promoted: Option<crate::types::Tautology>,
    last_eval_lease_promoted: Option<crate::types::Tautology>,
    last_cached_lease_promoted: Option<crate::types::Tautology>,
    last_batch_lease_promoted: Option<crate::types::Tautology>,
    headroom_cores_free_millicores: Option<crate::types::NonNegativeInteger>,
    headroom_memory_available_mib: Option<crate::types::NonNegativeInteger>,
    headroom_reported_at: Option<time::OffsetDateTime>,
    budget_leasing_enabled: Option<crate::types::Tautology>,
    supports_budget_leasing: Option<crate::types::Tautology>,
    budget_cores_millicores: Option<crate::types::PositiveInteger>,
    budget_memory_mib: Option<crate::types::PositiveInteger>,
    budget_max_jobs: Option<crate::types::PositiveSmallint>,
    budget_memory_floor_mib: Option<crate::types::PositiveInteger>,
    budget_reserved_job_id: Option<crate::types::JobId>,
    budget_reserved_skips: Option<crate::types::PositiveSmallint>,
    code_rule: crate::types::WorkerCodeRule,
    code_projects: Option<crate::types::ci::CodeProjects>,
    owner_budget: Option<crate::types::WorkerOwnerBudget>,
    nix_daemon_memory_limit_mib: Option<crate::types::PositiveInteger>,
    nix_daemon_memory_room_mib: Option<crate::types::PositiveInteger>,
}

impl WorkerLeaseEligibilityRow {
    fn batch_lane(&self) -> Option<crate::types::ci::BatchLaneCapacity> {
        match (self.batch_max_cpu_millicores, self.batch_max_memory_mib) {
            (Some(max_cpu_millicores), Some(max_memory_mib)) => {
                Some(crate::types::ci::BatchLaneCapacity { max_cpu_millicores, max_memory_mib })
            },
            (None, None) => None,
            (cpu, mem) => unreachable!(
                "workers_batch_lane_paired guarantees paired batch_lane cpu={cpu:?} mem={mem:?}"
            ),
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
pub(super) struct ActiveJobRow {
    id: crate::types::JobId,
    pub(super) worker_id: Option<crate::types::WorkerId>,
    kind: crate::types::JobKind,
    lease_lane: Option<crate::types::JobLeaseLane>,
    aged_lease_priority: Option<crate::types::ci::RunPriority>,
    started_at: Option<time::OffsetDateTime>,
    leased_expected_memory_mib: Option<crate::types::PositiveInteger>,
    leased_expected_cores_millicores: Option<crate::types::PositiveInteger>,
    reserved_cores_millicores: Option<crate::types::PositiveInteger>,
}

impl ActiveJobRow {
    pub(super) const fn effective_lane(&self) -> crate::types::JobLeaseLane {
        match self.lease_lane {
            Some(lane) => lane,
            None if self.kind.is_batch() => crate::types::JobLeaseLane::Batch,
            None => crate::types::JobLeaseLane::Build,
        }
    }

    pub(super) fn leased_memory_mib(&self, default_mib: u32) -> u32 {
        self.leased_expected_memory_mib.map_or(default_mib, |value| {
            u32::try_from(*value).unwrap_or_else(|_| unreachable!("PositiveInteger > 0"))
        })
    }

    pub(super) const fn counts_against_budget(&self, has_owner_budget: bool) -> bool {
        match self.effective_lane() {
            crate::types::JobLeaseLane::Build => true,
            crate::types::JobLeaseLane::Batch => has_owner_budget,
            crate::types::JobLeaseLane::NixEval | crate::types::JobLeaseLane::CachedBuild => false,
        }
    }

    pub(super) fn reserved_cores_millicores(&self, unmeasured: u32) -> u32 {
        match self.effective_lane() {
            crate::types::JobLeaseLane::CachedBuild => 0,
            crate::types::JobLeaseLane::Build
            | crate::types::JobLeaseLane::NixEval
            | crate::types::JobLeaseLane::Batch => {
                self.reserved_cores_millicores.map_or(unmeasured, |cores| {
                    u32::try_from(*cores).unwrap_or_else(|_| unreachable!("PositiveInteger > 0"))
                })
            },
        }
    }

    pub(super) fn footprint(
        &self,
        default_memory_mib: u32,
        default_cores_millicores: u32,
        headroom_reported_at: time::OffsetDateTime,
    ) -> ActiveBuildFootprint {
        ActiveBuildFootprint {
            expected_memory_mib: self.leased_memory_mib(default_memory_mib),
            expected_cores_millicores: self.leased_expected_cores_millicores.map_or(
                default_cores_millicores,
                |value| {
                    u32::try_from(*value).unwrap_or_else(|_| unreachable!("PositiveInteger > 0"))
                },
            ),
            observed_by_headroom: self
                .started_at
                .is_some_and(|started| started < headroom_reported_at),
        }
    }
}

pub(super) async fn load_active_jobs(
    connection: &mut crate::ReadConnection<'_>,
    workers: &[crate::types::WorkerId],
    limit: std::num::NonZeroU16,
) -> Result<Vec<ActiveJobRow>, crate::Error> {
    crate::schema::jobs::table
        .filter(crate::schema::jobs::worker_id.eq_any(workers.iter().copied().map(Some)))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::JobState::Leased,
            crate::types::JobState::Running,
            crate::types::JobState::Stopping,
        ]))
        .select(ActiveJobRow::as_select())
        .load_up_to(connection, limit)
        .await
}

const ACTIVE_JOBS_PER_WORKER_MAX: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(RUN_JOBS_MAX).unwrap();
pub const BUDGET_CANDIDATE_SCAN_MAX: u16 = 64;
const BUDGET_CANDIDATE_SCAN_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(BUDGET_CANDIDATE_SCAN_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

const BUDGET_CANDIDATE_SCAN_MAX_USIZE: usize = 64;
const BUDGET_CLAIM_RETRIES_MAX: usize = 4;
const _: () = assert!(BUDGET_CANDIDATE_SCAN_MAX > 0);
const _: () = assert!(BUDGET_CLAIM_RETRIES_MAX > 0);
const _: () = assert!(
    BUDGET_CANDIDATE_SCAN_MAX_USIZE <= crate::queries::job_resources::EXPECTED_SIZE_KEYS_BATCH_MAX
);
const _: () = assert!(
    BUDGET_CANDIDATE_SCAN_MAX_USIZE <= crate::queries::job_resources::ATTEMPT_LOAD_CHUNK_MAX
);
const _: () = assert!(
    crate::queries::job_resources::JOB_PEAK_MEMORY_MIB_MAX
        <= crate::queries::ci_workers::WORKER_BUDGET_MEMORY_MIB_MAX
);
const _: () = assert!(
    crate::queries::job_resources::JOB_CPU_CORES_MILLICORES_MAX
        <= crate::queries::ci_workers::WORKER_BUDGET_CORES_MILLICORES_MAX
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveBuildFootprint {
    pub expected_memory_mib: u32,
    pub expected_cores_millicores: u32,
    pub observed_by_headroom: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetCandidate {
    pub id: crate::types::JobId,
    pub expected_memory_mib: u32,
    pub expected_cores_millicores: u32,
    pub promoted_by_aging: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetLeaseDecision {
    NoCandidates,
    AtCapacity {
        next_reservation: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
    },
    Lease {
        index: usize,
        next_reservation: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
    },
}

pub(super) fn budget_free(
    budget: crate::queries::ci_workers::WorkerBudget,
    live: scheduler::PlacementHeadroom,
    active_builds: &[ActiveBuildFootprint],
) -> scheduler::PlacementHeadroom {
    let mut by_budget = scheduler::PlacementHeadroom {
        memory_mib: budget.memory_mib_u32(),
        cores_millicores: budget.cores_millicores_u32(),
    };
    let mut by_headroom = scheduler::PlacementHeadroom {
        memory_mib: live.memory_mib.saturating_sub(budget.memory_floor_mib_u32()),
        cores_millicores: live.cores_millicores,
    };
    for active in active_builds {
        assert!(active.expected_memory_mib > 0);
        assert!(active.expected_cores_millicores > 0);
        let used = scheduler::PlacementHeadroom {
            memory_mib: active.expected_memory_mib,
            cores_millicores: active.expected_cores_millicores,
        };
        by_budget = by_budget.after(used);
        if !active.observed_by_headroom {
            by_headroom = by_headroom.after(used);
        }
    }
    scheduler::PlacementHeadroom {
        memory_mib: by_budget.memory_mib.min(by_headroom.memory_mib),
        cores_millicores: by_budget.cores_millicores.min(by_headroom.cores_millicores),
    }
}

#[must_use]
pub fn select_budget_candidate(
    budget: crate::queries::ci_workers::WorkerBudget,
    live_cores_free_millicores: u32,
    live_memory_available_mib: u32,
    active_builds: &[ActiveBuildFootprint],
    max_jobs_cap: usize,
    reservation: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
    candidates: &[BudgetCandidate],
) -> BudgetLeaseDecision {
    assert!(max_jobs_cap > 0, "budget max_jobs_cap must be positive");
    assert!(
        max_jobs_cap
            <= usize::try_from(crate::queries::ci_workers::WORKER_BUDGET_MAX_JOBS_MAX)
                .unwrap_or_else(|_| unreachable!("WORKER_BUDGET_MAX_JOBS_MAX is positive")),
        "budget max_jobs_cap exceeded hard bound"
    );
    assert!(
        candidates.len() <= usize::from(BUDGET_CANDIDATE_SCAN_MAX),
        "budget candidate scan exceeded bound"
    );
    let Some(&head) = candidates.first() else {
        return BudgetLeaseDecision::NoCandidates;
    };
    let floor_mib = budget.memory_floor_mib_u32();
    if live_memory_available_mib < floor_mib {
        return BudgetLeaseDecision::AtCapacity { next_reservation: reservation };
    }
    if active_builds.len() >= max_jobs_cap {
        return BudgetLeaseDecision::AtCapacity { next_reservation: reservation };
    }
    let budget_mem = budget.memory_mib_u32();
    let budget_cores = budget.cores_millicores_u32();
    let free = budget_free(
        budget,
        scheduler::PlacementHeadroom {
            memory_mib: live_memory_available_mib,
            cores_millicores: live_cores_free_millicores,
        },
        active_builds,
    );

    let fits_normal = |candidate: BudgetCandidate| -> bool {
        assert!(candidate.expected_memory_mib > 0);
        assert!(candidate.expected_cores_millicores > 0);
        free.fits(scheduler::PlacementHeadroom {
            memory_mib: candidate.expected_memory_mib,
            cores_millicores: candidate.expected_cores_millicores,
        })
    };
    let is_oversized = |candidate: BudgetCandidate| -> bool {
        candidate.expected_memory_mib > budget_mem
            || candidate.expected_cores_millicores > budget_cores
    };
    let head_fits = fits_normal(head) || (is_oversized(head) && active_builds.is_empty());
    if head_fits {
        let next_reservation = reservation.filter(|res| {
            res.job_id != head.id && candidates.iter().any(|candidate| candidate.id == res.job_id)
        });
        return BudgetLeaseDecision::Lease { index: 0, next_reservation };
    }

    let current_skips = match reservation {
        Some(res) if res.job_id == head.id => *res.skips,
        _ => 0,
    };
    assert!(current_skips >= 0);
    assert!(current_skips <= crate::queries::ci_workers::WORKER_BUDGET_RESERVATION_AFTER_SKIPS);
    if current_skips >= crate::queries::ci_workers::WORKER_BUDGET_RESERVATION_AFTER_SKIPS {
        return BudgetLeaseDecision::AtCapacity { next_reservation: reservation };
    }

    for (offset, &candidate) in candidates[1..].iter().enumerate() {
        if !candidate.promoted_by_aging && fits_normal(candidate) {
            let next_skips_raw = current_skips + 1;
            let next_skips = crate::types::PositiveSmallint::try_from(next_skips_raw)
                .unwrap_or_else(|_| unreachable!("bounded skip increment is positive"));
            return BudgetLeaseDecision::Lease {
                index: offset + 1,
                next_reservation: Some(crate::queries::ci_workers::WorkerBudgetReservation {
                    job_id: head.id,
                    skips: next_skips,
                }),
            };
        }
    }

    let next_reservation =
        reservation.filter(|res| candidates.iter().any(|candidate| candidate.id == res.job_id));
    BudgetLeaseDecision::AtCapacity { next_reservation }
}

pub(super) const BATCH_CONCURRENCY_MAX: usize = 1;
pub const NIX_EVAL_CONCURRENCY_MAX: usize = 1;
pub const NIX_CACHED_BUILD_CONCURRENCY_MAX: usize = 2;

const _: () = assert!(BATCH_CONCURRENCY_MAX > 0);
const _: () = assert!(NIX_EVAL_CONCURRENCY_MAX > 0);
const _: () = assert!(NIX_CACHED_BUILD_CONCURRENCY_MAX > 0);

pub(super) const LEASE_AGING_AFTER_SECONDS: u64 = 2_700;
pub(super) const LEASE_AGING_AFTER: time::Duration = time::Duration::minutes(45);
const _: () = assert!(LEASE_AGING_AFTER.whole_seconds() == 2_700);

pub const NIX_ROOTED_RUNS_MAX: usize = 64;
pub const NIX_ROOTED_RUNS_NORMAL_MAX: usize = 48;
pub const NIX_ROOTED_RUNS_LOW_MAX: usize = 16;

const NIX_ROOTED_RUNS_MAX_SQL: i32 = 64;
const NIX_ROOTED_RUNS_NORMAL_MAX_SQL: i32 = 48;
const NIX_ROOTED_RUNS_LOW_MAX_SQL: i32 = 16;

const _: () = assert!(NIX_ROOTED_RUNS_LOW_MAX > 0);
const _: () = assert!(NIX_ROOTED_RUNS_LOW_MAX < NIX_ROOTED_RUNS_NORMAL_MAX);
const _: () = assert!(NIX_ROOTED_RUNS_NORMAL_MAX < NIX_ROOTED_RUNS_MAX);
const _: () = assert!(NIX_ROOTED_RUNS_MAX == 64);
const _: () = assert!(NIX_ROOTED_RUNS_MAX_SQL == 64);
const _: () = assert!(NIX_ROOTED_RUNS_NORMAL_MAX == 48);
const _: () = assert!(NIX_ROOTED_RUNS_NORMAL_MAX_SQL == 48);
const _: () = assert!(NIX_ROOTED_RUNS_LOW_MAX == 16);
const _: () = assert!(NIX_ROOTED_RUNS_LOW_MAX_SQL == 16);

pub(super) const fn nix_rooted_runs_limit_sql(
    trigger_event: crate::types::RunTriggerEvent,
    priority: crate::types::ci::RunPriority,
) -> i32 {
    match (priority, trigger_event) {
        (crate::types::ci::RunPriority::High, crate::types::RunTriggerEvent::PullRequest)
        | (crate::types::ci::RunPriority::Normal, _) => NIX_ROOTED_RUNS_NORMAL_MAX_SQL,
        (crate::types::ci::RunPriority::High, _) => NIX_ROOTED_RUNS_MAX_SQL,
        (crate::types::ci::RunPriority::Low, _) => NIX_ROOTED_RUNS_LOW_MAX_SQL,
    }
}

#[derive(Clone, Copy)]
enum LeaseQueue {
    AnyCi,
    BuildOnly { reserved: Option<crate::types::JobId> },
    NixEval,
    CachedBuild,
    Batch { yield_to_ready_ci: bool, include_dedicated_lanes: bool },
}

const AVERAGE_DURATION_WINDOW: u16 = 500;

const _: () =
    assert!(AVERAGE_DURATION_WINDOW > crate::queries::job_resources::EXPECTED_SIZE_WINDOW);

fn aging_ceiling(
    last_lease_promoted: bool,
    active: &[ActiveJobRow],
    lane: crate::types::JobLeaseLane,
) -> crate::types::ci::RunPriority {
    if last_lease_promoted {
        return crate::types::ci::RunPriority::Low;
    }
    active
        .iter()
        .filter(|job| job.effective_lane() == lane)
        .filter_map(|job| job.aged_lease_priority)
        .max()
        .unwrap_or(crate::types::ci::RunPriority::High)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CandidateLock {
    ForUpdateSkipLocked,
    Unlocked,
}

async fn find_eligible_job(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    worker: &WorkerLeaseEligibilityRow,
    queue: LeaseQueue,
    aging_ceiling: crate::types::ci::RunPriority,
) -> Result<Option<EligibleJob>, crate::Error> {
    let mut rows = find_eligible_jobs(
        connection,
        worker_id,
        worker,
        queue,
        aging_ceiling,
        std::num::NonZeroU16::MIN,
        CandidateLock::ForUpdateSkipLocked,
    )
    .await?;
    assert!(rows.len() <= 1);
    Ok(rows.pop())
}

async fn find_eligible_jobs(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    worker: &WorkerLeaseEligibilityRow,
    queue: LeaseQueue,
    aging_ceiling: crate::types::ci::RunPriority,
    limit: std::num::NonZeroU16,
    lock: CandidateLock,
) -> Result<Vec<EligibleJob>, crate::Error> {
    assert_eq!(worker.status, crate::types::WorkerStatus::Online);
    assert!(!worker.paused);
    assert!(worker.accepting_work);
    let supported: Vec<_> = crate::types::JobKind::CI
        .into_iter()
        .filter(|kind| match kind {
            crate::types::JobKind::NixEval => worker.cap_nix_eval_jobs,
            crate::types::JobKind::NixBuild => worker.cap_nix,
            crate::types::JobKind::Step => true,
            crate::types::JobKind::Fuzz | crate::types::JobKind::Mutation => false,
        })
        .collect();
    let shadow = || {
        diesel::dsl::exists(
            crate::schema::projects::table
                .filter(crate::schema::projects::id.eq(crate::schema::runs::project_id))
                .filter(crate::schema::projects::mode.eq(Some(crate::types::ProjectMode::Shadow))),
        )
    };
    let aged_before = connection.now().get() - LEASE_AGING_AFTER;
    let aged = || job_queued_at().lt(aged_before);
    let priority = || {
        diesel::dsl::case_when(
            aged().and(crate::schema::runs::priority.gt(aging_ceiling)),
            aging_ceiling.into_sql::<crate::schema::sql_types::RunPriority>(),
        )
        .otherwise(crate::schema::runs::priority)
    };
    let deploys = worker.labels.reserve_for_deploys();
    let accepts_vouched_runs = worker.code_rule == crate::types::WorkerCodeRule::PersonPushed;
    let held_for_worker = crate::schema::job_worker_gate_releases::table
        .filter(crate::schema::job_worker_gate_releases::job_id.eq(crate::schema::jobs::id))
        .filter(crate::schema::job_worker_gate_releases::worker_id.eq(worker_id))
        .filter(hold_applies(connection.now().get()));
    let eligible = || {
        crate::schema::runs::table
            .inner_join(
                crate::schema::jobs::table
                    .on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
            )
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
            .filter(crate::schema::jobs::required_arch.eq(worker.arch))
            .filter(crate::schema::jobs::required_labels.is_contained_by(&worker.labels))
            .filter(job_ready(connection.now().get()))
            .filter(database_schema::sql_functions::job_matrix_capacity_available(
                crate::schema::jobs::run_id,
                crate::schema::jobs::matrix_group,
                crate::schema::jobs::matrix_max_parallel,
            ))
            .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
            .filter(
                accepts_vouched_runs
                    .into_sql::<diesel::sql_types::Bool>()
                    .and(crate::schema::runs::vouched_by_person.is_not_null())
                    .or(database_schema::sql_functions::worker_accepts_commit(
                        worker.code_rule,
                        worker.code_projects.as_ref(),
                        crate::schema::runs::project_id,
                        crate::schema::runs::head_sha,
                    )),
            )
            .filter(diesel::dsl::not(diesel::dsl::exists(held_for_worker)))
            .filter(
                deploys.into_sql::<diesel::sql_types::Bool>().and(run_may_receive_secrets()).or(
                    (!deploys).into_sql::<diesel::sql_types::Bool>().and(declares_no_secrets()),
                ),
            )
    };
    let measured_since = connection.now().get()
        - time::Duration::days(crate::queries::job_resources::EXPECTED_SIZE_LOOKBACK_DAYS);
    let held_for_available = crate::schema::job_worker_gate_releases::table
        .filter(crate::schema::job_worker_gate_releases::job_id.eq(crate::schema::jobs::id))
        .filter(crate::schema::job_worker_gate_releases::worker_id.eq(crate::schema::workers::id))
        .filter(hold_applies(connection.now().get()));
    let available = || {
        crate::schema::workers::table
            .filter(crate::schema::workers::status.eq(crate::types::WorkerStatus::Online))
            .filter(crate::schema::workers::paused.eq(false))
            .filter(crate::schema::workers::accepting_work.eq(true))
            .filter(crate::schema::workers::arch.eq(crate::schema::jobs::required_arch))
            .filter(
                crate::schema::jobs::required_labels
                    .is_contained_by(crate::schema::workers::labels),
            )
            .filter(
                crate::schema::jobs::kind
                    .ne(crate::types::JobKind::NixEval)
                    .or(crate::schema::workers::cap_nix_eval_jobs.eq(true)),
            )
            .filter(
                crate::schema::jobs::kind
                    .ne(crate::types::JobKind::NixBuild)
                    .or(crate::schema::workers::cap_nix.eq(true)),
            )
            .filter(
                crate::schema::workers::labels
                    .contains(vec![Some(crate::types::ci::DEPLOY_LABEL)])
                    .eq(deploys),
            )
            .filter(
                crate::schema::workers::code_rule
                    .eq(crate::types::WorkerCodeRule::PersonPushed)
                    .and(crate::schema::runs::vouched_by_person.is_not_null())
                    .or(database_schema::sql_functions::worker_accepts_commit(
                        crate::schema::workers::code_rule,
                        crate::schema::workers::code_projects,
                        crate::schema::runs::project_id,
                        crate::schema::runs::head_sha,
                    )),
            )
            .filter(diesel::dsl::not(diesel::dsl::exists(held_for_available)))
            .filter(
                database_schema::sql_functions::jobs_too_large_for_nix_daemon(
                    crate::schema::workers::nix_daemon_memory_room_mib,
                    crate::schema::jobs::id.nullable(),
                    measured_since,
                    i32::from(crate::queries::job_resources::EXPECTED_SIZE_WINDOW),
                )
                .is_null(),
            )
    };
    let matching_fallback =
        available().filter(crate::schema::workers::fallback.is_not_null()).filter(
            crate::schema::jobs::avoid_worker_id
                .is_distinct_from(crate::schema::workers::id.nullable()),
        );
    let other_worker = available().filter(crate::schema::workers::id.ne(worker_id));
    let avoided_no_longer = || crate::schema::jobs::avoid_worker_until.le(connection.now().get());
    let rooted_runs_limit = |trigger_event, priority| {
        nix_rooted_runs_limit_sql(trigger_event, priority).into_sql::<diesel::sql_types::Integer>()
    };
    let eval_limit = diesel::dsl::case_when(
        crate::schema::runs::priority
            .eq(crate::types::ci::RunPriority::High)
            .and(crate::schema::runs::trigger_event.eq(crate::types::RunTriggerEvent::PullRequest)),
        rooted_runs_limit(
            crate::types::RunTriggerEvent::PullRequest,
            crate::types::ci::RunPriority::High,
        ),
    )
    .when(
        crate::schema::runs::priority.eq(crate::types::ci::RunPriority::High),
        rooted_runs_limit(crate::types::RunTriggerEvent::Push, crate::types::ci::RunPriority::High),
    )
    .when(
        crate::schema::runs::priority.eq(crate::types::ci::RunPriority::Normal),
        rooted_runs_limit(
            crate::types::RunTriggerEvent::PullRequest,
            crate::types::ci::RunPriority::Normal,
        ),
    )
    .otherwise(rooted_runs_limit(
        crate::types::RunTriggerEvent::PullRequest,
        crate::types::ci::RunPriority::Low,
    ));
    let cache_status = crate::schema::jobs::spec_json.retrieve_as_text("cache_status");
    let rebuild = crate::schema::jobs::spec_json.retrieve_as_text("rebuild");
    let cached_build_eligible = crate::schema::jobs::kind
        .eq(crate::types::JobKind::NixBuild)
        .and(crate::schema::jobs::require_build_slot.is_null())
        .and(cache_status.is_not_null())
        .and(cache_status.eq("local").or(cache_status.eq("cached")))
        .and(rebuild.is_null().or(rebuild.ne("true")));
    let build_slot_ci =
        crate::schema::jobs::kind.eq(crate::types::JobKind::Step).or(crate::schema::jobs::kind
            .eq(crate::types::JobKind::NixBuild)
            .and(
                crate::schema::jobs::require_build_slot
                    .is_not_null()
                    .or(cache_status.is_null())
                    .or(cache_status.ne("local").and(cache_status.ne("cached")))
                    .or(rebuild.eq("true")),
            ));
    let too_large_for_daemon =
        diesel::select(database_schema::sql_functions::jobs_too_large_for_nix_daemon(
            worker.nix_daemon_memory_room_mib.filter(|_| !deploys),
            None::<i64>,
            measured_since,
            i32::from(crate::queries::job_resources::EXPECTED_SIZE_WINDOW),
        ))
        .single_value();
    let ci = eligible()
        .filter(crate::schema::jobs::kind.eq_any(supported))
        .filter(
            crate::schema::jobs::kind.ne(crate::types::JobKind::NixEval).or(
                database_schema::sql_functions::worker_rooted_nix_runs(
                    (*worker_id).into_sql::<diesel::sql_types::BigInt>(),
                )
                .lt(eval_limit),
            ),
        )
        .filter(
            worker
                .fallback
                .is_some()
                .into_sql::<diesel::sql_types::Bool>()
                .or(crate::schema::jobs::lost_on_workers
                    .is_null()
                    .and(crate::schema::jobs::avoid_worker_id.is_null().or(avoided_no_longer())))
                .or(diesel::dsl::not(diesel::dsl::exists(matching_fallback))),
        )
        .filter(
            crate::schema::jobs::avoid_worker_id
                .is_distinct_from(Some(worker_id))
                .or(avoided_no_longer())
                .or(diesel::dsl::not(diesel::dsl::exists(other_worker))),
        )
        .filter(
            database_schema::sql_functions::position_in_bigints(
                too_large_for_daemon,
                crate::schema::jobs::id,
            )
            .is_null(),
        );
    let least_work_left_first = |reserved: Option<crate::types::JobId>| {
        let runs_by_work_left = diesel::select(database_schema::sql_functions::runs_by_work_left(
            measured_since,
            i32::from(crate::queries::job_resources::EXPECTED_SIZE_WINDOW),
            i32::from(AVERAGE_DURATION_WINDOW),
        ))
        .single_value();
        let run_position = database_schema::sql_functions::position_in_bigints(
            runs_by_work_left,
            crate::schema::runs::id,
        );
        (
            shadow().asc(),
            priority().asc(),
            aged().desc(),
            crate::schema::jobs::id.nullable().eq(reserved).desc(),
            diesel::dsl::case_when(diesel::dsl::not(aged()), run_position).asc(),
            crate::schema::jobs::created_at.asc(),
            crate::schema::jobs::id.asc(),
        )
    };
    let oldest_first = (
        shadow().asc(),
        priority().asc(),
        crate::schema::jobs::created_at.asc(),
        crate::schema::jobs::id.asc(),
    );
    let rows = match queue {
        LeaseQueue::AnyCi => {
            let ci = ci.order(least_work_left_first(None));
            match lock {
                CandidateLock::ForUpdateSkipLocked => {
                    ci.select(EligibleJob::as_select())
                        .for_update()
                        .skip_locked()
                        .load_up_to(connection, limit)
                        .await?
                },
                CandidateLock::Unlocked => {
                    ci.select(EligibleJob::as_select()).load_up_to(connection, limit).await?
                },
            }
        },
        LeaseQueue::BuildOnly { reserved } => {
            let builds = ci.filter(build_slot_ci).order(least_work_left_first(reserved));
            match lock {
                CandidateLock::ForUpdateSkipLocked => {
                    builds
                        .select(EligibleJob::as_select())
                        .for_update()
                        .skip_locked()
                        .load_up_to(connection, limit)
                        .await?
                },
                CandidateLock::Unlocked => {
                    builds.select(EligibleJob::as_select()).load_up_to(connection, limit).await?
                },
            }
        },
        LeaseQueue::NixEval => {
            assert!(worker.cap_nix_eval_jobs);
            assert_eq!(lock, CandidateLock::Unlocked);
            ci.filter(crate::schema::jobs::kind.eq(crate::types::JobKind::NixEval))
                .order(least_work_left_first(None))
                .select(EligibleJob::as_select())
                .load_up_to(connection, limit)
                .await?
        },
        LeaseQueue::CachedBuild => {
            assert!(worker.cap_nix);
            assert_eq!(lock, CandidateLock::Unlocked);
            ci.filter(cached_build_eligible)
                .order(least_work_left_first(None))
                .select(EligibleJob::as_select())
                .load_up_to(connection, limit)
                .await?
        },
        LeaseQueue::Batch { yield_to_ready_ci, include_dedicated_lanes } => {
            assert_eq!(worker.cap_fuzz, Some(true));
            let min_budget_window = fuzz_lease_grace_period().as_duration()
                + time::Duration::seconds(i64::from(FUZZ_LEASE_OVERHEAD_SECONDS) + 1);
            let min_slot_end = connection.now().get() + min_budget_window;
            let expired_fuzz_slot = crate::schema::slots::table
                .filter(crate::schema::slots::run_id.eq(crate::schema::runs::id.nullable()))
                .filter(crate::schema::slots::status.eq(crate::types::SlotStatus::Active))
                .filter(crate::schema::slots::kind.eq(crate::types::BatchKind::Fuzz))
                .filter(crate::schema::slots::ends_at.lt(min_slot_end));
            let slot_worker =
                database_schema::sql_functions::slot_worker_name(crate::schema::jobs::run_id);
            let idle_worker = crate::schema::jobs::spec_json
                .retrieve_as_text(crate::queries::schedules::IDLE_SPEC_CAPACITY_UNIT_KEY);
            let batch = eligible()
                .filter(crate::schema::jobs::kind.eq_any(crate::types::JobKind::BATCH))
                .filter(slot_worker.is_null().or(slot_worker.eq(worker.name.as_str())))
                .filter(idle_worker.is_null().or(idle_worker.eq(worker.name.as_str())))
                .filter(diesel::dsl::not(diesel::dsl::exists(expired_fuzz_slot)));
            assert_eq!(lock, CandidateLock::Unlocked);
            if yield_to_ready_ci {
                let ready_ci = if include_dedicated_lanes {
                    ci.select(crate::schema::jobs::id).into_boxed::<diesel::pg::Pg>()
                } else {
                    ci.filter(build_slot_ci)
                        .select(crate::schema::jobs::id)
                        .into_boxed::<diesel::pg::Pg>()
                };
                batch
                    .filter(diesel::dsl::not(diesel::dsl::exists(ready_ci)))
                    .order(oldest_first)
                    .select(EligibleJob::as_select())
                    .load_up_to(connection, limit)
                    .await?
            } else {
                batch
                    .order(oldest_first)
                    .select(EligibleJob::as_select())
                    .load_up_to(connection, limit)
                    .await?
            }
        },
    };
    assert!(rows.len() <= usize::from(limit.get()));
    Ok(rows)
}

async fn matrix_capacity_available_locked(
    connection: &mut crate::WriteConnection<'_>,
    candidate: &EligibleJob,
) -> Result<bool, crate::Error> {
    let (Some(group), Some(max_parallel)) =
        (&candidate.matrix_group, candidate.matrix_max_parallel)
    else {
        return Ok(true);
    };
    let active_states = [
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    let active_siblings: i64 = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(candidate.run.id))
        .filter(crate::schema::jobs::matrix_group.eq(Some(group)))
        .filter(crate::schema::jobs::state.eq_any(active_states))
        .count()
        .load_one(connection)
        .await?;
    Ok(active_siblings < i64::from(*max_parallel))
}

async fn lock_candidate(
    connection: &mut crate::WriteConnection<'_>,
    candidate: &EligibleJob,
) -> Result<Option<EligibleJob>, crate::Error> {
    let Some(locked) = crate::schema::runs::table
        .inner_join(
            crate::schema::jobs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::jobs::id.eq(candidate.id))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
        .filter(crate::schema::jobs::lease_id.eq(candidate.lease_id))
        .filter(crate::schema::jobs::attempt.eq(candidate.attempt))
        .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
        .select(EligibleJob::as_select())
        .for_update()
        .skip_locked()
        .load_at_most_one(connection)
        .await?
    else {
        return Ok(None);
    };
    if !matrix_capacity_available_locked(connection, &locked).await? {
        return Ok(None);
    }
    Ok(Some(locked))
}

async fn record_budget_reservation(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    current: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
    next: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
) -> Result<(), crate::Error> {
    assert!(
        next.is_none_or(|reservation| {
            *reservation.skips <= crate::queries::ci_workers::WORKER_BUDGET_RESERVATION_AFTER_SKIPS
        }),
        "budget reservation skip count exceeded maximum"
    );
    if current == next {
        return Ok(());
    }
    let (job_id, skips) = next
        .map_or((None, None), |reservation| (Some(reservation.job_id), Some(reservation.skips)));
    diesel::update(crate::schema::workers::table.find(worker_id))
        .set((
            crate::schema::workers::budget_reserved_job_id.eq(job_id),
            crate::schema::workers::budget_reserved_skips.eq(skips),
        ))
        .returning(crate::schema::workers::id)
        .get_one::<crate::types::WorkerId>(connection)
        .await?;
    Ok(())
}

async fn record_lease_promotion(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    worker: &WorkerLeaseEligibilityRow,
    lane: crate::types::JobLeaseLane,
    promoted: Option<crate::types::Tautology>,
) -> Result<(), crate::Error> {
    let (ci, eval, cached, batch) = match lane {
        crate::types::JobLeaseLane::Build => (
            promoted,
            worker.last_eval_lease_promoted,
            worker.last_cached_lease_promoted,
            worker.last_batch_lease_promoted,
        ),
        crate::types::JobLeaseLane::NixEval => (
            worker.last_ci_lease_promoted,
            promoted,
            worker.last_cached_lease_promoted,
            worker.last_batch_lease_promoted,
        ),
        crate::types::JobLeaseLane::CachedBuild => (
            worker.last_ci_lease_promoted,
            worker.last_eval_lease_promoted,
            promoted,
            worker.last_batch_lease_promoted,
        ),
        crate::types::JobLeaseLane::Batch => (
            worker.last_ci_lease_promoted,
            worker.last_eval_lease_promoted,
            worker.last_cached_lease_promoted,
            promoted,
        ),
    };
    if (ci, eval, cached, batch)
        == (
            worker.last_ci_lease_promoted,
            worker.last_eval_lease_promoted,
            worker.last_cached_lease_promoted,
            worker.last_batch_lease_promoted,
        )
    {
        return Ok(());
    }
    diesel::update(crate::schema::workers::table.find(worker_id))
        .set((
            crate::schema::workers::last_ci_lease_promoted.eq(ci),
            crate::schema::workers::last_eval_lease_promoted.eq(eval),
            crate::schema::workers::last_cached_lease_promoted.eq(cached),
            crate::schema::workers::last_batch_lease_promoted.eq(batch),
        ))
        .returning(crate::schema::workers::id)
        .get_one::<crate::types::WorkerId>(connection)
        .await?;
    Ok(())
}

#[cfg(feature = "testing")]
pub async fn lease_next_job(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_ttl: LeaseTtl,
) -> Result<LeaseJobOutcome, crate::Error> {
    lease_next_job_in_lane(connection, worker_id, lease_ttl, LeaseRequestLane::Any).await
}

#[cfg(feature = "testing")]
pub async fn lease_next_job_in_lane(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_ttl: LeaseTtl,
    lane: LeaseRequestLane,
) -> Result<LeaseJobOutcome, crate::Error> {
    let (outcome, _) = lease_with_replacements(connection, worker_id, lease_ttl, lane).await?;
    Ok(outcome)
}

pub struct ReplacedStep {
    pub run: RunRecord,
    pub job_id: crate::types::JobId,
    pub cascaded: Vec<TerminatedJobRef>,
}

async fn start_pending_run(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
) -> Result<RunRow, crate::Error> {
    assert_eq!(run_row.state, crate::types::RunState::Pending);
    let now = connection.now();
    let next_version = next_run_version(run_row.version)?;
    diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_row.id))
            .filter(crate::schema::runs::version.eq(run_row.version))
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
    .await
}

async fn skip_replaced_step(
    connection: &mut crate::WriteConnection<'_>,
    mut candidate: EligibleJob,
    replacement: crate::types::RunId,
) -> Result<ReplacedStep, crate::Error> {
    let now = connection.now();
    assert_ne!(candidate.run.id, replacement);
    assert_eq!(candidate.kind, crate::types::JobKind::Step);
    if candidate.run.state == crate::types::RunState::Pending {
        candidate.run = start_pending_run(connection, &candidate.run).await?;
    }
    diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(candidate.id))
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued)),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
        crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::condition_skipped.eq(Some(crate::types::Tautology)),
        crate::schema::jobs::replaced_by_run_id.eq(Some(replacement)),
        crate::schema::jobs::finished_at.eq(Some(now.get())),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .execute_exact(connection, 1)
    .await?;
    let (run, cascaded) =
        reconcile_run_state_locked(connection, candidate.run, None, AnnotationsChange::Unchanged)
            .await?;
    Ok(ReplacedStep { run, job_id: candidate.id, cascaded })
}

pub const REPLACEMENTS_PER_LEASE_MAX: usize = 16;

pub async fn lease_with_replacements(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_ttl: LeaseTtl,
    lane: LeaseRequestLane,
) -> Result<(LeaseJobOutcome, Vec<ReplacedStep>), crate::Error> {
    let mut replaced = Vec::new();
    let outcome = lease_job_inner(connection, worker_id, lease_ttl, lane, &mut replaced).await?;
    assert!(replaced.len() <= REPLACEMENTS_PER_LEASE_MAX);
    Ok((outcome, replaced))
}

struct ChosenLease {
    candidate: EligibleJob,
    ceiling: crate::types::ci::RunPriority,
    assigned_lane: crate::types::JobLeaseLane,
    share: LeaseShare,
    reserved_cores: Option<crate::types::PositiveInteger>,
    placement: crate::types::NonEmptyText,
}

#[derive(Clone, Copy)]
enum LeaseShare {
    Slot,
    DaemonMemory(LeasedSize),
    Budget(LeasedFootprint),
}

impl LeaseShare {
    const fn size(self) -> Option<LeasedSize> {
        match self {
            Self::Slot => None,
            Self::DaemonMemory(size) => Some(size),
            Self::Budget(footprint) => Some(LeasedSize {
                memory_mib: footprint.expected_memory_mib,
                cores_millicores: footprint.expected_cores_millicores,
            }),
        }
    }

    const fn budget_footprint(self) -> Option<LeasedFootprint> {
        match self {
            Self::Slot | Self::DaemonMemory(_) => None,
            Self::Budget(footprint) => Some(footprint),
        }
    }
}

#[derive(Clone, Copy)]
struct LeasedSize {
    memory_mib: crate::types::PositiveInteger,
    cores_millicores: crate::types::PositiveInteger,
}

impl LeasedSize {
    fn of(size: scheduler::PlacementHeadroom) -> Self {
        let memory_mib = i32::try_from(size.memory_mib)
            .ok()
            .and_then(|memory| crate::types::PositiveInteger::try_from(memory).ok())
            .unwrap_or_else(|| unreachable!("an expected size is within the measured maximums"));
        Self { memory_mib, cores_millicores: stored_cores(size) }
    }
}

enum LanePlacement {
    Chosen(Box<ChosenLease>),
    WaitsForCores,
    WaitsForDaemonMemory,
    NothingEligible,
}

impl LanePlacement {
    fn chosen_or_at_capacity(self) -> (Option<ChosenLease>, bool) {
        match self {
            Self::Chosen(chosen) => (Some(*chosen), false),
            Self::NothingEligible => (None, false),
            Self::WaitsForCores | Self::WaitsForDaemonMemory => (None, true),
        }
    }
}

struct BudgetModeContext {
    budget: crate::queries::ci_workers::WorkerBudget,
    live_cores: u32,
    live_mem: u32,
    headroom_reported_at: time::OffsetDateTime,
    current_reservation: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
    max_jobs_cap: usize,
}

struct BatchRoom {
    budget: crate::queries::ci_workers::WorkerBudget,
    free: scheduler::PlacementHeadroom,
    has_free_job: bool,
}

impl BatchRoom {
    fn footprint(&self, size: scheduler::PlacementHeadroom) -> Option<LeasedFootprint> {
        if !self.has_free_job || !self.free.fits(size) {
            return None;
        }
        let leased = LeasedSize::of(size);
        Some(LeasedFootprint {
            expected_memory_mib: leased.memory_mib,
            expected_cores_millicores: leased.cores_millicores,
            assigned_cores: self.budget.assigned_build_cores(size.cores_millicores),
        })
    }
}

struct BuildLaneOutcome {
    chosen: Option<ChosenLease>,
    ci_at_capacity: bool,
    allow_batch: bool,
    batch_yield_to_ready_ci: bool,
}

pub(super) fn is_hard_reservation(
    reservation: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
) -> bool {
    reservation.is_some_and(|res| {
        *res.skips >= crate::queries::ci_workers::WORKER_BUDGET_RESERVATION_AFTER_SKIPS
    })
}

fn is_promoted_by_aging(candidate: &EligibleJob, aged_cutoff: time::OffsetDateTime) -> bool {
    candidate.queued_at < aged_cutoff
        && candidate.run.priority > crate::types::ci::RunPriority::High
}

fn build_budget_candidate(
    candidate: &EligibleJob,
    budget: crate::queries::ci_workers::WorkerBudget,
    max_concurrency: crate::types::ci::MaxConcurrency,
    aged_cutoff: time::OffsetDateTime,
    sizes: &crate::queries::placement::JobSizes,
) -> BudgetCandidate {
    let size = sizes.on_budget(&candidate.placement, budget, max_concurrency);
    BudgetCandidate {
        id: candidate.id,
        expected_memory_mib: size.memory_mib,
        expected_cores_millicores: size.cores_millicores,
        promoted_by_aging: is_promoted_by_aging(candidate, aged_cutoff),
    }
}

fn keep_offered_reservation(
    round: &crate::queries::placement::Round,
    current: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
    next: Option<crate::queries::ci_workers::WorkerBudgetReservation>,
) -> Option<crate::queries::ci_workers::WorkerBudgetReservation> {
    current.filter(|reservation| round.was_offered(reservation.job_id)).or(next)
}

async fn place_in_lane(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    worker: &WorkerLeaseEligibilityRow,
    active: &[ActiveJobRow],
    queue: LeaseQueue,
    ceiling: crate::types::ci::RunPriority,
    assigned_lane: crate::types::JobLeaseLane,
) -> Result<LanePlacement, crate::Error> {
    assert!(!worker.labels.reserve_for_deploys());
    let candidates = find_eligible_jobs(
        connection,
        worker_id,
        worker,
        queue,
        ceiling,
        BUDGET_CANDIDATE_SCAN_MAX_NZ,
        CandidateLock::Unlocked,
    )
    .await?;
    if candidates.is_empty() {
        return Ok(LanePlacement::NothingEligible);
    }
    let lane = match queue {
        LeaseQueue::AnyCi => crate::queries::placement::RequestLane::ByKind,
        LeaseQueue::BuildOnly { .. } | LeaseQueue::NixEval | LeaseQueue::CachedBuild => {
            crate::queries::placement::RequestLane::Only(assigned_lane)
        },
        LeaseQueue::Batch { .. } => unreachable!("batch jobs are not placed by headroom"),
    };
    let jobs: Vec<_> = candidates.iter().map(|candidate| &candidate.placement).collect();
    let mut round = crate::queries::placement::Round::load(
        connection,
        worker_id,
        active,
        lane,
        crate::queries::placement::AskedBy::FixedSlots,
        &jobs,
    )
    .await?;
    let mut placed = LanePlacement::NothingEligible;
    for candidate in candidates {
        let head = crate::queries::placement::QueuePosition::Head;
        match round.judge(&candidate.placement, candidate.queued_at, head) {
            crate::queries::placement::Verdict::Offer
            | crate::queries::placement::Verdict::NeverFits => {},
            crate::queries::placement::Verdict::NoRoom => {
                assert_eq!(assigned_lane, crate::types::JobLeaseLane::Build);
                placed = if round.asker_lacks_cores(&candidate.placement) {
                    LanePlacement::WaitsForCores
                } else {
                    LanePlacement::WaitsForDaemonMemory
                };
                break;
            },
            crate::queries::placement::Verdict::Take(placement) => {
                let share =
                    round.daemon_share(&candidate.placement).map_or(LeaseShare::Slot, |size| {
                        LeaseShare::DaemonMemory(LeasedSize::of(size))
                    });
                if let Some(candidate) = lock_candidate(connection, &candidate).await? {
                    let counts_against_cores = match queue {
                        LeaseQueue::BuildOnly { .. } => true,
                        LeaseQueue::NixEval => worker.budget_leasing_enabled.is_none(),
                        LeaseQueue::AnyCi | LeaseQueue::CachedBuild | LeaseQueue::Batch { .. } => {
                            false
                        },
                    };
                    let reserved_cores = counts_against_cores
                        .then(|| stored_cores(round.asker_size(&candidate.placement)));
                    placed = LanePlacement::Chosen(Box::new(ChosenLease {
                        candidate,
                        ceiling,
                        assigned_lane,
                        share,
                        reserved_cores,
                        placement,
                    }));
                    break;
                }
            },
        }
    }
    round.record_offers(connection).await?;
    Ok(placed)
}

fn stored_cores(size: scheduler::PlacementHeadroom) -> crate::types::PositiveInteger {
    let max = crate::queries::ci_workers::WORKER_BUDGET_CORES_MILLICORES_MAX;
    i32::try_from(size.cores_millicores)
        .ok()
        .filter(|cores| *cores <= max)
        .and_then(|cores| crate::types::PositiveInteger::try_from(cores).ok())
        .unwrap_or_else(|| unreachable!("the size of a job is within the budget maximums"))
}

async fn lease_budget_build_candidate(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    worker: &WorkerLeaseEligibilityRow,
    active: &[ActiveJobRow],
    active_ci_leases: usize,
    ctx: BudgetModeContext,
    now: time::OffsetDateTime,
) -> Result<BuildLaneOutcome, crate::Error> {
    if ctx.live_mem < ctx.budget.memory_floor_mib_u32() {
        return Ok(BuildLaneOutcome {
            chosen: None,
            ci_at_capacity: true,
            allow_batch: false,
            batch_yield_to_ready_ci: false,
        });
    }
    if active_ci_leases >= ctx.max_jobs_cap {
        return Ok(BuildLaneOutcome {
            chosen: None,
            ci_at_capacity: true,
            allow_batch: true,
            batch_yield_to_ready_ci: is_hard_reservation(ctx.current_reservation),
        });
    }
    let ceiling = aging_ceiling(
        worker.last_ci_lease_promoted.is_some(),
        active,
        crate::types::JobLeaseLane::Build,
    );
    let mut candidates = find_eligible_jobs(
        connection,
        worker_id,
        worker,
        LeaseQueue::BuildOnly { reserved: ctx.current_reservation.map(|kept| kept.job_id) },
        ceiling,
        BUDGET_CANDIDATE_SCAN_MAX_NZ,
        CandidateLock::Unlocked,
    )
    .await?;
    if candidates.is_empty() {
        record_budget_reservation(connection, worker_id, ctx.current_reservation, None).await?;
        return Ok(BuildLaneOutcome {
            chosen: None,
            ci_at_capacity: false,
            allow_batch: true,
            batch_yield_to_ready_ci: true,
        });
    }
    let default_mem = ctx.budget.default_slot_memory_mib(worker.max_concurrency);
    let default_cores = ctx.budget.default_slot_cores_millicores(worker.max_concurrency);
    let active_builds: Vec<ActiveBuildFootprint> = active
        .iter()
        .filter(|row| row.counts_against_budget(worker.owner_budget.is_some()))
        .map(|row| row.footprint(default_mem, default_cores, ctx.headroom_reported_at))
        .collect();
    let aged_cutoff = now - LEASE_AGING_AFTER;
    let jobs: Vec<_> = candidates.iter().map(|candidate| &candidate.placement).collect();
    let mut round = crate::queries::placement::Round::load(
        connection,
        worker_id,
        active,
        crate::queries::placement::RequestLane::Only(crate::types::JobLeaseLane::Build),
        crate::queries::placement::AskedBy::Budget,
        &jobs,
    )
    .await?;
    let mut judged: usize = 0;
    let mut placements: std::collections::BTreeMap<
        crate::types::JobId,
        crate::types::NonEmptyText,
    > = std::collections::BTreeMap::new();
    for _attempt in 0..BUDGET_CLAIM_RETRIES_MAX {
        while let Some(candidate) = candidates.get(judged) {
            let position = crate::queries::placement::QueuePosition::at(judged);
            let is_head = position == crate::queries::placement::QueuePosition::Head;
            match round.judge(&candidate.placement, candidate.queued_at, position) {
                crate::queries::placement::Verdict::Offer
                | crate::queries::placement::Verdict::NeverFits => {
                    candidates.remove(judged);
                },
                crate::queries::placement::Verdict::Take(placement) => {
                    placements.insert(candidate.id, placement);
                    let can_start = is_head || !is_promoted_by_aging(candidate, aged_cutoff);
                    judged += 1;
                    if can_start {
                        break;
                    }
                },
                crate::queries::placement::Verdict::NoRoom => {
                    let is_reserved = is_hard_reservation(ctx.current_reservation)
                        && ctx.current_reservation.is_some_and(|res| res.job_id == candidate.id);
                    judged += 1;
                    if is_head && is_reserved {
                        break;
                    }
                },
            }
        }
        round.record_offers(connection).await?;
        if candidates.is_empty() {
            let next = keep_offered_reservation(&round, ctx.current_reservation, None);
            record_budget_reservation(connection, worker_id, ctx.current_reservation, next).await?;
            return Ok(BuildLaneOutcome {
                chosen: None,
                ci_at_capacity: false,
                allow_batch: true,
                batch_yield_to_ready_ci: true,
            });
        }
        let head_meta = build_budget_candidate(
            &candidates[0],
            ctx.budget,
            worker.max_concurrency,
            aged_cutoff,
            &round.sizes,
        );
        let head_only_probe: Vec<BudgetCandidate> = std::iter::once(head_meta)
            .chain(candidates[1..].iter().map(|c| BudgetCandidate {
                id: c.id,
                expected_memory_mib: default_mem,
                expected_cores_millicores: default_cores,
                promoted_by_aging: true,
            }))
            .collect();
        let head_decision = select_budget_candidate(
            ctx.budget,
            ctx.live_cores,
            ctx.live_mem,
            &active_builds,
            ctx.max_jobs_cap,
            ctx.current_reservation,
            &head_only_probe,
        );
        let (decision, budget_candidates) = match head_decision {
            BudgetLeaseDecision::Lease { .. } | BudgetLeaseDecision::NoCandidates => {
                (head_decision, head_only_probe)
            },
            BudgetLeaseDecision::AtCapacity { .. } => {
                let head_hard_reserved = ctx
                    .current_reservation
                    .is_some_and(|r| r.job_id == head_meta.id && is_hard_reservation(Some(r)));
                if head_hard_reserved || candidates.len() == 1 {
                    (head_decision, head_only_probe)
                } else if candidates[1..].iter().any(|c| !is_promoted_by_aging(c, aged_cutoff)) {
                    let full_candidates: Vec<BudgetCandidate> = candidates
                        .iter()
                        .map(|c| {
                            build_budget_candidate(
                                c,
                                ctx.budget,
                                worker.max_concurrency,
                                aged_cutoff,
                                &round.sizes,
                            )
                        })
                        .collect();
                    let full_decision = select_budget_candidate(
                        ctx.budget,
                        ctx.live_cores,
                        ctx.live_mem,
                        &active_builds,
                        ctx.max_jobs_cap,
                        ctx.current_reservation,
                        &full_candidates,
                    );
                    (full_decision, full_candidates)
                } else {
                    (head_decision, head_only_probe)
                }
            },
        };
        match decision {
            BudgetLeaseDecision::NoCandidates => {
                record_budget_reservation(connection, worker_id, ctx.current_reservation, None)
                    .await?;
                return Ok(BuildLaneOutcome {
                    chosen: None,
                    ci_at_capacity: false,
                    allow_batch: true,
                    batch_yield_to_ready_ci: true,
                });
            },
            BudgetLeaseDecision::AtCapacity { next_reservation } => {
                let next_reservation =
                    keep_offered_reservation(&round, ctx.current_reservation, next_reservation);
                record_budget_reservation(
                    connection,
                    worker_id,
                    ctx.current_reservation,
                    next_reservation,
                )
                .await?;
                return Ok(BuildLaneOutcome {
                    chosen: None,
                    ci_at_capacity: true,
                    allow_batch: true,
                    batch_yield_to_ready_ci: is_hard_reservation(next_reservation),
                });
            },
            BudgetLeaseDecision::Lease { index, next_reservation } => {
                assert!(index < judged, "a budget lease must have been judged against its peers");
                let Some(candidate) = lock_candidate(connection, &candidates[index]).await? else {
                    candidates.remove(index);
                    judged -= 1;
                    continue;
                };
                let placement = placements.remove(&candidate.id).unwrap_or_else(|| {
                    unreachable!("the budget and the placement round agree on what has room")
                });
                let next_reservation =
                    keep_offered_reservation(&round, ctx.current_reservation, next_reservation);
                record_budget_reservation(
                    connection,
                    worker_id,
                    ctx.current_reservation,
                    next_reservation,
                )
                .await?;
                let picked = budget_candidates[index];
                let max_mem =
                    u32::try_from(crate::queries::ci_workers::WORKER_BUDGET_MEMORY_MIB_MAX)
                        .unwrap_or_else(|_| unreachable!("budget memory max fits u32"));
                let max_cores =
                    u32::try_from(crate::queries::ci_workers::WORKER_BUDGET_CORES_MILLICORES_MAX)
                        .unwrap_or_else(|_| unreachable!("budget cores max fits u32"));
                assert!(picked.expected_memory_mib <= max_mem);
                assert!(picked.expected_cores_millicores <= max_cores);
                let stored_mem = i32::try_from(picked.expected_memory_mib)
                    .unwrap_or_else(|_| unreachable!("checked <= max_mem"));
                let stored_cores = i32::try_from(picked.expected_cores_millicores)
                    .unwrap_or_else(|_| unreachable!("checked <= max_cores"));
                let mem_pos = crate::types::PositiveInteger::try_from(stored_mem)
                    .unwrap_or_else(|_| unreachable!("expected memory is positive"));
                let cores_pos = crate::types::PositiveInteger::try_from(stored_cores)
                    .unwrap_or_else(|_| unreachable!("expected cores is positive"));
                let assigned_cores =
                    ctx.budget.assigned_build_cores(picked.expected_cores_millicores);
                return Ok(BuildLaneOutcome {
                    chosen: Some(ChosenLease {
                        candidate,
                        ceiling,
                        assigned_lane: crate::types::JobLeaseLane::Build,
                        share: LeaseShare::Budget(LeasedFootprint {
                            expected_memory_mib: mem_pos,
                            expected_cores_millicores: cores_pos,
                            assigned_cores,
                        }),
                        reserved_cores: Some(cores_pos),
                        placement,
                    }),
                    ci_at_capacity: false,
                    allow_batch: true,
                    batch_yield_to_ready_ci: false,
                });
            },
        }
    }
    Ok(BuildLaneOutcome {
        chosen: None,
        ci_at_capacity: false,
        allow_batch: true,
        batch_yield_to_ready_ci: true,
    })
}

async fn lease_job_inner(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_ttl: LeaseTtl,
    lane: LeaseRequestLane,
    replaced: &mut Vec<ReplacedStep>,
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
    let active = load_active_jobs(connection, &[worker_id], ACTIVE_JOBS_PER_WORKER_MAX).await?;

    let (chosen, at_capacity) = match lane {
        LeaseRequestLane::NixEval => {
            if !worker.cap_nix_eval_jobs || worker.labels.reserve_for_deploys() {
                return Ok(LeaseJobOutcome::NoEligibleJob);
            }
            let active_eval = active
                .iter()
                .filter(|row| row.effective_lane() == crate::types::JobLeaseLane::NixEval)
                .count();
            if active_eval >= NIX_EVAL_CONCURRENCY_MAX {
                return Ok(LeaseJobOutcome::AtCapacity);
            }
            let ceiling = aging_ceiling(
                worker.last_eval_lease_promoted.is_some(),
                &active,
                crate::types::JobLeaseLane::NixEval,
            );
            place_in_lane(
                connection,
                worker_id,
                &worker,
                &active,
                LeaseQueue::NixEval,
                ceiling,
                crate::types::JobLeaseLane::NixEval,
            )
            .await?
            .chosen_or_at_capacity()
        },
        LeaseRequestLane::CachedBuild => {
            if !worker.cap_nix || worker.labels.reserve_for_deploys() {
                return Ok(LeaseJobOutcome::NoEligibleJob);
            }
            let active_cached = active
                .iter()
                .filter(|row| row.effective_lane() == crate::types::JobLeaseLane::CachedBuild)
                .count();
            if active_cached >= NIX_CACHED_BUILD_CONCURRENCY_MAX {
                return Ok(LeaseJobOutcome::AtCapacity);
            }
            let ceiling = aging_ceiling(
                worker.last_cached_lease_promoted.is_some(),
                &active,
                crate::types::JobLeaseLane::CachedBuild,
            );
            place_in_lane(
                connection,
                worker_id,
                &worker,
                &active,
                LeaseQueue::CachedBuild,
                ceiling,
                crate::types::JobLeaseLane::CachedBuild,
            )
            .await?
            .chosen_or_at_capacity()
        },
        LeaseRequestLane::Any | LeaseRequestLane::Build => {
            let include_dedicated_lanes = lane == LeaseRequestLane::Any;
            let active_ci_leases = active
                .iter()
                .filter(|row| row.effective_lane() == crate::types::JobLeaseLane::Build)
                .count();
            let active_batch_leases = active
                .iter()
                .filter(|row| row.effective_lane() == crate::types::JobLeaseLane::Batch)
                .count();
            let max_ci = usize::try_from(worker.max_concurrency.get())
                .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"));
            let blocked_ci = if active_batch_leases > 0 {
                worker
                    .blocked_ci_slots
                    .map_or(0, |value| {
                        usize::try_from(*value)
                            .unwrap_or_else(|_| unreachable!("PositiveSmallint is positive"))
                    })
                    .min(max_ci.saturating_sub(1))
            } else {
                0
            };
            let ci_limit = max_ci.saturating_sub(blocked_ci).max(1);
            let has_batch_capacity =
                worker.cap_fuzz.unwrap_or(false) && active_batch_leases < BATCH_CONCURRENCY_MAX;
            let budget_mode = if lane == LeaseRequestLane::Build
                && worker.budget_leasing_enabled.is_some()
                && worker.supports_budget_leasing.is_some()
                && !worker.labels.reserve_for_deploys()
            {
                let budget = crate::queries::ci_workers::WorkerBudget::from_columns(
                    worker_id,
                    worker.budget_cores_millicores,
                    worker.budget_memory_mib,
                    worker.budget_max_jobs,
                    worker.budget_memory_floor_mib,
                )?
                .ok_or_else(|| {
                    crate::Error::Query(diesel::result::Error::DeserializationError(
                        format!(
                            "worker {} has budget_leasing_enabled without budget columns",
                            *worker_id
                        )
                        .into(),
                    ))
                })?;
                let max_age =
                    time::Duration::try_from(crate::queries::ci_workers::WORKER_HEADROOM_MAX_AGE)
                        .unwrap_or_else(|_| {
                            unreachable!("WORKER_HEADROOM_MAX_AGE fits in time::Duration")
                        });
                let fresh_headroom = worker
                    .headroom_reported_at
                    .filter(|&reported_at| {
                        (now.get() - reported_at).max(time::Duration::ZERO) <= max_age
                    })
                    .and_then(|reported_at| {
                        let cores = u32::try_from(*worker.headroom_cores_free_millicores?).ok()?;
                        let mem = u32::try_from(*worker.headroom_memory_available_mib?).ok()?;
                        Some((cores, mem, reported_at))
                    });
                match fresh_headroom {
                    Some((live_cores, live_mem, reported_at)) => {
                        let reservation =
                            crate::queries::ci_workers::WorkerBudgetReservation::from_columns(
                                worker_id,
                                worker.budget_reserved_job_id,
                                worker.budget_reserved_skips,
                            )?;
                        Some((budget, live_cores, live_mem, reported_at, reservation))
                    },
                    None => None,
                }
            } else {
                None
            };

            let has_owner_budget = worker.owner_budget.is_some();
            let nix_daemon_memory = crate::queries::ci_workers::NixDaemonMemory::from_columns(
                worker_id,
                worker.nix_daemon_memory_limit_mib,
                worker.nix_daemon_memory_room_mib,
            )?;
            let batch_room = budget_mode.map(|(budget, live_cores, live_mem, reported_at, _)| {
                let footprints: Vec<ActiveBuildFootprint> = active
                    .iter()
                    .filter(|row| row.counts_against_budget(has_owner_budget))
                    .map(|row| {
                        row.footprint(
                            budget.default_slot_memory_mib(worker.max_concurrency),
                            budget.default_slot_cores_millicores(worker.max_concurrency),
                            reported_at,
                        )
                    })
                    .collect();
                let live = scheduler::PlacementHeadroom {
                    memory_mib: live_mem,
                    cores_millicores: live_cores,
                };
                BatchRoom {
                    budget,
                    free: budget_free(budget, live, &footprints),
                    has_free_job: footprints.len() < usize::from(budget.max_jobs_u16()),
                }
            });
            let budgeted_leases =
                active.iter().filter(|row| row.counts_against_budget(has_owner_budget)).count();

            let build_outcome = if let Some((
                budget,
                live_cores,
                live_mem,
                headroom_reported_at,
                current_reservation,
            )) = budget_mode
            {
                let max_jobs_cap = if blocked_ci > 0 {
                    usize::from(budget.max_jobs_u16()).min(ci_limit)
                } else {
                    usize::from(budget.max_jobs_u16())
                };
                lease_budget_build_candidate(
                    connection,
                    worker_id,
                    &worker,
                    &active,
                    budgeted_leases,
                    BudgetModeContext {
                        budget: budget.within_nix_daemon(nix_daemon_memory),
                        live_cores,
                        live_mem,
                        headroom_reported_at,
                        current_reservation,
                        max_jobs_cap,
                    },
                    now.get(),
                )
                .await?
            } else {
                let has_ci_capacity = active_ci_leases < ci_limit;
                let ceiling = aging_ceiling(
                    worker.last_ci_lease_promoted.is_some(),
                    &active,
                    crate::types::JobLeaseLane::Build,
                );
                let ci_queue = if include_dedicated_lanes {
                    LeaseQueue::AnyCi
                } else {
                    LeaseQueue::BuildOnly { reserved: None }
                };
                let placed = if !has_ci_capacity {
                    LanePlacement::NothingEligible
                } else if worker.labels.reserve_for_deploys() {
                    let mut matrix_retries = 0usize;
                    let chosen = loop {
                        let Some(candidate) =
                            find_eligible_job(connection, worker_id, &worker, ci_queue, ceiling)
                                .await?
                        else {
                            break None;
                        };
                        if !matrix_capacity_available_locked(connection, &candidate).await? {
                            matrix_retries += 1;
                            if matrix_retries >= usize::from(RUN_JOBS_MAX) {
                                break None;
                            }
                            continue;
                        }
                        if candidate.run.trigger_event != crate::types::RunTriggerEvent::Push {
                            break Some(ChosenLease {
                                candidate,
                                ceiling,
                                assigned_lane: crate::types::JobLeaseLane::Build,
                                share: LeaseShare::Slot,
                                reserved_cores: None,
                                placement: crate::queries::placement::note(
                                    "deploy worker".to_owned(),
                                ),
                            });
                        }
                        let replacement: Option<crate::types::RunId> = crate::schema::jobs::table
                            .filter(crate::schema::jobs::id.eq(candidate.id))
                            .select(database_schema::sql_functions::ready_successor(
                                crate::schema::jobs::id,
                            ))
                            .load_one(connection)
                            .await?;
                        let Some(replacement) = replacement else {
                            break Some(ChosenLease {
                                candidate,
                                ceiling,
                                assigned_lane: crate::types::JobLeaseLane::Build,
                                share: LeaseShare::Slot,
                                reserved_cores: None,
                                placement: crate::queries::placement::note(
                                    "deploy worker".to_owned(),
                                ),
                            });
                        };
                        replaced
                            .push(skip_replaced_step(connection, candidate, replacement).await?);
                        if replaced.len() == REPLACEMENTS_PER_LEASE_MAX {
                            return Ok(LeaseJobOutcome::NoEligibleJob);
                        }
                    };
                    chosen.map_or(LanePlacement::NothingEligible, |chosen| {
                        LanePlacement::Chosen(Box::new(chosen))
                    })
                } else {
                    place_in_lane(
                        connection,
                        worker_id,
                        &worker,
                        &active,
                        ci_queue,
                        ceiling,
                        crate::types::JobLeaseLane::Build,
                    )
                    .await?
                };
                let waits_for_memory = matches!(placed, LanePlacement::WaitsForDaemonMemory);
                let (chosen, waits_for_room) = placed.chosen_or_at_capacity();
                BuildLaneOutcome {
                    chosen,
                    ci_at_capacity: !has_ci_capacity || waits_for_room,
                    allow_batch: true,
                    batch_yield_to_ready_ci: has_ci_capacity && !waits_for_memory,
                }
            };
            let BuildLaneOutcome {
                mut chosen,
                ci_at_capacity,
                allow_batch,
                batch_yield_to_ready_ci,
            } = build_outcome;
            if let Some(daemon) = nix_daemon_memory
                && let Some(size) = chosen.as_ref().and_then(|chosen| chosen.share.size())
            {
                assert!(
                    u32::try_from(*size.memory_mib).is_ok_and(|size| size <= daemon.room_mib()),
                    "a build larger than the room of worker {}'s Nix daemon was chosen",
                    *worker_id,
                );
            }
            let may_take_batch = allow_batch && chosen.is_none() && has_batch_capacity;
            if may_take_batch && (batch_room.is_some() || !has_owner_budget) {
                let ceiling = aging_ceiling(
                    worker.last_batch_lease_promoted.is_some(),
                    &active,
                    crate::types::JobLeaseLane::Batch,
                );
                let candidates = find_eligible_jobs(
                    connection,
                    worker_id,
                    &worker,
                    LeaseQueue::Batch {
                        yield_to_ready_ci: batch_yield_to_ready_ci,
                        include_dedicated_lanes,
                    },
                    ceiling,
                    BUDGET_CANDIDATE_SCAN_MAX_NZ,
                    CandidateLock::Unlocked,
                )
                .await?;
                assert!(candidates.len() <= usize::from(BUDGET_CANDIDATE_SCAN_MAX));
                if !candidates.is_empty() {
                    let room = batch_room.filter(|_| has_owner_budget);
                    let lane_limit = worker.batch_lane();
                    let needs_spec = lane_limit.is_some()
                        || room.is_some()
                        || worker.budget_leasing_enabled.is_none();
                    let specs_by_id: std::collections::BTreeMap<
                        crate::types::JobId,
                        serde_json::Value,
                    > = if needs_spec {
                        let candidate_ids: Vec<crate::types::JobId> =
                            candidates.iter().map(|candidate| candidate.id).collect();
                        crate::schema::jobs::table
                            .filter(crate::schema::jobs::id.eq_any(&candidate_ids))
                            .select(JobIdSpecRow::as_select())
                            .load_up_to(connection, BUDGET_CANDIDATE_SCAN_MAX_NZ)
                            .await?
                            .into_iter()
                            .map(|row| (row.id, row.spec_json))
                            .collect()
                    } else {
                        std::collections::BTreeMap::new()
                    };
                    for candidate in candidates {
                        let spec = specs_by_id.get(&candidate.id);
                        if needs_spec && spec.is_none() {
                            continue;
                        }
                        if let (Some(lane), Some(spec)) = (lane_limit, spec)
                            && !BatchLaneRequest::from_spec(spec).fits(lane)
                        {
                            continue;
                        }
                        let size = if room.is_some() || worker.budget_leasing_enabled.is_none() {
                            spec.and_then(batch_spec_size)
                        } else {
                            None
                        };
                        let footprint = match room.as_ref() {
                            Some(room) => {
                                let Some(footprint) = size.and_then(|size| room.footprint(size))
                                else {
                                    continue;
                                };
                                Some(footprint)
                            },
                            None => None,
                        };
                        let Some(candidate) = lock_candidate(connection, &candidate).await? else {
                            continue;
                        };
                        if let Some(lane) = lane_limit {
                            let spec = specs_by_id
                                .get(&candidate.id)
                                .unwrap_or_else(|| unreachable!("needs_spec loaded candidate"));
                            assert!(BatchLaneRequest::from_spec(spec).fits(lane));
                        }
                        let why = if candidate.placement.slot_worker.is_some() {
                            "its slot names this worker"
                        } else if candidate.placement.idle_worker.is_some() {
                            "its idle window names this worker"
                        } else {
                            "first able batch worker"
                        };
                        chosen = Some(ChosenLease {
                            candidate,
                            ceiling,
                            assigned_lane: crate::types::JobLeaseLane::Batch,
                            share: footprint.map_or(LeaseShare::Slot, LeaseShare::Budget),
                            reserved_cores: size.map(stored_cores),
                            placement: crate::queries::placement::note(why.to_owned()),
                        });
                        break;
                    }
                }
            }
            (chosen, ci_at_capacity)
        },
    };

    let Some(ChosenLease { candidate, ceiling, assigned_lane, share, reserved_cores, placement }) =
        chosen
    else {
        if at_capacity {
            return Ok(LeaseJobOutcome::AtCapacity);
        }
        return Ok(LeaseJobOutcome::NoEligibleJob);
    };
    let leased_size = share.size();
    if let Some(footprint) = share.budget_footprint() {
        assert_eq!(reserved_cores, Some(footprint.expected_cores_millicores));
    }
    if assigned_lane == crate::types::JobLeaseLane::CachedBuild {
        assert_eq!(reserved_cores, None);
    }

    let run_row = candidate.run;
    assert!(crate::types::RunState::ACTIVE.contains(&run_row.state));
    let leased_spec = if candidate.kind == crate::types::JobKind::Fuzz {
        let active_slot: Option<ActiveFuzzSlotWindow> = crate::schema::slots::table
            .filter(crate::schema::slots::run_id.eq(Some(run_row.id)))
            .filter(crate::schema::slots::status.eq(crate::types::SlotStatus::Active))
            .filter(crate::schema::slots::kind.eq(crate::types::BatchKind::Fuzz))
            .select(ActiveFuzzSlotWindow::as_select())
            .load_at_most_one(connection)
            .await?;
        let JobSpecRow { mut spec_json, target_id } = crate::schema::jobs::table
            .find(candidate.id)
            .select(JobSpecRow::as_select())
            .load_one(connection)
            .await?;
        let Some(object) = spec_json.as_object_mut() else {
            unreachable!("jobs_spec_json_object guarantees spec_json is a JSON object");
        };
        let duration_seconds: Option<u32> = if let Some(slot) = active_slot {
            let remaining_raw: i64 = crate::schema::jobs::table
                .filter(crate::schema::jobs::run_id.eq(run_row.id))
                .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::Fuzz))
                .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
                .count()
                .load_one(connection)
                .await?;
            assert!(remaining_raw >= 1, "candidate job must be counted among queued fuzz jobs");
            let remaining_targets = u32::try_from(remaining_raw)
                .unwrap_or_else(|_| unreachable!("bounded JOBS_PER_RUN_MAX fits in u32"));
            let window = scheduler::TimeWindow::new(slot.starts_at, slot.ends_at)
                .unwrap_or_else(|error| unreachable!("stored slot window is valid: {error}"));
            let Some(budget) = scheduler::lease_fuzz_budget(
                window,
                now.get(),
                fuzz_lease_grace_period(),
                FUZZ_LEASE_OVERHEAD_SECONDS,
                remaining_targets,
            ) else {
                return Ok(LeaseJobOutcome::NoEligibleJob);
            };
            Some(budget.get())
        } else if let Some(target_id) = target_id
            && object.get("duration_seconds").is_none_or(serde_json::Value::is_null)
            && object.get("deadline_seconds").is_none_or(serde_json::Value::is_null)
        {
            let default_duration: crate::types::PositiveInteger = crate::schema::targets::table
                .find(target_id)
                .select(crate::schema::targets::default_duration_seconds)
                .load_one(connection)
                .await?;
            Some(
                u32::try_from(*default_duration)
                    .unwrap_or_else(|_| unreachable!("PositiveInteger is positive")),
            )
        } else {
            None
        };
        if let Some(seconds) = duration_seconds {
            assert!(seconds > 0);
            object.insert("duration_seconds".to_owned(), serde_json::json!(seconds));
            Some(spec_json)
        } else {
            None
        }
    } else {
        None
    };

    let queued_at = candidate.queued_at;
    let aged_lease_priority =
        (queued_at < now.get() - LEASE_AGING_AFTER).then_some(run_row.priority);
    let promoted = aged_lease_priority
        .is_some_and(|priority| priority > ceiling)
        .then_some(crate::types::Tautology);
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

    let update_target = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(candidate.id))
        .filter(crate::schema::jobs::lease_id.eq(candidate.lease_id))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued));
    let leased_row: Option<JobRow> = diesel::update(update_target)
        .set((
            crate::schema::jobs::state.eq(crate::types::JobState::Leased),
            crate::schema::jobs::attempt.eq(next_attempt),
            crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::worker_id.eq(Some(worker_id)),
            crate::schema::jobs::lease_lane.eq(Some(assigned_lane)),
            crate::schema::jobs::leased_expected_memory_mib
                .eq(leased_size.map(|size| size.memory_mib)),
            crate::schema::jobs::leased_expected_cores_millicores
                .eq(leased_size.map(|size| size.cores_millicores)),
            crate::schema::jobs::reserved_cores_millicores.eq(reserved_cores),
            crate::schema::jobs::placement.eq(Some(&placement)),
            crate::schema::jobs::offered_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::offered_to_worker_id.eq(None::<crate::types::WorkerId>),
            crate::schema::jobs::lease_id.eq(next_lease_stored),
            crate::schema::jobs::lease_expires_at.eq(Some(lease_expires_at)),
            crate::schema::jobs::aged_lease_priority.eq(aged_lease_priority),
            leased_spec.as_ref().map(|spec_json| crate::schema::jobs::spec_json.eq(spec_json)),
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
    assert_eq!(job.required_arch, worker.arch);
    assert!(worker.labels.contains_all(&job.required_labels));
    assert!(job.placement.is_some());
    assert_eq!(worker.labels.reserve_for_deploys(), job.is_deploy());
    assert!(assigned_lane.allows_kind(job.kind));
    if lane == LeaseRequestLane::NixEval {
        assert_eq!(assigned_lane, crate::types::JobLeaseLane::NixEval);
    }
    if lane == LeaseRequestLane::CachedBuild {
        assert_eq!(assigned_lane, crate::types::JobLeaseLane::CachedBuild);
    }
    if assigned_lane == crate::types::JobLeaseLane::Build {
        let neighbours: Vec<_> = active
            .iter()
            .filter(|row| row.effective_lane() == crate::types::JobLeaseLane::Build)
            .map(|row| row.id)
            .collect();
        if !neighbours.is_empty() {
            let still_active = crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq(crate::schema::job_daemon_leases::job_id))
                .filter(
                    crate::schema::jobs::lease_id.eq(crate::schema::job_daemon_leases::lease_id),
                )
                .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
                .filter(crate::schema::jobs::state.eq_any(LEASED_JOB_STATES));
            diesel::update(
                crate::schema::job_daemon_leases::table
                    .filter(crate::schema::job_daemon_leases::job_id.eq_any(&neighbours))
                    .filter(diesel::dsl::exists(still_active))
                    .filter(crate::schema::job_daemon_leases::killed_at.is_null())
                    .filter(crate::schema::job_daemon_leases::shared.eq(false)),
            )
            .set(crate::schema::job_daemon_leases::shared.eq(true))
            .execute_at_most(connection, neighbours.len())
            .await?;
        }
        if let Some(limit) = worker.nix_daemon_memory_limit_mib {
            diesel::insert_into(crate::schema::job_daemon_leases::table)
                .values((
                    crate::schema::job_daemon_leases::job_id.eq(job.id),
                    crate::schema::job_daemon_leases::lease_id.eq(next_lease_stored),
                    crate::schema::job_daemon_leases::project_id.eq(run_row.project_id),
                    crate::schema::job_daemon_leases::job_name.eq(&job.name),
                    crate::schema::job_daemon_leases::required_arch.eq(job.required_arch),
                    crate::schema::job_daemon_leases::worker_name.eq(&worker.name),
                    crate::schema::job_daemon_leases::limit_mib.eq(limit),
                    crate::schema::job_daemon_leases::shared.eq(!neighbours.is_empty()),
                ))
                .execute_exact(connection, 1)
                .await?;
        }
    }
    record_lease_promotion(connection, worker_id, &worker, assigned_lane, promoted).await?;
    let run_started = run_row.state == crate::types::RunState::Pending;
    let updated_run_row = if run_started {
        start_pending_run(connection, &run_row).await?
    } else {
        update_run_version_locked(connection, &run_row, AnnotationsChange::Unchanged).await?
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
        lease_lane: assigned_lane,
        lease_expires_at,
        budget_footprint: share.budget_footprint(),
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
    if matches!(current.state, crate::types::JobState::Cancelled | crate::types::JobState::Stopping)
        || (current.kind == crate::types::JobKind::Mutation
            && current.state == crate::types::JobState::Preempted
            && current.finished_at.is_some_and(|finished| {
                finished
                    .checked_add(crate::queries::runs::STOPPED_MUTATION_FLUSH_GRACE)
                    .is_some_and(|deadline| now.get() <= deadline)
            }))
    {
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
            crate::schema::jobs::table.filter(crate::schema::jobs::id.eq(current.id)),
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
        bump_run_version_locked(connection, &run_row, AnnotationsChange::Unchanged).await?;
        return Ok(RenewLeaseOutcome::Renewed {
            job: Box::new(job),
            lease_expires_at: next_expiry,
            started: Some(trigger_event),
        });
    }
    if !matches!(current.state, crate::types::JobState::Leased | crate::types::JobState::Running) {
        return Ok(RenewLeaseOutcome::StaleLease);
    }
    let updated: JobRow =
        diesel::update(crate::schema::jobs::table.filter(crate::schema::jobs::id.eq(current.id)))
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
    StaleLease,
    NotEvalJob,
    InvalidDag,
    DifferentJobs(JobDifference),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobDifference {
    pub job: crate::types::JobName,
    pub change: JobChange,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobChange {
    Added,
    Removed,
    Kind { before: crate::types::JobKind, now: crate::types::JobKind },
    DependencyAdded(crate::types::JobName),
    DependencyRemoved(crate::types::JobName),
    Arch { before: crate::types::WorkerArch, now: crate::types::WorkerArch },
    LabelAdded(crate::types::ci::Label),
    LabelRemoved(crate::types::ci::Label),
    Setting(String),
}

impl std::fmt::Display for JobDifference {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let job = self.job.as_str();
        match &self.change {
            JobChange::Added => write!(formatter, "`{job}` is new"),
            JobChange::Removed => write!(formatter, "`{job}` is missing"),
            JobChange::Kind { before, now } => {
                write!(formatter, "`{job}` is a {} and was a {}", now.as_str(), before.as_str())
            },
            JobChange::DependencyAdded(needed) => {
                write!(formatter, "`{job}` now depends on `{}`", needed.as_str())
            },
            JobChange::DependencyRemoved(needed) => {
                write!(formatter, "`{job}` no longer depends on `{}`", needed.as_str())
            },
            JobChange::Arch { before, now } => {
                write!(formatter, "`{job}` needs {} and needed {}", now.as_str(), before.as_str())
            },
            JobChange::LabelAdded(label) => {
                write!(formatter, "`{job}` now requires the label `{}`", label.as_str())
            },
            JobChange::LabelRemoved(label) => {
                write!(formatter, "`{job}` no longer requires the label `{}`", label.as_str())
            },
            JobChange::Setting(name) => write!(formatter, "`{job}` has another `{name}`"),
        }
    }
}

fn first_not_in<'a, T: PartialEq>(items: &'a [T], others: &[T]) -> Option<&'a T> {
    items.iter().find(|item| !others.contains(item))
}

fn changed_setting(
    before: &crate::types::ci::JobSpecJson,
    now: &crate::types::ci::JobSpecJson,
) -> Option<String> {
    let (Some(before), Some(now)) = (before.as_value().as_object(), now.as_value().as_object())
    else {
        unreachable!("JobSpecJson accepts only objects");
    };
    before
        .keys()
        .chain(now.keys())
        .filter(|name| name.as_str() != CACHE_STATUS_KEY)
        .find(|name| before.get(*name) != now.get(*name))
        .map(|name| name.chars().take(SETTING_NAME_CHARS_MAX).collect())
}

fn job_change(before: &JobRow, now: &NewJobSpec) -> Option<JobChange> {
    assert_eq!(before.name, now.name);
    if before.kind != now.kind {
        return Some(JobChange::Kind { before: before.kind, now: now.kind });
    }
    let (old_needs, new_needs) = (before.depends_on.as_slice(), now.depends_on.as_slice());
    if let Some(added) = first_not_in(new_needs, old_needs) {
        return Some(JobChange::DependencyAdded(added.clone()));
    }
    if let Some(removed) = first_not_in(old_needs, new_needs) {
        return Some(JobChange::DependencyRemoved(removed.clone()));
    }
    if before.required_arch != now.required_arch {
        return Some(JobChange::Arch { before: before.required_arch, now: now.required_arch });
    }
    let old_labels = before.required_labels.as_slice();
    let new_labels = now.required_labels.as_slice();
    if let Some(added) = first_not_in(new_labels, old_labels) {
        return Some(JobChange::LabelAdded(added.clone()));
    }
    if let Some(removed) = first_not_in(old_labels, new_labels) {
        return Some(JobChange::LabelRemoved(removed.clone()));
    }
    if let Some(name) = changed_setting(&before.spec_json, &now.spec_json) {
        return Some(JobChange::Setting(name));
    }
    (before.max_attempts.get() < now.max_attempts.get())
        .then(|| JobChange::Setting("max_attempts".to_owned()))
}

fn reported_before(
    stored: &[JobRow],
    eval: &JobRow,
    reported: &std::collections::BTreeSet<&str>,
) -> std::collections::BTreeSet<crate::types::JobId> {
    assert_eq!(eval.kind, crate::types::JobKind::NixEval);
    let is_named = |job: &JobRow| job.id != eval.id && reported.contains(job.name.as_str());
    let is_only_evaluation =
        stored.iter().filter(|job| job.kind == crate::types::JobKind::NixEval).count() == 1;
    let earlier_reports: std::collections::BTreeSet<time::OffsetDateTime> = stored
        .iter()
        .filter(|job| job.created_at != eval.created_at)
        .filter(|job| is_only_evaluation || is_named(job))
        .map(|job| job.created_at)
        .collect();
    let before: std::collections::BTreeSet<crate::types::JobId> = stored
        .iter()
        .filter(|job| is_named(job) || earlier_reports.contains(&job.created_at))
        .map(|job| job.id)
        .collect();
    assert!(!before.contains(&eval.id), "an evaluation doesn't report itself");
    before
}

enum EarlierReport {
    None(Vec<JobRow>),
    Same(Vec<JobRecord>),
    Different(JobDifference),
}

fn compare_with_earlier_report(
    stored: Vec<JobRow>,
    eval: &JobRow,
    reported: &[NewJobSpec],
) -> Result<EarlierReport, crate::Error> {
    let names: std::collections::BTreeSet<&str> =
        reported.iter().map(|job| job.name.as_str()).collect();
    assert_eq!(names.len(), reported.len(), "the caller refuses duplicate names");
    let before = reported_before(&stored, eval, &names);
    if before.is_empty() {
        return Ok(EarlierReport::None(stored));
    }
    let mut unmatched: std::collections::BTreeMap<crate::types::JobName, JobRow> = stored
        .into_iter()
        .filter(|job| before.contains(&job.id))
        .map(|job| (job.name.clone(), job))
        .collect();
    let mut same = Vec::with_capacity(reported.len());
    let different = |job: &crate::types::JobName, change| {
        Ok(EarlierReport::Different(JobDifference { job: job.clone(), change }))
    };
    for job in reported {
        let Some(row) = unmatched.remove(&job.name) else {
            return different(&job.name, JobChange::Added);
        };
        if let Some(change) = job_change(&row, job) {
            return different(&job.name, change);
        }
        same.push(JobRecord::from_row(row)?);
    }
    if let Some(name) = unmatched.keys().next() {
        return different(name, JobChange::Removed);
    }
    assert_eq!(same.len(), reported.len());
    Ok(EarlierReport::Same(same))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
pub(super) struct JobReconcileRow {
    kind: crate::types::JobKind,
    id: crate::types::JobId,
    name: crate::types::JobName,
    depends_on: crate::types::ci::JobDependencies,
    #[diesel(
        select_expression = job_step_policy(),
        select_expression_type = JobStepPolicy,
        deserialize_as = crate::types::ci::JobSpecJson,
    )]
    policy: StepPolicy,
    condition_skipped: Option<crate::types::Tautology>,
    state: crate::types::JobState,
    github_check_run_id: Option<crate::types::PositiveBigint>,
    matrix_group: Option<crate::types::JobName>,
    matrix_fail_fast: Option<bool>,
    worker_id: Option<crate::types::WorkerId>,
    started_at: Option<time::OffsetDateTime>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct ExpiredLeaseRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    lease_id: crate::types::LeaseId,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct LockedExpiredLeaseRow {
    id: crate::types::JobId,
    name: crate::types::JobName,
    kind: crate::types::JobKind,
    spec_json: crate::types::ci::JobSpecJson,
    state: crate::types::JobState,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    automatic_retries: Option<crate::types::PositiveSmallint>,
    lost_on_workers: Option<crate::types::ci::LostWorkers>,
    worker_id: Option<crate::types::WorkerId>,
    lease_id: crate::types::LeaseId,
    lease_expires_at: Option<time::OffsetDateTime>,
    github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct WorkerActiveJobRow {
    id: crate::types::JobId,
    name: crate::types::JobName,
    kind: crate::types::JobKind,
    spec_json: crate::types::ci::JobSpecJson,
    state: crate::types::JobState,
    attempt: crate::types::NonNegativeSmallint,
    max_attempts: crate::types::ci::MaxAttempts,
    automatic_retries: Option<crate::types::PositiveSmallint>,
    lost_on_workers: Option<crate::types::ci::LostWorkers>,
    github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct LeaseWorkerRow {
    id: crate::types::WorkerId,
    name: crate::types::WorkerName,
    last_heartbeat_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct JobIdRunStateRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    state: crate::types::JobState,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct RunIdVersionRow {
    id: crate::types::RunId,
    version: crate::types::PositiveBigint,
}

pub async fn pending_nix_runs(
    connection: &mut crate::ReadConnection<'_>,
    worker_id: crate::types::WorkerId,
    runs: &[crate::types::RunId],
) -> Result<Vec<crate::types::RunId>, crate::Error> {
    let eval = diesel::alias!(crate::schema::jobs as eval);
    crate::schema::jobs::table
        .inner_join(
            eval.on(eval.field(crate::schema::jobs::run_id).eq(crate::schema::jobs::run_id)),
        )
        .filter(eval.field(crate::schema::jobs::kind).eq(crate::types::JobKind::NixEval))
        .filter(eval.field(crate::schema::jobs::worker_id).eq(Some(worker_id)))
        .filter(crate::schema::jobs::run_id.eq_any(runs))
        .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::NixBuild))
        .filter(crate::schema::jobs::finished_at.is_null())
        .select(crate::schema::jobs::run_id)
        .distinct()
        .load_up_to(connection, std::num::NonZeroU16::MAX)
        .await
}

async fn record_head_tree(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    head_tree: &crate::types::GitTree,
) -> Result<(), crate::Error> {
    diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .filter(crate::schema::runs::head_tree.is_null()),
    )
    .set(crate::schema::runs::head_tree.eq(Some(head_tree)))
    .execute_at_most(connection, 1)
    .await?;
    Ok(())
}

pub async fn report_eval_jobs(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    eval_job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    head_tree: Option<&crate::types::GitTree>,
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
    let existing_rows: Vec<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(eval_row.run_id))
        .select(JobRow::as_select())
        .order(crate::schema::jobs::id.asc())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    let mut labelled_jobs = new_jobs.to_vec();
    for job in &mut labelled_jobs {
        let Ok(labels) = job.required_labels.merge_unique(&eval_row.required_labels) else {
            return Ok(ReportEvalJobsOutcome::InvalidDag);
        };
        job.required_labels = labels;
    }
    let new_jobs = labelled_jobs.as_slice();
    let names: std::collections::BTreeSet<&crate::types::JobName> =
        new_jobs.iter().map(|job| &job.name).collect();
    if names.len() < new_jobs.len() {
        return Ok(ReportEvalJobsOutcome::InvalidDag);
    }
    let existing_rows = match compare_with_earlier_report(existing_rows, &eval_row, new_jobs)? {
        EarlierReport::None(existing_rows) => existing_rows,
        EarlierReport::Same(jobs) => {
            let run = Box::new(RunRecord::from_row(run_row)?);
            return Ok(ReportEvalJobsOutcome::AlreadyReported { jobs, run });
        },
        EarlierReport::Different(difference) => {
            return Ok(ReportEvalJobsOutcome::DifferentJobs(difference));
        },
    };
    let existing_pairs: Vec<(crate::types::JobName, crate::types::ci::JobDependencies)> =
        existing_rows.into_iter().map(|row| (row.name, row.depends_on)).collect();
    if !validate_dag(&existing_pairs, new_jobs) {
        return Ok(ReportEvalJobsOutcome::InvalidDag);
    }
    if let Some(head_tree) = head_tree {
        record_head_tree(connection, eval_row.run_id, head_tree).await?;
    }
    let reuse = crate::queries::reuse::Reuse::find(connection, eval_row.run_id, new_jobs).await?;
    if let Some(reuse) = &reuse {
        reuse.count_as_default_branch(connection).await?;
    }
    let inserted = insert_jobs(connection, eval_row.run_id, new_jobs, reuse.as_ref()).await?;
    let run = bump_run_version_locked(connection, &run_row, AnnotationsChange::Unchanged).await?;
    Ok(ReportEvalJobsOutcome::Inserted { jobs: inserted, run: Box::new(run) })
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
    OutOfMemory {
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    InfraFailed {
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    NetworkFailed {
        summary_markdown: crate::types::SummaryMarkdown,
    },
    Incomplete {
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
    Crashed {
        exit_code: Option<i32>,
        summary_markdown: Option<crate::types::SummaryMarkdown>,
    },
}

impl JobCompletion {
    async fn record_daemon_kill(
        &self,
        connection: &mut crate::WriteConnection<'_>,
        job_id: crate::types::JobId,
        lease_id: crate::types::LeaseId,
    ) -> Result<(), crate::Error> {
        if matches!(self, Self::OutOfMemory { .. }) {
            diesel::update(crate::schema::job_daemon_leases::table.find((job_id, lease_id)))
                .set(crate::schema::job_daemon_leases::killed_at.eq(Some(connection.now().get())))
                .execute_at_most(connection, 1)
                .await?;
        }
        Ok(())
    }

    const fn is_infrastructure(&self) -> bool {
        matches!(
            self,
            Self::OutOfMemory { .. } | Self::InfraFailed { .. } | Self::NetworkFailed { .. }
        )
    }

    const fn summary_markdown(&self) -> Option<&crate::types::SummaryMarkdown> {
        match self {
            Self::Succeeded { summary_markdown }
            | Self::Failed { summary_markdown, .. }
            | Self::Cancelled { summary_markdown }
            | Self::TimedOut { summary_markdown }
            | Self::OutOfMemory { summary_markdown }
            | Self::InfraFailed { summary_markdown }
            | Self::Incomplete { summary_markdown }
            | Self::Crashed { summary_markdown, .. } => summary_markdown.as_ref(),
            Self::NetworkFailed { summary_markdown } => Some(summary_markdown),
        }
    }

    const fn retried_state(&self) -> Option<crate::types::TerminalJobState> {
        match self {
            Self::Failed { .. } => Some(crate::types::TerminalJobState::Failed),
            Self::TimedOut { .. } => Some(crate::types::TerminalJobState::TimedOut),
            Self::OutOfMemory { .. } | Self::InfraFailed { .. } | Self::NetworkFailed { .. } => {
                Some(crate::types::TerminalJobState::WorkerLost)
            },
            Self::Succeeded { .. }
            | Self::Cancelled { .. }
            | Self::Incomplete { .. }
            | Self::Crashed { .. } => None,
        }
    }

    const fn known_cause(&self) -> Option<crate::types::FailureCause> {
        match self {
            Self::OutOfMemory { .. } | Self::InfraFailed { .. } => {
                Some(crate::types::FailureCause::Infrastructure)
            },
            Self::NetworkFailed { .. } => Some(crate::types::FailureCause::Network),
            Self::TimedOut { .. } => Some(crate::types::FailureCause::Timeout),
            Self::Crashed { .. } => Some(crate::types::FailureCause::Code),
            Self::Failed { .. }
            | Self::Succeeded { .. }
            | Self::Cancelled { .. }
            | Self::Incomplete { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminatedJobWorker {
    pub worker_id: crate::types::WorkerId,
    pub started_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminatedRunRef {
    pub run_id: crate::types::RunId,
    pub project_id: crate::types::ProjectId,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminatedJobRef {
    pub job_id: crate::types::JobId,
    pub run_id: crate::types::RunId,
    pub job_name: crate::types::JobName,
    pub state: crate::types::TerminalJobState,
    pub failure_cause: Option<crate::types::FailureCause>,
    pub worker: Option<TerminatedJobWorker>,
    pub finished_at: time::OffsetDateTime,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CompleteJobOutcome {
    Completed {
        job: Box<JobRecord>,
        run: Box<RunRecord>,
        cascaded: Vec<TerminatedJobRef>,
    },
    Requeued {
        job: Box<JobRecord>,
        run: Box<RunRecord>,
        retried: Box<crate::queries::retries::RetriedAttempt>,
    },
    PartialRecorded {
        job: Box<JobRecord>,
        run: Box<RunRecord>,
    },
    StaleLease,
}

const DEFAULT_INFRA_FAILURE_SUMMARY: &str =
    "Infrastructure failure: worker could not complete job.";

const GIVEN_BACK_SUMMARY: &str = "The worker stopped this step before it ended.";

fn is_ci_toml_step(kind: crate::types::JobKind, spec_json: &serde_json::Value) -> bool {
    kind == crate::types::JobKind::Step
        && spec_json.get("ci_toml_step").and_then(serde_json::Value::as_str).is_some()
}

fn planned_skip(kind: crate::types::JobKind, spec_json: &serde_json::Value) -> Option<SkipReason> {
    let is_check = kind == crate::types::JobKind::NixBuild;
    match spec_json.get(SKIP_REASON_KEY)?.as_str()? {
        SKIP_REASON_PATHS if is_check || is_ci_toml_step(kind, spec_json) => {
            Some(SkipReason::Paths)
        },
        SKIP_REASON_EVENT if is_check => Some(SkipReason::Event),
        SKIP_REASON_BRANCH if is_check => Some(SkipReason::Branch),
        _ => None,
    }
}

fn says_whether_the_check_passed(state: crate::types::JobState) -> bool {
    match state {
        crate::types::JobState::Succeeded
        | crate::types::JobState::Failed
        | crate::types::JobState::Crashed
        | crate::types::JobState::Incomplete => true,
        crate::types::JobState::Queued
        | crate::types::JobState::Leased
        | crate::types::JobState::Running
        | crate::types::JobState::Stopping
        | crate::types::JobState::Cancelled
        | crate::types::JobState::TimedOut
        | crate::types::JobState::WorkerLost
        | crate::types::JobState::Preempted => false,
    }
}

struct FinishedAttempt<'a> {
    job_id: crate::types::JobId,
    attempt: crate::types::NonNegativeSmallint,
    state: crate::types::JobState,
    summary_markdown: Option<&'a crate::types::SummaryMarkdown>,
    finished_at: time::OffsetDateTime,
}

async fn keep_attempt_outcomes(
    connection: &mut crate::WriteConnection<'_>,
    attempts: &[FinishedAttempt<'_>],
) -> Result<(), crate::Error> {
    assert!(attempts.len() <= usize::from(RUN_JOBS_MAX));
    if attempts.is_empty() {
        return Ok(());
    }
    let rows: Vec<_> = attempts
        .iter()
        .map(|finished| {
            assert!(*finished.attempt > 0);
            assert!(says_whether_the_check_passed(finished.state));
            (
                crate::schema::job_attempt_outcomes::job_id.eq(finished.job_id),
                crate::schema::job_attempt_outcomes::attempt.eq(finished.attempt),
                crate::schema::job_attempt_outcomes::state.eq(finished.state),
                crate::schema::job_attempt_outcomes::summary_markdown.eq(finished.summary_markdown),
                crate::schema::job_attempt_outcomes::finished_at.eq(finished.finished_at),
            )
        })
        .collect();
    diesel::insert_into(crate::schema::job_attempt_outcomes::table)
        .values(rows)
        .execute_exact(connection, attempts.len())
        .await
}

struct AttemptResourceRecord<'a> {
    run_row: &'a RunRow,
    job: &'a JobRecord,
    attempt: crate::types::PositiveSmallint,
    worker_id: crate::types::WorkerId,
    outcome: crate::queries::job_resources::RecordableAttemptOutcome,
    started_at: Option<time::OffsetDateTime>,
    resources: Option<&'a JobAttemptResourceReport>,
    now: crate::TransactionAt,
}

async fn record_completed_attempt_resources(
    connection: &mut crate::WriteConnection<'_>,
    record: AttemptResourceRecord<'_>,
) -> Result<(), crate::Error> {
    let report = record.resources.copied().unwrap_or_default();
    let wall_time_ms =
        resolve_wall_time_ms(report.usage.wall_time_ms(), record.started_at, record.now.get());
    let usage = report.usage.with_wall_time_ms(wall_time_ms);
    let is_default_branch = run_is_default_branch(connection, record.run_row).await?;
    crate::queries::job_resources::record_job_attempt_resources(
        connection,
        &crate::queries::job_resources::RecordJobAttemptResourcesInput {
            job_id: record.job.id,
            attempt: record.attempt,
            project_id: record.run_row.project_id,
            job_name: &record.job.name,
            required_arch: record.job.required_arch,
            job_kind: record.job.kind,
            worker_id: record.worker_id,
            outcome: record.outcome,
            is_default_branch,
            from_cache: report.from_cache,
            usage,
            recorded_at: record.now.get(),
        },
    )
    .await
}

enum RequeueDecision {
    Requeued(CompleteJobOutcome),
    Final(Option<crate::queries::retries::Refusal>),
}

struct Requeue {
    kind: crate::types::RetryKind,
    max_attempts: crate::types::ci::MaxAttempts,
    automatic_retries: Option<crate::types::PositiveSmallint>,
    delay: Option<time::Duration>,
    avoid_worker_id: Option<crate::types::WorkerId>,
}

impl Requeue {
    fn automatic(
        job: &JobRecord,
        worker_id: crate::types::WorkerId,
        retry: crate::queries::retries::AutomaticRetry,
    ) -> Self {
        let needed = (*job.attempt).saturating_add(1).max(job.max_attempts.get());
        Self {
            kind: crate::types::RetryKind::Automatic,
            max_attempts: crate::types::ci::MaxAttempts::try_new(needed)
                .unwrap_or_else(|_| unreachable!("the job's attempt is below the maximum")),
            automatic_retries: Some(retry.count),
            delay: retry.delay,
            avoid_worker_id: retry.avoids_worker.then_some(worker_id),
        }
    }

    fn by_setting(job: &JobRecord, infrastructure: bool) -> Option<Self> {
        if *job.attempt >= job.max_attempts.get()
            || !(infrastructure || is_ci_toml_step(job.kind, job.spec_json.as_value()))
        {
            return None;
        }
        let lost = job.lost_on_workers.as_ref().map_or(0, crate::types::ci::LostWorkers::len);
        let lost = i16::try_from(lost).unwrap_or_else(|_| unreachable!("at most three workers"));
        let apart = job.automatic_retries.map_or(0, |count| *count).max(lost);
        let delayed = !infrastructure && job.spec_json.as_value().get("retries").is_some();
        Some(Self {
            kind: crate::types::RetryKind::Setting,
            max_attempts: job.max_attempts,
            automatic_retries: job.automatic_retries,
            delay: delayed
                .then(|| time::Duration::minutes(if *job.attempt - apart <= 1 { 1 } else { 5 })),
            avoid_worker_id: None,
        })
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "a retry records the attempt's cause and its resources in one transaction"
)]
async fn try_requeue_job(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    completion: &JobCompletion,
    reading: Option<&crate::queries::failures::Reading>,
    resources: Option<&JobAttemptResourceReport>,
) -> Result<RequeueDecision, crate::Error> {
    let Some(ended_as) = completion.retried_state() else {
        return Ok(RequeueDecision::Final(None));
    };
    let now = connection.now();
    let active: Option<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(
            crate::schema::jobs::state
                .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
        )
        .filter(crate::schema::jobs::lease_expires_at.gt(now))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(active) = active else {
        return Ok(RequeueDecision::Final(None));
    };
    let started_at = active.started_at;
    let active = JobRecord::from_row(active)?;
    let infrastructure = completion.is_infrastructure();
    let cause = reading
        .map(|read| read.cause)
        .or(completion.known_cause())
        .unwrap_or(crate::types::FailureCause::Unknown);
    let decision = if crate::queries::retries::retries_on(cause)
        && *active.attempt < crate::types::ci::JOB_MAX_ATTEMPTS_MAX
    {
        let mut budget =
            crate::queries::retries::Budget::load(connection, run_row.id, run_row.project_id)
                .await?;
        let failed = crate::queries::retries::FailedAttempt {
            kind: active.kind,
            spec_json: active.spec_json.as_value(),
            state: active.lifecycle.state(),
            cause,
            automatic_retries: active.automatic_retries,
        };
        crate::queries::retries::decide(&failed, &mut budget)
    } else {
        crate::queries::retries::Decision::No(None)
    };
    let requeue = match decision {
        crate::queries::retries::Decision::Retry(retry) => {
            Requeue::automatic(&active, worker_id, retry)
        },
        crate::queries::retries::Decision::No(refusal) => {
            match Requeue::by_setting(&active, infrastructure) {
                Some(requeue) => requeue,
                None => return Ok(RequeueDecision::Final(refusal)),
            }
        },
    };
    let requeued: JobRow = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::lease_id.eq(lease_id))
            .filter(crate::schema::jobs::state.eq(active.lifecycle.state())),
    )
    .set((
        requeue_lease_reset(now),
        crate::schema::jobs::max_attempts.eq(requeue.max_attempts),
        crate::schema::jobs::automatic_retries.eq(requeue.automatic_retries),
        crate::schema::jobs::avoid_worker_id.eq(requeue.avoid_worker_id),
        crate::schema::jobs::avoid_worker_until.eq(requeue
            .avoid_worker_id
            .map(|_| now.get() + crate::queries::retries::AVOID_WORKER_FOR)),
        crate::schema::jobs::retry_at.eq(requeue.delay.map(|delay| now.get() + delay)),
    ))
    .returning(JobRow::as_select())
    .get_one(connection)
    .await?;
    let annotations = clear_job_annotations(connection, &[requeued.id]).await?;
    let job = JobRecord::from_row(requeued)?;
    assert_eq!(job.id, job_id);
    assert_eq!(job.run_id, run_row.id);
    assert!(run_row.state.is_started());
    assert_eq!(job.attempt, active.attempt);
    assert!(*job.attempt < job.max_attempts.get());
    assert_eq!(job.lifecycle.state(), crate::types::JobState::Queued);
    let line = reading.and_then(|read| read.line.clone());
    let retry = crate::queries::retries::NewRetry {
        job_id,
        attempt: job.attempt,
        kind: requeue.kind,
        cause,
        line: line.or_else(|| crate::queries::retries::first_line(completion.summary_markdown())),
        worker_id,
    };
    crate::queries::retries::record(connection, &[retry]).await?;
    if let JobCompletion::Failed { summary_markdown, .. } = completion
        && requeue.kind == crate::types::RetryKind::Setting
    {
        let finished = FinishedAttempt {
            job_id,
            attempt: job.attempt,
            state: crate::types::JobState::Failed,
            summary_markdown: summary_markdown.as_ref(),
            finished_at: now.get(),
        };
        keep_attempt_outcomes(connection, &[finished]).await?;
    }
    if let Some(outcome) =
        crate::queries::job_resources::RecordableAttemptOutcome::try_from_job_state(
            ended_as.into_job_state(),
        )
        && let Ok(attempt) = crate::types::PositiveSmallint::try_from(*job.attempt)
    {
        record_completed_attempt_resources(
            connection,
            AttemptResourceRecord {
                run_row,
                job: &job,
                attempt,
                worker_id,
                outcome,
                started_at,
                resources,
                now,
            },
        )
        .await?;
    }
    let retried = crate::queries::retries::RetriedAttempt {
        job_id,
        run_id: job.run_id,
        job_name: job.name.clone(),
        state: ended_as,
        cause,
        kind: requeue.kind,
        worker_id,
        retried_at: now.get(),
    };
    let run = bump_run_version_locked(connection, run_row, annotations).await?;
    Ok(RequeueDecision::Requeued(CompleteJobOutcome::Requeued {
        job: Box::new(job),
        run: Box::new(run),
        retried: Box::new(retried),
    }))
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
        None,
        root_flake_has_x86_64_linux_checks,
        None,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "atomic job completion records outcome, cause, summary, flake checks and resources"
)]
pub async fn complete_job_with_summary(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    completion: &JobCompletion,
    reading: Option<&crate::queries::failures::Reading>,
    summary_json: Option<&serde_json::Value>,
    root_flake_has_x86_64_linux_checks: Option<bool>,
    resources: Option<&JobAttemptResourceReport>,
) -> Result<CompleteJobOutcome, crate::Error> {
    assert!(
        summary_json.is_none_or(serde_json::Value::is_object),
        "job summary_json must be a JSON object"
    );
    assert!(
        reading.is_none() || matches!(completion, JobCompletion::Failed { .. }),
        "only a failed job's log is read for a cause"
    );
    let now = connection.now();
    let Some(run_row) = lock_run_for_worker_lease(connection, worker_id, job_id, lease_id).await?
    else {
        return Ok(CompleteJobOutcome::StaleLease);
    };
    let refusal = match try_requeue_job(
        connection, &run_row, worker_id, job_id, lease_id, completion, reading, resources,
    )
    .await?
    {
        RequeueDecision::Requeued(outcome) => {
            completion.record_daemon_kill(connection, job_id, lease_id).await?;
            return Ok(outcome);
        },
        RequeueDecision::Final(refusal) => refusal,
    };
    let (summary_json, root_flake_has_x86_64_linux_checks) = if completion.is_infrastructure() {
        (None, None)
    } else {
        (summary_json, root_flake_has_x86_64_linux_checks)
    };
    let network_failure = matches!(completion, JobCompletion::NetworkFailed { .. })
        .then_some(crate::types::Tautology);
    let infra_summary;
    let (target_state, exit_code, summary_markdown, allowed_states, required_kind): (
        crate::types::JobState,
        Option<i32>,
        Option<&crate::types::SummaryMarkdown>,
        &[crate::types::JobState],
        Option<crate::types::JobKind>,
    ) = match completion {
        JobCompletion::OutOfMemory { summary_markdown }
        | JobCompletion::InfraFailed { summary_markdown } => {
            infra_summary = summary_markdown.clone().unwrap_or_else(|| {
                crate::types::SummaryMarkdown::try_from(DEFAULT_INFRA_FAILURE_SUMMARY.to_owned())
                    .unwrap_or_else(|_| unreachable!("static infra failure summary is valid"))
            });
            (
                crate::types::JobState::WorkerLost,
                None,
                Some(&infra_summary),
                &[
                    crate::types::JobState::Leased,
                    crate::types::JobState::Running,
                    crate::types::JobState::Stopping,
                ],
                None,
            )
        },
        JobCompletion::NetworkFailed { summary_markdown } => (
            crate::types::JobState::WorkerLost,
            None,
            Some(summary_markdown),
            &[
                crate::types::JobState::Leased,
                crate::types::JobState::Running,
                crate::types::JobState::Stopping,
            ],
            None,
        ),
        JobCompletion::Succeeded { summary_markdown } => (
            crate::types::JobState::Succeeded,
            Some(0),
            summary_markdown.as_ref(),
            &[crate::types::JobState::Running, crate::types::JobState::Stopping],
            None,
        ),
        JobCompletion::Failed { exit_code, summary_markdown } => (
            crate::types::JobState::Failed,
            exit_code.map(std::num::NonZeroI32::get),
            summary_markdown.as_ref(),
            &[
                crate::types::JobState::Leased,
                crate::types::JobState::Running,
                crate::types::JobState::Stopping,
            ],
            None,
        ),
        JobCompletion::Cancelled { summary_markdown } => (
            crate::types::JobState::Cancelled,
            None,
            summary_markdown.as_ref(),
            &[
                crate::types::JobState::Leased,
                crate::types::JobState::Running,
                crate::types::JobState::Stopping,
            ],
            None,
        ),
        JobCompletion::TimedOut { summary_markdown } => (
            crate::types::JobState::TimedOut,
            None,
            summary_markdown.as_ref(),
            &[
                crate::types::JobState::Leased,
                crate::types::JobState::Running,
                crate::types::JobState::Stopping,
            ],
            None,
        ),
        JobCompletion::Incomplete { summary_markdown } => (
            crate::types::JobState::Incomplete,
            None,
            summary_markdown.as_ref(),
            &[crate::types::JobState::Running, crate::types::JobState::Stopping],
            Some(crate::types::JobKind::Mutation),
        ),
        JobCompletion::Crashed { exit_code, summary_markdown } => (
            crate::types::JobState::Crashed,
            *exit_code,
            summary_markdown.as_ref(),
            &[crate::types::JobState::Running, crate::types::JobState::Stopping],
            Some(crate::types::JobKind::Fuzz),
        ),
    };
    assert_ne!(allowed_states, []);
    let explained_summary = refusal.map(|refusal| refusal.add_to(summary_markdown));
    let summary_markdown = explained_summary.as_ref().or(summary_markdown);
    let allowed_kinds: &[crate::types::JobKind] = match required_kind {
        Some(crate::types::JobKind::Fuzz) => &[crate::types::JobKind::Fuzz],
        Some(crate::types::JobKind::Mutation) => &[crate::types::JobKind::Mutation],
        Some(crate::types::JobKind::NixEval) => &[crate::types::JobKind::NixEval],
        Some(crate::types::JobKind::NixBuild) => &[crate::types::JobKind::NixBuild],
        Some(crate::types::JobKind::Step) => &[crate::types::JobKind::Step],
        None => crate::types::JobKind::ALL,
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
        crate::schema::jobs::network_failure.eq(network_failure),
        crate::schema::jobs::failure_cause
            .eq(reading.map(|read| read.cause).or(completion.known_cause())),
        crate::schema::jobs::failure_line.eq(reading.and_then(|read| read.line.as_ref())),
        crate::schema::jobs::failure_patterns.eq(reading.map(|read| read.patterns)),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_select())
    .get_at_most_one(connection)
    .await?;
    let Some(row) = updated else {
        if let JobCompletion::Incomplete { summary_markdown } = completion
            && let Some(summary_json) = summary_json
        {
            return record_stopped_mutation_partial(
                connection,
                run_row,
                worker_id,
                job_id,
                lease_id,
                summary_markdown.as_ref(),
                summary_json,
            )
            .await;
        }
        return Ok(CompleteJobOutcome::StaleLease);
    };
    completion.record_daemon_kill(connection, job_id, lease_id).await?;
    let job_started_at = row.started_at;
    let job = JobRecord::from_row(row)?;
    assert_eq!(job.lifecycle.state(), target_state);
    if let Some(outcome) =
        crate::queries::job_resources::RecordableAttemptOutcome::try_from_job_state(target_state)
        && let Ok(attempt) = crate::types::PositiveSmallint::try_from(*job.attempt)
    {
        record_completed_attempt_resources(
            connection,
            AttemptResourceRecord {
                run_row: &run_row,
                job: &job,
                attempt,
                worker_id,
                outcome,
                started_at: job_started_at,
                resources,
                now,
            },
        )
        .await?;
    }
    if target_state == crate::types::JobState::Succeeded {
        crate::queries::nix_cache::publish_uploads(connection, job_id, lease_id).await?;
    }
    let (run, cascaded) = reconcile_run_state_locked(
        connection,
        run_row,
        root_flake_has_x86_64_linux_checks,
        AnnotationsChange::Unchanged,
    )
    .await?;
    Ok(CompleteJobOutcome::Completed { job: Box::new(job), run: Box::new(run), cascaded })
}

async fn record_stopped_mutation_partial(
    connection: &mut crate::WriteConnection<'_>,
    run_row: RunRow,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    summary_markdown: Option<&crate::types::SummaryMarkdown>,
    summary_json: &serde_json::Value,
) -> Result<CompleteJobOutcome, crate::Error> {
    assert!(summary_json.is_object(), "job summary_json must be a JSON object");
    if summary_json.as_object().is_none_or(serde_json::Map::is_empty) {
        return Ok(CompleteJobOutcome::StaleLease);
    }
    let now = connection.now();
    let cutoff = now
        .get()
        .checked_sub(crate::queries::runs::STOPPED_MUTATION_FLUSH_GRACE)
        .unwrap_or_else(|| unreachable!("transaction timestamp - flush grace fits"));
    let empty_summary = serde_json::json!({});
    let stopped_states = [crate::types::JobState::Preempted, crate::types::JobState::Cancelled];
    let updated: Option<JobRow> = diesel::update(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
            .filter(crate::schema::jobs::lease_id.eq(lease_id))
            .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::Mutation))
            .filter(crate::schema::jobs::state.eq_any(stopped_states))
            .filter(crate::schema::jobs::finished_at.ge(cutoff))
            .filter(crate::schema::jobs::summary_json.eq(&empty_summary)),
    )
    .set((
        crate::schema::jobs::summary_markdown.eq(summary_markdown),
        crate::schema::jobs::summary_json.eq(summary_json),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_select())
    .get_at_most_one(connection)
    .await?;
    let Some(row) = updated else {
        return Ok(CompleteJobOutcome::StaleLease);
    };
    let job = JobRecord::from_row(row)?;
    let run = RunRecord::from_row(run_row)?;
    notify_run_changed(connection, run.id).await?;
    Ok(CompleteJobOutcome::PartialRecorded { job: Box::new(job), run: Box::new(run) })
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
    let completed = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(
            crate::schema::jobs::state
                .eq_any([crate::types::JobState::Succeeded, crate::types::JobState::Failed]),
        )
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseLeaseMode {
    ConsumeAttempt,
    RefundAttempt,
    DemoteToBuildSlot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReleaseLeaseOutcome {
    Requeued {
        job: Box<JobRecord>,
        run: Box<RunRecord>,
        retried: Option<crate::queries::retries::RetriedAttempt>,
    },
    WorkerLost {
        job: Box<JobRecord>,
        run: Box<RunRecord>,
        cascaded: Vec<TerminatedJobRef>,
    },
    RefundUnsupported,
    StaleLease,
}

#[cfg(feature = "testing")]
pub async fn release_lease(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<ReleaseLeaseOutcome, crate::Error> {
    release_lease_with_mode(
        connection,
        worker_id,
        job_id,
        lease_id,
        ReleaseLeaseMode::ConsumeAttempt,
    )
    .await
}

#[cfg(feature = "testing")]
pub async fn release_lease_with_mode(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    mode: ReleaseLeaseMode,
) -> Result<ReleaseLeaseOutcome, crate::Error> {
    release_lease_with_gate(connection, worker_id, job_id, lease_id, mode, None).await
}

async fn record_job_gate_release(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    gate: &GateReleaseInput,
    now: time::OffsetDateTime,
) -> Result<(), crate::Error> {
    let existing: Option<JobWorkerGateRelease> = crate::schema::job_worker_gate_releases::table
        .filter(crate::schema::job_worker_gate_releases::job_id.eq(job_id))
        .filter(crate::schema::job_worker_gate_releases::worker_id.eq(worker_id))
        .filter(crate::schema::job_worker_gate_releases::gate_kind.eq(gate.kind()))
        .select(JobWorkerGateRelease::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let baseline_disk_free_mib = if gate.kind() == crate::types::WorkerGateKind::Disk {
        let measured = match gate.disk_free_mib() {
            Some(reported) => reported,
            None => {
                crate::schema::workers::table
                    .find(worker_id)
                    .select(crate::schema::workers::disk_free_mib)
                    .load_one(connection)
                    .await?
            },
        };
        let prev =
            existing.as_ref().and_then(|row| row.baseline_disk_free_mib).map_or(0, |value| *value);
        let max_free = prev.max(*measured);
        Some(
            crate::types::NonNegativeBigint::try_from(max_free)
                .unwrap_or_else(|_| unreachable!("max of non-negative values is non-negative")),
        )
    } else {
        assert!(gate.disk_free_mib().is_none());
        None
    };
    if let Some(row) = existing {
        let next_raw = (*row.release_count).saturating_add(1);
        let next_count = crate::types::PositiveSmallint::try_from(next_raw)
            .unwrap_or_else(|_| unreachable!("incremented positive smallint stays positive"));
        let (next_held_at, next_held_until) = match gate.stop() {
            GateStop::Shed => (Some(now), Some(now + shed_hold(next_count))),
            GateStop::Everything if next_raw >= GATE_RELEASE_HOLD_AFTER => {
                (row.held_at.or(Some(now)), None)
            },
            GateStop::Everything => (None, None),
        };
        if let Some(held_at) = next_held_at {
            assert!(held_at <= now);
        }
        diesel::update(
            crate::schema::job_worker_gate_releases::table
                .filter(crate::schema::job_worker_gate_releases::job_id.eq(job_id))
                .filter(crate::schema::job_worker_gate_releases::worker_id.eq(worker_id))
                .filter(crate::schema::job_worker_gate_releases::gate_kind.eq(gate.kind())),
        )
        .set((
            crate::schema::job_worker_gate_releases::reason.eq(gate.reason()),
            crate::schema::job_worker_gate_releases::release_count.eq(next_count),
            crate::schema::job_worker_gate_releases::held_at.eq(next_held_at),
            crate::schema::job_worker_gate_releases::held_until.eq(next_held_until),
            crate::schema::job_worker_gate_releases::baseline_disk_free_mib
                .eq(baseline_disk_free_mib),
            crate::schema::job_worker_gate_releases::updated_at.eq(now),
        ))
        .execute_exact(connection, 1)
        .await?;
    } else {
        let first = crate::types::PositiveSmallint::try_from(1_i16)
            .unwrap_or_else(|_| unreachable!("1 is positive"));
        let (held_at, held_until) = match gate.stop() {
            GateStop::Shed => (Some(now), Some(now + shed_hold(first))),
            GateStop::Everything => (None, None),
        };
        diesel::insert_into(crate::schema::job_worker_gate_releases::table)
            .values((
                crate::schema::job_worker_gate_releases::job_id.eq(job_id),
                crate::schema::job_worker_gate_releases::worker_id.eq(worker_id),
                crate::schema::job_worker_gate_releases::gate_kind.eq(gate.kind()),
                crate::schema::job_worker_gate_releases::reason.eq(gate.reason()),
                crate::schema::job_worker_gate_releases::release_count.eq(first),
                crate::schema::job_worker_gate_releases::held_at.eq(held_at),
                crate::schema::job_worker_gate_releases::held_until.eq(held_until),
                crate::schema::job_worker_gate_releases::baseline_disk_free_mib
                    .eq(baseline_disk_free_mib),
                crate::schema::job_worker_gate_releases::updated_at.eq(now),
            ))
            .execute_exact(connection, 1)
            .await?;
    }
    Ok(())
}

pub async fn release_lease_with_gate(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    mode: ReleaseLeaseMode,
    gate_release: Option<&GateReleaseInput>,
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
            crate::types::JobState::Leased,
            crate::types::JobState::Running,
            crate::types::JobState::Stopping,
        ]))
        .select(JobRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let Some(active_row) = active_row else {
        return Ok(ReleaseLeaseOutcome::StaleLease);
    };
    let active_lease_lane = active_row.lease_lane;
    let active_require_build_slot = active_row.require_build_slot;
    let active = JobRecord::from_row(active_row)?;
    assert!(
        run_row.state.is_started(),
        "active lease for job {} must belong to a started run",
        *job_id,
    );
    assert!(*active.attempt > 0, "active lease must have positive attempt");
    assert!(
        *active.attempt <= active.max_attempts.get(),
        "attempt {} exceeds max_attempts {}",
        *active.attempt,
        active.max_attempts.get(),
    );
    if mode == ReleaseLeaseMode::RefundAttempt && active.kind != crate::types::JobKind::NixEval {
        return Ok(ReleaseLeaseOutcome::RefundUnsupported);
    }
    if mode == ReleaseLeaseMode::DemoteToBuildSlot
        && (active.kind != crate::types::JobKind::NixBuild
            || active_lease_lane != Some(crate::types::JobLeaseLane::CachedBuild)
            || active_require_build_slot.is_some())
    {
        return Ok(ReleaseLeaseOutcome::RefundUnsupported);
    }
    let is_shed = gate_release.is_some_and(|gate| gate.stop() == GateStop::Shed);
    assert!(
        !is_shed || mode == ReleaseLeaseMode::ConsumeAttempt,
        "a shed job names no other reason for its release"
    );
    let state = active.lifecycle.state();
    let stopping = state == crate::types::JobState::Stopping;
    let refusal = (!stopping
        && mode == ReleaseLeaseMode::ConsumeAttempt
        && *active.attempt == active.max_attempts.get()
        && !crate::queries::retries::may_run_again(
            active.kind,
            active.spec_json.as_value(),
            state,
        ))
    .then_some(crate::queries::retries::Refusal::SideEffects);
    let requeue_plan = if stopping || refusal.is_some() {
        None
    } else {
        match mode {
            ReleaseLeaseMode::RefundAttempt | ReleaseLeaseMode::DemoteToBuildSlot => {
                let previous_attempt =
                    crate::types::NonNegativeSmallint::try_from(*active.attempt - 1)
                        .unwrap_or_else(|_| unreachable!("active attempt is positive"));
                let next_require_build_slot = if mode == ReleaseLeaseMode::DemoteToBuildSlot {
                    Some(crate::types::Tautology)
                } else {
                    active_require_build_slot
                };
                Some((previous_attempt, active.max_attempts, next_require_build_slot))
            },
            ReleaseLeaseMode::ConsumeAttempt => {
                let given_back = i16::from(is_shed);
                let limit = active
                    .max_attempts
                    .get()
                    .saturating_add(given_back)
                    .min(crate::types::ci::JOB_MAX_ATTEMPTS_MAX);
                let needed = (*active.attempt).saturating_add(1).max(limit);
                crate::types::ci::MaxAttempts::try_new(needed).ok().map(|next_max_attempts| {
                    (active.attempt, next_max_attempts, active_require_build_slot)
                })
            },
        }
    };
    if let Some((next_attempt, next_max_attempts, next_require_build_slot)) = requeue_plan {
        let requeue_target = crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
            .filter(crate::schema::jobs::lease_id.eq(lease_id))
            .filter(
                crate::schema::jobs::state
                    .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
            );
        let requeued: JobRow = diesel::update(requeue_target)
            .set((
                requeue_lease_reset(now),
                crate::schema::jobs::attempt.eq(next_attempt),
                crate::schema::jobs::max_attempts.eq(next_max_attempts),
                crate::schema::jobs::require_build_slot.eq(next_require_build_slot),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        let annotations = clear_job_annotations(connection, &[requeued.id]).await?;
        if let Some(gate) = gate_release {
            record_job_gate_release(connection, worker_id, job_id, gate, now.get()).await?;
        }
        let job = JobRecord::from_row(requeued)?;
        assert_eq!(job.id, job_id);
        assert_eq!(job.lifecycle.state(), crate::types::JobState::Queued);
        assert_eq!(job.attempt, next_attempt);
        assert_eq!(job.max_attempts, next_max_attempts);
        assert!(
            *job.attempt < job.max_attempts.get(),
            "requeued job {} must remain leasable (attempt {} < max_attempts {})",
            *job_id,
            *job.attempt,
            job.max_attempts.get(),
        );
        let retried = if mode == ReleaseLeaseMode::ConsumeAttempt {
            let line = crate::types::NonEmptyText::try_from(GIVEN_BACK_SUMMARY.to_owned())
                .unwrap_or_else(|_| unreachable!("static given back summary is non-empty"));
            let retry = crate::queries::retries::NewRetry {
                job_id,
                attempt: active.attempt,
                kind: crate::types::RetryKind::GivenBack,
                cause: crate::types::FailureCause::Infrastructure,
                line: Some(line),
                worker_id,
            };
            crate::queries::retries::record(connection, &[retry]).await?;
            Some(crate::queries::retries::RetriedAttempt {
                job_id,
                run_id: job.run_id,
                job_name: job.name.clone(),
                state: crate::types::TerminalJobState::WorkerLost,
                cause: crate::types::FailureCause::Infrastructure,
                kind: crate::types::RetryKind::GivenBack,
                worker_id,
                retried_at: now.get(),
            })
        } else {
            None
        };
        let run = bump_run_version_locked(connection, &run_row, annotations).await?;
        Ok(ReleaseLeaseOutcome::Requeued { job: Box::new(job), run: Box::new(run), retried })
    } else {
        assert!(
            stopping
                || refusal.is_some()
                || (mode == ReleaseLeaseMode::ConsumeAttempt
                    && *active.attempt == crate::types::ci::JOB_MAX_ATTEMPTS_MAX),
            "release_lease may only mark worker_lost when stopping, unsafe to run again or \
             consuming at the cap",
        );
        let summary_markdown = refusal.map(|refusal| {
            let given_back = crate::types::SummaryMarkdown::try_from(GIVEN_BACK_SUMMARY.to_owned())
                .unwrap_or_else(|_| unreachable!("static given back summary is valid"));
            refusal.add_to(Some(&given_back))
        });
        let lost_target = crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq(job_id))
            .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
            .filter(crate::schema::jobs::lease_id.eq(lease_id))
            .filter(crate::schema::jobs::state.eq_any([
                crate::types::JobState::Leased,
                crate::types::JobState::Running,
                crate::types::JobState::Stopping,
            ]));
        let lost: JobRow = diesel::update(lost_target)
            .set((
                crate::schema::jobs::state.eq(crate::types::JobState::WorkerLost),
                crate::schema::jobs::failure_cause
                    .eq(Some(crate::types::FailureCause::Infrastructure)),
                summary_markdown
                    .as_ref()
                    .map(|summary| crate::schema::jobs::summary_markdown.eq(summary)),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::finished_at.eq(Some(now.get())),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .returning(JobRow::as_select())
            .get_one(connection)
            .await?;
        let job = JobRecord::from_row(lost)?;
        assert_eq!(job.id, job_id);
        assert_eq!(job.lifecycle.state(), crate::types::JobState::WorkerLost);
        let (run, cascaded) =
            reconcile_run_state_locked(connection, run_row, None, AnnotationsChange::Unchanged)
                .await?;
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
        .set((requeue_lease_reset(now), crate::schema::jobs::max_attempts.eq(next_max_attempts)))
        .execute_one(connection)
        .await?;
        let annotations = clear_job_annotations(connection, &[job_id]).await?;
        bump_run_version_locked(connection, &run_row, annotations).await?;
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
            crate::schema::jobs::failure_cause.eq(Some(crate::types::FailureCause::Infrastructure)),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
        let (reconciled_run, cascade_cancelled) =
            reconcile_run_state_locked(connection, run_row, None, AnnotationsChange::Unchanged)
                .await?;
        let terminated_run = reconciled_run.lifecycle.is_terminal().then_some(TerminatedRunRef {
            run_id: reconciled_run.id,
            project_id: reconciled_run.project_id,
            trigger_event: reconciled_run.trigger.event(),
            github_check_run_id: reconciled_run.github_check_run_id,
        });
        let mut terminated = Vec::with_capacity(1 + cascade_cancelled.len());
        terminated.push(TerminatedJobRef {
            job_id: row.id,
            run_id: row.run_id,
            job_name: row.name,
            state: crate::types::TerminalJobState::WorkerLost,
            failure_cause: Some(crate::types::FailureCause::Infrastructure),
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
    if !crate::types::RunState::ACTIVE.contains(&run_row.state) {
        return Ok(ExpireLeaseOutcome::NotExpiredOrStale);
    }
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
        return Ok(ExpireLeaseOutcome::NotExpiredOrStale);
    };
    let active = JobRecord::from_row(row)?;
    let Some((worker_id, active_lease_id)) = active.lifecycle.active_lease() else {
        unreachable!("query filtered jobs to leased or running state");
    };
    assert_eq!(active_lease_id, lease_id);
    let worker: LeaseWorkerRow = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(LeaseWorkerRow::as_select())
        .load_one(connection)
        .await?;
    let mut released = release_or_lose_run_job_leases(
        connection,
        &run_row,
        vec![ActiveJobLease {
            job_id,
            kind: active.kind,
            spec_json: active.spec_json,
            worker_id,
            worker_name: worker.name,
            worker_last_heartbeat_at: worker.last_heartbeat_at,
            state: active.lifecycle.state(),
            attempt: active.attempt,
            max_attempts: active.max_attempts,
            automatic_retries: active.automatic_retries,
            lost_on_workers: active.lost_on_workers,
        }],
    )
    .await?;
    let Some(job) = released.jobs.remove(&job_id) else {
        unreachable!("each released lease returns its job");
    };
    if job.ended_by_lost_lease() {
        let (run, _) =
            reconcile_run_state_locked(connection, run_row, None, released.annotations).await?;
        Ok(ExpireLeaseOutcome::WorkerLost { job: Box::new(job), run: Box::new(run) })
    } else {
        assert_eq!(job.lifecycle.state(), crate::types::JobState::Queued);
        bump_run_version_locked(connection, &run_row, released.annotations).await?;
        Ok(ExpireLeaseOutcome::Requeued(Box::new(job)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiredLeaseDetail {
    pub job_id: crate::types::JobId,
    pub job_name: crate::types::JobName,
    pub run_id: crate::types::RunId,
    pub expired_for: std::time::Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiredLeases {
    pub details: Vec<ExpiredLeaseDetail>,
    pub retried: Vec<crate::queries::retries::RetriedAttempt>,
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
                .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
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
            retried: Vec::new(),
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
    let mut retried = Vec::new();
    let mut terminated = Vec::new();
    let mut terminated_runs = Vec::new();
    for (run_id, expected_leases) in by_run {
        let run_row: RunRow = crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .select(RunRow::as_select())
            .for_update()
            .load_one(connection)
            .await?;
        if !crate::types::RunState::ACTIVE.contains(&run_row.state) {
            continue;
        }
        let job_ids: Vec<crate::types::JobId> = expected_leases.keys().copied().collect();
        let locked_rows: Vec<LockedExpiredLeaseRow> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(run_id))
            .filter(crate::schema::jobs::id.eq_any(&job_ids))
            .filter(
                crate::schema::jobs::state
                    .eq_any([crate::types::JobState::Leased, crate::types::JobState::Running]),
            )
            .filter(crate::schema::jobs::lease_expires_at.le(now))
            .select(LockedExpiredLeaseRow::as_select())
            .order(crate::schema::jobs::id.asc())
            .for_update()
            .load_at_most(connection, RUN_JOBS_MAX)
            .await?;
        let matching_rows: Vec<LockedExpiredLeaseRow> = locked_rows
            .into_iter()
            .filter(|row| expected_leases.get(&row.id) == Some(&row.lease_id))
            .collect();
        if matching_rows.is_empty() {
            continue;
        }
        assert!(matching_rows.len() <= usize::from(batch.get()));
        let worker_ids: Vec<crate::types::WorkerId> = matching_rows
            .iter()
            .filter_map(|row| row.worker_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        assert!(worker_ids.len() <= matching_rows.len());
        let workers: std::collections::BTreeMap<
            crate::types::WorkerId,
            (crate::types::WorkerName, time::OffsetDateTime),
        > = if worker_ids.is_empty() {
            std::collections::BTreeMap::new()
        } else {
            crate::schema::workers::table
                .filter(crate::schema::workers::id.eq_any(&worker_ids))
                .select(LeaseWorkerRow::as_select())
                .load_at_most(connection, RUN_JOBS_MAX)
                .await?
                .into_iter()
                .map(|row| (row.id, (row.name, row.last_heartbeat_at)))
                .collect()
        };
        let mut prepared = Vec::with_capacity(matching_rows.len());
        let mut active_leases = Vec::with_capacity(matching_rows.len());
        for row in matching_rows {
            let lease_expires_at = row.lease_expires_at.ok_or_else(|| {
                crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!("expired job {} has no lease_expires_at", *row.id).into(),
                ))
            })?;
            let worker_id = row.worker_id.ok_or_else(|| {
                crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!("expired job {} has no worker_id", *row.id).into(),
                ))
            })?;
            let (worker_name, worker_last_heartbeat_at) =
                workers.get(&worker_id).cloned().ok_or_else(|| {
                    crate::Error::Query(diesel::result::Error::DeserializationError(
                        format!("expired job {} references missing worker {}", *row.id, *worker_id)
                            .into(),
                    ))
                })?;
            let expired_for = std::time::Duration::try_from(now.get() - lease_expires_at)
                .unwrap_or_else(|_| unreachable!("filtered lease_expires_at <= now"));
            active_leases.push(ActiveJobLease {
                job_id: row.id,
                kind: row.kind,
                spec_json: row.spec_json,
                worker_id,
                worker_name,
                worker_last_heartbeat_at,
                state: row.state,
                attempt: row.attempt,
                max_attempts: row.max_attempts,
                automatic_retries: row.automatic_retries,
                lost_on_workers: row.lost_on_workers,
            });
            prepared.push((row.id, row.name, worker_id, row.github_check_run_id, expired_for));
        }
        let ReleasedLeases { jobs: mut released, retried: attempts, annotations } =
            release_or_lose_run_job_leases(connection, &run_row, active_leases).await?;
        retried.extend(attempts);
        let mut lost_terminated: Vec<TerminatedJobRef> = Vec::new();
        let trigger_event = run_row.trigger_event;
        for (job_id, job_name, worker_id, github_check_run_id, expired_for) in prepared {
            match released.remove(&job_id).map(|job| job.lifecycle) {
                Some(JobLifecycle::WorkerLost { started_at, finished_at, .. }) => {
                    lost_terminated.push(TerminatedJobRef {
                        job_id,
                        run_id,
                        job_name: job_name.clone(),
                        state: crate::types::TerminalJobState::WorkerLost,
                        failure_cause: Some(crate::types::FailureCause::Infrastructure),
                        worker: Some(TerminatedJobWorker { worker_id, started_at }),
                        finished_at,
                        trigger_event,
                        github_check_run_id,
                    });
                },
                Some(JobLifecycle::Queued { .. }) => {},
                _ => unreachable!("each released lease returns a queued or lost job"),
            }
            details.push(ExpiredLeaseDetail { job_id, job_name, run_id, expired_for });
            updated_total += 1;
        }
        assert!(released.is_empty());
        if lost_terminated.is_empty() {
            bump_run_version_locked(connection, &run_row, annotations).await?;
        } else {
            let (reconciled_run, cascaded) =
                reconcile_run_state_locked(connection, run_row, None, annotations).await?;
            terminated.extend(lost_terminated);
            terminated.extend(cascaded);
            if reconciled_run.lifecycle.is_terminal() {
                terminated_runs.push(TerminatedRunRef {
                    run_id: reconciled_run.id,
                    project_id: reconciled_run.project_id,
                    trigger_event: reconciled_run.trigger.event(),
                    github_check_run_id: reconciled_run.github_check_run_id,
                });
            }
        }
    }
    assert_eq!(details.len(), updated_total);
    assert!(details.len() <= usize::from(batch.get()));
    Ok(ExpiredLeases { details, retried, terminated, terminated_runs })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefusedSteps {
    pub refused: Vec<(crate::types::RunId, crate::types::JobId)>,
    pub terminated: Vec<TerminatedJobRef>,
    pub runs: Vec<RunRecord>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct RefusedStepRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
}

pub async fn refuse_steps_without_secrets(
    connection: &mut crate::WriteConnection<'_>,
    batch: std::num::NonZeroU16,
) -> Result<RefusedSteps, crate::Error> {
    let now = connection.now();
    let found: Vec<RefusedStepRow> = crate::schema::runs::table
        .inner_join(
            crate::schema::jobs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
        .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
        .filter(declares_secrets())
        .filter(diesel::dsl::not(run_may_receive_secrets()))
        .filter(job_ready(connection.now().get()))
        .select(RefusedStepRow::as_select())
        .order(crate::schema::jobs::id.asc())
        .load_page(connection, batch)
        .await?
        .into_rows();
    let mut by_run: std::collections::BTreeMap<crate::types::RunId, Vec<crate::types::JobId>> =
        std::collections::BTreeMap::new();
    for row in found {
        by_run.entry(row.run_id).or_default().push(row.id);
    }
    let secrets_max =
        std::num::NonZeroU16::new(crate::queries::ci_projects::SECRETS_PER_PROJECT_MAX)
            .unwrap_or_else(|| unreachable!());
    let mut outcome = RefusedSteps::default();
    for (run_id, job_ids) in by_run {
        let mut run_row: RunRow = crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .select(RunRow::as_select())
            .for_update()
            .load_one(connection)
            .await?;
        if !crate::types::RunState::ACTIVE.contains(&run_row.state) {
            continue;
        }
        let rows: Vec<JobRow> = crate::schema::jobs::table
            .filter(crate::schema::jobs::id.eq_any(&job_ids))
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
            .select(JobRow::as_select())
            .order(crate::schema::jobs::id.asc())
            .for_update()
            .load_at_most(connection, RUN_JOBS_MAX)
            .await?;
        if rows.is_empty() {
            continue;
        }
        let deploy_ref = crate::types::ci::DeployRef::for_trigger_and_ref(
            run_row.trigger_event,
            &run_row.ref_name,
        );
        let available: std::collections::BTreeSet<crate::types::ci::SecretName> = match &deploy_ref
        {
            None => std::collections::BTreeSet::new(),
            Some(deploy_ref) => crate::queries::ci_projects::list_project_secrets_for_deploy_ref(
                connection,
                run_row.project_id,
                deploy_ref,
                secrets_max,
            )
            .await?
            .into_iter()
            .map(|secret| secret.meta.name)
            .collect(),
        };
        if run_row.state == crate::types::RunState::Pending {
            let next_version = next_run_version(run_row.version)?;
            run_row = diesel::update(
                crate::schema::runs::table
                    .filter(crate::schema::runs::id.eq(run_id))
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
            .await?;
        }
        for row in rows {
            let job = JobRecord::from_row(row)?;
            let summary = refusal_summary(&job, &run_row, &available);
            diesel::update(
                crate::schema::jobs::table
                    .filter(crate::schema::jobs::id.eq(job.id))
                    .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued)),
            )
            .set((
                crate::schema::jobs::state.eq(crate::types::JobState::Failed),
                crate::schema::jobs::failure_cause.eq(Some(crate::types::FailureCause::Code)),
                crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::summary_markdown.eq(Some(&summary)),
                crate::schema::jobs::finished_at.eq(Some(now.get())),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .execute_one(connection)
            .await?;
            outcome.refused.push((run_id, job.id));
            outcome.terminated.push(TerminatedJobRef {
                job_id: job.id,
                run_id,
                job_name: job.name,
                state: crate::types::TerminalJobState::Failed,
                failure_cause: Some(crate::types::FailureCause::Code),
                worker: None,
                finished_at: now.get(),
                trigger_event: run_row.trigger_event,
                github_check_run_id: job.github_check_run_id,
            });
        }
        let (run, cascaded) =
            reconcile_run_state_locked(connection, run_row, None, AnnotationsChange::Unchanged)
                .await?;
        outcome.terminated.extend(cascaded);
        outcome.runs.push(run);
    }
    assert!(outcome.refused.len() <= usize::from(batch.get()));
    Ok(outcome)
}

fn refusal_summary(
    job: &JobRecord,
    run: &RunRow,
    available: &std::collections::BTreeSet<crate::types::ci::SecretName>,
) -> crate::types::SummaryMarkdown {
    let name = job.name.as_str();
    let missing = job
        .declared_secrets()
        .into_iter()
        .map(|raw| crate::types::ci::SecretName::parse(raw.to_owned()))
        .find(|parsed| parsed.as_ref().is_ok_and(|secret| !available.contains(secret)));
    let reason = match missing {
        _ if run.trigger_event == crate::types::RunTriggerEvent::PullRequest => {
            format!("Step `{name}` needs secrets, which a pull request run never gets.")
        },
        Some(Ok(secret)) => format!(
            "Step `{name}` needs secret `{}`, which the project does not have for `{}`.",
            secret.as_str(),
            run.ref_name.as_str(),
        ),
        Some(Err(_)) | None => format!(
            "Step `{name}` needs a secret that the project does not have for `{}`.",
            run.ref_name.as_str(),
        ),
    };
    crate::types::SummaryMarkdown::try_from(reason)
        .unwrap_or_else(|error| unreachable!("names and refs are short: {error}"))
}

pub(crate) struct ReleasedWorkerLeases {
    pub(crate) requeued: Vec<(crate::types::RunId, crate::types::JobName)>,
    pub(crate) retried: Vec<crate::queries::retries::RetriedAttempt>,
    pub(crate) terminated: Vec<TerminatedJobRef>,
    pub(crate) terminated_runs: Vec<TerminatedRunRef>,
}

pub(crate) async fn release_worker_leases(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
) -> Result<ReleasedWorkerLeases, crate::Error> {
    let run_ids: Vec<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::state.eq_any(LEASED_JOB_STATES))
        .select(crate::schema::jobs::run_id)
        .order(crate::schema::jobs::run_id.asc())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    if run_ids.is_empty() {
        return Ok(ReleasedWorkerLeases {
            requeued: Vec::new(),
            retried: Vec::new(),
            terminated: Vec::new(),
            terminated_runs: Vec::new(),
        });
    }
    let worker: LeaseWorkerRow = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq(worker_id))
        .select(LeaseWorkerRow::as_select())
        .load_one(connection)
        .await?;
    let worker_name = worker.name;
    let worker_last_heartbeat_at = worker.last_heartbeat_at;
    let unique_runs: std::collections::BTreeSet<crate::types::RunId> =
        run_ids.into_iter().collect();
    assert!(unique_runs.len() <= usize::from(RUN_JOBS_MAX));
    let mut requeued = Vec::new();
    let mut retried = Vec::new();
    let mut terminated = Vec::new();
    let mut terminated_runs = Vec::new();
    for run_id in unique_runs {
        let run_row: RunRow = crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_id))
            .select(RunRow::as_select())
            .for_update()
            .load_one(connection)
            .await?;
        if !crate::types::RunState::ACTIVE.contains(&run_row.state) {
            continue;
        }
        let jobs: Vec<WorkerActiveJobRow> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(run_id))
            .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
            .filter(crate::schema::jobs::state.eq_any(LEASED_JOB_STATES))
            .select(WorkerActiveJobRow::as_select())
            .order(crate::schema::jobs::id.asc())
            .for_update()
            .load_at_most(connection, RUN_JOBS_MAX)
            .await?;
        if jobs.is_empty() {
            continue;
        }
        let trigger_event = run_row.trigger_event;
        let mut active_leases = Vec::with_capacity(jobs.len());
        let mut job_meta = Vec::with_capacity(jobs.len());
        for job in jobs {
            active_leases.push(ActiveJobLease {
                job_id: job.id,
                kind: job.kind,
                spec_json: job.spec_json,
                worker_id,
                worker_name: worker_name.clone(),
                worker_last_heartbeat_at,
                state: job.state,
                attempt: job.attempt,
                max_attempts: job.max_attempts,
                automatic_retries: job.automatic_retries,
                lost_on_workers: job.lost_on_workers,
            });
            job_meta.push((job.id, job.name, job.github_check_run_id));
        }
        let ReleasedLeases { jobs: mut released, retried: attempts, annotations } =
            release_or_lose_run_job_leases(connection, &run_row, active_leases).await?;
        retried.extend(attempts);
        let mut run_terminated_any = false;
        for (job_id, job_name, github_check_run_id) in job_meta {
            match released.remove(&job_id).map(|job| job.lifecycle) {
                Some(JobLifecycle::WorkerLost { started_at, finished_at, .. }) => {
                    run_terminated_any = true;
                    terminated.push(TerminatedJobRef {
                        job_id,
                        run_id,
                        job_name,
                        state: crate::types::TerminalJobState::WorkerLost,
                        failure_cause: Some(crate::types::FailureCause::Infrastructure),
                        worker: Some(TerminatedJobWorker { worker_id, started_at }),
                        finished_at,
                        trigger_event,
                        github_check_run_id,
                    });
                },
                Some(JobLifecycle::Queued { .. }) => requeued.push((run_id, job_name)),
                _ => unreachable!("each released lease returns a queued or lost job"),
            }
        }
        assert!(released.is_empty());
        if run_terminated_any {
            let (reconciled_run, cascade_cancelled) =
                reconcile_run_state_locked(connection, run_row, None, annotations).await?;
            terminated.extend(cascade_cancelled);
            if reconciled_run.lifecycle.is_terminal() {
                terminated_runs.push(TerminatedRunRef {
                    run_id: reconciled_run.id,
                    project_id: reconciled_run.project_id,
                    trigger_event: reconciled_run.trigger.event(),
                    github_check_run_id: reconciled_run.github_check_run_id,
                });
            }
        } else {
            bump_run_version_locked(connection, &run_row, annotations).await?;
        }
    }
    Ok(ReleasedWorkerLeases { requeued, retried, terminated, terminated_runs })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RerunRunMode {
    FailedOnly,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RerunRunOutcome {
    Requeued(Box<RunWithJobs>),
    NotFound,
    RunActive,
    NoFailedJobs,
    InvalidDag,
    Disabled,
    MaxAttemptsReached,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RerunJobScope {
    JobOnly,
    WithDownstream,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RerunJobOutcome {
    Requeued { job: Box<JobRecord>, requeued_dependents: Vec<JobRecord>, run: Box<RunRecord> },
    NotFound,
    NotRerunnable,
    BlockedByDependency,
    ActiveDependent,
    Disabled,
    MaxAttemptsReached,
}

struct LockedRerun {
    run: RunRow,
    rows: Vec<JobRow>,
    disabled: std::collections::BTreeSet<crate::types::JobId>,
}

async fn lock_run_for_rerun(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<RunRow>, crate::Error> {
    crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

async fn lock_rerun_jobs(
    connection: &mut crate::WriteConnection<'_>,
    run: RunRow,
) -> Result<LockedRerun, crate::Error> {
    let rows: Vec<JobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run.id))
        .select(JobRow::as_select())
        .order(crate::schema::jobs::id.asc())
        .for_update()
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    let disabled: Vec<crate::types::JobId> = crate::schema::jobs::table
        .inner_join(crate::schema::runs::table.inner_join(crate::schema::projects::table))
        .left_join(crate::schema::targets::table)
        .filter(crate::schema::jobs::run_id.eq(run.id))
        .filter(
            crate::schema::projects::enabled
                .eq(false)
                .or(crate::schema::targets::enabled.eq(false)),
        )
        .select(crate::schema::jobs::id)
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    assert!(rows.len() <= usize::from(RUN_JOBS_MAX));
    assert!(disabled.len() <= rows.len());
    Ok(LockedRerun { run, rows, disabled: disabled.into_iter().collect() })
}

fn ordered_jobs(rows: &[JobRow]) -> Option<Vec<&JobRow>> {
    if rows.is_empty() {
        return None;
    }
    let by_name: std::collections::BTreeMap<_, _> =
        rows.iter().map(|row| (row.name.as_str(), row)).collect();
    assert_eq!(by_name.len(), rows.len());
    let edges = rows.iter().map(|row| (row.name.as_str(), row.depends_on.as_slice())).collect();
    let order = dependency_order(&edges)?;
    Some(order.into_iter().map(|name| by_name[name]).collect())
}

enum RerunRefusal {
    Disabled,
    MaxAttemptsReached,
}

struct RequeuedJobs {
    jobs: std::collections::BTreeMap<crate::types::JobId, JobRecord>,
    annotations: AnnotationsChange,
}

struct RerunPlan<'a> {
    locked: &'a LockedRerun,
    targets: std::collections::BTreeSet<&'a str>,
    states: std::collections::BTreeMap<&'a str, DependencyState>,
    batches: std::collections::BTreeMap<
        (crate::types::JobState, crate::types::ci::MaxAttempts),
        Vec<crate::types::JobId>,
    >,
}

impl<'a> RerunPlan<'a> {
    fn new(locked: &'a LockedRerun) -> Self {
        assert_ne!(locked.rows.len(), 0);
        assert!(locked.rows.len() <= usize::from(RUN_JOBS_MAX));
        Self {
            locked,
            targets: std::collections::BTreeSet::new(),
            states: std::collections::BTreeMap::new(),
            batches: std::collections::BTreeMap::new(),
        }
    }

    fn visit(&mut self, row: &'a JobRow) -> Result<DependencyDecision, crate::Error> {
        assert_eq!(row.run_id, self.locked.run.id);
        let policy = if is_ci_toml_step(row.kind, row.spec_json.as_value()) {
            StepPolicy::parse(&row.spec_json).map_err(|error| {
                crate::Error::Query(diesel::result::Error::DeserializationError(error.into()))
            })?
        } else {
            StepPolicy::default()
        };
        let decision = if planned_skip(row.kind, row.spec_json.as_value()).is_some() {
            DependencyDecision::Skip
        } else {
            policy.when.decide(&row.depends_on, &self.states)
        };
        let previous = self
            .states
            .insert(row.name.as_str(), policy.outcome(row.state, row.condition_skipped.is_some()));
        assert!(previous.is_none(), "visit each job once in dependency order");
        Ok(decision)
    }

    fn include(&mut self, row: &'a JobRow) -> Result<(), RerunRefusal> {
        assert_eq!(row.run_id, self.locked.run.id);
        assert!(row.state.is_terminal());
        if self.locked.disabled.contains(&row.id) {
            return Err(RerunRefusal::Disabled);
        }
        let needed = (*row.attempt + 1).max(row.max_attempts.get());
        let next_max = crate::types::ci::MaxAttempts::try_new(needed)
            .map_err(|_| RerunRefusal::MaxAttemptsReached)?;
        let inserted = self.targets.insert(row.name.as_str());
        assert!(inserted);
        let previous = self.states.insert(row.name.as_str(), DependencyState::Pending);
        assert!(previous.is_some());
        self.batches.entry((row.state, next_max)).or_default().push(row.id);
        Ok(())
    }

    async fn requeue(
        self,
        connection: &mut crate::WriteConnection<'_>,
    ) -> Result<RequeuedJobs, crate::Error> {
        assert!(!self.targets.is_empty());
        let run_id = self.locked.run.id;
        let now = connection.now();
        let empty_summary = serde_json::json!({});
        let finished: Vec<FinishedAttempt<'_>> = self
            .locked
            .rows
            .iter()
            .filter(|row| self.targets.contains(row.name.as_str()))
            .filter(|row| says_whether_the_check_passed(row.state))
            .filter(|row| row.worker_id.is_some())
            .map(|row| FinishedAttempt {
                job_id: row.id,
                attempt: row.attempt,
                state: row.state,
                summary_markdown: row.summary_markdown.as_ref(),
                finished_at: row
                    .finished_at
                    .unwrap_or_else(|| unreachable!("jobs_state gives a finished job a time")),
            })
            .collect();
        keep_attempt_outcomes(connection, &finished).await?;
        let retries: Vec<crate::queries::retries::NewRetry> = self
            .locked
            .rows
            .iter()
            .filter(|row| self.targets.contains(row.name.as_str()))
            .filter_map(|row| {
                Some(crate::queries::retries::NewRetry {
                    job_id: row.id,
                    attempt: row.attempt,
                    kind: crate::types::RetryKind::Manual,
                    cause: row.failure_cause?,
                    line: row.failure_line.clone().or_else(|| {
                        crate::queries::retries::first_line(row.summary_markdown.as_ref())
                    }),
                    worker_id: row.worker_id?,
                })
            })
            .collect();
        crate::queries::retries::record(connection, &retries).await?;
        let mut jobs = std::collections::BTreeMap::new();
        let mut annotations = AnnotationsChange::Unchanged;
        for ((state, next_max), batch) in self.batches {
            let count = u16::try_from(batch.len()).unwrap_or_else(|_| unreachable!("bounded run"));
            annotations = annotations.or(clear_job_annotations(connection, &batch).await?);
            diesel::delete(
                crate::schema::job_worker_gate_releases::table
                    .filter(crate::schema::job_worker_gate_releases::job_id.eq_any(&batch)),
            )
            .execute_any(connection)
            .await?;
            let requeued: Vec<JobRow> = diesel::update(
                crate::schema::jobs::table
                    .filter(crate::schema::jobs::run_id.eq(run_id))
                    .filter(crate::schema::jobs::id.eq_any(batch))
                    .filter(crate::schema::jobs::state.eq(state)),
            )
            .set((
                requeue_lease_reset(now),
                crate::schema::jobs::max_attempts.eq(next_max),
                crate::schema::jobs::automatic_retries.eq(None::<crate::types::PositiveSmallint>),
                crate::schema::jobs::avoid_worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::avoid_worker_until.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::lost_on_workers.eq(None::<crate::types::ci::LostWorkers>),
                crate::schema::jobs::lost_lease_terminal.eq(None::<crate::types::Tautology>),
                crate::schema::jobs::network_failure.eq(None::<crate::types::Tautology>),
                crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::condition_skipped.eq(None::<crate::types::Tautology>),
                crate::schema::jobs::replaced_by_run_id.eq(None::<crate::types::RunId>),
                crate::schema::jobs::reused_from_run_id.eq(None::<crate::types::RunId>),
                crate::schema::jobs::offered_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::offered_to_worker_id.eq(None::<crate::types::WorkerId>),
                crate::schema::jobs::finished_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::exit_code.eq(None::<i32>),
                crate::schema::jobs::summary_markdown.eq(None::<crate::types::SummaryMarkdown>),
                crate::schema::jobs::summary_json.eq(&empty_summary),
            ))
            .returning(JobRow::as_select())
            .get_exact(connection, count)
            .await?;
            for row in requeued {
                assert_eq!(row.run_id, run_id);
                assert_eq!(row.state, crate::types::JobState::Queued);
                assert_eq!(row.max_attempts, next_max);
                jobs.insert(row.id, JobRecord::from_row(row)?);
            }
        }
        assert_eq!(jobs.len(), self.targets.len());
        Ok(RequeuedJobs { jobs, annotations })
    }
}

async fn reopen_terminal_run_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
    annotations: AnnotationsChange,
) -> Result<RunRow, crate::Error> {
    assert!(run_row.state.is_terminal());
    let now = connection.now();
    let next_version = next_run_version(run_row.version)?;
    let next_annotations_version = annotations.next_version(run_row.annotations_version)?;
    let reopened_state = if run_row.started_at.is_some() {
        crate::types::RunState::Waiting
    } else {
        crate::types::RunState::Pending
    };
    let updated: RunRow = diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_row.id))
            .filter(crate::schema::runs::state.eq(run_row.state))
            .filter(crate::schema::runs::version.eq(run_row.version)),
    )
    .set((
        crate::schema::runs::state.eq(reopened_state),
        crate::schema::runs::cancel_reason.eq(None::<crate::types::RunCancelReason>),
        crate::schema::runs::finished_at.eq(None::<time::OffsetDateTime>),
        crate::schema::runs::version.eq(next_version),
        crate::schema::runs::annotations_version.eq(next_annotations_version),
        crate::schema::runs::updated_at.eq(now),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;
    assert_eq!(updated.state, reopened_state);
    assert!(updated.superseded_by_run_id.is_none());
    assert_eq!(updated.version, next_version);
    assert_eq!(updated.annotations_version, next_annotations_version);
    Ok(updated)
}

async fn resume_run_locked(
    connection: &mut crate::WriteConnection<'_>,
    row: &RunRow,
    annotations: AnnotationsChange,
) -> Result<RunRecord, crate::Error> {
    let updated = if row.state.is_terminal() {
        reopen_terminal_run_locked(connection, row, annotations).await?
    } else {
        update_run_version_locked(connection, row, annotations).await?
    };
    let run = RunRecord::from_row(updated)?;
    assert_eq!(run.id, row.id);
    assert!(!run.lifecycle.is_terminal());
    notify_run_changed(connection, run.id).await?;
    Ok(run)
}

pub async fn rerun_eligible_jobs(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<(RunRecord, Vec<JobRecord>)>, crate::Error> {
    let Some(run) = lock_run_for_rerun(connection, run_id).await? else {
        return Ok(None);
    };
    if run.state == crate::types::RunState::Succeeded {
        return Ok(None);
    }
    let locked = lock_rerun_jobs(connection, run).await?;
    let Some(ordered) = ordered_jobs(&locked.rows) else {
        return Ok(None);
    };
    let mut plan = RerunPlan::new(&locked);
    for row in ordered {
        let decision = plan.visit(row)?;
        if !row.state.ended_without_success()
            || matches!(decision, DependencyDecision::Block | DependencyDecision::Skip)
        {
            continue;
        }
        if plan.include(row).is_err() {
            assert!(!plan.targets.contains(row.name.as_str()));
        }
    }
    if plan.targets.is_empty() {
        return Ok(None);
    }
    let requeued = plan.requeue(connection).await?;
    let run = resume_run_locked(connection, &locked.run, requeued.annotations).await?;
    Ok(Some((run, requeued.jobs.into_values().collect())))
}

pub async fn rerun_run(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    mode: RerunRunMode,
) -> Result<RerunRunOutcome, crate::Error> {
    let Some(run) = lock_run_for_rerun(connection, run_id).await? else {
        return Ok(RerunRunOutcome::NotFound);
    };
    if !run.state.is_terminal() {
        return Ok(RerunRunOutcome::RunActive);
    }
    let locked = lock_rerun_jobs(connection, run).await?;
    let Some(ordered) = ordered_jobs(&locked.rows) else {
        return Ok(RerunRunOutcome::InvalidDag);
    };
    let mut plan = RerunPlan::new(&locked);
    for row in ordered {
        if !row.state.is_terminal() {
            return Ok(RerunRunOutcome::RunActive);
        }
        let decision = plan.visit(row)?;
        if (mode == RerunRunMode::All && planned_skip(row.kind, row.spec_json.as_value()).is_none())
            || decision == DependencyDecision::Wait
            || (row.state.ended_without_success() && decision == DependencyDecision::Run)
        {
            match plan.include(row) {
                Ok(()) => {},
                Err(RerunRefusal::Disabled) => return Ok(RerunRunOutcome::Disabled),
                Err(RerunRefusal::MaxAttemptsReached) => {
                    return Ok(RerunRunOutcome::MaxAttemptsReached);
                },
            }
        }
    }
    if plan.targets.is_empty() {
        assert_eq!(mode, RerunRunMode::FailedOnly);
        return Ok(RerunRunOutcome::NoFailedJobs);
    }
    let RequeuedJobs { jobs: mut requeued, annotations: annotations_change } =
        plan.requeue(connection).await?;
    let mut jobs = Vec::with_capacity(locked.rows.len());
    for row in locked.rows {
        jobs.push(match requeued.remove(&row.id) {
            Some(job) => job,
            None => JobRecord::from_row(row)?,
        });
    }
    assert!(requeued.is_empty());
    let run = resume_run_locked(connection, &locked.run, annotations_change).await?;
    let deploy_waits = steps_waiting_for_deploy_worker(connection, &jobs).await?;
    let wait_reasons = job_wait_reasons_for_records(connection, &jobs).await?;
    let (measured_sizes, expected_sizes) =
        load_job_sizes_for_records(connection, run.project_id, &jobs).await?;
    let annotations = list_run_annotations_write(connection, run.id).await?;
    let earlier_attempts = crate::queries::retries::of_runs(connection, &[run.id]).await?;
    Ok(RerunRunOutcome::Requeued(Box::new(RunWithJobs {
        run,
        jobs,
        deploy_waits,
        wait_reasons,
        measured_sizes,
        expected_sizes,
        annotations,
        earlier_attempts,
    })))
}

#[must_use]
pub fn dependency_skipped_job_ids(
    run: &RunRecord,
    jobs: &[JobRecord],
) -> std::collections::BTreeSet<crate::types::JobId> {
    assert!(jobs.len() <= usize::from(RUN_JOBS_MAX));
    for job in jobs {
        assert_eq!(job.run_id, run.id);
    }
    if run.lifecycle.state() == crate::types::RunState::Cancelled || jobs.is_empty() {
        return std::collections::BTreeSet::new();
    }
    let policies: Vec<Result<StepPolicy, &'static str>> = jobs
        .iter()
        .map(|job| {
            if is_ci_toml_step(job.kind, job.spec_json.as_value()) {
                StepPolicy::parse(&job.spec_json)
            } else {
                Ok(StepPolicy::default())
            }
        })
        .collect();
    let blocking_names: std::collections::BTreeSet<&str> = jobs
        .iter()
        .zip(&policies)
        .filter(|(job, policy)| {
            let condition_skipped = matches!(job.lifecycle, JobLifecycle::Skipped { .. });
            match policy {
                Ok(policy) => {
                    policy.outcome(job.lifecycle.state(), condition_skipped)
                        == DependencyState::Failed
                },
                Err(_) => job.lifecycle.state().ended_without_success() && !condition_skipped,
            }
        })
        .map(|(job, _)| job.name.as_str())
        .collect();
    let mut skipped = std::collections::BTreeSet::new();
    for (job, policy) in jobs.iter().zip(&policies) {
        if job.depends_on.as_slice().is_empty() {
            continue;
        }
        let Ok(policy) = policy else {
            continue;
        };
        if policy.when != JobWhenStatus::OnSuccess {
            continue;
        }
        let never_started_cancel = matches!(
            job.lifecycle,
            JobLifecycle::Cancelled {
                leased_by: None,
                started_at: None,
                summary_markdown: None,
                ..
            }
        );
        if never_started_cancel
            && job.depends_on.as_slice().iter().any(|dep| blocking_names.contains(dep.as_str()))
        {
            skipped.insert(job.id);
        }
    }
    assert!(skipped.len() <= jobs.len());
    skipped
}

fn transitive_dependents<'a>(
    ordered: &[&'a JobRow],
    target_name: &str,
) -> std::collections::BTreeSet<&'a str> {
    assert!(!ordered.is_empty());
    assert!(ordered.len() <= usize::from(RUN_JOBS_MAX));
    assert!(ordered.iter().any(|row| row.name.as_str() == target_name));
    let mut dependents = std::collections::BTreeSet::new();
    for row in ordered {
        if row.name.as_str() == target_name {
            continue;
        }
        let depends_on_chain = row
            .depends_on
            .as_slice()
            .iter()
            .any(|dep| dep.as_str() == target_name || dependents.contains(dep.as_str()));
        if depends_on_chain {
            dependents.insert(row.name.as_str());
        }
    }
    assert!(!dependents.contains(target_name));
    assert!(dependents.len() < ordered.len());
    dependents
}

#[cfg(feature = "testing")]
pub async fn rerun_job(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<RerunJobOutcome, crate::Error> {
    rerun_job_with_options(connection, job_id, RerunJobScope::WithDownstream).await
}

pub async fn rerun_job_with_options(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    scope: RerunJobScope,
) -> Result<RerunJobOutcome, crate::Error> {
    let run_id: Option<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(crate::schema::jobs::run_id)
        .load_at_most_one(connection)
        .await?;
    let Some(run_id) = run_id else {
        return Ok(RerunJobOutcome::NotFound);
    };
    let Some(run) = lock_run_for_rerun(connection, run_id).await? else {
        return Ok(RerunJobOutcome::NotFound);
    };
    if run.state == crate::types::RunState::Succeeded {
        return Ok(RerunJobOutcome::NotRerunnable);
    }
    let locked = lock_rerun_jobs(connection, run).await?;
    let Some(target) = locked.rows.iter().find(|row| row.id == job_id) else {
        return Ok(RerunJobOutcome::NotFound);
    };
    if !target.state.ended_without_success()
        || planned_skip(target.kind, target.spec_json.as_value()).is_some()
    {
        return Ok(RerunJobOutcome::NotRerunnable);
    }
    let Some(ordered) = ordered_jobs(&locked.rows) else {
        return Ok(RerunJobOutcome::BlockedByDependency);
    };
    assert!(ordered.len() <= usize::from(RUN_JOBS_MAX));
    let dependents = transitive_dependents(&ordered, target.name.as_str());
    if ordered.iter().any(|row| dependents.contains(row.name.as_str()) && !row.state.is_terminal())
    {
        return Ok(RerunJobOutcome::ActiveDependent);
    }
    let include_downstream = scope == RerunJobScope::WithDownstream;
    let mut plan = RerunPlan::new(&locked);
    for row in ordered {
        let decision = plan.visit(row)?;
        if !row.state.ended_without_success() {
            continue;
        }
        if matches!(decision, DependencyDecision::Block | DependencyDecision::Skip) {
            if row.id == job_id {
                return Ok(RerunJobOutcome::BlockedByDependency);
            }
            continue;
        }
        let cascade = include_downstream
            && row.depends_on.as_slice().iter().any(|dep| plan.targets.contains(dep.as_str()));
        if row.id != job_id && !cascade {
            continue;
        }
        match plan.include(row) {
            Ok(()) => {},
            Err(RerunRefusal::Disabled) => return Ok(RerunJobOutcome::Disabled),
            Err(RerunRefusal::MaxAttemptsReached) => {
                return Ok(RerunJobOutcome::MaxAttemptsReached);
            },
        }
    }
    let RequeuedJobs { jobs: mut requeued, annotations } = plan.requeue(connection).await?;
    let job = requeued.remove(&job_id).unwrap_or_else(|| unreachable!("target was requeued"));
    let requeued_dependents: Vec<JobRecord> = requeued.into_values().collect();
    if scope == RerunJobScope::JobOnly {
        assert_eq!(requeued_dependents.len(), 0);
    }

    let run = resume_run_locked(connection, &locked.run, annotations).await?;
    Ok(RerunJobOutcome::Requeued { job: Box::new(job), requeued_dependents, run: Box::new(run) })
}

async fn bump_run_version_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
    annotations: AnnotationsChange,
) -> Result<RunRecord, crate::Error> {
    let updated = update_run_version_locked(connection, run_row, annotations).await?;
    notify_run_changed(connection, run_row.id).await?;
    RunRecord::from_row(updated)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum JobWhenStatus {
    #[default]
    OnSuccess,
    OnFailure,
    Always,
}

#[derive(Debug, Default, Clone, Copy)]
struct StepPolicy {
    when: JobWhenStatus,
    allow_failure: bool,
}

impl StepPolicy {
    fn parse(spec: &crate::types::ci::JobSpecJson) -> Result<Self, &'static str> {
        let when = match spec.as_value().get("when_status") {
            None => JobWhenStatus::OnSuccess,
            Some(value) => match value.as_str() {
                Some("on_success") => JobWhenStatus::OnSuccess,
                Some("on_failure") => JobWhenStatus::OnFailure,
                Some("always") => JobWhenStatus::Always,
                _ => return Err("invalid step when_status"),
            },
        };
        let allow_failure = match spec.as_value().get("allow_failure") {
            None => false,
            Some(value) => value.as_bool().ok_or("invalid step allow_failure")?,
        };
        Ok(Self { when, allow_failure })
    }

    fn outcome(self, state: crate::types::JobState, condition_skipped: bool) -> DependencyState {
        if condition_skipped {
            assert_eq!(state, crate::types::JobState::Cancelled);
            DependencyState::Skipped
        } else if !state.is_terminal() {
            DependencyState::Pending
        } else if state == crate::types::JobState::Succeeded
            || (self.allow_failure && state.is_step_failure())
        {
            DependencyState::Passed
        } else {
            DependencyState::Failed
        }
    }
}

impl TryFrom<crate::types::ci::JobSpecJson> for StepPolicy {
    type Error = &'static str;

    fn try_from(spec: crate::types::ci::JobSpecJson) -> Result<Self, Self::Error> {
        Self::parse(&spec)
    }
}

impl NewJobSpec {
    #[must_use]
    pub(super) fn may_be_reused(&self) -> bool {
        let spec = self.spec_json.as_value();
        self.reuse_key.is_some()
            && matches!(self.kind, crate::types::JobKind::NixBuild | crate::types::JobKind::Step)
            && !self.is_planned_skip()
            && declared_ci_toml_secrets(self.kind, spec).is_empty()
    }

    fn is_planned_skip(&self) -> bool {
        planned_skip(self.kind, self.spec_json.as_value()).is_some()
    }

    fn valid_planned_skip(&self) -> bool {
        let spec = self.spec_json.as_value();
        let source = if self.kind == crate::types::JobKind::NixBuild {
            spec.get("flake_attr").is_some_and(serde_json::Value::is_string)
        } else {
            spec.get("ci_toml_step").and_then(serde_json::Value::as_str) == Some(self.name.as_str())
        };
        self.is_planned_skip()
            && self.depends_on.as_slice().is_empty()
            && source
            && spec.as_object().is_some_and(|fields| fields.len() == 2)
    }

    #[must_use]
    pub fn valid_step_policy(&self) -> bool {
        let spec = self.spec_json.as_value();
        if spec.get(SKIP_REASON_KEY).is_some() {
            return self.valid_planned_skip();
        }
        if let Some(retries) = spec.get("retries") {
            let Some(count @ 1..=3) = retries.as_i64() else {
                return false;
            };
            if i64::from(self.max_attempts.get()) != count + 1 {
                return false;
            }
        }
        if let Some(safe) = spec.get(crate::queries::retries::SAFE_TO_RETRY_KEY) {
            let Some(safe) = safe.as_bool() else {
                return false;
            };
            if !safe && self.max_attempts.get() > 1 {
                return false;
            }
        }
        let opt_ins: Vec<&serde_json::Value> = ["skip_if_newer_ready", "prepare"]
            .into_iter()
            .filter_map(|opt_in| spec.get(opt_in))
            .collect();
        if !opt_ins.is_empty() {
            if !opt_ins.into_iter().all(serde_json::Value::is_boolean) {
                return false;
            }
            let Some(secrets) = spec.get("secrets").and_then(serde_json::Value::as_array) else {
                return false;
            };
            if secrets.is_empty() || !secrets.iter().all(serde_json::Value::is_string) {
                return false;
            }
        } else if spec.get("allow_failure").is_none()
            && spec.get("when_status").is_none()
            && spec.get("retries").is_none()
        {
            return true;
        }
        let Ok(policy) = StepPolicy::parse(&self.spec_json) else {
            return false;
        };
        self.kind == crate::types::JobKind::Step
            && spec.get("ci_toml_step").and_then(serde_json::Value::as_str)
                == Some(self.name.as_str())
            && spec.get("command").is_none()
            && (policy.when != JobWhenStatus::OnFailure || !self.depends_on.as_slice().is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DependencyState {
    Pending,
    Passed,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DependencyDecision {
    Wait,
    Run,
    Block,
    Skip,
}

impl JobWhenStatus {
    fn decide(
        self,
        dependencies: &crate::types::ci::JobDependencies,
        states: &std::collections::BTreeMap<&str, DependencyState>,
    ) -> DependencyDecision {
        let mut pending = false;
        let mut failed = false;
        let mut skipped = false;
        for dep in dependencies.as_slice() {
            match states[dep.as_str()] {
                DependencyState::Pending => pending = true,
                DependencyState::Passed => {},
                DependencyState::Failed => failed = true,
                DependencyState::Skipped => skipped = true,
            }
        }
        match self {
            Self::OnSuccess if failed => DependencyDecision::Block,
            _ if pending => DependencyDecision::Wait,
            Self::OnSuccess if skipped => DependencyDecision::Skip,
            Self::OnFailure if !failed => DependencyDecision::Skip,
            _ => DependencyDecision::Run,
        }
    }
}

pub(super) fn terminal_run_state(
    trigger_event: crate::types::RunTriggerEvent,
    jobs: &[JobReconcileRow],
) -> Option<crate::types::RunState> {
    assert!(jobs.len() <= usize::from(RUN_JOBS_MAX));
    if jobs.iter().any(|job| !job.state.is_terminal()) {
        return None;
    }
    let partial_slot = trigger_event == crate::types::RunTriggerEvent::Schedule
        && jobs.iter().any(|job| job.state == crate::types::JobState::Incomplete)
        && jobs.iter().all(|job| {
            job.kind == crate::types::JobKind::Mutation && job.depends_on.as_slice().is_empty()
        });
    let successful = !jobs.is_empty()
        && jobs.iter().all(|job| match job.state {
            crate::types::JobState::Succeeded | crate::types::JobState::Incomplete => true,
            crate::types::JobState::Failed | crate::types::JobState::TimedOut => {
                job.policy.allow_failure
            },
            crate::types::JobState::Cancelled => partial_slot || job.condition_skipped.is_some(),
            _ => false,
        });
    Some(if successful {
        crate::types::RunState::Succeeded
    } else {
        crate::types::RunState::Failed
    })
}

async fn reconcile_run_state_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: RunRow,
    observed_flake_checks: Option<bool>,
    annotations: AnnotationsChange,
) -> Result<(RunRecord, Vec<TerminatedJobRef>), crate::Error> {
    let now = connection.now();
    let run_id = run_row.id;
    let trigger_event = run_row.trigger_event;
    if !run_row.state.is_started() {
        assert_ne!(
            run_row.state,
            crate::types::RunState::Succeeded,
            "cannot reconcile succeeded run {}",
            *run_id,
        );
        let run = update_reconciled_run_locked(
            connection,
            &run_row,
            observed_flake_checks,
            None,
            annotations,
        )
        .await?;
        return Ok((run, Vec::new()));
    }
    let mut jobs: Vec<JobReconcileRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .select(JobReconcileRow::as_select())
        .order(crate::schema::jobs::id.asc())
        .load_at_most(connection, RUN_JOBS_MAX)
        .await?;
    assert!(!jobs.is_empty(), "run {} has no jobs to reconcile", *run_id);
    let fail_fast_groups: std::collections::BTreeSet<String> = jobs
        .iter()
        .filter_map(|job| {
            let group = job.matrix_group.as_ref()?;
            let fail_fast = job.matrix_fail_fast.unwrap_or(false);
            let terminal_failure = job.state.is_terminal()
                && !matches!(
                    job.state,
                    crate::types::JobState::Succeeded
                        | crate::types::JobState::Incomplete
                        | crate::types::JobState::Cancelled
                );
            if fail_fast && terminal_failure && !job.policy.allow_failure {
                Some(group.as_str().to_owned())
            } else {
                None
            }
        })
        .collect();
    let mut cascade_cancelled = Vec::new();
    if !fail_fast_groups.is_empty() {
        let mut fail_fast_queued_ids = Vec::new();
        let mut fail_fast_active_ids = Vec::new();
        for job in &mut jobs {
            let in_failing_group = job
                .matrix_group
                .as_ref()
                .is_some_and(|group| fail_fast_groups.contains(group.as_str()));
            if !in_failing_group || job.state.is_terminal() {
                continue;
            }
            let worker = if job.state == crate::types::JobState::Queued {
                fail_fast_queued_ids.push(job.id);
                None
            } else {
                fail_fast_active_ids.push(job.id);
                job.worker_id
                    .map(|worker_id| TerminatedJobWorker { worker_id, started_at: job.started_at })
            };
            job.state = crate::types::JobState::Cancelled;
            cascade_cancelled.push(TerminatedJobRef {
                job_id: job.id,
                run_id,
                job_name: job.name.clone(),
                state: crate::types::TerminalJobState::Cancelled,
                failure_cause: None,
                worker,
                finished_at: now.get(),
                trigger_event,
                github_check_run_id: job.github_check_run_id,
            });
        }
        if !fail_fast_queued_ids.is_empty() {
            diesel::update(
                crate::schema::jobs::table
                    .filter(crate::schema::jobs::id.eq_any(&fail_fast_queued_ids))
                    .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued)),
            )
            .set((
                crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
                crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::condition_skipped.eq(None::<crate::types::Tautology>),
                crate::schema::jobs::finished_at.eq(Some(now.get())),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .execute_exact(connection, fail_fast_queued_ids.len())
            .await?;
        }
        if !fail_fast_active_ids.is_empty() {
            diesel::update(
                crate::schema::jobs::table
                    .filter(crate::schema::jobs::id.eq_any(&fail_fast_active_ids))
                    .filter(crate::schema::jobs::state.eq_any([
                        crate::types::JobState::Leased,
                        crate::types::JobState::Running,
                        crate::types::JobState::Stopping,
                    ])),
            )
            .set((
                crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
                crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
                crate::schema::jobs::finished_at.eq(Some(now.get())),
                crate::schema::jobs::updated_at.eq(now),
            ))
            .execute_exact(connection, fail_fast_active_ids.len())
            .await?;
        }
    }
    let edges = jobs.iter().map(|job| (job.name.as_str(), job.depends_on.as_slice())).collect();
    let order = dependency_order(&edges).ok_or_else(|| {
        crate::Error::Query(diesel::result::Error::DeserializationError(
            format!("run {} has invalid dependencies", *run_id).into(),
        ))
    })?;
    let by_name: std::collections::BTreeMap<_, _> =
        jobs.iter().map(|job| (job.name.as_str(), job)).collect();
    let mut states = std::collections::BTreeMap::new();
    for name in order {
        let job = by_name[name];
        let state = if job.state == crate::types::JobState::Queued {
            match job.policy.when.decide(&job.depends_on, &states) {
                DependencyDecision::Run | DependencyDecision::Wait => DependencyState::Pending,
                DependencyDecision::Skip => DependencyState::Skipped,
                DependencyDecision::Block => DependencyState::Failed,
            }
        } else {
            job.policy.outcome(job.state, job.condition_skipped.is_some())
        };
        states.insert(name, state);
    }
    let decisions: Vec<_> = jobs.iter().map(|job| states[job.name.as_str()]).collect();
    let mut blocked_ids = Vec::new();
    let mut skipped_ids = Vec::new();
    for (job, decision) in jobs.iter_mut().zip(decisions) {
        if job.state != crate::types::JobState::Queued {
            continue;
        }
        let failure_cause = match decision {
            DependencyState::Pending => continue,
            DependencyState::Skipped => {
                job.condition_skipped = Some(crate::types::Tautology);
                skipped_ids.push(job.id);
                None
            },
            DependencyState::Failed => {
                blocked_ids.push(job.id);
                Some(crate::types::FailureCause::Dependency)
            },
            DependencyState::Passed => unreachable!("a queued job has not passed"),
        };
        job.state = crate::types::JobState::Cancelled;
        cascade_cancelled.push(TerminatedJobRef {
            job_id: job.id,
            run_id,
            job_name: job.name.clone(),
            state: crate::types::TerminalJobState::Cancelled,
            failure_cause,
            worker: None,
            finished_at: now.get(),
            trigger_event,
            github_check_run_id: job.github_check_run_id,
        });
    }
    for (ids, skipped, failure_cause) in [
        (blocked_ids, None, Some(crate::types::FailureCause::Dependency)),
        (skipped_ids, Some(crate::types::Tautology), None),
    ] {
        if ids.is_empty() {
            continue;
        }
        diesel::update(
            crate::schema::jobs::table
                .filter(crate::schema::jobs::id.eq_any(&ids))
                .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued)),
        )
        .set((
            crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
            crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::condition_skipped.eq(skipped),
            crate::schema::jobs::failure_cause.eq(failure_cause),
            crate::schema::jobs::finished_at.eq(Some(now.get())),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .execute_exact(connection, ids.len())
        .await?;
    }
    let final_state = terminal_run_state(trigger_event, &jobs);
    let run = update_reconciled_run_locked(
        connection,
        &run_row,
        observed_flake_checks,
        final_state,
        annotations,
    )
    .await?;
    Ok((run, cascade_cancelled))
}

async fn update_reconciled_run_locked(
    connection: &mut crate::WriteConnection<'_>,
    run_row: &RunRow,
    observed_flake_checks: Option<bool>,
    final_state: Option<crate::types::RunState>,
    annotations: AnnotationsChange,
) -> Result<RunRecord, crate::Error> {
    if let Some(final_state) = final_state {
        assert!(run_row.state.is_started(), "only a started run can finish");
        assert!(final_state.is_terminal(), "a run finishes in a terminal state");
    }
    let now = connection.now();
    let next_version = next_run_version(run_row.version)?;
    let next_annotations_version = annotations.next_version(run_row.annotations_version)?;
    let next_flake_checks = run_row.root_flake_has_x86_64_linux_checks.or(observed_flake_checks);
    let updated: RunRow = diesel::update(
        crate::schema::runs::table
            .filter(crate::schema::runs::id.eq(run_row.id))
            .filter(crate::schema::runs::state.eq(run_row.state))
            .filter(crate::schema::runs::version.eq(run_row.version)),
    )
    .set((
        final_state.map(|state| {
            (
                crate::schema::runs::state.eq(state),
                crate::schema::runs::finished_at.eq(Some(now.get())),
            )
        }),
        crate::schema::runs::version.eq(next_version),
        crate::schema::runs::annotations_version.eq(next_annotations_version),
        crate::schema::runs::root_flake_has_x86_64_linux_checks.eq(next_flake_checks),
        crate::schema::runs::updated_at.eq(now),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;
    assert_eq!(updated.id, run_row.id);
    assert_eq!(updated.version, next_version);
    assert_eq!(updated.annotations_version, next_annotations_version);
    notify_run_changed(connection, run_row.id).await?;
    RunRecord::from_row(updated)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLogChunk {
    pub received_at: Option<time::OffsetDateTime>,
    pub job_id: crate::types::JobId,
    pub seq: crate::types::NonNegativeBigint,
    pub stream: crate::types::JobLogStream,
    pub data: crate::types::ci::JobLogChunkData,
    pub byte_offset: crate::types::NonNegativeInteger,
    pub created_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks)]
struct JobLogChunkRow {
    received_at: Option<time::OffsetDateTime>,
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
            received_at: row.received_at,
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
    database_schema::sql_functions::chunk_octet_length<crate::schema::job_log_chunks::data>;
type JobLogMaxSeq =
    database_schema::sql_functions::max_non_negative_bigint<crate::schema::job_log_chunks::seq>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks)]
struct JobLogTailMetaRow {
    seq: crate::types::NonNegativeBigint,
    byte_offset: crate::types::NonNegativeInteger,
    lease_id: Option<crate::types::LeaseId>,
    lease_offset: Option<crate::types::NonNegativeBigint>,
    #[diesel(
        select_expression = database_schema::sql_functions::chunk_octet_length(
            crate::schema::job_log_chunks::data
        )
    )]
    #[diesel(select_expression_type = JobLogChunkOctetLength)]
    data_len: i32,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks)]
struct JobLogLatestSeqRow {
    job_id: crate::types::JobId,
    #[diesel(
        select_expression = database_schema::sql_functions::max_non_negative_bigint(
            crate::schema::job_log_chunks::seq
        )
    )]
    #[diesel(select_expression_type = JobLogMaxSeq)]
    latest_seq: Option<crate::types::NonNegativeBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_log_chunks)]
struct PositionedLogChunkRow {
    lease_offset: Option<crate::types::NonNegativeBigint>,
    stream: crate::types::JobLogStream,
    data: crate::types::ci::JobLogChunkData,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct LogLeaseRow {
    state: crate::types::JobState,
    lease_expires_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogPosition {
    offset: crate::types::NonNegativeBigint,
    lost_before: crate::types::NonNegativeBigint,
}

impl LogPosition {
    #[must_use]
    pub fn try_new(offset: u64, lost_before: u64) -> Option<Self> {
        if lost_before > offset || i64::try_from(offset).ok()? > LOG_OFFSET_MAX {
            return None;
        }
        let stored = |value: u64| {
            i64::try_from(value)
                .ok()
                .and_then(|value| crate::types::NonNegativeBigint::try_from(value).ok())
        };
        Some(Self { offset: stored(offset)?, lost_before: stored(lost_before)? })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogChunkInput {
    pub received_at: Option<time::OffsetDateTime>,
    pub stream: crate::types::JobLogStream,
    pub data: crate::types::ci::JobLogChunkData,
    pub position: Option<LogPosition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppendedLogChunks {
    pub chunks_accepted: u64,
    pub chunks_stored: usize,
    pub last_seq: Option<crate::types::NonNegativeBigint>,
    pub total_bytes: crate::types::NonNegativeInteger,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogPositionRefusal {
    Gap { offset: i64, stored_end: i64 },
    Overlap { offset: i64, stored_end: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum AppendLogChunksOutcome {
    Appended(AppendedLogChunks),
    Refused(LogPositionRefusal),
    StaleLease,
}

struct NewLogChunk<'a> {
    received_at: Option<time::OffsetDateTime>,
    stream: crate::types::JobLogStream,
    data: std::borrow::Cow<'a, crate::types::ci::JobLogChunkData>,
    lease_offset: Option<crate::types::NonNegativeBigint>,
}

fn lost_log_notice(bytes: i64) -> crate::types::ci::JobLogChunkData {
    assert!(bytes > 0, "a notice reports lost bytes: {bytes}");
    let line = format!("[garimpo-worker] {bytes} bytes of log were lost to a failed upload\n");
    crate::types::ci::JobLogChunkData::try_new(line.into_bytes())
        .unwrap_or_else(|_| unreachable!("the notice is one short line"))
}

fn log_chunk_len(data: &crate::types::ci::JobLogChunkData) -> i32 {
    i32::try_from(data.as_bytes().len())
        .unwrap_or_else(|_| unreachable!("log chunk max size 65536 fits in i32"))
}

async fn holds_log_lease(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<bool, crate::Error> {
    let now = connection.now();
    let job: Option<LogLeaseRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .select(LogLeaseRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    Ok(job.is_some_and(|job| {
        matches!(
            job.state,
            crate::types::JobState::Leased
                | crate::types::JobState::Running
                | crate::types::JobState::Stopping
        ) && job.lease_expires_at.is_some_and(|expires_at| expires_at > now.get())
    }))
}

async fn stored_log_chunks(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    chunks: &[LogChunkInput],
    stored_end: i64,
) -> Result<std::collections::BTreeMap<i64, PositionedLogChunkRow>, crate::Error> {
    let repeated = || {
        chunks
            .iter()
            .filter_map(|chunk| chunk.position.map(|position| position.offset))
            .filter(|offset| **offset < stored_end)
    };
    let (Some(first), Some(last)) =
        (repeated().min_by_key(|offset| **offset), repeated().max_by_key(|offset| **offset))
    else {
        return Ok(std::collections::BTreeMap::new());
    };
    let rows: Vec<PositionedLogChunkRow> = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .filter(crate::schema::job_log_chunks::lease_id.eq(Some(lease_id)))
        .filter(crate::schema::job_log_chunks::lease_offset.ge(Some(first)))
        .filter(crate::schema::job_log_chunks::lease_offset.le(Some(last)))
        .select(PositionedLogChunkRow::as_select())
        .order(crate::schema::job_log_chunks::lease_offset.asc())
        .load_up_to(connection, LOG_CHUNKS_APPEND_MAX_NZ)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| row.lease_offset.map(|lease_offset| (*lease_offset, row)))
        .collect())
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
    if !holds_log_lease(connection, worker_id, job_id, lease_id).await? {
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
    let mut stored_end = last
        .as_ref()
        .filter(|prev| prev.lease_id == Some(lease_id))
        .and_then(|prev| prev.lease_offset.map(|offset| *offset + i64::from(prev.data_len)))
        .unwrap_or(0);
    let (mut last_seq, mut next_seq_raw, mut next_offset_raw) = match last {
        None => (None, 0_i64, 0_i32),
        Some(prev) => (
            Some(prev.seq),
            (*prev.seq).saturating_add(1),
            (*prev.byte_offset).saturating_add(prev.data_len),
        ),
    };
    let stored = stored_log_chunks(connection, job_id, lease_id, chunks, stored_end).await?;
    let mut new_chunks: Vec<NewLogChunk<'_>> = Vec::with_capacity(chunks.len());
    let mut new_bytes = 0_i32;
    let mut chunks_accepted = 0_u64;
    let mut truncated = false;
    for chunk in chunks {
        let mut notice = None;
        if let Some(position) = chunk.position {
            let offset = *position.offset;
            if offset < stored_end {
                let repeat = stored
                    .get(&offset)
                    .is_some_and(|row| row.stream == chunk.stream && row.data == chunk.data);
                if !repeat {
                    return Ok(AppendLogChunksOutcome::Refused(LogPositionRefusal::Overlap {
                        offset,
                        stored_end,
                    }));
                }
                chunks_accepted += 1;
                continue;
            }
            let missing = offset - stored_end;
            if missing > *position.lost_before {
                return Ok(AppendLogChunksOutcome::Refused(LogPositionRefusal::Gap {
                    offset,
                    stored_end,
                }));
            }
            notice = (missing > 0).then(|| lost_log_notice(missing));
        }
        let chunk_len = log_chunk_len(&chunk.data);
        let added = chunk_len + notice.as_ref().map_or(0, log_chunk_len);
        if next_offset_raw.saturating_add(new_bytes).saturating_add(added)
            > crate::types::ci::JOB_LOG_TOTAL_BYTES_MAX
        {
            truncated = true;
            break;
        }
        new_chunks.extend(notice.map(|data| NewLogChunk {
            received_at: None,
            stream: crate::types::JobLogStream::System,
            data: std::borrow::Cow::Owned(data),
            lease_offset: None,
        }));
        new_chunks.push(NewLogChunk {
            received_at: chunk.received_at,
            stream: chunk.stream,
            data: std::borrow::Cow::Borrowed(&chunk.data),
            lease_offset: chunk.position.map(|position| position.offset),
        });
        if let Some(position) = chunk.position {
            stored_end = *position.offset + i64::from(chunk_len);
        }
        new_bytes += added;
        chunks_accepted += 1;
    }
    let mut rows = Vec::with_capacity(new_chunks.len());
    for chunk in &new_chunks {
        let seq = crate::types::NonNegativeBigint::try_from(next_seq_raw)
            .unwrap_or_else(|_| unreachable!());
        let byte_offset = crate::types::NonNegativeInteger::try_from(next_offset_raw)
            .unwrap_or_else(|_| unreachable!());
        rows.push((
            crate::schema::job_log_chunks::job_id.eq(job_id),
            crate::schema::job_log_chunks::seq.eq(seq),
            crate::schema::job_log_chunks::stream.eq(chunk.stream),
            crate::schema::job_log_chunks::data.eq(chunk.data.as_ref()),
            crate::schema::job_log_chunks::byte_offset.eq(byte_offset),
            crate::schema::job_log_chunks::created_at.eq(now),
            crate::schema::job_log_chunks::received_at.eq(chunk.received_at),
            crate::schema::job_log_chunks::lease_id.eq(chunk.lease_offset.map(|_| lease_id)),
            crate::schema::job_log_chunks::lease_offset.eq(chunk.lease_offset),
        ));
        last_seq = Some(seq);
        next_seq_raw = next_seq_raw.saturating_add(1);
        next_offset_raw = next_offset_raw.saturating_add(log_chunk_len(&chunk.data));
    }
    let inserted = rows.len();
    if inserted > 0 {
        diesel::insert_into(crate::schema::job_log_chunks::table)
            .values(rows)
            .execute_exact(connection, inserted)
            .await?;
    }
    let total_bytes = crate::types::NonNegativeInteger::try_from(next_offset_raw)
        .unwrap_or_else(|_| unreachable!("byte offset is non-negative"));
    Ok(AppendLogChunksOutcome::Appended(AppendedLogChunks {
        chunks_accepted,
        chunks_stored: inserted,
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

mod log_retention {
    #[diesel::expression::functions::declare_sql_function]
    extern "SQL" {
        fn prune_expired_log_chunks(
            batch_size: crate::schema::sql_types::PositiveInteger,
        ) -> diesel::sql_types::Integer;
    }
}

pub async fn prune_expired_log_chunks(
    connection: &mut crate::WriteConnection<'_>,
    batch: std::num::NonZeroU16,
) -> Result<usize, crate::Error> {
    let limit = crate::types::PositiveInteger::try_from(i32::from(batch.get()))
        .unwrap_or_else(|_| unreachable!("a nonzero u16 is a positive integer"));
    let deleted: i32 =
        diesel::select(log_retention::prune_expired_log_chunks(limit)).load_one(connection).await?;
    assert!(deleted >= 0);
    assert!(deleted <= *limit);
    Ok(usize::try_from(deleted).unwrap_or_else(|_| unreachable!("deleted fits in u16")))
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

macro_rules! set_github_check_run_id_body {
    (
        $connection:expr,
        $id:expr,
        $check_run_id:expr,
        $table:expr,
        $id_col:expr,
        $check_run_col:expr,
        $updated_at_col:expr $(,)?
    ) => {{
        let now = $connection.now();
        let existing: Option<Option<crate::types::PositiveBigint>> = $table
            .filter($id_col.eq($id))
            .select($check_run_col)
            .for_update()
            .load_at_most_one($connection)
            .await?;
        match existing {
            None => Ok(SetCheckRunIdOutcome::NotFound),
            Some(Some(existing_id)) => Ok(SetCheckRunIdOutcome::AlreadySet(existing_id)),
            Some(None) => {
                diesel::update($table.filter($id_col.eq($id)).filter($check_run_col.is_null()))
                    .set(($check_run_col.eq(Some($check_run_id)), $updated_at_col.eq(now)))
                    .execute_one($connection)
                    .await?;
                Ok(SetCheckRunIdOutcome::Updated)
            },
        }
    }};
}

pub async fn set_job_github_check_run_id(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    check_run_id: crate::types::PositiveBigint,
) -> Result<SetCheckRunIdOutcome, crate::Error> {
    set_github_check_run_id_body!(
        connection,
        job_id,
        check_run_id,
        crate::schema::jobs::table,
        crate::schema::jobs::id,
        crate::schema::jobs::github_check_run_id,
        crate::schema::jobs::updated_at,
    )
}

pub async fn set_run_github_check_run_id(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    check_run_id: crate::types::PositiveBigint,
) -> Result<SetCheckRunIdOutcome, crate::Error> {
    set_github_check_run_id_body!(
        connection,
        run_id,
        check_run_id,
        crate::schema::runs::table,
        crate::schema::runs::id,
        crate::schema::runs::github_check_run_id,
        crate::schema::runs::updated_at,
    )
}

pub async fn is_job_terminal(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<bool, crate::Error> {
    let state: Option<crate::types::JobState> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(crate::schema::jobs::state)
        .load_at_most_one(connection)
        .await?;
    Ok(state.is_some_and(crate::types::JobState::is_terminal))
}

pub async fn is_run_terminal(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<bool, crate::Error> {
    let state: Option<crate::types::RunState> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(crate::schema::runs::state)
        .load_at_most_one(connection)
        .await?;
    Ok(state.is_some_and(crate::types::RunState::is_terminal))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCheckContext {
    pub project: crate::queries::ci_projects::Project,
    pub run: RunRecord,
    pub jobs: Vec<JobRecord>,
    pub deploy_waits: DeployWaits,
    pub wait_reasons: JobWaitReasons,
    pub earlier_attempts: crate::queries::retries::EarlierAttempts,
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
    Ok(Some(RunCheckContext {
        project,
        run: run_with_jobs.run,
        jobs: run_with_jobs.jobs,
        deploy_waits: run_with_jobs.deploy_waits,
        wait_reasons: run_with_jobs.wait_reasons,
        earlier_attempts: run_with_jobs.earlier_attempts,
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobCheckContext {
    pub project: crate::queries::ci_projects::Project,
    pub run: RunRecord,
    pub job: JobRecord,
    pub summary_json: serde_json::Value,
    pub test_report_json: Option<serde_json::Value>,
    pub waits_for_deploy_worker: bool,
    pub wait_reason: Option<String>,
    pub earlier_attempts: Vec<crate::queries::retries::EarlierAttempt>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct JobCheckRow {
    #[diesel(embed)]
    job: JobRow,
    summary_json: serde_json::Value,
}

pub async fn get_job_check_context(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<Option<JobCheckContext>, crate::Error> {
    let row: Option<JobCheckRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(JobCheckRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(JobCheckRow { job: job_row, summary_json }) = row else {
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
    let test_report_json = get_job_test_report(connection, job.id, job.attempt).await?;
    let waits_for_deploy_worker =
        !steps_waiting_for_deploy_worker(connection, std::slice::from_ref(&job)).await?.is_empty();
    let wait_reason = if matches!(job.lifecycle, JobLifecycle::Queued { .. }) {
        job_wait_reasons_for_records(connection, std::slice::from_ref(&job)).await?.remove(&job.id)
    } else {
        None
    };
    let earlier_attempts = crate::queries::retries::of_job(connection, job.id).await?;
    Ok(Some(JobCheckContext {
        project,
        run,
        job,
        summary_json,
        test_report_json,
        waits_for_deploy_worker,
        wait_reason,
        earlier_attempts,
    }))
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
    read_tail(connection, job_id, TailStart::FirstAttempt, max_bytes).await
}

#[derive(Debug, Clone, Copy)]
enum TailStart {
    FirstAttempt,
    Seq(crate::types::NonNegativeBigint),
    At(time::OffsetDateTime),
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct AttemptStartRow {
    attempt: crate::types::NonNegativeSmallint,
    first_log_seq: Option<crate::types::NonNegativeBigint>,
    started_at: Option<time::OffsetDateTime>,
}

pub async fn read_attempt_log_tail(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    max_bytes: usize,
) -> Result<LogTail, crate::Error> {
    let empty = LogTail { bytes: Vec::new(), truncated: false };
    let row: Option<AttemptStartRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(AttemptStartRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(row) = row else { return Ok(empty) };
    let start = match (row.first_log_seq, row.started_at) {
        (Some(first), _) => TailStart::Seq(first),
        (None, _) if *row.attempt <= 1 => TailStart::FirstAttempt,
        (None, Some(started_at)) => TailStart::At(started_at),
        (None, None) => return Ok(empty),
    };
    read_tail(connection, job_id, start, max_bytes).await
}

async fn read_tail(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    start: TailStart,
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
        let mut query = crate::schema::job_log_chunks::table
            .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
            .select(JobLogChunkRow::as_select())
            .order(crate::schema::job_log_chunks::seq.desc())
            .into_boxed();
        query = match start {
            TailStart::FirstAttempt => query,
            TailStart::Seq(first) => query.filter(crate::schema::job_log_chunks::seq.ge(first)),
            TailStart::At(at) => query.filter(crate::schema::job_log_chunks::created_at.ge(at)),
        };
        if let Some(cursor) = before_seq {
            query = query.filter(crate::schema::job_log_chunks::seq.lt(cursor));
        }
        let rows: Vec<JobLogChunkRow> = query.load_up_to(connection, page_size).await?;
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
#[diesel(table_name = crate::schema::jobs)]
pub struct FinishedTestJob {
    id: crate::types::JobId,
    attempt: crate::types::NonNegativeSmallint,
    run_id: crate::types::RunId,
    #[diesel(select_expression = crate::schema::runs::project_id)]
    #[diesel(select_expression_type = crate::schema::runs::project_id)]
    project_id: crate::types::ProjectId,
    name: crate::types::JobName,
    kind: crate::types::JobKind,
    required_arch: crate::types::WorkerArch,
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

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct MainTestJobRow {
    run_id: crate::types::RunId,
    reused_from_run_id: Option<crate::types::RunId>,
}

pub async fn earlier_main_test_jobs(
    connection: &mut crate::ReadConnection<'_>,
    job: &FinishedTestJob,
) -> Result<Vec<FinishedTestJob>, crate::Error> {
    let main = crate::types::GitRefName::try_from("refs/heads/main")
        .unwrap_or_else(|_| unreachable!("main is a valid branch ref"));
    let passed: Vec<MainTestJobRow> = crate::schema::runs::table
        .inner_join(
            crate::schema::jobs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::runs::project_id.eq(job.project_id))
        .filter(crate::schema::runs::ref_name.eq(main))
        .filter(crate::schema::runs::id.lt(job.run_id))
        .filter(crate::schema::jobs::name.eq(&job.name))
        .filter(crate::schema::jobs::kind.eq(job.kind))
        .filter(crate::schema::jobs::required_arch.eq(job.required_arch))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Succeeded))
        .filter(crate::schema::jobs::finished_at.le(job.started_at))
        .order(crate::schema::runs::id.desc())
        .select(MainTestJobRow::as_select())
        .load_up_to(connection, MAIN_TEST_JOBS_MAX)
        .await?;
    let ran_in: Vec<crate::types::RunId> =
        passed.iter().map(|row| row.reused_from_run_id.unwrap_or(row.run_id)).collect();
    let mut jobs: Vec<FinishedTestJob> = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::jobs::run_id.eq_any(&ran_in))
        .filter(crate::schema::jobs::name.eq(&job.name))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Succeeded))
        .filter(crate::schema::jobs::started_at.is_not_null())
        .select(FinishedTestJob::as_select())
        .load_at_most(connection, MAIN_TEST_JOBS_MAX.get())
        .await?;
    jobs.sort_by_key(|found| ran_in.iter().position(|run| *run == found.run_id));
    Ok(jobs)
}

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = crate::schema::job_test_reports)]
struct JobTestReportRow {
    report_json: serde_json::Value,
}

pub async fn get_job_test_report(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    attempt: crate::types::NonNegativeSmallint,
) -> Result<Option<serde_json::Value>, crate::Error> {
    let row: Option<JobTestReportRow> = crate::schema::job_test_reports::table
        .filter(crate::schema::job_test_reports::job_id.eq(job_id))
        .filter(crate::schema::job_test_reports::attempt.eq(attempt))
        .select(JobTestReportRow::as_select())
        .load_at_most_one(connection)
        .await?;
    Ok(row.map(|item| item.report_json))
}

pub async fn upsert_job_test_report(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    attempt: crate::types::NonNegativeSmallint,
    report_json: &serde_json::Value,
) -> Result<(), crate::Error> {
    assert!(report_json.is_object(), "job_test_reports.report_json must be a JSON object");
    assert!(*attempt > 0, "a leased job has started at least one attempt");
    let now = connection.now();
    diesel::insert_into(crate::schema::job_test_reports::table)
        .values((
            crate::schema::job_test_reports::job_id.eq(job_id),
            crate::schema::job_test_reports::attempt.eq(attempt),
            crate::schema::job_test_reports::report_json.eq(report_json),
            crate::schema::job_test_reports::updated_at.eq(now),
        ))
        .on_conflict((
            crate::schema::job_test_reports::job_id,
            crate::schema::job_test_reports::attempt,
        ))
        .do_update()
        .set((
            crate::schema::job_test_reports::report_json.eq(report_json),
            crate::schema::job_test_reports::updated_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
    Ok(())
}

pub async fn get_job_current_attempt(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<crate::types::NonNegativeSmallint, crate::Error> {
    crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(crate::schema::jobs::attempt)
        .load_one(connection)
        .await
}

async fn clear_job_annotations(
    connection: &mut crate::WriteConnection<'_>,
    jobs: &[crate::types::JobId],
) -> Result<AnnotationsChange, crate::Error> {
    assert_ne!(jobs.len(), 0, "clear_job_annotations requires at least one job");
    assert!(jobs.len() <= usize::from(RUN_JOBS_MAX), "clear_job_annotations exceeded RUN_JOBS_MAX");
    let max_deleted = jobs
        .len()
        .checked_mul(usize::from(RUN_ANNOTATIONS_PER_JOB_MAX))
        .unwrap_or_else(|| unreachable!("RUN_JOBS_MAX * RUN_ANNOTATIONS_PER_JOB_MAX fits usize"));
    let deleted = diesel::delete(
        crate::schema::run_annotations::table
            .filter(crate::schema::run_annotations::job_id.eq_any(jobs)),
    )
    .execute_at_most(connection, max_deleted)
    .await?;
    Ok(if deleted == 0 { AnnotationsChange::Unchanged } else { AnnotationsChange::Changed })
}

const RUN_ANNOTATION_BYTES_MAX: usize = 2 * 1024 * 1024;
pub const RUN_ANNOTATIONS_PER_JOB_MAX: u16 = 64;
pub const RUN_ANNOTATIONS_PER_RUN_MAX: u16 = 512;

const _: () = assert!(RUN_ANNOTATIONS_PER_JOB_MAX > 0);
const _: () = assert!(RUN_ANNOTATIONS_PER_JOB_MAX <= RUN_ANNOTATIONS_PER_RUN_MAX);
const _: () = assert!(RUN_ANNOTATION_BYTES_MAX >= crate::types::ANNOTATION_MARKDOWN_BYTES_MAX);

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = crate::schema::run_annotations)]
struct RunAnnotationRow {
    id: crate::types::RunAnnotationId,
    job_id: crate::types::JobId,
    context: crate::types::AnnotationContext,
    style: crate::types::AnnotationStyle,
    markdown: crate::types::AnnotationMarkdown,
    created_at: time::OffsetDateTime,
    updated_at: time::OffsetDateTime,
}

#[derive(diesel::Queryable, diesel::Selectable)]
#[diesel(table_name = crate::schema::run_annotations)]
struct RunAnnotationSizeRow {
    job_id: crate::types::JobId,
    context: crate::types::AnnotationContext,
    #[diesel(select_expression = database_schema::sql_functions::annotation_octet_length(
        crate::schema::run_annotations::markdown
    ))]
    #[diesel(select_expression_type = AnnotationOctetLength)]
    bytes: i32,
}

type AnnotationOctetLength = database_schema::sql_functions::annotation_octet_length<
    crate::schema::run_annotations::markdown,
>;

impl RunAnnotationRow {
    fn into_record(self, run_id: crate::types::RunId) -> RunAnnotationRecord {
        RunAnnotationRecord {
            id: self.id,
            run_id,
            job_id: self.job_id,
            context: self.context,
            style: self.style,
            markdown: self.markdown,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

pub async fn list_run_annotations(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Vec<RunAnnotationRecord>, crate::Error> {
    let rows: Vec<RunAnnotationRow> = crate::schema::run_annotations::table
        .inner_join(crate::schema::jobs::table)
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .select(RunAnnotationRow::as_select())
        .order(crate::schema::run_annotations::id.asc())
        .load_at_most(connection, RUN_ANNOTATIONS_PER_RUN_MAX)
        .await?;
    Ok(rows.into_iter().map(|row| row.into_record(run_id)).collect())
}

pub async fn get_run_annotations(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<RunAnnotationsSnapshot>, crate::Error> {
    let annotations_version: Option<crate::types::NonNegativeBigint> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(crate::schema::runs::annotations_version)
        .load_at_most_one(connection)
        .await?;
    let Some(annotations_version) = annotations_version else {
        return Ok(None);
    };
    let annotations = list_run_annotations(connection, run_id).await?;
    Ok(Some(RunAnnotationsSnapshot { annotations, annotations_version }))
}

async fn list_run_annotations_write(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Vec<RunAnnotationRecord>, crate::Error> {
    let rows: Vec<RunAnnotationRow> = crate::schema::run_annotations::table
        .inner_join(crate::schema::jobs::table)
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .select(RunAnnotationRow::as_select())
        .order(crate::schema::run_annotations::id.asc())
        .load_at_most(connection, RUN_ANNOTATIONS_PER_RUN_MAX)
        .await?;
    Ok(rows.into_iter().map(|row| row.into_record(run_id)).collect())
}

pub async fn upsert_run_annotations(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    inputs: &[UpsertRunAnnotationInput],
) -> Result<UpsertRunAnnotationsOutcome, crate::Error> {
    let Some(run_row) = lock_run_for_worker_lease(connection, worker_id, job_id, lease_id).await?
    else {
        return Ok(UpsertRunAnnotationsOutcome::StaleLease);
    };
    if run_row.state.is_terminal() {
        return Ok(UpsertRunAnnotationsOutcome::StaleLease);
    }
    let now = connection.now();
    let active: Option<crate::types::JobId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(worker_id))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::lease_expires_at.gt(now))
        .filter(crate::schema::jobs::state.eq_any(&[
            crate::types::JobState::Leased,
            crate::types::JobState::Running,
            crate::types::JobState::Stopping,
        ]))
        .select(crate::schema::jobs::id)
        .load_at_most_one(connection)
        .await?;
    let Some(active_job_id) = active else {
        return Ok(UpsertRunAnnotationsOutcome::StaleLease);
    };
    assert_eq!(active_job_id, job_id);

    if inputs.len() > usize::from(RUN_ANNOTATIONS_PER_JOB_MAX) {
        return Ok(UpsertRunAnnotationsOutcome::LimitExceeded);
    }
    let mut deduped: std::collections::BTreeMap<
        crate::types::AnnotationContext,
        &UpsertRunAnnotationInput,
    > = std::collections::BTreeMap::new();
    for item in inputs {
        deduped.insert(item.context.clone(), item);
    }
    if deduped.is_empty() {
        return Ok(UpsertRunAnnotationsOutcome::Stored(Vec::new()));
    }

    let existing: Vec<RunAnnotationSizeRow> = crate::schema::run_annotations::table
        .inner_join(crate::schema::jobs::table)
        .filter(crate::schema::jobs::run_id.eq(run_row.id))
        .select(RunAnnotationSizeRow::as_select())
        .load_at_most(connection, RUN_ANNOTATIONS_PER_RUN_MAX)
        .await?;
    let mut job_count = deduped.len();
    let mut run_count = job_count;
    let mut bytes: usize = deduped.values().map(|item| item.markdown.as_str().len()).sum();
    for row in existing {
        if row.job_id == job_id {
            if deduped.contains_key(&row.context) {
                continue;
            }
            job_count += 1;
        }
        run_count += 1;
        bytes += usize::try_from(row.bytes).unwrap_or_else(|_| unreachable!("positive length"));
    }
    if job_count > usize::from(RUN_ANNOTATIONS_PER_JOB_MAX)
        || run_count > usize::from(RUN_ANNOTATIONS_PER_RUN_MAX)
        || bytes > RUN_ANNOTATION_BYTES_MAX
    {
        return Ok(UpsertRunAnnotationsOutcome::LimitExceeded);
    }

    let expected = u16::try_from(deduped.len())
        .unwrap_or_else(|_| unreachable!("checked <= RUN_ANNOTATIONS_PER_JOB_MAX"));
    let values: Vec<_> = deduped
        .values()
        .map(|item| {
            (
                crate::schema::run_annotations::job_id.eq(job_id),
                crate::schema::run_annotations::context.eq(&item.context),
                crate::schema::run_annotations::style.eq(item.style),
                crate::schema::run_annotations::markdown.eq(&item.markdown),
                crate::schema::run_annotations::created_at.eq(now),
                crate::schema::run_annotations::updated_at.eq(now),
            )
        })
        .collect();
    let rows: Vec<RunAnnotationRow> = diesel::insert_into(crate::schema::run_annotations::table)
        .values(&values)
        .on_conflict((
            crate::schema::run_annotations::job_id,
            crate::schema::run_annotations::context,
        ))
        .do_update()
        .set((
            crate::schema::run_annotations::style
                .eq(diesel::upsert::excluded(crate::schema::run_annotations::style)),
            crate::schema::run_annotations::markdown
                .eq(diesel::upsert::excluded(crate::schema::run_annotations::markdown)),
            crate::schema::run_annotations::updated_at
                .eq(diesel::upsert::excluded(crate::schema::run_annotations::updated_at)),
        ))
        .returning(RunAnnotationRow::as_select())
        .get_exact(connection, expected)
        .await?;
    let mut stored = Vec::with_capacity(rows.len());
    for row in rows {
        assert_eq!(row.job_id, job_id);
        assert!(deduped.contains_key(&row.context));
        stored.push(row.into_record(run_row.id));
    }
    assert_eq!(stored.len(), deduped.len());
    let updated_run =
        bump_run_version_locked(connection, &run_row, AnnotationsChange::Changed).await?;
    assert_eq!(updated_run.id, run_row.id);
    Ok(UpsertRunAnnotationsOutcome::Stored(stored))
}

#[cfg(test)]
mod budget_selector_tests {
    fn job_id(id: i64) -> crate::types::JobId {
        crate::types::JobId::try_from(id).unwrap()
    }

    fn budget() -> crate::queries::ci_workers::WorkerBudget {
        crate::queries::ci_workers::WorkerBudget::try_from_raw(12_000, 10_000, Some(8), Some(2_048))
            .unwrap()
    }

    #[test]
    fn memory_floor_blocks_all_new_builds_including_oversized_solo() {
        let budget = budget();
        let candidates = [crate::queries::ci_runs::BudgetCandidate {
            id: job_id(1),
            expected_memory_mib: 15_000,
            expected_cores_millicores: 4_000,
            promoted_by_aging: false,
        }];
        let decision = crate::queries::ci_runs::select_budget_candidate(
            budget,
            12_000,
            2_047,
            &[],
            8,
            None,
            &candidates,
        );
        assert_eq!(
            decision,
            crate::queries::ci_runs::BudgetLeaseDecision::AtCapacity { next_reservation: None }
        );
    }

    #[test]
    fn oversized_job_runs_alone_when_idle_and_above_memory_floor() {
        let budget = budget();
        let candidates = [crate::queries::ci_runs::BudgetCandidate {
            id: job_id(1),
            expected_memory_mib: 15_000,
            expected_cores_millicores: 14_000,
            promoted_by_aging: false,
        }];
        let decision = crate::queries::ci_runs::select_budget_candidate(
            budget,
            8_000,
            4_000,
            &[],
            8,
            None,
            &candidates,
        );
        assert_eq!(
            decision,
            crate::queries::ci_runs::BudgetLeaseDecision::Lease {
                index: 0,
                next_reservation: None,
            }
        );

        let busy = [crate::queries::ci_runs::ActiveBuildFootprint {
            expected_memory_mib: 512,
            expected_cores_millicores: 1_000,
            observed_by_headroom: true,
        }];
        let blocked = crate::queries::ci_runs::select_budget_candidate(
            budget,
            12_000,
            12_000,
            &busy,
            8,
            None,
            &candidates,
        );
        assert_eq!(
            blocked,
            crate::queries::ci_runs::BudgetLeaseDecision::AtCapacity { next_reservation: None }
        );
    }

    #[test]
    fn bounded_backfill_reserves_head_after_four_skips_and_never_backfills_aged_non_high() {
        let budget = budget();
        let active = [crate::queries::ci_runs::ActiveBuildFootprint {
            expected_memory_mib: 6_000,
            expected_cores_millicores: 4_000,
            observed_by_headroom: true,
        }];
        let candidates = [
            crate::queries::ci_runs::BudgetCandidate {
                id: job_id(10),
                expected_memory_mib: 6_000,
                expected_cores_millicores: 4_000,
                promoted_by_aging: false,
            },
            crate::queries::ci_runs::BudgetCandidate {
                id: job_id(11),
                expected_memory_mib: 500,
                expected_cores_millicores: 500,
                promoted_by_aging: true,
            },
            crate::queries::ci_runs::BudgetCandidate {
                id: job_id(12),
                expected_memory_mib: 500,
                expected_cores_millicores: 500,
                promoted_by_aging: false,
            },
        ];
        let mut reservation = None;
        for expected_skips in 1..=4 {
            let decision = crate::queries::ci_runs::select_budget_candidate(
                budget,
                12_000,
                12_000,
                &active,
                8,
                reservation,
                &candidates,
            );
            let crate::queries::ci_runs::BudgetLeaseDecision::Lease { index, next_reservation } =
                decision
            else {
                panic!("expected backfill lease on skip {expected_skips}");
            };
            assert_eq!(index, 2, "must skip aged non-high candidate and pick non-aged job");
            let res = next_reservation.unwrap();
            assert_eq!(res.job_id, job_id(10));
            assert_eq!(*res.skips, expected_skips);
            reservation = next_reservation;
        }
        let reserved = crate::queries::ci_runs::select_budget_candidate(
            budget,
            12_000,
            12_000,
            &active,
            8,
            reservation,
            &candidates,
        );
        assert_eq!(
            reserved,
            crate::queries::ci_runs::BudgetLeaseDecision::AtCapacity {
                next_reservation: reservation,
            }
        );
        let cleared = crate::queries::ci_runs::select_budget_candidate(
            budget,
            12_000,
            12_000,
            &[],
            8,
            reservation,
            &candidates,
        );
        assert_eq!(
            cleared,
            crate::queries::ci_runs::BudgetLeaseDecision::Lease {
                index: 0,
                next_reservation: None,
            }
        );
    }

    #[test]
    fn unobserved_leases_deduct_from_live_headroom_until_observed() {
        let budget = budget();
        let unobserved = [crate::queries::ci_runs::ActiveBuildFootprint {
            expected_memory_mib: 3_000,
            expected_cores_millicores: 3_000,
            observed_by_headroom: false,
        }];
        let candidates = [crate::queries::ci_runs::BudgetCandidate {
            id: job_id(1),
            expected_memory_mib: 2_500,
            expected_cores_millicores: 2_000,
            promoted_by_aging: false,
        }];
        let blocked = crate::queries::ci_runs::select_budget_candidate(
            budget,
            8_000,
            7_000,
            &unobserved,
            8,
            None,
            &candidates,
        );
        assert_eq!(
            blocked,
            crate::queries::ci_runs::BudgetLeaseDecision::AtCapacity { next_reservation: None }
        );
        let observed = [crate::queries::ci_runs::ActiveBuildFootprint {
            expected_memory_mib: 3_000,
            expected_cores_millicores: 3_000,
            observed_by_headroom: true,
        }];
        let allowed = crate::queries::ci_runs::select_budget_candidate(
            budget,
            8_000,
            7_000,
            &observed,
            8,
            None,
            &candidates,
        );
        assert_eq!(
            allowed,
            crate::queries::ci_runs::BudgetLeaseDecision::Lease {
                index: 0,
                next_reservation: None,
            }
        );
    }

    #[test]
    fn compute_job_wait_reasons_covers_retry_backoff_and_lost_lease() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let lost_one = crate::types::ci::LostWorkers::parse(vec!["homelab-02".to_owned()]).unwrap();
        let lost_two = crate::types::ci::LostWorkers::parse(vec![
            "homelab-01".to_owned(),
            "homelab-02".to_owned(),
        ])
        .unwrap();
        let targets = [
            crate::queries::ci_runs::JobWaitTarget {
                id: job_id(1),
                kind: crate::types::JobKind::Step,
                state: crate::types::JobState::Queued,
                required_arch: crate::types::WorkerArch::X86_64,
                required_labels: crate::types::ci::Labels::empty(),
                is_deploy: false,
                retry_at: Some(now + time::Duration::seconds(42)),
                lost_on_workers: None,
            },
            crate::queries::ci_runs::JobWaitTarget {
                id: job_id(2),
                kind: crate::types::JobKind::Step,
                state: crate::types::JobState::Queued,
                required_arch: crate::types::WorkerArch::X86_64,
                required_labels: crate::types::ci::Labels::empty(),
                is_deploy: false,
                retry_at: None,
                lost_on_workers: Some(lost_one.clone()),
            },
            crate::queries::ci_runs::JobWaitTarget {
                id: job_id(3),
                kind: crate::types::JobKind::Step,
                state: crate::types::JobState::Queued,
                required_arch: crate::types::WorkerArch::X86_64,
                required_labels: crate::types::ci::Labels::empty(),
                is_deploy: false,
                retry_at: Some(now + time::Duration::seconds(125)),
                lost_on_workers: Some(lost_two),
            },
            crate::queries::ci_runs::JobWaitTarget {
                id: job_id(4),
                kind: crate::types::JobKind::Step,
                state: crate::types::JobState::Queued,
                required_arch: crate::types::WorkerArch::X86_64,
                required_labels: crate::types::ci::Labels::empty(),
                is_deploy: false,
                retry_at: Some(now - time::Duration::seconds(5)),
                lost_on_workers: None,
            },
        ];
        let reasons = crate::queries::ci_runs::compute_job_wait_reasons(
            &targets,
            &[],
            &[],
            &std::collections::BTreeSet::new(),
            now,
        );
        assert!(!reasons.contains_key(&job_id(2)));
        assert_eq!(
            reasons.get(&job_id(1)).map(String::as_str),
            Some("retry backoff — next attempt in 42s"),
        );
        assert_eq!(
            reasons.get(&job_id(3)).map(String::as_str),
            Some(
                "retry backoff — next attempt in 2m 05s \
                 (lost lease on homelab-01, homelab-02 — requeued 2/2, preferring fallback worker)"
            ),
        );
        assert!(!reasons.contains_key(&job_id(4)));
    }

    #[test]
    fn only_a_ready_job_waits_for_a_worker() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let name = |name: &str| crate::types::JobName::try_from(name.to_owned()).unwrap();
        let queued = |id| crate::queries::ci_runs::JobWaitTarget {
            id: job_id(id),
            kind: crate::types::JobKind::Step,
            state: crate::types::JobState::Queued,
            required_arch: crate::types::WorkerArch::X86_64,
            required_labels: crate::types::ci::Labels::empty(),
            is_deploy: false,
            retry_at: Some(now + time::Duration::seconds(30)),
            lost_on_workers: None,
        };
        let mut targets: Vec<crate::queries::ci_runs::JobWaitTarget> =
            (10..=16).map(queued).collect();
        targets[4].retry_at = None;
        targets[5].retry_at = None;
        targets[6].state = crate::types::JobState::Running;
        let unready = std::collections::BTreeMap::from([
            (job_id(10), crate::queries::ci_runs::UnreadyReason::RunHeld),
            (
                job_id(11),
                crate::queries::ci_runs::UnreadyReason::DependenciesUnfinished(vec![
                    name("build"),
                    name("lint"),
                ]),
            ),
            (job_id(12), crate::queries::ci_runs::UnreadyReason::SecretsRefused),
        ]);
        let mut placement = crate::queries::placement::PlacementWaits::default();
        placement.reasons.insert(job_id(13), "no free build slot on homelab-2".to_owned());
        placement.reasons.insert(job_id(14), "no free build slot on homelab-2".to_owned());

        let reasons = crate::queries::ci_runs::resolve_job_wait_reasons(
            &targets,
            &unready,
            &[],
            &[],
            placement,
            now,
        );

        let expected = [
            (job_id(10), "run is held — waiting for a person to release it"),
            (job_id(11), "waiting for jobs build, lint"),
            (job_id(12), "secrets are not allowed for this run"),
            (job_id(13), "retry backoff — next attempt in 30s"),
            (job_id(14), "no free build slot on homelab-2"),
            (job_id(15), "waiting for next worker poll"),
        ];
        let expected: std::collections::BTreeMap<_, _> =
            expected.map(|(id, reason)| (id, reason.to_owned())).into();
        assert_eq!(reasons, expected);
    }

    #[test]
    fn a_dependency_wait_names_a_few_jobs_and_counts_the_rest() {
        let names = |count: usize| -> Vec<crate::types::JobName> {
            (1..=count)
                .map(|index| crate::types::JobName::try_from(format!("check-{index}")).unwrap())
                .collect()
        };
        let describe = crate::queries::ci_runs::describe_dependency_wait;
        assert_eq!(describe(&[]), "waiting for upstream dependencies");
        assert_eq!(describe(&names(1)), "waiting for job check-1");
        let shown = "waiting for jobs check-1, check-2, check-3, check-4, check-5";
        assert_eq!(describe(&names(5)), shown);
        assert_eq!(describe(&names(7)), format!("{shown} and 2 more"));
    }
}

#[cfg(test)]
mod run_trigger_tests {
    #[test]
    fn run_trigger_and_recorded_run_trigger_accessors_cover_all_variants() {
        let sha: crate::types::Commit = "0123456789abcdef0123456789abcdef01234567".parse().unwrap();
        let pr = crate::types::PositiveInteger::try_from(42).unwrap();
        let inputs = crate::types::ci::RunInputs::empty();

        let push = crate::queries::ci_runs::RunTrigger::Push { base_sha: Some(sha) };
        assert_eq!(push.event(), crate::types::RunTriggerEvent::Push);
        assert_eq!(push.base_sha(), Some(&sha));
        assert_eq!(push.pr_number(), None);
        assert_eq!(push.inputs(), None);
        assert_eq!(push.pr_sender_is_bot(), None);

        let pull_request = crate::queries::ci_runs::RunTrigger::PullRequest {
            sender_is_bot: Some(true),
            pr_number: pr,
            base_sha: sha,
        };
        assert_eq!(pull_request.event(), crate::types::RunTriggerEvent::PullRequest);
        assert_eq!(pull_request.base_sha(), Some(&sha));
        assert_eq!(pull_request.pr_number(), Some(pr));
        assert_eq!(pull_request.inputs(), None);
        assert_eq!(pull_request.pr_sender_is_bot(), Some(true));

        let manual =
            crate::queries::ci_runs::RunTrigger::Manual { base_sha: None, inputs: inputs.clone() };
        assert_eq!(manual.event(), crate::types::RunTriggerEvent::Manual);
        assert_eq!(manual.base_sha(), None);
        assert_eq!(manual.pr_number(), None);
        assert_eq!(manual.inputs(), Some(&inputs));
        assert_eq!(manual.pr_sender_is_bot(), None);
        assert_eq!(manual.ci_schedule(), None);

        let ci_schedule = crate::queries::ci_runs::RunCiSchedule {
            name: Some(crate::types::NonEmptyText::try_from("nightly".to_owned()).unwrap()),
            cron_expression: crate::types::NonEmptyText::try_from("0 1 * * *".to_owned()).unwrap(),
        };
        let schedule = crate::queries::ci_runs::RunTrigger::Schedule {
            base_sha: Some(sha),
            ci_schedule: Some(ci_schedule.clone()),
        };
        assert_eq!(schedule.event(), crate::types::RunTriggerEvent::Schedule);
        assert_eq!(schedule.ci_schedule(), Some(&ci_schedule));
        assert_eq!(schedule.base_sha(), Some(&sha));
        assert_eq!(schedule.pr_number(), None);
        assert_eq!(schedule.inputs(), None);
        assert_eq!(schedule.pr_sender_is_bot(), None);

        let idle = crate::queries::ci_runs::RunTrigger::Idle { base_sha: None };
        assert_eq!(idle.event(), crate::types::RunTriggerEvent::Idle);
        assert_eq!(idle.base_sha(), None);
        assert_eq!(idle.pr_number(), None);
        assert_eq!(idle.inputs(), None);
        assert_eq!(idle.pr_sender_is_bot(), None);

        let rec_push = crate::queries::ci_runs::RecordedRunTrigger::Push { base_sha: Some(sha) };
        assert_eq!(rec_push.event(), crate::types::RunTriggerEvent::Push);
        assert_eq!(rec_push.base_sha(), Some(&sha));
        assert_eq!(rec_push.pr_number(), None);
        assert_eq!(rec_push.inputs(), None);
        assert_eq!(rec_push.pr_sender_is_bot(), None);
        assert!(!rec_push.pr_prior_human_push());

        let rec_pr_bot = crate::queries::ci_runs::RecordedRunTrigger::PullRequest {
            sender: crate::queries::ci_runs::RecordedPullRequestSender::Bot {
                prior_human_push: true,
            },
            pr_number: pr,
            base_sha: sha,
        };
        assert_eq!(rec_pr_bot.event(), crate::types::RunTriggerEvent::PullRequest);
        assert_eq!(rec_pr_bot.base_sha(), Some(&sha));
        assert_eq!(rec_pr_bot.pr_number(), Some(pr));
        assert_eq!(rec_pr_bot.inputs(), None);
        assert_eq!(rec_pr_bot.pr_sender_is_bot(), Some(true));
        assert!(rec_pr_bot.pr_prior_human_push());

        let rec_pr_human = crate::queries::ci_runs::RecordedRunTrigger::PullRequest {
            sender: crate::queries::ci_runs::RecordedPullRequestSender::Human,
            pr_number: pr,
            base_sha: sha,
        };
        assert_eq!(rec_pr_human.pr_sender_is_bot(), Some(false));
        assert!(!rec_pr_human.pr_prior_human_push());

        let rec_pr_unknown = crate::queries::ci_runs::RecordedRunTrigger::PullRequest {
            sender: crate::queries::ci_runs::RecordedPullRequestSender::Unknown {
                prior_human_push: true,
            },
            pr_number: pr,
            base_sha: sha,
        };
        assert_eq!(rec_pr_unknown.pr_sender_is_bot(), None);
        assert!(rec_pr_unknown.pr_prior_human_push());

        let rec_manual = crate::queries::ci_runs::RecordedRunTrigger::Manual {
            base_sha: None,
            inputs: inputs.clone(),
        };
        assert_eq!(rec_manual.event(), crate::types::RunTriggerEvent::Manual);
        assert_eq!(rec_manual.base_sha(), None);
        assert_eq!(rec_manual.pr_number(), None);
        assert_eq!(rec_manual.inputs(), Some(&inputs));
        assert_eq!(rec_manual.pr_sender_is_bot(), None);
        assert!(!rec_manual.pr_prior_human_push());

        let rec_schedule = crate::queries::ci_runs::RecordedRunTrigger::Schedule {
            base_sha: Some(sha),
            ci_schedule: None,
        };
        assert_eq!(rec_schedule.ci_schedule(), None);
        assert_eq!(rec_schedule.event(), crate::types::RunTriggerEvent::Schedule);
        assert_eq!(rec_schedule.base_sha(), Some(&sha));
        assert_eq!(rec_schedule.pr_number(), None);
        assert_eq!(rec_schedule.inputs(), None);
        assert_eq!(rec_schedule.pr_sender_is_bot(), None);
        assert!(!rec_schedule.pr_prior_human_push());

        let rec_idle = crate::queries::ci_runs::RecordedRunTrigger::Idle { base_sha: None };
        assert_eq!(rec_idle.event(), crate::types::RunTriggerEvent::Idle);
        assert_eq!(rec_idle.base_sha(), None);
        assert_eq!(rec_idle.pr_number(), None);
        assert_eq!(rec_idle.inputs(), None);
        assert_eq!(rec_idle.pr_sender_is_bot(), None);
        assert!(!rec_idle.pr_prior_human_push());
    }
}
