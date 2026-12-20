use tracing::Instrument as _;

pub const INTERVAL: std::time::Duration = std::time::Duration::from_mins(1);

const _: () = assert!(!INTERVAL.is_zero());
const _: () = assert!(
    INTERVAL.as_secs() < features::webhook_recovery::SWEEP_OVERLAP.whole_seconds().unsigned_abs()
);

pub struct Source {
    pub github: std::sync::Arc<crate::github::Client>,
    pub trusted_senders: std::sync::Arc<features::github::TrustedSenders>,
}

pub async fn run(database: database_runtime::Database, source: Source, stop: stop::Stop) {
    let Source { github, trusted_senders } = source;
    let mut sweeper =
        features::webhook_recovery::Sweeper::new(database.pool(), github, trusted_senders);
    loop {
        let budget = database::Budget::of(features::webhook_recovery::SWEEP_TRANSACTIONS_MAX);
        let sweep = async {
            match database::within(budget, sweeper.sweep()).await {
                Ok(summary) if summary.missed > 0 => tracing::info!(
                    scanned = summary.scanned,
                    missed = summary.missed,
                    recovered = summary.recovered,
                    unrecoverable = summary.unrecoverable,
                    failed = summary.failed,
                    left = summary.left,
                    "swept GitHub for missed webhooks"
                ),
                Ok(summary) => {
                    tracing::debug!(scanned = summary.scanned, "GitHub reports no missed webhook");
                },
                Err(error) => tracing::warn!(%error, "the sweep for missed webhooks failed"),
            }
        }
        .instrument(tracing::info_span!("missed webhook sweep"));
        tokio::select! {
            biased;
            () = stop.closed() => return,
            () = sweep => {},
        }
        tokio::select! {
            biased;
            () = stop.closed() => return,
            () = tokio::time::sleep(INTERVAL) => {},
        }
    }
}
