const OUTBOX_GITHUB_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

const _: () = assert!(!OUTBOX_GITHUB_REQUEST_TIMEOUT.is_zero());
const _: () = assert!(
    OUTBOX_GITHUB_REQUEST_TIMEOUT.as_millis() * 3
        < database::queries::outbox::HANDLING_MAX.as_millis()
);

fn parse_repo_pair(
    repo: &str,
) -> Result<(sentinel::config::Repo, database::types::sentinel::SentinelRepo), String> {
    let parsed = sentinel::config::Repo::parse(repo)
        .map_err(|reason| format!("invalid repo {repo}: {reason}"))?;
    let db_repo = database::types::sentinel::SentinelRepo::parse(repo.to_owned())
        .map_err(|error| format!("invalid repo {repo}: {error}"))?;
    Ok((parsed, db_repo))
}

fn parse_issue_number(number: u64) -> Result<database::types::PositiveBigint, String> {
    let signed =
        i64::try_from(number).map_err(|error| format!("issue number overflow: {error}"))?;
    database::types::PositiveBigint::try_from(signed)
        .map_err(|error| format!("invalid issue number {number}: {error}"))
}

#[derive(Debug)]
struct IssueTarget {
    parsed_repo: sentinel::config::Repo,
    db_repo: database::types::sentinel::SentinelRepo,
    number: u64,
    db_number: database::types::PositiveBigint,
}

fn parse_issue_target(repo: &str, number: u64) -> Result<IssueTarget, String> {
    let (parsed_repo, db_repo) = parse_repo_pair(repo)?;
    let db_number = parse_issue_number(number)?;
    Ok(IssueTarget { parsed_repo, db_repo, number, db_number })
}

fn parse_non_empty_url(
    url: String,
    kind: &'static str,
) -> Result<database::types::NonEmptyText, String> {
    database::types::NonEmptyText::try_from(url)
        .map_err(|error| format!("github returned empty {kind} url: {error}"))
}

async fn fail_permanently(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    reason: String,
) -> Result<(), crate::outbox::Error> {
    features::sentinel::record_github_write_error(pool, action_id, reason, true).await?;
    Ok(())
}

async fn handle_github_error(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    operation: &'static str,
    error: crate::sentinel::github::Error,
) -> Result<(), crate::outbox::Error> {
    let permanent = error.is_permanent_write_error();
    let message = error.to_string();
    if let Err(record_err) =
        features::sentinel::record_github_write_error(pool, action_id, message, permanent).await
    {
        tracing::warn!(
            action_id = *action_id,
            operation,
            permanent,
            %record_err,
            "failed to record sentinel write error"
        );
    }
    if permanent {
        tracing::warn!(
            action_id = *action_id,
            operation,
            %error,
            "permanent GitHub error for sentinel write; not retrying"
        );
        return Ok(());
    }
    Err(error.into())
}

async fn post_comment(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    github: &crate::sentinel::github::GitHub,
    target: IssueTarget,
    body: &str,
    operation: &'static str,
) -> Result<Option<database::queries::sentinel::IssueRef>, crate::outbox::Error> {
    let posted = match github.comment(&target.parsed_repo, target.number, body).await {
        Ok(posted) => posted,
        Err(error) => {
            handle_github_error(pool, action_id, operation, error).await?;
            return Ok(None);
        },
    };
    let url = match parse_non_empty_url(posted.url, "comment") {
        Ok(url) => url,
        Err(reason) => {
            fail_permanently(pool, action_id, reason).await?;
            return Ok(None);
        },
    };
    Ok(Some(database::queries::sentinel::IssueRef {
        repo: target.db_repo,
        number: target.db_number,
        url,
    }))
}

impl crate::outbox::Outside for features::sentinel::SentinelGithubWrite {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        let pool = context.database.pool();
        let action_id = message.action_id();
        let Some(configured) = context.sentinel.as_ref().and_then(|runtime| runtime.configured())
        else {
            tracing::warn!(
                outbox_id = *id,
                action_id = *action_id,
                "skipping Sentinel GitHub write because Sentinel is not configured"
            );
            return fail_permanently(&pool, action_id, "sentinel is not configured".to_owned())
                .await;
        };
        let loaded = features::sentinel::load_github_write_job(&pool, action_id).await?;
        let (action, finding, payload) = match loaded {
            features::sentinel::LoadWriteJobOutcome::Ready { paused: true, .. } => {
                let reason = "Sentinel was paused before delivery".to_owned();
                return fail_permanently(&pool, action_id, reason).await;
            },
            features::sentinel::LoadWriteJobOutcome::Ready {
                action,
                finding,
                payload,
                paused: false,
            } => (action, finding, payload),
            features::sentinel::LoadWriteJobOutcome::AlreadyCompleted => return Ok(()),
            features::sentinel::LoadWriteJobOutcome::NotFound => {
                tracing::warn!(
                    outbox_id = *id,
                    action_id = *action_id,
                    "sentinel action or finding vanished before GitHub write"
                );
                return Ok(());
            },
            features::sentinel::LoadWriteJobOutcome::InvalidPayload(reason) => {
                tracing::error!(
                    outbox_id = *id,
                    action_id = *action_id,
                    %reason,
                    "sentinel action has invalid write payload"
                );
                return fail_permanently(&pool, action_id, reason).await;
            },
        };

        let github = configured.github().with_timeout(OUTBOX_GITHUB_REQUEST_TIMEOUT);
        let fingerprint = action.fingerprint;
        let repo = payload.target().0.to_owned();
        let features::sentinel::suggestions::SentinelWrite { audience, write } = *payload;
        if audience == sentinel::render::Audience::Private {
            let (parsed_repo, _) = match parse_repo_pair(&repo) {
                Ok(pair) => pair,
                Err(reason) => return fail_permanently(&pool, action_id, reason).await,
            };
            match github.is_private(&parsed_repo).await {
                Ok(true) => {},
                Ok(false) => {
                    let reason = format!(
                        "{repo} is public, and this text is for a private repository: set its \
                         visibility to public"
                    );
                    return fail_permanently(&pool, action_id, reason).await;
                },
                Err(error) => {
                    return handle_github_error(&pool, action_id, "visibility", error).await;
                },
            }
        }
        match write {
            features::sentinel::SentinelWritePayload::Open { repo, title, body, labels } => {
                if let Some(existing_issue) = finding.issue_ref() {
                    return match finding.state {
                        database::types::sentinel::SentinelFindingState::Open
                        | database::types::sentinel::SentinelFindingState::Quiet => {
                            features::sentinel::mark_action_already_handled(
                                &pool,
                                action_id,
                                existing_issue,
                            )
                            .await?;
                            Ok(())
                        },
                        _ => {
                            fail_permanently(
                                &pool,
                                action_id,
                                "skipped: finding already has a linked issue".to_owned(),
                            )
                            .await
                        },
                    };
                }
                if matches!(
                    finding.state,
                    database::types::sentinel::SentinelFindingState::Muted
                        | database::types::sentinel::SentinelFindingState::ClosedNotPlanned
                ) {
                    return fail_permanently(
                        &pool,
                        action_id,
                        "skipped: finding was muted before issue could be opened".to_owned(),
                    )
                    .await;
                }
                let (parsed_repo, db_repo) = match parse_repo_pair(&repo) {
                    Ok(pair) => pair,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                let draft = sentinel::render::IssueDraft { title, body, labels };
                let posted = match github.open(&parsed_repo, &draft).await {
                    Ok(posted) => posted,
                    Err(error) => {
                        return handle_github_error(&pool, action_id, "open", error).await;
                    },
                };
                let number = match parse_issue_number(posted.number) {
                    Ok(number) => number,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                let url = match parse_non_empty_url(posted.url, "issue") {
                    Ok(url) => url,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                let issue = database::queries::sentinel::IssueRef { repo: db_repo, number, url };
                features::sentinel::complete_github_open(&pool, action_id, fingerprint, issue)
                    .await?;
            },
            features::sentinel::SentinelWritePayload::Comment { repo, number, body } => {
                if finding.state != database::types::sentinel::SentinelFindingState::Open
                    || finding.issue_repo.is_none()
                {
                    return fail_permanently(
                        &pool,
                        action_id,
                        "skipped: finding is no longer open".to_owned(),
                    )
                    .await;
                }
                let target = match parse_issue_target(&repo, number) {
                    Ok(target) => target,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                let Some(issue) =
                    post_comment(&pool, action_id, &github, target, &body, "comment").await?
                else {
                    return Ok(());
                };
                features::sentinel::complete_github_comment(&pool, action_id, fingerprint, issue)
                    .await?;
            },
            features::sentinel::SentinelWritePayload::Reopen { repo, number, body } => {
                if matches!(
                    finding.state,
                    database::types::sentinel::SentinelFindingState::Muted
                        | database::types::sentinel::SentinelFindingState::ClosedNotPlanned
                ) {
                    return fail_permanently(
                        &pool,
                        action_id,
                        "skipped: finding was muted before issue could be reopened".to_owned(),
                    )
                    .await;
                }
                if finding.state == database::types::sentinel::SentinelFindingState::Open
                    && let Some(existing_issue) = finding.issue_ref()
                {
                    features::sentinel::mark_action_already_handled(
                        &pool,
                        action_id,
                        existing_issue,
                    )
                    .await?;
                    return Ok(());
                }
                if finding.issue_repo.is_none() {
                    return fail_permanently(
                        &pool,
                        action_id,
                        "skipped: finding has no linked issue to reopen".to_owned(),
                    )
                    .await;
                }
                let target = match parse_issue_target(&repo, number) {
                    Ok(target) => target,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                if let Err(error) = github.reopen(&target.parsed_repo, target.number).await {
                    return handle_github_error(&pool, action_id, "reopen", error).await;
                }
                let Some(issue) =
                    post_comment(&pool, action_id, &github, target, &body, "reopen_comment")
                        .await?
                else {
                    return Ok(());
                };
                features::sentinel::complete_github_reopen(&pool, action_id, fingerprint, issue)
                    .await?;
            },
            features::sentinel::SentinelWritePayload::Quiet { repo, number, body, close } => {
                if finding.state != database::types::sentinel::SentinelFindingState::Open
                    || finding.issue_repo.is_none()
                    || finding.quiet_notified_at.is_some()
                    || *finding.absent_sweeps == 0
                    || finding.last_seen > action.created_at
                {
                    return fail_permanently(
                        &pool,
                        action_id,
                        "skipped: finding is no longer open and quiet".to_owned(),
                    )
                    .await;
                }
                let target = match parse_issue_target(&repo, number) {
                    Ok(target) => target,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                if close && let Err(error) = github.close(&target.parsed_repo, target.number).await
                {
                    return handle_github_error(&pool, action_id, "quiet_close", error).await;
                }
                let Some(issue) =
                    post_comment(&pool, action_id, &github, target, &body, "quiet_comment").await?
                else {
                    return Ok(());
                };
                features::sentinel::complete_github_quiet(&pool, action_id, issue, close).await?;
            },
        }
        Ok(())
    }
}

impl crate::outbox::Prepared for features::sentinel::webhook::TriageNotification {
    const TRANSACTIONS: database::Budget = database::Budget::of(3);
    type Plan = Option<features::sentinel::CommitSweepInput>;

    async fn prepare(
        context: crate::outbox::Context,
        message: Self,
    ) -> Result<Self::Plan, crate::outbox::Error> {
        let configured = context
            .sentinel
            .as_ref()
            .and_then(|runtime| runtime.configured())
            .ok_or("Sentinel is not configured")?;
        configured.prepare_notification(&context.database.pool(), message).await
    }

    async fn commit(
        connection: &mut database::WriteConnection<'_>,
        plan: &Self::Plan,
    ) -> Result<(), database::Error> {
        if let Some(plan) = plan {
            match features::sentinel::commit_plan(connection, plan).await? {
                features::sentinel::CommitPlanOutcome::Committed(_)
                | features::sentinel::CommitPlanOutcome::Paused => {},
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_non_empty_url_distinguishes_issue_and_comment_errors() {
        let valid = super::parse_non_empty_url(
            "https://github.com/lorenzolfm/garimpo/issues/7".to_owned(),
            "issue",
        )
        .unwrap();
        assert_eq!(&*valid, "https://github.com/lorenzolfm/garimpo/issues/7");

        let issue_err = super::parse_non_empty_url(String::new(), "issue").unwrap_err();
        assert!(issue_err.starts_with("github returned empty issue url:"), "{issue_err}");

        let comment_err = super::parse_non_empty_url(String::new(), "comment").unwrap_err();
        assert!(comment_err.starts_with("github returned empty comment url:"), "{comment_err}");
        assert_ne!(issue_err, comment_err);
    }

    #[test]
    fn parse_issue_target_validates_repo_and_number() {
        let target = super::parse_issue_target("lorenzolfm/garimpo", 42).unwrap();
        assert_eq!(target.parsed_repo.to_string(), "lorenzolfm/garimpo");
        assert_eq!(target.db_repo.as_str(), "lorenzolfm/garimpo");
        assert_eq!(target.number, 42);
        assert_eq!(*target.db_number, 42);

        let bad_repo = super::parse_issue_target("not-a-repo", 0).unwrap_err();
        assert!(bad_repo.starts_with("invalid repo not-a-repo:"), "{bad_repo}");

        let zero_number = super::parse_issue_target("lorenzolfm/garimpo", 0).unwrap_err();
        assert!(zero_number.starts_with("invalid issue number 0:"), "{zero_number}");

        let overflow = super::parse_issue_target("lorenzolfm/garimpo", u64::MAX).unwrap_err();
        assert!(overflow.starts_with("issue number overflow:"), "{overflow}");
    }
}
