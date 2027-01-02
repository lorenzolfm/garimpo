pub const CHECK_RUN_OUTPUT_BYTES_MAX: usize = 65_535;
pub const CHECK_RUN_LOG_TAIL_READ_BYTES: usize = 131_072;
const AGGREGATE_CELL_SUMMARY_BYTES_MAX: usize = 256;
const EARLIER_ATTEMPTS_SUMMARY_BYTES_MIN: usize = CHECK_RUN_OUTPUT_BYTES_MAX / 2;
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
pub const UNVERIFIED_DELIVERY_RECORDS_PER_MINUTE: u16 = 10;
const WEBHOOK_METADATA_BYTES_MAX: usize = 1_024;
const MISSED_DELIVERY_CLOCK_SLACK: time::Duration = time::Duration::minutes(1);

const _: () = assert!(
    UNVERIFIED_DELIVERY_RECORDS_PER_MINUTE * 60
        < database::queries::github_webhook_deliveries::UNVERIFIED_PRUNE_BATCH_MAX
);
pub const REPO_CONFIG_PATH: &str = "garimpo.toml";
pub const CI_CONFIG_PATH: &str = "ci.toml";
pub const REPO_CONFIG_BYTES_MAX: usize = project_config::CONFIG_BYTES_MAX;

const TRUNCATION_NOTICE: &str = "… (showing tail of output)\n\n";
const NEWLINE_SNAP_WINDOW_BYTES: usize = 256;

const _: () = assert!(CHECK_RUN_OUTPUT_BYTES_MAX == 65_535);
const _: () = assert!(CHECK_RUN_LOG_TAIL_READ_BYTES >= CHECK_RUN_OUTPUT_BYTES_MAX);
const _: () = assert!(TRUNCATION_NOTICE.len() < CHECK_RUN_OUTPUT_BYTES_MAX);
const _: () = assert!(WEBHOOK_SECRET_BYTES_MAX > 0);
const _: () = assert!(TRUSTED_SENDERS_MAX <= database::types::ci::TRUSTED_AUTHORS_COUNT_MAX);
const _: () = assert!(matches!(REPO_CONFIG_PATH.as_bytes().first(), Some(&b) if b != b'/'));
const _: () = assert!(matches!(CI_CONFIG_PATH.as_bytes().first(), Some(&b) if b != b'/'));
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

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoFileOutcome {
    Found(String),
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoFileError(String);

impl RepoFileError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for RepoFileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RepoFileError {}

pub type RepoFileFuture<'a> =
    std::pin::Pin<Box<dyn Future<Output = Result<RepoFileOutcome, RepoFileError>> + Send + 'a>>;

pub trait RepoFileFetcher: Send + Sync + 'static {
    fn fetch_repo_file<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repository: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        file_path: &'a str,
        git_ref: &'a str,
        max_bytes: usize,
    ) -> RepoFileFuture<'a>;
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
    MachineMinutes(database::types::RunId),
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ReportCheckRunWire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    machine_minutes_run_id: Option<i64>,
    stage: CheckRunStage,
}

pub const MACHINE_MINUTES_RUN_FIELD: &str = "machine_minutes_run_id";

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
    pub const fn machine_minutes(run_id: database::types::RunId) -> Self {
        Self { target: CheckRunTarget::MachineMinutes(run_id), stage: CheckRunStage::Completed }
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
        let mut wire = ReportCheckRunWire {
            job_id: None,
            run_id: None,
            machine_minutes_run_id: None,
            stage: self.stage,
        };
        match self.target {
            CheckRunTarget::Job(job_id) => wire.job_id = Some(*job_id),
            CheckRunTarget::Run(run_id) => wire.run_id = Some(*run_id),
            CheckRunTarget::MachineMinutes(run_id) => wire.machine_minutes_run_id = Some(*run_id),
        }
        serde::Serialize::serialize(&wire, serializer)
    }
}

impl<'de> serde::Deserialize<'de> for ReportCheckRun {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = <ReportCheckRunWire as serde::Deserialize>::deserialize(deserializer)?;
        let parse_run_id = |raw_run_id: i64| {
            database::types::RunId::try_from(raw_run_id).map_err(|error| {
                <D::Error as serde::de::Error>::custom(format!(
                    "invalid run_id {raw_run_id}: {error}"
                ))
            })
        };
        let target = match (wire.job_id, wire.run_id, wire.machine_minutes_run_id) {
            (Some(raw_job_id), None, None) => {
                let job_id = database::types::JobId::try_from(raw_job_id).map_err(|error| {
                    <D::Error as serde::de::Error>::custom(format!(
                        "invalid job_id {raw_job_id}: {error}"
                    ))
                })?;
                CheckRunTarget::Job(job_id)
            },
            (None, Some(raw_run_id), None) => CheckRunTarget::Run(parse_run_id(raw_run_id)?),
            (None, None, Some(raw_run_id)) if wire.stage == CheckRunStage::Completed => {
                CheckRunTarget::MachineMinutes(parse_run_id(raw_run_id)?)
            },
            _ => {
                return Err(<D::Error as serde::de::Error>::custom(
                    "ReportCheckRun must specify exactly one of job_id, run_id or, when \
                     completed, machine_minutes_run_id",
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

enum LoadedProjectConfig {
    Loaded(Box<project_config::ProjectConfig>),
    Missing,
    Invalid,
}

async fn load_project_trigger_config(
    connection: &mut database::ReadConnection<'_>,
    project: &database::queries::ci_projects::Project,
    repo_url: &str,
) -> Result<LoadedProjectConfig, database::Error> {
    let config = match project.config_override_toml.as_deref() {
        Some(raw) => project_config::parse_project_override(raw),
        None => Ok(None),
    };
    let config = match config {
        Ok(None) => {
            let Some(raw) =
                database::queries::ci_projects::get_synced_config(connection, project.id).await?
            else {
                return Ok(LoadedProjectConfig::Missing);
            };
            project_config::parse(&raw)
        },
        Ok(Some(config)) => Ok(config),
        Err(error) => Err(error),
    };
    let Ok(config) = config else {
        tracing::warn!(project = project.slug.as_str(), "invalid project config for triggers");
        return Ok(LoadedProjectConfig::Invalid);
    };
    if !config.project().matches_github_project(project.slug.as_str(), repo_url) {
        tracing::warn!(
            project = project.slug.as_str(),
            "trigger config belongs to another project"
        );
        return Ok(LoadedProjectConfig::Invalid);
    }
    Ok(LoadedProjectConfig::Loaded(Box::new(config)))
}

pub(crate) async fn load_project_config(
    connection: &mut database::ReadConnection<'_>,
    project: &database::queries::ci_projects::Project,
) -> Result<Option<Box<project_config::ProjectConfig>>, database::Error> {
    let repo_url = format!(
        "https://github.com/{}/{}",
        project.github_owner.as_str(),
        project.github_repo.as_str()
    );
    match load_project_trigger_config(connection, project, &repo_url).await? {
        LoadedProjectConfig::Loaded(config) => Ok(Some(config)),
        LoadedProjectConfig::Missing | LoadedProjectConfig::Invalid => Ok(None),
    }
}

async fn accepts_additional_push(
    connection: &mut database::ReadConnection<'_>,
    project: &database::queries::ci_projects::Project,
    push: &project_config::PushEvent,
) -> Result<bool, database::Error> {
    assert_ne!(push.branch(), Some(&*project.default_branch));
    match load_project_trigger_config(connection, project, push.repo_url()).await? {
        LoadedProjectConfig::Loaded(config) => Ok(push.matches_ci_triggers(config.triggers())),
        LoadedProjectConfig::Missing => Ok(push.is_tag()),
        LoadedProjectConfig::Invalid => Ok(false),
    }
}

async fn accepts_draft_pull_request(
    connection: &mut database::ReadConnection<'_>,
    project: &database::queries::ci_projects::Project,
    pull_request: &project_config::PullRequestEvent,
) -> Result<bool, database::Error> {
    assert!(pull_request.is_draft());
    match load_project_trigger_config(connection, project, pull_request.repo_url()).await? {
        LoadedProjectConfig::Loaded(config) => Ok(config.triggers().on_draft_pull_request()),
        LoadedProjectConfig::Missing | LoadedProjectConfig::Invalid => Ok(false),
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

pub(crate) async fn enqueue_rerun_reports<'a>(
    connection: &mut database::WriteConnection<'_>,
    run: &database::queries::ci_runs::RunRecord,
    queued: impl Iterator<Item = &'a database::queries::ci_runs::JobRecord>,
) -> Result<(), database::Error> {
    let github_triggered = is_github_triggered(run.trigger.event());
    let reports: Vec<_> = queued
        .inspect(|job| {
            assert_eq!(job.run_id, run.id);
            assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
        })
        .filter(|job| github_triggered || job.github_check_run_id.is_some())
        .map(|job| (job.id, CheckRunStage::Queued))
        .collect();
    assert!(reports.len() <= usize::from(database::queries::ci_runs::RUN_JOBS_MAX));
    enqueue_check_run_reports(connection, &reports).await?;
    if !github_triggered && run.github_check_run_id.is_none() {
        return Ok(());
    }
    let stage = match run.lifecycle {
        database::queries::ci_runs::RunLifecycle::Waiting { .. }
        | database::queries::ci_runs::RunLifecycle::Running { .. } => CheckRunStage::InProgress,
        database::queries::ci_runs::RunLifecycle::Held
        | database::queries::ci_runs::RunLifecycle::Pending => CheckRunStage::Queued,
        database::queries::ci_runs::RunLifecycle::Succeeded { .. }
        | database::queries::ci_runs::RunLifecycle::Failed { .. }
        | database::queries::ci_runs::RunLifecycle::Cancelled { .. } => {
            unreachable!("requeued run cannot remain terminal")
        },
    };
    enqueue_run_check_run_report(connection, run.id, stage).await
}

pub(crate) async fn hold_pending_bot_runs(
    connection: &mut database::WriteConnection<'_>,
    project: &database::queries::ci_projects::Project,
) -> Result<(), database::Error> {
    assert!(project.hold_bot_pull_requests);
    let held = database::queries::ci_runs::hold_pending_bot_runs(connection, project.id).await?;
    for run in &held {
        let reported = run.jobs.iter().filter(|job| job.github_check_run_id.is_some());
        enqueue_rerun_reports(connection, &run.run, reported).await?;
    }
    if !held.is_empty() {
        tracing::info!(
            project_id = *project.id,
            project = project.slug.as_str(),
            runs = held.len(),
            "held the pending bot runs of a project"
        );
    }
    Ok(())
}

async fn release_run_for_comment(
    connection: &mut database::WriteConnection<'_>,
    delivery_id: &str,
    project: &database::queries::ci_projects::Project,
    trusted_senders: &TrustedSenders,
    comment: &project_config::RunComment,
    original: Option<&OriginalDelivery>,
) -> Result<IngestWebhookOutcome, database::Error> {
    let ignored = |reason: &str| IngestWebhookOutcome::Ignored {
        delivery_id: delivery_id.to_owned(),
        reason: reason.to_owned(),
    };
    let repo_url = format!(
        "https://github.com/{}/{}",
        project.github_owner.as_str(),
        project.github_repo.as_str()
    );
    if !comment.repo_url.eq_ignore_ascii_case(&repo_url) {
        return Ok(ignored("the comment's repository does not match the registered project"));
    }
    if !project.enabled || project.installation_id.is_none() {
        return Ok(ignored("the project is disabled or has no GitHub App installation"));
    }
    if !effective_trusted(project, trusted_senders)
        .iter()
        .any(|login| login.as_str().eq_ignore_ascii_case(&comment.sender_login))
    {
        tracing::warn!(
            delivery_id,
            project_id = *project.id,
            sender = comment.sender_login.as_str(),
            "ignored a run comment from a sender outside the trusted allowlist"
        );
        return Ok(ignored("the comment's sender is not in the trusted allowlist"));
    }
    let Some(pr_number) = i32::try_from(comment.number.get())
        .ok()
        .and_then(|number| database::types::PositiveInteger::try_from(number).ok())
    else {
        return Ok(ignored("the pull request number exceeds the positive integer range"));
    };
    let lookup = database::queries::ci_runs::HeldRunLookup::PullRequest(pr_number);
    let held = database::queries::ci_runs::find_held_run(connection, project.id, lookup).await?;
    let Some(held) = held else {
        return Ok(ignored("the pull request has no held run"));
    };
    if held.created_at > comment.created_at
        || original.is_some_and(|original| held.created_at > original.at)
    {
        return Ok(ignored("the held run is newer than the comment"));
    }
    let start = database::queries::ci_runs::HeldRunStart::ByPerson;
    let Some(released) = crate::ci_runs::release_run_in_tx(connection, held.id, start).await?
    else {
        unreachable!("run {} was held in this serializable transaction", *held.id);
    };
    let Some(job) = released.jobs.first() else {
        unreachable!("a held run keeps the job that its webhook created");
    };
    Ok(IngestWebhookOutcome::Accepted(AcceptedWebhook {
        delivery_id: delivery_id.to_owned(),
        run_id: released.run.id,
        job_id: job.id,
    }))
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
        database::queries::ci_runs::JobLifecycle::Succeeded { .. }
        | database::queries::ci_runs::JobLifecycle::Reused { .. } => CheckRunConclusion::Success,
        database::queries::ci_runs::JobLifecycle::Failed { .. }
        | database::queries::ci_runs::JobLifecycle::Refused { .. }
        | database::queries::ci_runs::JobLifecycle::WorkerLost { .. }
        | database::queries::ci_runs::JobLifecycle::Crashed { .. }
        | database::queries::ci_runs::JobLifecycle::Incomplete { .. } => {
            CheckRunConclusion::Failure
        },
        database::queries::ci_runs::JobLifecycle::Skipped { .. } => CheckRunConclusion::Neutral,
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
    if job.is_allowed_failure() {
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
        database::queries::ci_runs::RunLifecycle::Held
        | database::queries::ci_runs::RunLifecycle::Pending
        | database::queries::ci_runs::RunLifecycle::Waiting { .. }
        | database::queries::ci_runs::RunLifecycle::Running { .. } => None,
        database::queries::ci_runs::RunLifecycle::Succeeded { .. } => {
            Some(CheckRunConclusion::Success)
        },
        database::queries::ci_runs::RunLifecycle::Failed { .. } => {
            Some(CheckRunConclusion::Failure)
        },
        database::queries::ci_runs::RunLifecycle::Cancelled {
            reason: database::queries::ci_runs::RunCancellation::Timeout,
            ..
        } => Some(CheckRunConclusion::TimedOut),
        database::queries::ci_runs::RunLifecycle::Cancelled { .. } => {
            Some(CheckRunConclusion::Cancelled)
        },
    }
}

#[must_use]
pub fn check_run_name(job_name: &database::types::JobName) -> String {
    let name = match job_name.as_str() {
        "nix-flake-check" | "flake-check" => "nix flake check",
        other => other,
    };
    format!("garimpo / {name}")
}

#[must_use]
fn skip_summary(
    base_url: &str,
    visibility: database::types::ProjectVisibility,
    reason: database::queries::ci_runs::SkipReason,
) -> String {
    let summary = match (visibility, reason) {
        (
            database::types::ProjectVisibility::Private,
            database::queries::ci_runs::SkipReason::Replaced(id),
        ) => format!("Replaced by [run #{}]({}).", *id, details_url(base_url, id)),
        (_, other) => other.describe(),
    };
    if visibility == database::types::ProjectVisibility::Public {
        assert!(!summary.contains("]("));
    }
    assert_ne!(summary, "");
    summary
}

#[must_use]
fn reuse_summary(
    base_url: &str,
    visibility: database::types::ProjectVisibility,
    source_run_id: database::types::RunId,
) -> String {
    let summary = match visibility {
        database::types::ProjectVisibility::Private => format!(
            "Reused from [run #{}]({}), which passed on the same tree.",
            *source_run_id,
            details_url(base_url, source_run_id),
        ),
        database::types::ProjectVisibility::Public => {
            database::queries::ci_runs::describe_reuse(source_run_id)
        },
    };
    if visibility == database::types::ProjectVisibility::Public {
        assert!(!summary.contains("]("));
    }
    assert_ne!(summary, "");
    summary
}

#[must_use]
pub fn run_check_run_output(
    base_url: &str,
    context: &database::queries::ci_runs::RunCheckContext,
) -> (String, String, Option<String>) {
    assert_eq!(context.run.project_id, context.project.id);
    let visibility = context.project.visibility;
    let total = context.jobs.len();
    let mut succeeded = 0_usize;
    let mut incomplete = 0_usize;
    let mut failed = 0_usize;
    let mut cancelled = 0_usize;
    let mut timed_out = 0_usize;
    let mut allowed = 0_usize;
    let mut skipped = 0_usize;
    let mut reused = 0_usize;
    for job in &context.jobs {
        if job.is_allowed_failure() {
            allowed += 1;
            continue;
        }
        match job.lifecycle {
            database::queries::ci_runs::JobLifecycle::Skipped { .. } => {
                skipped += 1;
            },
            database::queries::ci_runs::JobLifecycle::Succeeded { .. } => succeeded += 1,
            database::queries::ci_runs::JobLifecycle::Reused { .. } => {
                succeeded += 1;
                reused += 1;
            },
            database::queries::ci_runs::JobLifecycle::Incomplete { .. } => incomplete += 1,
            database::queries::ci_runs::JobLifecycle::Failed { .. }
            | database::queries::ci_runs::JobLifecycle::Refused { .. }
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
    let finished = succeeded + incomplete + failed + cancelled + timed_out + allowed + skipped;
    assert!(finished <= total, "finished job count {finished} exceeds total {total}");

    let mut exceptions = match allowed {
        0 => String::new(),
        1 => ", 1 allowed failure".to_owned(),
        _ => format!(", {allowed} allowed failures"),
    };
    if skipped > 0 {
        exceptions = format!("{exceptions}, {skipped} skipped");
    }
    if reused > 0 {
        exceptions = format!("{exceptions}, {reused} reused");
    }
    let name = check_run_name(&AGGREGATE_JOB_NAME);
    let mode = context.project.mode;
    let run_id = *context.run.id;
    let ref_name = context.run.ref_name.as_str();
    let (title, mut summary, include_table) = match context.run.lifecycle {
        database::queries::ci_runs::RunLifecycle::Held
        | database::queries::ci_runs::RunLifecycle::Pending => {
            let (title, summary) =
                queued_check_run_output_header(mode, &AGGREGATE_JOB_NAME, &context.run);
            (title, summary, false)
        },
        database::queries::ci_runs::RunLifecycle::Waiting { .. }
        | database::queries::ci_runs::RunLifecycle::Running { .. } => match mode {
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
            let incomplete_label =
                if incomplete > 0 { format!(", {incomplete} incomplete") } else { String::new() };
            let suffix = format!("{incomplete_label}{exceptions}");
            let counts = if suffix.is_empty() {
                format!("all {succeeded} job(s) succeeded")
            } else {
                format!("{succeeded} job(s) succeeded{suffix}")
            };
            match mode {
                database::types::ProjectMode::Gate => (
                    format!("{name}: passed ({succeeded}/{total}{suffix})"),
                    format!("Run #{run_id} passed on `{ref_name}`: {counts}."),
                    true,
                ),
                database::types::ProjectMode::Shadow => (
                    format!("{name}: shadow passed ({succeeded}/{total}{suffix})"),
                    format!("Shadow run #{run_id} passed on `{ref_name}` (not gating): {counts}."),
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
                         failed, {timed_out} timed out, {cancelled} cancelled{exceptions}."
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
                         passed, {failed} failed, {timed_out} timed out, {cancelled} \
                         cancelled{exceptions}."
                    ),
                    true,
                ),
            }
        },
        database::queries::ci_runs::RunLifecycle::Cancelled {
            reason: database::queries::ci_runs::RunCancellation::Timeout,
            ..
        } => match mode {
            database::types::ProjectMode::Gate => (
                format!("{name}: timed out"),
                format!(
                    "Run #{run_id} timed out on `{ref_name}`: {succeeded} passed, {failed} \
                     failed, {timed_out} timed out, {cancelled} cancelled{exceptions}."
                ),
                true,
            ),
            database::types::ProjectMode::Shadow => (
                format!("{name}: shadow timed out"),
                format!(
                    "Shadow run #{run_id} timed out on `{ref_name}` (not gating): {succeeded} \
                     passed, {failed} failed, {timed_out} timed out, {cancelled} \
                     cancelled{exceptions}."
                ),
                true,
            ),
        },
        database::queries::ci_runs::RunLifecycle::Cancelled { .. } => match mode {
            database::types::ProjectMode::Gate => (
                format!("{name}: cancelled"),
                format!(
                    "Run #{run_id} was cancelled on `{ref_name}`: {succeeded} passed, {failed} \
                     failed, {timed_out} timed out, {cancelled} cancelled{exceptions}."
                ),
                true,
            ),
            database::types::ProjectMode::Shadow => (
                format!("{name}: shadow cancelled"),
                format!(
                    "Shadow run #{run_id} was cancelled on `{ref_name}` (not gating): \
                     {succeeded} passed, {failed} failed, {timed_out} timed out, {cancelled} \
                     cancelled{exceptions}."
                ),
                true,
            ),
        },
    };

    if let Some(note) = deploy_wait_note(context) {
        summary.push_str(&note);
    }
    if context.run.lifecycle != database::queries::ci_runs::RunLifecycle::Held
        && let Some(note) = queued_wait_note(context)
    {
        summary.push_str(&note);
    }
    if let Some(replacement) = context.run.lifecycle.superseded_by() {
        use std::fmt::Write as _;
        write!(summary, " Superseded by run #{}.", *replacement)
            .unwrap_or_else(|_| unreachable!("writing to a String cannot fail"));
    }
    let clean_summary = sanitize_check_run_summary(&summary);
    let text = if include_table {
        let mut table =
            String::from("| Job | Kind | State | Summary |\n| --- | --- | --- | --- |\n");
        let max_body = CHECK_RUN_OUTPUT_BYTES_MAX - AGGREGATE_TABLE_TRUNCATION_NOTE.len();
        let mut truncated = false;
        for job in &context.jobs {
            let linked;
            let (state_label, job_summary) = match &job.lifecycle {
                database::queries::ci_runs::JobLifecycle::Queued { .. } => ("queued", ""),
                database::queries::ci_runs::JobLifecycle::Leased { .. } => ("leased", ""),
                database::queries::ci_runs::JobLifecycle::Running { .. } => ("running", ""),
                database::queries::ci_runs::JobLifecycle::Stopping { .. } => ("stopping", ""),
                database::queries::ci_runs::JobLifecycle::Succeeded {
                    summary_markdown, ..
                } => ("succeeded", summary_markdown.as_ref().map_or("", |text| text.as_str())),
                database::queries::ci_runs::JobLifecycle::Failed { summary_markdown, .. } => {
                    let label =
                        if job.is_allowed_failure() { "failed (allowed)" } else { "failed" };
                    (label, summary_markdown.as_ref().map_or("", |text| text.as_str()))
                },
                database::queries::ci_runs::JobLifecycle::Refused { summary_markdown, .. } => {
                    let label =
                        if job.is_allowed_failure() { "failed (allowed)" } else { "failed" };
                    (label, summary_markdown.as_str())
                },
                database::queries::ci_runs::JobLifecycle::Skipped { reason, .. } => {
                    linked = skip_summary(base_url, visibility, *reason);
                    ("skipped", linked.as_str())
                },
                database::queries::ci_runs::JobLifecycle::Reused { source_run_id, .. } => {
                    linked = reuse_summary(base_url, visibility, *source_run_id);
                    ("reused", linked.as_str())
                },
                database::queries::ci_runs::JobLifecycle::Cancelled {
                    summary_markdown, ..
                } => ("cancelled", summary_markdown.as_ref().map_or("", |text| text.as_str())),
                database::queries::ci_runs::JobLifecycle::TimedOut { summary_markdown, .. } => {
                    let label =
                        if job.is_allowed_failure() { "timed_out (allowed)" } else { "timed_out" };
                    (label, summary_markdown.as_ref().map_or("", |text| text.as_str()))
                },
                database::queries::ci_runs::JobLifecycle::WorkerLost { reason, .. } => {
                    ("worker_lost", reason.summary_markdown().map_or("", |text| text.as_str()))
                },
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
            let earlier = context.earlier_attempts.get(&job.id).map_or(&[][..], Vec::as_slice);
            let attempt = attempt_label(job, earlier);
            let stripped = strip_ansi(job_summary).replace(['\r', '\n'], " ").replace('|', "\\|");
            let cell_with_retry = match earlier.last() {
                Some(latest) => {
                    let note = format!("Earlier attempt: {}", retry_note(latest));
                    if stripped.is_empty() { note } else { format!("{note}. {stripped}") }
                },
                None => stripped,
            };
            let clean_cell =
                truncate_prefix_utf8(&cell_with_retry, AGGREGATE_CELL_SUMMARY_BYTES_MAX);
            let line = format!(
                "| `{}` | `{kind_label}` | `{state_label}`{attempt} | {clean_cell} |\n",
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
fn details_url(base_url: &str, run_id: database::types::RunId) -> String {
    assert_ne!(base_url.trim_end_matches('/'), "");
    let url = crate::console::ConsoleUrl::parse(base_url).map_or_else(
        |_| format!("{}/runs/{}", base_url.trim_end_matches('/'), *run_id),
        |console| console.run(*run_id),
    );
    assert!(url.ends_with(&format!("/runs/{}", *run_id)));
    url
}

#[must_use]
pub fn check_run_details_url(
    base_url: &str,
    project: &database::queries::ci_projects::Project,
    run: &database::queries::ci_runs::RunRecord,
) -> String {
    assert_eq!(run.project_id, project.id);
    match project.visibility {
        database::types::ProjectVisibility::Public => {
            let url = match run.trigger.pr_number() {
                Some(pr_number) => format!(
                    "https://github.com/{}/{}/pull/{}",
                    project.github_owner.as_str(),
                    project.github_repo.as_str(),
                    *pr_number,
                ),
                None => format!(
                    "https://github.com/{}/{}/commit/{}",
                    project.github_owner.as_str(),
                    project.github_repo.as_str(),
                    run.head_sha.as_str(),
                ),
            };
            assert!(url.starts_with("https://github.com/"));
            url
        },
        database::types::ProjectVisibility::Private => details_url(base_url, run.id),
    }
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

fn attempt_label(
    job: &database::queries::ci_runs::JobRecord,
    earlier_attempts: &[database::queries::retries::EarlierAttempt],
) -> String {
    let may_retry = job.automatic_retries.is_some()
        || job.spec_json.as_value().get("retries").is_some()
        || *job.attempt > 1
        || !earlier_attempts.is_empty();
    if *job.attempt > 0 && may_retry {
        format!(" (attempt {}/{})", *job.attempt, job.max_attempts.get())
    } else {
        String::new()
    }
}

fn retry_note(earlier: &database::queries::retries::EarlierAttempt) -> String {
    let how = match earlier.kind {
        database::types::RetryKind::Automatic => "automatic retry",
        database::types::RetryKind::Setting => "setting retry",
        database::types::RetryKind::Manual => "manual retry",
        database::types::RetryKind::GivenBack => "given back by the worker",
    };
    format!("{}, {how}", earlier.cause.as_str())
}

fn earlier_attempt_entry(earlier: &database::queries::retries::EarlierAttempt) -> String {
    let worker = crate::text::code(earlier.worker_name.as_str());
    let entry = format!("- Attempt {} on {worker} ({})", *earlier.attempt, retry_note(earlier));
    let line = earlier.line.as_deref().map_or_default(strip_ansi);
    if line.trim().is_empty() {
        return entry;
    }
    format!("{entry}: {}", crate::text::code(&line))
}

fn append_earlier_attempts_summary(
    summary: String,
    earlier_attempts: &[database::queries::retries::EarlierAttempt],
) -> String {
    if earlier_attempts.is_empty() {
        return summary;
    }
    let entries: Vec<String> = earlier_attempts.iter().map(earlier_attempt_entry).collect();
    let list = format!("\n\nEarlier attempts:\n{}", entries.join("\n"));
    let room = CHECK_RUN_OUTPUT_BYTES_MAX
        .saturating_sub(list.len())
        .max(EARLIER_ATTEMPTS_SUMMARY_BYTES_MIN);
    format!("{}{list}", truncate_prefix_utf8(&summary, room))
}

fn sanitize_check_run_summary(raw: &str) -> String {
    let clean_summary = strip_ansi(raw);
    let bounded_summary = truncate_prefix_utf8(&clean_summary, CHECK_RUN_OUTPUT_BYTES_MAX);
    assert!(bounded_summary.len() <= CHECK_RUN_OUTPUT_BYTES_MAX);
    bounded_summary
}

fn deploy_wait_note(context: &database::queries::ci_runs::RunCheckContext) -> Option<String> {
    let waiting: Vec<String> = context
        .jobs
        .iter()
        .filter(|job| context.deploy_waits.contains(&job.id))
        .map(|job| format!("`{}`", job.name.as_str()))
        .collect();
    match waiting.as_slice() {
        [] => None,
        [step] => Some(format!(" Step {step} waits for a deploy worker.")),
        steps => Some(format!(" Steps {} wait for a deploy worker.", steps.join(", "))),
    }
}

fn format_wait_reason_sentence(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let suffix = if trimmed.ends_with('.') { "" } else { "." };
    Some(format!(" Waiting: {trimmed}{suffix}"))
}

fn queued_wait_note(context: &database::queries::ci_runs::RunCheckContext) -> Option<String> {
    let mut waits: Vec<(&str, Vec<String>)> = Vec::new();
    for job in &context.jobs {
        let is_queued =
            matches!(job.lifecycle, database::queries::ci_runs::JobLifecycle::Queued { .. });
        if !is_queued || context.deploy_waits.contains(&job.id) {
            continue;
        }
        let Some(reason) = context.wait_reasons.get(&job.id) else {
            continue;
        };
        let reason = reason.trim().trim_end_matches('.');
        let step = format!("`{}`", job.name.as_str());
        match waits.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, steps)) => steps.push(step),
            None => waits.push((reason, vec![step])),
        }
    }
    if waits.is_empty() {
        return None;
    }
    if let [(reason, steps)] = waits.as_slice()
        && let [step] = steps.as_slice()
    {
        return Some(format!(" Step {step} waits: {reason}."));
    }
    let details: Vec<String> =
        waits.iter().map(|(reason, steps)| format!("{}: {reason}", steps.join(", "))).collect();
    Some(format!(" Waiting: {}.", details.join("; ")))
}

#[must_use]
pub fn queued_job_check_run_output_header(
    context: &database::queries::ci_runs::JobCheckContext,
) -> (String, String) {
    let mode = context.project.mode;
    let (mut title, mut summary) =
        queued_check_run_output_header(mode, &context.job.name, &context.run);
    if context.run.lifecycle == database::queries::ci_runs::RunLifecycle::Held {
        return (title, summary);
    }
    if context.waits_for_deploy_worker {
        let name = check_run_name(&context.job.name);
        title = match mode {
            database::types::ProjectMode::Gate => format!("{name}: waiting for a deploy worker"),
            database::types::ProjectMode::Shadow => {
                format!("{name}: shadow (waiting for a deploy worker)")
            },
        };
        summary = format!(
            "{summary} This step declares secrets, so only a worker with the `{}` label runs it.",
            database::types::ci::DEPLOY_LABEL,
        );
    }
    if let Some(note) = context.wait_reason.as_deref().and_then(format_wait_reason_sentence) {
        summary.push_str(&note);
    }
    let summary = append_earlier_attempts_summary(summary, &context.earlier_attempts);
    (title, sanitize_check_run_summary(&summary))
}

#[must_use]
fn queued_check_run_output_header(
    mode: database::types::ProjectMode,
    job_name: &database::types::JobName,
    run: &database::queries::ci_runs::RunRecord,
) -> (String, String) {
    let name = check_run_name(job_name);
    let run_id = *run.id;
    let ref_name = run.ref_name.as_str();
    if run.lifecycle == database::queries::ci_runs::RunLifecycle::Held {
        return (
            format!("{name}: held, waits for a person"),
            sanitize_check_run_summary(&format!(
                "Run #{run_id} for `{ref_name}` waits for a person, because a bot pushed `{}`. To \
                 start it, press Run now on the run's page, call `trigger_run`, or comment `{}` \
                 on the pull request. A push from a person also starts a run.",
                run.head_sha.as_str(),
                project_config::RUN_COMMENT,
            )),
        );
    }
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
    base_url: &str,
    context: &database::queries::ci_runs::JobCheckContext,
) -> (String, String) {
    assert_eq!(context.run.project_id, context.project.id);
    assert_eq!(context.job.run_id, context.run.id);
    let name = check_run_name(&context.job.name);
    let mode = context.project.mode;
    let visibility = context.project.visibility;
    let run_id = *context.run.id;
    let ref_name = context.run.ref_name.as_str();
    let (title, fallback_summary) = match &context.job.lifecycle {
        database::queries::ci_runs::JobLifecycle::Queued { .. } => {
            return queued_job_check_run_output_header(context);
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
            let junit_report = context
                .test_report_json
                .as_ref()
                .and_then(|stored| {
                    crate::junit::decode_test_report(context.job.id, context.job.attempt, stored)
                })
                .filter(|report| report.total_tests() > 0);
            let title = if let Some(report) = junit_report
                .as_ref()
                .filter(|report| report.failed.saturating_add(report.errored) > 0)
            {
                let failing_total = report.failed.saturating_add(report.errored);
                match mode {
                    database::types::ProjectMode::Gate => {
                        format!("{name}: {failing_total} failed, {} passed", report.passed)
                    },
                    database::types::ProjectMode::Shadow => {
                        format!("{name}: shadow {failing_total} failed, {} passed", report.passed)
                    },
                }
            } else {
                match (mode, exit_code) {
                    (database::types::ProjectMode::Gate, Some(code)) => {
                        format!("{name}: failed (exit code {})", code.get())
                    },
                    (database::types::ProjectMode::Gate, None) => format!("{name}: failed"),
                    (database::types::ProjectMode::Shadow, Some(code)) => {
                        format!("{name}: shadow failed (exit code {})", code.get())
                    },
                    (database::types::ProjectMode::Shadow, None) => {
                        format!("{name}: shadow failed")
                    },
                }
            };
            let base_summary = format_terminal_summary(
                mode,
                summary_markdown.as_ref(),
                || format!("Run #{run_id} failed on `{ref_name}`."),
                || format!("Shadow run #{run_id} failed on `{ref_name}` (not gating)."),
            );
            let summary = match junit_report.as_ref() {
                Some(report) => format_junit_check_summary(report, &base_summary),
                None => base_summary,
            };
            (title, summary)
        },
        database::queries::ci_runs::JobLifecycle::Refused { summary_markdown, .. } => {
            let title = match mode {
                database::types::ProjectMode::Gate => format!("{name}: failed"),
                database::types::ProjectMode::Shadow => format!("{name}: shadow failed"),
            };
            let summary = format_terminal_summary(
                mode,
                Some(summary_markdown),
                || format!("Run #{run_id} failed on `{ref_name}`."),
                || format!("Shadow run #{run_id} failed on `{ref_name}` (not gating)."),
            );
            (title, summary)
        },
        database::queries::ci_runs::JobLifecycle::Reused { source_run_id, .. } => {
            let summary = reuse_summary(base_url, visibility, *source_run_id);
            match mode {
                database::types::ProjectMode::Gate => (
                    format!("{name}: passed (reused)"),
                    format!("{summary} Run #{run_id} on `{ref_name}`."),
                ),
                database::types::ProjectMode::Shadow => (
                    format!("{name}: shadow passed (reused)"),
                    format!("{summary} Shadow run #{run_id} on `{ref_name}` (not gating)."),
                ),
            }
        },
        database::queries::ci_runs::JobLifecycle::Skipped { reason, .. } => (
            format!("{name}: skipped"),
            format!(
                "{} Run #{run_id} on `{ref_name}`.",
                skip_summary(base_url, visibility, *reason),
            ),
        ),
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
        database::queries::ci_runs::JobLifecycle::WorkerLost { reason, .. } => match reason {
            database::queries::ci_runs::WorkerLostReason::InfraFailed { summary_markdown } => {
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
                    Some(summary_markdown),
                    || format!("Run #{run_id} hit an infrastructure failure on `{ref_name}`."),
                    || {
                        format!(
                            "Shadow run #{run_id} hit an infrastructure failure on `{ref_name}` \
                             (not gating)."
                        )
                    },
                );
                (title, summary)
            },
            database::queries::ci_runs::WorkerLostReason::NetworkFailed { summary_markdown } => {
                let title = match mode {
                    database::types::ProjectMode::Gate => format!("{name}: network failure"),
                    database::types::ProjectMode::Shadow => {
                        format!("{name}: shadow network failure")
                    },
                };
                let summary = format_terminal_summary(
                    mode,
                    Some(summary_markdown),
                    || format!("Run #{run_id} failed on the network on `{ref_name}`."),
                    || {
                        format!(
                            "Shadow run #{run_id} failed on the network on `{ref_name}` \
                             (not gating)."
                        )
                    },
                );
                (title, summary)
            },
            database::queries::ci_runs::WorkerLostReason::LeaseLost { summary_markdown } => {
                let title = match mode {
                    database::types::ProjectMode::Gate => format!("{name}: worker lost"),
                    database::types::ProjectMode::Shadow => format!("{name}: shadow worker lost"),
                };
                let summary = format_terminal_summary(
                    mode,
                    summary_markdown.as_ref(),
                    || format!("Run #{run_id} lost its worker lease on `{ref_name}`."),
                    || {
                        format!(
                            "Shadow run #{run_id} lost its worker lease on `{ref_name}` (not \
                             gating)."
                        )
                    },
                );
                (title, summary)
            },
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
    let title = if context.job.is_allowed_failure() { format!("{title} (allowed)") } else { title };
    let title = format!("{title}{}", attempt_label(&context.job, &context.earlier_attempts));
    let raw_summary = append_earlier_attempts_summary(fallback_summary, &context.earlier_attempts);
    let bounded_summary = sanitize_check_run_summary(&raw_summary);
    assert_ne!(title, "");
    assert_ne!(bounded_summary, "");
    (title, bounded_summary)
}

fn format_junit_check_summary(
    report: &artifacts::junit::JunitTestReport,
    base_summary: &str,
) -> String {
    let mut lines = vec![format!(
        "Tests: {} passed, {} failed, {} errored, {} skipped",
        report.passed, report.failed, report.errored, report.skipped
    )];
    if !report.failures.is_empty() {
        lines.extend([String::new(), "Failing tests:".to_owned()]);
        let shown = report.failures.len().min(crate::junit::GITHUB_CHECK_FAILING_TESTS_MAX);
        for failure in &report.failures[..shown] {
            let name = crate::text::code(&strip_ansi(&failure.display_name()));
            lines.push(format!("- {name}"));
        }
        let omitted = report
            .failures
            .len()
            .saturating_sub(shown)
            .saturating_add(usize::try_from(report.truncated_failures).unwrap_or(usize::MAX));
        if omitted > 0 {
            lines.push(format!("- ... and {omitted} more failing tests"));
        }
    }
    if !base_summary.is_empty() {
        lines.extend([String::new(), base_summary.to_owned()]);
    }
    lines.join("\n")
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
            let result = webhook_metric_result(&outcome);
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

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetWebhookDeliveryOutcome {
    Found(Box<database::queries::github_webhook_deliveries::WebhookDeliveryDetail>),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayWebhookDeliveryOutcome {
    Replayed(Box<database::queries::github_webhook_deliveries::WebhookDeliverySummary>),
    NotFound,
    PayloadExpired,
    PayloadUnavailable,
}

pub async fn list_webhook_deliveries(
    pool: &database::Pool,
    filter: &database::queries::github_webhook_deliveries::WebhookDeliveryFilter,
) -> Result<database::queries::github_webhook_deliveries::ListDeliveriesOutcome, database::Error> {
    let filter = filter.clone();
    pool.read(async move |connection| {
        database::queries::github_webhook_deliveries::list_deliveries(connection, &filter).await
    })
    .await
}

pub async fn get_webhook_delivery(
    pool: &database::Pool,
    delivery_id: &database::queries::github_webhook_deliveries::WebhookDeliveryId,
) -> Result<GetWebhookDeliveryOutcome, database::Error> {
    let delivery_id = delivery_id.clone();
    let detail = pool
        .read(async move |connection| {
            database::queries::github_webhook_deliveries::get_delivery(connection, &delivery_id)
                .await
        })
        .await?;
    Ok(match detail {
        Some(found) => GetWebhookDeliveryOutcome::Found(Box::new(found)),
        None => GetWebhookDeliveryOutcome::NotFound,
    })
}

pub async fn delete_stale_unverified_deliveries(
    pool: &database::Pool,
) -> Result<usize, database::Error> {
    pool.write(async |connection| {
        database::queries::github_webhook_deliveries::delete_stale_unverified_deliveries(connection)
            .await
    })
    .await
}

pub async fn prune_expired_webhook_payloads(
    pool: &database::Pool,
) -> Result<database::queries::github_webhook_deliveries::PrunePayloadsSummary, database::Error> {
    pool.write(async move |connection| {
        database::queries::github_webhook_deliveries::prune_expired_payloads(
            connection,
            database::queries::github_webhook_deliveries::WEBHOOK_PAYLOAD_CAP_PER_SCOPE,
        )
        .await
    })
    .await
}

struct UnverifiedRecordWindow {
    started: Option<std::time::Instant>,
    recorded: u16,
}

impl UnverifiedRecordWindow {
    const fn new() -> Self {
        Self { started: None, recorded: 0 }
    }

    fn admit(&mut self, at: std::time::Instant) -> bool {
        let open = self.started.is_some_and(|started| {
            at.saturating_duration_since(started) < std::time::Duration::from_mins(1)
        });
        if !open {
            self.started = Some(at);
            self.recorded = 0;
        }
        if self.recorded >= UNVERIFIED_DELIVERY_RECORDS_PER_MINUTE {
            return false;
        }
        self.recorded += 1;
        true
    }
}

static UNVERIFIED_RECORDS: std::sync::Mutex<UnverifiedRecordWindow> =
    std::sync::Mutex::new(UnverifiedRecordWindow::new());

pub enum UnverifiedRejection {
    InvalidSignature,
    BadRequest,
}

pub async fn record_unverified_webhook_rejection(
    pool: &database::Pool,
    event_header: Option<&str>,
    rejection: UnverifiedRejection,
    reason: &str,
) {
    let admitted = UNVERIFIED_RECORDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .admit(std::time::Instant::now());
    if !admitted {
        tracing::debug!(reason, "skipped recording an unverified webhook over the minute's limit");
        return;
    }
    let (kind, status, http_status) = match rejection {
        UnverifiedRejection::InvalidSignature => (
            database::queries::github_webhook_deliveries::SyntheticDeliveryKind::InvalidSignature,
            database::types::WebhookDeliveryStatus::InvalidSignature,
            401,
        ),
        UnverifiedRejection::BadRequest => (
            database::queries::github_webhook_deliveries::SyntheticDeliveryKind::BadRequest,
            database::types::WebhookDeliveryStatus::BadRequest,
            400,
        ),
    };
    persist_unmatched_outcome(
        pool,
        kind,
        parse_event_name_or_unknown(event_header),
        status,
        http_status,
        reason.to_owned(),
        database::queries::github_webhook_deliveries::WebhookDeliveryMetadata::default(),
        None,
    )
    .await;
}

fn parse_event_name_or_unknown(
    event_header: Option<&str>,
) -> database::queries::github_webhook_deliveries::WebhookEventName {
    event_header
        .and_then(|raw| {
            database::queries::github_webhook_deliveries::WebhookEventName::parse(raw).ok()
        })
        .unwrap_or_else(database::queries::github_webhook_deliveries::WebhookEventName::unknown)
}

async fn record_bad_webhook_request(
    pool: &database::Pool,
    delivery_header: Option<&str>,
    event_header: Option<&str>,
    message: String,
    metadata: database::queries::github_webhook_deliveries::WebhookDeliveryMetadata,
    payload: &[u8],
) -> IngestedWebhook {
    let reason = match delivery_header {
        Some(raw) => {
            format!(
                "{message} (delivery {})",
                truncate_prefix_utf8(raw, WEBHOOK_METADATA_BYTES_MAX)
            )
        },
        None => message.clone(),
    };
    persist_unmatched_outcome(
        pool,
        database::queries::github_webhook_deliveries::SyntheticDeliveryKind::BadRequest,
        parse_event_name_or_unknown(event_header),
        database::types::WebhookDeliveryStatus::BadRequest,
        400,
        reason,
        metadata,
        Some(payload.to_vec()),
    )
    .await;
    (IngestWebhookOutcome::BadRequest(message), None, Vec::new())
}

pub async fn replay_webhook_delivery(
    pool: &database::Pool,
    trusted_senders: &TrustedSenders,
    delivery_id: &database::queries::github_webhook_deliveries::WebhookDeliveryId,
) -> Result<ReplayWebhookDeliveryOutcome, database::Error> {
    let parent_id = delivery_id.clone();
    let trusted_senders = trusted_senders.clone();
    let (outcome, metric_result, project_slug, superseded_events) = pool
        .write(async move |connection| {
            let Some(detail) =
                database::queries::github_webhook_deliveries::get_delivery(connection, &parent_id)
                    .await?
            else {
                return Ok((ReplayWebhookDeliveryOutcome::NotFound, None, None, Vec::new()));
            };
            let Some(payload) = detail.payload else {
                let missing = if detail.summary.payload_expired {
                    ReplayWebhookDeliveryOutcome::PayloadExpired
                } else {
                    ReplayWebhookDeliveryOutcome::PayloadUnavailable
                };
                return Ok((missing, None, None, Vec::new()));
            };

            let (root_id, root_received_at) = match &detail.summary.replayed_from_delivery_id {
                Some(root_id) => {
                    let root = database::queries::github_webhook_deliveries::get_delivery_summary(
                        connection, root_id,
                    )
                    .await?
                    .unwrap_or_else(|| unreachable!("a replay's origin is a foreign key"));
                    assert!(root.replayed_from_delivery_id.is_none());
                    (root.delivery_id, root.received_at)
                },
                None => (detail.summary.delivery_id.clone(), detail.summary.received_at),
            };
            let replay_id =
                database::queries::github_webhook_deliveries::WebhookDeliveryId::synthetic(
                    database::queries::github_webhook_deliveries::SyntheticDeliveryKind::Replay,
                    connection.now(),
                );
            database::queries::github_webhook_deliveries::record_replay_delivery(
                connection,
                &replay_id,
                &detail.summary.event_name,
                &root_id,
            )
            .await?;

            let applied = apply_payload_in_tx(
                connection,
                &replay_id,
                &detail.summary.event_name,
                &payload,
                &trusted_senders,
                OriginalDelivery { at: root_received_at, clock_slack: time::Duration::ZERO },
            )
            .await?;
            Ok((
                ReplayWebhookDeliveryOutcome::Replayed(Box::new(applied.summary)),
                Some(applied.result),
                applied.project_slug,
                applied.superseded_events,
            ))
        })
        .await?;

    crate::metrics::record_terminal_events(&superseded_events);
    if let Some(result) = metric_result {
        crate::metrics::record_webhook_delivery(result, project_slug.as_ref());
    }
    Ok(outcome)
}

#[derive(Debug, Clone, Copy)]
struct OriginalDelivery {
    at: time::OffsetDateTime,
    clock_slack: time::Duration,
}

impl OriginalDelivery {
    fn is_stale(
        self,
        latest: &database::queries::github_webhook_deliveries::LatestHead,
        head_sha: &str,
        before: Option<&str>,
    ) -> bool {
        assert!(!self.clock_slack.is_negative());
        let follows_latest = before == Some(latest.head_sha.as_str())
            && latest.received_at <= self.at + self.clock_slack;
        latest.head_sha != head_sha && !follows_latest
    }
}

struct AppliedPayload {
    summary: database::queries::github_webhook_deliveries::WebhookDeliverySummary,
    result: crate::metrics::WebhookResult,
    project_slug: Option<database::types::ProjectSlug>,
    superseded_events: Vec<crate::metrics::TerminalJobEvent>,
}

async fn apply_payload_in_tx(
    connection: &mut database::WriteConnection<'_>,
    delivery_id: &database::queries::github_webhook_deliveries::WebhookDeliveryId,
    event_name: &database::queries::github_webhook_deliveries::WebhookEventName,
    payload: &[u8],
    trusted_senders: &TrustedSenders,
    original: OriginalDelivery,
) -> Result<AppliedPayload, database::Error> {
    let metadata = extract_verified_payload_metadata(payload);
    let evaluated = match project_config::parse_github_webhook(event_name.as_str(), payload) {
        Ok(parsed) => {
            evaluate_parsed_webhook_in_tx(
                connection,
                delivery_id,
                event_name,
                &parsed,
                payload,
                trusted_senders,
                metadata,
                Some(original),
            )
            .await?
        },
        Err(error) => EvaluatedWebhook {
            outcome: IngestWebhookOutcome::BadRequest(error.to_string()),
            project_slug: None,
            superseded_events: Vec::new(),
            metadata,
        },
    };
    observe_pull_request_webhook_in_tx(
        connection,
        event_name,
        evaluated.metadata.project_id,
        evaluated.metadata.action.as_deref(),
        payload,
    )
    .await?;
    let record =
        build_delivery_outcome_record(&evaluated.outcome, evaluated.metadata, Some(payload));
    let summary = database::queries::github_webhook_deliveries::update_delivery_outcome(
        connection,
        delivery_id,
        &record,
    )
    .await?;
    Ok(AppliedPayload {
        summary,
        result: webhook_metric_result(&evaluated.outcome),
        project_slug: evaluated.project_slug,
        superseded_events: evaluated.superseded_events,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MissedDelivery {
    pub(crate) delivery_id: database::queries::github_webhook_deliveries::WebhookDeliveryId,
    pub(crate) event_name: database::queries::github_webhook_deliveries::WebhookEventName,
    pub(crate) delivered_at: time::OffsetDateTime,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecoverDeliveryOutcome {
    Recovered(Box<database::queries::github_webhook_deliveries::WebhookDeliverySummary>),
    AlreadyRecorded,
}

pub(crate) async fn recover_webhook_delivery(
    pool: &database::Pool,
    trusted_senders: &TrustedSenders,
    missed: &MissedDelivery,
    payload: &[u8],
) -> Result<RecoverDeliveryOutcome, database::Error> {
    let shared = std::sync::Arc::new((missed.clone(), trusted_senders.clone(), payload.to_vec()));
    let applied = pool
        .write(async move |connection| {
            let shared = std::sync::Arc::clone(&shared);
            let (missed, trusted_senders, payload) = &*shared;
            let recorded = database::queries::github_webhook_deliveries::record_missed_delivery(
                connection,
                &missed.delivery_id,
                &missed.event_name,
                missed.delivered_at,
            )
            .await?;
            match recorded {
                database::queries::github_webhook_deliveries::RecordDeliveryOutcome::Duplicate => {
                    Ok(None)
                },
                database::queries::github_webhook_deliveries::RecordDeliveryOutcome::Recorded => {
                    let original = OriginalDelivery {
                        at: missed.delivered_at,
                        clock_slack: MISSED_DELIVERY_CLOCK_SLACK,
                    };
                    apply_payload_in_tx(
                        connection,
                        &missed.delivery_id,
                        &missed.event_name,
                        payload,
                        trusted_senders,
                        original,
                    )
                    .await
                    .map(Some)
                },
            }
        })
        .await?;
    let Some(applied) = applied else {
        return Ok(RecoverDeliveryOutcome::AlreadyRecorded);
    };
    crate::metrics::record_terminal_events(&applied.superseded_events);
    crate::metrics::record_webhook_delivery(applied.result, applied.project_slug.as_ref());
    crate::metrics::record_webhook_recovery(applied.result, applied.project_slug.as_ref());
    Ok(RecoverDeliveryOutcome::Recovered(Box::new(applied.summary)))
}

pub(crate) async fn record_unrecoverable_delivery(
    pool: &database::Pool,
    missed: &MissedDelivery,
    reason: &str,
) -> Result<database::queries::github_webhook_deliveries::RecordDeliveryOutcome, database::Error> {
    let shared = std::sync::Arc::new((missed.clone(), reason.to_owned()));
    let recorded = pool
        .write(async move |connection| {
            let shared = std::sync::Arc::clone(&shared);
            let (missed, reason) = &*shared;
            let recorded = database::queries::github_webhook_deliveries::record_missed_delivery(
                connection,
                &missed.delivery_id,
                &missed.event_name,
                missed.delivered_at,
            )
            .await?;
            if recorded
                == database::queries::github_webhook_deliveries::RecordDeliveryOutcome::Recorded
            {
                let outcome = IngestWebhookOutcome::BadRequest(reason.clone());
                let metadata =
                    database::queries::github_webhook_deliveries::WebhookDeliveryMetadata::default(
                    );
                let record = build_delivery_outcome_record(&outcome, metadata, None);
                let summary =
                    database::queries::github_webhook_deliveries::update_delivery_outcome(
                        connection,
                        &missed.delivery_id,
                        &record,
                    )
                    .await?;
                drop(summary);
            }
            Ok(recorded)
        })
        .await?;
    if recorded == database::queries::github_webhook_deliveries::RecordDeliveryOutcome::Recorded {
        crate::metrics::record_webhook_delivery(crate::metrics::WebhookResult::BadRequest, None);
    }
    Ok(recorded)
}

fn webhook_metric_result(outcome: &IngestWebhookOutcome) -> crate::metrics::WebhookResult {
    match outcome {
        IngestWebhookOutcome::InvalidSignature(_) => {
            crate::metrics::WebhookResult::InvalidSignature
        },
        IngestWebhookOutcome::BadRequest(_) => crate::metrics::WebhookResult::BadRequest,
        IngestWebhookOutcome::Duplicate { .. } => crate::metrics::WebhookResult::Duplicate,
        IngestWebhookOutcome::Deduplicated { .. } => crate::metrics::WebhookResult::Deduplicated,
        IngestWebhookOutcome::Ignored { .. } => crate::metrics::WebhookResult::Ignored,
        IngestWebhookOutcome::Rejected { .. } => crate::metrics::WebhookResult::Rejected,
        IngestWebhookOutcome::Accepted(_) => crate::metrics::WebhookResult::Accepted,
    }
}

fn metadata_text(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.len() > WEBHOOK_METADATA_BYTES_MAX || raw.contains('\0') {
        return None;
    }
    Some(raw.to_owned())
}

#[derive(serde::Deserialize)]
struct WebhookPullRequestUser {
    login: String,
}

#[derive(Default)]
enum WebhookPullRequestUserField {
    #[default]
    Missing,
    Null,
    User(WebhookPullRequestUser),
}

fn deserialize_webhook_pr_user<'de, D>(
    deserializer: D,
) -> Result<WebhookPullRequestUserField, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let parsed: Option<WebhookPullRequestUser> = serde::Deserialize::deserialize(deserializer)?;
    Ok(match parsed {
        Some(user) => WebhookPullRequestUserField::User(user),
        None => WebhookPullRequestUserField::Null,
    })
}

#[derive(serde::Deserialize)]
struct WebhookPullRequestHead {
    sha: String,
}

#[derive(serde::Deserialize)]
struct WebhookPullRequestBody {
    body: Option<String>,
    head: Option<WebhookPullRequestHead>,
    number: Option<i64>,
    state: Option<String>,
    merged: Option<bool>,
    merged_at: Option<String>,
    updated_at: Option<String>,
    #[serde(default, deserialize_with = "deserialize_webhook_pr_user")]
    user: WebhookPullRequestUserField,
}

#[derive(serde::Deserialize)]
struct WebhookPullRequestPayload {
    number: Option<i64>,
    pull_request: Option<WebhookPullRequestBody>,
}

fn extract_pull_request_webhook_record(
    payload: &[u8],
) -> Result<(database::queries::pull_requests::PullRequestRecord, WebhookPullRequestBody), String> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: WebhookPullRequestPayload =
        serde_json::from_slice(payload).map_err(|error| format!("invalid JSON: {error}"))?;
    let pr = raw.pull_request.ok_or_else(|| "missing pull_request object".to_owned())?;
    let raw_number = match (raw.number, pr.number) {
        (Some(top), Some(nested)) if top != nested => {
            return Err(format!(
                "mismatched pull_request numbers: top-level {top}, nested {nested}"
            ));
        },
        (Some(value), _) | (_, Some(value)) => value,
        (None, None) => return Err("missing pull_request.number".to_owned()),
    };
    let number = database::types::PositiveBigint::try_from(raw_number)
        .map_err(|_| format!("pull_request.number {raw_number} is not positive"))?;
    let merged_by_timestamp = match pr.merged_at.as_deref() {
        None => false,
        Some(value) => {
            time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
                .map_err(|error| format!("invalid pull_request.merged_at '{value}': {error}"))?;
            true
        },
    };
    if pr.merged == Some(false) && merged_by_timestamp {
        return Err("pull_request.merged is false while merged_at is set".to_owned());
    }
    let merged = pr.merged == Some(true) || merged_by_timestamp;
    let state = match (pr.state.as_deref(), merged) {
        (Some("open"), false) => database::types::PullRequestState::Open,
        (Some("closed"), true) => database::types::PullRequestState::Merged,
        (Some("closed"), false) => database::types::PullRequestState::Closed,
        (Some("open"), true) => {
            return Err("pull_request.state is open while merged is true".to_owned());
        },
        (Some(other), _) => {
            return Err(format!("unexpected pull_request.state '{other}'"));
        },
        (None, _) => return Err("missing pull_request.state".to_owned()),
    };
    let author = match pr.user {
        WebhookPullRequestUserField::User(ref user) => {
            database::types::PullRequestAuthor::try_from(user.login.as_str()).map_err(|error| {
                format!("invalid pull_request.user.login '{}': {error}", user.login)
            })?
        },
        WebhookPullRequestUserField::Null => database::types::PullRequestAuthor::ghost(),
        WebhookPullRequestUserField::Missing => {
            return Err("missing pull_request.user".to_owned());
        },
    };
    let raw_updated_at =
        pr.updated_at.as_deref().ok_or_else(|| "missing pull_request.updated_at".to_owned())?;
    let github_updated_at =
        time::OffsetDateTime::parse(raw_updated_at, &time::format_description::well_known::Rfc3339)
            .map_err(|error| {
                format!("invalid pull_request.updated_at '{raw_updated_at}': {error}")
            })?;
    Ok((
        database::queries::pull_requests::PullRequestRecord {
            number,
            author,
            state,
            github_updated_at,
        },
        pr,
    ))
}

async fn observe_pull_request_webhook_in_tx(
    connection: &mut database::WriteConnection<'_>,
    event_name: &database::queries::github_webhook_deliveries::WebhookEventName,
    project_id: Option<database::types::ProjectId>,
    action: Option<&str>,
    payload: &[u8],
) -> Result<(), database::Error> {
    if event_name.as_str() != "pull_request" {
        return Ok(());
    }
    let Some(project_id) = project_id else {
        return Ok(());
    };
    let (record, pr) = match extract_pull_request_webhook_record(payload) {
        Ok(record) => record,
        Err(reason) => {
            tracing::warn!(
                project_id = *project_id,
                reason,
                "skipped pull request gauge update for webhook payload"
            );
            return Ok(());
        },
    };
    database::queries::pull_requests::upsert_pull_request(connection, project_id, &record).await?;
    if matches!(action, Some("opened" | "reopened" | "synchronize" | "edited" | "closed"))
        && database::queries::before_merge::lock_enabled(connection, project_id).await?
    {
        let snapshot = if record.state == database::types::PullRequestState::Open {
            let Some(head) =
                pr.head.and_then(|head| database::types::Commit::try_from(head.sha.as_str()).ok())
            else {
                tracing::warn!(project_id = *project_id, "missing or invalid checklist head");
                return Ok(());
            };
            database::queries::before_merge::Snapshot::open(
                record.number,
                record.github_updated_at,
                head,
                pr.body.as_deref().and_then(crate::before_merge::unchecked),
            )
        } else {
            database::queries::before_merge::Snapshot::closed(
                record.number,
                record.github_updated_at,
            )
        };
        crate::before_merge::observe_locked(connection, project_id, &snapshot).await?;
    }
    if crate::machine_minutes::is_label_change(event_name.as_str(), action) {
        crate::machine_minutes::enqueue_for_label_change(connection, project_id, record.number)
            .await?;
    }
    Ok(())
}

fn extract_verified_payload_metadata(
    payload: &[u8],
) -> database::queries::github_webhook_deliveries::WebhookDeliveryMetadata {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(payload) else {
        return database::queries::github_webhook_deliveries::WebhookDeliveryMetadata::default();
    };
    let action = value.get("action").and_then(serde_json::Value::as_str).and_then(metadata_text);
    let github_repo_id = value
        .get("repository")
        .and_then(|repo| repo.get("id"))
        .and_then(serde_json::Value::as_i64)
        .and_then(|id| database::types::PositiveBigint::try_from(id).ok());
    let ref_name = value.get("ref").and_then(serde_json::Value::as_str).and_then(metadata_text);
    let head_sha = value
        .get("after")
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            value
                .get("pull_request")
                .and_then(|pr| pr.get("head"))
                .and_then(|head| head.get("sha"))
                .and_then(serde_json::Value::as_str)
        })
        .and_then(metadata_text);
    let actor = value
        .get("sender")
        .and_then(|sender| sender.get("login"))
        .and_then(serde_json::Value::as_str)
        .and_then(metadata_text);
    database::queries::github_webhook_deliveries::WebhookDeliveryMetadata {
        project_id: None,
        github_repo_id,
        action,
        ref_name,
        head_sha,
        actor,
    }
}

fn enrich_metadata_from_event(
    metadata: &mut database::queries::github_webhook_deliveries::WebhookDeliveryMetadata,
    event: &project_config::WebhookEvent,
) {
    if let Some(raw_repo_id) = event.repository_id()
        && let Ok(repo_id_i64) = i64::try_from(raw_repo_id.get())
        && let Ok(repo_id) = database::types::PositiveBigint::try_from(repo_id_i64)
    {
        metadata.github_repo_id = Some(repo_id);
    }
    metadata.head_sha = metadata_text(event.commit_sha());
    if let Some(sender) = event.sender_login() {
        metadata.actor = metadata_text(sender);
    }
    match event {
        project_config::WebhookEvent::Push(push) => {
            metadata.ref_name = metadata_text(&push.ref_name());
        },
        project_config::WebhookEvent::PullRequest(pr) => {
            metadata.ref_name = Some(format!("refs/pull/{}/head", pr.number()));
            if metadata.actor.is_none()
                && let Some(author) = pr.author_login()
            {
                metadata.actor = metadata_text(author);
            }
        },
        project_config::WebhookEvent::CheckRerun(_) => {},
    }
}

fn build_delivery_outcome_record<'a>(
    outcome: &'a IngestWebhookOutcome,
    metadata: database::queries::github_webhook_deliveries::WebhookDeliveryMetadata,
    payload: Option<&'a [u8]>,
) -> database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord<'a> {
    match outcome {
        IngestWebhookOutcome::Accepted(accepted) => {
            database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                status: database::types::WebhookDeliveryStatus::Accepted,
                reason: None,
                http_status: 202,
                metadata,
                run_id: Some(accepted.run_id),
                deduplicated_run_id: None,
                job_id: Some(accepted.job_id),
                payload,
            }
        },
        IngestWebhookOutcome::Deduplicated { run_id, .. } => {
            database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                status: database::types::WebhookDeliveryStatus::Deduplicated,
                reason: Some("deduplicated against an existing run for this commit"),
                http_status: 200,
                metadata,
                run_id: None,
                deduplicated_run_id: Some(*run_id),
                job_id: None,
                payload,
            }
        },
        IngestWebhookOutcome::Duplicate { .. } => {
            database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                status: database::types::WebhookDeliveryStatus::Duplicate,
                reason: Some("duplicate delivery"),
                http_status: 200,
                metadata,
                run_id: None,
                deduplicated_run_id: None,
                job_id: None,
                payload: None,
            }
        },
        IngestWebhookOutcome::Ignored { reason, .. } => {
            database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                status: database::types::WebhookDeliveryStatus::Ignored,
                reason: Some(reason.as_str()),
                http_status: 200,
                metadata,
                run_id: None,
                deduplicated_run_id: None,
                job_id: None,
                payload,
            }
        },
        IngestWebhookOutcome::Rejected { reason, .. } => {
            database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                status: database::types::WebhookDeliveryStatus::Rejected,
                reason: Some(reason.as_str()),
                http_status: 403,
                metadata,
                run_id: None,
                deduplicated_run_id: None,
                job_id: None,
                payload,
            }
        },
        IngestWebhookOutcome::BadRequest(message) => {
            database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                status: database::types::WebhookDeliveryStatus::BadRequest,
                reason: Some(message.as_str()),
                http_status: 400,
                metadata,
                run_id: None,
                deduplicated_run_id: None,
                job_id: None,
                payload,
            }
        },
        IngestWebhookOutcome::InvalidSignature(_) => {
            database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                status: database::types::WebhookDeliveryStatus::InvalidSignature,
                reason: Some("invalid webhook signature"),
                http_status: 401,
                metadata,
                run_id: None,
                deduplicated_run_id: None,
                job_id: None,
                payload: None,
            }
        },
    }
}

struct EvaluatedWebhook {
    outcome: IngestWebhookOutcome,
    project_slug: Option<database::types::ProjectSlug>,
    superseded_events: Vec<crate::metrics::TerminalJobEvent>,
    metadata: database::queries::github_webhook_deliveries::WebhookDeliveryMetadata,
}

async fn persist_unmatched_outcome(
    pool: &database::Pool,
    kind: database::queries::github_webhook_deliveries::SyntheticDeliveryKind,
    event_name: database::queries::github_webhook_deliveries::WebhookEventName,
    status: database::types::WebhookDeliveryStatus,
    http_status: i16,
    reason: String,
    metadata: database::queries::github_webhook_deliveries::WebhookDeliveryMetadata,
    payload: Option<Vec<u8>>,
) {
    let shared = std::sync::Arc::new((event_name, reason, metadata, payload));
    let recorded = pool
        .write(async move |connection| {
            let shared = std::sync::Arc::clone(&shared);
            let (event_name, reason, metadata, payload) = &*shared;
            let record =
                database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                    status,
                    reason: Some(reason.as_str()),
                    http_status,
                    metadata: metadata.clone(),
                    run_id: None,
                    deduplicated_run_id: None,
                    job_id: None,
                    payload: payload.as_deref(),
                };
            database::queries::github_webhook_deliveries::record_synthetic_delivery(
                connection, kind, event_name, &record,
            )
            .await
        })
        .await;
    if let Err(error) = recorded {
        tracing::warn!(%error, http_status, "failed to record a refused webhook delivery");
    }
}

fn parse_delivery_headers(
    delivery_header: Option<&str>,
    event_header: Option<&str>,
) -> Result<
    (
        database::queries::github_webhook_deliveries::WebhookDeliveryId,
        database::queries::github_webhook_deliveries::WebhookEventName,
    ),
    String,
> {
    let raw_delivery =
        delivery_header.ok_or_else(|| "missing X-GitHub-Delivery header".to_owned())?;
    let delivery_id =
        database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(raw_delivery)
            .map_err(|error| format!("X-GitHub-Delivery: {error}"))?;
    let raw_event = event_header.ok_or_else(|| "missing X-GitHub-Event header".to_owned())?;
    let event_name =
        database::queries::github_webhook_deliveries::WebhookEventName::parse(raw_event)
            .map_err(|error| format!("X-GitHub-Event: {error}"))?;
    Ok((delivery_id, event_name))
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
        record_unverified_webhook_rejection(
            pool,
            event_header,
            UnverifiedRejection::InvalidSignature,
            "missing X-Hub-Signature-256 header",
        )
        .await;
        return Ok((
            IngestWebhookOutcome::InvalidSignature(project_config::SignatureCheck::MalformedHeader),
            None,
            Vec::new(),
        ));
    };
    let check = project_config::verify_github_signature(secret.expose(), payload, signature);
    if check != project_config::SignatureCheck::Valid {
        tracing::warn!(reason = %check, "rejected GitHub webhook: invalid signature");
        record_unverified_webhook_rejection(
            pool,
            event_header,
            UnverifiedRejection::InvalidSignature,
            &check.to_string(),
        )
        .await;
        return Ok((IngestWebhookOutcome::InvalidSignature(check), None, Vec::new()));
    }

    let base_metadata = extract_verified_payload_metadata(payload);
    let parsed_headers = parse_delivery_headers(delivery_header, event_header);
    let (delivery_id, event_name) = match parsed_headers {
        Ok(headers) => headers,
        Err(message) => {
            return Ok(record_bad_webhook_request(
                pool,
                delivery_header,
                event_header,
                message,
                base_metadata,
                payload,
            )
            .await);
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
            return Ok(record_bad_webhook_request(
                pool,
                delivery_header,
                event_header,
                error.to_string(),
                base_metadata,
                payload,
            )
            .await);
        },
    };

    let shared = std::sync::Arc::new((
        delivery_id,
        event_name,
        parsed,
        trusted_senders.clone(),
        base_metadata,
        payload.to_vec(),
    ));
    let (outcome, project_slug, superseded_events) = pool
        .write(async move |connection| {
            let shared = std::sync::Arc::clone(&shared);
            let (
                delivery_id_ref,
                event_name_ref,
                parsed_ref,
                trusted_senders,
                base_metadata,
                payload_bytes,
            ) = &*shared;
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
                let mut dup_metadata = base_metadata.clone();
                if let Some(existing) =
                    database::queries::github_webhook_deliveries::get_delivery_summary(
                        connection,
                        delivery_id_ref,
                    )
                    .await?
                {
                    dup_metadata.project_id = existing.project_id;
                    if dup_metadata.github_repo_id.is_none() {
                        dup_metadata.github_repo_id = existing.github_repo_id;
                    }
                }
                let dup_reason = format!("duplicate delivery of {}", delivery_id_ref.as_str());
                let dup_record =
                    database::queries::github_webhook_deliveries::WebhookDeliveryOutcomeRecord {
                        status: database::types::WebhookDeliveryStatus::Duplicate,
                        reason: Some(&dup_reason),
                        http_status: 200,
                        metadata: dup_metadata,
                        run_id: None,
                        deduplicated_run_id: None,
                        job_id: None,
                        payload: None,
                    };
                database::queries::github_webhook_deliveries::record_synthetic_delivery(
                    connection,
                    database::queries::github_webhook_deliveries::SyntheticDeliveryKind::Duplicate,
                    event_name_ref,
                    &dup_record,
                )
                .await?;
                return Ok((
                    IngestWebhookOutcome::Duplicate {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                    },
                    None,
                    Vec::new(),
                ));
            }

            let evaluated = evaluate_parsed_webhook_in_tx(
                connection,
                delivery_id_ref,
                event_name_ref,
                parsed_ref,
                payload_bytes.as_slice(),
                trusted_senders,
                base_metadata.clone(),
                None,
            )
            .await?;
            observe_pull_request_webhook_in_tx(
                connection,
                event_name_ref,
                evaluated.metadata.project_id,
                evaluated.metadata.action.as_deref(),
                payload_bytes,
            )
            .await?;
            let record = build_delivery_outcome_record(
                &evaluated.outcome,
                evaluated.metadata,
                Some(payload_bytes.as_slice()),
            );
            let summary = database::queries::github_webhook_deliveries::update_delivery_outcome(
                connection,
                delivery_id_ref,
                &record,
            )
            .await?;
            drop(summary);
            Ok((evaluated.outcome, evaluated.project_slug, evaluated.superseded_events))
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

fn pushed_commit(
    event: &project_config::WebhookEvent,
) -> Option<(database::types::Commit, database::types::CommitPusher)> {
    let (commit_sha, sender_is_bot) = match event {
        project_config::WebhookEvent::Push(push) if !push.is_tag() => {
            (push.commit_sha(), push.sender_is_bot())
        },
        project_config::WebhookEvent::PullRequest(pull_request)
            if pull_request.action() == project_config::PullRequestAction::Synchronize =>
        {
            (pull_request.commit_sha(), pull_request.sender_is_bot())
        },
        project_config::WebhookEvent::Push(_)
        | project_config::WebhookEvent::PullRequest(_)
        | project_config::WebhookEvent::CheckRerun(_) => return None,
    };
    let pusher = match sender_is_bot {
        Some(false) => database::types::CommitPusher::Person,
        Some(true) => database::types::CommitPusher::Bot,
        None => database::types::CommitPusher::Unknown,
    };
    Some((commit_sha.parse().ok()?, pusher))
}

async fn reset_pull_request_priority(
    connection: &mut database::WriteConnection<'_>,
    delivery_id: &database::queries::github_webhook_deliveries::WebhookDeliveryId,
    project_id: database::types::ProjectId,
    number: std::num::NonZeroU64,
) -> Result<(), database::Error> {
    let Some(pr_number) = i32::try_from(number.get())
        .ok()
        .and_then(|raw| database::types::PositiveInteger::try_from(raw).ok())
    else {
        tracing::warn!(
            delivery_id = delivery_id.as_str(),
            project_id = *project_id,
            pr_number = number.get(),
            "skipped pull request priority reset: invalid pull request number"
        );
        return Ok(());
    };
    database::queries::ci_runs::clear_pr_human_push(connection, project_id, pr_number).await
}

async fn evaluate_parsed_webhook_in_tx(
    connection: &mut database::WriteConnection<'_>,
    delivery_id_ref: &database::queries::github_webhook_deliveries::WebhookDeliveryId,
    event_name_ref: &database::queries::github_webhook_deliveries::WebhookEventName,
    parsed_ref: &project_config::ParsedWebhookEvent,
    payload: &[u8],
    trusted_senders: &TrustedSenders,
    mut metadata: database::queries::github_webhook_deliveries::WebhookDeliveryMetadata,
    original: Option<OriginalDelivery>,
) -> Result<EvaluatedWebhook, database::Error> {
    let event = match parsed_ref {
        project_config::ParsedWebhookEvent::Ignored(reason) => {
            if let Some(repo_id) = metadata.github_repo_id
                && let Some(project) =
                    database::queries::ci_projects::find_project_by_github_repo_id(
                        connection, repo_id,
                    )
                    .await?
            {
                metadata.project_id = Some(project.id);
                if let Some(comment) =
                    project_config::parse_run_comment(event_name_ref.as_str(), payload)
                    && u64::try_from(*repo_id) == Ok(comment.repository_id.get())
                {
                    let outcome = release_run_for_comment(
                        connection,
                        delivery_id_ref.as_str(),
                        &project,
                        trusted_senders,
                        &comment,
                        original.as_ref(),
                    )
                    .await?;
                    return Ok(EvaluatedWebhook {
                        outcome,
                        project_slug: Some(project.slug.clone()),
                        superseded_events: Vec::new(),
                        metadata,
                    });
                }
                if original.is_none()
                    && let Some(reset) = project_config::parse_pull_request_priority_reset(
                        event_name_ref.as_str(),
                        payload,
                    )
                {
                    let expected_repo_url = format!(
                        "https://github.com/{}/{}",
                        project.github_owner.as_str(),
                        project.github_repo.as_str()
                    );
                    let repo_matches = u64::try_from(*repo_id) == Ok(reset.repository_id.get())
                        && reset.repo_url.eq_ignore_ascii_case(&expected_repo_url);
                    if repo_matches {
                        reset_pull_request_priority(
                            connection,
                            delivery_id_ref,
                            project.id,
                            reset.number,
                        )
                        .await?;
                    } else {
                        tracing::warn!(
                            delivery_id = delivery_id_ref.as_str(),
                            project_id = *project.id,
                            webhook_url = reset.repo_url.as_str(),
                            "skipped pull request priority reset: repository mismatch"
                        );
                    }
                }
            }
            tracing::info!(
                delivery_id = delivery_id_ref.as_str(),
                event = event_name_ref.as_str(),
                %reason,
                "ignored GitHub webhook event"
            );
            return Ok(EvaluatedWebhook {
                outcome: IngestWebhookOutcome::Ignored {
                    delivery_id: delivery_id_ref.as_str().to_owned(),
                    reason: reason.to_string(),
                },
                project_slug: None,
                superseded_events: Vec::new(),
                metadata,
            });
        },
        project_config::ParsedWebhookEvent::Event(event) => event,
    };

    enrich_metadata_from_event(&mut metadata, event);

    let Some(raw_repo_id) = event.repository_id() else {
        let reason = "webhook payload is missing repository.id".to_owned();
        tracing::warn!(
            delivery_id = delivery_id_ref.as_str(),
            event = event_name_ref.as_str(),
            %reason,
            "rejected GitHub webhook"
        );
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug: None,
            superseded_events: Vec::new(),
            metadata,
        });
    };
    let Ok(repo_id_i64) = i64::try_from(raw_repo_id.get()) else {
        let reason = "repository.id exceeds positive bigint range".to_owned();
        tracing::warn!(
            delivery_id = delivery_id_ref.as_str(),
            event = event_name_ref.as_str(),
            %reason,
            "rejected GitHub webhook"
        );
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug: None,
            superseded_events: Vec::new(),
            metadata,
        });
    };
    let Ok(repo_id) = database::types::PositiveBigint::try_from(repo_id_i64) else {
        let reason = "repository.id must be positive".to_owned();
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug: None,
            superseded_events: Vec::new(),
            metadata,
        });
    };
    metadata.github_repo_id = Some(repo_id);

    let Some(project) =
        database::queries::ci_projects::find_project_by_github_repo_id(connection, repo_id).await?
    else {
        let reason = format!("repository id {} is not registered", raw_repo_id.get());
        tracing::warn!(
            delivery_id = delivery_id_ref.as_str(),
            event = event_name_ref.as_str(),
            repo_id = raw_repo_id.get(),
            "rejected GitHub webhook for unregistered repository"
        );
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug: None,
            superseded_events: Vec::new(),
            metadata,
        });
    };
    metadata.project_id = Some(project.id);
    let project_slug = Some(project.slug.clone());
    if !project.enabled {
        let reason = format!("project '{}' is disabled", project.slug.as_str());
        tracing::warn!(
            delivery_id = delivery_id_ref.as_str(),
            event = event_name_ref.as_str(),
            project_id = *project.id,
            "rejected GitHub webhook for disabled project"
        );
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug,
            superseded_events: Vec::new(),
            metadata,
        });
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
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug,
            superseded_events: Vec::new(),
            metadata,
        });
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
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug,
            superseded_events: Vec::new(),
            metadata,
        });
    }

    let effective_trusted: Vec<_> = effective_trusted(&project, trusted_senders)
        .into_iter()
        .map(database::types::GithubActor::as_str)
        .collect();
    let trust = project_config::evaluate_webhook_trust(event, &effective_trusted, false);
    if let Some((head_sha, pusher)) = pushed_commit(event)
        && (trust == project_config::TrustCheck::Trusted
            || pusher != database::types::CommitPusher::Person)
    {
        database::queries::ci_runs::record_commit_push(connection, project.id, &head_sha, pusher)
            .await?;
    }
    let sync_config = match event {
        project_config::WebhookEvent::Push(push) => {
            let branch = push.branch();
            if branch.is_some()
                && trust == project_config::TrustCheck::Trusted
                && let Ok(input) = build_push_run_input(&project, push)
            {
                database::queries::mcp_actions::remember_push(connection, repo_id, &input).await?;
            }
            let is_default = branch == Some(&*project.default_branch);
            if !is_default && !accepts_additional_push(connection, &project, push).await? {
                let reason = if push.is_tag() {
                    "tag excluded by push triggers"
                } else {
                    "push to a branch other than the default branch"
                };
                tracing::info!(
                    delivery_id = delivery_id_ref.as_str(),
                    project = project.slug.as_str(),
                    ref_name = push.ref_name(),
                    reason,
                    "ignored GitHub push"
                );
                return Ok(EvaluatedWebhook {
                    outcome: IngestWebhookOutcome::Ignored {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason: reason.to_owned(),
                    },
                    project_slug,
                    superseded_events: Vec::new(),
                    metadata,
                });
            }
            is_default
        },
        project_config::WebhookEvent::PullRequest(pull_request) => {
            if pull_request.is_draft()
                && !accepts_draft_pull_request(connection, &project, pull_request).await?
            {
                if original.is_none()
                    && pull_request.action() == project_config::PullRequestAction::Reopened
                {
                    reset_pull_request_priority(
                        connection,
                        delivery_id_ref,
                        project.id,
                        pull_request.number(),
                    )
                    .await?;
                }
                let reason = project_config::SkipReason::PullRequestDraft.to_string();
                tracing::info!(
                    delivery_id = delivery_id_ref.as_str(),
                    project = project.slug.as_str(),
                    pull_request = pull_request.number().get(),
                    %reason,
                    "ignored GitHub pull request"
                );
                return Ok(EvaluatedWebhook {
                    outcome: IngestWebhookOutcome::Ignored {
                        delivery_id: delivery_id_ref.as_str().to_owned(),
                        reason,
                    },
                    project_slug,
                    superseded_events: Vec::new(),
                    metadata,
                });
            }
            false
        },
        project_config::WebhookEvent::CheckRerun(_) => false,
    };

    if effective_trusted.is_empty() {
        let reason = "project has no sender in the trusted allowlist".to_owned();
        tracing::warn!(
            delivery_id = delivery_id_ref.as_str(),
            event = event_name_ref.as_str(),
            project_id = *project.id,
            "rejected GitHub webhook: empty effective trusted allowlist"
        );
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug,
            superseded_events: Vec::new(),
            metadata,
        });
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
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug,
            superseded_events: Vec::new(),
            metadata,
        });
    }

    if let project_config::WebhookEvent::Push(push) = event
        && push.skips_ci()
    {
        if sync_config {
            enqueue_project_config_sync_if_unclaimed(connection, project.id).await?;
        }
        let reason = project_config::SkipReason::SkipCiDirective.to_string();
        tracing::info!(
            delivery_id = delivery_id_ref.as_str(),
            project = project.slug.as_str(),
            ref_name = push.ref_name(),
            %reason,
            "ignored GitHub push"
        );
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Ignored {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason,
            },
            project_slug,
            superseded_events: Vec::new(),
            metadata,
        });
    }

    let input = match event {
        project_config::WebhookEvent::CheckRerun(check_rerun) => {
            let outcome = handle_check_rerun_in_tx(
                connection,
                delivery_id_ref.as_str(),
                event_name_ref.as_str(),
                &project,
                check_rerun,
            )
            .await?;
            return Ok(EvaluatedWebhook {
                outcome,
                project_slug,
                superseded_events: Vec::new(),
                metadata,
            });
        },
        project_config::WebhookEvent::Push(push) => build_push_run_input(&project, push),
        project_config::WebhookEvent::PullRequest(pull_request) => {
            build_pull_request_run_input(&project, pull_request)
        },
    };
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
            return Ok(EvaluatedWebhook {
                outcome: IngestWebhookOutcome::Rejected {
                    delivery_id: delivery_id_ref.as_str().to_owned(),
                    reason,
                },
                project_slug,
                superseded_events: Vec::new(),
                metadata,
            });
        },
    };

    assert_eq!(create_input.project_id, project.id);
    assert!(is_github_triggered(create_input.trigger.event()));

    let (source_ref, before) = match event {
        project_config::WebhookEvent::Push(_) => (None, create_input.trigger.base_sha().copied()),
        project_config::WebhookEvent::PullRequest(pr) => {
            assert!(pr.is_same_repository());
            let source = pr.head_branch().map(|name| format!("refs/heads/{name}"));
            let before = pr.before_sha().map(|sha| {
                database::types::Commit::try_from(sha)
                    .unwrap_or_else(|_| unreachable!("validated PR before SHA"))
            });
            (source, before)
        },
        project_config::WebhookEvent::CheckRerun(_) => unreachable!("handled above"),
    };
    if let Some(original) = original
        && let Some(latest) = database::queries::github_webhook_deliveries::latest_head_after(
            connection,
            repo_id,
            create_input.ref_name.as_str(),
            original.at,
        )
        .await?
        && original.is_stale(
            &latest,
            create_input.head_sha.as_str(),
            before.as_ref().map(database::types::Commit::as_str),
        )
    {
        tracing::info!(
            delivery_id = delivery_id_ref.as_str(),
            event = event_name_ref.as_str(),
            project_id = *project.id,
            head_sha = create_input.head_sha.as_str(),
            latest_head = latest.head_sha,
            "ignored replay of a GitHub webhook older than the ref's latest delivery"
        );
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Ignored {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason: format!("a later delivery already moved the ref to {}", latest.head_sha),
            },
            project_slug,
            superseded_events: Vec::new(),
            metadata,
        });
    }

    let Some(update) = database::queries::ci_runs::prepare_webhook_ref(
        connection,
        project.id,
        &create_input.ref_name,
        source_ref.as_deref(),
        create_input.head_sha,
        before,
    )
    .await?
    else {
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Ignored {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                reason: "the ref has already moved past this commit".to_owned(),
            },
            project_slug,
            superseded_events: Vec::new(),
            metadata,
        });
    };

    if original.is_none()
        && let project_config::WebhookEvent::PullRequest(pull_request) = event
        && pull_request.action() == project_config::PullRequestAction::Reopened
        && pull_request.sender_is_bot() != Some(false)
    {
        let pr_number = create_input
            .trigger
            .pr_number()
            .unwrap_or_else(|| unreachable!("pull_request trigger carries pr_number"));
        database::queries::ci_runs::clear_pr_human_push(connection, project.id, pr_number).await?;
    }

    if let Some(existing_run_id) =
        database::queries::ci_runs::find_matching_webhook_run(connection, &create_input).await?
    {
        if original.is_none()
            && let project_config::WebhookEvent::PullRequest(pull_request) = event
            && pull_request.sender_is_bot() == Some(false)
        {
            let pr_number = create_input
                .trigger
                .pr_number()
                .unwrap_or_else(|| unreachable!("pull_request trigger carries pr_number"));
            database::queries::ci_runs::record_pr_human_push(connection, project.id, pr_number)
                .await?;
        }
        tracing::info!(
            delivery_id = delivery_id_ref.as_str(),
            event = event_name_ref.as_str(),
            project = project.slug.as_str(),
            project_id = *project.id,
            run_id = *existing_run_id,
            head_sha = create_input.head_sha.as_str(),
            "deduplicated GitHub webhook for existing commit"
        );
        if !(project.hold_bot_pull_requests
            && create_input.trigger.pr_sender_is_bot() == Some(true))
            && crate::ci_runs::release_run_in_tx(
                connection,
                existing_run_id,
                database::queries::ci_runs::HeldRunStart::ByWebhook,
            )
            .await?
            .is_some()
        {
            tracing::info!(
                run_id = *existing_run_id,
                "a deduplicated webhook started the held run"
            );
        }
        if sync_config {
            enqueue_project_config_sync_if_unclaimed(connection, project.id).await?;
        }
        let superseded_events = observe_webhook_ref(connection, existing_run_id, update).await?;
        return Ok(EvaluatedWebhook {
            outcome: IngestWebhookOutcome::Deduplicated {
                delivery_id: delivery_id_ref.as_str().to_owned(),
                run_id: existing_run_id,
            },
            project_slug,
            superseded_events,
            metadata,
        });
    }

    let created = database::queries::ci_runs::create_webhook_run(connection, &create_input).await?;
    let run_with_jobs = match created {
        database::queries::ci_runs::CreateWebhookRunOutcome::Created(run_with_jobs) => {
            run_with_jobs
        },
        database::queries::ci_runs::CreateWebhookRunOutcome::ProjectNotFound
        | database::queries::ci_runs::CreateWebhookRunOutcome::ProjectDisabled
        | database::queries::ci_runs::CreateWebhookRunOutcome::AppNotInstalled
        | database::queries::ci_runs::CreateWebhookRunOutcome::InvalidTriggerRef
        | database::queries::ci_runs::CreateWebhookRunOutcome::InvalidDag => {
            let reason = format!("unable to create run: {created:?}");
            return Ok(EvaluatedWebhook {
                outcome: IngestWebhookOutcome::Rejected {
                    delivery_id: delivery_id_ref.as_str().to_owned(),
                    reason,
                },
                project_slug,
                superseded_events: Vec::new(),
                metadata,
            });
        },
    };
    let Some(job) = run_with_jobs.jobs.first() else {
        unreachable!("webhook run creates exactly one job");
    };
    enqueue_run_check_run_report(connection, run_with_jobs.run.id, CheckRunStage::Queued).await?;
    let held = run_with_jobs.run.lifecycle == database::queries::ci_runs::RunLifecycle::Held;
    if !held {
        enqueue_check_run_report(connection, job.id, CheckRunStage::Queued).await?;
    }
    if sync_config {
        enqueue_project_config_sync_if_unclaimed(connection, project.id).await?;
    }
    let superseded_events = observe_webhook_ref(connection, run_with_jobs.run.id, update).await?;
    tracing::info!(
        delivery_id = delivery_id_ref.as_str(),
        event = event_name_ref.as_str(),
        project = project.slug.as_str(),
        project_id = *project.id,
        run_id = *run_with_jobs.run.id,
        job_id = *job.id,
        head_sha = run_with_jobs.run.head_sha.as_str(),
        held,
        "accepted GitHub webhook and recorded run"
    );
    Ok(EvaluatedWebhook {
        outcome: IngestWebhookOutcome::Accepted(AcceptedWebhook {
            delivery_id: delivery_id_ref.as_str().to_owned(),
            run_id: run_with_jobs.run.id,
            job_id: job.id,
        }),
        project_slug,
        superseded_events,
        metadata,
    })
}

async fn observe_webhook_ref(
    connection: &mut database::WriteConnection<'_>,
    replacing_run_id: database::types::RunId,
    update: database::queries::ci_runs::WebhookRefUpdate,
) -> Result<Vec<crate::metrics::TerminalJobEvent>, database::Error> {
    let mut reporter = SupersessionReporter { events: Vec::new() };
    database::queries::ci_runs::observe_webhook_ref(
        connection,
        replacing_run_id,
        update,
        &mut reporter,
    )
    .await?;
    Ok(reporter.events)
}

struct SupersessionReporter {
    events: Vec<crate::metrics::TerminalJobEvent>,
}

impl database::queries::ci_runs::SupersessionReporter for SupersessionReporter {
    async fn report(
        &mut self,
        connection: &mut database::WriteConnection<'_>,
        cancelled: database::queries::ci_runs::SupersededRun,
    ) -> Result<(), database::Error> {
        let Some(replacing_run_id) = cancelled.run.run.lifecycle.superseded_by() else {
            unreachable!("a superseded webhook run has a replacement");
        };
        assert_ne!(cancelled.run.run.id, replacing_run_id);
        tracing::info!(
            run_id = *cancelled.run.run.id,
            replacing_run_id = *replacing_run_id,
            ref_name = cancelled.run.run.ref_name.as_str(),
            "cancelled run superseded by a newer commit"
        );
        self.events.extend(
            crate::ci_runs::conclude_cancelled_run(
                connection,
                &cancelled.run,
                &cancelled.newly_cancelled,
            )
            .await?,
        );
        Ok(())
    }
}

async fn handle_check_rerun_in_tx(
    connection: &mut database::WriteConnection<'_>,
    delivery_id: &str,
    event_name: &str,
    project: &database::queries::ci_projects::Project,
    check_rerun: &project_config::CheckRerunEvent,
) -> Result<IngestWebhookOutcome, database::Error> {
    assert!(project.enabled);
    assert!(project.installation_id.is_some());
    assert_eq!(check_rerun.commit_sha().len(), 40);

    let head_sha = match database::types::Commit::try_from(check_rerun.commit_sha()) {
        Ok(sha) => sha,
        Err(error) => {
            let reason = format!("invalid head_sha: {error}");
            tracing::warn!(
                delivery_id,
                event = event_name,
                project_id = *project.id,
                %reason,
                "rejected GitHub check rerun webhook: invalid head_sha"
            );
            return Ok(IngestWebhookOutcome::Rejected {
                delivery_id: delivery_id.to_owned(),
                reason,
            });
        },
    };

    match check_rerun.target() {
        project_config::CheckRerunTarget::CheckRun { check_run_id: raw_check_run_id } => {
            let Ok(check_run_id_i64) = i64::try_from(raw_check_run_id.get()) else {
                return Ok(IngestWebhookOutcome::Ignored {
                    delivery_id: delivery_id.to_owned(),
                    reason: "no matching check run found".to_owned(),
                });
            };
            let check_run_id = database::types::PositiveBigint::try_from(check_run_id_i64)
                .unwrap_or_else(|_| unreachable!("NonZeroU64 fitting in i64 is positive"));

            if let Some(job_id) = database::queries::ci_runs::find_job_by_github_check_run_id(
                connection,
                project.id,
                check_run_id,
                &head_sha,
            )
            .await?
            {
                let (outcome, _) = crate::ci_runs::rerun_job_in_tx(connection, job_id).await?;
                return match outcome {
                    database::queries::ci_runs::RerunJobOutcome::Requeued { job, run, .. } => {
                        assert_eq!(job.id, job_id);
                        assert_eq!(run.project_id, project.id);
                        assert_eq!(job.github_check_run_id, Some(check_run_id));
                        tracing::info!(
                            delivery_id,
                            event = event_name,
                            project = project.slug.as_str(),
                            project_id = *project.id,
                            run_id = *run.id,
                            job_id = *job.id,
                            head_sha = run.head_sha.as_str(),
                            "requeued job from GitHub check_run rerequested webhook"
                        );
                        Ok(IngestWebhookOutcome::Accepted(AcceptedWebhook {
                            delivery_id: delivery_id.to_owned(),
                            run_id: run.id,
                            job_id: job.id,
                        }))
                    },
                    database::queries::ci_runs::RerunJobOutcome::NotFound
                    | database::queries::ci_runs::RerunJobOutcome::Disabled
                    | database::queries::ci_runs::RerunJobOutcome::NotRerunnable
                    | database::queries::ci_runs::RerunJobOutcome::BlockedByDependency
                    | database::queries::ci_runs::RerunJobOutcome::ActiveDependent
                    | database::queries::ci_runs::RerunJobOutcome::MaxAttemptsReached => {
                        tracing::info!(
                            delivery_id,
                            event = event_name,
                            project = project.slug.as_str(),
                            project_id = *project.id,
                            job_id = *job_id,
                            ?outcome,
                            "ignored GitHub check_run rerequested webhook: job cannot rerun"
                        );
                        Ok(IngestWebhookOutcome::Ignored {
                            delivery_id: delivery_id.to_owned(),
                            reason: "no eligible jobs to rerun".to_owned(),
                        })
                    },
                };
            }

            let Some(run_id) = database::queries::ci_runs::find_run_by_github_check_run_id(
                connection,
                project.id,
                check_run_id,
                &head_sha,
            )
            .await?
            else {
                tracing::info!(
                    delivery_id,
                    event = event_name,
                    project = project.slug.as_str(),
                    project_id = *project.id,
                    check_run_id = raw_check_run_id.get(),
                    head_sha = head_sha.as_str(),
                    "ignored GitHub check_run rerequested webhook: no matching check run"
                );
                return Ok(IngestWebhookOutcome::Ignored {
                    delivery_id: delivery_id.to_owned(),
                    reason: "no matching check run found".to_owned(),
                });
            };

            requeue_run_for_check_rerun(connection, delivery_id, event_name, project, run_id).await
        },
        project_config::CheckRerunTarget::CheckSuite => {
            let Some(run_id) = database::queries::ci_runs::find_latest_github_run_by_head_sha(
                connection, project.id, &head_sha,
            )
            .await?
            else {
                tracing::info!(
                    delivery_id,
                    event = event_name,
                    project = project.slug.as_str(),
                    project_id = *project.id,
                    head_sha = head_sha.as_str(),
                    "ignored GitHub check_suite rerequested webhook: no matching run"
                );
                return Ok(IngestWebhookOutcome::Ignored {
                    delivery_id: delivery_id.to_owned(),
                    reason: "no matching run found for head_sha".to_owned(),
                });
            };

            requeue_run_for_check_rerun(connection, delivery_id, event_name, project, run_id).await
        },
    }
}

async fn requeue_eligible_jobs(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
) -> Result<Option<database::types::JobId>, database::Error> {
    let Some((run, jobs)) =
        database::queries::ci_runs::rerun_eligible_jobs(connection, run_id).await?
    else {
        return Ok(None);
    };
    assert_eq!(run.id, run_id);
    let first = jobs.first().unwrap_or_else(|| unreachable!("rerun requeued at least one job"));
    enqueue_rerun_reports(connection, &run, jobs.iter()).await?;
    Ok(Some(first.id))
}

async fn requeue_run_for_check_rerun(
    connection: &mut database::WriteConnection<'_>,
    delivery_id: &str,
    event_name: &str,
    project: &database::queries::ci_projects::Project,
    run_id: database::types::RunId,
) -> Result<IngestWebhookOutcome, database::Error> {
    assert!(project.enabled);
    assert!(project.installation_id.is_some());

    let Some(existing) = database::queries::ci_runs::get_run(connection, run_id).await? else {
        return Ok(IngestWebhookOutcome::Ignored {
            delivery_id: delivery_id.to_owned(),
            reason: "no matching run found".to_owned(),
        });
    };
    assert_eq!(existing.run.id, run_id);
    assert_eq!(existing.run.project_id, project.id);
    assert!(existing.jobs.len() <= usize::from(database::queries::ci_runs::RUN_JOBS_MAX));

    if existing.run.lifecycle.state() == database::types::RunState::Succeeded {
        tracing::info!(
            delivery_id,
            event = event_name,
            project = project.slug.as_str(),
            project_id = *project.id,
            run_id = *run_id,
            "ignored GitHub check rerun webhook: run already succeeded"
        );
        return Ok(IngestWebhookOutcome::Ignored {
            delivery_id: delivery_id.to_owned(),
            reason: "no eligible jobs to rerun".to_owned(),
        });
    }

    let Some(job_id) = requeue_eligible_jobs(connection, run_id).await? else {
        tracing::info!(
            delivery_id,
            event = event_name,
            project = project.slug.as_str(),
            project_id = *project.id,
            run_id = *run_id,
            "ignored GitHub check rerun webhook: no eligible jobs to rerun"
        );
        return Ok(IngestWebhookOutcome::Ignored {
            delivery_id: delivery_id.to_owned(),
            reason: "no eligible jobs to rerun".to_owned(),
        });
    };

    tracing::info!(
        delivery_id,
        event = event_name,
        project = project.slug.as_str(),
        project_id = *project.id,
        run_id = *run_id,
        job_id = *job_id,
        "requeued run from GitHub check rerequested webhook"
    );
    Ok(IngestWebhookOutcome::Accepted(AcceptedWebhook {
        delivery_id: delivery_id.to_owned(),
        run_id,
        job_id,
    }))
}

fn parse_webhook_actor_and_head_sha(
    sender_login: Option<&str>,
    commit_sha: &str,
) -> Result<(database::types::GithubActor, database::types::Commit), String> {
    let sender =
        sender_login.ok_or_else(|| "webhook payload is missing sender.login".to_owned())?;
    let actor = database::types::GithubActor::try_from(sender.to_owned())
        .map_err(|error| format!("invalid actor: {error}"))?;
    let head_sha = database::types::Commit::try_from(commit_sha)
        .map_err(|error| format!("invalid head_sha: {error}"))?;
    Ok((actor, head_sha))
}

fn build_push_run_input(
    project: &database::queries::ci_projects::Project,
    push: &project_config::PushEvent,
) -> Result<database::queries::ci_runs::CreateRunInput, String> {
    let (actor, head_sha) =
        parse_webhook_actor_and_head_sha(push.sender_login(), push.commit_sha())?;
    let ref_name = database::types::GitRefName::try_from(push.ref_name())
        .map_err(|error| format!("invalid ref_name: {error}"))?;
    let base_sha = match push.before_sha() {
        Some(raw_base) => Some(
            database::types::Commit::try_from(raw_base)
                .map_err(|error| format!("invalid base_sha: {error}"))?,
        ),
        None => None,
    };
    let trigger = database::queries::ci_runs::RunTrigger::Push { base_sha };
    Ok(ci_input(project, trigger, ref_name, head_sha, actor))
}

fn build_pull_request_run_input(
    project: &database::queries::ci_projects::Project,
    pull_request: &project_config::PullRequestEvent,
) -> Result<database::queries::ci_runs::CreateRunInput, String> {
    let (actor, head_sha) =
        parse_webhook_actor_and_head_sha(pull_request.sender_login(), pull_request.commit_sha())?;
    let raw_base_sha = pull_request
        .base_sha()
        .ok_or_else(|| "pull_request payload is missing pull_request.base.sha".to_owned())?;
    let base_sha = database::types::Commit::try_from(raw_base_sha)
        .map_err(|error| format!("invalid base_sha: {error}"))?;
    let raw_number = i32::try_from(pull_request.number().get())
        .map_err(|_| "pull_request number exceeds positive integer range".to_owned())?;
    let pr_number = database::types::PositiveInteger::try_from(raw_number)
        .map_err(|error| format!("invalid pr_number: {error}"))?;
    let ref_name =
        database::types::GitRefName::try_from(format!("refs/pull/{}/head", pull_request.number()))
            .map_err(|error| format!("invalid ref_name: {error}"))?;
    let trigger = database::queries::ci_runs::RunTrigger::PullRequest {
        sender_is_bot: pull_request.sender_is_bot(),
        base_sha,
        pr_number,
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
            reuse_key: None,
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
        let job = |name: &str| database::types::JobName::try_from(name).unwrap();
        assert_eq!(crate::github::check_run_name(&job("nix-eval")), "garimpo / nix-eval");
        assert_eq!(
            crate::github::check_run_name(&job("nix-flake-check")),
            "garimpo / nix flake check"
        );
        assert_eq!(crate::github::check_run_name(&job("clippy")), "garimpo / clippy");
        assert_eq!(crate::github::check_run_name(&job("fuzz")), "garimpo / fuzz");
        let run_id = database::types::RunId::try_from(42).unwrap();
        assert_eq!(
            crate::github::details_url("https://garimpo.example.ts.net/", run_id),
            "https://garimpo.example.ts.net/runs/42"
        );
    }

    #[test]
    fn check_run_details_url_depends_on_project_visibility() {
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400);
        let base_url = "https://ci.tailnet.ts.net/";
        let sha = "abcdef0123456789abcdef0123456789abcdef01";
        let make_project = |visibility| database::queries::ci_projects::Project {
            id: database::types::ProjectId::try_from(1).unwrap(),
            slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
            github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
            github_repo: database::types::GithubRepoName::try_from("garimpo").unwrap(),
            github_repo_id: Some(database::types::PositiveBigint::try_from(100).unwrap()),
            installation_id: Some(database::types::PositiveBigint::try_from(200).unwrap()),
            default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
            visibility,
            mode: database::types::ProjectMode::Gate,
            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
            default_labels: database::types::ci::Labels::empty(),
            cache_name: None,
            cache_push_branches: database::types::ci::CachePushBranches::default(),
            config_override_toml: None,
            enabled: true,
            managed_in_git: false,
            hold_bot_pull_requests: false,
            before_merge_check: false,
            created_at: now,
            updated_at: now,
        };
        let make_run = |trigger| database::queries::ci_runs::RunRecord {
            id: database::types::RunId::try_from(42).unwrap(),
            public_id: "01960000-0000-7000-8000-000000000042".parse().unwrap(),
            project_id: database::types::ProjectId::try_from(1).unwrap(),
            trigger,
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(sha).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            priority: database::types::ci::RunPriority::High,
            lifecycle: database::queries::ci_runs::RunLifecycle::Pending,
            activity: database::queries::ci_runs::RunActivity::starting_at(now),
            version: database::types::PositiveBigint::try_from(1).unwrap(),
            annotations_version: database::types::NonNegativeBigint::try_from(0).unwrap(),
            root_flake_has_x86_64_linux_checks: None,
            github_check_run_id: None,
            created_at: now,
            updated_at: now,
        };

        let public_project = make_project(database::types::ProjectVisibility::Public);
        let private_project = make_project(database::types::ProjectVisibility::Private);
        let pr_run = make_run(database::queries::ci_runs::RecordedRunTrigger::PullRequest {
            sender: database::queries::ci_runs::RecordedPullRequestSender::Human,
            pr_number: database::types::PositiveInteger::try_from(123).unwrap(),
            base_sha: database::types::Commit::try_from("0".repeat(40)).unwrap(),
        });
        let push_run =
            make_run(database::queries::ci_runs::RecordedRunTrigger::Push { base_sha: None });
        let manual_run = make_run(database::queries::ci_runs::RecordedRunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        });

        assert_eq!(
            crate::github::check_run_details_url(base_url, &public_project, &pr_run),
            "https://github.com/lorenzolfm/garimpo/pull/123",
        );
        assert_eq!(
            crate::github::check_run_details_url(base_url, &public_project, &push_run),
            format!("https://github.com/lorenzolfm/garimpo/commit/{sha}"),
        );
        assert_eq!(
            crate::github::check_run_details_url(base_url, &public_project, &manual_run),
            format!("https://github.com/lorenzolfm/garimpo/commit/{sha}"),
        );
        assert_eq!(
            crate::github::check_run_details_url(base_url, &private_project, &pr_run),
            "https://ci.tailnet.ts.net/runs/42",
        );
        assert_eq!(
            crate::github::check_run_details_url(base_url, &private_project, &push_run),
            "https://ci.tailnet.ts.net/runs/42",
        );
    }

    #[test]
    fn shadow_mode_maps_every_terminal_lifecycle_to_neutral_conclusion() {
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400);
        let worker_id = database::types::WorkerId::try_from(1).unwrap();
        let lease_id = database::types::LeaseId::try_from(1).unwrap();
        let non_terminal = [
            database::queries::ci_runs::JobLifecycle::Queued {
                last_lease_id: None,
                retry_at: None,
            },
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
                    reason: database::queries::ci_runs::WorkerLostReason::LeaseLost {
                        summary_markdown: None,
                    },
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
        let network_summary =
            database::types::SummaryMarkdown::try_from("custom detail".to_owned()).unwrap();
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
                let run = database::queries::ci_runs::RunRecord {
                    id: database::types::RunId::try_from(42).unwrap(),
                    public_id: "01950000-0000-7000-8000-000000000042".parse().unwrap(),
                    project_id: project.id,
                    trigger: database::queries::ci_runs::RecordedRunTrigger::Push {
                        base_sha: None,
                    },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main".to_owned())
                        .unwrap(),
                    head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
                    priority: database::types::ci::RunPriority::High,
                    actor: database::types::GithubActor::try_from("lorenzolfm".to_owned()).unwrap(),
                    lifecycle: database::queries::ci_runs::RunLifecycle::Running {
                        started_at: now,
                    },
                    activity: database::queries::ci_runs::RunActivity::starting_at(now),
                    version: database::types::PositiveBigint::try_from(1).unwrap(),
                    annotations_version: database::types::NonNegativeBigint::try_from(0).unwrap(),
                    root_flake_has_x86_64_linux_checks: None,
                    github_check_run_id: None,
                    created_at: now,
                    updated_at: now,
                };
                let job = database::queries::ci_runs::JobRecord {
                    failure_cause: None,
                    failure_line: None,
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
                    automatic_retries: None,
                    lost_on_workers: None,
                    placement: None,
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
                    test_report_json: None,
                    waits_for_deploy_worker: false,
                    wait_reason: None,
                    earlier_attempts: Vec::new(),
                }
            };

        let cases = [
            (
                database::queries::ci_runs::JobLifecycle::Skipped {
                    reason: database::queries::ci_runs::SkipReason::Replaced(
                        database::types::RunId::try_from(43).unwrap(),
                    ),
                    finished_at: now,
                },
                ": skipped",
                ": skipped",
                "Replaced by [run #43](https://ci.example/runs/43).",
            ),
            (
                database::queries::ci_runs::JobLifecycle::Reused {
                    source_run_id: database::types::RunId::try_from(41).unwrap(),
                    finished_at: now,
                },
                ": passed (reused)",
                ": shadow passed (reused)",
                "Reused from [run #41](https://ci.example/runs/41), which passed on the same tree.",
            ),
            (
                database::queries::ci_runs::JobLifecycle::Queued {
                    last_lease_id: None,
                    retry_at: None,
                },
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
                    reason: database::queries::ci_runs::WorkerLostReason::LeaseLost {
                        summary_markdown: None,
                    },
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
                    reason: database::queries::ci_runs::WorkerLostReason::InfraFailed {
                        summary_markdown: custom_summary,
                    },
                },
                ": infrastructure failure",
                ": shadow infrastructure failure",
                "Shadow run (not gating): custom detail",
            ),
            (
                database::queries::ci_runs::JobLifecycle::WorkerLost {
                    worker_id,
                    lease_id,
                    started_at: Some(now),
                    finished_at: now + time::Duration::seconds(5),
                    reason: database::queries::ci_runs::WorkerLostReason::NetworkFailed {
                        summary_markdown: network_summary,
                    },
                },
                ": network failure",
                ": shadow network failure",
                "Shadow run (not gating): custom detail",
            ),
        ];

        for (lifecycle, gate_suffix, shadow_suffix, shadow_summary_part) in cases {
            let (gate_title, gate_summary) = crate::github::check_run_output_header(
                "https://ci.example",
                &make_context(database::types::ProjectMode::Gate, lifecycle.clone()),
            );
            assert!(gate_title.ends_with(gate_suffix), "gate title: {gate_title}");
            assert!(!gate_summary.contains("not gating"), "gate summary: {gate_summary}");

            let (shadow_title, shadow_summary) = crate::github::check_run_output_header(
                "https://ci.example",
                &make_context(database::types::ProjectMode::Shadow, lifecycle),
            );
            assert!(shadow_title.ends_with(shadow_suffix), "shadow title: {shadow_title}");
            assert!(
                shadow_summary.contains(shadow_summary_part),
                "shadow summary: {shadow_summary}"
            );
        }

        let mut skipped_replaced_ctx = make_context(
            database::types::ProjectMode::Gate,
            database::queries::ci_runs::JobLifecycle::Skipped {
                reason: database::queries::ci_runs::SkipReason::Replaced(
                    database::types::RunId::try_from(99).unwrap(),
                ),
                finished_at: now,
            },
        );
        let (_, private_skip_summary) =
            crate::github::check_run_output_header("https://ci.example", &skipped_replaced_ctx);
        assert_eq!(
            private_skip_summary,
            "Replaced by [run #99](https://ci.example/runs/99). Run #42 on `refs/heads/main`.",
        );
        skipped_replaced_ctx.project.visibility = database::types::ProjectVisibility::Public;
        let (_, public_skip_summary) =
            crate::github::check_run_output_header("https://ci.example", &skipped_replaced_ctx);
        assert_eq!(public_skip_summary, "Replaced by run #99. Run #42 on `refs/heads/main`.");
        assert!(!public_skip_summary.contains("http"), "{public_skip_summary}");

        let mut reused_ctx = make_context(
            database::types::ProjectMode::Gate,
            database::queries::ci_runs::JobLifecycle::Reused {
                source_run_id: database::types::RunId::try_from(88).unwrap(),
                finished_at: now,
            },
        );
        let (_, private_reuse_summary) =
            crate::github::check_run_output_header("https://ci.example", &reused_ctx);
        assert_eq!(
            private_reuse_summary,
            "Reused from [run #88](https://ci.example/runs/88), which passed on the same tree. \
             Run #42 on `refs/heads/main`.",
        );
        reused_ctx.project.visibility = database::types::ProjectVisibility::Public;
        let (_, public_reuse_summary) =
            crate::github::check_run_output_header("https://ci.example", &reused_ctx);
        assert_eq!(
            public_reuse_summary,
            "Reused from run #88, which passed on the same tree. Run #42 on `refs/heads/main`.",
        );
        assert!(!public_reuse_summary.contains("http"), "{public_reuse_summary}");

        let lost_workers = database::types::ci::LostWorkers::parse(vec![
            "desktop".to_owned(),
            "ci-server".to_owned(),
            "ci-server".to_owned(),
        ])
        .unwrap();
        let lost_summary = database::types::SummaryMarkdown::try_from(
            database::queries::ci_runs::lost_lease_summary_text(&lost_workers),
        )
        .unwrap();
        let mut lost_ctx = make_context(
            database::types::ProjectMode::Gate,
            database::queries::ci_runs::JobLifecycle::WorkerLost {
                worker_id,
                lease_id,
                started_at: Some(now),
                finished_at: now + time::Duration::seconds(5),
                reason: database::queries::ci_runs::WorkerLostReason::LeaseLost {
                    summary_markdown: Some(lost_summary.clone()),
                },
            },
        );
        lost_ctx.job.lost_on_workers = Some(lost_workers.clone());
        let (lost_title, lost_text) =
            crate::github::check_run_output_header("https://ci.example", &lost_ctx);
        assert!(lost_title.ends_with(": worker lost"), "lost title: {lost_title}");
        assert!(lost_text.contains("desktop"), "{lost_text}");
        assert!(lost_text.contains("ci-server"), "{lost_text}");

        let mut spoofed_infra_ctx = make_context(
            database::types::ProjectMode::Gate,
            database::queries::ci_runs::JobLifecycle::WorkerLost {
                worker_id,
                lease_id,
                started_at: Some(now),
                finished_at: now + time::Duration::seconds(5),
                reason: database::queries::ci_runs::WorkerLostReason::InfraFailed {
                    summary_markdown: lost_summary,
                },
            },
        );
        spoofed_infra_ctx.job.lost_on_workers = Some(lost_workers);
        let (infra_title, _) =
            crate::github::check_run_output_header("https://ci.example", &spoofed_infra_ctx);
        assert!(
            infra_title.ends_with(": infrastructure failure"),
            "infra title must not be spoofable by matching lost-lease summary: {infra_title}",
        );

        for (mode, title) in [
            (database::types::ProjectMode::Gate, ": waiting for a deploy worker"),
            (database::types::ProjectMode::Shadow, ": shadow (waiting for a deploy worker)"),
        ] {
            let mut context = make_context(
                mode,
                database::queries::ci_runs::JobLifecycle::Queued {
                    last_lease_id: None,
                    retry_at: None,
                },
            );
            context.waits_for_deploy_worker = true;
            let (waiting_title, summary) =
                crate::github::check_run_output_header("https://ci.example", &context);
            assert!(waiting_title.ends_with(title), "title: {waiting_title}");
            assert!(summary.contains("only a worker with the `deploy` label runs it"), "{summary}");

            context.wait_reason = Some("deploy-01 is paused by an operator".to_owned());
            let (waiting_title, summary_with_reason) =
                crate::github::check_run_output_header("https://ci.example", &context);
            assert!(waiting_title.ends_with(title), "title: {waiting_title}");
            assert!(
                summary_with_reason.contains("only a worker with the `deploy` label runs it"),
                "{summary_with_reason}",
            );
            assert!(
                summary_with_reason.contains("Waiting: deploy-01 is paused by an operator."),
                "{summary_with_reason}",
            );
        }

        let mut queued_with_reason = make_context(
            database::types::ProjectMode::Gate,
            database::queries::ci_runs::JobLifecycle::Queued {
                last_lease_id: None,
                retry_at: None,
            },
        );
        queued_with_reason.wait_reason =
            Some("\x1b[31mwaiting for jobs build, lint\x1b[0m".to_owned());
        let (queued_title, queued_summary) =
            crate::github::check_run_output_header("https://ci.example", &queued_with_reason);
        assert!(queued_title.ends_with(": queued"), "{queued_title}");
        assert!(
            queued_summary.contains("Waiting: waiting for jobs build, lint."),
            "{queued_summary}"
        );
        assert!(!queued_summary.contains('\x1b'), "{queued_summary}");

        queued_with_reason.run.lifecycle = database::queries::ci_runs::RunLifecycle::Held;
        let (held_title, held_summary) =
            crate::github::check_run_output_header("https://ci.example", &queued_with_reason);
        assert!(held_title.ends_with(": held, waits for a person"), "{held_title}");
        assert!(!held_summary.contains("Waiting:"), "{held_summary}");

        let mut retried = make_context(
            database::types::ProjectMode::Gate,
            database::queries::ci_runs::JobLifecycle::Succeeded {
                worker_id,
                lease_id,
                started_at: now,
                finished_at: now,
                summary_markdown: None,
            },
        );
        retried.job.spec_json = database::types::ci::JobSpecJson::parse_str(
            r#"{"ci_toml_step":"flake-check","retries":2}"#,
        )
        .unwrap();
        retried.job.attempt = database::types::NonNegativeSmallint::try_from(2).unwrap();
        retried.job.max_attempts = database::types::ci::MaxAttempts::try_new(3).unwrap();
        let (title, _) = crate::github::check_run_output_header("https://ci.example", &retried);
        assert!(title.ends_with("(attempt 2/3)"));
        retried.job.spec_json =
            database::types::ci::JobSpecJson::parse_str(r#"{"ci_toml_step":"flake-check"}"#)
                .unwrap();
        let (title, _) = crate::github::check_run_output_header("https://ci.example", &retried);
        assert!(title.ends_with("(attempt 2/3)"), "title: {title}");
        retried.job.attempt = database::types::NonNegativeSmallint::try_from(1).unwrap();
        let (title, _) = crate::github::check_run_output_header("https://ci.example", &retried);
        assert!(!title.contains("attempt"), "title: {title}");
        retried.job.attempt = database::types::NonNegativeSmallint::try_from(2).unwrap();
        retried.job.automatic_retries = Some(1.try_into().unwrap());
        let (title, _) = crate::github::check_run_output_header("https://ci.example", &retried);
        assert!(title.ends_with("(attempt 2/3)"), "title: {title}");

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
        let (_, gate_ansi_summary) = crate::github::check_run_output_header(
            "https://ci.example",
            &make_context(database::types::ProjectMode::Gate, ansi_only_lifecycle.clone()),
        );
        assert!(
            gate_ansi_summary.contains("Run #42 failed"),
            "expected gate fallback summary, got: {gate_ansi_summary}"
        );
        let (_, shadow_ansi_summary) = crate::github::check_run_output_header(
            "https://ci.example",
            &make_context(database::types::ProjectMode::Shadow, ansi_only_lifecycle),
        );
        assert!(
            shadow_ansi_summary.contains("Shadow run #42 failed"),
            "expected shadow fallback summary, got: {shadow_ansi_summary}"
        );

        let mut junit_ctx = make_context(
            database::types::ProjectMode::Gate,
            database::queries::ci_runs::JobLifecycle::Failed {
                worker_id,
                lease_id,
                started_at: Some(now),
                finished_at: now + time::Duration::seconds(5),
                exit_code: std::num::NonZeroI32::new(1),
                summary_markdown: None,
            },
        );
        let failures: Vec<artifacts::junit::JunitTestFailure> = (0..12)
            .map(|idx| artifacts::junit::JunitTestFailure {
                suite: "unit".to_owned(),
                classname: Some("auth".to_owned()),
                name: if idx == 1 {
                    "bad`\n# @team".to_owned()
                } else {
                    format!("test_case_{idx}")
                },
                kind: artifacts::junit::JunitFailureKind::Failure,
                duration_ms: Some(15),
                message: Some("assertion failed".to_owned()),
                trace: None,
                trace_truncated: false,
                artifact_public_id: None,
            })
            .collect();
        let junit_report = artifacts::junit::JunitTestReport {
            passed: 5,
            failed: 12,
            errored: 1,
            skipped: 2,
            duration_ms: Some(1200),
            suites: Vec::new(),
            failures,
            truncated_failures: 0,
            warnings: Vec::new(),
        };
        junit_ctx.test_report_json = Some(serde_json::to_value(&junit_report).unwrap());
        let (junit_title, junit_summary) =
            crate::github::check_run_output_header("https://ci.example", &junit_ctx);
        assert!(junit_title.ends_with(": 13 failed, 5 passed"), "title: {junit_title}");
        assert!(
            junit_summary.contains("Tests: 5 passed, 12 failed, 1 errored, 2 skipped"),
            "summary: {junit_summary}"
        );
        assert!(junit_summary.contains("`auth::test_case_0`"), "summary: {junit_summary}");
        assert!(junit_summary.contains("- ``auth::bad` # @team``\n"), "summary: {junit_summary}");
        assert!(junit_summary.contains("`auth::test_case_9`"), "summary: {junit_summary}");
        assert!(!junit_summary.contains("`auth::test_case_10`"), "summary: {junit_summary}");
        assert!(junit_summary.contains("... and 2 more failing tests"), "summary: {junit_summary}");
    }

    #[test]
    fn run_check_run_output_handles_timeout_failure_and_truncates_large_job_cells() {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let project = database::queries::ci_projects::Project {
            cache_name: None,
            cache_push_branches: database::types::ci::CachePushBranches::default(),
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
            config_override_toml: None,
            enabled: true,
            managed_in_git: false,
            hold_bot_pull_requests: false,
            before_merge_check: false,
            created_at: now,
            updated_at: now,
        };
        let run = database::queries::ci_runs::RunRecord {
            id: database::types::RunId::try_from(7).unwrap(),
            public_id: "01950000-0000-7000-8000-000000000007".parse().unwrap(),
            project_id: project.id,
            trigger: database::queries::ci_runs::RecordedRunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
            priority: database::types::ci::RunPriority::High,
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            lifecycle: database::queries::ci_runs::RunLifecycle::Failed {
                started_at: now,
                finished_at: now,
                cause: None,
            },
            activity: database::queries::ci_runs::RunActivity::starting_at(now),
            version: database::types::PositiveBigint::try_from(2).unwrap(),
            annotations_version: database::types::NonNegativeBigint::try_from(0).unwrap(),
            root_flake_has_x86_64_linux_checks: None,
            github_check_run_id: None,
            created_at: now,
            updated_at: now,
        };
        let run_id = run.id;
        let make_job = |id: i64, name: &str, lifecycle| database::queries::ci_runs::JobRecord {
            failure_cause: None,
            failure_line: None,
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
            automatic_retries: None,
            lost_on_workers: None,
            placement: None,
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
            deploy_waits: std::collections::BTreeSet::new(),
            wait_reasons: std::collections::BTreeMap::new(),
            earlier_attempts: database::queries::retries::EarlierAttempts::new(),
        };
        let (title, summary, text) =
            crate::github::run_check_run_output("https://ci.example", &context);
        assert_eq!(title, "garimpo / all: failed (1 timed out, 1/2 passed)");
        assert!(summary.contains("1 timed out"));
        let table = text.expect("terminal run includes table");
        assert!(table.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
        assert!(table.contains("`slow-step`"));
        assert!(table.contains("`fast-step`"));

        let mut context = context;
        context.run.lifecycle = database::queries::ci_runs::RunLifecycle::Succeeded {
            started_at: now,
            finished_at: now,
        };
        context.jobs[1].spec_json = database::types::ci::JobSpecJson::parse_str(
            r#"{"ci_toml_step":"fast-step","retries":2}"#,
        )
        .unwrap();
        context.jobs[1].attempt = database::types::NonNegativeSmallint::try_from(2).unwrap();
        context.jobs[1].max_attempts = database::types::ci::MaxAttempts::try_new(3).unwrap();
        context.jobs[0].spec_json = database::types::ci::JobSpecJson::parse_str(
            r#"{"ci_toml_step":"slow-step","allow_failure":true}"#,
        )
        .unwrap();
        context.jobs.push(make_job(
            3,
            "report",
            database::queries::ci_runs::JobLifecycle::Skipped {
                reason: database::queries::ci_runs::SkipReason::Paths,
                finished_at: now,
            },
        ));
        let (_, summary, text) =
            crate::github::run_check_run_output("https://ci.example", &context);
        assert!(summary.contains("1 allowed failure, 1 skipped"));
        assert!(!summary.contains("all 1"));
        let table = text.unwrap();
        assert!(table.contains("timed_out (allowed)"));
        assert!(table.contains("`succeeded` (attempt 2/3)"));
        assert!(table.contains("`skipped` | No changed file matches when.paths. |"), "{table}");
        for index in [0, 2] {
            assert_eq!(
                crate::github::conclusion_for_job(
                    context.project.mode,
                    &context.jobs[index],
                    &serde_json::json!({}),
                ),
                Some(crate::github::CheckRunConclusion::Neutral)
            );
        }

        context.jobs[2].lifecycle = database::queries::ci_runs::JobLifecycle::Skipped {
            reason: database::queries::ci_runs::SkipReason::Replaced(
                database::types::RunId::try_from(42).unwrap(),
            ),
            finished_at: now,
        };
        let (_, _, text) = crate::github::run_check_run_output("https://ci.example", &context);
        assert!(text.unwrap().contains("Replaced by [run #42](https://ci.example/runs/42)."));
        context.project.visibility = database::types::ProjectVisibility::Public;
        let (_, _, public_text) =
            crate::github::run_check_run_output("https://ci.example", &context);
        let public_table = public_text.unwrap();
        assert!(public_table.contains("`skipped` | Replaced by run #42. |"), "{public_table}");
        assert!(!public_table.contains("https://ci.example"), "{public_table}");
        context.project.visibility = database::types::ProjectVisibility::Private;

        context.jobs[2].lifecycle = database::queries::ci_runs::JobLifecycle::Reused {
            source_run_id: database::types::RunId::try_from(41).unwrap(),
            finished_at: now,
        };
        let (_, summary, text) =
            crate::github::run_check_run_output("https://ci.example", &context);
        assert!(summary.contains("1 allowed failure, 1 reused"), "{summary}");
        let table = text.unwrap();
        let row = "`reused` | Reused from [run #41](https://ci.example/runs/41), which passed";
        assert!(table.contains(row), "{table}");
        context.project.visibility = database::types::ProjectVisibility::Public;
        let (_, _, public_text) =
            crate::github::run_check_run_output("https://ci.example", &context);
        let public_table = public_text.unwrap();
        let public_row = "`reused` | Reused from run #41, which passed on the same tree. |";
        assert!(public_table.contains(public_row), "{public_table}");
        assert!(!public_table.contains("https://ci.example"), "{public_table}");
        context.project.visibility = database::types::ProjectVisibility::Private;
        assert_eq!(
            crate::github::conclusion_for_job(
                context.project.mode,
                &context.jobs[2],
                &serde_json::json!({}),
            ),
            Some(crate::github::CheckRunConclusion::Success)
        );

        let queued = || database::queries::ci_runs::JobLifecycle::Queued {
            last_lease_id: None,
            retry_at: None,
        };
        context.jobs.push(make_job(4, "publish", queued()));
        context.jobs.push(make_job(5, "deploy", queued()));
        context.deploy_waits = [context.jobs[4].id].into();
        for (lifecycle, expected_title) in [
            (database::queries::ci_runs::RunLifecycle::Pending, "garimpo / all: queued"),
            (
                database::queries::ci_runs::RunLifecycle::Waiting { started_at: now },
                "garimpo / all: in progress",
            ),
            (
                database::queries::ci_runs::RunLifecycle::Running { started_at: now },
                "garimpo / all: in progress",
            ),
        ] {
            context.run.lifecycle = lifecycle;
            let (title, summary, _) =
                crate::github::run_check_run_output("https://ci.example", &context);
            assert_eq!(title, expected_title);
            assert!(summary.ends_with(" Step `deploy` waits for a deploy worker."), "{summary}");
        }
        context.deploy_waits.insert(context.jobs[3].id);
        let (_, summary, _) = crate::github::run_check_run_output("https://ci.example", &context);
        assert!(summary.ends_with(" Steps `publish`, `deploy` wait for a deploy worker."));

        context.deploy_waits.clear();
        context.run.lifecycle = database::queries::ci_runs::RunLifecycle::Pending;
        context.wait_reasons.insert(context.jobs[3].id, "waiting for job build".to_owned());
        let (_, single_wait_summary, _) =
            crate::github::run_check_run_output("https://ci.example", &context);
        assert!(
            single_wait_summary.contains("Step `publish` waits: waiting for job build."),
            "{single_wait_summary}",
        );

        context.wait_reasons.insert(context.jobs[4].id, "nix-builder-01 is draining".to_owned());
        let (_, multi_wait_summary, _) =
            crate::github::run_check_run_output("https://ci.example", &context);
        assert!(
            multi_wait_summary.contains(
                "Waiting: `publish`: waiting for job build; `deploy`: nix-builder-01 is draining."
            ),
            "{multi_wait_summary}",
        );

        context.wait_reasons.insert(context.jobs[4].id, "waiting for job build".to_owned());
        let (_, shared_wait_summary, _) =
            crate::github::run_check_run_output("https://ci.example", &context);
        assert!(
            shared_wait_summary.contains("Waiting: `publish`, `deploy`: waiting for job build."),
            "{shared_wait_summary}",
        );

        context.run.lifecycle = database::queries::ci_runs::RunLifecycle::Held;
        let (held_title, held_summary, _) =
            crate::github::run_check_run_output("https://ci.example", &context);
        assert_eq!(held_title, "garimpo / all: held, waits for a person");
        assert!(!held_summary.contains("Waiting: `publish`"), "{held_summary}");
    }

    #[test]
    fn check_run_outputs_render_retry_reasons_and_respect_byte_limits() {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let project = database::queries::ci_projects::Project {
            cache_name: None,
            cache_push_branches: database::types::ci::CachePushBranches::default(),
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
            config_override_toml: None,
            enabled: true,
            managed_in_git: false,
            hold_bot_pull_requests: false,
            before_merge_check: false,
            created_at: now,
            updated_at: now,
        };
        let run = database::queries::ci_runs::RunRecord {
            id: database::types::RunId::try_from(42).unwrap(),
            public_id: "01950000-0000-7000-8000-000000000042".parse().unwrap(),
            project_id: project.id,
            trigger: database::queries::ci_runs::RecordedRunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
            priority: database::types::ci::RunPriority::High,
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            lifecycle: database::queries::ci_runs::RunLifecycle::Succeeded {
                started_at: now,
                finished_at: now,
            },
            activity: database::queries::ci_runs::RunActivity::starting_at(now),
            version: database::types::PositiveBigint::try_from(2).unwrap(),
            annotations_version: database::types::NonNegativeBigint::try_from(0).unwrap(),
            root_flake_has_x86_64_linux_checks: None,
            github_check_run_id: None,
            created_at: now,
            updated_at: now,
        };
        let worker_id = database::types::WorkerId::try_from(1).unwrap();
        let lease_id = database::types::LeaseId::try_from(1).unwrap();
        let make_job =
            |id: i64,
             name: &str,
             attempt: i16,
             max_attempts: i16,
             lifecycle: database::queries::ci_runs::JobLifecycle| {
                let job_name = database::types::JobName::try_from(name).unwrap();
                database::queries::ci_runs::JobRecord {
                    failure_cause: None,
                    failure_line: None,
                    id: database::types::JobId::try_from(id).unwrap(),
                    public_id: "01950000-0000-7000-8000-000000000009".parse().unwrap(),
                    run_id: run.id,
                    depends_on: database::types::ci::JobDependencies::parse(Vec::new(), &job_name)
                        .unwrap(),
                    name: job_name,
                    kind: database::types::JobKind::Step,
                    required_arch: database::types::WorkerArch::X86_64,
                    required_labels: database::types::ci::Labels::empty(),
                    spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
                    attempt: database::types::NonNegativeSmallint::try_from(attempt).unwrap(),
                    max_attempts: database::types::ci::MaxAttempts::try_new(max_attempts).unwrap(),
                    automatic_retries: None,
                    lost_on_workers: None,
                    placement: None,
                    github_check_run_id: None,
                    lifecycle,
                    created_at: now,
                    updated_at: now,
                }
            };
        let make_earlier = |job_id: database::types::JobId,
                            attempt: i16,
                            kind: database::types::RetryKind,
                            cause: database::types::FailureCause,
                            worker_name: &str,
                            line: Option<&str>| {
            database::queries::retries::EarlierAttempt {
                job_id,
                attempt: database::types::NonNegativeSmallint::try_from(attempt).unwrap(),
                kind,
                cause,
                line: line
                    .map(|text| database::types::NonEmptyText::try_from(text.to_owned()).unwrap()),
                worker_name: database::types::WorkerName::try_from(worker_name.to_owned()).unwrap(),
                retried_at: now,
            }
        };

        let auto_job = make_job(
            10,
            "build-step",
            2,
            2,
            database::queries::ci_runs::JobLifecycle::Succeeded {
                worker_id,
                lease_id,
                started_at: now,
                finished_at: now,
                summary_markdown: Some(
                    database::types::SummaryMarkdown::try_from("all green".to_owned()).unwrap(),
                ),
            },
        );
        let auto_earlier = vec![make_earlier(
            auto_job.id,
            1,
            database::types::RetryKind::GivenBack,
            database::types::FailureCause::Infrastructure,
            "worker-a",
            Some("\x1b[31mThe worker stopped this step before it ended.\x1b[0m"),
        )];
        let auto_ctx = database::queries::ci_runs::JobCheckContext {
            project: project.clone(),
            run: run.clone(),
            job: auto_job.clone(),
            summary_json: serde_json::json!({}),
            test_report_json: None,
            waits_for_deploy_worker: false,
            wait_reason: None,
            earlier_attempts: auto_earlier.clone(),
        };
        let (title, summary) =
            crate::github::check_run_output_header("https://ci.example", &auto_ctx);
        assert_eq!(title, "garimpo / build-step: passed (attempt 2/2)");
        assert!(summary.contains("all green"), "{summary}");
        assert!(summary.contains("Earlier attempts:"), "{summary}");
        assert!(
            summary.contains(
                "- Attempt 1 on `worker-a` (infrastructure, given back by the worker): `The worker \
                 stopped this step before it ended.`"
            ),
            "{summary}",
        );
        assert!(!summary.contains('\x1b'), "{summary}");

        let manual_job = make_job(
            11,
            "lint-step",
            2,
            2,
            database::queries::ci_runs::JobLifecycle::Running {
                worker_id,
                lease_id,
                lease_expires_at: now + time::Duration::seconds(60),
                started_at: now,
            },
        );
        let manual_earlier = vec![make_earlier(
            manual_job.id,
            1,
            database::types::RetryKind::Manual,
            database::types::FailureCause::Code,
            "worker-b",
            None,
        )];
        let manual_ctx = database::queries::ci_runs::JobCheckContext {
            project: project.clone(),
            run: run.clone(),
            job: manual_job.clone(),
            summary_json: serde_json::json!({}),
            test_report_json: None,
            waits_for_deploy_worker: false,
            wait_reason: None,
            earlier_attempts: manual_earlier.clone(),
        };
        let (manual_title, manual_summary) =
            crate::github::check_run_output_header("https://ci.example", &manual_ctx);
        assert_eq!(manual_title, "garimpo / lint-step: in progress (attempt 2/2)");
        assert!(
            manual_summary.contains("- Attempt 1 on `worker-b` (code, manual retry)"),
            "{manual_summary}",
        );

        let queued_job = make_job(
            12,
            "requeued-step",
            1,
            2,
            database::queries::ci_runs::JobLifecycle::Queued {
                last_lease_id: Some(lease_id),
                retry_at: None,
            },
        );
        let queued_ctx = database::queries::ci_runs::JobCheckContext {
            project: project.clone(),
            run: run.clone(),
            job: queued_job,
            summary_json: serde_json::json!({}),
            test_report_json: None,
            waits_for_deploy_worker: false,
            wait_reason: Some("worker-c is draining".to_owned()),
            earlier_attempts: vec![make_earlier(
                database::types::JobId::try_from(12).unwrap(),
                1,
                database::types::RetryKind::Setting,
                database::types::FailureCause::Network,
                "worker-c",
                Some("connection reset"),
            )],
        };
        let (queued_title, queued_summary) =
            crate::github::queued_job_check_run_output_header(&queued_ctx);
        assert_eq!(queued_title, "garimpo / requeued-step: queued");
        assert!(queued_summary.contains("Waiting: worker-c is draining."), "{queued_summary}");
        assert!(
            queued_summary
                .contains("- Attempt 1 on `worker-c` (network, setting retry): `connection reset`"),
            "{queued_summary}",
        );

        let mut huge_ctx = auto_ctx;
        let long_line = "e".repeat(400);
        huge_ctx.earlier_attempts = (1_i16..=database::types::ci::JOB_MAX_ATTEMPTS_MAX)
            .map(|attempt| {
                make_earlier(
                    huge_ctx.job.id,
                    attempt,
                    database::types::RetryKind::Automatic,
                    database::types::FailureCause::Infrastructure,
                    "worker-a",
                    Some(&long_line),
                )
            })
            .collect();
        let (_, bounded_summary) =
            crate::github::check_run_output_header("https://ci.example", &huge_ctx);
        assert!(bounded_summary.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
        assert!(bounded_summary.contains("all green"));
        assert!(bounded_summary.contains("- Attempt 100 on"));

        huge_ctx.earlier_attempts = auto_earlier.clone();
        huge_ctx.job.lifecycle = database::queries::ci_runs::JobLifecycle::Succeeded {
            worker_id,
            lease_id,
            started_at: now,
            finished_at: now,
            summary_markdown: Some(
                database::types::SummaryMarkdown::try_from(
                    "é".repeat(database::types::SUMMARY_MARKDOWN_BYTES_MAX / 2),
                )
                .unwrap(),
            ),
        };
        let (_, long_summary) =
            crate::github::check_run_output_header("https://ci.example", &huge_ctx);
        assert!(long_summary.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
        assert!(long_summary.starts_with("éé"));
        assert!(long_summary.ends_with("`The worker stopped this step before it ended.`"));

        let mut earlier_map = database::queries::retries::EarlierAttempts::new();
        earlier_map.insert(auto_job.id, auto_earlier);
        earlier_map.insert(manual_job.id, manual_earlier);
        let run_ctx = database::queries::ci_runs::RunCheckContext {
            project,
            run,
            jobs: vec![auto_job, manual_job],
            deploy_waits: std::collections::BTreeSet::new(),
            wait_reasons: std::collections::BTreeMap::new(),
            earlier_attempts: earlier_map,
        };
        let (_, _, table) = crate::github::run_check_run_output("https://ci.example", &run_ctx);
        let table = table.expect("terminal run includes table");
        assert!(table.len() <= crate::github::CHECK_RUN_OUTPUT_BYTES_MAX);
        assert!(
            table.contains(
                "| `build-step` | `step` | `succeeded` (attempt 2/2) | Earlier attempt: \
                 infrastructure, given back by the worker. all green |"
            ),
            "{table}",
        );
        assert!(
            table.contains(
                "| `lint-step` | `step` | `running` (attempt 2/2) | Earlier attempt: code, manual \
                 retry |"
            ),
            "{table}",
        );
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
            failure_cause: None,
            failure_line: None,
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
            automatic_retries: None,
            lost_on_workers: None,
            placement: None,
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

    #[tokio::test]
    async fn routes_tag_and_branch_glob_pushes_and_protects_default_branch_sync() {
        const SECRET: &str = "webhook-secret";
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let project = setup_webhook_project(&pool, "garimpo", "garimpo", 100, None).await;
        clear_outbox(test_db.url()).await;
        let secret = SECRET.parse().unwrap();
        let trusted = crate::github::TrustedSenders::default_owner();
        let deliver = async |delivery: &str, git_ref: &str, sender: &str| {
            let payload = serde_json::to_vec(&serde_json::json!({
                "ref": git_ref,
                "after": "a".repeat(40),
                "sender": { "login": sender },
                "repository": { "id": 100, "html_url": "https://github.com/lorenzolfm/garimpo" }
            }))
            .unwrap();
            let signature = sign_test_webhook(SECRET, &payload);
            crate::github::ingest_github_webhook(
                &pool,
                &secret,
                &trusted,
                Some(delivery),
                Some("push"),
                Some(&signature),
                &payload,
            )
            .await
            .unwrap()
        };
        let sync_pending = async || {
            pool.read(async |connection| {
                database::queries::outbox::has_waiting_with_field(
                    connection,
                    <crate::github::SyncProjectConfig as crate::outbox::Message>::ADDRESS,
                    "project_id",
                    &project.id.to_string(),
                )
                .await
            })
            .await
            .unwrap()
        };
        let tag = deliver("main-tag", "refs/tags/main", "lorenzolfm").await;
        let crate::github::IngestWebhookOutcome::Accepted(tag) = tag else {
            panic!("expected accepted tag, got {tag:?}");
        };
        let crate::ci_runs::GetRunOutcome::Found(detail) =
            crate::ci_runs::get_run(&pool, tag.run_id).await.unwrap()
        else {
            panic!("missing tag run");
        };
        assert_eq!(detail.run.ref_name.as_str(), "refs/tags/main");
        assert_eq!(detail.run.trigger.event(), database::types::RunTriggerEvent::Push);
        let deduplicated = async |delivery: &str, git_ref: &str| {
            let outcome = deliver(delivery, git_ref, "lorenzolfm").await;
            assert_eq!(
                outcome,
                crate::github::IngestWebhookOutcome::Deduplicated {
                    delivery_id: delivery.to_owned(),
                    run_id: tag.run_id,
                },
            );
        };
        deduplicated("repeat-tag", "refs/tags/main").await;
        assert!(!sync_pending().await);
        let trusted_push = async || {
            pool.read(async |connection| {
                database::queries::mcp_actions::has_trusted_push(
                    connection,
                    project.github_repo_id.unwrap(),
                    "a".repeat(40).parse().unwrap(),
                    None,
                    &[&"lorenzolfm".parse().unwrap()],
                )
                .await
            })
            .await
            .unwrap()
        };
        assert!(matches!(
            deliver("untrusted-unmatched", "refs/heads/topic", "outsider").await,
            crate::github::IngestWebhookOutcome::Ignored { .. }
        ));
        assert!(!trusted_push().await);
        assert!(matches!(
            deliver("untrusted-tag", "refs/tags/v2", "outsider").await,
            crate::github::IngestWebhookOutcome::Rejected { .. }
        ));
        assert!(matches!(
            deliver("ignored-branch", "refs/heads/topic", "lorenzolfm").await,
            crate::github::IngestWebhookOutcome::Ignored { .. }
        ));
        assert!(trusted_push().await);

        let synced_toml = "\
[project]
slug = \"garimpo\"
repo_url = \"https://github.com/lorenzolfm/garimpo\"
default_branch = \"main\"

[triggers]
on_push = true
on_tag = true
tags = [\"v*\"]
branches = [\"main\", \"release/*\"]

[[fuzz_targets]]
name = \"parser\"
image = \"ghcr.io/lorenzolfm/garimpo:main\"
binary = \"/targets/parser\"
default_duration_seconds = 300
cpu_millicores = 1000
memory_mib = 512
";
        let save_config = async |raw: &str| {
            let config = database::types::ConfigToml::try_from(raw).unwrap();
            pool.write(async |connection| {
                database::queries::projects::save_synced_config(connection, project.id, &config)
                    .await
            })
            .await
            .unwrap();
        };
        save_config(synced_toml).await;
        deduplicated("release-tag", "refs/tags/v1").await;
        assert!(matches!(
            deliver("untrusted-release", "refs/heads/release/1.2", "outsider").await,
            crate::github::IngestWebhookOutcome::Rejected { .. }
        ));
        deduplicated("release-branch", "refs/heads/release/1.2").await;
        assert!(matches!(
            deliver("unmatched-tag", "refs/tags/nightly", "lorenzolfm").await,
            crate::github::IngestWebhookOutcome::Ignored { .. }
        ));
        assert!(matches!(
            deliver("unmatched-branch", "refs/heads/feature", "lorenzolfm").await,
            crate::github::IngestWebhookOutcome::Ignored { .. }
        ));
        save_config(&synced_toml.replace("= true", "= false")).await;
        for (delivery, git_ref) in
            [("disabled-tag", "refs/tags/v2"), ("disabled-branch", "refs/heads/release/2")]
        {
            assert!(matches!(
                deliver(delivery, git_ref, "lorenzolfm").await,
                crate::github::IngestWebhookOutcome::Ignored { .. }
            ));
        }
        let ci_override = "[[steps]]\nname = 'check'\ncommand = 'true'\n";
        save_config(synced_toml).await;
        setup_webhook_project(&pool, "garimpo", "garimpo", 100, Some(ci_override)).await;
        deduplicated("ci-override", "refs/heads/release/3").await;
        let restricted = synced_toml.replace("release/*", "staging/*");
        setup_webhook_project(&pool, "garimpo", "garimpo", 100, Some(&restricted)).await;
        assert!(matches!(
            deliver("override-denied", "refs/heads/release/4", "lorenzolfm").await,
            crate::github::IngestWebhookOutcome::Ignored { .. }
        ));
        deduplicated("override-allowed", "refs/heads/staging/4").await;
        for (delivery, config) in
            [("invalid", "[triggers"), ("foreign", &synced_toml.replace("lorenzolfm/", "someone/"))]
        {
            setup_webhook_project(&pool, "garimpo", "garimpo", 100, Some(config)).await;
            assert!(matches!(
                deliver(delivery, "refs/tags/v2", "lorenzolfm").await,
                crate::github::IngestWebhookOutcome::Ignored { .. }
            ));
        }
        assert!(!sync_pending().await);
        deduplicated("default-branch", "refs/heads/main").await;
        assert!(sync_pending().await);
    }

    #[tokio::test]
    async fn a_skipped_push_starts_no_run_but_still_syncs_and_is_remembered() {
        const SECRET: &str = "webhook-secret";
        const REASON: &str = "commit message skip-ci directive";
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let project = setup_webhook_project(&pool, "garimpo", "garimpo", 100, None).await;
        clear_outbox(test_db.url()).await;
        let secret = SECRET.parse().unwrap();
        let trusted = crate::github::TrustedSenders::default_owner();
        let deliver = async |delivery: &str, git_ref: &str, sender: &str, repo_id: i64| {
            let payload = serde_json::to_vec(&serde_json::json!({
                "ref": git_ref,
                "after": "a".repeat(40),
                "sender": { "login": sender, "type": "User" },
                "repository": {
                    "id": repo_id,
                    "html_url": "https://github.com/lorenzolfm/garimpo",
                },
                "head_commit": { "message": "docs: update readme [skip ci]" },
            }))
            .unwrap();
            let signature = sign_test_webhook(SECRET, &payload);
            crate::github::ingest_github_webhook(
                &pool,
                &secret,
                &trusted,
                Some(delivery),
                Some("push"),
                Some(&signature),
                &payload,
            )
            .await
            .unwrap()
        };
        let sync_pending = async || {
            pool.read(async |connection| {
                database::queries::outbox::has_waiting_with_field(
                    connection,
                    <crate::github::SyncProjectConfig as crate::outbox::Message>::ADDRESS,
                    "project_id",
                    &project.id.to_string(),
                )
                .await
            })
            .await
            .unwrap()
        };
        let trusted_push = async || {
            pool.read(async |connection| {
                database::queries::mcp_actions::has_trusted_push(
                    connection,
                    project.github_repo_id.unwrap(),
                    "a".repeat(40).parse().unwrap(),
                    Some(&"refs/heads/main".parse().unwrap()),
                    &[&"lorenzolfm".parse().unwrap()],
                )
                .await
            })
            .await
            .unwrap()
        };
        let ignored = |delivery: &str| crate::github::IngestWebhookOutcome::Ignored {
            delivery_id: delivery.to_owned(),
            reason: REASON.to_owned(),
        };

        for (delivery, sender, repo_id) in
            [("skip-outsider", "outsider", 100), ("skip-unregistered", "lorenzolfm", 101)]
        {
            let outcome = deliver(delivery, "refs/heads/main", sender, repo_id).await;
            assert!(
                matches!(outcome, crate::github::IngestWebhookOutcome::Rejected { .. }),
                "{delivery}: {outcome:?}",
            );
        }
        assert!(!sync_pending().await);
        assert!(!trusted_push().await);

        assert_eq!(
            deliver("skip-tag", "refs/tags/v1", "lorenzolfm", 100).await,
            ignored("skip-tag"),
        );
        assert!(!sync_pending().await);
        assert!(!trusted_push().await);

        assert_eq!(
            deliver("skip-default", "refs/heads/main", "lorenzolfm", 100).await,
            ignored("skip-default"),
        );
        assert!(sync_pending().await);
        assert!(trusted_push().await);
    }

    fn sign_test_webhook(secret: &str, payload: &[u8]) -> String {
        use sha2::Digest as _;
        const HEX: &[u8; 16] = b"0123456789abcdef";
        const BLOCK: usize = 64;

        let secret_bytes = secret.as_bytes();
        let mut key_block = [0_u8; BLOCK];
        if secret_bytes.len() > BLOCK {
            let hashed: [u8; 32] = sha2::Sha256::digest(secret_bytes).into();
            key_block[..32].copy_from_slice(&hashed);
        } else {
            key_block[..secret_bytes.len()].copy_from_slice(secret_bytes);
        }

        let mut ipad = [0x36_u8; BLOCK];
        let mut opad = [0x5c_u8; BLOCK];
        for index in 0..BLOCK {
            ipad[index] ^= key_block[index];
            opad[index] ^= key_block[index];
        }

        let mut inner = sha2::Sha256::new();
        inner.update(ipad);
        inner.update(payload);
        let inner_digest: [u8; 32] = inner.finalize().into();

        let mut outer = sha2::Sha256::new();
        outer.update(opad);
        outer.update(inner_digest);
        let digest: [u8; 32] = outer.finalize().into();

        let mut header = String::from("sha256=");
        for byte in digest {
            header.push(char::from(HEX[usize::from(byte >> 4)]));
            header.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        header
    }

    async fn setup_webhook_project(
        pool: &database::Pool,
        slug: &str,
        repo: &str,
        repo_id: i64,
        config_override: Option<&str>,
    ) -> database::queries::ci_projects::Project {
        let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
            crate::ci_projects::upsert_project(
                pool,
                &database::queries::ci_projects::UpsertProjectInput {
                    slug: database::types::ProjectSlug::try_from(slug).unwrap(),
                    github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                    github_repo: database::types::GithubRepoName::try_from(repo).unwrap(),
                    github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
                    installation_id: database::types::PositiveBigint::try_from(77).unwrap(),
                    create_only: false,
                    default_branch: None,
                    visibility: database::types::ProjectVisibility::Public,
                    mode: None,
                    trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                        authors: database::types::ci::TrustedAuthors::parse(vec![
                            "lorenzolfm".to_owned(),
                        ])
                        .unwrap(),
                        allow_forks: false,
                    },
                    default_labels: database::types::ci::Labels::empty(),
                    config_override_toml: config_override.map(|raw| raw.parse().unwrap()),
                    cache_name: None,
                    enabled: true,
                },
            )
            .await
            .unwrap()
        else {
            panic!("project upsert must succeed");
        };
        *project
    }

    async fn setup_check_rerun_worker(pool: &database::Pool) -> database::types::WorkerId {
        let issued = crate::ci_workers::create_pairing_token(
            pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_secs(600),
            )
            .unwrap(),
        )
        .await
        .unwrap();
        let crate::ci_workers::PairOutcome::Paired { worker, .. } = crate::ci_workers::pair_worker(
            pool,
            issued.token.as_str(),
            database::types::WorkerName::try_from("rerun-worker").unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8_192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(20_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                false,
                false,
            ),
            database::types::ci::Labels::empty(),
            database::types::ci::MaxConcurrency::try_new(4).unwrap(),
            true,
        )
        .await
        .unwrap() else {
            panic!("worker pairing must succeed");
        };
        worker.id
    }

    fn make_step_job_input(
        name: &str,
        depends_on: Vec<String>,
    ) -> database::queries::ci_runs::NewJobSpec {
        let job_name = database::types::JobName::try_from(name).unwrap();
        let deps = database::types::ci::JobDependencies::parse(depends_on, &job_name).unwrap();
        database::queries::ci_runs::NewJobSpec {
            name: job_name,
            kind: database::types::JobKind::Step,
            depends_on: deps,
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::empty(),
            spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
            max_attempts: database::types::ci::MaxAttempts::try_new(1).unwrap(),
            reuse_key: None,
        }
    }

    async fn read_outbox_check_runs(url: &str) -> Vec<crate::github::ReportCheckRun> {
        let (client, connection) =
            tokio_postgres::connect(url, tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        let rows =
            client.query("SELECT payload::text FROM outbox ORDER BY id ASC", &[]).await.unwrap();
        rows.into_iter()
            .filter_map(|row| {
                let text: String = row.get(0);
                serde_json::from_str::<crate::github::ReportCheckRun>(&text).ok()
            })
            .collect()
    }

    async fn clear_outbox(url: &str) {
        let (client, connection) =
            tokio_postgres::connect(url, tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        client.execute("DELETE FROM outbox", &[]).await.unwrap();
    }

    #[tokio::test]
    async fn check_run_rerequested_requeues_single_job_and_enqueues_reports() {
        const SECRET: &str = "check-rerun-secret";
        const HEAD_SHA: &str = "1111111111111111111111111111111111111111";

        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let project = setup_webhook_project(&pool, "garimpo", "garimpo", 5001, None).await;
        let worker_id = setup_check_rerun_worker(&pool).await;
        let lease_ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                .unwrap();

        let create_input = database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(HEAD_SHA).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![
                make_step_job_input("unit-tests", Vec::new()),
                make_step_job_input("lint", Vec::new()),
            ],
        };
        let database::queries::ci_runs::CreateRunOutcome::Created(created) =
            crate::ci_runs::trigger_run(&pool, &create_input).await.unwrap()
        else {
            panic!("run creation must succeed");
        };
        let failed_job_id = created.jobs[0].id;
        let succeeded_job_id = created.jobs[1].id;
        let run_id = created.run.id;

        let job_check_run_id = database::types::PositiveBigint::try_from(9101).unwrap();
        let run_check_run_id = database::types::PositiveBigint::try_from(9201).unwrap();
        pool.write(async move |connection| {
            let _ = database::queries::ci_runs::set_job_github_check_run_id(
                connection,
                failed_job_id,
                job_check_run_id,
            )
            .await?;
            let _ = database::queries::ci_runs::set_run_github_check_run_id(
                connection,
                run_id,
                run_check_run_id,
            )
            .await?;
            for _ in 0..2 {
                let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) =
                    database::queries::ci_runs::lease_next_job(connection, worker_id, lease_ttl)
                        .await?
                else {
                    panic!("expected leased job");
                };
                let _ = database::queries::ci_runs::renew_lease(
                    connection,
                    worker_id,
                    leased.job.id,
                    leased.lease_id,
                    lease_ttl,
                    true,
                )
                .await?;
                let completion = if leased.job.id == failed_job_id {
                    database::queries::ci_runs::JobCompletion::Failed {
                        exit_code: std::num::NonZeroI32::new(1),
                        summary_markdown: None,
                    }
                } else {
                    database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None }
                };
                let completed = database::queries::ci_runs::complete_job(
                    connection,
                    worker_id,
                    leased.job.id,
                    leased.lease_id,
                    &completion,
                    None,
                )
                .await?;
                assert!(matches!(
                    completed,
                    database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
                ));
            }
            Ok(())
        })
        .await
        .unwrap();

        clear_outbox(test_db.url()).await;

        let payload = serde_json::to_vec(&serde_json::json!({
            "action": "rerequested",
            "check_run": { "id": 9101, "head_sha": HEAD_SHA },
            "repository": {
                "id": 5001,
                "html_url": "https://github.com/lorenzolfm/garimpo",
            },
            "sender": { "login": "lorenzolfm" },
        }))
        .unwrap();
        let secret: crate::github::WebhookSecret = SECRET.parse().unwrap();
        let trusted = crate::github::TrustedSenders::default_owner();
        let sig = sign_test_webhook(SECRET, &payload);

        let outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-single-job-rerun"),
            Some("check_run"),
            Some(&sig),
            &payload,
        )
        .await
        .unwrap();
        assert_eq!(
            outcome,
            crate::github::IngestWebhookOutcome::Accepted(crate::github::AcceptedWebhook {
                delivery_id: "delivery-single-job-rerun".to_owned(),
                run_id,
                job_id: failed_job_id,
            }),
        );

        let crate::ci_runs::GetRunOutcome::Found(detail) =
            crate::ci_runs::get_run(&pool, run_id).await.unwrap()
        else {
            panic!("run must exist");
        };
        assert!(matches!(
            detail.run.lifecycle,
            database::queries::ci_runs::RunLifecycle::Waiting { .. }
        ));
        let job_a = detail.jobs.iter().find(|job| job.id == failed_job_id).unwrap();
        let job_b = detail.jobs.iter().find(|job| job.id == succeeded_job_id).unwrap();
        assert!(matches!(job_a.lifecycle, database::queries::ci_runs::JobLifecycle::Queued { .. }));
        assert!(matches!(
            job_b.lifecycle,
            database::queries::ci_runs::JobLifecycle::Succeeded { .. }
        ));

        let reports = read_outbox_check_runs(test_db.url()).await;
        assert!(reports.contains(&crate::github::ReportCheckRun::new(
            failed_job_id,
            crate::github::CheckRunStage::Queued,
        )));
        assert!(reports.contains(&crate::github::ReportCheckRun::for_run(
            run_id,
            crate::github::CheckRunStage::InProgress,
        )));
    }

    #[tokio::test]
    async fn check_run_and_check_suite_rerequested_requeue_full_run_and_latest_run() {
        const SECRET: &str = "check-rerun-secret";
        const HEAD_SHA: &str = "2222222222222222222222222222222222222222";
        const SUITE_SHA: &str = "3333333333333333333333333333333333333333";

        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let project = setup_webhook_project(&pool, "garimpo", "garimpo", 5002, None).await;
        let worker_id = setup_check_rerun_worker(&pool).await;
        let lease_ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                .unwrap();

        let create_input = database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(HEAD_SHA).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![
                make_step_job_input("passed-job", Vec::new()),
                make_step_job_input("child-job", vec!["dep-job".to_owned()]),
                make_step_job_input("dep-job", Vec::new()),
            ],
        };
        let database::queries::ci_runs::CreateRunOutcome::Created(created) =
            crate::ci_runs::trigger_run(&pool, &create_input).await.unwrap()
        else {
            panic!("run creation must succeed");
        };
        let run_id = created.run.id;
        let passed_job_id = created.jobs[0].id;
        let child_job_id = created.jobs[1].id;
        let dep_job_id = created.jobs[2].id;
        let aggregate_check_run_id = database::types::PositiveBigint::try_from(9301).unwrap();

        pool.write(async move |connection| {
            let _ = database::queries::ci_runs::set_run_github_check_run_id(
                connection,
                run_id,
                aggregate_check_run_id,
            )
            .await?;
            for _ in 0..2 {
                let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) =
                    database::queries::ci_runs::lease_next_job(connection, worker_id, lease_ttl)
                        .await?
                else {
                    panic!("expected leased job");
                };
                let _ = database::queries::ci_runs::renew_lease(
                    connection,
                    worker_id,
                    leased.job.id,
                    leased.lease_id,
                    lease_ttl,
                    true,
                )
                .await?;
                let completion = if leased.job.id == dep_job_id {
                    database::queries::ci_runs::JobCompletion::Failed {
                        exit_code: std::num::NonZeroI32::new(1),
                        summary_markdown: None,
                    }
                } else {
                    database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None }
                };
                let completed = database::queries::ci_runs::complete_job(
                    connection,
                    worker_id,
                    leased.job.id,
                    leased.lease_id,
                    &completion,
                    None,
                )
                .await?;
                assert!(matches!(
                    completed,
                    database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
                ));
            }
            Ok(())
        })
        .await
        .unwrap();

        clear_outbox(test_db.url()).await;

        let secret: crate::github::WebhookSecret = SECRET.parse().unwrap();
        let trusted = crate::github::TrustedSenders::default_owner();

        let aggregate_payload = serde_json::to_vec(&serde_json::json!({
            "action": "rerequested",
            "check_run": { "id": 9301, "head_sha": HEAD_SHA },
            "repository": {
                "id": 5002,
                "html_url": "https://github.com/lorenzolfm/garimpo",
            },
            "sender": { "login": "lorenzolfm" },
        }))
        .unwrap();
        let aggregate_sig = sign_test_webhook(SECRET, &aggregate_payload);
        let outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-aggregate-run-rerun"),
            Some("check_run"),
            Some(&aggregate_sig),
            &aggregate_payload,
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome,
            crate::github::IngestWebhookOutcome::Accepted(crate::github::AcceptedWebhook {
                run_id: actual_run_id,
                ..
            }) if actual_run_id == run_id
        ));

        let crate::ci_runs::GetRunOutcome::Found(detail) =
            crate::ci_runs::get_run(&pool, run_id).await.unwrap()
        else {
            panic!("run must exist");
        };
        assert!(matches!(
            detail.jobs.iter().find(|job| job.id == passed_job_id).unwrap().lifecycle,
            database::queries::ci_runs::JobLifecycle::Succeeded { .. }
        ));
        assert!(matches!(
            detail.jobs.iter().find(|job| job.id == dep_job_id).unwrap().lifecycle,
            database::queries::ci_runs::JobLifecycle::Queued { .. }
        ));
        assert!(matches!(
            detail.jobs.iter().find(|job| job.id == child_job_id).unwrap().lifecycle,
            database::queries::ci_runs::JobLifecycle::Queued { .. }
        ));

        let reports = read_outbox_check_runs(test_db.url()).await;
        assert!(reports.contains(&crate::github::ReportCheckRun::new(
            dep_job_id,
            crate::github::CheckRunStage::Queued,
        )));
        assert!(reports.contains(&crate::github::ReportCheckRun::new(
            child_job_id,
            crate::github::CheckRunStage::Queued,
        )));
        assert!(reports.contains(&crate::github::ReportCheckRun::for_run(
            run_id,
            crate::github::CheckRunStage::InProgress,
        )));

        let suite_input = database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(SUITE_SHA).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![make_step_job_input("suite-step", Vec::new())],
        };
        let database::queries::ci_runs::CreateRunOutcome::Created(older_run) =
            crate::ci_runs::trigger_run(&pool, &suite_input).await.unwrap()
        else {
            panic!("older run must be created");
        };
        let database::queries::ci_runs::CreateRunOutcome::Created(latest_run) =
            crate::ci_runs::trigger_run(&pool, &suite_input).await.unwrap()
        else {
            panic!("latest run must be created");
        };
        let manual_suite_input = database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::empty(),
            },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(SUITE_SHA).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![make_step_job_input("manual-step", Vec::new())],
        };
        let database::queries::ci_runs::CreateRunOutcome::Created(manual_run) =
            crate::ci_runs::trigger_run(&pool, &manual_suite_input).await.unwrap()
        else {
            panic!("manual run must be created");
        };
        let older_run_id = older_run.run.id;
        let latest_run_id = latest_run.run.id;
        let latest_job_id = latest_run.jobs[0].id;
        let manual_run_id = manual_run.run.id;
        pool.write(async move |connection| {
            let _ = database::queries::ci_runs::cancel_run_detailed(
                connection,
                older_run_id,
                database::types::RunCancelReason::UserRequested,
            )
            .await?;
            let _ = database::queries::ci_runs::cancel_run_detailed(
                connection,
                latest_run_id,
                database::types::RunCancelReason::UserRequested,
            )
            .await?;
            let _ = database::queries::ci_runs::cancel_run_detailed(
                connection,
                manual_run_id,
                database::types::RunCancelReason::UserRequested,
            )
            .await?;
            Ok(())
        })
        .await
        .unwrap();

        clear_outbox(test_db.url()).await;

        let suite_payload = serde_json::to_vec(&serde_json::json!({
            "action": "rerequested",
            "check_suite": { "id": 777, "head_sha": SUITE_SHA },
            "repository": {
                "id": 5002,
                "html_url": "https://github.com/lorenzolfm/garimpo",
            },
            "sender": { "login": "lorenzolfm" },
        }))
        .unwrap();
        let suite_sig = sign_test_webhook(SECRET, &suite_payload);
        let suite_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-check-suite-rerun"),
            Some("check_suite"),
            Some(&suite_sig),
            &suite_payload,
        )
        .await
        .unwrap();
        assert_eq!(
            suite_outcome,
            crate::github::IngestWebhookOutcome::Accepted(crate::github::AcceptedWebhook {
                delivery_id: "delivery-check-suite-rerun".to_owned(),
                run_id: latest_run_id,
                job_id: latest_job_id,
            }),
        );

        let crate::ci_runs::GetRunOutcome::Found(older_detail) =
            crate::ci_runs::get_run(&pool, older_run_id).await.unwrap()
        else {
            panic!("older run must exist");
        };
        assert!(matches!(
            older_detail.jobs[0].lifecycle,
            database::queries::ci_runs::JobLifecycle::Cancelled { .. }
        ));
        let crate::ci_runs::GetRunOutcome::Found(latest_detail) =
            crate::ci_runs::get_run(&pool, latest_run_id).await.unwrap()
        else {
            panic!("latest run must exist");
        };
        assert!(matches!(
            latest_detail.jobs[0].lifecycle,
            database::queries::ci_runs::JobLifecycle::Queued { .. }
        ));
        let crate::ci_runs::GetRunOutcome::Found(manual_detail) =
            crate::ci_runs::get_run(&pool, manual_run_id).await.unwrap()
        else {
            panic!("manual run must exist");
        };
        assert!(matches!(
            manual_detail.jobs[0].lifecycle,
            database::queries::ci_runs::JobLifecycle::Cancelled { .. }
        ));
        let suite_reports = read_outbox_check_runs(test_db.url()).await;
        assert!(suite_reports.contains(&crate::github::ReportCheckRun::new(
            latest_job_id,
            crate::github::CheckRunStage::Queued,
        )));
        assert!(suite_reports.contains(&crate::github::ReportCheckRun::for_run(
            latest_run_id,
            crate::github::CheckRunStage::Queued,
        )));
    }

    #[tokio::test]
    async fn check_rerun_rejects_untrusted_senders_and_ignores_unknown_or_succeeded_runs() {
        const SECRET: &str = "check-rerun-secret";
        const HEAD_SHA: &str = "4444444444444444444444444444444444444444";
        const OTHER_SHA: &str = "5555555555555555555555555555555555555555";

        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let project = setup_webhook_project(&pool, "garimpo", "garimpo", 5003, None).await;
        let other_project = setup_webhook_project(&pool, "other", "other", 5004, None).await;
        let worker_id = setup_check_rerun_worker(&pool).await;
        let lease_ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                .unwrap();

        let create_input = database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(HEAD_SHA).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![make_step_job_input("green-step", Vec::new())],
        };
        let database::queries::ci_runs::CreateRunOutcome::Created(succeeded_run) =
            crate::ci_runs::trigger_run(&pool, &create_input).await.unwrap()
        else {
            panic!("succeeded run must be created");
        };
        let succeeded_job_id = succeeded_run.jobs[0].id;
        let succeeded_run_id = succeeded_run.run.id;
        let succeeded_check_run_id = database::types::PositiveBigint::try_from(9401).unwrap();
        pool.write(async move |connection| {
            let _ = database::queries::ci_runs::set_job_github_check_run_id(
                connection,
                succeeded_job_id,
                succeeded_check_run_id,
            )
            .await?;
            let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) =
                database::queries::ci_runs::lease_next_job(connection, worker_id, lease_ttl)
                    .await?
            else {
                panic!("expected leased job");
            };
            let _ = database::queries::ci_runs::renew_lease(
                connection,
                worker_id,
                leased.job.id,
                leased.lease_id,
                lease_ttl,
                true,
            )
            .await?;
            let completed = database::queries::ci_runs::complete_job(
                connection,
                worker_id,
                leased.job.id,
                leased.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await?;
            assert!(matches!(
                completed,
                database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
            ));
            Ok(())
        })
        .await
        .unwrap();

        let other_input = database::queries::ci_runs::CreateRunInput {
            project_id: other_project.id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(HEAD_SHA).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![make_step_job_input("other-step", Vec::new())],
        };
        let database::queries::ci_runs::CreateRunOutcome::Created(other_run) =
            crate::ci_runs::trigger_run(&pool, &other_input).await.unwrap()
        else {
            panic!("other run must be created");
        };
        let other_job_id = other_run.jobs[0].id;
        let other_run_id = other_run.run.id;
        let other_check_run_id = database::types::PositiveBigint::try_from(9402).unwrap();
        pool.write(async move |connection| {
            let _ = database::queries::ci_runs::set_job_github_check_run_id(
                connection,
                other_job_id,
                other_check_run_id,
            )
            .await?;
            let _ = database::queries::ci_runs::cancel_run_detailed(
                connection,
                other_run_id,
                database::types::RunCancelReason::UserRequested,
            )
            .await?;
            Ok(())
        })
        .await
        .unwrap();

        let secret: crate::github::WebhookSecret = SECRET.parse().unwrap();
        let trusted = crate::github::TrustedSenders::default_owner();

        let untrusted_payload = serde_json::to_vec(&serde_json::json!({
            "action": "rerequested",
            "check_run": { "id": 9401, "head_sha": HEAD_SHA },
            "repository": {
                "id": 5003,
                "html_url": "https://github.com/lorenzolfm/garimpo",
            },
            "sender": { "login": "stranger" },
        }))
        .unwrap();
        let untrusted_sig = sign_test_webhook(SECRET, &untrusted_payload);
        let untrusted_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-untrusted"),
            Some("check_run"),
            Some(&untrusted_sig),
            &untrusted_payload,
        )
        .await
        .unwrap();
        assert!(matches!(untrusted_outcome, crate::github::IngestWebhookOutcome::Rejected { .. }));

        let succeeded_payload = serde_json::to_vec(&serde_json::json!({
            "action": "rerequested",
            "check_run": { "id": 9401, "head_sha": HEAD_SHA },
            "repository": {
                "id": 5003,
                "html_url": "https://github.com/lorenzolfm/garimpo",
            },
            "sender": { "login": "lorenzolfm" },
        }))
        .unwrap();
        let succeeded_sig = sign_test_webhook(SECRET, &succeeded_payload);
        let succeeded_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-already-succeeded"),
            Some("check_run"),
            Some(&succeeded_sig),
            &succeeded_payload,
        )
        .await
        .unwrap();
        assert!(matches!(succeeded_outcome, crate::github::IngestWebhookOutcome::Ignored { .. }));

        let cross_project_payload = serde_json::to_vec(&serde_json::json!({
            "action": "rerequested",
            "check_run": { "id": 9402, "head_sha": HEAD_SHA },
            "repository": {
                "id": 5003,
                "html_url": "https://github.com/lorenzolfm/garimpo",
            },
            "sender": { "login": "lorenzolfm" },
        }))
        .unwrap();
        let cross_project_sig = sign_test_webhook(SECRET, &cross_project_payload);
        let cross_project_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-cross-project"),
            Some("check_run"),
            Some(&cross_project_sig),
            &cross_project_payload,
        )
        .await
        .unwrap();
        assert!(matches!(
            cross_project_outcome,
            crate::github::IngestWebhookOutcome::Ignored { .. }
        ));

        let unknown_suite_payload = serde_json::to_vec(&serde_json::json!({
            "action": "rerequested",
            "check_suite": { "id": 888, "head_sha": OTHER_SHA },
            "repository": {
                "id": 5003,
                "html_url": "https://github.com/lorenzolfm/garimpo",
            },
            "sender": { "login": "lorenzolfm" },
        }))
        .unwrap();
        let unknown_suite_sig = sign_test_webhook(SECRET, &unknown_suite_payload);
        let unknown_suite_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-unknown-suite"),
            Some("check_suite"),
            Some(&unknown_suite_sig),
            &unknown_suite_payload,
        )
        .await
        .unwrap();
        assert!(matches!(
            unknown_suite_outcome,
            crate::github::IngestWebhookOutcome::Ignored { .. }
        ));

        let completed_payload = serde_json::to_vec(&serde_json::json!({
            "action": "completed",
            "check_run": { "id": 9401, "head_sha": HEAD_SHA },
            "repository": {
                "id": 5003,
                "html_url": "https://github.com/lorenzolfm/garimpo",
            },
            "sender": { "login": "lorenzolfm" },
        }))
        .unwrap();
        let completed_sig = sign_test_webhook(SECRET, &completed_payload);
        let completed_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-completed-ignored"),
            Some("check_run"),
            Some(&completed_sig),
            &completed_payload,
        )
        .await
        .unwrap();
        assert!(matches!(completed_outcome, crate::github::IngestWebhookOutcome::Ignored { .. }));

        let crate::ci_runs::GetRunOutcome::Found(detail) =
            crate::ci_runs::get_run(&pool, succeeded_run_id).await.unwrap()
        else {
            panic!("succeeded run must still exist");
        };
        assert!(matches!(
            detail.run.lifecycle,
            database::queries::ci_runs::RunLifecycle::Succeeded { .. }
        ));
    }

    async fn listed_deliveries(
        pool: &database::Pool,
        filter: &database::queries::github_webhook_deliveries::WebhookDeliveryFilter,
    ) -> database::queries::github_webhook_deliveries::WebhookDeliveryPage {
        let outcome = crate::github::list_webhook_deliveries(pool, filter).await.unwrap();
        let database::queries::github_webhook_deliveries::ListDeliveriesOutcome::Listed(page) =
            outcome
        else {
            panic!("the cursor must name a delivery");
        };
        page
    }

    fn push_payload(repo_id: i64, before: Option<&str>, head: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "ref": "refs/heads/main",
            "before": before,
            "after": head,
            "sender": { "login": "lorenzolfm" },
            "repository": {
                "id": repo_id, "html_url": "https://github.com/lorenzolfm/garimpo"
            }
        }))
        .unwrap()
    }

    async fn deliver(
        pool: &database::Pool,
        delivery_id: &str,
        payload: &[u8],
    ) -> crate::github::IngestWebhookOutcome {
        const SECRET: &str = "webhook-secret";
        crate::github::ingest_github_webhook(
            pool,
            &SECRET.parse().unwrap(),
            &crate::github::TrustedSenders::default_owner(),
            Some(delivery_id),
            Some("push"),
            Some(&sign_test_webhook(SECRET, payload)),
            payload,
        )
        .await
        .unwrap()
    }

    #[test]
    fn unverified_record_window_caps_each_minute() {
        let start = std::time::Instant::now();
        let mut window = crate::github::UnverifiedRecordWindow::new();
        for _ in 0..crate::github::UNVERIFIED_DELIVERY_RECORDS_PER_MINUTE {
            assert!(window.admit(start));
        }
        assert!(!window.admit(start));
        assert!(!window.admit(start + std::time::Duration::from_secs(59)));
        assert!(window.admit(start + std::time::Duration::from_secs(60)));
    }

    #[test]
    fn metadata_text_drops_what_postgres_text_cannot_hold() {
        assert_eq!(crate::github::metadata_text("opened").as_deref(), Some("opened"));
        assert_eq!(crate::github::metadata_text(""), None);
        assert_eq!(crate::github::metadata_text("a\0b"), None);
        let max = crate::github::WEBHOOK_METADATA_BYTES_MAX;
        assert!(crate::github::metadata_text(&"a".repeat(max)).is_some());
        assert!(crate::github::metadata_text(&"a".repeat(max + 1)).is_none());
    }

    #[tokio::test]
    async fn malformed_delivery_leaves_its_id_free_for_a_redelivery() {
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let _project = setup_webhook_project(&pool, "garimpo", "garimpo", 500, None).await;

        for _ in 0..2 {
            let refused = deliver(&pool, "delivery-retried", b"{not-json").await;
            assert!(matches!(refused, crate::github::IngestWebhookOutcome::BadRequest(_)));
        }
        let filter = database::queries::github_webhook_deliveries::WebhookDeliveryFilter {
            scope: database::queries::github_webhook_deliveries::WebhookDeliveryScope::Unmatched,
            status: Some(database::types::WebhookDeliveryStatus::BadRequest),
            event_name: None,
            limit: 1,
            before_delivery_id: None,
        };
        let first = listed_deliveries(&pool, &filter).await;
        assert_eq!(first.deliveries.len(), 1);
        assert!(first.deliveries[0].reason.as_deref().unwrap().contains("delivery-retried"));
        let older = listed_deliveries(
            &pool,
            &database::queries::github_webhook_deliveries::WebhookDeliveryFilter {
                before_delivery_id: first.next_before_delivery_id,
                ..filter.clone()
            },
        )
        .await;
        assert_eq!(older.deliveries.len(), 1);
        assert_ne!(older.deliveries[0].delivery_id, first.deliveries[0].delivery_id);
        assert!(older.next_before_delivery_id.is_none());

        let absent = crate::github::list_webhook_deliveries(
            &pool,
            &database::queries::github_webhook_deliveries::WebhookDeliveryFilter {
                before_delivery_id: Some(
                    database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
                        "absent",
                    )
                    .unwrap(),
                ),
                ..filter
            },
        )
        .await
        .unwrap();
        assert_eq!(
            absent,
            database::queries::github_webhook_deliveries::ListDeliveriesOutcome::CursorNotFound
        );

        let payload = push_payload(500, None, &"d".repeat(40));
        let accepted = deliver(&pool, "delivery-retried", &payload).await;
        assert!(matches!(accepted, crate::github::IngestWebhookOutcome::Accepted(_)));
    }

    #[tokio::test]
    async fn replaying_a_push_older_than_the_ref_keeps_the_newer_run() {
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let _project = setup_webhook_project(&pool, "garimpo", "garimpo", 600, None).await;
        let trusted = crate::github::TrustedSenders::default_owner();
        let heads = ["1", "2", "3"].map(|digit| digit.repeat(40));
        let mut before = None;
        let mut newest = None;
        for (index, head) in heads.iter().enumerate() {
            let payload = push_payload(600, before, head);
            let outcome = deliver(&pool, &format!("push-{index}"), &payload).await;
            let crate::github::IngestWebhookOutcome::Accepted(accepted) = outcome else {
                panic!("expected accepted, got {outcome:?}");
            };
            newest = Some(accepted.run_id);
            before = Some(head.as_str());
        }

        let mut source =
            database::queries::github_webhook_deliveries::WebhookDeliveryId::parse("push-0")
                .unwrap();
        for _ in 0..2 {
            let crate::github::ReplayWebhookDeliveryOutcome::Replayed(replayed) =
                crate::github::replay_webhook_delivery(&pool, &trusted, &source).await.unwrap()
            else {
                panic!("expected a recorded replay");
            };
            assert_eq!(replayed.status, Some(database::types::WebhookDeliveryStatus::Ignored));
            assert!(replayed.reason.as_deref().unwrap().contains(&heads[2]));
            assert_eq!(
                replayed
                    .replayed_from_delivery_id
                    .as_ref()
                    .map(database::queries::github_webhook_deliveries::WebhookDeliveryId::as_str),
                Some("push-0")
            );
            source = replayed.delivery_id;
        }
        let newest = newest.unwrap();
        let run = pool
            .read(async move |connection| {
                database::queries::ci_runs::get_run(connection, newest).await
            })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.run.lifecycle.state(), database::types::RunState::Pending);
    }

    #[tokio::test]
    async fn stale_unverified_deliveries_are_deleted_and_verified_ones_stay() {
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        for rejection in [
            crate::github::UnverifiedRejection::InvalidSignature,
            crate::github::UnverifiedRejection::BadRequest,
        ] {
            crate::github::record_unverified_webhook_rejection(
                &pool,
                Some("push"),
                rejection,
                "refused",
            )
            .await;
        }
        let verified = deliver(&pool, "delivery-malformed", b"{not-json").await;
        assert!(matches!(verified, crate::github::IngestWebhookOutcome::BadRequest(_)));
        assert_eq!(crate::github::delete_stale_unverified_deliveries(&pool).await.unwrap(), 0);

        let (client, connection) =
            tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        client
            .execute(
                "UPDATE github_webhook_deliveries SET received_at = NOW() - INTERVAL '8 days'",
                &[],
            )
            .await
            .unwrap();
        assert_eq!(crate::github::delete_stale_unverified_deliveries(&pool).await.unwrap(), 2);
        let kept: i64 = client
            .query_one("SELECT count(*) FROM github_webhook_deliveries", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(kept, 1);
    }

    #[tokio::test]
    async fn webhook_delivery_log_records_every_outcome_and_never_stores_unverified_payloads() {
        const SECRET: &str = "webhook-secret";
        const HEAD_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let project = setup_webhook_project(&pool, "garimpo", "garimpo", 200, None).await;
        let secret = SECRET.parse().unwrap();
        let trusted = crate::github::TrustedSenders::default_owner();

        let valid_payload = serde_json::to_vec(&serde_json::json!({
            "ref": "refs/heads/main",
            "after": HEAD_SHA,
            "sender": { "login": "lorenzolfm" },
            "repository": { "id": 200, "html_url": "https://github.com/lorenzolfm/garimpo" }
        }))
        .unwrap();
        let bad_sig_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("attacker-delivery-id"),
            Some("push"),
            Some("sha256=0000000000000000000000000000000000000000000000000000000000000000"),
            &valid_payload,
        )
        .await
        .unwrap();
        assert!(matches!(
            bad_sig_outcome,
            crate::github::IngestWebhookOutcome::InvalidSignature(_)
        ));

        let malformed_body = b"{not-json";
        let malformed_sig = sign_test_webhook(SECRET, malformed_body);
        let malformed_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-malformed"),
            Some("push"),
            Some(&malformed_sig),
            malformed_body,
        )
        .await
        .unwrap();
        assert!(matches!(malformed_outcome, crate::github::IngestWebhookOutcome::BadRequest(_)));

        let unregistered_payload = serde_json::to_vec(&serde_json::json!({
            "ref": "refs/heads/main",
            "after": HEAD_SHA,
            "sender": { "login": "lorenzolfm" },
            "repository": { "id": 999, "html_url": "https://github.com/lorenzolfm/unknown" }
        }))
        .unwrap();
        let unregistered_sig = sign_test_webhook(SECRET, &unregistered_payload);
        let unregistered_outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-unregistered"),
            Some("push"),
            Some(&unregistered_sig),
            &unregistered_payload,
        )
        .await
        .unwrap();
        assert!(matches!(
            unregistered_outcome,
            crate::github::IngestWebhookOutcome::Rejected { .. }
        ));

        let valid_sig = sign_test_webhook(SECRET, &valid_payload);
        let accepted = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-accepted"),
            Some("push"),
            Some(&valid_sig),
            &valid_payload,
        )
        .await
        .unwrap();
        let crate::github::IngestWebhookOutcome::Accepted(accepted) = accepted else {
            panic!("expected accepted, got {accepted:?}");
        };

        let duplicate = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-accepted"),
            Some("push"),
            Some(&valid_sig),
            &valid_payload,
        )
        .await
        .unwrap();
        assert!(matches!(duplicate, crate::github::IngestWebhookOutcome::Duplicate { .. }));

        let deduplicated = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-dedup"),
            Some("push"),
            Some(&valid_sig),
            &valid_payload,
        )
        .await
        .unwrap();
        assert!(matches!(deduplicated, crate::github::IngestWebhookOutcome::Deduplicated { .. }));

        let rejected_payload = serde_json::to_vec(&serde_json::json!({
            "ref": "refs/heads/main",
            "after": HEAD_SHA,
            "sender": { "login": "outsider" },
            "repository": { "id": 200, "html_url": "https://github.com/lorenzolfm/garimpo" }
        }))
        .unwrap();
        let rejected_sig = sign_test_webhook(SECRET, &rejected_payload);
        let rejected = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-rejected"),
            Some("push"),
            Some(&rejected_sig),
            &rejected_payload,
        )
        .await
        .unwrap();
        assert!(matches!(rejected, crate::github::IngestWebhookOutcome::Rejected { .. }));

        let unmatched = listed_deliveries(
            &pool,
            &database::queries::github_webhook_deliveries::WebhookDeliveryFilter {
                scope:
                    database::queries::github_webhook_deliveries::WebhookDeliveryScope::Unmatched,
                status: None,
                event_name: None,
                limit: 20,
                before_delivery_id: None,
            },
        )
        .await;
        assert_eq!(unmatched.deliveries.len(), 3);
        let invalid_row = unmatched
            .deliveries
            .iter()
            .find(|item| {
                item.status == Some(database::types::WebhookDeliveryStatus::InvalidSignature)
            })
            .expect("invalid_signature row must exist");
        assert_ne!(invalid_row.delivery_id.as_str(), "attacker-delivery-id");
        assert!(!invalid_row.payload_available);
        assert!(invalid_row.payload_bytes.is_none());
        let crate::github::GetWebhookDeliveryOutcome::Found(invalid_detail) =
            crate::github::get_webhook_delivery(&pool, &invalid_row.delivery_id).await.unwrap()
        else {
            panic!("invalid_signature detail must exist");
        };
        assert!(invalid_detail.payload.is_none());

        let unregistered_row = unmatched
            .deliveries
            .iter()
            .find(|item| item.delivery_id.as_str() == "delivery-unregistered")
            .expect("unregistered row must exist");
        assert_eq!(unregistered_row.github_repo_id.map(|id| *id), Some(999));
        assert!(unregistered_row.payload_available);

        let project_rows = listed_deliveries(
            &pool,
            &database::queries::github_webhook_deliveries::WebhookDeliveryFilter {
                scope: database::queries::github_webhook_deliveries::WebhookDeliveryScope::Project(
                    project.id,
                ),
                status: None,
                event_name: None,
                limit: 20,
                before_delivery_id: None,
            },
        )
        .await;
        assert_eq!(project_rows.deliveries.len(), 4);
        let accepted_row = project_rows
            .deliveries
            .iter()
            .find(|item| item.delivery_id.as_str() == "delivery-accepted")
            .expect("accepted row must exist");
        assert_eq!(accepted_row.status, Some(database::types::WebhookDeliveryStatus::Accepted));
        assert_eq!(accepted_row.run_id, Some(accepted.run_id));
        assert_eq!(accepted_row.job_id, Some(accepted.job_id));
        assert_eq!(accepted_row.actor.as_deref(), Some("lorenzolfm"));
        assert_eq!(accepted_row.ref_name.as_deref(), Some("refs/heads/main"));
        assert!(accepted_row.payload_available);
        assert!(
            project_rows
                .deliveries
                .iter()
                .any(|item| item.status == Some(database::types::WebhookDeliveryStatus::Duplicate))
        );
        assert!(project_rows.deliveries.iter().any(|item| {
            item.status == Some(database::types::WebhookDeliveryStatus::Deduplicated)
        }));
        assert!(
            project_rows
                .deliveries
                .iter()
                .any(|item| item.status == Some(database::types::WebhookDeliveryStatus::Rejected))
        );
    }

    #[tokio::test]
    async fn webhook_delivery_replay_re_evaluates_after_config_fix_and_links_origin() {
        const SECRET: &str = "webhook-secret";
        const HEAD_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let project = setup_webhook_project(&pool, "garimpo", "garimpo", 300, None).await;
        let secret = SECRET.parse().unwrap();
        let trusted = crate::github::TrustedSenders::default_owner();

        let payload = serde_json::to_vec(&serde_json::json!({
            "ref": "refs/heads/release/1.0",
            "after": HEAD_SHA,
            "sender": { "login": "lorenzolfm" },
            "repository": { "id": 300, "html_url": "https://github.com/lorenzolfm/garimpo" }
        }))
        .unwrap();
        let sig = sign_test_webhook(SECRET, &payload);
        let ignored = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-release-ignored"),
            Some("push"),
            Some(&sig),
            &payload,
        )
        .await
        .unwrap();
        assert!(matches!(ignored, crate::github::IngestWebhookOutcome::Ignored { .. }));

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
        let config = database::types::ConfigToml::try_from(synced_toml).unwrap();
        pool.write(async |connection| {
            database::queries::projects::save_synced_config(connection, project.id, &config).await
        })
        .await
        .unwrap();

        let origin_id = database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
            "delivery-release-ignored",
        )
        .unwrap();
        let crate::github::ReplayWebhookDeliveryOutcome::Replayed(replayed) =
            crate::github::replay_webhook_delivery(&pool, &trusted, &origin_id).await.unwrap()
        else {
            panic!("expected replay to succeed");
        };
        assert!(replayed.delivery_id.as_str().starts_with("replay-"));
        assert_eq!(
            replayed
                .replayed_from_delivery_id
                .as_ref()
                .map(database::queries::github_webhook_deliveries::WebhookDeliveryId::as_str),
            Some("delivery-release-ignored")
        );
        assert_eq!(replayed.status, Some(database::types::WebhookDeliveryStatus::Accepted));
        assert!(replayed.run_id.is_some());
        assert!(replayed.job_id.is_some());

        let crate::github::ReplayWebhookDeliveryOutcome::Replayed(second_replay) =
            crate::github::replay_webhook_delivery(&pool, &trusted, &origin_id).await.unwrap()
        else {
            panic!("expected second replay to deduplicate");
        };
        assert_eq!(
            second_replay.status,
            Some(database::types::WebhookDeliveryStatus::Deduplicated)
        );
        assert_eq!(second_replay.deduplicated_run_id, replayed.run_id);
    }

    #[tokio::test]
    async fn webhook_payload_pruning_clears_expired_payloads_and_blocks_replay() {
        const SECRET: &str = "webhook-secret";
        const HEAD_SHA: &str = "cccccccccccccccccccccccccccccccccccccccc";
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let pool =
            database::testing::pool(test_db.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
                .unwrap();
        let _project = setup_webhook_project(&pool, "garimpo", "garimpo", 400, None).await;
        let secret = SECRET.parse().unwrap();
        let trusted = crate::github::TrustedSenders::default_owner();

        let payload = serde_json::to_vec(&serde_json::json!({
            "ref": "refs/heads/main",
            "after": HEAD_SHA,
            "sender": { "login": "lorenzolfm" },
            "repository": { "id": 400, "html_url": "https://github.com/lorenzolfm/garimpo" }
        }))
        .unwrap();
        let sig = sign_test_webhook(SECRET, &payload);
        let outcome = crate::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some("delivery-to-expire"),
            Some("push"),
            Some(&sig),
            &payload,
        )
        .await
        .unwrap();
        assert!(matches!(outcome, crate::github::IngestWebhookOutcome::Accepted(_)));

        let (client, connection) =
            tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        client
            .execute(
                "UPDATE github_webhook_deliveries \
                 SET payload_expires_at = NOW() - INTERVAL '1 hour' \
                 WHERE delivery_id = 'delivery-to-expire'",
                &[],
            )
            .await
            .unwrap();

        let pruned = crate::github::prune_expired_webhook_payloads(&pool).await.unwrap();
        assert_eq!(pruned.pruned_count, 1);

        let expire_id = database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
            "delivery-to-expire",
        )
        .unwrap();
        let crate::github::GetWebhookDeliveryOutcome::Found(detail) =
            crate::github::get_webhook_delivery(&pool, &expire_id).await.unwrap()
        else {
            panic!("pruned delivery metadata must remain");
        };
        assert!(!detail.summary.payload_available);
        assert!(detail.summary.payload_expired);
        assert!(detail.summary.payload_bytes.is_some());
        assert!(detail.payload.is_none());

        let replay_expired =
            crate::github::replay_webhook_delivery(&pool, &trusted, &expire_id).await.unwrap();
        assert!(matches!(
            replay_expired,
            crate::github::ReplayWebhookDeliveryOutcome::PayloadExpired
        ));
    }
}
