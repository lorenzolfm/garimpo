pub const EXPIRE_ENROLMENTS: crate::cron::Cron =
    expire_enrolments(std::time::Duration::from_mins(1));

const fn expire_enrolments(interval: std::time::Duration) -> crate::cron::Cron {
    crate::cron::Cron::new(
        "expire-totp-enrolments",
        interval,
        std::time::Duration::from_secs(30),
        database::Budget::of(1),
        |context, _stop| {
            Box::pin(async move {
                let expired =
                    features::admin_totp::expire_enrolments(&context.database.pool()).await?;
                tracing::info!(expired, "ended the TOTP enrolments past their life");
                Ok(crate::cron::JobEnd::Finished)
            })
        },
    )
}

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
                materialized = summary.materialized,
                slots_started = summary.slots_started,
                slots_completed = summary.slots_completed,
                slots_missed = summary.slots_missed,
                moved_to_stopping = summary.moved_to_stopping,
                preempted = summary.preempted,
                "ticked batch scheduler"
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

pub const REFLECT_INSIGHTS: crate::cron::Cron = crate::cron::Cron::new(
    "reflect-insights",
    std::time::Duration::from_mins(5),
    std::time::Duration::from_mins(4),
    database::Budget::of(
        features::insights::REFLECT_TRANSACTIONS_MAX
            + features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX
            + features::analyses::reflect::TRANSACTIONS_MAX
            + features::failures::SWEEP_TRANSACTIONS_MAX,
    ),
    |context, _stop| {
        Box::pin(async move {
            let failures = read_failures(&context).await;
            let on_ci = reflect_on_ci(&context).await;
            let on_analyst = reflect_on_analyst(&context).await;
            failures?;
            on_ci?;
            on_analyst?;
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

fn issue_fetcher(
    context: &crate::cron::Context,
) -> Option<&dyn features::insights::IssueStatusFetcher> {
    match context.github.as_deref() {
        Some(client) => Some(client),
        None => None,
    }
}

async fn read_failures(context: &crate::cron::Context) -> Result<(), crate::cron::Error> {
    let swept = features::failures::sweep(&context.database.pool()).await?;
    if swept.read > 0 {
        tracing::info!(read = swept.read, unknown = swept.unknown, "read why finished jobs failed");
    }
    Ok(())
}

async fn reflect_on_ci(context: &crate::cron::Context) -> Result<(), crate::cron::Error> {
    let pool = context.database.pool();
    let reflected = features::insights::reflect_once(&pool, issue_fetcher(context)).await;
    let swept = features::insights::suggest::sweep_all_projects(
        &pool,
        features::insights::BaselineDays::DEFAULT,
    )
    .await?;
    let summary = reflected?;
    if summary.started_tracking > 0
        || summary.evaluated > 0
        || summary.rechecked > 0
        || summary.fetch_errors > 0
        || swept.created > 0
        || swept.updated > 0
    {
        tracing::info!(
            started_tracking = summary.started_tracking,
            evaluated = summary.evaluated,
            rechecked = summary.rechecked,
            regressed = summary.regressed,
            fetch_errors = summary.fetch_errors,
            suggestions_created = swept.created,
            suggestions_updated = swept.updated,
            "reflected and swept insights"
        );
    }
    Ok(())
}

async fn reflect_on_analyst(context: &crate::cron::Context) -> Result<(), crate::cron::Error> {
    let Some(crate::cron::Signals { cipher, reader }) = &context.signals else {
        return Ok(());
    };
    let pool = context.database.pool();
    let garimpo = features::signals::Garimpo { pool: &pool, cipher, reader: reader.as_ref() };
    let reflected =
        features::analyses::reflect::reflect_once(garimpo, issue_fetcher(context)).await?;
    if reflected != features::analyses::reflect::Reflected::default() {
        tracing::info!(
            closed = reflected.closed,
            measured = reflected.measured,
            postponed = reflected.postponed,
            errors = reflected.errors,
            "reflected on the insights of the analyst"
        );
    }
    Ok(())
}

const SENTINEL_SWEEP_EVERY: std::time::Duration = std::time::Duration::from_mins(5);

const SENTINEL_SWEEP_REMEMBERED_WITHIN: std::time::Duration = std::time::Duration::from_secs(15);

const SENTINEL_SWEEP_TIMEOUT: std::time::Duration =
    crate::sentinel::service::SWEEP_TIMEOUT.checked_add(SENTINEL_SWEEP_REMEMBERED_WITHIN).unwrap();

const _: () = assert!(
    SENTINEL_SWEEP_TIMEOUT.as_secs() < SENTINEL_SWEEP_EVERY.as_secs(),
    "a sweep ends before the next one is due"
);

pub const SENTINEL_SWEEP: crate::cron::Cron = crate::cron::Cron::new(
    "sentinel-sweep",
    SENTINEL_SWEEP_EVERY,
    SENTINEL_SWEEP_TIMEOUT,
    database::Budget::of(8),
    |context, _stop| {
        Box::pin(async move {
            let Some(runtime) = context.sentinel else {
                return Ok(crate::cron::JobEnd::Finished);
            };
            let pool = context.database.pool();
            let sweep = runtime.run_sweep(&pool, features::sentinel::Trigger::Schedule);
            let summary = match sweep.await {
                Ok(summary) => summary,
                Err(features::sentinel::SweepError::AlreadyRunning) => {
                    tracing::info!("skipping scheduled sentinel sweep because one is running");
                    return Ok(crate::cron::JobEnd::Finished);
                },
                Err(features::sentinel::SweepError::Paused) => {
                    tracing::info!("skipping scheduled sentinel sweep because sentinel is paused");
                    return Ok(crate::cron::JobEnd::Finished);
                },
                Err(error) => return Err(error.into()),
            };
            tracing::info!(
                findings_observed = summary.findings_observed,
                probe_failures = summary.probe_failures,
                slow = summary.slow,
                refused_by_budget = summary.refusals.values().sum::<u32>(),
                opened = summary.tally.opened,
                commented = summary.tally.commented,
                reopened = summary.tally.reopened,
                quieted = summary.tally.quieted,
                kept = summary.tally.kept,
                held = summary.tally.held,
                waiting = summary.tally.waiting,
                "completed sentinel sweep"
            );
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const JOB_LOG_CHUNKS_RETENTION: std::time::Duration = std::time::Duration::from_hours(14 * 24);

pub const PRUNE_JOB_LOG_CHUNKS_BATCH_ROWS_MAX: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(1000).unwrap();

pub const PRUNE_JOB_LOG_CHUNKS_BATCHES_MAX: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(200).unwrap();

pub const PRUNE_JOB_LOG_CHUNKS: crate::cron::Cron = crate::cron::Cron::new(
    "prune-job-log-chunks",
    std::time::Duration::from_hours(1),
    std::time::Duration::from_mins(5),
    database::Budget::of(PRUNE_JOB_LOG_CHUNKS_BATCHES_MAX.get()),
    |context, stop| {
        Box::pin(async move {
            let batch = || {
                context.database.write(async |connection| {
                    let before = connection.now().get() - JOB_LOG_CHUNKS_RETENTION;
                    database::queries::ci_runs::prune_expired_log_chunks(
                        connection,
                        before,
                        PRUNE_JOB_LOG_CHUNKS_BATCH_ROWS_MAX,
                    )
                    .await
                })
            };
            let deleted = crate::cron::delete_in_batches(
                &stop,
                PRUNE_JOB_LOG_CHUNKS_BATCH_ROWS_MAX,
                PRUNE_JOB_LOG_CHUNKS_BATCHES_MAX,
                batch,
            )
            .await?;
            tracing::info!(pruned = deleted.rows, "pruned expired job log chunks");
            Ok(deleted.end)
        })
    },
);

pub const PRUNE_WEBHOOK_PAYLOADS: crate::cron::Cron = crate::cron::Cron::new(
    "prune-webhook-payloads",
    std::time::Duration::from_hours(1),
    std::time::Duration::from_mins(5),
    database::Budget::of(2),
    |context, _stop| {
        Box::pin(async move {
            let pool = context.database.pool();
            let summary = features::github::prune_expired_webhook_payloads(&pool).await?;
            let deleted_unverified =
                features::github::delete_stale_unverified_deliveries(&pool).await?;
            tracing::info!(
                pruned = summary.pruned_count,
                reclaimed_bytes = summary.reclaimed_bytes,
                deleted_unverified,
                "pruned expired webhook delivery payloads"
            );
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const CI_SCHEDULE_TICK: crate::cron::Cron = crate::cron::Cron::new(
    "ci-schedule-tick",
    std::time::Duration::from_mins(1),
    std::time::Duration::from_secs(30),
    database::Budget::of(features::ci_schedules::TICK_TRANSACTIONS_MAX),
    |context, _stop| {
        Box::pin(async move {
            let summary =
                features::ci_schedules::tick_ci_schedules(&context.database.pool()).await?;
            if summary.triggered > 0
                || summary.skipped_disabled > 0
                || summary.skipped_no_head_sha > 0
                || summary.skipped_invalid > 0
            {
                tracing::info!(
                    checked = summary.checked,
                    triggered = summary.triggered,
                    skipped_disabled = summary.skipped_disabled,
                    skipped_no_head_sha = summary.skipped_no_head_sha,
                    skipped_invalid = summary.skipped_invalid,
                    "ticked declarative CI schedules"
                );
            }
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const ENQUEUE_ANALYSES: crate::cron::Cron = crate::cron::Cron::new(
    "enqueue-analyses",
    std::time::Duration::from_mins(5),
    std::time::Duration::from_secs(30),
    database::Budget::of(2),
    |context, _stop| {
        Box::pin(async move {
            let looped = features::loops::enqueue_due(&context.database.pool()).await?;
            let enqueued = features::analyses::enqueue_due(&context.database.pool()).await?;
            tracing::info!(
                findings = enqueued.findings,
                reviews = enqueued.reviews,
                over_budget = enqueued.over_budget,
                loop_runs = looped.runs,
                loops_over_budget = looped.over_budget,
                "queued the analyses that were due"
            );
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const TRACK_SUGGESTIONS: crate::cron::Cron = crate::cron::Cron::new(
    "track-suggestions",
    std::time::Duration::from_mins(5),
    std::time::Duration::from_mins(4),
    database::Budget::of(features::loops::TRACK_TRANSACTIONS_MAX),
    |context, _stop| {
        Box::pin(async move {
            let Some(tracker) = context.github.as_deref() else {
                return Ok(crate::cron::JobEnd::Finished);
            };
            let tracked = features::loops::track(&context.database.pool(), tracker).await?;
            if tracked.moved > 0 || tracked.errors > 0 {
                tracing::info!(
                    read = tracked.read,
                    moved = tracked.moved,
                    errors = tracked.errors,
                    "followed the issues of started suggestions"
                );
            }
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

pub const CHECK_FIXES: crate::cron::Cron = crate::cron::Cron::new(
    "check-fixes",
    std::time::Duration::from_mins(1),
    features::fixes::watch::LOOK_TIME_MAX,
    database::Budget::of(features::fixes::watch::LOOK_TRANSACTIONS_MAX),
    |context, stop| {
        Box::pin(async move {
            let pool = context.database.pool();
            let runtime = context.sentinel.as_deref();
            let sources = features::fixes::Sources {
                pool: &pool,
                config: runtime.and_then(crate::sentinel::service::SentinelRuntime::config),
                eyes: runtime.map(|runtime| -> &dyn features::fixes::Eyes { runtime }),
                github: context
                    .github
                    .as_deref()
                    .map(|client| -> &dyn features::fixes::GitHub { client }),
                signals: runtime.map(|runtime| runtime.signals(&pool)),
                integrations: context.integrations.as_deref().map(|source| source.on(&pool)),
            };
            let looked = features::fixes::watch::look_at_due(sources, || stop.is_closed()).await?;
            if looked.looked_at > 0 {
                tracing::info!(
                    looked_at = looked.looked_at,
                    judged = looked.judged,
                    errors = looked.errors,
                    "checked the fixes that were due"
                );
            }
            Ok(crate::cron::JobEnd::Finished)
        })
    },
);

const fn crons(enrolments: crate::cron::Cron) -> [crate::cron::Cron; 12] {
    [
        enrolments,
        EXPIRE_CHALLENGES,
        BATCH_SCHEDULER_TICK,
        CI_SCHEDULE_TICK,
        ARTIFACT_RETENTION,
        REFLECT_INSIGHTS,
        SENTINEL_SWEEP,
        PRUNE_JOB_LOG_CHUNKS,
        PRUNE_WEBHOOK_PAYLOADS,
        ENQUEUE_ANALYSES,
        TRACK_SUGGESTIONS,
        CHECK_FIXES,
    ]
}

pub static CRONS: &[crate::cron::Cron] = &crons(EXPIRE_ENROLMENTS);

#[cfg(feature = "testing")]
pub static FAST_ENROLMENTS: &[crate::cron::Cron] =
    &crons(expire_enrolments(std::time::Duration::from_secs(2)));

#[cfg(feature = "testing")]
#[test]
fn only_the_enrolment_period_changes_in_the_fast_schedule() {
    assert_eq!(CRONS.len(), FAST_ENROLMENTS.len());
    for (normal, fast) in CRONS.iter().zip(FAST_ENROLMENTS) {
        assert_eq!(normal.key(), fast.key());
        assert_eq!(normal.timeout(), fast.timeout());
        if normal.key().get() == "expire-totp-enrolments" {
            assert_eq!(normal.interval().get(), std::time::Duration::from_mins(1));
            assert_eq!(fast.interval().get(), std::time::Duration::from_secs(2));
        } else {
            assert_eq!(normal.interval(), fast.interval());
        }
    }
}
