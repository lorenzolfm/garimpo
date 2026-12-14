#[derive(Clone)]
pub struct AppState {
    pub database: database::Pool,
    pub cipher: std::sync::Arc<seal::Cipher>,
    pub indexes: std::sync::Arc<blind_index::Indexes>,
    pub run_watch: features::watch::Hub<features::ci_watch::RunWatch>,
    pub job_logs_watch: features::watch::Hub<features::ci_watch::JobLogsWatch>,
    pub clone_token_minter: Option<std::sync::Arc<dyn features::github::CloneTokenMinter>>,
    pub accessible_repo_lister: Option<std::sync::Arc<dyn features::github::AccessibleRepoLister>>,
}
