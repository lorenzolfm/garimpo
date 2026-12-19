const OUTBOX_GITHUB_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

const _: () = assert!(!OUTBOX_GITHUB_REQUEST_TIMEOUT.is_zero());
const _: () = assert!(
    OUTBOX_GITHUB_REQUEST_TIMEOUT.as_millis() * 2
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
            features::sentinel::LoadWriteJobOutcome::Ready { action, finding, payload } => {
                (action, finding, payload)
            },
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

        if matches!(
            action.kind,
            database::types::sentinel::SentinelActionKind::Open
                | database::types::sentinel::SentinelActionKind::Reopen
                | database::types::sentinel::SentinelActionKind::Comment
        ) && *finding.absent_sweeps > 0
            && let Ok(sentinel::finding::Evidence::Alert(alert)) =
                serde_json::from_value(finding.evidence_json.clone())
            && (alert.ends_at().is_some()
                || alert.instances() == sentinel::finding::AlertInstances::Shared)
        {
            return fail_permanently(&pool, action_id, "alert resolved before delivery".to_owned())
                .await;
        }

        let github = configured.github().with_timeout(OUTBOX_GITHUB_REQUEST_TIMEOUT);
        let fingerprint = action.fingerprint;
        match *payload {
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
                let url = match database::types::NonEmptyText::try_from(posted.url) {
                    Ok(url) => url,
                    Err(error) => {
                        return fail_permanently(
                            &pool,
                            action_id,
                            format!("github returned empty issue url: {error}"),
                        )
                        .await;
                    },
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
                let (parsed_repo, db_repo) = match parse_repo_pair(&repo) {
                    Ok(pair) => pair,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                let db_number = match parse_issue_number(number) {
                    Ok(number) => number,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                let posted = match github.comment(&parsed_repo, number, &body).await {
                    Ok(posted) => posted,
                    Err(error) => {
                        return handle_github_error(&pool, action_id, "comment", error).await;
                    },
                };
                let url = match database::types::NonEmptyText::try_from(posted.url) {
                    Ok(url) => url,
                    Err(error) => {
                        return fail_permanently(
                            &pool,
                            action_id,
                            format!("github returned empty comment url: {error}"),
                        )
                        .await;
                    },
                };
                let issue =
                    database::queries::sentinel::IssueRef { repo: db_repo, number: db_number, url };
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
                let (parsed_repo, db_repo) = match parse_repo_pair(&repo) {
                    Ok(pair) => pair,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                let db_number = match parse_issue_number(number) {
                    Ok(number) => number,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                if let Err(error) = github.reopen(&parsed_repo, number).await {
                    return handle_github_error(&pool, action_id, "reopen", error).await;
                }
                let posted = match github.comment(&parsed_repo, number, &body).await {
                    Ok(posted) => posted,
                    Err(error) => {
                        return handle_github_error(&pool, action_id, "reopen_comment", error)
                            .await;
                    },
                };
                let url = match database::types::NonEmptyText::try_from(posted.url) {
                    Ok(url) => url,
                    Err(error) => {
                        return fail_permanently(
                            &pool,
                            action_id,
                            format!("github returned empty comment url: {error}"),
                        )
                        .await;
                    },
                };
                let issue =
                    database::queries::sentinel::IssueRef { repo: db_repo, number: db_number, url };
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
                let (parsed_repo, db_repo) = match parse_repo_pair(&repo) {
                    Ok(pair) => pair,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                let db_number = match parse_issue_number(number) {
                    Ok(number) => number,
                    Err(reason) => return fail_permanently(&pool, action_id, reason).await,
                };
                if close && let Err(error) = github.close(&parsed_repo, number).await {
                    return handle_github_error(&pool, action_id, "quiet_close", error).await;
                }
                let posted = match github.comment(&parsed_repo, number, &body).await {
                    Ok(posted) => posted,
                    Err(error) => {
                        return handle_github_error(&pool, action_id, "quiet_comment", error).await;
                    },
                };
                let url = match database::types::NonEmptyText::try_from(posted.url) {
                    Ok(url) => url,
                    Err(error) => {
                        return fail_permanently(
                            &pool,
                            action_id,
                            format!("github returned empty comment url: {error}"),
                        )
                        .await;
                    },
                };
                let issue =
                    database::queries::sentinel::IssueRef { repo: db_repo, number: db_number, url };
                features::sentinel::complete_github_quiet(&pool, action_id, issue, close).await?;
            },
        }
        Ok(())
    }
}

impl crate::outbox::Prepared for features::sentinel::webhook::TriageNotification {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);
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
            features::sentinel::commit_plan(connection, plan).await?;
        }
        Ok(())
    }
}
