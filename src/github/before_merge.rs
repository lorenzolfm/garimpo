const PAGE_SIZE: usize = 20;

pub enum Plan {
    Skip,
    Page {
        project_id: database::types::ProjectId,
        snapshots: Vec<database::queries::before_merge::Snapshot>,
        next: Option<std::num::NonZeroU16>,
    },
    Created {
        project_id: database::types::ProjectId,
        head: database::types::Commit,
        id: database::types::PositiveBigint,
    },
}

#[derive(serde::Deserialize)]
struct PullRequest {
    number: i64,
    updated_at: String,
    head: Head,
    body: Option<String>,
}

#[derive(serde::Deserialize)]
struct Head {
    sha: String,
}

async fn backfill(
    github: &crate::github::Client,
    project: &database::queries::ci_projects::Project,
    page: std::num::NonZeroU16,
) -> Result<Plan, crate::outbox::Error> {
    let path = format!(
        "/repos/{}/{}/pulls?state=open&sort=created&direction=asc&per_page={PAGE_SIZE}&page={page}",
        project.github_owner.as_str(),
        project.github_repo.as_str()
    );
    let read = crate::github::client::RepoRead {
        scope: crate::github::client::RepoTokenScope::PullRequestsRead,
        path: &path,
        graphql: None,
    };
    let response = github
        .read_repository(&project.github_owner, &project.github_repo, project.installation_id, read)
        .await
        .map_err(|error| error.operator_summary())?;
    let pulls: Vec<PullRequest> =
        serde_json::from_value(response).map_err(|_| "invalid open pull request page")?;
    if pulls.len() > PAGE_SIZE {
        return Err("oversized open pull request page".into());
    }
    let next = if pulls.len() == PAGE_SIZE {
        Some(page.checked_add(1).ok_or("too many open pull request pages")?)
    } else {
        None
    };
    let mut snapshots = Vec::with_capacity(pulls.len());
    for pull in pulls {
        let github_updated_at = time::OffsetDateTime::parse(
            &pull.updated_at,
            &time::format_description::well_known::Rfc3339,
        )?;
        snapshots.push(database::queries::before_merge::Snapshot {
            number: database::types::PositiveBigint::try_from(pull.number)?,
            head_sha: Some(database::types::Commit::try_from(pull.head.sha.as_str())?),
            github_updated_at,
            unchecked: pull.body.as_deref().and_then(features::before_merge::unchecked),
        });
    }
    Ok(Plan::Page { project_id: project.id, snapshots, next })
}

fn render(
    snapshots: &[database::queries::before_merge::Snapshot],
) -> (features::github::CheckRunConclusion, crate::github::CheckRunOutput) {
    let mut tasks = snapshots.iter().flat_map(|snapshot| {
        snapshot.unchecked.iter().flat_map(move |items| {
            items.lines().map(move |item| format!("- #{} — {item}", *snapshot.number))
        })
    });
    let mut lines: Vec<_> = tasks.by_ref().take(features::before_merge::ITEMS_MAX).collect();
    if tasks.next().is_some() {
        lines.push("More unchecked tasks…".to_owned());
    }
    let (conclusion, title, summary) = if lines.is_empty() {
        (
            features::github::CheckRunConclusion::Success,
            "No unchecked tasks",
            "All before-merge tasks are complete or none were listed.".to_owned(),
        )
    } else {
        (features::github::CheckRunConclusion::Failure, "Tasks left before merge", lines.join("\n"))
    };
    (
        conclusion,
        crate::github::CheckRunOutput {
            title: title.to_owned(),
            summary,
            text: None,
            annotations: None,
        },
    )
}

async fn report(
    github: &crate::github::Client,
    pool: &database::Pool,
    project: &database::queries::ci_projects::Project,
    head: database::types::Commit,
) -> Result<Plan, crate::outbox::Error> {
    let project_id = project.id;
    let (snapshots, existing) = pool
        .read(async move |connection| {
            let snapshots =
                database::queries::before_merge::open_on_commit(connection, project_id, head)
                    .await?;
            let existing =
                database::queries::before_merge::check_id(connection, project_id, head).await?;
            Ok((snapshots, existing))
        })
        .await?;
    let Some(first) = snapshots.first() else {
        return Ok(Plan::Skip);
    };
    let (conclusion, output) = render(&snapshots);
    let request = crate::github::UpdateCheckRunRequest {
        name: features::before_merge::CHECK_NAME.to_owned(),
        details_url: format!(
            "https://github.com/{}/{}/pull/{}",
            project.github_owner.as_str(),
            project.github_repo.as_str(),
            *first.number
        ),
        state: crate::github::check_run_state_for_mode(
            project.mode,
            crate::github::RawCheckRunState::Completed {
                started_at: None,
                finished_at: pool.now().get(),
                conclusion,
            },
        ),
        output,
    };
    let sent = crate::github::send_check_run(
        github,
        project,
        format!("before-merge-{}", head.as_str()),
        &head,
        existing,
        &request,
    )
    .await
    .map_err(|error| error.operator_summary())?;
    if sent.created {
        Ok(Plan::Created { project_id, head, id: sent.check_run_id })
    } else {
        Ok(Plan::Skip)
    }
}

impl crate::outbox::Prepared for features::before_merge::Update {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);
    type Plan = Plan;

    async fn prepare(
        context: crate::outbox::Context,
        message: Self,
    ) -> Result<Self::Plan, crate::outbox::Error> {
        let Some(github) = context.github else {
            return Ok(Plan::Skip);
        };
        let project_id = database::types::ProjectId::try_from(message.project_id)?;
        let pool = context.database.pool();
        let project = pool
            .read(async move |connection| {
                database::queries::ci_projects::find_project_by_id(connection, project_id).await
            })
            .await?;
        let Some(project) = project.filter(|project| project.enabled && project.before_merge_check)
        else {
            return Ok(Plan::Skip);
        };
        match message.work {
            features::before_merge::Work::Backfill(page) => backfill(&github, &project, page).await,
            features::before_merge::Work::Report(sha) => {
                report(&github, &pool, &project, database::types::Commit::try_from(sha.as_str())?)
                    .await
            },
        }
    }

    async fn commit(
        connection: &mut database::WriteConnection<'_>,
        plan: &Self::Plan,
    ) -> Result<(), database::Error> {
        match plan {
            Plan::Skip => {},
            Plan::Created { project_id, head, id } => {
                database::queries::before_merge::remember(connection, *project_id, *head, *id)
                    .await?;
            },
            Plan::Page { project_id, snapshots, next } => {
                if !database::queries::before_merge::lock_enabled(connection, *project_id).await? {
                    return Ok(());
                }
                features::before_merge::observe_locked(connection, *project_id, snapshots).await?;
                if let Some(page) = next {
                    features::before_merge::backfill(connection, *project_id, *page).await?;
                }
            },
        }
        Ok(())
    }
}
