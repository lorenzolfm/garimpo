pub mod client;
pub mod jwt;

pub use crate::github::client::ApiBaseUrl;
pub use crate::github::client::CheckRunOutput;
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

fn started_at_of(lifecycle: &database::queries::ci_runs::JobLifecycle) -> Option<String> {
    match lifecycle {
        database::queries::ci_runs::JobLifecycle::Running { started_at, .. }
        | database::queries::ci_runs::JobLifecycle::Succeeded { started_at, .. } => {
            Some(format_rfc3339(*started_at))
        },
        database::queries::ci_runs::JobLifecycle::Failed { started_at, .. }
        | database::queries::ci_runs::JobLifecycle::Cancelled { started_at, .. }
        | database::queries::ci_runs::JobLifecycle::TimedOut { started_at, .. }
        | database::queries::ci_runs::JobLifecycle::WorkerLost { started_at, .. } => {
            started_at.map(format_rfc3339)
        },
        database::queries::ci_runs::JobLifecycle::Queued { .. }
        | database::queries::ci_runs::JobLifecycle::Leased { .. } => None,
    }
}

fn finished_at_of(lifecycle: &database::queries::ci_runs::JobLifecycle) -> Option<String> {
    match lifecycle {
        database::queries::ci_runs::JobLifecycle::Succeeded { finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::Failed { finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::Cancelled { finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::TimedOut { finished_at, .. }
        | database::queries::ci_runs::JobLifecycle::WorkerLost { finished_at, .. } => {
            Some(format_rfc3339(*finished_at))
        },
        database::queries::ci_runs::JobLifecycle::Queued { .. }
        | database::queries::ci_runs::JobLifecycle::Leased { .. }
        | database::queries::ci_runs::JobLifecycle::Running { .. } => None,
    }
}

impl crate::outbox::Outside for features::github::ReportCheckRun {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        let Some(github) = context.github else {
            tracing::warn!(
                outbox_id = *id,
                job_id = message.job_id,
                stage = ?message.stage,
                "skipping GitHub Check Run report because GitHub App is not configured"
            );
            return Ok(());
        };
        let job_id = database::types::JobId::try_from(message.job_id)
            .map_err(|error| format!("invalid job_id {}: {error}", message.job_id))?;
        let pool = context.database.pool();
        let need_logs = message.stage == features::github::CheckRunStage::Completed;
        let loaded = pool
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
            .await?;
        let Some((check_context, log_tail)) = loaded else {
            tracing::warn!(
                outbox_id = *id,
                job_id = *job_id,
                "job vanished before check run report"
            );
            return Ok(());
        };

        let owner = check_context.project.github_owner.as_str();
        let repo = check_context.project.github_repo.as_str();
        let installation_id = check_context.project.installation_id;
        let check_name = features::github::check_run_name(&check_context.job.name);
        let details_url =
            features::github::details_url(github.details_base_url().as_str(), check_context.run.id);
        let external_id = (*check_context.job.id).to_string();

        let created_check_run_id = match message.stage {
            features::github::CheckRunStage::Queued => {
                if check_context.job.github_check_run_id.is_some() {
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
                    status: "queued",
                    started_at: None,
                    completed_at: None,
                    conclusion: None,
                    output: crate::github::client::CheckRunOutput { title, summary, text: None },
                };
                Some(github.create_check_run(installation_id, owner, repo, &request).await?)
            },
            features::github::CheckRunStage::InProgress => {
                let title = format!("{check_name}: in progress");
                let summary = format!(
                    "Run #{} running on `{}`.",
                    *check_context.run.id,
                    check_context.run.ref_name.as_str()
                );
                let started_at = started_at_of(&check_context.job.lifecycle);
                if let Some(check_run_id) = check_context.job.github_check_run_id {
                    let request = crate::github::client::UpdateCheckRunRequest {
                        details_url,
                        status: "in_progress",
                        started_at,
                        completed_at: None,
                        conclusion: None,
                        output: crate::github::client::CheckRunOutput {
                            title,
                            summary,
                            text: None,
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
                        status: "in_progress",
                        started_at,
                        completed_at: None,
                        conclusion: None,
                        output: crate::github::client::CheckRunOutput {
                            title,
                            summary,
                            text: None,
                        },
                    };
                    Some(github.create_check_run(installation_id, owner, repo, &request).await?)
                }
            },
            features::github::CheckRunStage::Completed => {
                let Some(conclusion) =
                    features::github::conclusion_for(&check_context.job.lifecycle)
                else {
                    tracing::info!(
                        outbox_id = *id,
                        job_id = *job_id,
                        "job is not terminal when completed check run report ran; skipping"
                    );
                    return Ok(());
                };
                let (title, summary) = features::github::check_run_output_header(&check_context);
                let tail = log_tail.unwrap_or(database::queries::ci_runs::LogTail {
                    bytes: Vec::new(),
                    truncated: false,
                });
                let text = features::github::format_log_tail_markdown(
                    &tail.bytes,
                    tail.truncated,
                    features::github::CHECK_RUN_OUTPUT_BYTES_MAX,
                );
                let started_at = started_at_of(&check_context.job.lifecycle);
                let completed_at = finished_at_of(&check_context.job.lifecycle);
                if let Some(check_run_id) = check_context.job.github_check_run_id {
                    let request = crate::github::client::UpdateCheckRunRequest {
                        details_url,
                        status: "completed",
                        started_at,
                        completed_at,
                        conclusion: Some(conclusion.as_str()),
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
                        status: "completed",
                        started_at,
                        completed_at,
                        conclusion: Some(conclusion.as_str()),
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
}
