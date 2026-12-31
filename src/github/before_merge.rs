const PAGE_SIZE: usize = 20;
const CURSOR_BYTES_MAX: usize = 1024;

const _: () = assert!(PAGE_SIZE > 0 && PAGE_SIZE <= 100);
const _: () = assert!(CURSOR_BYTES_MAX * 6 + 256 < database::queries::outbox::PAYLOAD_SIZE_MAX);

pub enum Plan {
    Skip,
    Page {
        project_id: database::types::ProjectId,
        snapshots: Vec<database::queries::before_merge::Snapshot>,
        next: Option<features::before_merge::Cursor>,
    },
    Refresh {
        project_id: database::types::ProjectId,
        after: Option<database::types::Commit>,
    },
    Created {
        project_id: database::types::ProjectId,
        head: database::types::Commit,
        id: database::types::PositiveBigint,
    },
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequest {
    number: i64,
    updated_at: String,
    head_ref_oid: String,
    body: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    nodes: Vec<PullRequest>,
    page_info: PageInfo,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

async fn backfill(
    github: &crate::github::Client,
    project: &database::queries::ci_projects::Project,
    cursor: Option<features::before_merge::Cursor>,
) -> Result<Plan, crate::outbox::Error> {
    let query = serde_json::json!({
        "query": r"query($owner:String!, $repo:String!, $size:Int!, $after:String) {
            repository(owner:$owner, name:$repo) {
                pullRequests(states:[OPEN], first:$size, after:$after,
                             orderBy:{field:CREATED_AT, direction:ASC}) {
                    nodes { number updatedAt headRefOid body }
                    pageInfo { hasNextPage endCursor }
                }
            }
        }",
        "variables": {
            "owner": project.github_owner.as_str(),
            "repo": project.github_repo.as_str(),
            "size": PAGE_SIZE,
            "after": cursor.as_ref().map(|position| position.after.as_str()),
        }
    });
    let read = crate::github::client::RepoRead {
        scope: crate::github::client::RepoTokenScope::PullRequestsRead,
        path: "/graphql",
        graphql: Some(&query),
    };
    let mut response = github
        .read_repository(&project.github_owner, &project.github_repo, project.installation_id, read)
        .await
        .map_err(|error| error.operator_summary())?;
    if response.get("errors").is_some() {
        return Err("incomplete open pull request page".into());
    }
    let Page { nodes, page_info } = serde_json::from_value(
        response
            .pointer_mut("/data/repository/pullRequests")
            .ok_or("missing open pull request page")?
            .take(),
    )
    .map_err(|_| "invalid open pull request page")?;
    if nodes.len() > PAGE_SIZE {
        return Err("oversized open pull request page".into());
    }
    let next = if page_info.has_next_page {
        if nodes.is_empty() {
            return Err("empty nonterminal pull request page".into());
        }
        let after = page_info
            .end_cursor
            .filter(|value| {
                !value.is_empty()
                    && value.len() <= CURSOR_BYTES_MAX
                    && cursor.as_ref().is_none_or(|prior| prior.after != *value)
            })
            .ok_or("invalid open pull request cursor")?;
        let page = cursor.map_or(std::num::NonZeroU16::MIN, |prior| prior.page);
        Some(features::before_merge::Cursor {
            page: page.checked_add(1).ok_or("too many open pull request pages")?,
            after,
        })
    } else {
        None
    };
    let mut snapshots = Vec::with_capacity(nodes.len());
    for pull in nodes {
        let github_updated_at = time::OffsetDateTime::parse(
            &pull.updated_at,
            &time::format_description::well_known::Rfc3339,
        )?;
        snapshots.push(database::queries::before_merge::Snapshot::open(
            database::types::PositiveBigint::try_from(pull.number)?,
            github_updated_at,
            database::types::Commit::try_from(pull.head_ref_oid.as_str())?,
            features::before_merge::unchecked(&pull.body),
        ));
    }
    Ok(Plan::Page { project_id: project.id, snapshots, next })
}

fn render(
    snapshots: &[database::queries::before_merge::Snapshot],
) -> (features::github::CheckRunConclusion, crate::github::CheckRunOutput) {
    let mut tasks = snapshots.iter().flat_map(|snapshot| {
        snapshot.unchecked().into_iter().flat_map(move |items| {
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
    is_retry: bool,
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
        crate::github::CheckRunTargetState::for_delivery(existing, is_retry),
        &request,
    )
    .await
    .map_err(|error| error.operator_summary())?;
    if sent.needs_persist {
        Ok(Plan::Created { project_id, head, id: sent.check_run_id })
    } else {
        Ok(Plan::Skip)
    }
}

async fn prepare_update(
    context: crate::outbox::Context,
    is_retry: bool,
    message: features::before_merge::Update,
) -> Result<Plan, crate::outbox::Error> {
    let Some(github) = context.github else {
        return Err("GitHub App is not configured for checklist updates".into());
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
        features::before_merge::Work::Refresh(after) => Ok(Plan::Refresh {
            project_id,
            after: after.as_deref().map(database::types::Commit::try_from).transpose()?,
        }),
        features::before_merge::Work::Report(sha) => {
            report(
                &github,
                &pool,
                &project,
                database::types::Commit::try_from(sha.as_str())?,
                is_retry,
            )
            .await
        },
    }
}

impl crate::outbox::Prepared for features::before_merge::Update {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);
    type Plan = Plan;

    async fn prepare(
        context: crate::outbox::Context,
        message: Self,
    ) -> Result<Self::Plan, crate::outbox::Error> {
        prepare_update(context, false, message).await
    }

    async fn prepare_attempt(
        context: crate::outbox::Context,
        tries: database::queries::outbox::Try,
        message: Self,
    ) -> Result<Self::Plan, crate::outbox::Error> {
        prepare_update(context, tries.get() > 1, message).await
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
            Plan::Refresh { project_id, after } => {
                if database::queries::before_merge::lock_enabled(connection, *project_id).await? {
                    features::before_merge::refresh_locked(connection, *project_id, *after).await?;
                }
            },
            Plan::Page { project_id, snapshots, next } => {
                if !database::queries::before_merge::lock_enabled(connection, *project_id).await? {
                    return Ok(());
                }
                for snapshot in snapshots {
                    database::queries::before_merge::observe(connection, *project_id, snapshot)
                        .await?;
                }
                if let Some(cursor) = next {
                    features::before_merge::backfill(connection, *project_id, Some(cursor.clone()))
                        .await?;
                } else {
                    features::before_merge::refresh_locked(connection, *project_id, None).await?;
                }
            },
        }
        Ok(())
    }
}
