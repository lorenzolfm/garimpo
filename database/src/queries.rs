pub mod admin_logs;
pub mod admin_passkey_challenges;
pub mod admin_sessions;
pub mod admin_user_auth_attempts;
pub mod admin_user_passkeys;
pub mod admin_user_passwords;
pub mod admin_user_permissions;
pub mod admin_user_totps;
pub mod admin_users;
pub mod analyses;
pub mod analysts;
pub mod cron_runs;
pub mod crons;
pub mod data_sources;
pub mod designs;
pub mod fixes;
pub mod fuzz;
pub mod github_webhook_deliveries;
pub mod inbox;
pub mod insights;
pub mod integration_reads;
pub mod job_log_reads;
pub mod key_checks;
pub mod loops;
pub mod mcp_actions;
pub mod mcp_read;
pub mod mcp_tokens;
#[cfg(feature = "testing")]
pub mod merge_queue;
pub mod notifications;
pub mod observability;
pub mod outbox;
pub mod projects;
pub mod pull_requests;
pub mod reviews;
pub mod sentinel;
pub mod sentinel_learning;
pub mod signal_queries;
pub mod source_checks;
pub mod suggestions;
pub mod tours;

pub use database_ci::queries::ci_projects;
pub use database_ci::queries::ci_runs;
pub use database_ci::queries::ci_schedules;
pub use database_ci::queries::ci_workers;
pub use database_ci::queries::delivery;
pub use database_ci::queries::failures;
pub use database_ci::queries::job_resources;
pub use database_ci::queries::machine_minutes;
pub use database_ci::queries::metrics;
pub use database_ci::queries::nix_cache;
pub use database_ci::queries::nix_cache_machines;
pub use database_ci::queries::performance;
pub use database_ci::queries::placement;
pub use database_ci::queries::retries;
pub use database_ci::queries::runs;
pub use database_ci::queries::schedules;

fn retried_on(error: crate::Error, constraints: &[&str]) -> crate::Error {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if info.constraint_name().is_some_and(|name| constraints.contains(&name)) => {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure,
                info,
            ))
        },
        other => other,
    }
}

pub(crate) const fn is_words(text: &str, size_max: usize) -> bool {
    database_runtime::is_words(text, size_max)
}

fn cut(text: &str, size_max: usize) -> String {
    const NO_MESSAGE: &str = "an error with no message";
    assert!(size_max >= NO_MESSAGE.len(), "{size_max}: no room for what an empty error says");
    let text = text.replace('\0', "\u{FFFD}");
    let cut = text.len().min(size_max);
    let mut end = cut;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    assert!(cut - end < 4);
    let text = if end == 0 { NO_MESSAGE } else { &text[..end] };
    assert!(text.len() <= size_max);
    assert!(!text.contains('\0'));
    text.to_owned()
}
