use tracing::Instrument as _;

pub const INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

const _: () = assert!(!INTERVAL.is_zero());
const _: () =
    assert!(INTERVAL.as_nanos() < features::metrics::OVERDUE_LEASE_AFTER.get().as_nanos());

pub async fn run(database: database_runtime::Database, stop: stop::Stop) {
    let pool = database.pool();
    loop {
        let span = tracing::info_span!("ci lease reap");
        let reap = async {
            let reaped =
                database::within(database::Budget::of(1), features::ci_runs::reap_stale(&pool))
                    .await;
            match reaped {
                Ok(reaped) => {
                    if reaped.offline_workers > 0 || reaped.expired_leases > 0 {
                        tracing::info!(
                            offline_workers = reaped.offline_workers,
                            expired_leases = reaped.expired_leases,
                            "marked silent workers offline and ended the job leases past their \
                             expiry"
                        );
                    }
                },
                Err(error) => tracing::warn!(%error, "the leader's lease reaper failed"),
            }
            let refused = database::within(
                database::Budget::of(1),
                features::ci_runs::refuse_steps_without_secrets(&pool),
            )
            .await;
            match refused {
                Ok(0) => {},
                Ok(refused) => tracing::info!(refused, "failed the steps that get no secrets"),
                Err(error) => tracing::warn!(%error, "the leader's step refusals failed"),
            }
            let expired =
                database::within(database::Budget::of(1), features::analyses::expire(&pool)).await;
            match expired {
                Ok(0) => {},
                Ok(expired) => tracing::info!(expired, "ended the analysis leases past expiry"),
                Err(error) => tracing::warn!(%error, "the leader's analysis reaper failed"),
            }
            let disk_alerts = database::within(
                database::Budget::of(1),
                features::notifications::alert_long_disk_gated_workers(&pool),
            )
            .await;
            match disk_alerts {
                Ok(0) => {},
                Ok(alerted) => {
                    tracing::info!(alerted, "alerted on workers gated for disk past threshold");
                },
                Err(error) => tracing::warn!(%error, "the leader's disk-gate alerter failed"),
            }
        }
        .instrument(span);
        tokio::select! {
            biased;
            () = stop.closed() => return,
            () = reap => {},
        }
        tokio::select! {
            biased;
            () = stop.closed() => return,
            () = tokio::time::sleep(INTERVAL) => {},
        }
    }
}
