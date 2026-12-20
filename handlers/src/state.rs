#[derive(Clone)]
pub struct AppState {
    pub database: database::Pool,
    pub cipher: std::sync::Arc<seal::Cipher>,
    pub indexes: std::sync::Arc<blind_index::Indexes>,
    pub commit: features::admin_logs::RunningCommit,
    pub run_watch: features::watch::Hub<features::ci_watch::RunWatch>,
    pub job_logs_watch: features::watch::Hub<features::ci_watch::JobLogsWatch>,
    pub clone_token_minter: Option<std::sync::Arc<dyn features::github::CloneTokenMinter>>,
    pub accessible_repo_lister: Option<std::sync::Arc<dyn features::github::AccessibleRepoLister>>,
    pub issue_opener: Option<std::sync::Arc<dyn features::insights::IssueOpener>>,
    pub data_source_connector: std::sync::Arc<dyn features::data_sources::Connector>,
    pub signal_reader: Option<std::sync::Arc<dyn features::signals::SignalReader>>,
    pub cache_url: Option<String>,
    pub nar_writer: Option<std::sync::Arc<dyn features::nix_cache::NarWriter>>,
    pub cache_upload_limiter: std::sync::Arc<features::nix_cache::RunUploadLimiter>,
    pub cache_machine_max_bytes: i64,
    pub grafana_webhook_secret: Option<std::sync::Arc<features::github::WebhookSecret>>,
    pub sentinel_config: Option<std::sync::Arc<sentinel::config::Config>>,
    pub sentinel_sweeper: Option<std::sync::Arc<dyn features::sentinel::SweepRunner>>,
    pub notification_sender:
        Option<std::sync::Arc<dyn features::notifications::NotificationSender>>,
    pub webhook_trusted_senders: std::sync::Arc<features::github::TrustedSenders>,
}
