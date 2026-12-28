pub mod cache;
pub mod console_probe;
pub mod cron;
pub mod crons;
pub mod data_sources;
pub mod files;
pub mod github;
pub mod integrations;
pub mod messages;
pub mod metrics;
pub mod notifications;
pub mod outbox;
pub mod pull_request_sync;
pub mod reaper;
pub mod sentinel;
pub mod watch;
pub mod webhook_recovery;

#[cfg(doctest)]
mod doctests;
mod panics;

#[cfg(test)]
mod tests {
    #[test]
    fn the_service_name_matches_the_package_name() {
        assert_eq!(features::SERVICE_NAME, env!("CARGO_PKG_NAME"));
    }
}
