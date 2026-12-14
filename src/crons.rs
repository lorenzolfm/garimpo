pub const EXPIRE_ENROLMENTS: crate::cron::Cron = crate::cron::Cron::new(
    "expire-totp-enrolments",
    std::time::Duration::from_mins(1),
    std::time::Duration::from_secs(30),
    database::Budget::of(1),
    |context, _stop| {
        Box::pin(async move {
            let expired = features::admin_totp::expire_enrolments(&context.database.pool()).await?;
            tracing::info!(expired, "ended the TOTP enrolments past their life");
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const EXPIRE_CHALLENGES: crate::cron::Cron = crate::cron::Cron::new(
    "expire-passkey-challenges",
    std::time::Duration::from_mins(1),
    std::time::Duration::from_secs(30),
    database::Budget::of(1),
    |context, _stop| {
        Box::pin(async move {
            let expired =
                features::admin_passkeys::expire_challenges(&context.database.pool()).await?;
            tracing::info!(expired, "deleted the passkey challenges past their life");
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const BATCH_SCHEDULER_TICK: crate::cron::Cron = crate::cron::Cron::new(
    "batch-scheduler-tick",
    std::time::Duration::from_secs(15),
    std::time::Duration::from_secs(30),
    database::Budget::of(1),
    |context, _stop| {
        Box::pin(async move {
            let summary = features::batch::tick_batch_scheduler(&context.database.pool()).await?;
            tracing::info!(
                moved_to_stopping = summary.moved_to_stopping,
                preempted = summary.preempted,
                "ticked expired batch jobs"
            );
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const ARTIFACT_RETENTION: crate::cron::Cron = crate::cron::Cron::new(
    "artifact-retention",
    std::time::Duration::from_hours(1),
    std::time::Duration::from_mins(5),
    database::Budget::of(1),
    |context, _stop| {
        Box::pin(async move {
            let policy = artifacts::retention::RetentionPolicy::default();
            let outcome =
                features::batch::prune_expired_artifacts(&context.database.pool(), policy).await?;
            tracing::info!(
                pruned = outcome.pruned_count,
                reclaimed_bytes = outcome.reclaimed_bytes,
                kept_bytes = outcome.kept_bytes,
                "pruned expired job artifacts"
            );
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const REAP_CI_LEASES: crate::cron::Cron = crate::cron::Cron::new(
    "reap-ci-leases",
    std::time::Duration::from_secs(5),
    std::time::Duration::from_secs(30),
    database::Budget::of(1),
    |context, _stop| {
        Box::pin(async move {
            let reaped = features::ci_runs::reap_stale(&context.database.pool()).await?;
            if reaped.offline_workers > 0 || reaped.expired_leases > 0 {
                tracing::info!(
                    offline_workers = reaped.offline_workers,
                    expired_leases = reaped.expired_leases,
                    "marked silent workers offline and ended the job leases past their expiry"
                );
            }
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const REFLECT_INSIGHTS: crate::cron::Cron = crate::cron::Cron::new(
    "reflect-insights",
    std::time::Duration::from_mins(5),
    std::time::Duration::from_secs(60),
    database::Budget::of(3),
    |context, _stop| {
        Box::pin(async move {
            let fetcher: Option<&dyn features::insights::IssueStatusFetcher> =
                match context.github.as_deref() {
                    Some(client) => Some(client),
                    None => None,
                };
            let summary =
                features::insights::reflect_once(&context.database.pool(), fetcher).await?;
            if summary.started_tracking > 0
                || summary.evaluated > 0
                || summary.rechecked > 0
                || summary.fetch_errors > 0
            {
                tracing::info!(
                    started_tracking = summary.started_tracking,
                    evaluated = summary.evaluated,
                    rechecked = summary.rechecked,
                    regressed = summary.regressed,
                    fetch_errors = summary.fetch_errors,
                    "reflected tracked insights"
                );
            }
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub static CRONS: &[crate::cron::Cron] = &[
    EXPIRE_ENROLMENTS,
    EXPIRE_CHALLENGES,
    BATCH_SCHEDULER_TICK,
    ARTIFACT_RETENTION,
    REAP_CI_LEASES,
    REFLECT_INSIGHTS,
];
