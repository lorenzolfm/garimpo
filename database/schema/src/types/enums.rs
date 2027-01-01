#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownEnumValue {
    enum_name: &'static str,
    value: String,
}

impl std::fmt::Display for UnknownEnumValue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "unknown {} value {:?}", self.enum_name, self.value)
    }
}

impl std::error::Error for UnknownEnumValue {}

pub(crate) fn unknown_enum_value(enum_name: &'static str, value: &str) -> UnknownEnumValue {
    UnknownEnumValue { enum_name, value: value.to_owned() }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WorkerStatus)]
pub enum WorkerStatus {
    Online,
    Offline,
    Draining,
    Revoked,
    Gated,
}

impl WorkerStatus {
    pub const ALL: &[Self] =
        &[Self::Online, Self::Offline, Self::Draining, Self::Revoked, Self::Gated];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Offline => "offline",
            Self::Draining => "draining",
            Self::Revoked => "revoked",
            Self::Gated => "gated",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(WorkerStatus as "worker_status" over WorkerStatus);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WorkerGateKind)]
pub enum WorkerGateKind {
    Disk,
    Inhibit,
    Power,
    Idle,
    TimeWindow,
    Process,
    Gpu,
    Memory,
    ConflictUnit,
    Custom,
    Pressure,
}

impl WorkerGateKind {
    pub const ALL: &[Self] = &[
        Self::Disk,
        Self::Inhibit,
        Self::Power,
        Self::Idle,
        Self::TimeWindow,
        Self::Process,
        Self::Gpu,
        Self::Memory,
        Self::ConflictUnit,
        Self::Custom,
        Self::Pressure,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disk => "disk",
            Self::Inhibit => "inhibit",
            Self::Power => "power",
            Self::Idle => "idle",
            Self::TimeWindow => "time_window",
            Self::Process => "process",
            Self::Gpu => "gpu",
            Self::Memory => "memory",
            Self::ConflictUnit => "conflict_unit",
            Self::Custom => "custom",
            Self::Pressure => "pressure",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    WorkerGateKind as "worker_gate_kind" over WorkerGateKind
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WorkerOwnerBudget)]
pub enum WorkerOwnerBudget {
    Away,
    Present,
    Suspended,
}

impl WorkerOwnerBudget {
    pub const ALL: &[Self] = &[Self::Away, Self::Present, Self::Suspended];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Away => "away",
            Self::Present => "present",
            Self::Suspended => "suspended",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    WorkerOwnerBudget as "worker_owner_budget" over WorkerOwnerBudget
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WorkerOs)]
pub enum WorkerOs {
    Linux,
    Darwin,
}

impl WorkerOs {
    const ALL: &[Self] = &[Self::Linux, Self::Darwin];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Darwin => "darwin",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(WorkerOs as "worker_os" over WorkerOs);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WorkerArch)]
pub enum WorkerArch {
    X86_64,
    Aarch64,
    I686,
}

impl WorkerArch {
    const ALL: &[Self] = &[Self::X86_64, Self::Aarch64, Self::I686];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
            Self::I686 => "i686",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(WorkerArch as "worker_arch" over WorkerArch);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::CommitPusher)]
pub enum CommitPusher {
    Person,
    Bot,
    Unknown,
}

impl CommitPusher {
    const ALL: &[Self] = &[Self::Person, Self::Bot, Self::Unknown];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Bot => "bot",
            Self::Unknown => "unknown",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(CommitPusher as "commit_pusher" over CommitPusher);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WorkerCodeRule)]
pub enum WorkerCodeRule {
    AnyRun,
    PersonPushed,
    NamedProjects,
}

impl WorkerCodeRule {
    const ALL: &[Self] = &[Self::AnyRun, Self::PersonPushed, Self::NamedProjects];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AnyRun => "any_run",
            Self::PersonPushed => "person_pushed",
            Self::NamedProjects => "named_projects",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    WorkerCodeRule as "worker_code_rule" over WorkerCodeRule
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::ProjectVisibility)]
pub enum ProjectVisibility {
    Public,
    Private,
}

impl ProjectVisibility {
    const ALL: &[Self] = &[Self::Public, Self::Private];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    ProjectVisibility as "project_visibility" over ProjectVisibility
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::ProjectMode)]
pub enum ProjectMode {
    Gate,
    Shadow,
}

impl ProjectMode {
    pub const ALL: &[Self] = &[Self::Gate, Self::Shadow];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Shadow => "shadow",
        }
    }

    #[must_use]
    pub const fn is_shadow(self) -> bool {
        matches!(self, Self::Shadow)
    }

    #[must_use]
    pub const fn from_stored(stored: Option<Self>) -> Self {
        match stored {
            Some(mode) => mode,
            None => Self::Gate,
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(ProjectMode as "project_mode" over ProjectMode);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::RunTriggerEvent)]
pub enum RunTriggerEvent {
    Push,
    PullRequest,
    Manual,
    Schedule,
    Idle,
}

impl RunTriggerEvent {
    pub const ALL: &[Self] =
        &[Self::Push, Self::PullRequest, Self::Manual, Self::Schedule, Self::Idle];

    pub const GITHUB_WEBHOOK: [Self; 2] = [Self::Push, Self::PullRequest];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::PullRequest => "pull_request",
            Self::Manual => "manual",
            Self::Schedule => "schedule",
            Self::Idle => "idle",
        }
    }

    #[must_use]
    pub const fn is_github_webhook(self) -> bool {
        matches!(self, Self::Push | Self::PullRequest)
    }

    const fn same_variant(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Push, Self::Push)
                | (Self::PullRequest, Self::PullRequest)
                | (Self::Manual, Self::Manual)
                | (Self::Schedule, Self::Schedule)
                | (Self::Idle, Self::Idle)
        )
    }
}

const _: () = {
    let mut webhook_count: usize = 0;
    let mut index: usize = 0;
    while index < RunTriggerEvent::ALL.len() {
        let variant = RunTriggerEvent::ALL[index];
        let mut in_list = false;
        let mut list_index: usize = 0;
        while list_index < RunTriggerEvent::GITHUB_WEBHOOK.len() {
            if RunTriggerEvent::GITHUB_WEBHOOK[list_index].same_variant(variant) {
                in_list = true;
            }
            list_index += 1;
        }
        assert!(in_list == variant.is_github_webhook());
        if variant.is_github_webhook() {
            webhook_count += 1;
        }
        index += 1;
    }
    assert!(webhook_count == RunTriggerEvent::GITHUB_WEBHOOK.len());
};

crate::types::diesel_macros::impl_sql_enum!(
    RunTriggerEvent as "run_trigger_event" over RunTriggerEvent
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::CiScheduleSkipReason)]
pub enum CiScheduleSkipReason {
    ProjectDisabled,
    AppNotInstalled,
    MissingBranchHead,
}

impl CiScheduleSkipReason {
    pub const ALL: &[Self] =
        &[Self::ProjectDisabled, Self::AppNotInstalled, Self::MissingBranchHead];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProjectDisabled => "project_disabled",
            Self::AppNotInstalled => "app_not_installed",
            Self::MissingBranchHead => "missing_branch_head",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    CiScheduleSkipReason as "ci_schedule_skip_reason" over CiScheduleSkipReason
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WebhookRole)]
pub enum WebhookRole {
    Primary,
    Rerun,
    Independent,
}

impl WebhookRole {
    const ALL: &[Self] = &[Self::Primary, Self::Rerun, Self::Independent];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Rerun => "rerun",
            Self::Independent => "independent",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(WebhookRole as "webhook_role" over WebhookRole);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::RunState)]
pub enum RunState {
    Held,
    Pending,
    Waiting,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl RunState {
    const ALL: &[Self] = &[
        Self::Held,
        Self::Pending,
        Self::Waiting,
        Self::Running,
        Self::Succeeded,
        Self::Failed,
        Self::Cancelled,
    ];

    pub const UNFINISHED: [Self; 4] = [Self::Held, Self::Pending, Self::Waiting, Self::Running];
    pub const ACTIVE: [Self; 3] = [Self::Pending, Self::Waiting, Self::Running];
    pub const STARTED: [Self; 2] = [Self::Waiting, Self::Running];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Held => "held",
            Self::Pending => "pending",
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        match self {
            Self::Held | Self::Pending | Self::Waiting | Self::Running => false,
            Self::Succeeded | Self::Failed | Self::Cancelled => true,
        }
    }

    #[must_use]
    pub const fn is_started(self) -> bool {
        matches!(self, Self::Waiting | Self::Running)
    }
}

crate::types::diesel_macros::impl_sql_enum!(RunState as "run_state" over RunState);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::RunCancelReason)]
pub enum RunCancelReason {
    UserRequested,
    Superseded,
    Timeout,
    Untrusted,
}

impl RunCancelReason {
    const ALL: &[Self] = &[Self::UserRequested, Self::Superseded, Self::Timeout, Self::Untrusted];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserRequested => "user_requested",
            Self::Superseded => "superseded",
            Self::Timeout => "timeout",
            Self::Untrusted => "untrusted",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    RunCancelReason as "run_cancel_reason" over RunCancelReason
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::JobKind)]
pub enum JobKind {
    NixEval,
    NixBuild,
    Step,
    Fuzz,
    Mutation,
}

impl JobKind {
    pub const ALL: &[Self] =
        &[Self::NixEval, Self::NixBuild, Self::Step, Self::Fuzz, Self::Mutation];
    pub const CI: [Self; 3] = [Self::NixEval, Self::NixBuild, Self::Step];
    pub const BATCH: [Self; 2] = [Self::Fuzz, Self::Mutation];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NixEval => "nix_eval",
            Self::NixBuild => "nix_build",
            Self::Step => "step",
            Self::Fuzz => "fuzz",
            Self::Mutation => "mutation",
        }
    }

    #[must_use]
    pub const fn is_batch(self) -> bool {
        matches!(self, Self::Fuzz | Self::Mutation)
    }

    #[must_use]
    const fn same(left: Self, right: Self) -> bool {
        match (left, right) {
            (Self::NixEval, Self::NixEval)
            | (Self::NixBuild, Self::NixBuild)
            | (Self::Step, Self::Step)
            | (Self::Fuzz, Self::Fuzz)
            | (Self::Mutation, Self::Mutation) => true,
            (Self::NixEval | Self::NixBuild | Self::Step | Self::Fuzz | Self::Mutation, _) => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobKinds {
    kinds: [JobKind; JobKind::ALL.len()],
    len: u8,
}

impl JobKinds {
    pub const BUILD: Self = Self::from_const(&[JobKind::NixBuild, JobKind::Step]);

    #[must_use]
    pub const fn from_const(kinds: &[JobKind]) -> Self {
        assert!(!kinds.is_empty(), "job kinds must not be empty");
        assert!(kinds.len() <= JobKind::ALL.len(), "too many job kinds");
        let mut stored = [JobKind::NixEval; JobKind::ALL.len()];
        let mut index = 0;
        let mut len: u8 = 0;
        while index < kinds.len() {
            let candidate = kinds[index];
            let mut prior = 0;
            while prior < index {
                assert!(!JobKind::same(stored[prior], candidate), "duplicate job kind");
                prior += 1;
            }
            stored[index] = candidate;
            index += 1;
            len += 1;
        }
        assert!(len > 0);
        Self { kinds: stored, len }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[JobKind] {
        let len = usize::from(self.len);
        assert!(len > 0);
        assert!(len <= self.kinds.len());
        &self.kinds[..len]
    }

    #[must_use]
    pub fn contains(&self, kind: JobKind) -> bool {
        self.as_slice().contains(&kind)
    }
}

crate::types::diesel_macros::impl_sql_enum!(JobKind as "job_kind" over JobKind);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::JobLeaseLane)]
pub enum JobLeaseLane {
    Build,
    NixEval,
    CachedBuild,
    Batch,
}

impl JobLeaseLane {
    pub const ALL: &[Self] = &[Self::Build, Self::NixEval, Self::CachedBuild, Self::Batch];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::NixEval => "nix_eval",
            Self::CachedBuild => "cached_build",
            Self::Batch => "batch",
        }
    }

    #[must_use]
    pub const fn allows_kind(self, kind: JobKind) -> bool {
        match self {
            Self::NixEval => matches!(kind, JobKind::NixEval),
            Self::CachedBuild => matches!(kind, JobKind::NixBuild),
            Self::Batch => matches!(kind, JobKind::Fuzz | JobKind::Mutation),
            Self::Build => matches!(kind, JobKind::NixEval | JobKind::NixBuild | JobKind::Step),
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(JobLeaseLane as "job_lease_lane" over JobLeaseLane);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::JobState)]
pub enum JobState {
    Queued,
    Leased,
    Running,
    Stopping,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    WorkerLost,
    Crashed,
    Incomplete,
    Preempted,
}

impl JobState {
    pub const ALL: &[Self] = &[
        Self::Queued,
        Self::Leased,
        Self::Running,
        Self::Stopping,
        Self::Succeeded,
        Self::Failed,
        Self::Cancelled,
        Self::TimedOut,
        Self::WorkerLost,
        Self::Crashed,
        Self::Incomplete,
        Self::Preempted,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Leased => "leased",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed_out",
            Self::WorkerLost => "worker_lost",
            Self::Crashed => "crashed",
            Self::Incomplete => "incomplete",
            Self::Preempted => "preempted",
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        self.as_terminal().is_some()
    }

    #[must_use]
    pub const fn is_step_failure(self) -> bool {
        matches!(self, Self::Failed | Self::TimedOut)
    }

    #[must_use]
    pub const fn ended_without_success(self) -> bool {
        self.is_terminal() && !matches!(self, Self::Succeeded)
    }

    #[must_use]
    pub const fn as_terminal(self) -> Option<TerminalJobState> {
        match self {
            Self::Queued | Self::Leased | Self::Running | Self::Stopping => None,
            Self::Succeeded => Some(TerminalJobState::Succeeded),
            Self::Failed => Some(TerminalJobState::Failed),
            Self::Cancelled => Some(TerminalJobState::Cancelled),
            Self::TimedOut => Some(TerminalJobState::TimedOut),
            Self::WorkerLost => Some(TerminalJobState::WorkerLost),
            Self::Crashed => Some(TerminalJobState::Crashed),
            Self::Incomplete => Some(TerminalJobState::Incomplete),
            Self::Preempted => Some(TerminalJobState::Preempted),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TerminalJobState {
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    WorkerLost,
    Crashed,
    Incomplete,
    Preempted,
}

impl TerminalJobState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.into_job_state().as_str()
    }

    #[must_use]
    pub const fn into_job_state(self) -> JobState {
        match self {
            Self::Succeeded => JobState::Succeeded,
            Self::Failed => JobState::Failed,
            Self::Cancelled => JobState::Cancelled,
            Self::TimedOut => JobState::TimedOut,
            Self::WorkerLost => JobState::WorkerLost,
            Self::Crashed => JobState::Crashed,
            Self::Incomplete => JobState::Incomplete,
            Self::Preempted => JobState::Preempted,
        }
    }
}

impl From<TerminalJobState> for JobState {
    fn from(state: TerminalJobState) -> Self {
        state.into_job_state()
    }
}

crate::types::diesel_macros::impl_sql_enum!(JobState as "job_state" over JobState);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::JobFailureCause)]
pub enum FailureCause {
    Code,
    Deploy,
    Infrastructure,
    Network,
    Timeout,
    Unknown,
    Dependency,
}

impl FailureCause {
    pub const ALL: &[Self] = &[
        Self::Code,
        Self::Deploy,
        Self::Infrastructure,
        Self::Network,
        Self::Timeout,
        Self::Unknown,
        Self::Dependency,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Deploy => "deploy",
            Self::Infrastructure => "infrastructure",
            Self::Network => "network",
            Self::Timeout => "timeout",
            Self::Unknown => "unknown",
            Self::Dependency => "dependency",
        }
    }

    #[must_use]
    pub const fn fits(self, state: JobState) -> bool {
        match state {
            JobState::Failed => true,
            JobState::TimedOut => matches!(self, Self::Timeout),
            JobState::Crashed => matches!(self, Self::Code),
            JobState::Preempted => matches!(self, Self::Infrastructure),
            JobState::WorkerLost => matches!(self, Self::Infrastructure | Self::Network),
            JobState::Cancelled => matches!(self, Self::Dependency),
            JobState::Queued
            | JobState::Leased
            | JobState::Running
            | JobState::Stopping
            | JobState::Succeeded
            | JobState::Incomplete => false,
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    FailureCause as "job_failure_cause" over JobFailureCause
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::JobRetryKind)]
pub enum RetryKind {
    Automatic,
    Setting,
    Manual,
    GivenBack,
}

impl RetryKind {
    pub const ALL: &[Self] = &[Self::Automatic, Self::Setting, Self::Manual, Self::GivenBack];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Setting => "setting",
            Self::Manual => "manual",
            Self::GivenBack => "given_back",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(RetryKind as "job_retry_kind" over JobRetryKind);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::JobLogStream)]
pub enum JobLogStream {
    Stdout,
    Stderr,
    System,
}

impl JobLogStream {
    const ALL: &[Self] = &[Self::Stdout, Self::Stderr, Self::System];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
            Self::System => "system",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(JobLogStream as "job_log_stream" over JobLogStream);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::ArtifactKind)]
pub enum ArtifactKind {
    Crash,
    CorpusSummary,
    MutationReport,
    JunitReport,
    StepArtifact,
}

impl ArtifactKind {
    const ALL: &[Self] = &[
        Self::Crash,
        Self::CorpusSummary,
        Self::MutationReport,
        Self::JunitReport,
        Self::StepArtifact,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::CorpusSummary => "corpus_summary",
            Self::MutationReport => "mutation_report",
            Self::JunitReport => "junit_report",
            Self::StepArtifact => "step_artifact",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(ArtifactKind as "artifact_kind" over ArtifactKind);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::WebhookDeliveryStatus)]
pub enum WebhookDeliveryStatus {
    Accepted,
    Deduplicated,
    Duplicate,
    Ignored,
    Rejected,
    BadRequest,
    InvalidSignature,
}

impl WebhookDeliveryStatus {
    pub const ALL: &[Self] = &[
        Self::Accepted,
        Self::Deduplicated,
        Self::Duplicate,
        Self::Ignored,
        Self::Rejected,
        Self::BadRequest,
        Self::InvalidSignature,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Deduplicated => "deduplicated",
            Self::Duplicate => "duplicate",
            Self::Ignored => "ignored",
            Self::Rejected => "rejected",
            Self::BadRequest => "bad_request",
            Self::InvalidSignature => "invalid_signature",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    WebhookDeliveryStatus as "webhook_delivery_status" over WebhookDeliveryStatus
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::AnnotationStyle)]
pub enum AnnotationStyle {
    Info,
    Success,
    Warning,
    Error,
}

impl AnnotationStyle {
    pub const ALL: &[Self] = &[Self::Info, Self::Success, Self::Warning, Self::Error];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    AnnotationStyle as "annotation_style" over AnnotationStyle
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::PullRequestState)]
pub enum PullRequestState {
    Open,
    Merged,
    Closed,
}

impl PullRequestState {
    pub const ALL: &[Self] = &[Self::Open, Self::Merged, Self::Closed];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }
}

crate::types::diesel_macros::impl_sql_enum!(
    PullRequestState as "pull_request_state" over PullRequestState
);

crate::types::diesel_macros::sql_enum! {
    pub OutboxKind as crate::schema::sql_types::OutboxKind, "an", "outbox_kind" {
        Expiring => "expiring",
        Lasting => "lasting",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_domain_enums_round_trip_through_str_and_reject_unknown() {
        for status in crate::types::enums::WorkerStatus::ALL {
            assert_eq!(status.as_str().parse(), Ok(*status));
        }
        for os in crate::types::enums::WorkerOs::ALL {
            assert_eq!(os.as_str().parse(), Ok(*os));
        }
        for arch in crate::types::enums::WorkerArch::ALL {
            assert_eq!(arch.as_str().parse(), Ok(*arch));
        }
        for pusher in crate::types::enums::CommitPusher::ALL {
            assert_eq!(pusher.as_str().parse(), Ok(*pusher));
        }
        for rule in crate::types::enums::WorkerCodeRule::ALL {
            assert_eq!(rule.as_str().parse(), Ok(*rule));
        }
        for vis in crate::types::enums::ProjectVisibility::ALL {
            assert_eq!(vis.as_str().parse(), Ok(*vis));
        }
        for mode in crate::types::enums::ProjectMode::ALL {
            assert_eq!(mode.as_str().parse(), Ok(*mode));
        }
        assert!(!crate::types::enums::ProjectMode::Gate.is_shadow());
        assert!(crate::types::enums::ProjectMode::Shadow.is_shadow());
        assert_eq!(
            crate::types::enums::ProjectMode::from_stored(None),
            crate::types::enums::ProjectMode::Gate
        );
        assert_eq!(
            crate::types::enums::ProjectMode::from_stored(Some(
                crate::types::enums::ProjectMode::Shadow
            )),
            crate::types::enums::ProjectMode::Shadow
        );
        for event in crate::types::enums::RunTriggerEvent::ALL {
            assert_eq!(event.as_str().parse(), Ok(*event));
        }
        for reason in crate::types::enums::CiScheduleSkipReason::ALL {
            assert_eq!(reason.as_str().parse(), Ok(*reason));
        }
        for state in crate::types::enums::RunState::ALL {
            assert_eq!(state.as_str().parse(), Ok(*state));
        }
        for reason in crate::types::enums::RunCancelReason::ALL {
            assert_eq!(reason.as_str().parse(), Ok(*reason));
        }
        for kind in crate::types::enums::JobKind::ALL {
            assert_eq!(kind.as_str().parse(), Ok(*kind));
        }
        for state in crate::types::enums::JobState::ALL {
            assert_eq!(state.as_str().parse(), Ok(*state));
        }
        for stream in crate::types::enums::JobLogStream::ALL {
            assert_eq!(stream.as_str().parse(), Ok(*stream));
        }
        for kind in crate::types::enums::ArtifactKind::ALL {
            assert_eq!(kind.as_str().parse(), Ok(*kind));
        }
        for state in crate::types::enums::PullRequestState::ALL {
            assert_eq!(state.as_str().parse(), Ok(*state));
        }
        assert!("bogus".parse::<crate::types::enums::JobState>().is_err());
        assert!(crate::types::enums::JobKind::Fuzz.is_batch());
        assert!(crate::types::enums::JobKind::Mutation.is_batch());
        assert!(!crate::types::enums::JobKind::NixBuild.is_batch());
        assert!(!crate::types::enums::JobState::Stopping.is_terminal());
        assert!(crate::types::enums::JobState::Crashed.is_terminal());
        assert!(crate::types::enums::JobState::Incomplete.is_terminal());
        assert!(crate::types::enums::JobState::Preempted.is_terminal());
    }

    #[test]
    fn terminal_states_distinguish_active_runs_and_unsuccessful_jobs() {
        for state in crate::types::RunState::ALL {
            assert_eq!(state.is_terminal(), !crate::types::RunState::UNFINISHED.contains(state));
            assert_eq!(state.is_started(), crate::types::RunState::STARTED.contains(state));
        }
        assert!(!crate::types::RunState::ACTIVE.contains(&crate::types::RunState::Held));

        assert!(!crate::types::JobState::Stopping.ended_without_success());
        assert!(!crate::types::JobState::Succeeded.ended_without_success());
        assert!(crate::types::JobState::Cancelled.ended_without_success());
        assert!(crate::types::JobState::Preempted.ended_without_success());
    }

    #[test]
    fn job_kinds_preserves_unique_non_empty_set() {
        assert_eq!(
            crate::types::JobKinds::BUILD.as_slice(),
            &[crate::types::JobKind::NixBuild, crate::types::JobKind::Step],
        );
        assert!(crate::types::JobKinds::BUILD.contains(crate::types::JobKind::NixBuild));
        assert!(crate::types::JobKinds::BUILD.contains(crate::types::JobKind::Step));
        assert!(!crate::types::JobKinds::BUILD.contains(crate::types::JobKind::NixEval));
        assert!(!crate::types::JobKinds::BUILD.contains(crate::types::JobKind::Fuzz));
        assert!(!crate::types::JobKinds::BUILD.contains(crate::types::JobKind::Mutation));
        let all = crate::types::JobKinds::from_const(crate::types::JobKind::ALL);
        assert_eq!(all.as_slice(), crate::types::JobKind::ALL);
    }

    #[test]
    #[should_panic(expected = "job kinds must not be empty")]
    fn job_kinds_rejects_empty() {
        assert_eq!(crate::types::JobKinds::from_const(&[]).as_slice(), []);
    }

    #[test]
    #[should_panic(expected = "duplicate job kind")]
    fn job_kinds_rejects_duplicate() {
        let kinds = crate::types::JobKinds::from_const(&[
            crate::types::JobKind::Step,
            crate::types::JobKind::Step,
        ]);
        assert_eq!(kinds.as_slice(), []);
    }
}
