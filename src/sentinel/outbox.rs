impl crate::outbox::Outside for features::sentinel::SentinelGithubWrite {
    const TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn handle(
        context: crate::outbox::Context,
        id: database::queries::outbox::MessageId,
        message: Self,
    ) -> Result<(), crate::outbox::Error> {
        let Some(runtime) = context.sentinel else {
            tracing::warn!(
                outbox_id = *id,
                action_id = *message.action_id(),
                "skipping Sentinel GitHub write because Sentinel is not configured"
            );
            return Ok(());
        };
        let pool = context.database.pool();
        let action_id = message.action_id();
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
                features::sentinel::record_github_write_error(&pool, action_id, reason, true)
                    .await?;
                return Ok(());
            },
        };

        let github = runtime.github();
        let fingerprint = action.fingerprint;
        match *payload {
            features::sentinel::SentinelWritePayload::Open { repo, title, body, labels } => {
                if matches!(
                    finding.state,
                    database::types::sentinel::SentinelFindingState::Open
                        | database::types::sentinel::SentinelFindingState::Quiet
                ) && let (Some(existing_repo), Some(existing_number), Some(existing_url)) =
                    (finding.issue_repo, finding.issue_number, finding.issue_url)
                {
                    features::sentinel::complete_github_open(
                        &pool,
                        action_id,
                        fingerprint,
                        existing_repo,
                        existing_number,
                        existing_url,
                    )
                    .await?;
                    return Ok(());
                }
                let parsed_repo = match sentinel::config::Repo::parse(&repo) {
                    Ok(parsed) => parsed,
                    Err(reason) => {
                        features::sentinel::record_github_write_error(
                            &pool,
                            action_id,
                            format!("invalid repo {repo}: {reason}"),
                            true,
                        )
                        .await?;
                        return Ok(());
                    },
                };
                let draft = sentinel::render::IssueDraft { title, body, labels };
                let posted = match github.open(&parsed_repo, &draft).await {
                    Ok(posted) => posted,
                    Err(error) => {
                        let message = error.to_string();
                        if let Err(record_err) = features::sentinel::record_github_write_error(
                            &pool,
                            action_id,
                            message.clone(),
                            false,
                        )
                        .await
                        {
                            tracing::warn!(
                                action_id = *action_id,
                                %record_err,
                                "failed to record sentinel write error"
                            );
                        }
                        return Err(error.into());
                    },
                };
                let db_repo = database::types::sentinel::SentinelRepo::parse(repo)
                    .map_err(|error| format!("repo: {error}"))?;
                let number = i64::try_from(posted.number)
                    .map_err(|error| format!("issue number overflow: {error}"))
                    .and_then(|signed| {
                        database::types::PositiveBigint::try_from(signed)
                            .map_err(|error| format!("issue number: {error}"))
                    })?;
                let url = database::types::NonEmptyText::try_from(posted.url)
                    .map_err(|error| format!("issue url: {error}"))?;
                features::sentinel::complete_github_open(
                    &pool,
                    action_id,
                    fingerprint,
                    db_repo,
                    number,
                    url,
                )
                .await?;
            },
            features::sentinel::SentinelWritePayload::Comment { repo, number, body } => {
                let parsed_repo = match sentinel::config::Repo::parse(&repo) {
                    Ok(parsed) => parsed,
                    Err(reason) => {
                        features::sentinel::record_github_write_error(
                            &pool,
                            action_id,
                            format!("invalid repo {repo}: {reason}"),
                            true,
                        )
                        .await?;
                        return Ok(());
                    },
                };
                let posted = match github.comment(&parsed_repo, number, &body).await {
                    Ok(posted) => posted,
                    Err(error) => {
                        if let Err(record_err) = features::sentinel::record_github_write_error(
                            &pool,
                            action_id,
                            error.to_string(),
                            false,
                        )
                        .await
                        {
                            tracing::warn!(
                                action_id = *action_id,
                                %record_err,
                                "failed to record sentinel comment error"
                            );
                        }
                        return Err(error.into());
                    },
                };
                let db_repo = database::types::sentinel::SentinelRepo::parse(repo)
                    .map_err(|error| format!("repo: {error}"))?;
                let db_number = i64::try_from(number)
                    .map_err(|error| format!("issue number overflow: {error}"))
                    .and_then(|signed| {
                        database::types::PositiveBigint::try_from(signed)
                            .map_err(|error| format!("issue number: {error}"))
                    })?;
                let url = database::types::NonEmptyText::try_from(posted.url)
                    .map_err(|error| format!("comment url: {error}"))?;
                features::sentinel::complete_github_comment(
                    &pool,
                    action_id,
                    fingerprint,
                    db_repo,
                    db_number,
                    url,
                )
                .await?;
            },
            features::sentinel::SentinelWritePayload::Reopen { repo, number, body } => {
                let parsed_repo = match sentinel::config::Repo::parse(&repo) {
                    Ok(parsed) => parsed,
                    Err(reason) => {
                        features::sentinel::record_github_write_error(
                            &pool,
                            action_id,
                            format!("invalid repo {repo}: {reason}"),
                            true,
                        )
                        .await?;
                        return Ok(());
                    },
                };
                if let Err(error) = github.reopen(&parsed_repo, number).await {
                    if let Err(record_err) = features::sentinel::record_github_write_error(
                        &pool,
                        action_id,
                        error.to_string(),
                        false,
                    )
                    .await
                    {
                        tracing::warn!(
                            action_id = *action_id,
                            %record_err,
                            "failed to record sentinel reopen error"
                        );
                    }
                    return Err(error.into());
                }
                let posted = match github.comment(&parsed_repo, number, &body).await {
                    Ok(posted) => posted,
                    Err(error) => {
                        if let Err(record_err) = features::sentinel::record_github_write_error(
                            &pool,
                            action_id,
                            error.to_string(),
                            false,
                        )
                        .await
                        {
                            tracing::warn!(
                                action_id = *action_id,
                                %record_err,
                                "failed to record sentinel reopen comment error"
                            );
                        }
                        return Err(error.into());
                    },
                };
                let db_repo = database::types::sentinel::SentinelRepo::parse(repo)
                    .map_err(|error| format!("repo: {error}"))?;
                let db_number = i64::try_from(number)
                    .map_err(|error| format!("issue number overflow: {error}"))
                    .and_then(|signed| {
                        database::types::PositiveBigint::try_from(signed)
                            .map_err(|error| format!("issue number: {error}"))
                    })?;
                let url = database::types::NonEmptyText::try_from(posted.url)
                    .map_err(|error| format!("comment url: {error}"))?;
                features::sentinel::complete_github_reopen(
                    &pool,
                    action_id,
                    fingerprint,
                    db_repo,
                    db_number,
                    url,
                )
                .await?;
            },
            features::sentinel::SentinelWritePayload::Quiet { repo, number, body, close } => {
                let parsed_repo = match sentinel::config::Repo::parse(&repo) {
                    Ok(parsed) => parsed,
                    Err(reason) => {
                        features::sentinel::record_github_write_error(
                            &pool,
                            action_id,
                            format!("invalid repo {repo}: {reason}"),
                            true,
                        )
                        .await?;
                        return Ok(());
                    },
                };
                let posted = match github.comment(&parsed_repo, number, &body).await {
                    Ok(posted) => posted,
                    Err(error) => {
                        if let Err(record_err) = features::sentinel::record_github_write_error(
                            &pool,
                            action_id,
                            error.to_string(),
                            false,
                        )
                        .await
                        {
                            tracing::warn!(
                                action_id = *action_id,
                                %record_err,
                                "failed to record sentinel quiet comment error"
                            );
                        }
                        return Err(error.into());
                    },
                };
                if close && let Err(error) = github.close(&parsed_repo, number).await {
                    if let Err(record_err) = features::sentinel::record_github_write_error(
                        &pool,
                        action_id,
                        error.to_string(),
                        false,
                    )
                    .await
                    {
                        tracing::warn!(
                            action_id = *action_id,
                            %record_err,
                            "failed to record sentinel quiet close error"
                        );
                    }
                    return Err(error.into());
                }
                let db_repo = database::types::sentinel::SentinelRepo::parse(repo)
                    .map_err(|error| format!("repo: {error}"))?;
                let db_number = i64::try_from(number)
                    .map_err(|error| format!("issue number overflow: {error}"))
                    .and_then(|signed| {
                        database::types::PositiveBigint::try_from(signed)
                            .map_err(|error| format!("issue number: {error}"))
                    })?;
                let url = database::types::NonEmptyText::try_from(posted.url)
                    .map_err(|error| format!("comment url: {error}"))?;
                features::sentinel::complete_github_quiet(
                    &pool,
                    action_id,
                    fingerprint,
                    db_repo,
                    db_number,
                    url,
                    close,
                )
                .await?;
            },
        }
        Ok(())
    }
}
