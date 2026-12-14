pub mod client;
pub mod jwt;

pub use crate::github::client::ApiBaseUrl;
pub use crate::github::client::CheckRunOutput;
pub use crate::github::client::CheckRunState;
pub use crate::github::client::Client;
pub use crate::github::client::CreateCheckRunRequest;
pub use crate::github::client::DEFAULT_API_BASE_URL;
pub use crate::github::client::DetailsBaseUrl;
pub use crate::github::client::GithubError;
pub use crate::github::client::UpdateCheckRunRequest;
pub use crate::github::jwt::AppPrivateKey;
pub use crate::github::jwt::JwtError;

fn format_rfc3339(at: time::OffsetDateTime) -> String {
    at.to_offset(time::UtcOffset::UTC)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|error| unreachable!("OffsetDateTime always formats as RFC3339: {error}"))
}

fn terminal_check_info(
    lifecycle: &database::queries::ci_runs::JobLifecycle,
) -> Option<(features::github::CheckRunConclusion, Option<String>, String)> {
    match lifecycle {
        database::queries::ci_runs::JobLifecycle::Queued { .. }
        | database::queries::ci_runs::JobLifecycle::Leased { .. }
        | database::queries::ci_runs::JobLifecycle::Running { .. } => None,
        database::queries::ci_runs::JobLifecycle::Succeeded { started_at, finished_at, .. } => {
            Some((
                features::github::CheckRunConclusion::Success,
                Some(format_rfc3339(*started_at)),
                format_rfc3339(*finished_at),
            ))
        },
        database::queries::ci_runs::JobLifecycle::Failed { started_at, finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::WorkerLost {
            started_at, finished_at, ..
        } => Some((
            features::github::CheckRunConclusion::Failure,
            started_at.map(format_rfc3339),
            format_rfc3339(*finished_at),
        )),
        database::queries::ci_runs::JobLifecycle::Cancelled { started_at, finished_at, .. } => {
            Some((
                features::github::CheckRunConclusion::Cancelled,
                started_at.map(format_rfc3339),
                format_rfc3339(*finished_at),
            ))
        },
        database::queries::ci_runs::JobLifecycle::TimedOut { started_at, finished_at, .. } => {
            Some((
                features::github::CheckRunConclusion::TimedOut,
                started_at.map(format_rfc3339),
                format_rfc3339(*finished_at),
            ))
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
        let job_id = message.job_id();
        let stage = message.stage();
        let Some(github) = context.github else {
            tracing::warn!(
                outbox_id = *id,
                job_id = *job_id,
                ?stage,
                "skipping GitHub Check Run report because GitHub App is not configured"
            );
            return Ok(());
        };
        let pool = context.database.pool();
        let need_logs = stage == features::github::CheckRunStage::Completed;
        let loaded = match pool
            .read(async move |connection| {
                let Some(check_context) =
                    database::queries::ci_runs::get_job_check_context(connection, job_id).await?
                else {
                    return Ok(None);
                };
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
                Ok(Some((check_context, log_tail)))
            })
            .await
        {
            Ok(loaded) => loaded,
            Err(error) => {
                features::metrics::record_check_run_failure(None, None, stage);
                return Err(error.into());
            },
        };
        let Some((check_context, log_tail)) = loaded else {
            tracing::warn!(
                outbox_id = *id,
                job_id = *job_id,
                "job vanished before check run report"
            );
            return Ok(());
        };

        let project_slug = check_context.project.slug.as_str().to_owned();
        let job_name = check_context.job.name.as_str().to_owned();
        let reported =
            report_check_run_inner(&pool, &github, id, job_id, stage, &check_context, log_tail)
                .await;
        if let Err(error) = reported {
            features::metrics::record_check_run_failure(
                Some(&project_slug),
                Some(&job_name),
                stage,
            );
            return Err(error);
        }
        Ok(())
    }
}

async fn report_check_run_inner(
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
    let check_name = features::github::check_run_name(&check_context.job.name);
    let details_url =
        features::github::details_url(github.details_base_url().as_str(), check_context.run.id);
    let external_id = (*check_context.job.id).to_string();

    let created_check_run_id = match stage {
        features::github::CheckRunStage::Queued => {
            if check_context.job.github_check_run_id.is_some()
                || terminal_check_info(&check_context.job.lifecycle).is_some()
            {
                return Ok(());
            }
            let title = format!("{check_name}: queued");
            let summary = format!(
                "Run #{} queued for `{}`.",
                *check_context.run.id,
                check_context.run.ref_name.as_str()
            );
            let request = crate::github::client::CreateCheckRunRequest {
                name: check_name,
                head_sha: check_context.run.head_sha.as_str().to_owned(),
                external_id,
                details_url,
                state: crate::github::client::CheckRunState::Queued,
                output: crate::github::client::CheckRunOutput { title, summary, text: None },
            };
            Some(github.create_check_run(installation_id, owner, repo, &request).await?)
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
            let title = format!("{check_name}: in progress");
            let summary = format!(
                "Run #{} running on `{}`.",
                *check_context.run.id,
                check_context.run.ref_name.as_str()
            );
            let check_state = crate::github::client::CheckRunState::InProgress {
                started_at: Some(format_rfc3339(*started_at)),
            };
            if let Some(check_run_id) = check_context.job.github_check_run_id {
                let request = crate::github::client::UpdateCheckRunRequest {
                    details_url,
                    state: check_state,
                    output: crate::github::client::CheckRunOutput { title, summary, text: None },
                };
                github
                    .update_check_run(installation_id, owner, repo, check_run_id, &request)
                    .await?;
                None
            } else {
                let request = crate::github::client::CreateCheckRunRequest {
                    name: check_name,
                    head_sha: check_context.run.head_sha.as_str().to_owned(),
                    external_id,
                    details_url,
                    state: check_state,
                    output: crate::github::client::CheckRunOutput { title, summary, text: None },
                };
                Some(github.create_check_run(installation_id, owner, repo, &request).await?)
            }
        },
        features::github::CheckRunStage::Completed => {
            let Some((conclusion, started_at, completed_at)) =
                terminal_check_info(&check_context.job.lifecycle)
            else {
                tracing::info!(
                    outbox_id = *id,
                    job_id = *job_id,
                    "job is not terminal when completed check run report ran; skipping"
                );
                return Ok(());
            };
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
            let check_state = crate::github::client::CheckRunState::Completed {
                started_at,
                completed_at,
                conclusion,
            };
            if let Some(check_run_id) = check_context.job.github_check_run_id {
                let request = crate::github::client::UpdateCheckRunRequest {
                    details_url,
                    state: check_state,
                    output: crate::github::client::CheckRunOutput {
                        title,
                        summary,
                        text: Some(text),
                    },
                };
                github
                    .update_check_run(installation_id, owner, repo, check_run_id, &request)
                    .await?;
                None
            } else {
                let request = crate::github::client::CreateCheckRunRequest {
                    name: check_name,
                    head_sha: check_context.run.head_sha.as_str().to_owned(),
                    external_id,
                    details_url,
                    state: check_state,
                    output: crate::github::client::CheckRunOutput {
                        title,
                        summary,
                        text: Some(text),
                    },
                };
                Some(github.create_check_run(installation_id, owner, repo, &request).await?)
            }
        },
    };

    if let Some(check_run_id) = created_check_run_id {
        let outcome = pool
            .write(async move |connection| {
                database::queries::ci_runs::set_job_github_check_run_id(
                    connection,
                    job_id,
                    check_run_id,
                )
                .await
            })
            .await?;
        tracing::info!(
            outbox_id = *id,
            job_id = *job_id,
            check_run_id = *check_run_id,
            ?outcome,
            "stored GitHub Check Run id"
        );
    }
    Ok(())
}
