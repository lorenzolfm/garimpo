mod before_merge;
pub mod client;
pub mod jwt;
mod machine_minutes;

pub use crate::github::client::ApiBaseUrl;
pub use crate::github::client::CHECK_RUN_ANNOTATIONS_PER_REQUEST_MAX;
pub use crate::github::client::CheckRunAnnotation;
pub use crate::github::client::CheckRunAnnotationLevel;
pub use crate::github::client::CheckRunOutput;
pub use crate::github::client::CheckRunState;
pub use crate::github::client::Client;
pub use crate::github::client::CreateCheckRunRequest;
pub use crate::github::client::CreatedCheckRun;
pub use crate::github::client::DEFAULT_API_BASE_URL;
pub use crate::github::client::DetailsBaseUrl;
pub use crate::github::client::GithubError;
pub use crate::github::client::PullRequestFetch;
pub use crate::github::client::PullRequestLookup;
pub use crate::github::client::PullRequestSnapshot;
pub use crate::github::client::PullRequestState;
pub use crate::github::client::RepoFileFetch;
pub use crate::github::client::RepoFileLookup;
pub use crate::github::client::RepoIdLookup;
pub use crate::github::client::RepoInstallation;
pub use crate::github::client::UpdateCheckRunRequest;
pub use crate::github::jwt::AppPrivateKey;
pub use crate::github::jwt::JwtError;

const CHECK_RUN_ANNOTATIONS_MAX: usize = 100;
const CHECK_RUN_ANNOTATION_PATH_BYTES_MAX: usize = 512;
const CHECK_RUN_ANNOTATION_MESSAGE_BYTES_MAX: usize = 1_024;
const CHECK_RUN_ANNOTATION_TITLE_BYTES_MAX: usize = 256;

const CHECK_RUN_FOLLOWUPS_WITHIN: std::time::Duration = std::time::Duration::from_secs(9);
const CHECK_RUN_OUTPUT_REJECTED_STATUS: u16 = 422;

const _: () = assert!(
    CHECK_RUN_FOLLOWUPS_WITHIN.as_millis() < database::queries::outbox::HANDLING_MAX.as_millis()
);
const _: () = assert!(CHECK_RUN_ANNOTATIONS_MAX > 0);
const _: () = assert!(CHECK_RUN_ANNOTATION_PATH_BYTES_MAX > 0);
const _: () = assert!(CHECK_RUN_ANNOTATION_MESSAGE_BYTES_MAX > 0);
const _: () = assert!(CHECK_RUN_ANNOTATION_TITLE_BYTES_MAX > 0);

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn normalize_annotation_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("://")
        || trimmed.bytes().any(|byte| byte.is_ascii_control())
    {
        return None;
    }
    let replaced = trimmed.replace('\\', "/");
    let mut normalized = replaced.as_str();
    while let Some(stripped) = normalized.strip_prefix("./") {
        normalized = stripped;
    }
    if normalized.is_empty()
        || normalized.len() > CHECK_RUN_ANNOTATION_PATH_BYTES_MAX
        || normalized.starts_with('/')
        || has_windows_drive_prefix(normalized)
    {
        return None;
    }
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return None;
        }
    }
    Some(normalized.to_owned())
}

fn truncate_annotation_text(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let boundary = input.floor_char_boundary(max_bytes);
    input[..boundary].to_owned()
}

fn validate_annotation(
    raw: &crate::github::client::CheckRunAnnotation,
) -> Option<crate::github::client::CheckRunAnnotation> {
    let path = normalize_annotation_path(&raw.path)?;
    if raw.start_line == 0 || raw.end_line < raw.start_line {
        return None;
    }
    let trimmed_message = raw.message.trim();
    if trimmed_message.is_empty() {
        return None;
    }
    let message = truncate_annotation_text(trimmed_message, CHECK_RUN_ANNOTATION_MESSAGE_BYTES_MAX);
    let title = raw
        .title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| truncate_annotation_text(value, CHECK_RUN_ANNOTATION_TITLE_BYTES_MAX));
    let (start_column, end_column) = if raw.start_line == raw.end_line {
        match raw.start_column.filter(|&col| col > 0) {
            Some(start_col) => {
                let end_col = raw.end_column.filter(|&col| col >= start_col);
                (Some(start_col), end_col)
            },
            None => (None, None),
        }
    } else {
        (None, None)
    };
    Some(crate::github::client::CheckRunAnnotation {
        path,
        start_line: raw.start_line,
        end_line: raw.end_line,
        start_column,
        end_column,
        annotation_level: raw.annotation_level,
        message,
        title,
    })
}

fn parse_validated_annotations(
    summary_json: &serde_json::Value,
) -> Vec<crate::github::client::CheckRunAnnotation> {
    let Some(items) = summary_json.get("annotations").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut validated = Vec::new();
    for item in items {
        if validated.len() >= CHECK_RUN_ANNOTATIONS_MAX {
            break;
        }
        let Ok(parsed) =
            serde_json::from_value::<crate::github::client::CheckRunAnnotation>(item.clone())
        else {
            continue;
        };
        if let Some(clean) = validate_annotation(&parsed) {
            validated.push(clean);
        }
    }
    assert!(validated.len() <= CHECK_RUN_ANNOTATIONS_MAX);
    validated
}

fn split_annotation_batches(
    annotations: &[crate::github::client::CheckRunAnnotation],
) -> (
    Option<Vec<crate::github::client::CheckRunAnnotation>>,
    Vec<Vec<crate::github::client::CheckRunAnnotation>>,
) {
    if annotations.is_empty() {
        return (None, Vec::new());
    }
    let mut iter = annotations.chunks(crate::github::client::CHECK_RUN_ANNOTATIONS_PER_REQUEST_MAX);
    let first = iter.next().map(<[crate::github::client::CheckRunAnnotation]>::to_vec);
    let rest = iter.map(<[crate::github::client::CheckRunAnnotation]>::to_vec).collect();
    (first, rest)
}

#[derive(Clone, Copy)]
struct SentCheckRun {
    check_run_id: database::types::PositiveBigint,
    needs_persist: bool,
    refreshed_installation_id: Option<database::types::PositiveBigint>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckRunTargetState {
    Known(database::types::PositiveBigint),
    CreateNew,
    ReconcileOrCreate,
}

impl CheckRunTargetState {
    const fn for_delivery(
        existing: Option<database::types::PositiveBigint>,
        reconcile_if_missing: bool,
    ) -> Self {
        match existing {
            Some(check_run_id) => Self::Known(check_run_id),
            None if reconcile_if_missing => Self::ReconcileOrCreate,
            None => Self::CreateNew,
        }
    }
}

fn external_id(target: features::github::CheckRunTarget) -> String {
    match target {
        features::github::CheckRunTarget::Job(job_id) => (*job_id).to_string(),
        features::github::CheckRunTarget::Run(run_id) => format!("run-{}", *run_id),
        features::github::CheckRunTarget::MachineMinutes(run_id) => {
            format!("machine-minutes-{}", *run_id)
        },
    }
}

async fn send_check_run(
    github: &crate::github::Client,
    project: &database::queries::ci_projects::Project,
    external_id: String,
    head_sha: &database::types::Commit,
    target_state: CheckRunTargetState,
    request: &crate::github::client::UpdateCheckRunRequest,
) -> Result<SentCheckRun, crate::github::client::GithubError> {
    let mut installation_id = project.installation_id;
    let owner = &project.github_owner;
    let repo = &project.github_repo;
    let mut listed_refreshed = None;
    match target_state {
        CheckRunTargetState::Known(check_run_id) => {
            let refreshed_installation_id = github
                .update_check_run(installation_id, owner, repo, check_run_id, request)
                .await?;
            return Ok(SentCheckRun {
                check_run_id,
                needs_persist: false,
                refreshed_installation_id,
            });
        },
        CheckRunTargetState::ReconcileOrCreate => {
            let listed = github
                .list_commit_check_runs(installation_id, owner, repo, head_sha, &request.name)
                .await?;
            if let Some(fresh_id) = listed.refreshed_installation_id {
                installation_id = Some(fresh_id);
                listed_refreshed = Some(fresh_id);
            }
            if let Some(found) = listed
                .check_runs
                .into_iter()
                .filter(|run| run.external_id.as_deref() == Some(external_id.as_str()))
                .max_by_key(|run| *run.id)
            {
                let updated_refreshed = github
                    .update_check_run(installation_id, owner, repo, found.id, request)
                    .await?;
                return Ok(SentCheckRun {
                    check_run_id: found.id,
                    needs_persist: true,
                    refreshed_installation_id: updated_refreshed.or(listed_refreshed),
                });
            }
        },
        CheckRunTargetState::CreateNew => {},
    }
    let request = crate::github::client::CreateCheckRunRequest {
        name: request.name.clone(),
        head_sha: head_sha.as_str().to_owned(),
        external_id,
        details_url: request.details_url.clone(),
        state: request.state.clone(),
        output: request.output.clone(),
    };
    let crate::github::client::CreatedCheckRun { check_run_id, refreshed_installation_id } =
        github.create_check_run(installation_id, owner, repo, &request).await?;
    Ok(SentCheckRun {
        check_run_id,
        needs_persist: true,
        refreshed_installation_id: refreshed_installation_id.or(listed_refreshed),
    })
}

async fn dispatch_followup_annotation_batches(
    github: &crate::github::Client,
    installation_id: Option<database::types::PositiveBigint>,
    check_context: &database::queries::ci_runs::JobCheckContext,
    check_run_id: database::types::PositiveBigint,
    mut request: crate::github::client::UpdateCheckRunRequest,
    remaining_batches: Vec<Vec<crate::github::client::CheckRunAnnotation>>,
    outbox_id: database::queries::outbox::MessageId,
    deadline: tokio::time::Instant,
) {
    let owner = &check_context.project.github_owner;
    let repo = &check_context.project.github_repo;
    let mut effective_installation_id = installation_id;
    for (batch_index, batch) in remaining_batches.into_iter().enumerate() {
        request.output.annotations = Some(batch);
        let sent = tokio::time::timeout_at(
            deadline,
            github.update_check_run(effective_installation_id, owner, repo, check_run_id, &request),
        )
        .await
        .unwrap_or(Err(crate::github::client::GithubError::Timeout));
        match sent {
            Ok(refreshed) => {
                if let Some(fresh_id) = refreshed {
                    effective_installation_id = Some(fresh_id);
                }
            },
            Err(error) => {
                tracing::warn!(
                    outbox_id = *outbox_id,
                    job_id = *check_context.job.id,
                    check_run_id = *check_run_id,
                    batch_index,
                    %error,
                    "failed to send follow-up check run annotation batch; preserving completed \
                     check run"
                );
                break;
            },
        }
    }
}

fn format_rfc3339(at: time::OffsetDateTime) -> String {
    at.to_offset(time::UtcOffset::UTC)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|error| unreachable!("OffsetDateTime always formats as RFC3339: {error}"))
}

#[derive(Clone, Copy)]
enum RawCheckRunState {
    Queued {
        created_at: time::OffsetDateTime,
    },
    InProgress {
        started_at: time::OffsetDateTime,
    },
    Completed {
        started_at: Option<time::OffsetDateTime>,
        finished_at: time::OffsetDateTime,
        conclusion: features::github::CheckRunConclusion,
    },
}

fn terminal_timestamps(
    lifecycle: &database::queries::ci_runs::JobLifecycle,
) -> Option<(Option<time::OffsetDateTime>, time::OffsetDateTime)> {
    let (started_at, finished_at) = match lifecycle {
        database::queries::ci_runs::JobLifecycle::Queued { .. }
        | database::queries::ci_runs::JobLifecycle::Leased { .. }
        | database::queries::ci_runs::JobLifecycle::Running { .. }
        | database::queries::ci_runs::JobLifecycle::Stopping { .. } => return None,
        database::queries::ci_runs::JobLifecycle::Succeeded { started_at, finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::Crashed { started_at, finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::Incomplete {
            started_at, finished_at, ..
        } => (Some(*started_at), *finished_at),
        database::queries::ci_runs::JobLifecycle::Refused { finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::Reused { finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::Skipped { finished_at, .. } => {
            (None, *finished_at)
        },
        database::queries::ci_runs::JobLifecycle::Failed { started_at, finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::WorkerLost {
            started_at, finished_at, ..
        }
        | database::queries::ci_runs::JobLifecycle::Cancelled { started_at, finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::TimedOut { started_at, finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::Preempted { started_at, finished_at, .. } => {
            (*started_at, *finished_at)
        },
    };
    if let Some(started) = started_at {
        assert!(finished_at >= started, "job finished_at must not precede started_at");
    }
    Some((started_at, finished_at))
}

fn assert_shadow_check_state(
    mode: database::types::ProjectMode,
    state: &crate::github::client::CheckRunState,
) {
    if mode.is_shadow() {
        assert!(
            matches!(
                state,
                crate::github::client::CheckRunState::Completed {
                    conclusion: features::github::CheckRunConclusion::Neutral,
                    ..
                }
            ),
            "shadow projects must only report completed/neutral check runs, got {state:?}"
        );
    }
}

fn check_run_state_for_mode(
    mode: database::types::ProjectMode,
    raw: RawCheckRunState,
) -> crate::github::client::CheckRunState {
    if let RawCheckRunState::Completed { started_at: Some(started), finished_at, .. } = raw {
        assert!(finished_at >= started, "check run finished_at must not precede started_at");
    }
    let state = match mode {
        database::types::ProjectMode::Gate => match raw {
            RawCheckRunState::Queued { .. } => crate::github::client::CheckRunState::Queued,
            RawCheckRunState::InProgress { started_at } => {
                crate::github::client::CheckRunState::InProgress {
                    started_at: Some(format_rfc3339(started_at)),
                }
            },
            RawCheckRunState::Completed { started_at, finished_at, conclusion } => {
                crate::github::client::CheckRunState::Completed {
                    started_at: started_at.map(format_rfc3339),
                    completed_at: format_rfc3339(finished_at),
                    conclusion,
                }
            },
        },
        database::types::ProjectMode::Shadow => match raw {
            RawCheckRunState::Queued { created_at: at }
            | RawCheckRunState::InProgress { started_at: at } => {
                let formatted = format_rfc3339(at);
                crate::github::client::CheckRunState::Completed {
                    started_at: Some(formatted.clone()),
                    completed_at: formatted,
                    conclusion: features::github::CheckRunConclusion::Neutral,
                }
            },
            RawCheckRunState::Completed { started_at, finished_at, .. } => {
                crate::github::client::CheckRunState::Completed {
                    started_at: started_at.map(format_rfc3339),
                    completed_at: format_rfc3339(finished_at),
                    conclusion: features::github::CheckRunConclusion::Neutral,
                }
            },
        },
    };
    assert_shadow_check_state(mode, &state);
    state
}

fn terminal_run_info(
    lifecycle: &database::queries::ci_runs::RunLifecycle,
) -> Option<(
    features::github::CheckRunConclusion,
    Option<time::OffsetDateTime>,
    time::OffsetDateTime,
)> {
    let conclusion = features::github::run_conclusion_for(lifecycle)?;
    match lifecycle {
        database::queries::ci_runs::RunLifecycle::Held
        | database::queries::ci_runs::RunLifecycle::Pending
        | database::queries::ci_runs::RunLifecycle::Waiting { .. }
        | database::queries::ci_runs::RunLifecycle::Running { .. } => None,
        database::queries::ci_runs::RunLifecycle::Succeeded { started_at, finished_at }
        | database::queries::ci_runs::RunLifecycle::Failed { started_at, finished_at, .. } => {
            Some((conclusion, Some(*started_at), *finished_at))
        },
        database::queries::ci_runs::RunLifecycle::Cancelled { started_at, finished_at, .. } => {
            Some((conclusion, *started_at, *finished_at))
        },
    }
}

async fn handle_report_check_run(
    context: crate::outbox::Context,
    id: database::queries::outbox::MessageId,
    is_retry: bool,
    message: features::github::ReportCheckRun,
) -> Result<(), crate::outbox::Error> {
    let stage = message.stage();
    match message.target() {
        features::github::CheckRunTarget::Job(job_id) => {
            tracing::Span::current().record("job_id", *job_id);
        },
        features::github::CheckRunTarget::Run(run_id)
        | features::github::CheckRunTarget::MachineMinutes(run_id) => {
            tracing::Span::current().record("run_id", *run_id);
        },
    }
    let Some(github) = context.github else {
        tracing::warn!(
            outbox_id = *id,
            target = ?message.target(),
            ?stage,
            "skipping GitHub Check Run report because GitHub App is not configured"
        );
        return Ok(());
    };
    let followups_deadline = tokio::time::Instant::now() + CHECK_RUN_FOLLOWUPS_WITHIN;
    let pool = context.database.pool();
    let target = message.target();
    let target_guard = github.lock_check_run_target(target).await;
    let result = match target {
        features::github::CheckRunTarget::Job(job_id) => {
            handle_job_check_run(&pool, &github, id, job_id, stage, is_retry, followups_deadline)
                .await
        },
        features::github::CheckRunTarget::Run(run_id) => {
            handle_run_check_run(&pool, &github, id, run_id, stage, is_retry).await
        },
        features::github::CheckRunTarget::MachineMinutes(run_id) => {
            machine_minutes::report(&pool, &github, id, run_id, is_retry).await
        },
    };
    drop(target_guard);
    result
}

impl crate::outbox::Outside for features::github::ReportCheckRun {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        handle_report_check_run(context, id, false, message).await
    }

    async fn handle_attempt(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        tries: database::queries::outbox::Try,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        handle_report_check_run(context, id, tries.get() > 1, message).await
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoConfigSyncOutcome {
    Synced { targets: usize },
    NotFound,
    ProjectNotFound,
    ProjectDisabled,
    InvalidConfig(String),
}

pub async fn fetch_project_repo_config(
    github: &crate::github::client::Client,
    project: &database::queries::ci_projects::Project,
) -> Result<crate::github::client::RepoFileFetch, crate::github::client::GithubError> {
    github
        .fetch_repo_file(
            &project.github_owner,
            &project.github_repo,
            project.installation_id,
            features::github::REPO_CONFIG_PATH,
            &project.default_branch,
            features::github::REPO_CONFIG_BYTES_MAX,
        )
        .await
}

pub async fn clear_uninstalled_installation_id(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    expected_id: database::types::PositiveBigint,
) {
    let cleared = pool
        .write(async move |connection| {
            database::queries::ci_projects::update_project_installation_id(
                connection,
                project_id,
                Some(expected_id),
                None,
            )
            .await
        })
        .await;
    match cleared {
        Ok(database::queries::ci_projects::UpdateInstallationIdOutcome::Updated) => {
            tracing::info!(
                project_id = *project_id,
                "cleared installation ID for uninstalled GitHub App"
            );
        },
        Ok(database::queries::ci_projects::UpdateInstallationIdOutcome::Unchanged) => {
            tracing::debug!(
                project_id = *project_id,
                "skipped clearing installation ID because project changed concurrently"
            );
        },
        Err(error) => {
            tracing::warn!(
                project_id = *project_id,
                %error,
                "failed to clear installation ID for uninstalled GitHub App"
            );
        },
    }
}

pub async fn apply_fetched_project_repo_config(
    pool: &database::Pool,
    project: &database::queries::ci_projects::Project,
    fetched: crate::github::client::RepoFileFetch,
) -> Result<RepoConfigSyncOutcome, database::Error> {
    let raw_toml = match &fetched.file {
        crate::github::client::RepoFileLookup::Found(contents) => Some(contents.as_str()),
        crate::github::client::RepoFileLookup::NotFound => None,
    };
    let synced = features::projects::sync_repo_config_by_id(
        pool,
        project.id,
        project.installation_id,
        fetched.refreshed_installation_id,
        raw_toml,
    )
    .await?;
    let (outcome, installation_updated) = match synced {
        features::projects::SyncRepoConfigOutcome::Synced { targets, installation_updated } => {
            (RepoConfigSyncOutcome::Synced { targets }, installation_updated)
        },
        features::projects::SyncRepoConfigOutcome::NotFound { installation_updated } => {
            (RepoConfigSyncOutcome::NotFound, installation_updated)
        },
        features::projects::SyncRepoConfigOutcome::ProjectNotFound => {
            (RepoConfigSyncOutcome::ProjectNotFound, false)
        },
        features::projects::SyncRepoConfigOutcome::ProjectDisabled { installation_updated } => {
            (RepoConfigSyncOutcome::ProjectDisabled, installation_updated)
        },
        features::projects::SyncRepoConfigOutcome::InvalidConfig {
            reason,
            installation_updated,
        } => (RepoConfigSyncOutcome::InvalidConfig(reason), installation_updated),
    };
    if installation_updated {
        let Some(fresh_installation_id) = fetched.refreshed_installation_id else {
            unreachable!("installation_updated requires a refreshed installation_id");
        };
        tracing::info!(
            project_id = *project.id,
            slug = project.slug.as_str(),
            installation_id = *fresh_installation_id,
            "updated refreshed GitHub App installation ID after fetching garimpo.toml"
        );
    }
    Ok(outcome)
}

#[derive(Clone, Copy)]
struct InstallationIdUpdate {
    expected: Option<database::types::PositiveBigint>,
    next: database::types::PositiveBigint,
}

impl InstallationIdUpdate {
    fn new(
        expected: Option<database::types::PositiveBigint>,
        next: database::types::PositiveBigint,
    ) -> Option<Self> {
        if expected == Some(next) {
            return None;
        }
        Some(Self { expected, next })
    }
}

pub struct SyncProjectConfigPlan(SyncProjectConfigAction);

enum SyncProjectConfigAction {
    NoOp,
    ClearInstallationId {
        project_id: database::types::ProjectId,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        expected_installation_id: database::types::PositiveBigint,
    },
    UpdateInstallationId {
        project_id: database::types::ProjectId,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        update: InstallationIdUpdate,
    },
    RecordConfigError {
        project_id: database::types::ProjectId,
        slug: database::types::ProjectSlug,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        default_branch: database::types::NonEmptyText,
        expected_previous_config: Option<database::types::ConfigToml>,
        error: String,
        installation_update: Option<InstallationIdUpdate>,
    },
    ClearConfigError {
        project_id: database::types::ProjectId,
        slug: database::types::ProjectSlug,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        default_branch: database::types::NonEmptyText,
        expected_error_at: time::OffsetDateTime,
        installation_update: Option<InstallationIdUpdate>,
    },
    Apply {
        project_id: database::types::ProjectId,
        slug: database::types::ProjectSlug,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        default_branch: database::types::NonEmptyText,
        expected_previous_config: Option<database::types::ConfigToml>,
        prepared: features::projects::PreparedProjectConfig,
        installation_update: Option<InstallationIdUpdate>,
    },
}

async fn persist_refreshed_installation_id(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    update: InstallationIdUpdate,
) -> Result<(), database::Error> {
    assert_ne!(update.expected, Some(update.next));
    let outcome = database::queries::ci_projects::update_project_installation_id(
        connection,
        project_id,
        update.expected,
        Some(update.next),
    )
    .await?;
    tracing::info!(
        project_id = *project_id,
        installation_id = *update.next,
        ?outcome,
        "persisted refreshed GitHub App installation ID during config sync"
    );
    Ok(())
}

fn repo_matches_current(
    current: &database::queries::projects::ProjectRow,
    github_owner: &database::types::GithubLogin,
    github_repo: &database::types::GithubRepoName,
) -> bool {
    current.github_owner == *github_owner && current.github_repo == *github_repo
}

fn metadata_matches_current(
    current: &database::queries::projects::ProjectRow,
    slug: &database::types::ProjectSlug,
    github_owner: &database::types::GithubLogin,
    github_repo: &database::types::GithubRepoName,
    default_branch: &database::types::NonEmptyText,
) -> bool {
    current.enabled
        && current.slug == *slug
        && repo_matches_current(current, github_owner, github_repo)
        && current.default_branch == *default_branch
}

async fn project_repo_is_current(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    github_owner: &database::types::GithubLogin,
    github_repo: &database::types::GithubRepoName,
    stale_message: &'static str,
) -> Result<bool, database::Error> {
    let Some(current) = database::queries::projects::get_by_id(connection, project_id).await?
    else {
        return Ok(false);
    };
    assert_eq!(current.id, project_id);
    let is_current = repo_matches_current(&current, github_owner, github_repo);
    if !is_current {
        tracing::info!(project_id = *project_id, slug = &*current.slug, "{stale_message}");
    }
    Ok(is_current)
}

async fn load_project_and_persist_installation_id(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    slug: &database::types::ProjectSlug,
    github_owner: &database::types::GithubLogin,
    github_repo: &database::types::GithubRepoName,
    default_branch: &database::types::NonEmptyText,
    installation_update: Option<InstallationIdUpdate>,
    stale_message: &'static str,
) -> Result<Option<database::queries::projects::ProjectRow>, database::Error> {
    let Some(current) = database::queries::projects::get_by_id(connection, project_id).await?
    else {
        return Ok(None);
    };
    assert_eq!(current.id, project_id);
    if !metadata_matches_current(&current, slug, github_owner, github_repo, default_branch) {
        tracing::info!(project_id = *project_id, slug = &*current.slug, "{stale_message}");
        return Ok(None);
    }
    if let Some(update) = installation_update {
        persist_refreshed_installation_id(connection, project_id, update).await?;
    }
    Ok(Some(current))
}

impl crate::outbox::Prepared for features::github::SyncProjectConfig {
    const TRANSACTIONS: database::Budget = database::Budget::of(1);
    type Plan = SyncProjectConfigPlan;

    async fn prepare(
        context: crate::outbox::Context,
        message: Self,
    ) -> Result<Self::Plan, crate::outbox::Error> {
        let project_id = message.project_id();
        let Some(github) = context.github else {
            tracing::warn!(
                project_id = *project_id,
                "skipping project config sync because GitHub App is not configured"
            );
            return Ok(SyncProjectConfigPlan(SyncProjectConfigAction::NoOp));
        };

        let pool = context.database.pool();
        let project = pool
            .read(async move |connection| {
                database::queries::projects::get_by_id(connection, project_id).await
            })
            .await?;
        let Some(project) = project else {
            tracing::warn!(project_id = *project_id, "project vanished before config sync");
            return Ok(SyncProjectConfigPlan(SyncProjectConfigAction::NoOp));
        };
        assert_eq!(project.id, project_id);
        tracing::Span::current().record("project", &*project.slug);
        if !project.enabled {
            tracing::debug!(
                project_id = *project_id,
                slug = &*project.slug,
                "skipping config sync for disabled project"
            );
            return Ok(SyncProjectConfigPlan(SyncProjectConfigAction::NoOp));
        }

        let owner = &project.github_owner;
        let repo = &project.github_repo;
        let repo_full_name = format!("{}/{}", owner.as_str(), repo.as_str());
        let expected_installation_id = project.installation_id;

        let fetched = match github
            .fetch_repo_file(
                owner,
                repo,
                expected_installation_id,
                features::github::REPO_CONFIG_PATH,
                &project.default_branch,
                features::github::REPO_CONFIG_BYTES_MAX,
            )
            .await
        {
            Ok(fetched) => fetched,
            Err(crate::github::client::GithubError::AppNotInstalled { owner, repo }) => {
                tracing::error!(
                    project_id = *project_id,
                    slug = &*project.slug,
                    repo = format!("{owner}/{repo}"),
                    "GitHub App is not installed on repository; skipping project config sync"
                );
                return Ok(SyncProjectConfigPlan(match expected_installation_id {
                    Some(expected_installation_id) => {
                        SyncProjectConfigAction::ClearInstallationId {
                            project_id,
                            github_owner: project.github_owner,
                            github_repo: project.github_repo,
                            expected_installation_id,
                        }
                    },
                    None => SyncProjectConfigAction::NoOp,
                }));
            },
            Err(
                error @ (crate::github::client::GithubError::InvalidResponse(_)
                | crate::github::client::GithubError::ResponseTooLarge { .. }),
            ) => {
                let reason = match error {
                    crate::github::client::GithubError::InvalidResponse(reason) => reason,
                    other => other.to_string(),
                };
                tracing::warn!(
                    project_id = *project_id,
                    slug = &*project.slug,
                    repo = repo_full_name.as_str(),
                    branch = &*project.default_branch,
                    %reason,
                    "recording unreadable garimpo.toml response from GitHub"
                );
                return Ok(SyncProjectConfigPlan(SyncProjectConfigAction::RecordConfigError {
                    project_id,
                    slug: project.slug,
                    github_owner: project.github_owner,
                    github_repo: project.github_repo,
                    default_branch: project.default_branch,
                    expected_previous_config: project.synced_config_toml,
                    error: reason,
                    installation_update: None,
                }));
            },
            Err(error) => return Err(error.into()),
        };

        let installation_update = fetched
            .refreshed_installation_id
            .and_then(|fresh| InstallationIdUpdate::new(expected_installation_id, fresh));
        let fallback_action =
            |github_owner: database::types::GithubLogin,
             github_repo: database::types::GithubRepoName| match installation_update {
                Some(update) => SyncProjectConfigAction::UpdateInstallationId {
                    project_id,
                    github_owner,
                    github_repo,
                    update,
                },
                None => SyncProjectConfigAction::NoOp,
            };

        let config_sync_error_at = project.config_sync_error_at;
        let clear_or_fallback_action =
            |slug: database::types::ProjectSlug,
             github_owner: database::types::GithubLogin,
             github_repo: database::types::GithubRepoName,
             default_branch: database::types::NonEmptyText| {
                match config_sync_error_at {
                    Some(expected_error_at) => SyncProjectConfigAction::ClearConfigError {
                        project_id,
                        slug,
                        github_owner,
                        github_repo,
                        default_branch,
                        expected_error_at,
                        installation_update,
                    },
                    None => fallback_action(github_owner, github_repo),
                }
            };

        let action = match fetched.file {
            crate::github::client::RepoFileLookup::NotFound => {
                tracing::info!(
                    project_id = *project_id,
                    slug = &*project.slug,
                    repo = repo_full_name.as_str(),
                    branch = &*project.default_branch,
                    "garimpo.toml not found on default branch; skipping config sync"
                );
                clear_or_fallback_action(
                    project.slug,
                    project.github_owner,
                    project.github_repo,
                    project.default_branch,
                )
            },
            crate::github::client::RepoFileLookup::Found(contents) => {
                if project.synced_config_toml.as_deref() == Some(contents.as_str()) {
                    tracing::debug!(
                        project_id = *project_id,
                        slug = &*project.slug,
                        repo = repo_full_name.as_str(),
                        branch = &*project.default_branch,
                        "garimpo.toml unchanged; skipping config write"
                    );
                    clear_or_fallback_action(
                        project.slug,
                        project.github_owner,
                        project.github_repo,
                        project.default_branch,
                    )
                } else {
                    match features::projects::prepare_config_for_slug(&project.slug, &contents) {
                        Ok(prepared) => SyncProjectConfigAction::Apply {
                            project_id,
                            slug: project.slug,
                            github_owner: project.github_owner,
                            github_repo: project.github_repo,
                            default_branch: project.default_branch,
                            expected_previous_config: project.synced_config_toml,
                            prepared,
                            installation_update,
                        },
                        Err(reason) => {
                            tracing::warn!(
                                project_id = *project_id,
                                slug = &*project.slug,
                                repo = repo_full_name.as_str(),
                                branch = &*project.default_branch,
                                %reason,
                                "ignored invalid garimpo.toml from GitHub"
                            );
                            SyncProjectConfigAction::RecordConfigError {
                                project_id,
                                slug: project.slug,
                                github_owner: project.github_owner,
                                github_repo: project.github_repo,
                                default_branch: project.default_branch,
                                expected_previous_config: project.synced_config_toml,
                                error: reason,
                                installation_update,
                            }
                        },
                    }
                }
            },
        };
        Ok(SyncProjectConfigPlan(action))
    }

    async fn commit(
        connection: &mut database::WriteConnection<'_>,
        plan: &Self::Plan,
    ) -> Result<(), database::Error> {
        match &plan.0 {
            SyncProjectConfigAction::NoOp => Ok(()),
            SyncProjectConfigAction::ClearInstallationId {
                project_id,
                github_owner,
                github_repo,
                expected_installation_id,
            } => {
                if !project_repo_is_current(
                    connection,
                    *project_id,
                    github_owner,
                    github_repo,
                    "project repository changed during config sync; skipping stale \
                     installation ID clear",
                )
                .await?
                {
                    return Ok(());
                }
                let outcome = database::queries::ci_projects::update_project_installation_id(
                    connection,
                    *project_id,
                    Some(*expected_installation_id),
                    None,
                )
                .await?;
                tracing::info!(
                    project_id = **project_id,
                    ?outcome,
                    "cleared installation ID for uninstalled GitHub App during config sync"
                );
                Ok(())
            },
            SyncProjectConfigAction::UpdateInstallationId {
                project_id,
                github_owner,
                github_repo,
                update,
            } => {
                if !project_repo_is_current(
                    connection,
                    *project_id,
                    github_owner,
                    github_repo,
                    "project repository changed during config sync; skipping stale \
                     installation ID update",
                )
                .await?
                {
                    return Ok(());
                }
                persist_refreshed_installation_id(connection, *project_id, *update).await
            },
            SyncProjectConfigAction::RecordConfigError {
                project_id,
                slug,
                github_owner,
                github_repo,
                default_branch,
                expected_previous_config,
                error,
                installation_update,
            } => {
                let Some(current) = load_project_and_persist_installation_id(
                    connection,
                    *project_id,
                    slug,
                    github_owner,
                    github_repo,
                    default_branch,
                    *installation_update,
                    "project metadata changed during config sync; skipping stale error write",
                )
                .await?
                else {
                    return Ok(());
                };
                if current.synced_config_toml != *expected_previous_config {
                    tracing::info!(
                        project_id = **project_id,
                        slug = &*current.slug,
                        "project config changed concurrently during sync; skipping stale error"
                    );
                    return Ok(());
                }
                database::queries::projects::record_config_sync_error(
                    connection,
                    *project_id,
                    error,
                )
                .await?;
                Ok(())
            },
            SyncProjectConfigAction::ClearConfigError {
                project_id,
                slug,
                github_owner,
                github_repo,
                default_branch,
                expected_error_at,
                installation_update,
            } => {
                let Some(current) = load_project_and_persist_installation_id(
                    connection,
                    *project_id,
                    slug,
                    github_owner,
                    github_repo,
                    default_branch,
                    *installation_update,
                    "project metadata changed during config sync; skipping stale error clear",
                )
                .await?
                else {
                    return Ok(());
                };
                if current.config_sync_error_at != Some(*expected_error_at) {
                    tracing::info!(
                        project_id = **project_id,
                        slug = &*current.slug,
                        "project config error changed concurrently during sync; keeping newer error"
                    );
                    return Ok(());
                }
                database::queries::projects::clear_config_sync_error(connection, *project_id)
                    .await?;
                Ok(())
            },
            SyncProjectConfigAction::Apply {
                project_id,
                slug,
                github_owner,
                github_repo,
                default_branch,
                expected_previous_config,
                prepared,
                installation_update,
            } => {
                let Some(current) = load_project_and_persist_installation_id(
                    connection,
                    *project_id,
                    slug,
                    github_owner,
                    github_repo,
                    default_branch,
                    *installation_update,
                    "project metadata changed during config sync; skipping stale config write",
                )
                .await?
                else {
                    return Ok(());
                };
                if current.synced_config_toml.as_ref() == Some(prepared.config_toml()) {
                    match features::projects::validate_prepared_config_in_tx(
                        connection,
                        *project_id,
                        prepared,
                    )
                    .await?
                    {
                        features::projects::ValidatePreparedConfigOutcome::Invalid(reason) => {
                            database::queries::projects::record_config_sync_error(
                                connection,
                                *project_id,
                                &reason,
                            )
                            .await?;
                        },
                        features::projects::ValidatePreparedConfigOutcome::Valid => {
                            database::queries::projects::clear_config_sync_error(
                                connection,
                                *project_id,
                            )
                            .await?;
                        },
                    }
                    return Ok(());
                }
                if current.synced_config_toml != *expected_previous_config {
                    tracing::info!(
                        project_id = **project_id,
                        slug = &*current.slug,
                        "project config changed concurrently during sync; keeping newer config"
                    );
                    return Ok(());
                }
                match features::projects::apply_prepared_config_in_tx(
                    connection,
                    *project_id,
                    prepared,
                )
                .await?
                {
                    features::projects::ApplyPreparedConfigOutcome::Applied {
                        project,
                        targets,
                    } => {
                        tracing::info!(
                            project_id = *project.id,
                            slug = &*project.slug,
                            target_count = targets.len(),
                            "synced garimpo.toml from GitHub"
                        );
                    },
                    features::projects::ApplyPreparedConfigOutcome::InvalidConfig(reason) => {
                        database::queries::projects::record_config_sync_error(
                            connection,
                            *project_id,
                            &reason,
                        )
                        .await?;
                        tracing::warn!(
                            project_id = **project_id,
                            slug = &*current.slug,
                            reason = reason.as_str(),
                            "rejected garimpo.toml from GitHub during database validation"
                        );
                    },
                }
                Ok(())
            },
        }
    }
}

pub struct ResolvePullRequestCommentPlan(ResolvePullRequestCommentAction);

enum ResolvePullRequestCommentAction {
    NoOp,
    ClearInstallationId {
        project_id: database::types::ProjectId,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        expected_installation_id: database::types::PositiveBigint,
    },
    UpdateInstallationId {
        project_id: database::types::ProjectId,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        update: InstallationIdUpdate,
    },
    Retest {
        project_id: database::types::ProjectId,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        head_sha: database::types::Commit,
        installation_update: Option<InstallationIdUpdate>,
    },
    CreateRun {
        project_id: database::types::ProjectId,
        github_owner: database::types::GithubLogin,
        github_repo: database::types::GithubRepoName,
        input: Box<database::queries::ci_runs::CreateRunInput>,
        installation_update: Option<InstallationIdUpdate>,
    },
}

impl crate::outbox::Prepared for features::github::ResolvePullRequestComment {
    const TRANSACTIONS: database::Budget = database::Budget::of(1);
    type Plan = ResolvePullRequestCommentPlan;

    async fn prepare(
        context: crate::outbox::Context,
        message: Self,
    ) -> Result<Self::Plan, crate::outbox::Error> {
        let project_id = message.project_id();
        let Some(github) = context.github else {
            tracing::warn!(
                project_id = *project_id,
                pr_number = *message.pull_request_number(),
                "skipping PR comment resolution because GitHub App is not configured"
            );
            return Ok(ResolvePullRequestCommentPlan(ResolvePullRequestCommentAction::NoOp));
        };
        let Some(trusted_senders) = context.trusted_senders else {
            tracing::warn!(
                project_id = *project_id,
                pr_number = *message.pull_request_number(),
                "skipping PR comment resolution because trusted senders are not configured"
            );
            return Ok(ResolvePullRequestCommentPlan(ResolvePullRequestCommentAction::NoOp));
        };

        let pool = context.database.pool();
        let project = pool
            .read(async move |connection| {
                database::queries::ci_projects::find_project_by_id(connection, project_id).await
            })
            .await?;
        let Some(project) = project else {
            tracing::warn!(
                project_id = *project_id,
                pr_number = *message.pull_request_number(),
                "project vanished before PR comment resolution"
            );
            return Ok(ResolvePullRequestCommentPlan(ResolvePullRequestCommentAction::NoOp));
        };
        assert_eq!(project.id, project_id);
        tracing::Span::current().record("project", project.slug.as_str());
        if !project.enabled || project.installation_id.is_none() || project.github_repo_id.is_none()
        {
            tracing::info!(
                project_id = *project_id,
                slug = project.slug.as_str(),
                pr_number = *message.pull_request_number(),
                "skipping PR comment resolution for disabled or unlinked project"
            );
            return Ok(ResolvePullRequestCommentPlan(ResolvePullRequestCommentAction::NoOp));
        }

        let effective = features::github::effective_trusted(&project, &trusted_senders);
        let sender_trusted = effective
            .iter()
            .any(|allowed| allowed.as_str().eq_ignore_ascii_case(message.sender_login().as_str()));
        if !sender_trusted {
            tracing::warn!(
                project_id = *project_id,
                slug = project.slug.as_str(),
                pr_number = *message.pull_request_number(),
                sender = message.sender_login().as_str(),
                "rejecting PR comment resolution: sender is no longer trusted"
            );
            return Ok(ResolvePullRequestCommentPlan(ResolvePullRequestCommentAction::NoOp));
        }

        let expected_installation_id = project.installation_id;
        let fetched = match github
            .fetch_pull_request(
                &project.github_owner,
                &project.github_repo,
                expected_installation_id,
                message.pull_request_number(),
            )
            .await
        {
            Ok(fetched) => fetched,
            Err(crate::github::client::GithubError::AppNotInstalled { owner, repo }) => {
                tracing::error!(
                    project_id = *project_id,
                    slug = project.slug.as_str(),
                    repo = format!("{owner}/{repo}"),
                    "GitHub App is not installed on repository; skipping PR comment resolution"
                );
                return Ok(ResolvePullRequestCommentPlan(match expected_installation_id {
                    Some(expected_installation_id) => {
                        ResolvePullRequestCommentAction::ClearInstallationId {
                            project_id,
                            github_owner: project.github_owner,
                            github_repo: project.github_repo,
                            expected_installation_id,
                        }
                    },
                    None => ResolvePullRequestCommentAction::NoOp,
                }));
            },
            Err(crate::github::client::GithubError::InvalidResponse(reason)) => {
                tracing::warn!(
                    project_id = *project_id,
                    slug = project.slug.as_str(),
                    pr_number = *message.pull_request_number(),
                    %reason,
                    "ignoring unreadable pull request response from GitHub"
                );
                return Ok(ResolvePullRequestCommentPlan(ResolvePullRequestCommentAction::NoOp));
            },
            Err(error) => return Err(error.into()),
        };

        let installation_update = fetched
            .refreshed_installation_id
            .and_then(|fresh| InstallationIdUpdate::new(expected_installation_id, fresh));
        let fallback_action =
            |github_owner: database::types::GithubLogin,
             github_repo: database::types::GithubRepoName| {
                match installation_update {
                    Some(update) => ResolvePullRequestCommentAction::UpdateInstallationId {
                        project_id,
                        github_owner,
                        github_repo,
                        update,
                    },
                    None => ResolvePullRequestCommentAction::NoOp,
                }
            };

        let crate::github::client::PullRequestLookup::Found(snapshot) = fetched.pull_request else {
            tracing::info!(
                project_id = *project_id,
                slug = project.slug.as_str(),
                pr_number = *message.pull_request_number(),
                "pull request not found on GitHub; ignoring comment command"
            );
            return Ok(ResolvePullRequestCommentPlan(fallback_action(
                project.github_owner,
                project.github_repo,
            )));
        };

        if snapshot.state != crate::github::client::PullRequestState::Open || snapshot.merged {
            tracing::info!(
                project_id = *project_id,
                slug = project.slug.as_str(),
                pr_number = *snapshot.number,
                merged = snapshot.merged,
                "pull request is no longer open; ignoring comment command"
            );
            return Ok(ResolvePullRequestCommentPlan(fallback_action(
                project.github_owner,
                project.github_repo,
            )));
        }

        let same_repository = snapshot.head_repo_id == Some(snapshot.base_repo_id)
            && Some(snapshot.base_repo_id) == project.github_repo_id;
        if !same_repository {
            tracing::warn!(
                project_id = *project_id,
                slug = project.slug.as_str(),
                pr_number = *snapshot.number,
                "ignoring PR comment command: pull request head is not in the same repository"
            );
            return Ok(ResolvePullRequestCommentPlan(fallback_action(
                project.github_owner,
                project.github_repo,
            )));
        }

        let author_trusted = snapshot.author_login.as_ref().is_some_and(|author| {
            effective.iter().any(|allowed| allowed.as_str().eq_ignore_ascii_case(author.as_str()))
        });
        if !author_trusted {
            tracing::warn!(
                project_id = *project_id,
                slug = project.slug.as_str(),
                pr_number = *snapshot.number,
                "ignoring PR comment command: pull request author is not trusted"
            );
            return Ok(ResolvePullRequestCommentPlan(fallback_action(
                project.github_owner,
                project.github_repo,
            )));
        }

        let action = match message.command() {
            features::github::CommentTriggerCommand::Retest => {
                ResolvePullRequestCommentAction::Retest {
                    project_id,
                    github_owner: project.github_owner,
                    github_repo: project.github_repo,
                    head_sha: snapshot.head_sha,
                    installation_update,
                }
            },
            features::github::CommentTriggerCommand::TestAll => {
                match features::github::build_comment_pull_request_run_input(
                    &project,
                    snapshot.number,
                    snapshot.head_sha,
                    snapshot.base_sha,
                    message.sender_login().clone(),
                    message.sender_is_bot(),
                    None,
                ) {
                    Ok(input) => ResolvePullRequestCommentAction::CreateRun {
                        project_id,
                        github_owner: project.github_owner,
                        github_repo: project.github_repo,
                        input: Box::new(input),
                        installation_update,
                    },
                    Err(reason) => {
                        tracing::warn!(
                            project_id = *project_id,
                            pr_number = *snapshot.number,
                            %reason,
                            "unable to build comment PR run input"
                        );
                        fallback_action(project.github_owner, project.github_repo)
                    },
                }
            },
            features::github::CommentTriggerCommand::TestStep { step } => {
                match features::github::build_comment_pull_request_run_input(
                    &project,
                    snapshot.number,
                    snapshot.head_sha,
                    snapshot.base_sha,
                    message.sender_login().clone(),
                    message.sender_is_bot(),
                    Some(step.as_str()),
                ) {
                    Ok(input) => ResolvePullRequestCommentAction::CreateRun {
                        project_id,
                        github_owner: project.github_owner,
                        github_repo: project.github_repo,
                        input: Box::new(input),
                        installation_update,
                    },
                    Err(reason) => {
                        tracing::warn!(
                            project_id = *project_id,
                            pr_number = *snapshot.number,
                            step = step.as_str(),
                            %reason,
                            "unable to build comment opt-in step run input"
                        );
                        fallback_action(project.github_owner, project.github_repo)
                    },
                }
            },
        };
        Ok(ResolvePullRequestCommentPlan(action))
    }

    async fn commit(
        connection: &mut database::WriteConnection<'_>,
        plan: &Self::Plan,
    ) -> Result<(), database::Error> {
        match &plan.0 {
            ResolvePullRequestCommentAction::NoOp => Ok(()),
            ResolvePullRequestCommentAction::ClearInstallationId {
                project_id,
                github_owner,
                github_repo,
                expected_installation_id,
            } => {
                let Some(current) =
                    database::queries::projects::get_by_id(connection, *project_id).await?
                else {
                    return Ok(());
                };
                if !repo_matches_current(&current, github_owner, github_repo) {
                    return Ok(());
                }
                let outcome = database::queries::ci_projects::update_project_installation_id(
                    connection,
                    *project_id,
                    Some(*expected_installation_id),
                    None,
                )
                .await?;
                tracing::info!(
                    project_id = **project_id,
                    installation_id = **expected_installation_id,
                    ?outcome,
                    "cleared stale GitHub App installation ID during PR comment resolution"
                );
                Ok(())
            },
            ResolvePullRequestCommentAction::UpdateInstallationId {
                project_id,
                github_owner,
                github_repo,
                update,
            } => {
                let Some(current) =
                    database::queries::projects::get_by_id(connection, *project_id).await?
                else {
                    return Ok(());
                };
                if !repo_matches_current(&current, github_owner, github_repo) {
                    return Ok(());
                }
                persist_refreshed_installation_id(connection, *project_id, *update).await
            },
            ResolvePullRequestCommentAction::Retest {
                project_id,
                github_owner,
                github_repo,
                head_sha,
                installation_update,
            } => {
                let Some(current) =
                    database::queries::projects::get_by_id(connection, *project_id).await?
                else {
                    return Ok(());
                };
                if !current.enabled || !repo_matches_current(&current, github_owner, github_repo) {
                    return Ok(());
                }
                if let Some(update) = *installation_update {
                    persist_refreshed_installation_id(connection, *project_id, update).await?;
                }
                let Some(run_id) = database::queries::ci_runs::find_latest_github_run_by_head_sha(
                    connection,
                    *project_id,
                    head_sha,
                )
                .await?
                else {
                    tracing::info!(
                        project_id = **project_id,
                        head_sha = head_sha.as_str(),
                        "retest comment found no existing run for live PR head commit"
                    );
                    return Ok(());
                };
                let Some(existing) =
                    database::queries::ci_runs::get_run(connection, run_id).await?
                else {
                    return Ok(());
                };
                if existing.run.lifecycle.state() == database::types::RunState::Succeeded {
                    tracing::info!(
                        project_id = **project_id,
                        run_id = *run_id,
                        "retest comment skipped because latest run already succeeded"
                    );
                    return Ok(());
                }
                match features::github::requeue_eligible_jobs_for_run(connection, run_id).await? {
                    features::github::RequeueEligibleJobsOutcome::Requeued(job_id) => {
                        tracing::info!(
                            project_id = **project_id,
                            run_id = *run_id,
                            job_id = *job_id,
                            head_sha = head_sha.as_str(),
                            "requeued failed jobs from PR retest comment"
                        );
                    },
                    features::github::RequeueEligibleJobsOutcome::NoneEligible => {},
                }
                Ok(())
            },
            ResolvePullRequestCommentAction::CreateRun {
                project_id,
                github_owner,
                github_repo,
                input,
                installation_update,
            } => {
                let Some(current) =
                    database::queries::projects::get_by_id(connection, *project_id).await?
                else {
                    return Ok(());
                };
                if !current.enabled || !repo_matches_current(&current, github_owner, github_repo) {
                    return Ok(());
                }
                if let Some(update) = *installation_update {
                    persist_refreshed_installation_id(connection, *project_id, update).await?;
                }
                match database::queries::ci_runs::create_run(connection, input).await? {
                    database::queries::ci_runs::CreateRunOutcome::Created(run_with_jobs) => {
                        let Some(job) = run_with_jobs.jobs.first() else {
                            unreachable!("comment PR run creates exactly one eval job");
                        };
                        features::github::enqueue_initial_run_check_reports(
                            connection,
                            run_with_jobs.run.id,
                            job.id,
                        )
                        .await?;
                        tracing::info!(
                            project_id = **project_id,
                            run_id = *run_with_jobs.run.id,
                            job_id = *job.id,
                            head_sha = run_with_jobs.run.head_sha.as_str(),
                            "created independent PR run from comment command"
                        );
                    },
                    other => {
                        tracing::warn!(
                            project_id = **project_id,
                            ?other,
                            "unable to create independent PR run from comment command"
                        );
                    },
                }
                Ok(())
            },
        }
    }
}

async fn earlier_stage_in_flight(
    connection: &mut database::ReadConnection<'_>,
    target: features::github::CheckRunTarget,
    stage: features::github::CheckRunStage,
) -> Result<bool, database::Error> {
    let earlier: &[&str] = match stage {
        features::github::CheckRunStage::Queued => return Ok(false),
        features::github::CheckRunStage::InProgress => {
            &[features::github::CheckRunStage::Queued.as_str()]
        },
        features::github::CheckRunStage::Completed => &[
            features::github::CheckRunStage::Queued.as_str(),
            features::github::CheckRunStage::InProgress.as_str(),
        ],
    };
    has_check_run_report(
        connection,
        target,
        database::queries::outbox::LiveMessages::Claimed,
        earlier,
    )
    .await
}

async fn has_check_run_report(
    connection: &mut database::ReadConnection<'_>,
    target: features::github::CheckRunTarget,
    messages: database::queries::outbox::LiveMessages,
    stages: &[&str],
) -> Result<bool, database::Error> {
    let (field, value) = match target {
        features::github::CheckRunTarget::Job(id) => ("job_id", *id),
        features::github::CheckRunTarget::Run(id) => ("run_id", *id),
        features::github::CheckRunTarget::MachineMinutes(id) => {
            (features::github::MACHINE_MINUTES_RUN_FIELD, *id)
        },
    };
    database::queries::outbox::has_live_matching(
        connection,
        <features::github::ReportCheckRun as features::outbox::Message>::ADDRESS,
        messages,
        field,
        &[value.to_string()],
        "stage",
        stages,
    )
    .await
}

async fn completion_pending(
    connection: &mut database::ReadConnection<'_>,
    target: features::github::CheckRunTarget,
) -> Result<bool, database::Error> {
    has_check_run_report(
        connection,
        target,
        database::queries::outbox::LiveMessages::All,
        &[features::github::CheckRunStage::Completed.as_str()],
    )
    .await
}

enum CheckRunLoad<T> {
    Missing,
    Deferred(&'static str),
    Ready(T),
}

async fn handle_job_check_run(
    pool: &database::Pool,
    github: &crate::github::Client,
    id: database::queries::outbox::MessageId,
    job_id: database::types::JobId,
    stage: features::github::CheckRunStage,
    is_retry: bool,
    followups_deadline: tokio::time::Instant,
) -> Result<(), crate::outbox::Error> {
    let need_logs = stage == features::github::CheckRunStage::Completed;
    let loaded = match pool
        .read(async move |connection| {
            let Some(check_context) =
                database::queries::ci_runs::get_job_check_context(connection, job_id).await?
            else {
                return Ok(CheckRunLoad::Missing);
            };
            if earlier_stage_in_flight(
                connection,
                features::github::CheckRunTarget::Job(job_id),
                stage,
            )
            .await?
            {
                return Ok(CheckRunLoad::Deferred("waiting for an earlier job check run update"));
            }
            let log_tail = if need_logs {
                Some(
                    database::queries::ci_runs::read_log_tail(
                        connection,
                        job_id,
                        features::github::CHECK_RUN_LOG_TAIL_READ_BYTES,
                    )
                    .await?,
                )
            } else {
                None
            };
            Ok(CheckRunLoad::Ready((check_context, log_tail)))
        })
        .await
    {
        Ok(loaded) => loaded,
        Err(error) => {
            features::metrics::record_check_run_failure(None, stage);
            return Err(error.into());
        },
    };
    let (check_context, log_tail) = match loaded {
        CheckRunLoad::Missing => {
            tracing::warn!(
                outbox_id = *id,
                job_id = *job_id,
                "job vanished before check run report"
            );
            return Ok(());
        },
        CheckRunLoad::Deferred(reason) => return Err(crate::outbox::Deferred(reason).into()),
        CheckRunLoad::Ready(ready) => ready,
    };
    let span = tracing::Span::current();
    span.record("run_id", *check_context.run.id);
    span.record("project", check_context.project.slug.as_str());

    let reported = report_job_check_run_inner(
        pool,
        github,
        id,
        job_id,
        stage,
        is_retry,
        &check_context,
        log_tail,
        followups_deadline,
    )
    .await;
    if let Err(error) = reported {
        if !error.is::<crate::outbox::Deferred>() {
            features::metrics::record_check_run_failure(
                Some(features::metrics::CheckRunTarget {
                    project_slug: &check_context.project.slug,
                    check_name: &check_context.job.name,
                }),
                stage,
            );
        }
        return Err(error);
    }
    Ok(())
}

async fn handle_run_check_run(
    pool: &database::Pool,
    github: &crate::github::Client,
    id: database::queries::outbox::MessageId,
    run_id: database::types::RunId,
    stage: features::github::CheckRunStage,
    is_retry: bool,
) -> Result<(), crate::outbox::Error> {
    let wait_for_jobs = stage == features::github::CheckRunStage::Completed;
    let loaded = match pool
        .read(async move |connection| {
            let Some(check_context) =
                database::queries::ci_runs::get_run_check_context(connection, run_id).await?
            else {
                return Ok(CheckRunLoad::Missing);
            };
            if earlier_stage_in_flight(
                connection,
                features::github::CheckRunTarget::Run(run_id),
                stage,
            )
            .await?
            {
                return Ok(CheckRunLoad::Deferred(
                    "waiting for an earlier aggregate check run update",
                ));
            }
            if wait_for_jobs && check_context.run.lifecycle.is_terminal() {
                let job_ids: Vec<String> =
                    check_context.jobs.iter().map(|job| (*job.id).to_string()).collect();
                if database::queries::outbox::has_live_matching(
                    connection,
                    <features::github::ReportCheckRun as features::outbox::Message>::ADDRESS,
                    database::queries::outbox::LiveMessages::All,
                    "job_id",
                    &job_ids,
                    "stage",
                    &[features::github::CheckRunStage::Completed.as_str()],
                )
                .await?
                {
                    tracing::debug!(
                        outbox_id = *id,
                        run_id = *run_id,
                        "deferring aggregate completed check run until per-job check runs finish"
                    );
                    return Ok(CheckRunLoad::Deferred("waiting for per-job check runs to finish"));
                }
            }
            Ok(CheckRunLoad::Ready(check_context))
        })
        .await
    {
        Ok(loaded) => loaded,
        Err(error) => {
            features::metrics::record_check_run_failure(None, stage);
            return Err(error.into());
        },
    };
    let check_context = match loaded {
        CheckRunLoad::Missing => {
            tracing::warn!(
                outbox_id = *id,
                run_id = *run_id,
                "run vanished before aggregate check run report"
            );
            return Ok(());
        },
        CheckRunLoad::Deferred(reason) => return Err(crate::outbox::Deferred(reason).into()),
        CheckRunLoad::Ready(ready) => ready,
    };

    tracing::Span::current().record("project", check_context.project.slug.as_str());

    let reported =
        report_run_check_run_inner(pool, github, id, run_id, stage, is_retry, &check_context).await;
    if let Err(error) = reported {
        if !error.is::<crate::outbox::Deferred>() {
            features::metrics::record_check_run_failure(
                Some(features::metrics::CheckRunTarget {
                    project_slug: &check_context.project.slug,
                    check_name: &features::github::AGGREGATE_JOB_NAME,
                }),
                stage,
            );
        }
        return Err(error);
    }
    Ok(())
}

async fn handle_app_not_installed(
    pool: &database::Pool,
    id: database::queries::outbox::MessageId,
    project: &database::queries::ci_projects::Project,
    check_name: &database::types::JobName,
    stage: features::github::CheckRunStage,
    owner: &str,
    repo: &str,
) {
    let project_id = project.id;
    tracing::error!(
        outbox_id = *id,
        project_id = *project_id,
        check_name = check_name.as_str(),
        repo = format!("{owner}/{repo}"),
        "GitHub App is not installed on repository; skipping check run report"
    );
    features::metrics::record_check_run_failure(
        Some(features::metrics::CheckRunTarget { project_slug: &project.slug, check_name }),
        stage,
    );
    if let Some(expected_id) = project.installation_id {
        clear_uninstalled_installation_id(pool, project_id, expected_id).await;
    }
}

async fn persist_check_run_outcome(
    pool: &database::Pool,
    id: database::queries::outbox::MessageId,
    project: &database::queries::ci_projects::Project,
    check_name: &database::types::JobName,
    target: features::github::CheckRunTarget,
    stage: features::github::CheckRunStage,
    outcome: Result<SentCheckRun, crate::github::client::GithubError>,
) -> Result<Option<SentCheckRun>, crate::outbox::Error> {
    let installation_id = project.installation_id;
    let sent = match outcome {
        Ok(sent) => sent,
        Err(crate::github::client::GithubError::AppNotInstalled { owner, repo }) => {
            handle_app_not_installed(pool, id, project, check_name, stage, &owner, &repo).await;
            return Ok(None);
        },
        Err(error) => return Err(error.into()),
    };

    let check_run_id = sent.check_run_id;
    let refreshed_installation_id =
        sent.refreshed_installation_id.filter(|&fresh_id| Some(fresh_id) != installation_id);
    if sent.needs_persist || refreshed_installation_id.is_some() {
        let project_id = project.id;
        let (check_outcome, install_outcome) = pool
            .write(async move |connection| {
                let check_outcome = if sent.needs_persist {
                    Some(match target {
                        features::github::CheckRunTarget::Job(job_id) => {
                            database::queries::ci_runs::set_job_github_check_run_id(
                                connection,
                                job_id,
                                check_run_id,
                            )
                            .await?
                        },
                        features::github::CheckRunTarget::Run(run_id) => {
                            database::queries::ci_runs::set_run_github_check_run_id(
                                connection,
                                run_id,
                                check_run_id,
                            )
                            .await?
                        },
                        features::github::CheckRunTarget::MachineMinutes(run_id) => {
                            database::queries::machine_minutes::set_check_run_id(
                                connection,
                                run_id,
                                check_run_id,
                            )
                            .await?
                        },
                    })
                } else {
                    None
                };
                if stage != features::github::CheckRunStage::Completed
                    && check_outcome
                        == Some(database::queries::ci_runs::SetCheckRunIdOutcome::Updated)
                {
                    let is_terminal = match target {
                        features::github::CheckRunTarget::Job(job_id) => {
                            database::queries::ci_runs::is_job_terminal(connection, job_id).await?
                        },
                        features::github::CheckRunTarget::Run(run_id)
                        | features::github::CheckRunTarget::MachineMinutes(run_id) => {
                            database::queries::ci_runs::is_run_terminal(connection, run_id).await?
                        },
                    };
                    if is_terminal && !completion_pending(connection, target).await? {
                        match target {
                            features::github::CheckRunTarget::Job(job_id) => {
                                features::github::enqueue_job_check_run_completed(
                                    connection, job_id,
                                )
                                .await?;
                            },
                            features::github::CheckRunTarget::Run(run_id) => {
                                features::github::enqueue_run_check_run_completed(
                                    connection, run_id,
                                )
                                .await?;
                            },
                            features::github::CheckRunTarget::MachineMinutes(run_id) => {
                                features::machine_minutes::enqueue_report(connection, run_id)
                                    .await?;
                            },
                        }
                    }
                }
                let install_outcome = match refreshed_installation_id {
                    Some(fresh_id) => Some(
                        database::queries::ci_projects::update_project_installation_id(
                            connection,
                            project_id,
                            installation_id,
                            Some(fresh_id),
                        )
                        .await?,
                    ),
                    None => None,
                };
                Ok((check_outcome, install_outcome))
            })
            .await?;
        if let Some(outcome) = check_outcome {
            match target {
                features::github::CheckRunTarget::Job(job_id) => {
                    tracing::info!(
                        outbox_id = *id,
                        job_id = *job_id,
                        check_run_id = *check_run_id,
                        ?outcome,
                        "stored GitHub Check Run id"
                    );
                },
                features::github::CheckRunTarget::Run(run_id) => {
                    tracing::info!(
                        outbox_id = *id,
                        run_id = *run_id,
                        check_run_id = *check_run_id,
                        ?outcome,
                        "stored aggregate GitHub Check Run id"
                    );
                },
                features::github::CheckRunTarget::MachineMinutes(run_id) => {
                    tracing::info!(
                        outbox_id = *id,
                        run_id = *run_id,
                        check_run_id = *check_run_id,
                        ?outcome,
                        "stored machine minutes GitHub Check Run id"
                    );
                },
            }
        }
        if let (Some(fresh_id), Some(outcome)) = (refreshed_installation_id, install_outcome) {
            tracing::info!(
                outbox_id = *id,
                project_id = *project_id,
                installation_id = *fresh_id,
                ?outcome,
                "persisted refreshed GitHub App installation ID"
            );
        }
    }
    Ok(Some(sent))
}

async fn report_job_check_run_inner(
    pool: &database::Pool,
    github: &crate::github::Client,
    id: database::queries::outbox::MessageId,
    job_id: database::types::JobId,
    stage: features::github::CheckRunStage,
    is_retry: bool,
    check_context: &database::queries::ci_runs::JobCheckContext,
    log_tail: Option<database::queries::ci_runs::LogTail>,
    followups_deadline: tokio::time::Instant,
) -> Result<(), crate::outbox::Error> {
    assert_eq!(check_context.job.id, job_id);
    let check_name = features::github::check_run_name(&check_context.job.name);
    let details_url =
        features::github::details_url(github.details_base_url().as_str(), check_context.run.id);

    let mode = check_context.project.mode;
    let (check_state, output, mut remaining_batches) = match stage {
        features::github::CheckRunStage::Queued => {
            if !matches!(
                check_context.job.lifecycle,
                database::queries::ci_runs::JobLifecycle::Queued { .. }
                    | database::queries::ci_runs::JobLifecycle::Leased { .. }
            ) {
                return Ok(());
            }
            let (title, summary) =
                features::github::queued_job_check_run_output_header(check_context);
            let check_state = check_run_state_for_mode(
                mode,
                RawCheckRunState::Queued { created_at: check_context.job.created_at },
            );
            (
                check_state,
                crate::github::client::CheckRunOutput {
                    title,
                    summary,
                    text: None,
                    annotations: None,
                },
                Vec::new(),
            )
        },
        features::github::CheckRunStage::InProgress => {
            let database::queries::ci_runs::JobLifecycle::Running { started_at, .. } =
                &check_context.job.lifecycle
            else {
                tracing::info!(
                    outbox_id = *id,
                    job_id = *job_id,
                    "job is no longer running when in_progress check run report ran; skipping"
                );
                return Ok(());
            };
            let (title, summary) = features::github::check_run_output_header(
                github.details_base_url().as_str(),
                check_context,
            );
            let check_state = check_run_state_for_mode(
                mode,
                RawCheckRunState::InProgress { started_at: *started_at },
            );
            (
                check_state,
                crate::github::client::CheckRunOutput {
                    title,
                    summary,
                    text: None,
                    annotations: None,
                },
                Vec::new(),
            )
        },
        features::github::CheckRunStage::Completed => {
            let Some((started_at, finished_at)) = terminal_timestamps(&check_context.job.lifecycle)
            else {
                tracing::info!(
                    outbox_id = *id,
                    job_id = *job_id,
                    "job is not terminal when completed check run report ran; skipping"
                );
                return Ok(());
            };
            let conclusion = features::github::conclusion_for_job(
                mode,
                &check_context.job,
                &check_context.summary_json,
            )
            .unwrap_or_else(|| unreachable!("terminal job lifecycle always has a conclusion"));
            let raw_state = RawCheckRunState::Completed { started_at, finished_at, conclusion };
            let (title, summary) = features::github::check_run_output_header(
                github.details_base_url().as_str(),
                check_context,
            );
            let tail = log_tail.unwrap_or(database::queries::ci_runs::LogTail {
                bytes: Vec::new(),
                truncated: false,
            });
            let text = features::github::format_log_tail_markdown(
                &tail.bytes,
                tail.truncated,
                features::github::CHECK_RUN_OUTPUT_BYTES_MAX,
            );
            let validated_annotations = parse_validated_annotations(&check_context.summary_json);
            let (first_batch, remaining_batches) = split_annotation_batches(&validated_annotations);
            let check_state = check_run_state_for_mode(mode, raw_state);
            (
                check_state,
                crate::github::client::CheckRunOutput {
                    title,
                    summary,
                    text: Some(text),
                    annotations: first_batch,
                },
                remaining_batches,
            )
        },
    };

    assert_shadow_check_state(mode, &check_state);
    let mut request = crate::github::client::UpdateCheckRunRequest {
        name: check_name,
        details_url,
        state: check_state,
        output,
    };
    let target = features::github::CheckRunTarget::Job(job_id);
    let target_state = CheckRunTargetState::for_delivery(
        check_context.job.github_check_run_id,
        is_retry || stage != features::github::CheckRunStage::Queued,
    );
    let mut outcome = send_check_run(
        github,
        &check_context.project,
        external_id(target),
        &check_context.run.head_sha,
        target_state,
        &request,
    )
    .await;
    if request.output.annotations.is_some()
        && let Err(crate::github::client::GithubError::HttpStatus { status, body }) = &outcome
        && *status == CHECK_RUN_OUTPUT_REJECTED_STATUS
    {
        tracing::warn!(
            outbox_id = *id,
            job_id = *job_id,
            body,
            "GitHub rejected a check run with annotations; reporting it without them"
        );
        request.output.annotations = None;
        remaining_batches.clear();
        outcome = send_check_run(
            github,
            &check_context.project,
            external_id(target),
            &check_context.run.head_sha,
            target_state,
            &request,
        )
        .await;
    }

    let Some(sent) = persist_check_run_outcome(
        pool,
        id,
        &check_context.project,
        &check_context.job.name,
        target,
        stage,
        outcome,
    )
    .await?
    else {
        return Ok(());
    };
    dispatch_followup_annotation_batches(
        github,
        sent.refreshed_installation_id.or(check_context.project.installation_id),
        check_context,
        sent.check_run_id,
        request,
        remaining_batches,
        id,
        followups_deadline,
    )
    .await;
    Ok(())
}

async fn report_run_check_run_inner(
    pool: &database::Pool,
    github: &crate::github::Client,
    id: database::queries::outbox::MessageId,
    run_id: database::types::RunId,
    stage: features::github::CheckRunStage,
    is_retry: bool,
    check_context: &database::queries::ci_runs::RunCheckContext,
) -> Result<(), crate::outbox::Error> {
    assert_eq!(check_context.run.id, run_id);
    let check_name = features::github::check_run_name(&features::github::AGGREGATE_JOB_NAME);
    let details_url =
        features::github::details_url(github.details_base_url().as_str(), check_context.run.id);
    let mode = check_context.project.mode;

    let (check_state, output) = match stage {
        features::github::CheckRunStage::Queued => {
            let held =
                check_context.run.lifecycle == database::queries::ci_runs::RunLifecycle::Held;
            if !held
                && check_context.run.lifecycle != database::queries::ci_runs::RunLifecycle::Pending
            {
                return Ok(());
            }
            let (title, summary, _) = features::github::run_check_run_output(
                github.details_base_url().as_str(),
                check_context,
            );
            let check_state = if held {
                crate::github::client::CheckRunState::Queued
            } else {
                check_run_state_for_mode(
                    mode,
                    RawCheckRunState::Queued { created_at: check_context.run.created_at },
                )
            };
            (
                check_state,
                crate::github::client::CheckRunOutput {
                    title,
                    summary,
                    text: None,
                    annotations: None,
                },
            )
        },
        features::github::CheckRunStage::InProgress => {
            let (database::queries::ci_runs::RunLifecycle::Waiting { started_at }
            | database::queries::ci_runs::RunLifecycle::Running { started_at }) =
                check_context.run.lifecycle
            else {
                tracing::info!(
                    outbox_id = *id,
                    run_id = *run_id,
                    "run is no longer running for aggregate in_progress report; skipping"
                );
                return Ok(());
            };
            let (title, summary, text) = features::github::run_check_run_output(
                github.details_base_url().as_str(),
                check_context,
            );
            let check_state =
                check_run_state_for_mode(mode, RawCheckRunState::InProgress { started_at });
            (
                check_state,
                crate::github::client::CheckRunOutput { title, summary, text, annotations: None },
            )
        },
        features::github::CheckRunStage::Completed => {
            let Some((conclusion, started_at, finished_at)) =
                terminal_run_info(&check_context.run.lifecycle)
            else {
                tracing::info!(
                    outbox_id = *id,
                    run_id = *run_id,
                    "run is not terminal when aggregate completed check run report ran; skipping"
                );
                return Ok(());
            };
            let (title, summary, text) = features::github::run_check_run_output(
                github.details_base_url().as_str(),
                check_context,
            );
            let check_state = check_run_state_for_mode(
                mode,
                RawCheckRunState::Completed { started_at, finished_at, conclusion },
            );
            (
                check_state,
                crate::github::client::CheckRunOutput { title, summary, text, annotations: None },
            )
        },
    };

    if check_context.run.lifecycle != database::queries::ci_runs::RunLifecycle::Held {
        assert_shadow_check_state(mode, &check_state);
    }
    let request = crate::github::client::UpdateCheckRunRequest {
        name: check_name,
        details_url,
        state: check_state,
        output,
    };
    let target = features::github::CheckRunTarget::Run(run_id);
    let target_state = CheckRunTargetState::for_delivery(
        check_context.run.github_check_run_id,
        is_retry || stage != features::github::CheckRunStage::Queued,
    );
    let outcome = send_check_run(
        github,
        &check_context.project,
        external_id(target),
        &check_context.run.head_sha,
        target_state,
        &request,
    )
    .await;

    persist_check_run_outcome(
        pool,
        id,
        &check_context.project,
        &features::github::AGGREGATE_JOB_NAME,
        target,
        stage,
        outcome,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn shadow_check_run_state_is_always_completed_neutral_with_ordered_timestamps() {
        let created = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400);
        let started = created + time::Duration::seconds(10);
        let finished = started + time::Duration::seconds(20);

        let queued = crate::github::check_run_state_for_mode(
            database::types::ProjectMode::Shadow,
            crate::github::RawCheckRunState::Queued { created_at: created },
        );
        let expected_created = crate::github::format_rfc3339(created);
        assert_eq!(
            queued,
            crate::github::client::CheckRunState::Completed {
                started_at: Some(expected_created.clone()),
                completed_at: expected_created,
                conclusion: features::github::CheckRunConclusion::Neutral,
            }
        );

        let running = crate::github::check_run_state_for_mode(
            database::types::ProjectMode::Shadow,
            crate::github::RawCheckRunState::InProgress { started_at: started },
        );
        let expected_started = crate::github::format_rfc3339(started);
        assert_eq!(
            running,
            crate::github::client::CheckRunState::Completed {
                started_at: Some(expected_started.clone()),
                completed_at: expected_started.clone(),
                conclusion: features::github::CheckRunConclusion::Neutral,
            }
        );

        for raw_conclusion in [
            features::github::CheckRunConclusion::Success,
            features::github::CheckRunConclusion::Failure,
            features::github::CheckRunConclusion::Cancelled,
            features::github::CheckRunConclusion::TimedOut,
        ] {
            let shadow_completed = crate::github::check_run_state_for_mode(
                database::types::ProjectMode::Shadow,
                crate::github::RawCheckRunState::Completed {
                    started_at: Some(started),
                    finished_at: finished,
                    conclusion: raw_conclusion,
                },
            );
            assert_eq!(
                shadow_completed,
                crate::github::client::CheckRunState::Completed {
                    started_at: Some(expected_started.clone()),
                    completed_at: crate::github::format_rfc3339(finished),
                    conclusion: features::github::CheckRunConclusion::Neutral,
                }
            );
            let gate_completed = crate::github::check_run_state_for_mode(
                database::types::ProjectMode::Gate,
                crate::github::RawCheckRunState::Completed {
                    started_at: Some(started),
                    finished_at: finished,
                    conclusion: raw_conclusion,
                },
            );
            assert_eq!(
                gate_completed,
                crate::github::client::CheckRunState::Completed {
                    started_at: Some(expected_started.clone()),
                    completed_at: crate::github::format_rfc3339(finished),
                    conclusion: raw_conclusion,
                }
            );
        }

        assert_eq!(
            crate::github::check_run_state_for_mode(
                database::types::ProjectMode::Gate,
                crate::github::RawCheckRunState::Queued { created_at: created },
            ),
            crate::github::client::CheckRunState::Queued
        );
        assert_eq!(
            crate::github::check_run_state_for_mode(
                database::types::ProjectMode::Gate,
                crate::github::RawCheckRunState::InProgress { started_at: started },
            ),
            crate::github::client::CheckRunState::InProgress { started_at: Some(expected_started) }
        );
    }

    #[test]
    fn installation_id_update_rejects_noop_transitions() {
        let old = database::types::PositiveBigint::try_from(100).unwrap();
        let fresh = database::types::PositiveBigint::try_from(200).unwrap();
        assert!(crate::github::InstallationIdUpdate::new(Some(old), old).is_none());
        let from_none = crate::github::InstallationIdUpdate::new(None, fresh).unwrap();
        assert_eq!(from_none.expected, None);
        assert_eq!(from_none.next, fresh);
        let replaced = crate::github::InstallationIdUpdate::new(Some(old), fresh).unwrap();
        assert_eq!(replaced.expected, Some(old));
        assert_eq!(replaced.next, fresh);
    }

    #[test]
    fn parse_validated_annotations_filters_invalid_and_splits_into_50_item_batches() {
        let mut raw = vec![
            serde_json::json!({
                "path": "/etc/passwd",
                "start_line": 1,
                "end_line": 1,
                "annotation_level": "failure",
                "message": "absolute"
            }),
            serde_json::json!({
                "path": "../secret.rs",
                "start_line": 1,
                "end_line": 1,
                "annotation_level": "failure",
                "message": "traversal"
            }),
            serde_json::json!({
                "path": "src/lib.rs",
                "start_line": 0,
                "end_line": 1,
                "annotation_level": "warning",
                "message": "zero line"
            }),
            serde_json::json!({
                "path": "src/lib.rs",
                "start_line": 5,
                "end_line": 3,
                "annotation_level": "warning",
                "message": "inverted"
            }),
            serde_json::json!("not an object"),
        ];
        for line_num in 1..=65_u32 {
            raw.push(serde_json::json!({
                "path": "./src\\lib.rs",
                "start_line": line_num,
                "end_line": line_num,
                "start_column": 2,
                "end_column": 1,
                "annotation_level": "failure",
                "message": format!("error {line_num}"),
                "title": "   ",
            }));
        }
        let validated =
            crate::github::parse_validated_annotations(&serde_json::json!({ "annotations": raw }));
        assert_eq!(validated.len(), 65);
        assert_eq!(validated[0].path, "src/lib.rs");
        assert_eq!(validated[0].start_column, Some(2));
        assert_eq!(validated[0].end_column, None);
        assert_eq!(validated[0].title, None);

        let (first, rest) = crate::github::split_annotation_batches(&validated);
        assert_eq!(first.as_ref().map(Vec::len), Some(50));
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].len(), 15);

        let (empty_first, empty_rest) = crate::github::split_annotation_batches(&[]);
        assert!(empty_first.is_none());
        assert_eq!(empty_rest, Vec::<Vec<crate::github::client::CheckRunAnnotation>>::new());
    }

    #[test]
    fn project_sync_staleness_checks_detect_repo_and_metadata_changes() {
        let slug = database::types::ProjectSlug::try_from("garimpo".to_owned()).unwrap();
        let owner = database::types::GithubLogin::try_from("lorenzolfm".to_owned()).unwrap();
        let repo = database::types::GithubRepoName::try_from("garimpo".to_owned()).unwrap();
        let branch = database::types::NonEmptyText::try_from("main".to_owned()).unwrap();
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400);

        let project = database::queries::projects::ProjectRow {
            id: database::types::ProjectId::try_from(1).unwrap(),
            public_id: "01960000-0000-7000-8000-000000000001".parse().unwrap(),
            slug: slug.clone(),
            github_owner: owner.clone(),
            github_repo: repo.clone(),
            github_repo_id: None,
            installation_id: None,
            default_branch: branch.clone(),
            visibility: database::types::ProjectVisibility::Public,
            trusted_authors_only: false,
            trusted_authors: Vec::new(),
            allow_forks: false,
            default_labels: Vec::new(),
            synced_config_toml: None,
            config_override_toml: None,
            config_sync_error: None,
            config_sync_error_at: None,
            enabled: true,
            managed_in_git: None,
            mode: None,
            hold_bot_pull_requests: None,
            created_at: now,
            updated_at: now,
        };

        assert!(crate::github::repo_matches_current(&project, &owner, &repo));
        assert!(crate::github::metadata_matches_current(&project, &slug, &owner, &repo, &branch));

        let other_owner = database::types::GithubLogin::try_from("other".to_owned()).unwrap();
        let other_repo = database::types::GithubRepoName::try_from("other".to_owned()).unwrap();
        let other_slug = database::types::ProjectSlug::try_from("other".to_owned()).unwrap();
        let other_branch = database::types::NonEmptyText::try_from("develop".to_owned()).unwrap();

        assert!(!crate::github::repo_matches_current(&project, &other_owner, &repo));
        assert!(!crate::github::repo_matches_current(&project, &owner, &other_repo));
        assert!(!crate::github::metadata_matches_current(
            &project,
            &other_slug,
            &owner,
            &repo,
            &branch
        ));
        assert!(!crate::github::metadata_matches_current(
            &project,
            &slug,
            &other_owner,
            &repo,
            &branch
        ));
        assert!(!crate::github::metadata_matches_current(
            &project,
            &slug,
            &owner,
            &other_repo,
            &branch
        ));
        assert!(!crate::github::metadata_matches_current(
            &project,
            &slug,
            &owner,
            &repo,
            &other_branch
        ));

        let mut disabled = project;
        disabled.enabled = false;
        assert!(crate::github::repo_matches_current(&disabled, &owner, &repo));
        assert!(!crate::github::metadata_matches_current(&disabled, &slug, &owner, &repo, &branch));
    }
}
