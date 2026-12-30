use tracing::Instrument as _;

pub const INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
pub const STARTUP_GRACE: std::time::Duration = std::time::Duration::from_secs(45);

const _: () = assert!(!INTERVAL.is_zero());
const _: () =
    assert!(INTERVAL.as_nanos() < features::metrics::OVERDUE_LEASE_AFTER.get().as_nanos());
const _: () = assert!(!STARTUP_GRACE.is_zero());
const _: () = assert!(STARTUP_GRACE.as_nanos() >= INTERVAL.as_nanos());

pub async fn run(database: database_runtime::Database, stop: stop::Stop) {
    run_with_grace(database, STARTUP_GRACE, stop).await;
}

pub async fn run_with_grace(
    database: database_runtime::Database,
    startup_grace: std::time::Duration,
    stop: stop::Stop,
) {
    let pool = database.pool();
    run_loop(
        startup_grace,
        INTERVAL,
        stop,
        || {
            let pool = pool.clone();
            async move {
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
            }
        },
        || {
            let pool = pool.clone();
            async move {
                let refused = database::within(
                    database::Budget::of(1),
                    features::ci_runs::refuse_steps_without_secrets(&pool),
                )
                .await;
                match refused {
                    Ok(0) => {},
                    Ok(refused) => {
                        tracing::info!(refused, "failed the steps that get no secrets");
                    },
                    Err(error) => tracing::warn!(%error, "the leader's step refusals failed"),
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
        },
    )
    .await;
}

async fn run_loop<Reap, ReapFut, Maintain, MaintainFut>(
    startup_grace: std::time::Duration,
    interval: std::time::Duration,
    stop: stop::Stop,
    mut reap_stale: Reap,
    mut maintain: Maintain,
) where
    Reap: FnMut() -> ReapFut,
    ReapFut: std::future::Future<Output = ()>,
    Maintain: FnMut() -> MaintainFut,
    MaintainFut: std::future::Future<Output = ()>,
{
    let reap_after = tokio::time::Instant::now() + startup_grace;
    let mut waiting_for_grace = !startup_grace.is_zero();
    if waiting_for_grace {
        tracing::info!(
            grace_seconds = startup_grace.as_secs(),
            "deferring stale lease reaping during leader startup grace window"
        );
    }
    loop {
        let now = tokio::time::Instant::now();
        let should_reap = now >= reap_after;
        if should_reap && waiting_for_grace {
            tracing::info!("leader startup grace window elapsed; enabling stale lease reaping");
            waiting_for_grace = false;
        }
        let span = tracing::info_span!("ci lease reap");
        let tick = async {
            if should_reap {
                reap_stale().await;
            }
            maintain().await;
        }
        .instrument(span);
        tokio::select! {
            biased;
            () = stop.closed() => return,
            () = tick => {},
        }
        let now = tokio::time::Instant::now();
        let next = if now < reap_after { (now + interval).min(reap_after) } else { now + interval };
        tokio::select! {
            biased;
            () = stop.closed() => return,
            () = tokio::time::sleep_until(next) => {},
        }
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn skips_reap_stale_during_startup_grace_and_runs_after_grace_expires() {
        let (stop, guard) = stop::new();
        let start = tokio::time::Instant::now();
        let reap_times = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let maintain_times = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let reap_log = std::sync::Arc::clone(&reap_times);
        let maintain_log = std::sync::Arc::clone(&maintain_times);

        let handle = tokio::spawn(async move {
            crate::reaper::run_loop(
                crate::reaper::STARTUP_GRACE,
                crate::reaper::INTERVAL,
                stop,
                || {
                    let reap_log = std::sync::Arc::clone(&reap_log);
                    async move {
                        reap_log.lock().unwrap().push(start.elapsed());
                    }
                },
                || {
                    let maintain_log = std::sync::Arc::clone(&maintain_log);
                    async move {
                        maintain_log.lock().unwrap().push(start.elapsed());
                    }
                },
            )
            .await;
        });

        tokio::task::yield_now().await;
        tokio::time::advance(crate::reaper::STARTUP_GRACE - std::time::Duration::from_secs(1))
            .await;
        tokio::task::yield_now().await;
        assert!(
            reap_times.lock().unwrap().is_empty(),
            "reap_stale must not run during the startup grace window"
        );
        assert!(
            !maintain_times.lock().unwrap().is_empty(),
            "non-reaping maintenance should still run during the startup grace window"
        );

        tokio::time::advance(std::time::Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        assert_eq!(reap_times.lock().unwrap().as_slice(), &[crate::reaper::STARTUP_GRACE]);

        tokio::time::advance(crate::reaper::INTERVAL).await;
        tokio::task::yield_now().await;
        assert_eq!(
            reap_times.lock().unwrap().as_slice(),
            &[crate::reaper::STARTUP_GRACE, crate::reaper::STARTUP_GRACE + crate::reaper::INTERVAL]
        );

        drop(guard);
        handle.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn exits_promptly_when_stop_closes_during_startup_grace() {
        let (stop, guard) = stop::new();
        let start = tokio::time::Instant::now();
        let reap_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reap_counter = std::sync::Arc::clone(&reap_calls);

        let handle = tokio::spawn(async move {
            crate::reaper::run_loop(
                crate::reaper::STARTUP_GRACE,
                crate::reaper::INTERVAL,
                stop,
                || {
                    let reap_counter = std::sync::Arc::clone(&reap_counter);
                    async move {
                        reap_counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                },
                || async {},
            )
            .await;
        });

        tokio::task::yield_now().await;
        let stop_at = std::time::Duration::from_secs(12);
        tokio::time::advance(stop_at).await;
        tokio::task::yield_now().await;
        drop(guard);
        handle.await.unwrap();

        assert_eq!(start.elapsed(), stop_at);
        assert_eq!(reap_calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn runs_reap_stale_immediately_when_startup_grace_is_zero() {
        let (stop, guard) = stop::new();
        let start = tokio::time::Instant::now();
        let reap_times = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let reap_log = std::sync::Arc::clone(&reap_times);

        let handle = tokio::spawn(async move {
            crate::reaper::run_loop(
                std::time::Duration::ZERO,
                crate::reaper::INTERVAL,
                stop,
                || {
                    let reap_log = std::sync::Arc::clone(&reap_log);
                    async move {
                        reap_log.lock().unwrap().push(start.elapsed());
                    }
                },
                || async {},
            )
            .await;
        });

        tokio::task::yield_now().await;
        assert_eq!(reap_times.lock().unwrap().as_slice(), &[std::time::Duration::ZERO]);

        drop(guard);
        handle.await.unwrap();
    }
}
