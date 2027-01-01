#[derive(Clone)]
pub struct AppState {
    pub database: database::Pool,
    pub cipher: std::sync::Arc<seal::Cipher>,
    pub indexes: std::sync::Arc<blind_index::Indexes>,
    pub commit: features::admin_logs::RunningCommit,
    pub run_watch: features::watch::Hub<features::ci_watch::RunWatch>,
    pub job_logs_watch: features::watch::Hub<features::ci_watch::JobLogsWatch>,
    pub job_logs: features::job_logs::JobLogs,
    pub clone_token_minter: Option<std::sync::Arc<dyn features::github::CloneTokenMinter>>,
    pub accessible_repo_lister: Option<std::sync::Arc<dyn features::github::AccessibleRepoLister>>,
    pub repo_file_fetcher: Option<std::sync::Arc<dyn features::github::RepoFileFetcher>>,
    pub issue_opener: Option<std::sync::Arc<dyn features::insights::IssueOpener>>,
    pub cache_url: Option<String>,
    pub nar_writer: Option<std::sync::Arc<dyn features::nix_cache::NarWriter>>,
    pub nar_reader: Option<std::sync::Arc<dyn features::nix_cache::NarReader>>,
    pub cache_upload_limiter: std::sync::Arc<features::nix_cache::RunUploadLimiter>,
    pub cache_machine_max_bytes: i64,
    pub notification_sender:
        Option<std::sync::Arc<dyn features::notifications::NotificationSender>>,
    pub webhook_trusted_senders: std::sync::Arc<features::github::TrustedSenders>,
}
