use tracing::Instrument as _;

pub const INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
pub const STARTUP_GRACE: std::time::Duration = std::time::Duration::from_secs(45);

const _: () = assert!(!INTERVAL.is_zero());
const _: () = assert!(STARTUP_GRACE.as_nanos() >= INTERVAL.as_nanos());
const _: () =
    assert!(STARTUP_GRACE.as_nanos() < features::metrics::OVERDUE_LEASE_AFTER.get().as_nanos());

pub async fn run(database: database_runtime::Database, stop: stop::Stop) {
    run_with_grace(database, STARTUP_GRACE, stop).await;
}

#[cfg(feature = "testing")]
pub async fn run_immediately(database: database_runtime::Database, stop: stop::Stop) {
    run_with_grace(database, std::time::Duration::ZERO, stop).await;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sweep {
    WorkersOnly,
    WorkersAndLeases,
}

async fn run_with_grace(
    database: database_runtime::Database,
    startup_grace: std::time::Duration,
    stop: stop::Stop,
) {
    let pool = database.pool();
    run_loop(startup_grace, stop, |sweep| tick(&pool, sweep)).await;
}

async fn tick(pool: &database::Pool, sweep: Sweep) {
    let reaped = database::within(database::Budget::of(1), async {
        match sweep {
            Sweep::WorkersOnly => features::ci_runs::reap_stale_workers(pool).await,
            Sweep::WorkersAndLeases => features::ci_runs::reap_stale(pool).await,
        }
    })
    .await;
    match reaped {
        Ok(reaped) => {
            if reaped.offline_workers > 0 || reaped.expired_leases > 0 {
                tracing::info!(
                    offline_workers = reaped.offline_workers,
                    expired_leases = reaped.expired_leases,
                    "marked silent workers offline and ended the job leases past their expiry"
                );
            }
        },
        Err(error) => tracing::warn!(%error, "the leader's lease reaper failed"),
    }
    let refused = database::within(
        database::Budget::of(1),
        features::ci_runs::refuse_steps_without_secrets(pool),
    )
    .await;
    match refused {
        Ok(0) => {},
        Ok(refused) => tracing::info!(refused, "failed the steps that get no secrets"),
        Err(error) => tracing::warn!(%error, "the leader's step refusals failed"),
    }
    let disk_alerts = database::within(
        database::Budget::of(1),
        features::notifications::alert_long_disk_gated_workers(pool),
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

async fn run_loop<F: Future<Output = ()>>(
    startup_grace: std::time::Duration,
    stop: stop::Stop,
    mut tick: impl FnMut(Sweep) -> F,
) {
    let start = tokio::time::Instant::now();
    let mut grace_until = (!startup_grace.is_zero()).then(|| {
        tracing::info!(
            grace_seconds = startup_grace.as_secs(),
            "deferring stale lease reaping during leader startup grace window"
        );
        start + startup_grace
    });
    loop {
        let sweep = match grace_until {
            Some(deadline) if tokio::time::Instant::now() < deadline => Sweep::WorkersOnly,
            Some(_) => {
                tracing::info!("leader startup grace window elapsed; enabling stale lease reaping");
                grace_until = None;
                Sweep::WorkersAndLeases
            },
            None => Sweep::WorkersAndLeases,
        };
        tokio::select! {
            biased;
            () = stop.closed() => return,
            () = tick(sweep).instrument(tracing::info_span!("ci lease reap")) => {},
        }
        let next = tokio::time::Instant::now() + INTERVAL;
        let wake = grace_until.map_or(next, |deadline| next.min(deadline));
        tokio::select! {
            biased;
            () = stop.closed() => return,
            () = tokio::time::sleep_until(wake) => {},
        }
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn only_lease_reaping_waits_for_grace_then_runs_every_interval() {
        let (stop, guard) = stop::new();
        let mut guard = Some(guard);
        let start = tokio::time::Instant::now();
        let grace = crate::reaper::STARTUP_GRACE;
        let interval = crate::reaper::INTERVAL;
        let mut expected = std::time::Duration::ZERO;
        crate::reaper::run_loop(grace, stop, |sweep| {
            assert_eq!(start.elapsed(), expected);
            if expected < grace {
                assert_eq!(sweep, crate::reaper::Sweep::WorkersOnly);
                expected = (expected + interval).min(grace);
            } else {
                assert_eq!(sweep, crate::reaper::Sweep::WorkersAndLeases);
                if expected == grace + interval {
                    drop(guard.take().unwrap());
                }
                expected += interval;
            }
            std::future::ready(())
        })
        .await;
        assert_eq!(start.elapsed(), grace + interval);
    }

    #[tokio::test(start_paused = true)]
    async fn maintenance_that_crosses_the_deadline_does_not_add_another_interval() {
        let (stop, guard) = stop::new();
        let mut guard = Some(guard);
        let start = tokio::time::Instant::now();
        let duration = crate::reaper::STARTUP_GRACE + std::time::Duration::from_secs(1);
        crate::reaper::run_loop(crate::reaper::STARTUP_GRACE, stop, |sweep| match sweep {
            crate::reaper::Sweep::WorkersOnly => {
                assert_eq!(start.elapsed(), std::time::Duration::ZERO);
                tokio::time::sleep(duration)
            },
            crate::reaper::Sweep::WorkersAndLeases => {
                drop(guard.take().unwrap());
                tokio::time::sleep(std::time::Duration::ZERO)
            },
        })
        .await;
        assert_eq!(start.elapsed(), duration);
    }

    #[tokio::test(start_paused = true)]
    async fn exits_promptly_when_stop_closes_during_startup_grace() {
        let (stop, guard) = stop::new();
        let start = tokio::time::Instant::now();
        let stop_at = std::time::Duration::from_secs(12);
        let shutdown = async {
            tokio::time::sleep(stop_at).await;
            drop(guard);
        };
        let reaper =
            crate::reaper::run_loop(crate::reaper::STARTUP_GRACE, stop, |sweep| async move {
                assert_eq!(sweep, crate::reaper::Sweep::WorkersOnly);
            });
        tokio::join!(shutdown, reaper);
        assert_eq!(start.elapsed(), stop_at);
    }

    #[tokio::test(start_paused = true)]
    async fn runs_reap_stale_immediately_when_startup_grace_is_zero() {
        let (stop, guard) = stop::new();
        let mut guard = Some(guard);
        let start = tokio::time::Instant::now();
        crate::reaper::run_loop(std::time::Duration::ZERO, stop, |sweep| {
            assert_eq!(sweep, crate::reaper::Sweep::WorkersAndLeases);
            drop(guard.take().unwrap());
            std::future::ready(())
        })
        .await;
        assert_eq!(start.elapsed(), std::time::Duration::ZERO);
    }
}
