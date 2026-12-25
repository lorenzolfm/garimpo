use tracing::Instrument as _;

pub async fn gauges(
    database: database_runtime::Database,
    outbox_addresses: Vec<database::queries::outbox::Address>,
    stop: stop::Stop,
) {
    let mut outbox = crate::outbox::Gauge::new(outbox_addresses.clone());
    let mut domain = features::metrics::DomainGauges::new();
    loop {
        let named = outbox_addresses.clone();
        let count = database::within(
            database::Budget::of(1),
            database.read(async move |connection| {
                let outbox_counts =
                    database::queries::outbox::count_by_state(connection, &named).await?;
                let job_counts =
                    database::queries::metrics::count_jobs_by_state(connection).await?;
                let run_counts =
                    database::queries::metrics::count_unfinished_runs(connection).await?;
                let worker_counts =
                    database::queries::metrics::count_workers_by_status(connection).await?;
                let worker_blocked =
                    database::queries::metrics::list_worker_blocked_ci_slots(connection).await?;
                let worker_headroom =
                    database::queries::metrics::list_worker_headroom(connection).await?;
                let overdue_leases = database::queries::metrics::count_overdue_job_leases(
                    connection,
                    features::metrics::OVERDUE_LEASE_AFTER,
                )
                .await?;
                let pull_requests =
                    database::queries::pull_requests::count_pull_requests_by_author(connection)
                        .await?;
                Ok((
                    outbox_counts,
                    job_counts,
                    run_counts,
                    worker_counts,
                    worker_blocked,
                    worker_headroom,
                    overdue_leases,
                    pull_requests,
                ))
            }),
        );
        let counted = tokio::select! {
            () = stop.closed() => return,
            counted = count => counted,
        };
        match counted {
            Ok((
                outbox_counts,
                job_counts,
                run_counts,
                worker_counts,
                worker_blocked,
                worker_headroom,
                overdue_leases,
                pull_requests,
            )) => {
                outbox.record(outbox_counts);
                domain.record(
                    job_counts,
                    &run_counts,
                    &worker_counts,
                    &worker_blocked,
                    &worker_headroom,
                    overdue_leases,
                    &pull_requests,
                );
            },
            Err(error) => tracing::warn!(%error, "the leader's gauges weren't counted"),
        }
        tokio::select! {
            () = stop.closed() => return,
            () = tokio::time::sleep(telemetry::METRICS_INTERVAL) => {},
        }
    }
}

const DELIVERY_INTERVAL: std::time::Duration = std::time::Duration::from_mins(1);

pub async fn delivery_gauges(database: database_runtime::Database, stop: stop::Stop) {
    let gauges = features::delivery::Gauges::new();
    loop {
        let read = database::within(
            database::Budget::of(1),
            database.read(async |connection| features::delivery::read(connection).await),
        )
        .instrument(tracing::info_span!("delivery gauges"));
        let read = tokio::select! {
            () = stop.closed() => return,
            read = read => read,
        };
        match read {
            Ok(readings) => gauges.record(readings),
            Err(error) => tracing::warn!(%error, "the leader's delivery gauges weren't read"),
        }
        tokio::select! {
            () = stop.closed() => return,
            () = tokio::time::sleep(DELIVERY_INTERVAL) => {},
        }
    }
}
