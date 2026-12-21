use tracing::Instrument as _;

pub const INTERVAL: std::time::Duration = std::time::Duration::from_mins(1);

const _: () = assert!(!INTERVAL.is_zero());
const _: () = assert!(
    INTERVAL.as_secs()
        <= features::pull_request_sync::RECONCILE_INTERVAL.whole_seconds().unsigned_abs()
);

pub async fn run(
    database: database_runtime::Database,
    github: std::sync::Arc<dyn features::pull_request_sync::PullRequestLister>,
    stop: stop::Stop,
) {
    let pool = database.pool();
    loop {
        let budget = database::Budget::of(features::pull_request_sync::SWEEP_TRANSACTIONS_MAX);
        let sweep = async {
            match database::within(
                budget,
                features::pull_request_sync::sync_due_projects(&pool, &*github),
            )
            .await
            {
                Ok(summary) if summary.projects_synced > 0 || summary.projects_failed > 0 => {
                    tracing::info!(
                        projects_checked = summary.projects_checked,
                        projects_synced = summary.projects_synced,
                        projects_skipped = summary.projects_skipped,
                        projects_failed = summary.projects_failed,
                        pages_fetched = summary.pages_fetched,
                        pull_requests_upserted = summary.pull_requests_upserted,
                        "synced GitHub pull requests"
                    );
                },
                Ok(summary) => {
                    tracing::debug!(
                        projects_checked = summary.projects_checked,
                        projects_skipped = summary.projects_skipped,
                        "no projects due for GitHub pull request sync"
                    );
                },
                Err(error) => {
                    tracing::warn!(%error, "the GitHub pull request sync sweep failed");
                },
            }
        }
        .instrument(tracing::info_span!("pull request sync"));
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
