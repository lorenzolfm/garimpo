pub mod client;
pub mod jwt;

pub use crate::github::client::ApiBaseUrl;
pub use crate::github::client::CheckRunOutput;
pub use crate::github::client::CheckRunState;
pub use crate::github::client::Client;
pub use crate::github::client::CreateCheckRunRequest;
pub use crate::github::client::CreatedCheckRun;
pub use crate::github::client::DEFAULT_API_BASE_URL;
pub use crate::github::client::DetailsBaseUrl;
pub use crate::github::client::GithubError;
pub use crate::github::client::RepoFileFetch;
pub use crate::github::client::RepoFileLookup;
pub use crate::github::client::RepoIdLookup;
pub use crate::github::client::RepoInstallation;
pub use crate::github::client::UpdateCheckRunRequest;
pub use crate::github::jwt::AppPrivateKey;
pub use crate::github::jwt::JwtError;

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
        database::queries::ci_runs::RunLifecycle::Pending
        | database::queries::ci_runs::RunLifecycle::Running { .. } => None,
        database::queries::ci_runs::RunLifecycle::Succeeded { started_at, finished_at }
        | database::queries::ci_runs::RunLifecycle::Failed { started_at, finished_at } => {
            Some((conclusion, Some(*started_at), *finished_at))
        },
        database::queries::ci_runs::RunLifecycle::Cancelled { started_at, finished_at, .. } => {
            Some((conclusion, *started_at, *finished_at))
        },
    }
}

impl crate::outbox::Outside for features::github::ReportCheckRun {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        let stage = message.stage();
        match message.target() {
            features::github::CheckRunTarget::Job(job_id) => {
                tracing::Span::current().record("job_id", *job_id);
            },
            features::github::CheckRunTarget::Run(run_id) => {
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
        let pool = context.database.pool();
        let target = message.target();
        let target_guard = github.lock_check_run_target(target).await;
        let result = match target {
            features::github::CheckRunTarget::Job(job_id) => {
                handle_job_check_run(&pool, &github, id, job_id, stage).await
            },
            features::github::CheckRunTarget::Run(run_id) => {
                handle_run_check_run(&pool, &github, id, run_id, stage).await
            },
        };
        drop(target_guard);
        result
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

impl crate::outbox::Outside for features::github::SyncProjectConfig {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        let project_id = message.project_id();
        let Some(github) = context.github else {
            tracing::warn!(
                outbox_id = *id,
                project_id = *project_id,
                "skipping garimpo.toml sync because GitHub App is not configured"
            );
            return Ok(());
        };
        let pool = context.database.pool();
        let Some(project) = pool
            .read(async move |connection| {
                database::queries::ci_projects::find_project_by_id(connection, project_id).await
            })
            .await?
        else {
            tracing::debug!(
                outbox_id = *id,
                project_id = *project_id,
                "skipping garimpo.toml sync for deleted project"
            );
            return Ok(());
        };
        assert_eq!(project.id, project_id);
        if !project.enabled {
            tracing::debug!(
                outbox_id = *id,
                project_id = *project.id,
                slug = project.slug.as_str(),
                "skipping garimpo.toml sync for disabled project"
            );
            return Ok(());
        }
        let fetched = match fetch_project_repo_config(&github, &project).await {
            Ok(fetched) => fetched,
            Err(crate::github::client::GithubError::AppNotInstalled { owner, repo }) => {
                tracing::warn!(
                    outbox_id = *id,
                    project_id = *project.id,
                    slug = project.slug.as_str(),
                    owner = owner.as_str(),
                    repo = repo.as_str(),
                    "skipping garimpo.toml sync because GitHub App is not installed"
                );
                if let Some(expected_id) = project.installation_id {
                    clear_uninstalled_installation_id(&pool, project.id, expected_id).await;
                }
                return Ok(());
            },
            Err(crate::github::client::GithubError::InvalidResponse(reason)) => {
                tracing::warn!(
                    outbox_id = *id,
                    project_id = *project.id,
                    slug = project.slug.as_str(),
                    %reason,
                    "ignoring unreadable garimpo.toml response from GitHub"
                );
                return Ok(());
            },
            Err(error) => return Err(error.into()),
        };
        match apply_fetched_project_repo_config(&pool, &project, fetched).await? {
            RepoConfigSyncOutcome::Synced { targets } => {
                tracing::info!(
                    outbox_id = *id,
                    project_id = *project.id,
                    slug = project.slug.as_str(),
                    branch = &*project.default_branch,
                    targets,
                    "synced garimpo.toml from GitHub"
                );
            },
            RepoConfigSyncOutcome::NotFound => {
                tracing::debug!(
                    outbox_id = *id,
                    project_id = *project.id,
                    slug = project.slug.as_str(),
                    branch = &*project.default_branch,
                    "no garimpo.toml found on default branch"
                );
            },
            RepoConfigSyncOutcome::ProjectNotFound => {
                tracing::debug!(
                    outbox_id = *id,
                    project_id = *project.id,
                    slug = project.slug.as_str(),
                    "project disappeared before garimpo.toml sync completed"
                );
            },
            RepoConfigSyncOutcome::ProjectDisabled => {
                tracing::debug!(
                    outbox_id = *id,
                    project_id = *project.id,
                    slug = project.slug.as_str(),
                    "project was disabled before garimpo.toml sync completed"
                );
            },
            RepoConfigSyncOutcome::InvalidConfig(reason) => {
                tracing::warn!(
                    outbox_id = *id,
                    project_id = *project.id,
                    slug = project.slug.as_str(),
                    branch = &*project.default_branch,
                    %reason,
                    "ignored invalid garimpo.toml from GitHub"
                );
            },
        }
        Ok(())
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
        CheckRunLoad::Deferred(reason) => return Err(reason.into()),
        CheckRunLoad::Ready(ready) => ready,
    };
    let span = tracing::Span::current();
    span.record("run_id", *check_context.run.id);
    span.record("project", check_context.project.slug.as_str());

    let reported =
        report_job_check_run_inner(pool, github, id, job_id, stage, &check_context, log_tail).await;
    if let Err(error) = reported {
        features::metrics::record_check_run_failure(
            Some(features::metrics::CheckRunTarget {
                project_slug: &check_context.project.slug,
                check_name: &check_context.job.name,
            }),
            stage,
        );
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
        CheckRunLoad::Deferred(reason) => return Err(reason.into()),
        CheckRunLoad::Ready(ready) => ready,
    };

    tracing::Span::current().record("project", check_context.project.slug.as_str());

    let reported =
        report_run_check_run_inner(pool, github, id, run_id, stage, &check_context).await;
    if let Err(error) = reported {
        features::metrics::record_check_run_failure(
            Some(features::metrics::CheckRunTarget {
                project_slug: &check_context.project.slug,
                check_name: &features::github::AGGREGATE_JOB_NAME,
            }),
            stage,
        );
        return Err(error);
    }
    Ok(())
}

async fn handle_app_not_installed(
    pool: &database::Pool,
    id: database::queries::outbox::MessageId,
    project: &database::queries::ci_projects::Project,
    check_name: &database::types::ci::JobName,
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

async fn report_job_check_run_inner(
    pool: &database::Pool,
    github: &crate::github::Client,
    id: database::queries::outbox::MessageId,
    job_id: database::types::JobId,
    stage: features::github::CheckRunStage,
    check_context: &database::queries::ci_runs::JobCheckContext,
    log_tail: Option<database::queries::ci_runs::LogTail>,
) -> Result<(), crate::outbox::Error> {
    let owner = &check_context.project.github_owner;
    let repo = &check_context.project.github_repo;
    let installation_id = check_context.project.installation_id;
    let check_name = features::github::check_run_name(
        check_context.run.trigger.event(),
        &check_context.job.name,
    );
    let details_url =
        features::github::details_url(github.details_base_url().as_str(), check_context.run.id);
    let external_id = (*check_context.job.id).to_string();

    let mode = check_context.project.mode;
    let (check_state, output) = match stage {
        features::github::CheckRunStage::Queued => {
            if check_context.covered_by_pull_request
                || check_context.job.github_check_run_id.is_some()
                || !matches!(
                    check_context.job.lifecycle,
                    database::queries::ci_runs::JobLifecycle::Queued { .. }
                        | database::queries::ci_runs::JobLifecycle::Leased { .. }
                )
            {
                return Ok(());
            }
            let (title, summary) = features::github::queued_check_run_output_header(
                mode,
                &check_context.job.name,
                &check_context.run,
            );
            let check_state = check_run_state_for_mode(
                mode,
                RawCheckRunState::Queued { created_at: check_context.job.created_at },
            );
            (check_state, crate::github::client::CheckRunOutput { title, summary, text: None })
        },
        features::github::CheckRunStage::InProgress => {
            if check_context.covered_by_pull_request
                && check_context.job.github_check_run_id.is_none()
            {
                return Ok(());
            }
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
            let (title, summary) = features::github::check_run_output_header(check_context);
            let check_state = check_run_state_for_mode(
                mode,
                RawCheckRunState::InProgress { started_at: *started_at },
            );
            (check_state, crate::github::client::CheckRunOutput { title, summary, text: None })
        },
        features::github::CheckRunStage::Completed => {
            if check_context.covered_by_pull_request
                && check_context.job.github_check_run_id.is_none()
            {
                return Ok(());
            }
            let Some((started_at, finished_at)) = terminal_timestamps(&check_context.job.lifecycle)
            else {
                tracing::info!(
                    outbox_id = *id,
                    job_id = *job_id,
                    "job is not terminal when completed check run report ran; skipping"
                );
                return Ok(());
            };
            let raw_conclusion =
                features::github::conclusion_for(mode, &check_context.job.lifecycle)
                    .unwrap_or_else(|| {
                        unreachable!("terminal job lifecycle always has a conclusion")
                    });
            let conclusion = if check_context.covered_by_pull_request
                && raw_conclusion != features::github::CheckRunConclusion::Success
            {
                features::github::CheckRunConclusion::Neutral
            } else {
                raw_conclusion
            };
            let raw_state = RawCheckRunState::Completed { started_at, finished_at, conclusion };
            let (title, summary) = features::github::check_run_output_header(check_context);
            let tail = log_tail.unwrap_or(database::queries::ci_runs::LogTail {
                bytes: Vec::new(),
                truncated: false,
            });
            let text = features::github::format_log_tail_markdown(
                &tail.bytes,
                tail.truncated,
                features::github::CHECK_RUN_OUTPUT_BYTES_MAX,
            );
            let check_state = check_run_state_for_mode(mode, raw_state);
            (
                check_state,
                crate::github::client::CheckRunOutput { title, summary, text: Some(text) },
            )
        },
    };

    if stage == features::github::CheckRunStage::Queued {
        assert!(check_context.job.github_check_run_id.is_none());
    }
    assert_shadow_check_state(mode, &check_state);
    let outcome = if let Some(check_run_id) = check_context.job.github_check_run_id {
        let request = crate::github::client::UpdateCheckRunRequest {
            name: check_name,
            details_url,
            state: check_state,
            output,
        };
        github
            .update_check_run(installation_id, owner, repo, check_run_id, &request)
            .await
            .map(|refreshed| (None, refreshed))
    } else {
        let request = crate::github::client::CreateCheckRunRequest {
            name: check_name,
            head_sha: check_context.run.head_sha.as_str().to_owned(),
            external_id,
            details_url,
            state: check_state,
            output,
        };
        github
            .create_check_run(installation_id, owner, repo, &request)
            .await
            .map(|created| (Some(created.check_run_id), created.refreshed_installation_id))
    };

    let (created_check_run_id, refreshed_installation_id) = match outcome {
        Ok(values) => values,
        Err(crate::github::client::GithubError::AppNotInstalled { owner, repo }) => {
            handle_app_not_installed(
                pool,
                id,
                &check_context.project,
                &check_context.job.name,
                stage,
                &owner,
                &repo,
            )
            .await;
            return Ok(());
        },
        Err(error) => return Err(error.into()),
    };

    let refreshed_installation_id =
        refreshed_installation_id.filter(|&fresh_id| Some(fresh_id) != installation_id);
    if created_check_run_id.is_some() || refreshed_installation_id.is_some() {
        let project_id = check_context.project.id;
        let (check_outcome, install_outcome) = pool
            .write(async move |connection| {
                let check_outcome = match created_check_run_id {
                    Some(check_run_id) => Some(
                        database::queries::ci_runs::set_job_github_check_run_id(
                            connection,
                            job_id,
                            check_run_id,
                        )
                        .await?,
                    ),
                    None => None,
                };
                if stage != features::github::CheckRunStage::Completed
                    && check_outcome
                        == Some(database::queries::ci_runs::SetCheckRunIdOutcome::Updated)
                    && database::queries::ci_runs::is_job_terminal(connection, job_id).await?
                    && !completion_pending(
                        connection,
                        features::github::CheckRunTarget::Job(job_id),
                    )
                    .await?
                {
                    features::github::enqueue_job_check_run_completed(connection, job_id).await?;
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
        if let (Some(check_run_id), Some(outcome)) = (created_check_run_id, check_outcome) {
            tracing::info!(
                outbox_id = *id,
                job_id = *job_id,
                check_run_id = *check_run_id,
                ?outcome,
                "stored GitHub Check Run id"
            );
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
    Ok(())
}

async fn report_run_check_run_inner(
    pool: &database::Pool,
    github: &crate::github::Client,
    id: database::queries::outbox::MessageId,
    run_id: database::types::RunId,
    stage: features::github::CheckRunStage,
    check_context: &database::queries::ci_runs::RunCheckContext,
) -> Result<(), crate::outbox::Error> {
    let owner = &check_context.project.github_owner;
    let repo = &check_context.project.github_repo;
    let installation_id = check_context.project.installation_id;
    let check_name = features::github::check_run_name(
        check_context.run.trigger.event(),
        &features::github::AGGREGATE_JOB_NAME,
    );
    let details_url =
        features::github::details_url(github.details_base_url().as_str(), check_context.run.id);
    let external_id = format!("run-{}", *check_context.run.id);
    let mode = check_context.project.mode;

    let outcome = match stage {
        features::github::CheckRunStage::Queued => {
            if check_context.covered_by_pull_request
                || check_context.run.github_check_run_id.is_some()
                || check_context.run.lifecycle != database::queries::ci_runs::RunLifecycle::Pending
            {
                return Ok(());
            }
            let (title, summary) = features::github::queued_check_run_output_header(
                mode,
                &features::github::AGGREGATE_JOB_NAME,
                &check_context.run,
            );
            let check_state = check_run_state_for_mode(
                mode,
                RawCheckRunState::Queued { created_at: check_context.run.created_at },
            );
            assert_shadow_check_state(mode, &check_state);
            let request = crate::github::client::CreateCheckRunRequest {
                name: check_name,
                head_sha: check_context.run.head_sha.as_str().to_owned(),
                external_id,
                details_url,
                state: check_state,
                output: crate::github::client::CheckRunOutput { title, summary, text: None },
            };
            github
                .create_check_run(installation_id, owner, repo, &request)
                .await
                .map(|created| (Some(created.check_run_id), created.refreshed_installation_id))
        },
        features::github::CheckRunStage::InProgress => {
            if check_context.covered_by_pull_request
                && check_context.run.github_check_run_id.is_none()
            {
                return Ok(());
            }
            let database::queries::ci_runs::RunLifecycle::Running { started_at } =
                check_context.run.lifecycle
            else {
                tracing::info!(
                    outbox_id = *id,
                    run_id = *run_id,
                    "run is no longer running for aggregate in_progress report; skipping"
                );
                return Ok(());
            };
            let (title, summary, text) = features::github::run_check_run_output(check_context);
            let check_state =
                check_run_state_for_mode(mode, RawCheckRunState::InProgress { started_at });
            assert_shadow_check_state(mode, &check_state);
            if let Some(check_run_id) = check_context.run.github_check_run_id {
                let request = crate::github::client::UpdateCheckRunRequest {
                    name: check_name,
                    details_url,
                    state: check_state,
                    output: crate::github::client::CheckRunOutput { title, summary, text },
                };
                github
                    .update_check_run(installation_id, owner, repo, check_run_id, &request)
                    .await
                    .map(|refreshed| (None, refreshed))
            } else {
                let request = crate::github::client::CreateCheckRunRequest {
                    name: check_name,
                    head_sha: check_context.run.head_sha.as_str().to_owned(),
                    external_id,
                    details_url,
                    state: check_state,
                    output: crate::github::client::CheckRunOutput { title, summary, text },
                };
                github
                    .create_check_run(installation_id, owner, repo, &request)
                    .await
                    .map(|created| (Some(created.check_run_id), created.refreshed_installation_id))
            }
        },
        features::github::CheckRunStage::Completed => {
            if check_context.covered_by_pull_request
                && check_context.run.github_check_run_id.is_none()
            {
                return Ok(());
            }
            let Some((raw_conclusion, started_at, finished_at)) =
                terminal_run_info(&check_context.run.lifecycle)
            else {
                tracing::info!(
                    outbox_id = *id,
                    run_id = *run_id,
                    "run is not terminal when aggregate completed check run report ran; skipping"
                );
                return Ok(());
            };
            let conclusion = if check_context.covered_by_pull_request
                && raw_conclusion != features::github::CheckRunConclusion::Success
            {
                features::github::CheckRunConclusion::Neutral
            } else {
                raw_conclusion
            };
            let (title, summary, text) = features::github::run_check_run_output(check_context);
            let check_state = check_run_state_for_mode(
                mode,
                RawCheckRunState::Completed { started_at, finished_at, conclusion },
            );
            assert_shadow_check_state(mode, &check_state);
            if let Some(check_run_id) = check_context.run.github_check_run_id {
                let request = crate::github::client::UpdateCheckRunRequest {
                    name: check_name,
                    details_url,
                    state: check_state,
                    output: crate::github::client::CheckRunOutput { title, summary, text },
                };
                github
                    .update_check_run(installation_id, owner, repo, check_run_id, &request)
                    .await
                    .map(|refreshed| (None, refreshed))
            } else {
                let request = crate::github::client::CreateCheckRunRequest {
                    name: check_name,
                    head_sha: check_context.run.head_sha.as_str().to_owned(),
                    external_id,
                    details_url,
                    state: check_state,
                    output: crate::github::client::CheckRunOutput { title, summary, text },
                };
                github
                    .create_check_run(installation_id, owner, repo, &request)
                    .await
                    .map(|created| (Some(created.check_run_id), created.refreshed_installation_id))
            }
        },
    };

    let (created_check_run_id, refreshed_installation_id) = match outcome {
        Ok(values) => values,
        Err(crate::github::client::GithubError::AppNotInstalled { owner, repo }) => {
            handle_app_not_installed(
                pool,
                id,
                &check_context.project,
                &features::github::AGGREGATE_JOB_NAME,
                stage,
                &owner,
                &repo,
            )
            .await;
            return Ok(());
        },
        Err(error) => return Err(error.into()),
    };

    let refreshed_installation_id =
        refreshed_installation_id.filter(|&fresh_id| Some(fresh_id) != installation_id);
    if created_check_run_id.is_some() || refreshed_installation_id.is_some() {
        let project_id = check_context.project.id;
        let (check_outcome, install_outcome) = pool
            .write(async move |connection| {
                let check_outcome = match created_check_run_id {
                    Some(check_run_id) => Some(
                        database::queries::ci_runs::set_run_github_check_run_id(
                            connection,
                            run_id,
                            check_run_id,
                        )
                        .await?,
                    ),
                    None => None,
                };
                if stage != features::github::CheckRunStage::Completed
                    && check_outcome
                        == Some(database::queries::ci_runs::SetCheckRunIdOutcome::Updated)
                    && database::queries::ci_runs::is_run_terminal(connection, run_id).await?
                    && !completion_pending(
                        connection,
                        features::github::CheckRunTarget::Run(run_id),
                    )
                    .await?
                {
                    features::github::enqueue_run_check_run_completed(connection, run_id).await?;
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
        if let (Some(check_run_id), Some(outcome)) = (created_check_run_id, check_outcome) {
            tracing::info!(
                outbox_id = *id,
                run_id = *run_id,
                check_run_id = *check_run_id,
                ?outcome,
                "stored aggregate GitHub Check Run id"
            );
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
}
