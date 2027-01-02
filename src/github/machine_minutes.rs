#[derive(serde::Deserialize)]
struct LabelledPullRequest {
    labels: Vec<PullRequestLabel>,
}

#[derive(serde::Deserialize)]
struct PullRequestLabel {
    name: String,
}

async fn read_labels(
    github: &crate::github::Client,
    report: &features::machine_minutes::Report,
) -> Result<Vec<String>, crate::github::client::GithubError> {
    let features::machine_minutes::Report { project, pr_number, .. } = report;
    let path = format!(
        "/repos/{}/{}/pulls/{}",
        project.github_owner.as_str(),
        project.github_repo.as_str(),
        **pr_number
    );
    let read = crate::github::client::RepoRead {
        scope: crate::github::client::RepoTokenScope::PullRequestsRead,
        path: &path,
        graphql: None,
    };
    let body = github
        .read_repository(&project.github_owner, &project.github_repo, project.installation_id, read)
        .await?;
    let pull_request: LabelledPullRequest = serde_json::from_value(body).map_err(|error| {
        crate::github::client::GithubError::InvalidResponse(format!(
            "pull request without readable labels: {error}"
        ))
    })?;
    Ok(pull_request.labels.into_iter().map(|label| label.name).collect())
}

async fn send_report(
    github: &crate::github::Client,
    report: &features::machine_minutes::Report,
    target: features::github::CheckRunTarget,
    is_retry: bool,
) -> Result<crate::github::SentCheckRun, crate::github::client::GithubError> {
    assert_eq!(report.run.project_id, report.project.id);
    assert_eq!(report.run.trigger.pr_number(), Some(report.pr_number));
    let labels =
        if report.depends_on_labels() { read_labels(github, report).await? } else { Vec::new() };
    let features::machine_minutes::RenderedReport { conclusion, title, summary, text } =
        report.render(&labels);
    let request = crate::github::client::UpdateCheckRunRequest {
        name: features::machine_minutes::CHECK_NAME.to_owned(),
        details_url: features::github::check_run_details_url(
            github.details_base_url().as_str(),
            &report.project,
            &report.run,
        ),
        state: crate::github::check_run_state_for_mode(
            report.project.mode,
            crate::github::RawCheckRunState::Completed {
                started_at: Some(report.started_at),
                finished_at: report.finished_at,
                conclusion,
            },
        ),
        output: crate::github::client::CheckRunOutput { title, summary, text, annotations: None },
    };
    crate::github::send_check_run(
        github,
        &report.project,
        crate::github::external_id(target),
        &report.run.head_sha,
        crate::github::CheckRunTargetState::for_delivery(report.existing_check_run_id, is_retry),
        &request,
    )
    .await
}

pub(super) async fn report(
    pool: &database::Pool,
    github: &crate::github::Client,
    id: database::queries::outbox::MessageId,
    run_id: database::types::RunId,
    is_retry: bool,
) -> Result<(), crate::outbox::Error> {
    let stage = features::github::CheckRunStage::Completed;
    let loaded = match pool
        .read(async move |connection| {
            features::machine_minutes::load_report(connection, run_id).await
        })
        .await
    {
        Ok(loaded) => loaded,
        Err(error) => {
            features::metrics::record_check_run_failure(None, stage);
            return Err(error.into());
        },
    };
    let features::machine_minutes::LoadReportOutcome::Ready(report) = loaded else {
        return Ok(());
    };
    tracing::Span::current().record("project", report.project.slug.as_str());
    let check_name = &*features::machine_minutes::METRIC_CHECK_NAME;
    let target = features::github::CheckRunTarget::MachineMinutes(run_id);
    let outcome = send_report(github, &report, target, is_retry).await;
    let persisted = crate::github::persist_check_run_outcome(
        pool,
        id,
        &report.project,
        check_name,
        target,
        stage,
        outcome,
    )
    .await;
    if let Err(error) = persisted {
        if !error.is::<crate::outbox::Deferred>() {
            features::metrics::record_check_run_failure(
                Some(features::metrics::CheckRunTarget {
                    project_slug: &report.project.slug,
                    check_name,
                }),
                stage,
            );
        }
        return Err(error);
    }
    Ok(())
}
