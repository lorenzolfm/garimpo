pub const SERVICE_NAME: &str = "garimpo";

pub mod admin_logs;
pub mod admin_passkey_sign_in;
pub mod admin_passkeys;
pub mod admin_permissions;
pub mod admin_sessions;
pub mod admin_step_up;
pub mod admin_totp;
pub mod admins;
pub mod batch;
pub mod ci_projects;
pub mod ci_runs;
pub mod ci_watch;
pub mod ci_workers;
pub mod cron;
pub mod crons;
pub mod forwarded;
pub mod fuzz;
pub mod github;
pub mod insights;
pub mod mcp;
pub mod mcp_tokens;
pub mod metrics;
pub mod mutants;
pub mod nextest;
pub mod nix_cache;
pub mod observability;
pub mod outbox;
pub mod performance;
pub mod ping;
pub mod projects;
pub mod runs;
pub mod schedules;
pub mod sentinel;
pub mod watch;

#[cfg(doctest)]
mod doctests;
