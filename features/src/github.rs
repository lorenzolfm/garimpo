pub const CHECK_RUN_OUTPUT_BYTES_MAX: usize = 65_535;
pub const CHECK_RUN_LOG_TAIL_READ_BYTES: usize = 131_072;
const AGGREGATE_CELL_SUMMARY_BYTES_MAX: usize = 256;
const AGGREGATE_TABLE_TRUNCATION_NOTE: &str = "\n… (table truncated)\n";

const _: () = assert!(AGGREGATE_CELL_SUMMARY_BYTES_MAX > 0);
const _: () = assert!(AGGREGATE_CELL_SUMMARY_BYTES_MAX < CHECK_RUN_OUTPUT_BYTES_MAX);
const _: () = assert!(AGGREGATE_TABLE_TRUNCATION_NOTE.len() < CHECK_RUN_OUTPUT_BYTES_MAX);
pub const DEFAULT_JOB_NAME: &str = "nix-eval";
pub static AGGREGATE_JOB_NAME: std::sync::LazyLock<database::types::JobName> =
    std::sync::LazyLock::new(|| {
        database::types::JobName::try_from("all")
            .unwrap_or_else(|_| unreachable!("all is a valid aggregate job name"))
    });
pub const WEBHOOK_PAYLOAD_BYTES_MAX: usize = project_config::WEBHOOK_PAYLOAD_BYTES_MAX;
pub const WEBHOOK_SECRET_BYTES_MAX: usize = 4_096;
pub const TRUSTED_SENDERS_MAX: usize = 64;
pub const REPO_CONFIG_PATH: &str = "garimpo.toml";
pub const REPO_CONFIG_BYTES_MAX: usize = project_config::CONFIG_BYTES_MAX;

const TRUNCATION_NOTICE: &str = "… (showing tail of output)\n\n";
const NEWLINE_SNAP_WINDOW_BYTES: usize = 256;

const _: () = assert!(CHECK_RUN_OUTPUT_BYTES_MAX == 65_535);
const _: () = assert!(CHECK_RUN_LOG_TAIL_READ_BYTES >= CHECK_RUN_OUTPUT_BYTES_MAX);
const _: () = assert!(TRUNCATION_NOTICE.len() < CHECK_RUN_OUTPUT_BYTES_MAX);
const _: () = assert!(WEBHOOK_SECRET_BYTES_MAX > 0);
const _: () = assert!(TRUSTED_SENDERS_MAX <= database::types::ci::TRUSTED_AUTHORS_COUNT_MAX);
const _: () = assert!(matches!(REPO_CONFIG_PATH.as_bytes().first(), Some(&b) if b != b'/'));
const _: () = assert!(REPO_CONFIG_BYTES_MAX > 0);
const _: () = assert!(REPO_CONFIG_BYTES_MAX <= database::types::CONFIG_TOML_BYTES_MAX);

#[derive(Clone, PartialEq, Eq)]
pub struct WebhookSecret(zeroize::Zeroizing<Vec<u8>>);

impl zeroize::ZeroizeOnDrop for WebhookSecret {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookSecretError {
    Empty,
    TooLong { bytes: usize, max: usize },
}

impl std::fmt::Display for WebhookSecretError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("webhook secret must not be empty"),
            Self::TooLong { bytes, max } => {
                write!(formatter, "webhook secret is {bytes} bytes, exceeding maximum {max}")
            },
        }
    }
}

impl std::error::Error for WebhookSecretError {}

impl WebhookSecret {
    pub fn try_new(bytes: Vec<u8>) -> Result<Self, WebhookSecretError> {
        let wrapped = zeroize::Zeroizing::new(bytes);
        if wrapped.is_empty() {
            return Err(WebhookSecretError::Empty);
        }
        if wrapped.len() > WEBHOOK_SECRET_BYTES_MAX {
            return Err(WebhookSecretError::TooLong {
                bytes: wrapped.len(),
                max: WEBHOOK_SECRET_BYTES_MAX,
            });
        }
        Ok(Self(wrapped))
    }

    #[must_use]
    pub fn expose(&self) -> &[u8] {
        self.0.as_slice()
    }
}

impl std::str::FromStr for WebhookSecret {
    type Err = WebhookSecretError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::try_new(raw.as_bytes().to_vec())
    }
}

impl std::fmt::Debug for WebhookSecret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("WebhookSecret([REDACTED])")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedSenders(Vec<database::types::GithubActor>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustedSendersError {
    Empty,
    TooMany { count: usize, max: usize },
    InvalidLogin(String),
}

impl std::fmt::Display for TrustedSendersError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => {
                formatter.write_str("trusted senders must name at least one GitHub login")
            },
            Self::TooMany { count, max } => {
                write!(formatter, "{count} trusted senders exceeds maximum {max}")
            },
            Self::InvalidLogin(message) => write!(formatter, "invalid GitHub login: {message}"),
        }
    }
}

impl std::error::Error for TrustedSendersError {}

impl TrustedSenders {
    #[must_use]
    pub fn default_owner() -> Self {
        let owner = database::types::GithubActor::try_from("lorenzolfm".to_owned())
            .unwrap_or_else(|_| unreachable!("lorenzolfm is a valid GitHub login"));
        Self(vec![owner])
    }

    pub fn try_new(logins: Vec<database::types::GithubActor>) -> Result<Self, TrustedSendersError> {
        if logins.is_empty() {
            return Err(TrustedSendersError::Empty);
        }
        if logins.len() > TRUSTED_SENDERS_MAX {
            return Err(TrustedSendersError::TooMany {
                count: logins.len(),
                max: TRUSTED_SENDERS_MAX,
            });
        }
        Ok(Self(logins))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[database::types::GithubActor] {
        &self.0
    }

    #[must_use]
    pub fn contains_login(&self, candidate: &str) -> bool {
        self.0.iter().any(|allowed| allowed.as_str().eq_ignore_ascii_case(candidate))
    }
}

impl std::str::FromStr for TrustedSenders {
    type Err = TrustedSendersError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let mut logins = Vec::new();
        for (index, part) in raw.split(',').enumerate() {
            if index >= TRUSTED_SENDERS_MAX {
                return Err(TrustedSendersError::TooMany {
                    count: index + 1,
                    max: TRUSTED_SENDERS_MAX,
                });
            }
            let trimmed = part.trim();
            if trimmed.is_empty() {
                return Err(TrustedSendersError::Empty);
            }
            let login = database::types::GithubActor::try_from(trimmed.to_owned())
                .map_err(|error| TrustedSendersError::InvalidLogin(error.to_string()))?;
            if !logins.iter().any(|existing: &database::types::GithubActor| {
                existing.as_str().eq_ignore_ascii_case(login.as_str())
            }) {
                logins.push(login);
            }
        }
        Self::try_new(logins)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloneTokenError {
    AppNotInstalled { owner: String, repo: String },
    Unavailable(String),
}

impl CloneTokenError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self::Unavailable(message.into())
    }
}

impl std::fmt::Display for CloneTokenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AppNotInstalled { owner, repo } => {
                write!(formatter, "GitHub App is not installed on {owner}/{repo}")
            },
            Self::Unavailable(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for CloneTokenError {}

#[derive(Clone, PartialEq, Eq)]
pub struct MintedCloneToken {
    pub token: zeroize::Zeroizing<String>,
    pub refreshed_installation_id: Option<database::types::PositiveBigint>,
}

impl std::fmt::Debug for MintedCloneToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MintedCloneToken")
            .field("refreshed_installation_id", &self.refreshed_installation_id.map(|id| *id))
            .finish_non_exhaustive()
    }
}

pub trait CloneTokenMinter: Send + Sync + 'static {
    fn mint_clone_token<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repository: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
    ) -> std::pin::Pin<
        Box<dyn Future<Output = Result<MintedCloneToken, CloneTokenError>> + Send + 'a>,
    >;
}

pub const ACCESSIBLE_REPOS_MAX: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibleRepo {
    pub github_owner: database::types::GithubLogin,
    pub github_repo: database::types::GithubRepoName,
    pub github_repo_id: database::types::PositiveBigint,
    pub installation_id: database::types::PositiveBigint,
    pub visibility: database::types::ProjectVisibility,
    pub default_branch: database::types::NonEmptyText,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibleReposError(String);

impl AccessibleReposError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for AccessibleReposError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for AccessibleReposError {}

pub trait AccessibleRepoLister: Send + Sync + 'static {
    fn list_accessible_repos<'a>(
        &'a self,
    ) -> std::pin::Pin<
        Box<dyn Future<Output = Result<Vec<AccessibleRepo>, AccessibleReposError>> + Send + 'a>,
    >;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckRunStage {
    Queued,
    InProgress,
    Completed,
}

impl CheckRunStage {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRunTarget {
    Job(database::types::JobId),
    Run(database::types::RunId),
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ReportCheckRunWire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run_id: Option<i64>,
    stage: CheckRunStage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportCheckRun {
    target: CheckRunTarget,
    stage: CheckRunStage,
}

impl ReportCheckRun {
    #[must_use]
    pub const fn new(job_id: database::types::JobId, stage: CheckRunStage) -> Self {
        Self { target: CheckRunTarget::Job(job_id), stage }
    }

    #[must_use]
    pub const fn for_run(run_id: database::types::RunId, stage: CheckRunStage) -> Self {
        Self { target: CheckRunTarget::Run(run_id), stage }
    }

    #[must_use]
    pub const fn queued(job_id: database::types::JobId) -> Self {
        Self::new(job_id, CheckRunStage::Queued)
    }

    #[must_use]
    pub const fn in_progress(job_id: database::types::JobId) -> Self {
        Self::new(job_id, CheckRunStage::InProgress)
    }

    #[must_use]
    pub const fn completed(job_id: database::types::JobId) -> Self {
        Self::new(job_id, CheckRunStage::Completed)
    }

    #[must_use]
    pub const fn run_queued(run_id: database::types::RunId) -> Self {
        Self::for_run(run_id, CheckRunStage::Queued)
    }

    #[must_use]
    pub const fn run_in_progress(run_id: database::types::RunId) -> Self {
        Self::for_run(run_id, CheckRunStage::InProgress)
    }

    #[must_use]
    pub const fn run_completed(run_id: database::types::RunId) -> Self {
        Self::for_run(run_id, CheckRunStage::Completed)
    }

    #[must_use]
    pub const fn target(&self) -> CheckRunTarget {
        self.target
    }

    #[must_use]
    pub const fn stage(&self) -> CheckRunStage {
        self.stage
    }
}

impl serde::Serialize for ReportCheckRun {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let wire = match self.target {
            CheckRunTarget::Job(job_id) => {
                ReportCheckRunWire { job_id: Some(*job_id), run_id: None, stage: self.stage }
            },
            CheckRunTarget::Run(run_id) => {
                ReportCheckRunWire { job_id: None, run_id: Some(*run_id), stage: self.stage }
            },
        };
        serde::Serialize::serialize(&wire, serializer)
    }
}

impl<'de> serde::Deserialize<'de> for ReportCheckRun {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = <ReportCheckRunWire as serde::Deserialize>::deserialize(deserializer)?;
        let target = match (wire.job_id, wire.run_id) {
            (Some(raw_job_id), None) => {
                let job_id = database::types::JobId::try_from(raw_job_id).map_err(|error| {
                    <D::Error as serde::de::Error>::custom(format!(
                        "invalid job_id {raw_job_id}: {error}"
                    ))
                })?;
                CheckRunTarget::Job(job_id)
            },
            (None, Some(raw_run_id)) => {
                let run_id = database::types::RunId::try_from(raw_run_id).map_err(|error| {
                    <D::Error as serde::de::Error>::custom(format!(
                        "invalid run_id {raw_run_id}: {error}"
                    ))
                })?;
                CheckRunTarget::Run(run_id)
            },
            _ => {
                return Err(<D::Error as serde::de::Error>::custom(
                    "ReportCheckRun must specify exactly one of job_id or run_id",
                ));
            },
        };
        Ok(Self { target, stage: wire.stage })
    }
}

impl crate::outbox::Message for ReportCheckRun {
    const ADDRESS: crate::outbox::Address = crate::outbox::Address::new("github-check-run");
    const KIND: crate::outbox::Kind = crate::outbox::Kind::Lasting;
    const CONCURRENCY: crate::outbox::Concurrency = crate::outbox::Concurrency::concurrent(3);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncProjectConfig {
    project_id: database::types::ProjectId,
}

impl SyncProjectConfig {
    #[must_use]
    pub const fn new(project_id: database::types::ProjectId) -> Self {
        Self { project_id }
    }

    #[must_use]
    pub const fn project_id(self) -> database::types::ProjectId {
        self.project_id
    }
}

impl serde::Serialize for SyncProjectConfig {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(serde::Serialize)]
        struct Wire {
            project_id: i64,
        }
        Wire { project_id: *self.project_id }.serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for SyncProjectConfig {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            project_id: i64,
        }
        let wire = Wire::deserialize(deserializer)?;
        let project_id =
            database::types::ProjectId::try_from(wire.project_id).map_err(|error| {
                <D::Error as serde::de::Error>::custom(format!(
                    "invalid project_id {}: {error}",
                    wire.project_id
                ))
            })?;
        Ok(Self { project_id })
    }
}

impl crate::outbox::Message for SyncProjectConfig {
    const ADDRESS: crate::outbox::Address =
        crate::outbox::Address::new("github-sync-project-config");
    const KIND: crate::outbox::Kind = crate::outbox::Kind::Lasting;
    const CONCURRENCY: crate::outbox::Concurrency = crate::outbox::Concurrency::Serial;
}

#[derive(Clone, Copy)]
enum ConfigSyncDedup {
    Unclaimed,
    AnyLive,
}

async fn enqueue_project_config_sync(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    dedup: ConfigSyncDedup,
) -> Result<bool, database::Error> {
    let id_text = (*project_id).to_string();
    let address = <SyncProjectConfig as crate::outbox::Message>::ADDRESS;
    let already_queued = match dedup {
        ConfigSyncDedup::Unclaimed => {
            database::queries::outbox::has_waiting_with_field(
                connection,
                address,
                "project_id",
                &id_text,
            )
            .await?
        },
        ConfigSyncDedup::AnyLive => {
            database::queries::outbox::has_live_with_field(
                connection,
                address,
                "project_id",
                &id_text,
            )
            .await?
        },
    };
    if already_queued {
        return Ok(false);
    }
    let message = SyncProjectConfig::new(project_id);
    let outgoing = crate::outbox::Outgoing::new(&message)
        .unwrap_or_else(|error| unreachable!("SyncProjectConfig is a tiny JSON payload: {error}"));
    let message_id = crate::outbox::send(connection, &outgoing).await?;
    tracing::debug!(
        project_id = *project_id,
        outbox_id = *message_id,
        "enqueued project config sync"
    );
    Ok(true)
}

pub(crate) async fn enqueue_project_config_sync_if_unclaimed(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
) -> Result<bool, database::Error> {
    enqueue_project_config_sync(connection, project_id, ConfigSyncDedup::Unclaimed).await
}

pub(crate) async fn enqueue_project_config_sync_if_absent(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
) -> Result<bool, database::Error> {
    enqueue_project_config_sync(connection, project_id, ConfigSyncDedup::AnyLive).await
}

fn is_default_branch_push(event: &project_config::WebhookEvent, default_branch: &str) -> bool {
    matches!(
        event,
        project_config::WebhookEvent::Push(push)
            if !push.is_tag() && push.branch() == default_branch
    )
}

fn should_accept_push_ref(
    project: &database::queries::ci_projects::Project,
    push: &project_config::PushEvent,
) -> bool {
    if push.is_tag() || push.branch() == &*project.default_branch {
        return true;
    }
    let Some(raw_toml) =
        project.config_override_toml.as_ref().or(project.synced_config_toml.as_ref())
    else {
        return false;
    };
    match project_config::parse(raw_toml) {
        Ok(config) => config
            .triggers()
            .branches()
            .iter()
            .any(|pattern| project_config::glob_matches(pattern, push.branch())),
        Err(error) => {
            tracing::warn!(
                project = project.slug.as_str(),
                %error,
                "stored project config failed to parse while evaluating push webhook branch"
            );
            false
        },
    }
}

#[must_use]
pub const fn is_github_triggered(event: database::types::RunTriggerEvent) -> bool {
    event.is_github_webhook()
}

pub async fn enqueue_job_check_run_completed(
    connection: &mut database::WriteConnection<'_>,
    job_id: database::types::JobId,
) -> Result<(), database::Error> {
    enqueue_check_run_report(connection, job_id, CheckRunStage::Completed).await
}

pub async fn enqueue_run_check_run_completed(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
) -> Result<(), database::Error> {
    enqueue_run_check_run_report(connection, run_id, CheckRunStage::Completed).await
}

pub(crate) async fn enqueue_check_run_report(
    connection: &mut database::WriteConnection<'_>,
    job_id: database::types::JobId,
    stage: CheckRunStage,
) -> Result<(), database::Error> {
    let message = ReportCheckRun::new(job_id, stage);
    let outgoing = crate::outbox::Outgoing::new(&message)
        .unwrap_or_else(|error| unreachable!("ReportCheckRun is a tiny JSON payload: {error}"));
    let message_id = crate::outbox::send(connection, &outgoing).await?;
    tracing::debug!(job_id = *job_id, ?stage, outbox_id = *message_id, "enqueued check run report");
    Ok(())
}

pub(crate) async fn enqueue_check_run_reports(
    connection: &mut database::WriteConnection<'_>,
    reports: &[(database::types::JobId, CheckRunStage)],
) -> Result<(), database::Error> {
    if reports.is_empty() {
        return Ok(());
    }
    let outgoing: Vec<crate::outbox::Outgoing> = reports
        .iter()
        .map(|&(job_id, stage)| {
            let message = ReportCheckRun::new(job_id, stage);
            crate::outbox::Outgoing::new(&message).unwrap_or_else(|error| {
                unreachable!("ReportCheckRun is a tiny JSON payload: {error}")
            })
        })
        .collect();
    let ids = crate::outbox::send_many(connection, &outgoing).await?;
    tracing::debug!(count = ids.len(), "enqueued check run reports");
    Ok(())
}

pub(crate) async fn enqueue_run_check_run_report(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
    stage: CheckRunStage,
) -> Result<(), database::Error> {
    let message = ReportCheckRun::for_run(run_id, stage);
    let outgoing = crate::outbox::Outgoing::new(&message)
        .unwrap_or_else(|error| unreachable!("ReportCheckRun is a tiny JSON payload: {error}"));
    let message_id = crate::outbox::send(connection, &outgoing).await?;
    tracing::debug!(
        run_id = *run_id,
        ?stage,
        outbox_id = *message_id,
        "enqueued aggregate run check run report"
    );
    Ok(())
}

pub(crate) async fn enqueue_run_check_run_reports(
    connection: &mut database::WriteConnection<'_>,
    reports: &[(database::types::RunId, CheckRunStage)],
) -> Result<(), database::Error> {
    if reports.is_empty() {
        return Ok(());
    }
    let outgoing: Vec<crate::outbox::Outgoing> = reports
        .iter()
        .map(|&(run_id, stage)| {
            let message = ReportCheckRun::for_run(run_id, stage);
            crate::outbox::Outgoing::new(&message).unwrap_or_else(|error| {
                unreachable!("ReportCheckRun is a tiny JSON payload: {error}")
            })
        })
        .collect();
    let ids = crate::outbox::send_many(connection, &outgoing).await?;
    tracing::debug!(count = ids.len(), "enqueued aggregate run check run reports");
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckRunConclusion {
    Success,
    Failure,
    Neutral,
    Cancelled,
    TimedOut,
}

impl CheckRunConclusion {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Neutral => "neutral",
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed_out",
        }
    }
}

#[must_use]
pub const fn conclusion_for(
    mode: database::types::ProjectMode,
    lifecycle: &database::queries::ci_runs::JobLifecycle,
) -> Option<CheckRunConclusion> {
    let raw = match lifecycle {
        database::queries::ci_runs::JobLifecycle::Queued { .. }
        | database::queries::ci_runs::JobLifecycle::Leased { .. }
        | database::queries::ci_runs::JobLifecycle::Running { .. }
        | database::queries::ci_runs::JobLifecycle::Stopping { .. } => return None,
        database::queries::ci_runs::JobLifecycle::Succeeded { .. } => CheckRunConclusion::Success,
        database::queries::ci_runs::JobLifecycle::Failed { .. }
        | database::queries::ci_runs::JobLifecycle::WorkerLost { .. }
        | database::queries::ci_runs::JobLifecycle::Crashed { .. }
        | database::queries::ci_runs::JobLifecycle::Incomplete { .. } => {
            CheckRunConclusion::Failure
        },
        database::queries::ci_runs::JobLifecycle::Cancelled { .. }
        | database::queries::ci_runs::JobLifecycle::Preempted { .. } => {
            CheckRunConclusion::Cancelled
        },
        database::queries::ci_runs::JobLifecycle::TimedOut { .. } => CheckRunConclusion::TimedOut,
    };
    Some(match mode {
        database::types::ProjectMode::Gate => raw,
        database::types::ProjectMode::Shadow => CheckRunConclusion::Neutral,
    })
}

#[must_use]
pub fn conclusion_for_job(
    mode: database::types::ProjectMode,
    job: &database::queries::ci_runs::JobRecord,
    summary_json: &serde_json::Value,
) -> Option<CheckRunConclusion> {
    let base = conclusion_for(mode, &job.lifecycle)?;
    if mode.is_shadow() {
        assert_eq!(base, CheckRunConclusion::Neutral);
        return Some(CheckRunConclusion::Neutral);
    }
    if let Some(diff_spec) = job.mutation_diff_spec() {
        if matches!(job.lifecycle, database::queries::ci_runs::JobLifecycle::Incomplete { .. }) {
            return Some(CheckRunConclusion::Neutral);
        }
        let missed = summary_json.get("missed").and_then(serde_json::Value::as_u64).unwrap_or(0);
        if matches!(job.lifecycle, database::queries::ci_runs::JobLifecycle::Succeeded { .. })
            && !diff_spec.fail_on_survivor
            && missed > 0
        {
            return Some(CheckRunConclusion::Neutral);
        }
    }
    Some(base)
}

#[must_use]
pub const fn run_conclusion_for(
    lifecycle: &database::queries::ci_runs::RunLifecycle,
) -> Option<CheckRunConclusion> {
    match lifecycle {
        database::queries::ci_runs::RunLifecycle::Pending
        | database::queries::ci_runs::RunLifecycle::Running { .. } => None,
        database::queries::ci_runs::RunLifecycle::Succeeded { .. } => {
            Some(CheckRunConclusion::Success)
        },
        database::queries::ci_runs::RunLifecycle::Failed { .. } => {
            Some(CheckRunConclusion::Failure)
        },
        database::queries::ci_runs::RunLifecycle::Cancelled {
            reason: database::types::RunCancelReason::Timeout,
            ..
        } => Some(CheckRunConclusion::TimedOut),
        database::queries::ci_runs::RunLifecycle::Cancelled { .. } => {
            Some(CheckRunConclusion::Cancelled)
        },
    }
}

#[must_use]
pub fn check_run_name(
    event: database::types::RunTriggerEvent,
    job_name: &database::types::JobName,
) -> String {
    let prefix = match event {
        database::types::RunTriggerEvent::Push => "garimpo (push)",
        database::types::RunTriggerEvent::PullRequest
        | database::types::RunTriggerEvent::Manual
        | database::types::RunTriggerEvent::Schedule
        | database::types::RunTriggerEvent::Idle => "garimpo",
    };
    let name = match job_name.as_str() {
        "nix-flake-check" | "flake-check" => "nix flake check",
        other => other,
    };
    format!("{prefix} / {name}")
}

#[must_use]
pub fn run_check_run_output(
    context: &database::queries::ci_runs::RunCheckContext,
) -> (String, String, Option<String>) {
    let total = context.jobs.len();
    let mut succeeded = 0_usize;
    let mut incomplete = 0_usize;
    let mut failed = 0_usize;
    let mut cancelled = 0_usize;
    let mut timed_out = 0_usize;
    for job in &context.jobs {
        match job.lifecycle {
            database::queries::ci_runs::JobLifecycle::Succeeded { .. } => succeeded += 1,
            database::queries::ci_runs::JobLifecycle::Incomplete { .. } => incomplete += 1,
            database::queries::ci_runs::JobLifecycle::Failed { .. }
            | database::queries::ci_runs::JobLifecycle::WorkerLost { .. }
            | database::queries::ci_runs::JobLifecycle::Crashed { .. } => failed += 1,
            database::queries::ci_runs::JobLifecycle::Cancelled { .. }
            | database::queries::ci_runs::JobLifecycle::Preempted { .. } => cancelled += 1,
            database::queries::ci_runs::JobLifecycle::TimedOut { .. } => timed_out += 1,
            database::queries::ci_runs::JobLifecycle::Queued { .. }
            | database::queries::ci_runs::JobLifecycle::Leased { .. }
            | database::queries::ci_runs::JobLifecycle::Running { .. }
            | database::queries::ci_runs::JobLifecycle::Stopping { .. } => {},
        }
    }
    let finished = succeeded + incomplete + failed + cancelled + timed_out;
    assert!(finished <= total, "finished job count {finished} exceeds total {total}");

    let name = check_run_name(context.run.trigger.event(), &AGGREGATE_JOB_NAME);
    let mode = context.project.mode;
    let run_id = *context.run.id;
    let ref_name = context.run.ref_name.as_str();
    let (title, summary, include_table) = match context.run.lifecycle {
        database::queries::ci_runs::RunLifecycle::Pending => {
            let (title, summary) =
                queued_check_run_output_header(mode, &AGGREGATE_JOB_NAME, &context.run);
            (title, summary, false)
        },
        database::queries::ci_runs::RunLifecycle::Running { .. } => match mode {
            database::types::ProjectMode::Gate => (
                format!("{name}: in progress"),
                format!(
                    "Run #{run_id} running on `{ref_name}` ({finished}/{total} jobs complete)."
                ),
                false,
            ),
            database::types::ProjectMode::Shadow => (
                format!("{name}: shadow (in progress)"),
                format!(
                    "Shadow run #{run_id} running, not gating (`{ref_name}`, {finished}/{total} \
                     jobs complete)."
                ),
                false,
            ),
        },
        database::queries::ci_runs::RunLifecycle::Succeeded { .. } => {
            let suffix =
                if incomplete > 0 { format!(", {incomplete} incomplete") } else { String::new() };
            match mode {
                database::types::ProjectMode::Gate => (
                    format!("{name}: passed ({succeeded}/{total}{suffix})"),
                    if incomplete > 0 {
                        format!(
                            "Run #{run_id} passed on `{ref_name}`: {succeeded} job(s) succeeded, \
                             {incomplete} incomplete."
                        )
                    } else {
                        format!(
                            "Run #{run_id} passed on `{ref_name}`: all {succeeded} job(s) \
                             succeeded."
                        )
                    },
                    true,
                ),
                database::types::ProjectMode::Shadow => (
                    format!("{name}: shadow passed ({succeeded}/{total}{suffix})"),
                    if incomplete > 0 {
                        format!(
                            "Shadow run #{run_id} passed on `{ref_name}` (not gating): \
                             {succeeded} job(s) succeeded, {incomplete} incomplete."
                        )
                    } else {
                        format!(
                            "Shadow run #{run_id} passed on `{ref_name}` (not gating): all \
                             {succeeded} job(s) succeeded."
                        )
                    },
                    true,
                ),
            }
        },
        database::queries::ci_runs::RunLifecycle::Failed { .. } => {
            let reason_label = if failed > 0 {
                format!("{failed} failed")
            } else if timed_out > 0 {
                format!("{timed_out} timed out")
            } else {
                format!("{cancelled} cancelled")
            };
            match mode {
                database::types::ProjectMode::Gate => (
                    format!(
                        "{name}: failed ({reason_label}, {succeeded}/{total} \
                         passed)"
                    ),
                    format!(
                        "Run #{run_id} failed on `{ref_name}`: {succeeded} passed, {failed} \
                         failed, {timed_out} timed out, {cancelled} cancelled."
                    ),
                    true,
                ),
                database::types::ProjectMode::Shadow => (
                    format!(
                        "{name}: shadow failed ({reason_label}, \
                         {succeeded}/{total} passed)"
                    ),
                    format!(
                        "Shadow run #{run_id} failed on `{ref_name}` (not gating): {succeeded} \
                         passed, {failed} failed, {timed_out} timed out, {cancelled} cancelled."
                    ),
                    true,
                ),
            }
        },
        database::queries::ci_runs::RunLifecycle::Cancelled {
            reason: database::types::RunCancelReason::Timeout,
            ..
        } => match mode {
            database::types::ProjectMode::Gate => (
                format!("{name}: timed out"),
                format!(
                    "Run #{run_id} timed out on `{ref_name}`: {succeeded} passed, {failed} \
                     failed, {timed_out} timed out, {cancelled} cancelled."
                ),
                true,
            ),
            database::types::ProjectMode::Shadow => (
                format!("{name}: shadow timed out"),
                format!(
                    "Shadow run #{run_id} timed out on `{ref_name}` (not gating): {succeeded} \
                     passed, {failed} failed, {timed_out} timed out, {cancelled} cancelled."
                ),
                true,
            ),
        },
        database::queries::ci_runs::RunLifecycle::Cancelled { .. } => match mode {
            database::types::ProjectMode::Gate => (
                format!("{name}: cancelled"),
                format!(
                    "Run #{run_id} was cancelled on `{ref_name}`: {succeeded} passed, {failed} \
                     failed, {timed_out} timed out, {cancelled} cancelled."
                ),
                true,
            ),
            database::types::ProjectMode::Shadow => (
                format!("{name}: shadow cancelled"),
                format!(
                    "Shadow run #{run_id} was cancelled on `{ref_name}` (not gating): \
                     {succeeded} passed, {failed} failed, {timed_out} timed out, {cancelled} \
                     cancelled."
                ),
                true,
            ),
        },
    };

    let clean_summary = truncate_prefix_utf8(&strip_ansi(&summary), CHECK_RUN_OUTPUT_BYTES_MAX);
    let text = if include_table {
        let mut table =
            String::from("| Job | Kind | State | Summary |\n| --- | --- | --- | --- |\n");
        let max_body = CHECK_RUN_OUTPUT_BYTES_MAX - AGGREGATE_TABLE_TRUNCATION_NOTE.len();
        let mut truncated = false;
        for job in &context.jobs {
            let (state_label, job_summary) = match &job.lifecycle {
                database::queries::ci_runs::JobLifecycle::Queued { .. } => ("queued", ""),
                database::queries::ci_runs::JobLifecycle::Leased { .. } => ("leased", ""),
                database::queries::ci_runs::JobLifecycle::Running { .. } => ("running", ""),
                database::queries::ci_runs::JobLifecycle::Stopping { .. } => ("stopping", ""),
                database::queries::ci_runs::JobLifecycle::Succeeded {
                    summary_markdown, ..
                } => ("succeeded", summary_markdown.as_ref().map_or("", |text| text.as_str())),
                database::queries::ci_runs::JobLifecycle::Failed { summary_markdown, .. } => {
                    ("failed", summary_markdown.as_ref().map_or("", |text| text.as_str()))
                },
                database::queries::ci_runs::JobLifecycle::Cancelled {
                    summary_markdown, ..
                } => ("cancelled", summary_markdown.as_ref().map_or("", |text| text.as_str())),
                database::queries::ci_runs::JobLifecycle::TimedOut { summary_markdown, .. } => {
                    ("timed_out", summary_markdown.as_ref().map_or("", |text| text.as_str()))
                },
                database::queries::ci_runs::JobLifecycle::WorkerLost {
                    summary_markdown, ..
                } => ("worker_lost", summary_markdown.as_ref().map_or("", |text| text.as_str())),
                database::queries::ci_runs::JobLifecycle::Crashed { summary_markdown, .. } => {
                    ("crashed", summary_markdown.as_ref().map_or("", |text| text.as_str()))
                },
                database::queries::ci_runs::JobLifecycle::Incomplete {
                    summary_markdown, ..
                } => ("incomplete", summary_markdown.as_ref().map_or("", |text| text.as_str())),
                database::queries::ci_runs::JobLifecycle::Preempted {
                    summary_markdown, ..
                } => ("preempted", summary_markdown.as_ref().map_or("", |text| text.as_str())),
            };
            let kind_label = job.kind.as_str();
            let stripped = strip_ansi(job_summary).replace(['\r', '\n'], " ").replace('|', "\\|");
            let clean_cell = truncate_prefix_utf8(&stripped, AGGREGATE_CELL_SUMMARY_BYTES_MAX);
            let line = format!(
                "| `{}` | `{kind_label}` | `{state_label}` | {clean_cell} |\n",
                job.name.as_str(),
            );
            if table.len().saturating_add(line.len()) > max_body {
                truncated = true;
                break;
            }
            table.push_str(&line);
        }
        if truncated {
            table.push_str(AGGREGATE_TABLE_TRUNCATION_NOTE);
        }
        assert!(table.len() <= CHECK_RUN_OUTPUT_BYTES_MAX);
        Some(table)
    } else {
        None
    };

    assert!(clean_summary.len() <= CHECK_RUN_OUTPUT_BYTES_MAX);
    (title, clean_summary, text)
}

#[must_use]
pub fn details_url(base_url: &str, run_id: database::types::RunId) -> String {
    let trimmed = base_url.trim_end_matches('/');
    format!("{trimmed}/runs/{}", *run_id)
}

fn format_terminal_summary(
    mode: database::types::ProjectMode,
    summary_markdown: Option<&database::types::SummaryMarkdown>,
    gate_fallback: impl FnOnce() -> String,
    shadow_fallback: impl FnOnce() -> String,
) -> String {
    let cleaned = summary_markdown.map(|summary| strip_ansi(summary.as_str()));
    let usable = cleaned.as_deref().filter(|text| !text.trim().is_empty());
    match (mode, usable) {
        (database::types::ProjectMode::Gate, Some(summary)) => summary.to_owned(),
        (database::types::ProjectMode::Gate, None) => gate_fallback(),
        (database::types::ProjectMode::Shadow, Some(summary)) => {
            format!("Shadow run (not gating): {summary}")
        },
        (database::types::ProjectMode::Shadow, None) => shadow_fallback(),
    }
}

fn sanitize_check_run_summary(raw: &str) -> String {
    let clean_summary = strip_ansi(raw);
    let bounded_summary = truncate_prefix_utf8(&clean_summary, CHECK_RUN_OUTPUT_BYTES_MAX);
    assert!(bounded_summary.len() <= CHECK_RUN_OUTPUT_BYTES_MAX);
    bounded_summary
}

#[must_use]
pub fn queued_check_run_output_header(
    mode: database::types::ProjectMode,
    job_name: &database::types::JobName,
    run: &database::queries::ci_runs::RunRecord,
) -> (String, String) {
    let name = check_run_name(run.trigger.event(), job_name);
    let run_id = *run.id;
    let ref_name = run.ref_name.as_str();
    let (title, raw_summary) = match mode {
        database::types::ProjectMode::Gate => {
            (format!("{name}: queued"), format!("Run #{run_id} queued for `{ref_name}`."))
        },
        database::types::ProjectMode::Shadow => (
            format!("{name}: shadow (queued)"),
            format!("Shadow run #{run_id} queued, not gating (`{ref_name}`)."),
        ),
    };
    let summary = sanitize_check_run_summary(&raw_summary);
    assert_ne!(title, "");
    assert_ne!(summary, "");
    (title, summary)
}

#[must_use]
pub fn check_run_output_header(
    context: &database::queries::ci_runs::JobCheckContext,
) -> (String, String) {
    let name = check_run_name(context.run.trigger.event(), &context.job.name);
    let mode = context.project.mode;
    let run_id = *context.run.id;
    let ref_name = context.run.ref_name.as_str();
    let (title, fallback_summary) = match &context.job.lifecycle {
        database::queries::ci_runs::JobLifecycle::Queued { .. } => {
            return queued_check_run_output_header(mode, &context.job.name, &context.run);
        },
        database::queries::ci_runs::JobLifecycle::Leased { .. }
        | database::queries::ci_runs::JobLifecycle::Running { .. }
        | database::queries::ci_runs::JobLifecycle::Stopping { .. } => match mode {
            database::types::ProjectMode::Gate => {
                (format!("{name}: in progress"), format!("Run #{run_id} running on `{ref_name}`."))
            },
            database::types::ProjectMode::Shadow => (
                format!("{name}: shadow (in progress)"),
                format!("Shadow run #{run_id} running, not gating (`{ref_name}`)."),
            ),
        },
        database::queries::ci_runs::JobLifecycle::Succeeded { summary_markdown, .. } => {
            let title = match mode {
                database::types::ProjectMode::Gate => format!("{name}: passed"),
                database::types::ProjectMode::Shadow => format!("{name}: shadow passed"),
            };
            let summary = format_terminal_summary(
                mode,
                summary_markdown.as_ref(),
                || format!("Run #{run_id} succeeded on `{ref_name}`."),
                || format!("Shadow run #{run_id} succeeded on `{ref_name}` (not gating)."),
            );
            (title, summary)
        },
        database::queries::ci_runs::JobLifecycle::Failed {
            exit_code, summary_markdown, ..
        } => {
            let title = match (mode, exit_code) {
                (database::types::ProjectMode::Gate, Some(code)) => {
                    format!("{name}: failed (exit code {})", code.get())
                },
                (database::types::ProjectMode::Gate, None) => format!("{name}: failed"),
                (database::types::ProjectMode::Shadow, Some(code)) => {
                    format!("{name}: shadow failed (exit code {})", code.get())
                },
                (database::types::ProjectMode::Shadow, None) => format!("{name}: shadow failed"),
            };
            let summary = format_terminal_summary(
                mode,
                summary_markdown.as_ref(),
                || format!("Run #{run_id} failed on `{ref_name}`."),
                || format!("Shadow run #{run_id} failed on `{ref_name}` (not gating)."),
            );
            (title, summary)
        },
        database::queries::ci_runs::JobLifecycle::Cancelled { summary_markdown, .. } => {
            let title = match mode {
                database::types::ProjectMode::Gate => format!("{name}: cancelled"),
                database::types::ProjectMode::Shadow => format!("{name}: shadow cancelled"),
            };
            let summary = format_terminal_summary(
                mode,
                summary_markdown.as_ref(),
                || format!("Run #{run_id} was cancelled on `{ref_name}`."),
                || format!("Shadow run #{run_id} was cancelled on `{ref_name}` (not gating)."),
            );
            (title, summary)
        },
        database::queries::ci_runs::JobLifecycle::TimedOut { summary_markdown, .. } => {
            let title = match mode {
                database::types::ProjectMode::Gate => format!("{name}: timed out"),
                database::types::ProjectMode::Shadow => format!("{name}: shadow timed out"),
            };
            let summary = format_terminal_summary(
                mode,
                summary_markdown.as_ref(),
                || format!("Run #{run_id} timed out on `{ref_name}`."),
                || format!("Shadow run #{run_id} timed out on `{ref_name}` (not gating)."),
            );
            (title, summary)
        },
        database::queries::ci_runs::JobLifecycle::WorkerLost { summary_markdown, .. } => {
            if summary_markdown.is_some() {
                let title = match mode {
                    database::types::ProjectMode::Gate => {
                        format!("{name}: infrastructure failure")
                    },
                    database::types::ProjectMode::Shadow => {
                        format!("{name}: shadow infrastructure failure")
                    },
                };
                let summary = format_terminal_summary(
                    mode,
                    summary_markdown.as_ref(),
                    || format!("Run #{run_id} hit an infrastructure failure on `{ref_name}`."),
                    || {
                        format!(
                            "Shadow run #{run_id} hit an infrastructure failure on `{ref_name}` \
                             (not gating)."
                        )
                    },
                );
                (title, summary)
            } else {
                let title = match mode {
                    database::types::ProjectMode::Gate => format!("{name}: worker lost"),
                    database::types::ProjectMode::Shadow => format!("{name}: shadow worker lost"),
                };
                let summary = format_terminal_summary(
                    mode,
                    None,
                    || format!("Run #{run_id} lost its worker lease on `{ref_name}`."),
                    || {
                        format!(
                            "Shadow run #{run_id} lost its worker lease on `{ref_name}` (not \
                             gating)."
                        )
                    },
                );
                (title, summary)
            }
        },
        database::queries::ci_runs::JobLifecycle::Crashed { summary_markdown, .. } => {
            let title = match mode {
                database::types::ProjectMode::Gate => format!("{name}: crashed"),
                database::types::ProjectMode::Shadow => format!("{name}: shadow crashed"),
            };
            let summary = format_terminal_summary(
                mode,
                summary_markdown.as_ref(),
                || format!("Run #{run_id} found a crash on `{ref_name}`."),
                || format!("Shadow run #{run_id} found a crash on `{ref_name}` (not gating)."),
            );
            (title, summary)
        },
        database::queries::ci_runs::JobLifecycle::Incomplete { summary_markdown, .. } => {
            let title = match mode {
                database::types::ProjectMode::Gate => format!("{name}: incomplete"),
                database::types::ProjectMode::Shadow => format!("{name}: shadow incomplete"),
            };
            let summary = format_terminal_summary(
                mode,
                summary_markdown.as_ref(),
                || format!("Run #{run_id} ended incomplete on `{ref_name}`."),
                || format!("Shadow run #{run_id} ended incomplete on `{ref_name}` (not gating)."),
            );
            (title, summary)
        },
        database::queries::ci_runs::JobLifecycle::Preempted { summary_markdown, .. } => {
            let title = match mode {
                database::types::ProjectMode::Gate => format!("{name}: preempted"),
                database::types::ProjectMode::Shadow => format!("{name}: shadow preempted"),
            };
            let summary = format_terminal_summary(
                mode,
                summary_markdown.as_ref(),
                || format!("Run #{run_id} was preempted on `{ref_name}`."),
                || format!("Shadow run #{run_id} was preempted on `{ref_name}` (not gating)."),
            );
            (title, summary)
        },
    };
    let bounded_summary = sanitize_check_run_summary(&fallback_summary);
    assert_ne!(title, "");
    assert_ne!(bounded_summary, "");
    (title, bounded_summary)
}

#[must_use]
pub fn strip_ansi(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        let byte = bytes[index];
        if byte == 0x1b {
            index += 1;
            if index >= bytes.len() {
                break;
            }
            match bytes[index] {
                b'[' => {
                    index += 1;
                    while index < bytes.len() {
                        let csi = bytes[index];
                        index += 1;
                        if (0x40..=0x7e).contains(&csi) {
                            break;
                        }
                    }
                },
                b']' => {
                    index += 1;
                    while index < bytes.len() {
                        if bytes[index] == 0x07 {
                            index += 1;
                            break;
                        }
                        if bytes[index] == b'\n' {
                            break;
                        }
                        if bytes[index] == 0x1b
                            && index + 1 < bytes.len()
                            && bytes[index + 1] == b'\\'
                        {
                            index += 2;
                            break;
                        }
                        index += 1;
                    }
                },
                _ => {
                    index += 1;
                },
            }
        } else if byte == b'\r' {
            if index + 1 < bytes.len() && bytes[index + 1] == b'\n' {
                index += 1;
            } else {
                out.push(b'\n');
                index += 1;
            }
        } else if byte == b'\n' || byte == b'\t' || (byte >= 0x20 && byte != 0x7f) {
            out.push(byte);
            index += 1;
        } else {
            index += 1;
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

#[must_use]
pub fn format_log_tail_markdown(
    raw_bytes: &[u8],
    truncated_before_read: bool,
    max_bytes: usize,
) -> String {
    if max_bytes == 0 {
        return String::new();
    }
    let decoded = String::from_utf8_lossy(raw_bytes);
    let cleaned = strip_ansi(&decoded);
    let trimmed = cleaned.trim_end_matches('\n');
    if trimmed.is_empty() {
        return truncate_prefix_utf8("No log output captured.", max_bytes);
    }

    if !truncated_before_read {
        let full_fence = markdown_fence_for(trimmed);
        let full_overhead = fence_overhead(full_fence.len());
        if trimmed.len().saturating_add(full_overhead) <= max_bytes {
            let mut out = String::with_capacity(trimmed.len() + full_overhead);
            out.push_str(&full_fence);
            out.push_str("text\n");
            out.push_str(trimmed);
            out.push('\n');
            out.push_str(&full_fence);
            assert!(out.len() <= max_bytes);
            return out;
        }
    }

    let min_fence_overhead = fence_overhead(3);
    if max_bytes <= min_fence_overhead + 1 {
        return tail_utf8(trimmed, max_bytes).0.to_owned();
    }

    let notice_overhead = TRUNCATION_NOTICE.len();
    let initial_use_notice = max_bytes > min_fence_overhead + notice_overhead + 1;
    let initial_budget = if initial_use_notice {
        max_bytes - min_fence_overhead - notice_overhead
    } else {
        max_bytes - min_fence_overhead
    };
    let (initial_tail, _) = tail_utf8(trimmed, initial_budget);
    let fence = markdown_fence_for(initial_tail);
    let overhead = fence_overhead(fence.len());
    if max_bytes <= overhead + 1 {
        return tail_utf8(initial_tail, max_bytes).0.to_owned();
    }

    let use_notice = max_bytes > overhead + notice_overhead + 1;
    let body_budget =
        if use_notice { max_bytes - overhead - notice_overhead } else { max_bytes - overhead };
    let (tail, _) = tail_utf8(initial_tail, body_budget);
    let snapped_tail = snap_tail_to_newline(tail);
    let mut out = String::with_capacity(max_bytes);
    if use_notice {
        out.push_str(TRUNCATION_NOTICE);
    }
    out.push_str(&fence);
    out.push_str("text\n");
    out.push_str(snapped_tail);
    out.push('\n');
    out.push_str(&fence);
    assert!(out.len() <= max_bytes);
    out
}

const fn fence_overhead(fence_len: usize) -> usize {
    fence_len.saturating_mul(2).saturating_add("text\n".len() + "\n".len())
}

fn markdown_fence_for(content: &str) -> String {
    let mut max_run: usize = 0;
    let mut current: usize = 0;
    for byte in content.bytes() {
        if byte == b'`' {
            current += 1;
            if current > max_run {
                max_run = current;
            }
        } else {
            current = 0;
        }
    }
    "`".repeat(max_run.max(2) + 1)
}

fn truncate_prefix_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

fn tail_utf8(text: &str, max_bytes: usize) -> (&str, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut start = text.len() - max_bytes;
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    (&text[start..], true)
}

fn snap_tail_to_newline(tail: &str) -> &str {
    let window_end = tail.len().min(NEWLINE_SNAP_WINDOW_BYTES);
    let mut safe_end = window_end;
    while safe_end > 0 && !tail.is_char_boundary(safe_end) {
        safe_end -= 1;
    }
    if let Some(newline_pos) = tail[..safe_end].find('\n') {
        let after = &tail[newline_pos + 1..];
        if !after.is_empty() {
            return after;
        }
    }
    tail
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedWebhook {
    pub delivery_id: String,
    pub run_id: database::types::RunId,
    pub job_id: database::types::JobId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum IngestWebhookOutcome {
    InvalidSignature(project_config::SignatureCheck),
    BadRequest(String),
    Duplicate { delivery_id: String },
    Deduplicated { delivery_id: String, run_id: database::types::RunId },
    Ignored { delivery_id: String, reason: String },
    Rejected { delivery_id: String, reason: String },
    Accepted(AcceptedWebhook),
}

pub async fn ingest_github_webhook(
    pool: &database::Pool,
    secret: &WebhookSecret,
    trusted_senders: &TrustedSenders,
    delivery_header: Option<&str>,
    event_header: Option<&str>,
    signature_header: Option<&str>,
    payload: &[u8],
) -> Result<IngestWebhookOutcome, database::Error> {
    match ingest_github_webhook_inner(
        pool,
        secret,
        trusted_senders,
        delivery_header,
        event_header,
        signature_header,
        payload,
    )
    .await
    {
        Ok((outcome, project_slug, superseded_events)) => {
            crate::metrics::record_terminal_events(&superseded_events);
            let result = match &outcome {
                IngestWebhookOutcome::InvalidSignature(_) => {
                    crate::metrics::WebhookResult::InvalidSignature
                },
                IngestWebhookOutcome::BadRequest(_) => crate::metrics::WebhookResult::BadRequest,
                IngestWebhookOutcome::Duplicate { .. } => crate::metrics::WebhookResult::Duplicate,
                IngestWebhookOutcome::Deduplicated { .. } => {
                    crate::metrics::WebhookResult::Deduplicated
                },
                IngestWebhookOutcome::Ignored { .. } => crate::metrics::WebhookResult::Ignored,
                IngestWebhookOutcome::Rejected { .. } => crate::metrics::WebhookResult::Rejected,
                IngestWebhookOutcome::Accepted(_) => crate::metrics::WebhookResult::Accepted,
            };
            crate::metrics::record_webhook_delivery(result, project_slug.as_ref());
            Ok(outcome)
        },
        Err(error) => {
            crate::metrics::record_webhook_delivery(crate::metrics::WebhookResult::Error, None);
            Err(error)
        },
    }
}

type IngestedWebhook = (
    IngestWebhookOutcome,
    Option<database::types::ProjectSlug>,
    Vec<crate::metrics::TerminalJobEvent>,
);

pub(crate) fn effective_trusted<'a>(
    project: &'a database::queries::ci_projects::Project,
    trusted_senders: &TrustedSenders,
) -> Vec<&'a database::types::GithubActor> {
    match &project.trust_policy {
        database::types::ci::TrustPolicy::TrustedAuthorsOnly { authors, .. } => authors
            .as_slice()
            .iter()
            .filter(|login| trusted_senders.contains_login(login.as_str()))
            .collect(),
        database::types::ci::TrustPolicy::AnyAuthor => Vec::new(),
    }
}

async fn ingest_github_webhook_inner(
    pool: &database::Pool,
    secret: &WebhookSecret,
    trusted_senders: &TrustedSenders,
    delivery_header: Option<&str>,
    event_header: Option<&str>,
    signature_header: Option<&str>,
    payload: &[u8],
) -> Result<IngestedWebhook, database::Error> {
    let Some(signature) = signature_header else {
        tracing::warn!("rejected GitHub webhook: missing X-Hub-Signature-256 header");
        return Ok((
            IngestWebhookOutcome::InvalidSignature(project_config::SignatureCheck::MalformedHeader),
            None,
            Vec::new(),
        ));
    };
    let check = project_config::verify_github_signature(secret.expose(), payload, signature);
    if check != project_config::SignatureCheck::Valid {
        tracing::warn!(reason = %check, "rejected GitHub webhook: invalid signature");
        return Ok((IngestWebhookOutcome::InvalidSignature(check), None, Vec::new()));
    }

    let Some(raw_delivery) = delivery_header else {
        return Ok((
            IngestWebhookOutcome::BadRequest("missing X-GitHub-Delivery header".to_owned()),
            None,
            Vec::new(),
        ));
    };
    let delivery_id = match database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
        raw_delivery.to_owned(),
    ) {
        Ok(id) => id,
        Err(error) => {
            return Ok((
                IngestWebhookOutcome::BadRequest(format!("X-GitHub-Delivery: {error}")),
                None,
                Vec::new(),
            ));
        },
    };
    let Some(raw_event) = event_header else {
        return Ok((
            IngestWebhookOutcome::BadRequest("missing X-GitHub-Event header".to_owned()),
            None,
            Vec::new(),
        ));
    };
    let event_name = match database::queries::github_webhook_deliveries::WebhookEventName::parse(
        raw_event.to_owned(),
    ) {
        Ok(name) => name,
        Err(error) => {
            return Ok((
                IngestWebhookOutcome::BadRequest(format!("X-GitHub-Event: {error}")),
                None,
                Vec::new(),
            ));
        },
    };

    let parsed = match project_config::parse_github_webhook(event_name.as_str(), payload) {
        Ok(parsed) => parsed,
        Err(error) => {
            tracing::warn!(
                delivery_id = delivery_id.as_str(),
                event = event_name.as_str(),
                %error,
                "rejected malformed GitHub webhook payload"
            );
            return Ok((IngestWebhookOutcome::BadRequest(error.to_string()), None, Vec::new()));
        },
    };

    let shared = std::sync::Arc::new((delivery_id, event_name, parsed, trusted_senders.clone()));
    let (outcome, project_slug, superseded_events) = pool
        .write(async move |connection| {
            let shared = std::sync::Arc::clone(&shared);
            let (delivery_id_ref, event_name_ref, parsed_ref, trusted_senders) = &*shared;
            let recorded = database::queries::github_webhook_deliveries::record_delivery(
                connection,
                delivery_id_ref,
                event_name_ref,
            )
            .await?;
            if recorded
                == database::queries::github_webhook_deliveries::RecordDeliveryOutcome::Duplicate
            {
                tracing::info!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    "ignored duplicate GitHub webhook delivery"
                );
                return Ok((
                    IngestWebhookOutcome::Duplicate {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                    },
                    None,
                    Vec::new(),
                ));
            }

            let event = match parsed_ref {
                project_config::ParsedWebhookEvent::Ignored(reason) => {
                    tracing::info!(
                        delivery_id = delivery_id_ref.as_str(),
                        event = event_name_ref.as_str(),
                        %reason,
                        "ignored GitHub webhook event"
                    );
                    return Ok((
                        IngestWebhookOutcome::Ignored {
                            delivery_id: delivery_id_ref.as_str().to_owned(),
                            reason: reason.to_string(),
                        },
                        None,
                        Vec::new(),
                    ));
                },
                project_config::ParsedWebhookEvent::Event(event) => event,
            };

            let Some(raw_repo_id) = event.repository_id() else {
                let reason = "webhook payload is missing repository.id".to_owned();
                tracing::warn!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    %reason,
                    "rejected GitHub webhook"
                );
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    None,
                    Vec::new(),
                ));
            };
            let Ok(repo_id_i64) = i64::try_from(raw_repo_id.get()) else {
                let reason = "repository.id exceeds positive bigint range".to_owned();
                tracing::warn!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    %reason,
                    "rejected GitHub webhook"
                );
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    None,
                    Vec::new(),
                ));
            };
            let Ok(repo_id) = database::types::PositiveBigint::try_from(repo_id_i64) else {
                let reason = "repository.id must be positive".to_owned();
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    None,
                    Vec::new(),
                ));
            };

            let Some(project) =
                database::queries::ci_projects::find_project_by_github_repo_id(connection, repo_id)
                    .await?
            else {
                let reason = format!("repository id {} is not registered", raw_repo_id.get());
                tracing::warn!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    repo_id = raw_repo_id.get(),
                    "rejected GitHub webhook for unregistered repository"
                );
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    None,
                    Vec::new(),
                ));
            };
            let project_slug = Some(project.slug.clone());
            if !project.enabled {
                let reason = format!("project '{}' is disabled", project.slug.as_str());
                tracing::warn!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    project_id = *project.id,
                    "rejected GitHub webhook for disabled project"
                );
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    project_slug,
                    Vec::new(),
                ));
            }
            if project.installation_id.is_none() {
                let reason = format!(
                    "GitHub App is not installed on '{}/{}'",
                    project.github_owner.as_str(),
                    project.github_repo.as_str()
                );
                tracing::error!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    project_id = *project.id,
                    github_owner = project.github_owner.as_str(),
                    github_repo = project.github_repo.as_str(),
                    "rejected GitHub webhook: App not installed on repository"
                );
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    project_slug,
                    Vec::new(),
                ));
            }

            let expected_repo_url = format!(
                "https://github.com/{}/{}",
                project.github_owner.as_str(),
                project.github_repo.as_str()
            );
            if !event.repo_url().eq_ignore_ascii_case(&expected_repo_url) {
                let reason = "webhook repository URL does not match registered project".to_owned();
                tracing::warn!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    project_id = *project.id,
                    webhook_url = event.repo_url(),
                    "rejected GitHub webhook: repository URL mismatch"
                );
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    project_slug,
                    Vec::new(),
                ));
            }

            let effective_trusted: Vec<_> = effective_trusted(&project, trusted_senders)
                .into_iter()
                .map(database::types::GithubActor::as_str)
                .collect();
            let trust = project_config::evaluate_webhook_trust(event, &effective_trusted, false);
            let input = build_create_run_input(&project, event);
            if matches!(event, project_config::WebhookEvent::Push(_))
                && trust == project_config::TrustCheck::Trusted
                && let Ok(input) = &input
            {
                database::queries::mcp_actions::remember_push(connection, repo_id, input).await?;
            }
            if let project_config::WebhookEvent::Push(push) = event
                && !should_accept_push_ref(&project, push)
            {
                tracing::info!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    project = project.slug.as_str(),
                    project_id = *project.id,
                    branch = push.branch(),
                    default_branch = &*project.default_branch,
                    "ignored push webhook to a branch other than the default branch"
                );
                return Ok((
                    IngestWebhookOutcome::Ignored {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason: "push to a branch other than the default branch".to_owned(),
                    },
                    project_slug,
                    Vec::new(),
                ));
            }

            if effective_trusted.is_empty() {
                let reason = "project has no sender in the trusted allowlist".to_owned();
                tracing::warn!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    project_id = *project.id,
                    "rejected GitHub webhook: empty effective trusted allowlist"
                );
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    project_slug,
                    Vec::new(),
                ));
            }

            if trust != project_config::TrustCheck::Trusted {
                let reason = trust.to_string();
                tracing::warn!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    project_id = *project.id,
                    %reason,
                    "rejected untrusted GitHub webhook"
                );
                return Ok((
                    IngestWebhookOutcome::Rejected {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    project_slug,
                    Vec::new(),
                ));
            }

            let create_input = match input {
                Ok(input) => input,
                Err(reason) => {
                    tracing::warn!(
                        delivery_id = delivery_id_ref.as_str(),
                        event = event_name_ref.as_str(),
                        project_id = *project.id,
                        %reason,
                        "rejected GitHub webhook: invalid run fields"
                    );
                    return Ok((
                        IngestWebhookOutcome::Rejected {
                            delivery_id: delivery_id_ref.as_str().to_owned(),
                            reason,
                        },
                        project_slug,
                        Vec::new(),
                    ));
                },
            };

            assert_eq!(create_input.project_id, project.id);
            assert!(is_github_triggered(create_input.trigger.event()));

            if let Some(existing_run_id) =
                database::queries::ci_runs::find_matching_webhook_run(connection, &create_input)
                    .await?
            {
                tracing::info!(
                    delivery_id = delivery_id_ref.as_str(),
                    event = event_name_ref.as_str(),
                    project = project.slug.as_str(),
                    project_id = *project.id,
                    run_id = *existing_run_id,
                    head_sha = create_input.head_sha.as_str(),
                    "deduplicated GitHub webhook with matching trigger, ref, head and base"
                );
                requeue_superseded_run(connection, existing_run_id).await?;
                if is_default_branch_push(event, &project.default_branch) {
                    enqueue_project_config_sync_if_unclaimed(connection, project.id).await?;
                }
                let superseded_events =
                    observe_webhook_ref(connection, existing_run_id, event, &create_input.ref_name)
                        .await?;
                return Ok((
                    IngestWebhookOutcome::Deduplicated {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        run_id: existing_run_id,
                    },
                    project_slug,
                    superseded_events,
                ));
            }

            let created = database::queries::ci_runs::create_run(connection, &create_input).await?;
            let run_with_jobs = match created {
                database::queries::ci_runs::CreateRunOutcome::Created(run_with_jobs) => {
                    run_with_jobs
                },
                database::queries::ci_runs::CreateRunOutcome::ProjectNotFound
                | database::queries::ci_runs::CreateRunOutcome::ProjectDisabled
                | database::queries::ci_runs::CreateRunOutcome::AppNotInstalled
                | database::queries::ci_runs::CreateRunOutcome::InvalidTriggerRef
                | database::queries::ci_runs::CreateRunOutcome::InvalidDag => {
                    let reason = format!("unable to create run: {created:?}");
                    return Ok((
                        IngestWebhookOutcome::Rejected {
                            delivery_id: delivery_id_ref.as_str().to_owned(),
                            reason,
                        },
                        project_slug,
                        Vec::new(),
                    ));
                },
            };
            let Some(job) = run_with_jobs.jobs.first() else {
                unreachable!("webhook run creates exactly one job");
            };
            enqueue_run_check_run_report(connection, run_with_jobs.run.id, CheckRunStage::Queued)
                .await?;
            enqueue_check_run_report(connection, job.id, CheckRunStage::Queued).await?;
            if is_default_branch_push(event, &project.default_branch) {
                enqueue_project_config_sync_if_unclaimed(connection, project.id).await?;
            }
            let superseded_events = observe_webhook_ref(
                connection,
                run_with_jobs.run.id,
                event,
                &create_input.ref_name,
            )
            .await?;
            tracing::info!(
                delivery_id = delivery_id_ref.as_str(),
                event = event_name_ref.as_str(),
                project = project.slug.as_str(),
                project_id = *project.id,
                run_id = *run_with_jobs.run.id,
                job_id = *job.id,
                head_sha = run_with_jobs.run.head_sha.as_str(),
                "accepted GitHub webhook and queued run"
            );
            Ok((
                IngestWebhookOutcome::Accepted(AcceptedWebhook {
                    delivery_id: delivery_id_ref.as_str().to_owned(),
                    run_id: run_with_jobs.run.id,
                    job_id: job.id,
                }),
                project_slug,
                superseded_events,
            ))
        })
        .await?;
    let span = tracing::Span::current();
    if let Some(ref slug) = project_slug {
        span.record("project", slug.as_str());
    }
    match outcome {
        IngestWebhookOutcome::Accepted(ref accepted) => {
            span.record("run_id", *accepted.run_id);
            span.record("job_id", *accepted.job_id);
        },
        IngestWebhookOutcome::Deduplicated { run_id, .. } => {
            span.record("run_id", *run_id);
        },
        IngestWebhookOutcome::InvalidSignature(_)
        | IngestWebhookOutcome::BadRequest(_)
        | IngestWebhookOutcome::Duplicate { .. }
        | IngestWebhookOutcome::Ignored { .. }
        | IngestWebhookOutcome::Rejected { .. } => {},
    }
    Ok((outcome, project_slug, superseded_events))
}

async fn observe_webhook_ref(
    connection: &mut database::WriteConnection<'_>,
    replacing_run_id: database::types::RunId,
    event: &project_config::WebhookEvent,
    event_ref: &database::types::GitRefName,
) -> Result<Vec<crate::metrics::TerminalJobEvent>, database::Error> {
    let source_ref = match event {
        project_config::WebhookEvent::PullRequest(pr) if pr.is_same_repository() => {
            pr.head_branch().map(|name| format!("refs/heads/{name}"))
        },
        _ => None,
    };
    let superseded = database::queries::ci_runs::observe_webhook_ref(
        connection,
        replacing_run_id,
        event_ref,
        source_ref.as_deref(),
    )
    .await?;
    let mut events = Vec::with_capacity(superseded.len());
    for cancelled in &superseded {
        tracing::info!(
            run_id = *cancelled.run.run.id,
            replacing_run_id = *replacing_run_id,
            ref_name = cancelled.run.run.ref_name.as_str(),
            "cancelled queued run superseded by a newer commit"
        );
        events.extend(
            crate::ci_runs::conclude_cancelled_run(
                connection,
                &cancelled.run,
                &cancelled.newly_cancelled,
            )
            .await?,
        );
    }
    Ok(events)
}

async fn requeue_superseded_run(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
) -> Result<(), database::Error> {
    let Some(existing) = database::queries::ci_runs::get_run(connection, run_id).await? else {
        unreachable!("run {} was found earlier in this serializable transaction", *run_id);
    };
    if !matches!(
        existing.run.lifecycle,
        database::queries::ci_runs::RunLifecycle::Cancelled {
            reason: database::types::RunCancelReason::Superseded,
            ..
        }
    ) {
        return Ok(());
    }
    let mut requeued_any = false;
    for job in &existing.jobs {
        let outcome = database::queries::ci_runs::rerun_job(connection, job.id).await?;
        if let database::queries::ci_runs::RerunJobOutcome::Requeued { job, .. } = outcome {
            tracing::info!(
                run_id = *run_id,
                job_id = *job.id,
                "requeued superseded run because a ref points at its commit again"
            );
            enqueue_check_run_report(connection, job.id, CheckRunStage::Queued).await?;
            requeued_any = true;
        }
    }
    if requeued_any {
        enqueue_run_check_run_report(connection, run_id, CheckRunStage::Queued).await?;
    }
    Ok(())
}

fn build_create_run_input(
    project: &database::queries::ci_projects::Project,
    event: &project_config::WebhookEvent,
) -> Result<database::queries::ci_runs::CreateRunInput, String> {
    let sender =
        event.sender_login().ok_or_else(|| "webhook payload is missing sender.login".to_owned())?;
    let actor = database::types::GithubActor::try_from(sender.to_owned())
        .map_err(|error| format!("invalid actor: {error}"))?;
    let head_sha = database::types::Commit::try_from(event.commit_sha())
        .map_err(|error| format!("invalid head_sha: {error}"))?;

    let (trigger, ref_name) = match event {
        project_config::WebhookEvent::Push(push) => {
            let ref_name = database::types::GitRefName::try_from(push.ref_name())
                .map_err(|error| format!("invalid ref_name: {error}"))?;
            let base_sha = match push.before_sha() {
                Some(raw_base) => Some(
                    database::types::Commit::try_from(raw_base)
                        .map_err(|error| format!("invalid base_sha: {error}"))?,
                ),
                None => None,
            };
            (database::queries::ci_runs::RunTrigger::Push { base_sha }, ref_name)
        },
        project_config::WebhookEvent::PullRequest(pull_request) => {
            let raw_base_sha = pull_request.base_sha().ok_or_else(|| {
                "pull_request payload is missing pull_request.base.sha".to_owned()
            })?;
            let base_sha = database::types::Commit::try_from(raw_base_sha)
                .map_err(|error| format!("invalid base_sha: {error}"))?;
            let raw_number = i32::try_from(pull_request.number().get())
                .map_err(|_| "pull_request number exceeds positive integer range".to_owned())?;
            let pr_number = database::types::PositiveInteger::try_from(raw_number)
                .map_err(|error| format!("invalid pr_number: {error}"))?;
            let ref_name = database::types::GitRefName::try_from(format!(
                "refs/pull/{}/head",
                pull_request.number()
            ))
            .map_err(|error| format!("invalid ref_name: {error}"))?;
            (database::queries::ci_runs::RunTrigger::PullRequest { base_sha, pr_number }, ref_name)
        },
    };

    Ok(ci_input(project, trigger, ref_name, head_sha, actor))
}

pub(crate) fn ci_input(
    project: &database::queries::ci_projects::Project,
    trigger: database::queries::ci_runs::RunTrigger,
    ref_name: database::types::GitRefName,
    head_sha: database::types::Commit,
    actor: database::types::GithubActor,
) -> database::queries::ci_runs::CreateRunInput {
    let job_name = database::types::JobName::try_from(DEFAULT_JOB_NAME.to_owned())
        .unwrap_or_else(|_| unreachable!("DEFAULT_JOB_NAME is a valid JobName"));
    let depends_on = database::types::ci::JobDependencies::parse(Vec::new(), &job_name)
        .unwrap_or_else(|_| unreachable!("empty job dependencies are valid"));
    let spec_json = database::types::ci::JobSpecJson::parse_str("{}")
        .unwrap_or_else(|_| unreachable!("empty JSON object is a valid JobSpecJson"));
    let max_attempts = database::types::ci::MaxAttempts::DEFAULT;

    database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger,
        ref_name,
        head_sha,
        actor,
        jobs: vec![database::queries::ci_runs::NewJobSpec {
            name: job_name,
            kind: database::types::JobKind::NixEval,
            depends_on,
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: project.default_labels.clone(),
            spec_json,
            max_attempts,
        }],
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn strip_ansi_removes_sgr_osc_and_control_bytes() {
        let input = concat!(
            "\x1b[31merror:\x1b[0m build failed\r\n",
            "\x1b]8;;https://example.com\x07link\x1b]8;;\x1b\\\x00\x7f\tok\n",
            "\x1b]0;unterminated title\nnext line survives\n",
        );
        assert_eq!(
            crate::github::strip_ansi(input),
            "error: build failed\nlink\tok\n\nnext line survives\n"
        );
    }

    #[test]
    fn format_log_tail_ignores_backticks_in_discarded_prefix() {
        let mut raw = vec![b'`'; 40_000];
        raw.push(b'\n');
        for index in 0..4_000 {
            raw.extend_from_slice(format!("clean tail line {index:04}\n").as_bytes());
        }
        let formatted = crate::github::format_log_tail_markdown(
            &raw,
            false,
            crate::github::CHECK_RUN_OUTPUT_BYTES_MAX,
        );
        assert!(formatted.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
        assert!(formatted.starts_with(crate::github::TRUNCATION_NOTICE));
        assert!(formatted.contains("```text\n"));
        assert!(!formatted.contains("````text\n"));
        assert!(formatted.ends_with("\n```"));
        assert!(formatted.contains("clean tail line 3999"));
    }

    #[test]
    fn report_check_run_rejects_non_positive_job_id_on_deserialize() {
        let valid =
            crate::github::ReportCheckRun::queued(database::types::JobId::try_from(7).unwrap());
        let json = serde_json::to_value(valid).unwrap();
        assert_eq!(json, serde_json::json!({ "job_id": 7, "stage": "queued" }));
        let round_trip: crate::github::ReportCheckRun = serde_json::from_value(json).unwrap();
        assert_eq!(round_trip, valid);

        let run_valid = crate::github::ReportCheckRun::run_completed(
            database::types::RunId::try_from(9).unwrap(),
        );
        let run_json = serde_json::to_value(run_valid).unwrap();
        assert_eq!(run_json, serde_json::json!({ "run_id": 9, "stage": "completed" }));
        let run_round_trip: crate::github::ReportCheckRun =
            serde_json::from_value(run_json).unwrap();
        assert_eq!(run_round_trip, run_valid);

        let invalid = serde_json::from_value::<crate::github::ReportCheckRun>(
            serde_json::json!({ "job_id": 0, "stage": "queued" }),
        );
        assert!(invalid.is_err());

        let both_ids = serde_json::from_value::<crate::github::ReportCheckRun>(
            serde_json::json!({ "job_id": 1, "run_id": 1, "stage": "queued" }),
        );
        assert!(both_ids.is_err());
    }

    #[test]
    fn trusted_senders_rejects_over_limit() {
        let over: String = (0..=crate::github::TRUSTED_SENDERS_MAX)
            .map(|index| format!("user{index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(matches!(
            over.parse::<crate::github::TrustedSenders>(),
            Err(crate::github::TrustedSendersError::TooMany { .. })
        ));
    }

    #[test]
    fn format_log_tail_stays_under_65535_bytes_with_multibyte_utf8_and_backticks() {
        let mut raw = Vec::new();
        for index in 0..4_000 {
            raw.extend_from_slice(
                format!("\x1b[32mline {index:04}: 🦀 ```nested fence``` trailing\x1b[0m\n")
                    .as_bytes(),
            );
        }
        let formatted = crate::github::format_log_tail_markdown(
            &raw,
            false,
            crate::github::CHECK_RUN_OUTPUT_BYTES_MAX,
        );
        assert!(formatted.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
        assert!(formatted.starts_with(crate::github::TRUNCATION_NOTICE));
        assert!(formatted.contains("````text\n"));
        assert!(formatted.ends_with("\n````"));
        assert!(!formatted.contains("\x1b["));
        assert!(formatted.contains("line 3999"));
    }

    #[test]
    fn check_run_name_and_details_url_match_walking_skeleton() {
        let pr = database::types::RunTriggerEvent::PullRequest;
        let push = database::types::RunTriggerEvent::Push;
        let idle = database::types::RunTriggerEvent::Idle;
        let job = |name: &str| database::types::JobName::try_from(name).unwrap();
        assert_eq!(crate::github::check_run_name(pr, &job("nix-eval")), "garimpo / nix-eval");
        assert_eq!(
            crate::github::check_run_name(pr, &job("nix-flake-check")),
            "garimpo / nix flake check"
        );
        assert_eq!(crate::github::check_run_name(push, &job("clippy")), "garimpo (push) / clippy");
        assert_eq!(crate::github::check_run_name(idle, &job("fuzz")), "garimpo / fuzz");
        let run_id = database::types::RunId::try_from(42).unwrap();
        assert_eq!(
            crate::github::details_url("https://garimpo.tail174781.ts.net/", run_id),
            "https://garimpo.tail174781.ts.net/runs/42"
        );
    }

    #[test]
    fn shadow_mode_maps_every_terminal_lifecycle_to_neutral_conclusion() {
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400);
        let worker_id = database::types::WorkerId::try_from(1).unwrap();
        let lease_id = database::types::LeaseId::try_from(1).unwrap();
        let non_terminal = [
            database::queries::ci_runs::JobLifecycle::Queued { last_lease_id: None },
            database::queries::ci_runs::JobLifecycle::Leased {
                worker_id,
                lease_id,
                lease_expires_at: now + time::Duration::seconds(60),
            },
            database::queries::ci_runs::JobLifecycle::Running {
                worker_id,
                lease_id,
                lease_expires_at: now + time::Duration::seconds(60),
                started_at: now,
            },
        ];
        for lifecycle in &non_terminal {
            assert_eq!(
                crate::github::conclusion_for(database::types::ProjectMode::Gate, lifecycle),
                None
            );
            assert_eq!(
                crate::github::conclusion_for(database::types::ProjectMode::Shadow, lifecycle),
                None
            );
        }
        let terminal = [
            (
                database::queries::ci_runs::JobLifecycle::Succeeded {
                    worker_id,
                    lease_id,
                    started_at: now,
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: None,
                },
                crate::github::CheckRunConclusion::Success,
            ),
            (
                database::queries::ci_runs::JobLifecycle::Failed {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at: now + time::Duration::seconds(5),
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                crate::github::CheckRunConclusion::Failure,
            ),
            (
                database::queries::ci_runs::JobLifecycle::Cancelled {
                    leased_by: None,
                    started_at: None,
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: None,
                },
                crate::github::CheckRunConclusion::Cancelled,
            ),
            (
                database::queries::ci_runs::JobLifecycle::TimedOut {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: None,
                },
                crate::github::CheckRunConclusion::TimedOut,
            ),
            (
                database::queries::ci_runs::JobLifecycle::WorkerLost {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: None,
                },
                crate::github::CheckRunConclusion::Failure,
            ),
        ];
        for (lifecycle, gate_conclusion) in &terminal {
            assert_eq!(
                crate::github::conclusion_for(database::types::ProjectMode::Gate, lifecycle),
                Some(*gate_conclusion)
            );
            assert_eq!(
                crate::github::conclusion_for(database::types::ProjectMode::Shadow, lifecycle),
                Some(crate::github::CheckRunConclusion::Neutral)
            );
        }
    }

    #[test]
    fn check_run_output_header_formats_all_lifecycles_for_gate_and_shadow() {
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400);
        let worker_id = database::types::WorkerId::try_from(1).unwrap();
        let lease_id = database::types::LeaseId::try_from(1).unwrap();
        let custom_summary =
            database::types::SummaryMarkdown::try_from("custom detail".to_owned()).unwrap();
        let make_context =
            |mode: database::types::ProjectMode,
             lifecycle: database::queries::ci_runs::JobLifecycle| {
                let project = database::queries::ci_projects::Project {
                    id: database::types::ProjectId::try_from(1).unwrap(),
                    slug: database::types::ProjectSlug::try_from("elo".to_owned()).unwrap(),
                    github_owner: database::types::GithubLogin::try_from("lorenzolfm".to_owned())
                        .unwrap(),
                    github_repo: database::types::GithubRepoName::try_from("elo".to_owned())
                        .unwrap(),
                    github_repo_id: Some(database::types::PositiveBigint::try_from(1001).unwrap()),
                    installation_id: Some(database::types::PositiveBigint::try_from(77).unwrap()),
                    default_branch: database::types::NonEmptyText::try_from("main".to_owned())
                        .unwrap(),
                    visibility: database::types::ProjectVisibility::Private,
                    mode,
                    trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                    default_labels: database::types::ci::Labels::empty(),
                    synced_config_toml: None,
                    config_override_toml: None,
                    cache_name: None,
                    enabled: true,
                    managed_in_git: true,
                    created_at: now,
                    updated_at: now,
                };
                let run = database::queries::ci_runs::RunRecord {
                    id: database::types::RunId::try_from(42).unwrap(),
                    project_id: project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main".to_owned())
                        .unwrap(),
                    head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
                    priority: database::types::ci::RunPriority::High,
                    actor: database::types::GithubActor::try_from("lorenzolfm".to_owned()).unwrap(),
                    lifecycle: database::queries::ci_runs::RunLifecycle::Running {
                        started_at: now,
                    },
                    version: database::types::PositiveBigint::try_from(1).unwrap(),
                    root_flake_has_x86_64_linux_checks: None,
                    github_check_run_id: None,
                    created_at: now,
                    updated_at: now,
                };
                let job = database::queries::ci_runs::JobRecord {
                    id: database::types::JobId::try_from(9).unwrap(),
                    public_id: "01950000-0000-7000-8000-000000000009".parse().unwrap(),
                    run_id: run.id,
                    name: database::types::JobName::try_from("flake-check".to_owned()).unwrap(),
                    kind: database::types::JobKind::Step,
                    depends_on: database::types::ci::JobDependencies::empty(),
                    required_arch: database::types::WorkerArch::X86_64,
                    required_labels: database::types::ci::Labels::empty(),
                    spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
                    attempt: database::types::NonNegativeSmallint::try_from(1).unwrap(),
                    max_attempts: database::types::ci::MaxAttempts::DEFAULT,
                    github_check_run_id: None,
                    lifecycle,
                    created_at: now,
                    updated_at: now,
                };
                database::queries::ci_runs::JobCheckContext {
                    project,
                    run,
                    job,
                    summary_json: serde_json::json!({}),
                }
            };

        let cases = [
            (
                database::queries::ci_runs::JobLifecycle::Queued { last_lease_id: None },
                ": queued",
                ": shadow (queued)",
                "not gating",
            ),
            (
                database::queries::ci_runs::JobLifecycle::Running {
                    worker_id,
                    lease_id,
                    lease_expires_at: now + time::Duration::seconds(60),
                    started_at: now,
                },
                ": in progress",
                ": shadow (in progress)",
                "not gating",
            ),
            (
                database::queries::ci_runs::JobLifecycle::Succeeded {
                    worker_id,
                    lease_id,
                    started_at: now,
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: Some(custom_summary.clone()),
                },
                ": passed",
                ": shadow passed",
                "Shadow run (not gating): custom detail",
            ),
            (
                database::queries::ci_runs::JobLifecycle::Failed {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at: now + time::Duration::seconds(5),
                    exit_code: std::num::NonZeroI32::new(2),
                    summary_markdown: None,
                },
                ": failed (exit code 2)",
                ": shadow failed (exit code 2)",
                "not gating",
            ),
            (
                database::queries::ci_runs::JobLifecycle::Cancelled {
                    leased_by: None,
                    started_at: None,
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: None,
                },
                ": cancelled",
                ": shadow cancelled",
                "not gating",
            ),
            (
                database::queries::ci_runs::JobLifecycle::TimedOut {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: None,
                },
                ": timed out",
                ": shadow timed out",
                "not gating",
            ),
            (
                database::queries::ci_runs::JobLifecycle::WorkerLost {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: None,
                },
                ": worker lost",
                ": shadow worker lost",
                "not gating",
            ),
            (
                database::queries::ci_runs::JobLifecycle::WorkerLost {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at: now + time::Duration::seconds(5),
                    summary_markdown: Some(custom_summary),
                },
                ": infrastructure failure",
                ": shadow infrastructure failure",
                "Shadow run (not gating): custom detail",
            ),
        ];

        for (lifecycle, gate_suffix, shadow_suffix, shadow_summary_part) in cases {
            let (gate_title, gate_summary) = crate::github::check_run_output_header(&make_context(
                database::types::ProjectMode::Gate,
                lifecycle.clone(),
            ));
            assert!(gate_title.ends_with(gate_suffix), "gate title: {gate_title}");
            assert!(!gate_summary.contains("not gating"), "gate summary: {gate_summary}");

            let (shadow_title, shadow_summary) = crate::github::check_run_output_header(
                &make_context(database::types::ProjectMode::Shadow, lifecycle),
            );
            assert!(shadow_title.ends_with(shadow_suffix), "shadow title: {shadow_title}");
            assert!(
                shadow_summary.contains(shadow_summary_part),
                "shadow summary: {shadow_summary}"
            );
        }

        let ansi_only =
            database::types::SummaryMarkdown::try_from("\x1b[31m\x1b[0m".to_owned()).unwrap();
        let ansi_only_lifecycle = database::queries::ci_runs::JobLifecycle::Failed {
            worker_id,
            lease_id,
            started_at: Some(now),
            finished_at: now + time::Duration::seconds(5),
            exit_code: std::num::NonZeroI32::new(1),
            summary_markdown: Some(ansi_only),
        };
        let (_, gate_ansi_summary) = crate::github::check_run_output_header(&make_context(
            database::types::ProjectMode::Gate,
            ansi_only_lifecycle.clone(),
        ));
        assert!(
            gate_ansi_summary.contains("Run #42 failed"),
            "expected gate fallback summary, got: {gate_ansi_summary}"
        );
        let (_, shadow_ansi_summary) = crate::github::check_run_output_header(&make_context(
            database::types::ProjectMode::Shadow,
            ansi_only_lifecycle,
        ));
        assert!(
            shadow_ansi_summary.contains("Shadow run #42 failed"),
            "expected shadow fallback summary, got: {shadow_ansi_summary}"
        );
    }

    #[test]
    fn run_check_run_output_handles_timeout_failure_and_truncates_large_job_cells() {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let project = database::queries::ci_projects::Project {
            cache_name: None,
            default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
            id: database::types::ProjectId::try_from(1).unwrap(),
            slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
            github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
            github_repo: database::types::GithubRepoName::try_from("garimpo").unwrap(),
            github_repo_id: Some(database::types::PositiveBigint::try_from(100).unwrap()),
            installation_id: Some(database::types::PositiveBigint::try_from(200).unwrap()),
            visibility: database::types::ProjectVisibility::Private,
            mode: database::types::ProjectMode::Gate,
            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
            default_labels: database::types::ci::Labels::empty(),
            synced_config_toml: None,
            config_override_toml: None,
            enabled: true,
            managed_in_git: false,
            created_at: now,
            updated_at: now,
        };
        let run = database::queries::ci_runs::RunRecord {
            id: database::types::RunId::try_from(7).unwrap(),
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
            priority: database::types::ci::RunPriority::High,
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            lifecycle: database::queries::ci_runs::RunLifecycle::Failed {
                started_at: now,
                finished_at: now,
            },
            version: database::types::PositiveBigint::try_from(2).unwrap(),
            root_flake_has_x86_64_linux_checks: None,
            github_check_run_id: None,
            created_at: now,
            updated_at: now,
        };
        let run_id = run.id;
        let make_job = |id: i64, name: &str, lifecycle| database::queries::ci_runs::JobRecord {
            id: database::types::JobId::try_from(id).unwrap(),
            public_id: "01950000-0000-7000-8000-000000000009".parse().unwrap(),
            run_id,
            name: database::types::JobName::try_from(name).unwrap(),
            kind: database::types::JobKind::Step,
            depends_on: database::types::ci::JobDependencies::parse(
                Vec::new(),
                &database::types::JobName::try_from(name).unwrap(),
            )
            .unwrap(),
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::empty(),
            spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
            lifecycle,
            attempt: database::types::NonNegativeSmallint::try_from(1).unwrap(),
            max_attempts: database::types::ci::MaxAttempts::try_new(1).unwrap(),
            github_check_run_id: None,
            created_at: now,
            updated_at: now,
        };
        let huge_summary = database::types::SummaryMarkdown::try_from("x".repeat(40_000)).unwrap();
        let worker_id = database::types::WorkerId::try_from(1).unwrap();
        let lease_id = database::types::LeaseId::try_from(1).unwrap();
        let context = database::queries::ci_runs::RunCheckContext {
            project,
            run,
            jobs: vec![
                make_job(
                    1,
                    "slow-step",
                    database::queries::ci_runs::JobLifecycle::TimedOut {
                        worker_id,
                        lease_id,
                        started_at: Some(now),
                        finished_at: now,
                        summary_markdown: Some(huge_summary),
                    },
                ),
                make_job(
                    2,
                    "fast-step",
                    database::queries::ci_runs::JobLifecycle::Succeeded {
                        worker_id,
                        lease_id,
                        started_at: now,
                        finished_at: now,
                        summary_markdown: Some(
                            database::types::SummaryMarkdown::try_from("ok").unwrap(),
                        ),
                    },
                ),
            ],
        };
        let (title, summary, text) = crate::github::run_check_run_output(&context);
        assert_eq!(title, "garimpo (push) / all: failed (1 timed out, 1/2 passed)");
        assert!(summary.contains("1 timed out"));
        let table = text.expect("terminal run includes table");
        assert!(table.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
        assert!(table.contains("`slow-step`"));
        assert!(table.contains("`fast-step`"));
    }

    #[test]
    fn sync_project_config_round_trips_and_rejects_invalid_wire_values() {
        let project_id = database::types::ProjectId::try_from(42).unwrap();
        let message = crate::github::SyncProjectConfig::new(project_id);
        let serialized = serde_json::to_string(&message).unwrap();
        assert_eq!(serialized, r#"{"project_id":42}"#);
        let decoded: crate::github::SyncProjectConfig = serde_json::from_str(&serialized).unwrap();
        assert_eq!(decoded, message);
        assert_eq!(decoded.project_id(), project_id);

        for bad in [
            r#"{"project_id":0}"#,
            r#"{"project_id":-1}"#,
            r#"{"project_id":42,"extra":true}"#,
            "{}",
        ] {
            assert!(
                serde_json::from_str::<crate::github::SyncProjectConfig>(bad).is_err(),
                "expected invalid payload to fail: {bad}"
            );
        }
    }

    #[test]
    fn conclusion_for_job_handles_mutation_diff_advisory_blocking_and_incomplete() {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let worker_id = database::types::WorkerId::try_from(1).unwrap();
        let lease_id = database::types::LeaseId::try_from(1).unwrap();
        let make_job = |spec: serde_json::Value, lifecycle| database::queries::ci_runs::JobRecord {
            id: database::types::JobId::try_from(10).unwrap(),
            public_id: "01950000-0000-7000-8000-000000000010".parse().unwrap(),
            run_id: database::types::RunId::try_from(1).unwrap(),
            name: database::types::JobName::try_from("mutation-diff").unwrap(),
            kind: database::types::JobKind::Mutation,
            depends_on: database::types::ci::JobDependencies::empty(),
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::empty(),
            spec_json: database::types::ci::JobSpecJson::parse_str(&spec.to_string()).unwrap(),
            lifecycle,
            attempt: database::types::NonNegativeSmallint::try_from(1).unwrap(),
            max_attempts: database::types::ci::MaxAttempts::DEFAULT,
            github_check_run_id: None,
            created_at: now,
            updated_at: now,
        };
        let succeeded = database::queries::ci_runs::JobLifecycle::Succeeded {
            worker_id,
            lease_id,
            started_at: now,
            finished_at: now,
            summary_markdown: None,
        };
        let incomplete = database::queries::ci_runs::JobLifecycle::Incomplete {
            worker_id,
            lease_id,
            started_at: now,
            finished_at: now,
            summary_markdown: None,
        };
        let failed = database::queries::ci_runs::JobLifecycle::Failed {
            worker_id,
            lease_id,
            started_at: Some(now),
            finished_at: now,
            exit_code: std::num::NonZeroI32::new(2),
            summary_markdown: None,
        };

        let advisory_spec = serde_json::json!({ "mode": "diff", "fail_on_survivor": false });
        let blocking_spec = serde_json::json!({ "mode": "diff", "fail_on_survivor": true });

        assert_eq!(
            crate::github::conclusion_for_job(
                database::types::ProjectMode::Gate,
                &make_job(advisory_spec.clone(), succeeded.clone()),
                &serde_json::json!({ "missed": 0 }),
            ),
            Some(crate::github::CheckRunConclusion::Success),
        );
        assert_eq!(
            crate::github::conclusion_for_job(
                database::types::ProjectMode::Gate,
                &make_job(advisory_spec.clone(), succeeded.clone()),
                &serde_json::json!({ "missed": 2 }),
            ),
            Some(crate::github::CheckRunConclusion::Neutral),
        );
        assert_eq!(
            crate::github::conclusion_for_job(
                database::types::ProjectMode::Gate,
                &make_job(advisory_spec, incomplete),
                &serde_json::json!({ "missed": 1 }),
            ),
            Some(crate::github::CheckRunConclusion::Neutral),
        );
        assert_eq!(
            crate::github::conclusion_for_job(
                database::types::ProjectMode::Gate,
                &make_job(blocking_spec.clone(), failed),
                &serde_json::json!({ "missed": 2 }),
            ),
            Some(crate::github::CheckRunConclusion::Failure),
        );
        assert_eq!(
            crate::github::conclusion_for_job(
                database::types::ProjectMode::Shadow,
                &make_job(blocking_spec, succeeded),
                &serde_json::json!({ "missed": 0 }),
            ),
            Some(crate::github::CheckRunConclusion::Neutral),
        );
    }

    #[test]
    fn routes_tag_and_branch_glob_pushes_and_protects_default_branch_sync() {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let synced_toml = "\
[project]
slug = \"garimpo\"
repo_url = \"https://github.com/lorenzolfm/garimpo\"
default_branch = \"main\"

[triggers]
on_push = true
branches = [\"main\", \"release/*\"]

[[fuzz_targets]]
name = \"parser\"
image = \"ghcr.io/lorenzolfm/garimpo:main\"
binary = \"/targets/parser\"
default_duration_seconds = 300
cpu_millicores = 1000
memory_mib = 512
";
        let project = database::queries::ci_projects::Project {
            id: database::types::ProjectId::try_from(1).unwrap(),
            slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
            github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
            github_repo: database::types::GithubRepoName::try_from("garimpo").unwrap(),
            github_repo_id: Some(database::types::PositiveBigint::try_from(100).unwrap()),
            installation_id: Some(database::types::PositiveBigint::try_from(200).unwrap()),
            default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
            visibility: database::types::ProjectVisibility::Private,
            mode: database::types::ProjectMode::Gate,
            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
            default_labels: database::types::ci::Labels::empty(),
            synced_config_toml: Some(
                database::types::ConfigToml::try_from(synced_toml.to_owned()).unwrap(),
            ),
            config_override_toml: None,
            cache_name: None,
            enabled: true,
            managed_in_git: false,
            created_at: now,
            updated_at: now,
        };
        let sha = "a".repeat(40);
        let parse_push = |git_ref: &str, sender: &str| {
            let payload = format!(
                "{{\"ref\":{git_ref:?},\"after\":{sha:?},\"deleted\":false,\
                 \"sender\":{{\"login\":{sender:?}}},\
                 \"repository\":{{\"id\":100,\
                 \"html_url\":\"https://github.com/lorenzolfm/garimpo\"}}}}"
            );
            let project_config::ParsedWebhookEvent::Event(event) =
                project_config::parse_github_webhook("push", payload.as_bytes()).unwrap()
            else {
                panic!("expected push event for {git_ref}");
            };
            event
        };

        let tag_event = parse_push("refs/tags/v1.0.0", "lorenzolfm");
        let project_config::WebhookEvent::Push(ref tag_push) = tag_event else {
            unreachable!();
        };
        assert!(crate::github::should_accept_push_ref(&project, tag_push));
        assert!(!crate::github::is_default_branch_push(&tag_event, "main"));
        let tag_input = crate::github::build_create_run_input(&project, &tag_event).unwrap();
        assert_eq!(tag_input.ref_name.as_str(), "refs/tags/v1.0.0");

        let main_tag_event = parse_push("refs/tags/main", "lorenzolfm");
        let project_config::WebhookEvent::Push(ref main_tag_push) = main_tag_event else {
            unreachable!();
        };
        assert!(crate::github::should_accept_push_ref(&project, main_tag_push));
        assert!(!crate::github::is_default_branch_push(&main_tag_event, "main"));

        let release_event = parse_push("refs/heads/release/1.2", "lorenzolfm");
        let project_config::WebhookEvent::Push(ref release_push) = release_event else {
            unreachable!();
        };
        assert!(crate::github::should_accept_push_ref(&project, release_push));
        assert!(!crate::github::is_default_branch_push(&release_event, "main"));
        let release_input =
            crate::github::build_create_run_input(&project, &release_event).unwrap();
        assert_eq!(release_input.ref_name.as_str(), "refs/heads/release/1.2");

        let feature_event = parse_push("refs/heads/feat/unmatched", "lorenzolfm");
        let project_config::WebhookEvent::Push(ref feature_push) = feature_event else {
            unreachable!();
        };
        assert!(!crate::github::should_accept_push_ref(&project, feature_push));

        let default_event = parse_push("refs/heads/main", "lorenzolfm");
        assert!(crate::github::is_default_branch_push(&default_event, "main"));

        let untrusted_tag = parse_push("refs/tags/v1.0.1", "outsider");
        assert_eq!(
            project_config::evaluate_webhook_trust(&untrusted_tag, &["lorenzolfm"], false),
            project_config::TrustCheck::UntrustedSender { sender: "outsider".to_owned() },
        );
    }
}
