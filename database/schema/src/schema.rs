// @generated automatically by Diesel CLI.

pub mod sql_types {
    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_auth_kind"))]
    pub struct AdminAuthKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_auth_method"))]
    pub struct AdminAuthMethod;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_auth_outcome"))]
    pub struct AdminAuthOutcome;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_email_lower_blind_index"))]
    pub struct AdminEmailLowerBlindIndex;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_method"))]
    pub struct AdminMethod;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_passkey_ceremony"))]
    pub struct AdminPasskeyCeremony;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_passkey_name"))]
    pub struct AdminPasskeyName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_password_source"))]
    pub struct AdminPasswordSource;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_permission_method"))]
    pub struct AdminPermissionMethod;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_recovery_code_blind_index"))]
    pub struct AdminRecoveryCodeBlindIndex;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_session_end"))]
    pub struct AdminSessionEnd;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "admin_totp_enrolment_end"))]
    pub struct AdminTotpEnrolmentEnd;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analysis_failure"))]
    pub struct AnalysisFailure;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analysis_harness"))]
    pub struct AnalysisHarness;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analysis_item"))]
    pub struct AnalysisItem;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analysis_kind"))]
    pub struct AnalysisKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analysis_model"))]
    pub struct AnalysisModel;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analysis_rejection"))]
    pub struct AnalysisRejection;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analysis_state"))]
    pub struct AnalysisState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analysis_trigger"))]
    pub struct AnalysisTrigger;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analyst_insight_outcome"))]
    pub struct AnalystInsightOutcome;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analyst_name"))]
    pub struct AnalystName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analyst_prose"))]
    pub struct AnalystProse;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "analyst_series"))]
    pub struct AnalystSeries;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "annotation_context"))]
    pub struct AnnotationContext;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "annotation_markdown"))]
    pub struct AnnotationMarkdown;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "annotation_style"))]
    pub struct AnnotationStyle;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "archive_reason"))]
    pub struct ArchiveReason;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "argon2id_hash"))]
    pub struct Argon2idHash;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "artifact_kind"))]
    pub struct ArtifactKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "artifact_relative_path"))]
    pub struct ArtifactRelativePath;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "batch_kind"))]
    pub struct BatchKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "better_direction"))]
    pub struct BetterDirection;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "branch_pattern"))]
    pub struct BranchPattern;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "capacity_unit_id"))]
    pub struct CapacityUnitId;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "check_source"))]
    pub struct CheckSource;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "ci_config_toml"))]
    pub struct CiConfigToml;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "ci_schedule_skip_reason"))]
    pub struct CiScheduleSkipReason;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "ci_slug"))]
    pub struct CiSlug;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "ci_summary_markdown"))]
    pub struct CiSummaryMarkdown;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "ci_worker_name"))]
    pub struct CiWorkerName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "client_address"))]
    pub struct ClientAddress;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "commit_pusher"))]
    pub struct CommitPusher;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "context_file_path"))]
    pub struct ContextFilePath;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "context_file_status"))]
    pub struct ContextFileStatus;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "context_kind"))]
    pub struct ContextKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "context_url"))]
    pub struct ContextUrl;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "cron_error"))]
    pub struct CronError;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "cron_key"))]
    pub struct CronKey;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "cron_outcome"))]
    pub struct CronOutcome;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "data_source_base_url"))]
    pub struct DataSourceBaseUrl;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "data_source_check_outcome"))]
    pub struct DataSourceCheckOutcome;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "data_source_feed_name"))]
    pub struct DataSourceFeedName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "data_source_feed_type"))]
    pub struct DataSourceFeedType;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "data_source_feed_uid"))]
    pub struct DataSourceFeedUid;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "data_source_kind"))]
    pub struct DataSourceKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "data_source_name"))]
    pub struct DataSourceName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "data_source_token_access"))]
    pub struct DataSourceTokenAccess;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "database_column_name"))]
    pub struct DatabaseColumnName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "days_of_week_mask"))]
    pub struct DaysOfWeekMask;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "design_code"))]
    pub struct DesignCode;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "design_viewport"))]
    pub struct DesignViewport;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "ed25519_public_key"))]
    pub struct Ed25519PublicKey;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "evidence_measure"))]
    pub struct EvidenceMeasure;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "fix_event_kind"))]
    pub struct FixEventKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "fix_read_outcome"))]
    pub struct FixReadOutcome;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "fix_stage"))]
    pub struct FixStage;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "fix_verdict"))]
    pub struct FixVerdict;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "fix_watch_state"))]
    pub struct FixWatchState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "git_commit"))]
    pub struct GitCommit;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "git_ref_name"))]
    pub struct GitRefName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "git_tree"))]
    pub struct GitTree;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "github_actor"))]
    pub struct GithubActor;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "github_issue_url"))]
    pub struct GithubIssueUrl;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "github_login"))]
    pub struct GithubLogin;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "github_repo_name"))]
    pub struct GithubRepoName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "grpc_code"))]
    pub struct GrpcCode;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "hostname"))]
    pub struct Hostname;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "iana_time_zone"))]
    pub struct IanaTimeZone;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "inbox_deed"))]
    pub struct InboxDeed;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "inbox_grade"))]
    pub struct InboxGrade;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_action"))]
    pub struct InsightAction;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_dismissal"))]
    pub struct InsightDismissal;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_expected_impact"))]
    pub struct InsightExpectedImpact;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_fingerprint"))]
    pub struct InsightFingerprint;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_metric"))]
    pub struct InsightMetric;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_scope_kind"))]
    pub struct InsightScopeKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_signal_kind"))]
    pub struct InsightSignalKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_state"))]
    pub struct InsightState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_summary"))]
    pub struct InsightSummary;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "insight_title"))]
    pub struct InsightTitle;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "integration_kind"))]
    pub struct IntegrationKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "integration_read_outcome"))]
    pub struct IntegrationReadOutcome;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "integration_request"))]
    pub struct IntegrationRequest;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "job_failure_cause"))]
    pub struct JobFailureCause;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "job_kind"))]
    pub struct JobKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "job_lease_lane"))]
    pub struct JobLeaseLane;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "job_log_chunk_data"))]
    pub struct JobLogChunkData;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "job_log_stream"))]
    pub struct JobLogStream;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "job_name"))]
    pub struct JobName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "job_retry_kind"))]
    pub struct JobRetryKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "job_state"))]
    pub struct JobState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "key_check_blind_index"))]
    pub struct KeyCheckBlindIndex;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "kubernetes_namespace"))]
    pub struct KubernetesNamespace;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "loop_cadence"))]
    pub struct LoopCadence;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "loop_name"))]
    pub struct LoopName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "loop_template"))]
    pub struct LoopTemplate;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "loop_text"))]
    pub struct LoopText;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "mcp_observability_tool"))]
    pub struct McpObservabilityTool;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "mcp_schedule_tool"))]
    pub struct McpScheduleTool;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "mcp_token_name"))]
    pub struct McpTokenName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "mcp_token_scope"))]
    pub struct McpTokenScope;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "metric_goal"))]
    pub struct MetricGoal;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "minute_of_day"))]
    pub struct MinuteOfDay;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "mutation_shard_count"))]
    pub struct MutationShardCount;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "mutation_shard_index"))]
    pub struct MutationShardIndex;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "nix_ca"))]
    pub struct NixCa;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "nix_cache_name"))]
    pub struct NixCacheName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "nix_deriver_name"))]
    pub struct NixDeriverName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "nix_nar_compression"))]
    pub struct NixNarCompression;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "nix_store_hash"))]
    pub struct NixStoreHash;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "nix_store_path"))]
    pub struct NixStorePath;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "non_empty_text"))]
    pub struct NonEmptyText;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "non_negative_bigint"))]
    pub struct NonNegativeBigint;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "non_negative_integer"))]
    pub struct NonNegativeInteger;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "non_negative_smallint"))]
    pub struct NonNegativeSmallint;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "notification_channel_kind"))]
    pub struct NotificationChannelKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "notification_delivery_status"))]
    pub struct NotificationDeliveryStatus;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "observability_loki_selector"))]
    pub struct ObservabilityLokiSelector;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "observability_probe_query"))]
    pub struct ObservabilityProbeQuery;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "observability_service_name"))]
    pub struct ObservabilityServiceName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "observability_window_seconds"))]
    pub struct ObservabilityWindowSeconds;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "outbox_address"))]
    pub struct OutboxAddress;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "outbox_concurrency"))]
    pub struct OutboxConcurrency;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "outbox_error"))]
    pub struct OutboxError;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "outbox_kind"))]
    pub struct OutboxKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "page_measure"))]
    pub struct PageMeasure;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "positive_bigint"))]
    pub struct PositiveBigint;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "positive_integer"))]
    pub struct PositiveInteger;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "positive_smallint"))]
    pub struct PositiveSmallint;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "probe_threshold_comparator"))]
    pub struct ProbeThresholdComparator;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "project_mode"))]
    pub struct ProjectMode;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "project_probe_kind"))]
    pub struct ProjectProbeKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "project_probe_severity"))]
    pub struct ProjectProbeSeverity;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "project_visibility"))]
    pub struct ProjectVisibility;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "pull_request_author"))]
    pub struct PullRequestAuthor;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "pull_request_state"))]
    pub struct PullRequestState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "run_cancel_reason"))]
    pub struct RunCancelReason;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "run_priority"))]
    pub struct RunPriority;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "run_state"))]
    pub struct RunState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "run_trigger_event"))]
    pub struct RunTriggerEvent;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "running_version"))]
    pub struct RunningVersion;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "schedule_duration_seconds"))]
    pub struct ScheduleDurationSeconds;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sealed_admin_log"))]
    pub struct SealedAdminLog;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sealed_regular"))]
    pub struct SealedRegular;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sealed_sensitive"))]
    pub struct SealedSensitive;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sealed_totp"))]
    pub struct SealedTotp;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "secret_name"))]
    pub struct SecretName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_action_kind"))]
    pub struct SentinelActionKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_action_status"))]
    pub struct SentinelActionStatus;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_change_status"))]
    pub struct SentinelChangeStatus;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_finding_state"))]
    pub struct SentinelFindingState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_fingerprint"))]
    pub struct SentinelFingerprint;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_outcome"))]
    pub struct SentinelOutcome;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_probe_kind"))]
    pub struct SentinelProbeKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_probe_name"))]
    pub struct SentinelProbeName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_repo"))]
    pub struct SentinelRepo;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_severity"))]
    pub struct SentinelSeverity;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_subject"))]
    pub struct SentinelSubject;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sentinel_title"))]
    pub struct SentinelTitle;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "sha256"))]
    pub struct Sha256;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "signal_query_text"))]
    pub struct SignalQueryText;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "slot_status"))]
    pub struct SlotStatus;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "suggestion_level"))]
    pub struct SuggestionLevel;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "suggestion_outcome"))]
    pub struct SuggestionOutcome;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "suggestion_state"))]
    pub struct SuggestionState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "target_name"))]
    pub struct TargetName;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "tautology"))]
    pub struct Tautology;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "trace_id"))]
    pub struct TraceId;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "uuidv7"))]
    pub struct Uuidv7;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "webauthn_challenge"))]
    pub struct WebauthnChallenge;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "webauthn_counter"))]
    pub struct WebauthnCounter;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "webauthn_credential_id"))]
    pub struct WebauthnCredentialId;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "webauthn_public_key"))]
    pub struct WebauthnPublicKey;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "webhook_delivery_status"))]
    pub struct WebhookDeliveryStatus;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "webhook_role"))]
    pub struct WebhookRole;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "webp_image"))]
    pub struct WebpImage;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "worker_arch"))]
    pub struct WorkerArch;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "worker_build"))]
    pub struct WorkerBuild;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "worker_code_rule"))]
    pub struct WorkerCodeRule;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "worker_gate_kind"))]
    pub struct WorkerGateKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "worker_os"))]
    pub struct WorkerOs;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "worker_owner_budget"))]
    pub struct WorkerOwnerBudget;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "worker_status"))]
    pub struct WorkerStatus;
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::GrpcCode;

    admin_log_answers (admin_log_id) {
        admin_log_id -> Int8,
        code -> GrpcCode,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::AdminMethod;
    use super::sql_types::SealedAdminLog;
    use super::sql_types::GitCommit;
    use super::sql_types::TraceId;

    admin_logs (id) {
        id -> Int8,
        admin_session_id -> Nullable<Int8>,
        method -> AdminMethod,
        body -> Nullable<SealedAdminLog>,
        commit -> Nullable<GitCommit>,
        trace_id -> Nullable<TraceId>,
        at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::WebauthnChallenge;
    use super::sql_types::AdminPasskeyCeremony;

    admin_passkey_challenges (challenge) {
        challenge -> WebauthnChallenge,
        admin_user_id -> Int4,
        ceremony -> AdminPasskeyCeremony,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Sha256;
    use super::sql_types::AdminSessionEnd;
    use super::sql_types::Tautology;

    admin_sessions (id) {
        id -> Int8,
        admin_user_id -> Int4,
        token_sha256 -> Nullable<Sha256>,
        created_at -> Timestamptz,
        last_seen_at -> Timestamptz,
        ended_at -> Nullable<Timestamptz>,
        ended_by -> Nullable<AdminSessionEnd>,
        sign_in_attempt_id -> Nullable<Int8>,
        open -> Nullable<Tautology>,
        sign_in_succeeded -> Tautology,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::AdminEmailLowerBlindIndex;
    use super::sql_types::AdminAuthKind;
    use super::sql_types::AdminAuthMethod;
    use super::sql_types::AdminAuthOutcome;
    use super::sql_types::ClientAddress;
    use super::sql_types::WebauthnChallenge;
    use super::sql_types::Tautology;

    admin_user_auth_attempts (id) {
        id -> Int8,
        admin_user_id -> Nullable<Int4>,
        email_blind_index -> Nullable<AdminEmailLowerBlindIndex>,
        kind -> AdminAuthKind,
        method -> AdminAuthMethod,
        outcome -> AdminAuthOutcome,
        client_address -> ClientAddress,
        at -> Timestamptz,
        passkey_challenge -> Nullable<WebauthnChallenge>,
        passkey_id -> Nullable<Int4>,
        succeeded_sign_in -> Nullable<Tautology>,
        counts_toward_lockout -> Nullable<Tautology>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::AdminPasskeyName;
    use super::sql_types::WebauthnCredentialId;
    use super::sql_types::WebauthnPublicKey;
    use super::sql_types::WebauthnCounter;
    use super::sql_types::Hostname;

    admin_user_passkeys (id) {
        id -> Int4,
        admin_user_id -> Int4,
        name -> AdminPasskeyName,
        credential_id -> Nullable<WebauthnCredentialId>,
        public_key -> Nullable<WebauthnPublicKey>,
        counter -> WebauthnCounter,
        added_at -> Timestamptz,
        added_by_attempt_id -> Int8,
        removed_at -> Nullable<Timestamptz>,
        removed_by_attempt_id -> Nullable<Int8>,
        removed_on_host -> Nullable<Hostname>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::AdminPasswordSource;
    use super::sql_types::Argon2idHash;

    admin_user_passwords (admin_user_id) {
        admin_user_id -> Int4,
        source -> AdminPasswordSource,
        password_hash -> Argon2idHash,
        set_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::AdminPermissionMethod;

    admin_user_permissions (id) {
        id -> Int8,
        admin_user_id -> Int4,
        method -> AdminPermissionMethod,
        granted_at -> Timestamptz,
        granted_by_admin_user_id -> Nullable<Int4>,
        expires_at -> Nullable<Timestamptz>,
        revoked_at -> Nullable<Timestamptz>,
        revoked_by_admin_user_id -> Nullable<Int4>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::AdminRecoveryCodeBlindIndex;

    admin_user_recovery_codes (admin_user_totp_id, slot) {
        admin_user_totp_id -> Int4,
        slot -> Int2,
        code_blind_index -> Nullable<AdminRecoveryCodeBlindIndex>,
        used_by_attempt_id -> Nullable<Int8>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SealedTotp;
    use super::sql_types::AdminTotpEnrolmentEnd;

    admin_user_totp_enrolments (id) {
        id -> Int8,
        admin_user_id -> Int4,
        secret -> Nullable<SealedTotp>,
        created_at -> Timestamptz,
        ended_at -> Nullable<Timestamptz>,
        ended_by -> Nullable<AdminTotpEnrolmentEnd>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SealedTotp;
    use super::sql_types::NonNegativeBigint;

    admin_user_totps (id) {
        id -> Int4,
        admin_user_id -> Int4,
        enrolment_id -> Int8,
        secret -> Nullable<SealedTotp>,
        confirmed_at -> Timestamptz,
        last_step -> NonNegativeBigint,
        last_step_at -> Timestamptz,
        removed_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::SealedSensitive;
    use super::sql_types::AdminEmailLowerBlindIndex;
    use super::sql_types::Hostname;
    use super::sql_types::Tautology;

    admin_users (id) {
        id -> Int4,
        public_id -> Uuidv7,
        created_at -> Timestamptz,
        email -> SealedSensitive,
        email_blind_index -> AdminEmailLowerBlindIndex,
        created_on_host -> Hostname,
        deactivated_at -> Nullable<Timestamptz>,
        active -> Nullable<Tautology>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::AnalysisKind;
    use super::sql_types::AnalysisTrigger;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::AnalysisState;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::AnalysisHarness;
    use super::sql_types::AnalysisModel;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::AnalysisFailure;
    use super::sql_types::AnalystProse;
    use super::sql_types::ContextUrl;
    use super::sql_types::InsightTitle;

    analyses (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        kind -> AnalysisKind,
        trigger -> AnalysisTrigger,
        finding_fingerprint -> Nullable<SentinelFingerprint>,
        state -> AnalysisState,
        attempts -> NonNegativeSmallint,
        analyst_id -> Nullable<Int8>,
        lease_expires_at -> Nullable<Timestamptz>,
        deadline_at -> Nullable<Timestamptz>,
        harness -> Nullable<AnalysisHarness>,
        model -> Nullable<AnalysisModel>,
        input_tokens -> NonNegativeBigint,
        output_tokens -> NonNegativeBigint,
        last_failure -> Nullable<AnalysisFailure>,
        summary -> Nullable<AnalystProse>,
        requested_at -> Timestamptz,
        finished_at -> Nullable<Timestamptz>,
        loop_id -> Nullable<Int8>,
        cost_microusd -> Nullable<NonNegativeBigint>,
        page_url -> Nullable<ContextUrl>,
        revises_version_id -> Nullable<Int8>,
        tour_json -> Jsonb,
        fix_title -> Nullable<InsightTitle>,
        fix_brief -> Nullable<AnalystProse>,
        solutions_json -> Nullable<Jsonb>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::LoopName;
    use super::sql_types::ContextFilePath;
    use super::sql_types::GitCommit;
    use super::sql_types::NonNegativeInteger;
    use super::sql_types::ContextFileStatus;

    analysis_context_files (analysis_id, position) {
        analysis_id -> Int8,
        position -> NonNegativeSmallint,
        title -> LoopName,
        file_path -> ContextFilePath,
        commit_sha -> Nullable<GitCommit>,
        byte_len -> Nullable<NonNegativeInteger>,
        status -> ContextFileStatus,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::AnalysisItem;
    use super::sql_types::InsightTitle;
    use super::sql_types::AnalysisRejection;

    analysis_rejections (analysis_id, position) {
        analysis_id -> Int8,
        position -> NonNegativeSmallint,
        item -> AnalysisItem,
        title -> InsightTitle,
        reason -> AnalysisRejection,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::Uuidv7;
    use super::sql_types::SentinelProbeName;
    use super::sql_types::IntegrationRequest;
    use super::sql_types::DatabaseColumnName;

    analyst_insight_database_evidence (insight_id, position) {
        insight_id -> Int8,
        position -> NonNegativeSmallint,
        result_id -> Uuidv7,
        saved_query -> Nullable<SentinelProbeName>,
        query -> IntegrationRequest,
        asked_at -> Timestamptz,
        column_name -> Nullable<DatabaseColumnName>,
        cited_value -> Float8,
        observed_value -> Float8,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::Uuidv7;
    use super::sql_types::ProjectProbeKind;
    use super::sql_types::SignalQueryText;
    use super::sql_types::PositiveInteger;
    use super::sql_types::EvidenceMeasure;
    use super::sql_types::AnalystSeries;
    use super::sql_types::ObservabilityProbeQuery;

    analyst_insight_evidence (insight_id, position) {
        insight_id -> Int8,
        position -> NonNegativeSmallint,
        result_id -> Uuidv7,
        kind -> ProjectProbeKind,
        query -> SignalQueryText,
        window_start -> Timestamptz,
        window_end -> Timestamptz,
        step_seconds -> Nullable<PositiveInteger>,
        measure -> EvidenceMeasure,
        series -> Nullable<AnalystSeries>,
        cited_value -> Float8,
        observed_value -> Float8,
        feed_id -> Nullable<Int8>,
        scoped_query -> Nullable<ObservabilityProbeQuery>,
        labels_json -> Nullable<Jsonb>,
        points_json -> Nullable<Jsonb>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::InsightTitle;
    use super::sql_types::AnalystProse;
    use super::sql_types::SuggestionLevel;
    use super::sql_types::LoopText;

    analyst_insight_options (insight_id, position) {
        insight_id -> Int8,
        position -> NonNegativeSmallint,
        title -> InsightTitle,
        summary -> AnalystProse,
        impact -> AnalystProse,
        scope -> AnalystProse,
        risk -> AnalystProse,
        risk_level -> SuggestionLevel,
        brief -> LoopText,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::ProjectProbeSeverity;
    use super::sql_types::InsightTitle;
    use super::sql_types::AnalystProse;
    use super::sql_types::Sha256;
    use super::sql_types::SuggestionLevel;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::BetterDirection;
    use super::sql_types::InsightDismissal;
    use super::sql_types::PositiveInteger;
    use super::sql_types::GithubIssueUrl;
    use super::sql_types::AnalystInsightOutcome;

    analyst_insights (id) {
        id -> Int8,
        public_id -> Uuidv7,
        analysis_id -> Int8,
        project_id -> Int8,
        severity -> ProjectProbeSeverity,
        title -> InsightTitle,
        summary -> AnalystProse,
        action -> AnalystProse,
        fingerprint_sha256 -> Sha256,
        created_at -> Timestamptz,
        importance -> Nullable<AnalystProse>,
        confidence -> Nullable<SuggestionLevel>,
        recommended_position -> Nullable<NonNegativeSmallint>,
        tracked_position -> Nullable<NonNegativeSmallint>,
        tracked_better -> Nullable<BetterDirection>,
        dismissed_at -> Nullable<Timestamptz>,
        dismissal -> Nullable<InsightDismissal>,
        dismiss_note -> Nullable<AnalystProse>,
        handoff_until -> Nullable<Timestamptz>,
        chosen_position -> Nullable<NonNegativeSmallint>,
        issue_number -> Nullable<PositiveInteger>,
        issue_url -> Nullable<GithubIssueUrl>,
        filed_at -> Nullable<Timestamptz>,
        issue_closed_at -> Nullable<Timestamptz>,
        measure_after -> Nullable<Timestamptz>,
        measured_at -> Nullable<Timestamptz>,
        outcome -> Nullable<AnalystInsightOutcome>,
        outcome_value -> Nullable<Float8>,
        outcome_window_start -> Nullable<Timestamptz>,
        outcome_window_end -> Nullable<Timestamptz>,
        outcome_points_json -> Nullable<Jsonb>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::AnalystName;
    use super::sql_types::Sha256;

    analysts (id) {
        id -> Int8,
        name -> AnalystName,
        pairing_sha256 -> Nullable<Sha256>,
        pairing_expires_at -> Timestamptz,
        token_sha256 -> Nullable<Sha256>,
        created_at -> Timestamptz,
        paired_at -> Nullable<Timestamptz>,
        last_seen_at -> Nullable<Timestamptz>,
        revoked_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::GitCommit;
    use super::sql_types::PositiveBigint;

    before_merge_checks (project_id, head_sha) {
        project_id -> Int8,
        head_sha -> GitCommit,
        github_check_run_id -> PositiveBigint,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PositiveBigint;
    use super::sql_types::GitCommit;

    before_merge_pull_requests (project_id, number) {
        project_id -> Int8,
        number -> PositiveBigint,
        github_updated_at -> Timestamptz,
        head_sha -> Nullable<GitCommit>,
        unchecked -> Nullable<Text>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonEmptyText;
    use super::sql_types::GitRefName;
    use super::sql_types::IanaTimeZone;
    use super::sql_types::CiScheduleSkipReason;

    ci_schedule_firings (id) {
        id -> Int8,
        project_id -> Int8,
        cron_expression -> NonEmptyText,
        ref_name -> GitRefName,
        time_zone -> IanaTimeZone,
        scheduled_at -> Timestamptz,
        run_id -> Nullable<Int8>,
        skip_reason -> Nullable<CiScheduleSkipReason>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::NonEmptyText;
    use super::sql_types::GitRefName;
    use super::sql_types::IanaTimeZone;

    ci_schedules (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        name -> Nullable<NonEmptyText>,
        cron_expression -> NonEmptyText,
        ref_name -> GitRefName,
        time_zone -> IanaTimeZone,
        last_fired_minute -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        firings_unknown_before -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::GitCommit;
    use super::sql_types::CommitPusher;

    commit_pushes (project_id, head_sha) {
        project_id -> Int8,
        head_sha -> GitCommit,
        pusher -> CommitPusher,
        recorded_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::CronKey;
    use super::sql_types::PositiveInteger;
    use super::sql_types::CronOutcome;
    use super::sql_types::CronError;

    cron_runs (key, slot) {
        id -> Int8,
        key -> CronKey,
        interval_ms -> PositiveInteger,
        slot -> Timestamptz,
        started_at -> Timestamptz,
        deadline -> Timestamptz,
        finished_at -> Nullable<Timestamptz>,
        outcome -> Nullable<CronOutcome>,
        error -> Nullable<CronError>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::CronKey;

    crons (key) {
        key -> CronKey,
        enabled -> Bool,
        changed_at -> Timestamptz,
        changed_by_admin_user_id -> Int4,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::DataSourceFeedUid;
    use super::sql_types::DataSourceFeedName;
    use super::sql_types::DataSourceFeedType;

    data_source_feeds (id) {
        id -> Int8,
        public_id -> Uuidv7,
        data_source_id -> Int8,
        uid -> DataSourceFeedUid,
        name -> DataSourceFeedName,
        feed_type -> DataSourceFeedType,
        missing_since -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::DataSourceName;
    use super::sql_types::DataSourceKind;
    use super::sql_types::DataSourceBaseUrl;
    use super::sql_types::SealedSensitive;
    use super::sql_types::DataSourceTokenAccess;
    use super::sql_types::DataSourceCheckOutcome;

    data_sources (id) {
        id -> Int8,
        public_id -> Uuidv7,
        name -> DataSourceName,
        kind -> DataSourceKind,
        base_url -> DataSourceBaseUrl,
        token -> SealedSensitive,
        token_access -> DataSourceTokenAccess,
        enabled -> Bool,
        last_checked_at -> Timestamptz,
        last_check_outcome -> DataSourceCheckOutcome,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::DesignViewport;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::AnalystProse;

    design_comments (id) {
        id -> Int8,
        public_id -> Uuidv7,
        suggestion_id -> Int8,
        version_id -> Nullable<Int8>,
        viewport -> DesignViewport,
        left_permille -> Nullable<NonNegativeSmallint>,
        top_permille -> Nullable<NonNegativeSmallint>,
        width_permille -> Nullable<PositiveSmallint>,
        height_permille -> Nullable<PositiveSmallint>,
        body -> AnalystProse,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::ContextUrl;

    design_pages (suggestion_id) {
        suggestion_id -> Int8,
        url -> ContextUrl,
        system_json -> Jsonb,
        captured_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::DesignViewport;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::WebpImage;

    design_screens (id) {
        id -> Int8,
        public_id -> Uuidv7,
        suggestion_id -> Int8,
        version_id -> Nullable<Int8>,
        viewport -> DesignViewport,
        width -> PositiveSmallint,
        height -> PositiveSmallint,
        image -> WebpImage,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::AnalystProse;
    use super::sql_types::DesignCode;

    design_versions (id) {
        id -> Int8,
        public_id -> Uuidv7,
        suggestion_id -> Int8,
        position -> NonNegativeSmallint,
        number -> PositiveSmallint,
        analysis_id -> Int8,
        revises_id -> Nullable<Int8>,
        rationale -> AnalystProse,
        improves_clarity -> Bool,
        improves_conversion -> Bool,
        improves_accessibility -> Bool,
        improves_consistency -> Bool,
        html -> DesignCode,
        css -> DesignCode,
        findings_json -> Jsonb,
        accessible -> Bool,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::FixEventKind;
    use super::sql_types::NonEmptyText;
    use super::sql_types::RunningVersion;
    use super::sql_types::FixVerdict;

    fix_events (id) {
        id -> Int8,
        watch_id -> Int8,
        kind -> FixEventKind,
        at -> Timestamptz,
        note -> Nullable<NonEmptyText>,
        version -> Nullable<RunningVersion>,
        verdict -> Nullable<FixVerdict>,
        admin_user_id -> Nullable<Int4>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::FixStage;
    use super::sql_types::FixReadOutcome;
    use super::sql_types::NonEmptyText;

    fix_readings (watch_id, round, stage, position) {
        watch_id -> Int8,
        round -> NonNegativeSmallint,
        stage -> FixStage,
        position -> NonNegativeSmallint,
        outcome -> FixReadOutcome,
        value -> Nullable<Float8>,
        note -> Nullable<NonEmptyText>,
        read_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::NonEmptyText;
    use super::sql_types::FixWatchState;
    use super::sql_types::PositiveInteger;
    use super::sql_types::GitCommit;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::RunningVersion;
    use super::sql_types::FixVerdict;

    fix_watches (id) {
        id -> Int8,
        public_id -> Uuidv7,
        finding_fingerprint -> Nullable<SentinelFingerprint>,
        insight_id -> Nullable<Int8>,
        suggestion_id -> Nullable<Int8>,
        solution -> Nullable<NonEmptyText>,
        plan_json -> Jsonb,
        started_at -> Timestamptz,
        admin_user_id -> Nullable<Int4>,
        state -> FixWatchState,
        next_look_at -> Timestamptz,
        asked_at -> Nullable<Timestamptz>,
        stuck_reason -> Nullable<NonEmptyText>,
        pull_request_number -> Nullable<PositiveInteger>,
        merge_commit -> Nullable<GitCommit>,
        merged_at -> Nullable<Timestamptz>,
        round -> NonNegativeSmallint,
        deployed_at -> Nullable<Timestamptz>,
        deployed_version -> Nullable<RunningVersion>,
        verdict -> Nullable<FixVerdict>,
        verdict_reason -> Nullable<NonEmptyText>,
        judged_at -> Nullable<Timestamptz>,
        overruled_verdict -> Nullable<FixVerdict>,
        overruled_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PositiveInteger;

    github_pr_human_pushes (project_id, pr_number) {
        project_id -> Int8,
        pr_number -> PositiveInteger,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::GitCommit;

    github_ref_heads (project_id, ref_name) {
        project_id -> Int8,
        ref_name -> Text,
        source_ref -> Text,
        head_sha -> Nullable<GitCommit>,
        previous_sha -> Nullable<GitCommit>,
    }
}

diesel::table! {
    github_run_refs (run_id, ref_name) {
        run_id -> Int8,
        ref_name -> Text,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PositiveBigint;
    use super::sql_types::GitCommit;
    use super::sql_types::GitRefName;
    use super::sql_types::GithubActor;

    github_trusted_pushes (github_repo_id, head_sha, sender, ref_name) {
        github_repo_id -> PositiveBigint,
        head_sha -> GitCommit,
        ref_name -> GitRefName,
        sender -> GithubActor,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonEmptyText;
    use super::sql_types::WebhookDeliveryStatus;
    use super::sql_types::PositiveBigint;

    github_webhook_deliveries (delivery_id) {
        delivery_id -> NonEmptyText,
        event_name -> NonEmptyText,
        received_at -> Timestamptz,
        deduplicated_run_id -> Nullable<Int8>,
        status -> Nullable<WebhookDeliveryStatus>,
        reason -> Nullable<Text>,
        http_status -> Nullable<Int2>,
        project_id -> Nullable<Int8>,
        github_repo_id -> Nullable<PositiveBigint>,
        action -> Nullable<Text>,
        ref_name -> Nullable<Text>,
        head_sha -> Nullable<Text>,
        actor -> Nullable<Text>,
        run_id -> Nullable<Int8>,
        job_id -> Nullable<Int8>,
        replayed_from_delivery_id -> Nullable<NonEmptyText>,
        payload -> Nullable<Bytea>,
        payload_bytes -> Nullable<Int4>,
        payload_expires_at -> Nullable<Timestamptz>,
        payload_pruned_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Tautology;
    use super::sql_types::NonEmptyText;

    github_webhook_recovery_state (id) {
        id -> Tautology,
        settled_until -> Nullable<Timestamptz>,
        truncated_cursor -> Nullable<NonEmptyText>,
        truncated_recorded_at -> Nullable<Timestamptz>,
        truncated_settled_until -> Nullable<Timestamptz>,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::InboxDeed;
    use super::sql_types::ArchiveReason;
    use super::sql_types::NonEmptyText;

    inbox_deeds (id) {
        id -> Int8,
        finding_fingerprint -> Nullable<SentinelFingerprint>,
        insight_id -> Nullable<Int8>,
        suggestion_id -> Nullable<Int8>,
        deed -> InboxDeed,
        archive_reason -> Nullable<ArchiveReason>,
        note -> Nullable<NonEmptyText>,
        admin_user_id -> Nullable<Int4>,
        at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::InboxGrade;

    inbox_regrades (id) {
        id -> Int8,
        finding_fingerprint -> Nullable<SentinelFingerprint>,
        insight_id -> Nullable<Int8>,
        suggestion_id -> Nullable<Int8>,
        ruled -> InboxGrade,
        chosen -> Nullable<InboxGrade>,
        chosen_at -> Timestamptz,
        admin_user_id -> Nullable<Int4>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::InsightMetric;
    use super::sql_types::InsightScopeKind;
    use super::sql_types::NonEmptyText;
    use super::sql_types::InsightTitle;
    use super::sql_types::InsightAction;
    use super::sql_types::NonNegativeInteger;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::PositiveInteger;
    use super::sql_types::InsightState;
    use super::sql_types::InsightSignalKind;
    use super::sql_types::InsightFingerprint;
    use super::sql_types::InsightSummary;
    use super::sql_types::InsightExpectedImpact;

    insights (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        metric -> InsightMetric,
        scope_kind -> InsightScopeKind,
        scope_value -> Nullable<NonEmptyText>,
        title -> InsightTitle,
        action -> InsightAction,
        baseline_value -> Float8,
        baseline_window_start -> Timestamptz,
        baseline_window_end -> Timestamptz,
        baseline_sample_count -> NonNegativeInteger,
        threshold_ratio -> Float8,
        reflect_window_days -> PositiveSmallint,
        reflect_min_runs -> PositiveInteger,
        github_issue_number -> Nullable<PositiveInteger>,
        state -> InsightState,
        tracking_started_at -> Nullable<Timestamptz>,
        result_value -> Nullable<Float8>,
        result_window_start -> Nullable<Timestamptz>,
        result_window_end -> Nullable<Timestamptz>,
        result_sample_count -> Nullable<NonNegativeInteger>,
        evaluated_at -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        signal_kind -> InsightSignalKind,
        fingerprint -> Nullable<InsightFingerprint>,
        summary -> Nullable<InsightSummary>,
        evidence_json -> Jsonb,
        options_json -> Jsonb,
        expected_impact -> Nullable<InsightExpectedImpact>,
        confidence -> Float8,
        rank_score -> Float8,
        chosen_option -> Nullable<InsightTitle>,
        handoff_until -> Nullable<Timestamptz>,
        expiry_reason -> Nullable<NonEmptyText>,
        previous_insight_id -> Nullable<Int8>,
        recheck_note -> Nullable<NonEmptyText>,
        resolved_at -> Nullable<Timestamptz>,
        resolved_reason -> Nullable<NonEmptyText>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::IntegrationReadOutcome;
    use super::sql_types::NonNegativeInteger;

    integration_read_outcomes (read_id) {
        read_id -> Int8,
        outcome -> IntegrationReadOutcome,
        items -> NonNegativeInteger,
        bytes -> NonNegativeInteger,
        elapsed_ms -> NonNegativeInteger,
        cost -> Nullable<Float8>,
        finished_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::IntegrationKind;
    use super::sql_types::SentinelProbeName;
    use super::sql_types::IntegrationRequest;

    integration_reads (id) {
        id -> Int8,
        public_id -> Uuidv7,
        token_id -> Nullable<Int8>,
        project_id -> Int8,
        kind -> IntegrationKind,
        saved_query -> Nullable<SentinelProbeName>,
        request -> IntegrationRequest,
        asked_at -> Timestamptz,
        fix_watch_id -> Nullable<Int8>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PositiveInteger;
    use super::sql_types::PullRequestState;

    issue_pull_requests (project_id, issue_number, number) {
        project_id -> Int8,
        issue_number -> PositiveInteger,
        number -> PositiveInteger,
        state -> PullRequestState,
        first_seen_at -> Timestamptz,
        changed_at -> Timestamptz,
    }
}

diesel::table! {
    job_artifact_payloads (artifact_id) {
        artifact_id -> Int8,
        content -> Bytea,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::ArtifactKind;
    use super::sql_types::ArtifactRelativePath;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::Sha256;

    job_artifacts (id) {
        id -> Int8,
        public_id -> Uuidv7,
        job_id -> Int8,
        kind -> ArtifactKind,
        relative_path -> ArtifactRelativePath,
        size_bytes -> NonNegativeBigint,
        sha256 -> Sha256,
        metadata_json -> Jsonb,
        acknowledged_at -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::JobState;
    use super::sql_types::CiSummaryMarkdown;

    job_attempt_outcomes (job_id, attempt) {
        job_id -> Int8,
        attempt -> NonNegativeSmallint,
        state -> JobState,
        summary_markdown -> Nullable<CiSummaryMarkdown>,
        finished_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::JobName;
    use super::sql_types::WorkerArch;
    use super::sql_types::JobKind;
    use super::sql_types::JobState;
    use super::sql_types::PositiveInteger;
    use super::sql_types::PositiveBigint;

    job_attempt_resources (job_id, attempt) {
        job_id -> Int8,
        attempt -> PositiveSmallint,
        project_id -> Int8,
        job_name -> JobName,
        required_arch -> WorkerArch,
        job_kind -> JobKind,
        worker_id -> Int8,
        outcome -> JobState,
        is_default_branch -> Bool,
        from_cache -> Bool,
        peak_memory_mib -> Nullable<PositiveInteger>,
        cpu_time_ms -> Nullable<PositiveBigint>,
        cpu_cores_millicores -> Nullable<PositiveInteger>,
        wall_time_ms -> Nullable<PositiveBigint>,
        recorded_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::JobName;
    use super::sql_types::WorkerArch;
    use super::sql_types::CiWorkerName;
    use super::sql_types::PositiveInteger;

    job_daemon_leases (job_id, lease_id) {
        job_id -> Int8,
        lease_id -> NonNegativeBigint,
        project_id -> Int8,
        job_name -> JobName,
        required_arch -> WorkerArch,
        worker_name -> CiWorkerName,
        limit_mib -> PositiveInteger,
        shared -> Bool,
        killed_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;

    job_failed_tests (job_id, attempt) {
        job_id -> Int8,
        attempt -> NonNegativeSmallint,
        tests_json -> Jsonb,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::JobLogStream;
    use super::sql_types::JobLogChunkData;
    use super::sql_types::NonNegativeInteger;

    job_log_chunks (job_id, seq) {
        job_id -> Int8,
        seq -> NonNegativeBigint,
        stream -> JobLogStream,
        data -> JobLogChunkData,
        byte_offset -> NonNegativeInteger,
        created_at -> Timestamptz,
        lease_id -> Nullable<NonNegativeBigint>,
        lease_offset -> Nullable<NonNegativeBigint>,
        received_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeBigint;

    job_log_reads (id) {
        id -> Int8,
        token_id -> Int8,
        job_id -> Int8,
        start_byte -> NonNegativeBigint,
        end_byte -> NonNegativeBigint,
        read_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::JobRetryKind;
    use super::sql_types::JobFailureCause;
    use super::sql_types::NonEmptyText;

    job_retries (job_id, attempt) {
        job_id -> Int8,
        attempt -> NonNegativeSmallint,
        kind -> JobRetryKind,
        cause -> JobFailureCause,
        line -> Nullable<NonEmptyText>,
        worker_id -> Int8,
        retried_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;

    job_test_reports (job_id, attempt) {
        job_id -> Int8,
        attempt -> NonNegativeSmallint,
        report_json -> Jsonb,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::WorkerGateKind;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::NonNegativeBigint;

    job_worker_gate_releases (job_id, worker_id, gate_kind) {
        job_id -> Int8,
        worker_id -> Int8,
        gate_kind -> WorkerGateKind,
        reason -> Text,
        release_count -> PositiveSmallint,
        held_at -> Nullable<Timestamptz>,
        baseline_disk_free_mib -> Nullable<NonNegativeBigint>,
        updated_at -> Timestamptz,
        held_until -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::JobName;
    use super::sql_types::JobKind;
    use super::sql_types::WorkerArch;
    use super::sql_types::JobState;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::PositiveBigint;
    use super::sql_types::CiSummaryMarkdown;
    use super::sql_types::Tautology;
    use super::sql_types::RunPriority;
    use super::sql_types::JobLeaseLane;
    use super::sql_types::PositiveInteger;
    use super::sql_types::NonEmptyText;
    use super::sql_types::JobFailureCause;
    use super::sql_types::Sha256;

    jobs (id) {
        id -> Int8,
        public_id -> Uuidv7,
        run_id -> Int8,
        target_id -> Nullable<Int8>,
        name -> JobName,
        kind -> JobKind,
        depends_on -> Array<Nullable<Text>>,
        required_arch -> WorkerArch,
        required_labels -> Array<Nullable<Text>>,
        spec_json -> Jsonb,
        state -> JobState,
        attempt -> NonNegativeSmallint,
        max_attempts -> PositiveSmallint,
        worker_id -> Nullable<Int8>,
        lease_id -> NonNegativeBigint,
        lease_expires_at -> Nullable<Timestamptz>,
        github_check_run_id -> Nullable<PositiveBigint>,
        summary_markdown -> Nullable<CiSummaryMarkdown>,
        summary_json -> Jsonb,
        exit_code -> Nullable<Int4>,
        created_at -> Timestamptz,
        started_at -> Nullable<Timestamptz>,
        stopping_at -> Nullable<Timestamptz>,
        finished_at -> Nullable<Timestamptz>,
        updated_at -> Timestamptz,
        first_log_seq -> Nullable<NonNegativeBigint>,
        condition_skipped -> Nullable<Tautology>,
        aged_lease_priority -> Nullable<RunPriority>,
        replaced_by_run_id -> Nullable<Int8>,
        retry_at -> Nullable<Timestamptz>,
        lost_on_workers -> Nullable<Array<Nullable<Text>>>,
        lost_lease_terminal -> Nullable<Tautology>,
        lease_lane -> Nullable<JobLeaseLane>,
        require_build_slot -> Nullable<Tautology>,
        leased_expected_memory_mib -> Nullable<PositiveInteger>,
        leased_expected_cores_millicores -> Nullable<PositiveInteger>,
        offered_at -> Nullable<Timestamptz>,
        offered_to_worker_id -> Nullable<Int8>,
        placement -> Nullable<NonEmptyText>,
        network_failure -> Nullable<Tautology>,
        failure_cause -> Nullable<JobFailureCause>,
        failure_line -> Nullable<NonEmptyText>,
        failure_patterns -> Nullable<PositiveSmallint>,
        automatic_retries -> Nullable<PositiveSmallint>,
        avoid_worker_id -> Nullable<Int8>,
        avoid_worker_until -> Nullable<Timestamptz>,
        reuse_key -> Nullable<Sha256>,
        reused_from_run_id -> Nullable<Int8>,
        reserved_cores_millicores -> Nullable<PositiveInteger>,
        matrix_group -> Nullable<JobName>,
        matrix_fail_fast -> Nullable<Bool>,
        matrix_max_parallel -> Nullable<PositiveSmallint>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Tautology;
    use super::sql_types::SealedSensitive;
    use super::sql_types::SealedRegular;
    use super::sql_types::KeyCheckBlindIndex;
    use super::sql_types::SealedTotp;
    use super::sql_types::SealedAdminLog;

    key_checks (id) {
        id -> Tautology,
        created_at -> Timestamptz,
        sensitive -> SealedSensitive,
        regular -> SealedRegular,
        blind_index -> KeyCheckBlindIndex,
        totp -> SealedTotp,
        admin_log -> SealedAdminLog,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::LoopName;
    use super::sql_types::AnalystProse;
    use super::sql_types::LoopCadence;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::PositiveBigint;
    use super::sql_types::ContextUrl;
    use super::sql_types::LoopTemplate;

    loops (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        name -> LoopName,
        objective -> AnalystProse,
        cadence -> LoopCadence,
        reads_runs -> Bool,
        reads_job_logs -> Bool,
        reads_tests -> Bool,
        reads_signals -> Bool,
        reads_insights -> Bool,
        runs_per_week_max -> PositiveSmallint,
        tokens_per_week_max -> PositiveBigint,
        paused_at -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        page_url -> Nullable<ContextUrl>,
        template -> Nullable<LoopTemplate>,
        tour_json -> Jsonb,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::McpObservabilityTool;

    mcp_observability_actions (admin_log_id) {
        admin_log_id -> Int8,
        token_id -> Int8,
        tool -> McpObservabilityTool,
        at -> Timestamptz,
    }
}

diesel::table! {
    mcp_run_actions (admin_log_id) {
        admin_log_id -> Int8,
        token_id -> Int8,
        run_id -> Int8,
        tool -> Text,
        at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::McpScheduleTool;

    mcp_schedule_actions (admin_log_id) {
        admin_log_id -> Int8,
        token_id -> Int8,
        tool -> McpScheduleTool,
        at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::McpTokenName;
    use super::sql_types::McpTokenScope;
    use super::sql_types::Sha256;

    mcp_tokens (id) {
        id -> Int8,
        public_id -> Uuidv7,
        name -> McpTokenName,
        scope -> McpTokenScope,
        token_sha256 -> Nullable<Sha256>,
        created_at -> Timestamptz,
        expires_at -> Timestamptz,
        revoked_at -> Nullable<Timestamptz>,
        project_id -> Nullable<Int8>,
        analysis_id -> Nullable<Int8>,
    }
}

diesel::table! {
    mutation_survivors (target_id) {
        target_id -> Int8,
        job_id -> Int8,
        survivors -> Jsonb,
    }
}

diesel::table! {
    nix_cache_access (nar_id) {
        nar_id -> Int8,
        accessed_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::NixStoreHash;

    nix_cache_job_paths (job_id, lease_id, cache_id, store_hash) {
        job_id -> Int8,
        lease_id -> NonNegativeBigint,
        cache_id -> Int8,
        store_hash -> NixStoreHash,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NixStoreHash;
    use super::sql_types::NixStorePath;

    nix_cache_machine_paths (id) {
        id -> Int8,
        machine_id -> Int8,
        cache_id -> Int8,
        nar_id -> Int8,
        store_hash -> NixStoreHash,
        store_path -> NixStorePath,
        references_basenames -> Array<Nullable<Text>>,
        signature -> Text,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::CiWorkerName;

    nix_cache_machines (id) {
        id -> Int8,
        name -> CiWorkerName,
        public_key -> Text,
        registered_at -> Timestamptz,
        revoked_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NixStoreHash;
    use super::sql_types::NixStorePath;
    use super::sql_types::NixDeriverName;
    use super::sql_types::NixCa;

    nix_cache_narinfos (id) {
        id -> Int8,
        cache_id -> Int8,
        nar_id -> Int8,
        store_hash -> NixStoreHash,
        store_path -> NixStorePath,
        deriver -> Nullable<NixDeriverName>,
        references_basenames -> Array<Nullable<Text>>,
        signatures -> Array<Nullable<Text>>,
        ca -> Nullable<NixCa>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Sha256;
    use super::sql_types::PositiveBigint;
    use super::sql_types::NixNarCompression;

    nix_cache_nars (id) {
        id -> Int8,
        nar_sha256 -> Sha256,
        nar_size -> PositiveBigint,
        file_sha256 -> Sha256,
        file_size -> PositiveBigint,
        compression -> NixNarCompression,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeBigint;

    nix_cache_pins (job_id) {
        job_id -> Int8,
        lease_id -> NonNegativeBigint,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::NixStoreHash;
    use super::sql_types::NixStorePath;
    use super::sql_types::NixDeriverName;
    use super::sql_types::NixCa;

    nix_cache_uploads (job_id, lease_id, cache_id, store_hash) {
        job_id -> Int8,
        lease_id -> NonNegativeBigint,
        cache_id -> Int8,
        nar_id -> Int8,
        store_hash -> NixStoreHash,
        store_path -> NixStorePath,
        deriver -> Nullable<NixDeriverName>,
        references_basenames -> Array<Nullable<Text>>,
        signatures -> Array<Nullable<Text>>,
        ca -> Nullable<NixCa>,
    }
}

diesel::table! {
    nix_cache_upstream_paths (narinfo_id) {
        narinfo_id -> Int8,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::NixCacheName;
    use super::sql_types::SealedSensitive;
    use super::sql_types::Ed25519PublicKey;
    use super::sql_types::PositiveInteger;

    nix_caches (id) {
        id -> Int8,
        public_id -> Uuidv7,
        name -> NixCacheName,
        signing_key_ciphertext -> SealedSensitive,
        signing_public_key -> Ed25519PublicKey,
        priority -> PositiveInteger,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        upstream_public_keys -> Nullable<Array<Nullable<Text>>>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::OutboxAddress;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::Uuidv7;
    use super::sql_types::OutboxError;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::PositiveInteger;
    use super::sql_types::NonNegativeInteger;
    use super::sql_types::OutboxKind;
    use super::sql_types::OutboxConcurrency;

    outbox (id) {
        id -> Int8,
        address -> OutboxAddress,
        payload -> Jsonb,
        created_at -> Timestamptz,
        attempts -> NonNegativeSmallint,
        available_at -> Timestamptz,
        claim -> Nullable<Uuidv7>,
        last_error -> Nullable<OutboxError>,
        dead_at -> Nullable<Timestamptz>,
        expires_at -> Nullable<Timestamptz>,
        expired_at -> Nullable<Timestamptz>,
        tries_max -> PositiveSmallint,
        pause_first_ms -> PositiveInteger,
        pause_max_ms -> PositiveInteger,
        revivals -> NonNegativeInteger,
        kind -> OutboxKind,
        concurrency -> OutboxConcurrency,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Sha256;
    use super::sql_types::Tautology;
    use super::sql_types::CiWorkerName;
    use super::sql_types::WorkerCodeRule;

    pairing_tokens (id) {
        id -> Int8,
        token_sha256 -> Sha256,
        labels -> Array<Nullable<Text>>,
        created_at -> Timestamptz,
        expires_at -> Timestamptz,
        consumed_at -> Nullable<Timestamptz>,
        consumed -> Nullable<Tautology>,
        machine_name -> Nullable<CiWorkerName>,
        code_rule -> WorkerCodeRule,
        code_projects -> Nullable<Array<Nullable<Text>>>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::SentinelProbeName;
    use super::sql_types::ProjectProbeKind;
    use super::sql_types::DataSourceFeedType;
    use super::sql_types::ObservabilityProbeQuery;
    use super::sql_types::ProbeThresholdComparator;
    use super::sql_types::ObservabilityWindowSeconds;
    use super::sql_types::ProjectProbeSeverity;
    use super::sql_types::AnalystProse;
    use super::sql_types::PositiveInteger;
    use super::sql_types::NonNegativeInteger;

    probe_proposals (id) {
        id -> Int8,
        public_id -> Uuidv7,
        analysis_id -> Int8,
        project_id -> Int8,
        name -> SentinelProbeName,
        kind -> ProjectProbeKind,
        feed_id -> Int8,
        feed_type -> DataSourceFeedType,
        query -> ObservabilityProbeQuery,
        threshold_value -> Nullable<Float8>,
        threshold_comparator -> Nullable<ProbeThresholdComparator>,
        window_seconds -> ObservabilityWindowSeconds,
        severity -> ProjectProbeSeverity,
        rationale -> AnalystProse,
        points_evaluated -> PositiveInteger,
        points_fired -> NonNegativeInteger,
        created_at -> Timestamptz,
        points_json -> Nullable<Jsonb>,
        decided_at -> Nullable<Timestamptz>,
        reject_reason -> Nullable<AnalystProse>,
        probe_id -> Nullable<Int8>,
    }
}

diesel::table! {
    project_analysis_opt_ins (project_id) {
        project_id -> Int8,
        enabled_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::ContextKind;
    use super::sql_types::LoopName;
    use super::sql_types::ContextUrl;
    use super::sql_types::LoopText;
    use super::sql_types::ContextFilePath;
    use super::sql_types::Tautology;

    project_context_items (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        kind -> ContextKind,
        title -> LoopName,
        url -> Nullable<ContextUrl>,
        body -> Nullable<LoopText>,
        created_at -> Timestamptz,
        file_path -> Nullable<ContextFilePath>,
        as_instruction -> Nullable<Tautology>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NotificationChannelKind;
    use super::sql_types::SealedSensitive;
    use super::sql_types::BranchPattern;
    use super::sql_types::RunTriggerEvent;
    use super::sql_types::NotificationDeliveryStatus;

    project_notification_channels (id) {
        id -> Int8,
        project_id -> Int8,
        name -> Text,
        kind -> NotificationChannelKind,
        target_ciphertext -> SealedSensitive,
        target_preview -> Text,
        telegram_chat_id -> Nullable<Text>,
        secret_ciphertext -> Nullable<SealedSensitive>,
        has_signing_secret -> Bool,
        enabled -> Bool,
        notify_on_failure -> Bool,
        notify_on_recovery -> Bool,
        notify_on_fuzz_crash -> Bool,
        branch_pattern -> Nullable<BranchPattern>,
        trigger_events -> Array<Nullable<RunTriggerEvent>>,
        last_delivery_at -> Nullable<Timestamptz>,
        last_delivery_status -> Nullable<NotificationDeliveryStatus>,
        last_delivery_http_status -> Nullable<Int2>,
        last_delivery_error -> Nullable<Text>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::KubernetesNamespace;
    use super::sql_types::ObservabilityLokiSelector;
    use super::sql_types::ObservabilityServiceName;

    project_observability (project_id) {
        project_id -> Int8,
        namespace -> KubernetesNamespace,
        service_names -> Array<Nullable<Text>>,
        loki_selector -> Nullable<ObservabilityLokiSelector>,
        tempo_service -> Nullable<ObservabilityServiceName>,
        enabled -> Bool,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::SentinelProbeName;
    use super::sql_types::ProjectProbeKind;
    use super::sql_types::DataSourceFeedType;
    use super::sql_types::ObservabilityProbeQuery;
    use super::sql_types::ProbeThresholdComparator;
    use super::sql_types::ObservabilityWindowSeconds;
    use super::sql_types::ProjectProbeSeverity;

    project_probes (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        name -> SentinelProbeName,
        kind -> ProjectProbeKind,
        feed_type -> DataSourceFeedType,
        query -> ObservabilityProbeQuery,
        threshold_value -> Nullable<Float8>,
        threshold_comparator -> Nullable<ProbeThresholdComparator>,
        window_seconds -> ObservabilityWindowSeconds,
        severity -> ProjectProbeSeverity,
        enabled -> Bool,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        feed_id -> Int8,
    }
}

diesel::table! {
    project_pull_request_syncs (project_id) {
        project_id -> Int8,
        backfilled_at -> Timestamptz,
        watermark_at -> Timestamptz,
        last_synced_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PositiveBigint;
    use super::sql_types::PullRequestAuthor;
    use super::sql_types::PullRequestState;

    project_pull_requests (project_id, number) {
        project_id -> Int8,
        number -> PositiveBigint,
        author -> PullRequestAuthor,
        state -> PullRequestState,
        github_updated_at -> Timestamptz,
        synced_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SecretName;
    use super::sql_types::BranchPattern;
    use super::sql_types::SealedSensitive;

    project_secrets (id) {
        id -> Int8,
        project_id -> Int8,
        name -> SecretName,
        branch_pattern -> BranchPattern,
        ciphertext -> SealedSensitive,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::CiSlug;
    use super::sql_types::GithubLogin;
    use super::sql_types::GithubRepoName;
    use super::sql_types::PositiveBigint;
    use super::sql_types::NonEmptyText;
    use super::sql_types::ProjectVisibility;
    use super::sql_types::CiConfigToml;
    use super::sql_types::Tautology;
    use super::sql_types::ProjectMode;
    use super::sql_types::NixCacheName;

    projects (id) {
        id -> Int8,
        public_id -> Uuidv7,
        slug -> CiSlug,
        github_owner -> GithubLogin,
        github_repo -> GithubRepoName,
        github_repo_id -> Nullable<PositiveBigint>,
        installation_id -> Nullable<PositiveBigint>,
        default_branch -> NonEmptyText,
        visibility -> ProjectVisibility,
        trusted_authors_only -> Bool,
        trusted_authors -> Array<Nullable<Text>>,
        allow_forks -> Bool,
        default_labels -> Array<Nullable<Text>>,
        synced_config_toml -> Nullable<CiConfigToml>,
        config_override_toml -> Nullable<CiConfigToml>,
        enabled -> Bool,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        managed_in_git -> Nullable<Tautology>,
        mode -> Nullable<ProjectMode>,
        cache_name -> Nullable<NixCacheName>,
        cache_push_branches -> Nullable<Array<Nullable<Text>>>,
        config_sync_error -> Nullable<Text>,
        config_sync_error_at -> Nullable<Timestamptz>,
        hold_bot_pull_requests -> Nullable<Tautology>,
        raise_pull_requests -> Nullable<Tautology>,
        ignore_pull_request_results -> Nullable<Tautology>,
        before_merge_check -> Nullable<Tautology>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::AnnotationContext;
    use super::sql_types::AnnotationStyle;
    use super::sql_types::AnnotationMarkdown;

    run_annotations (id) {
        id -> Int8,
        job_id -> Int8,
        context -> AnnotationContext,
        style -> AnnotationStyle,
        markdown -> AnnotationMarkdown,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PositiveBigint;

    run_machine_minutes_checks (run_id) {
        run_id -> Int8,
        github_check_run_id -> PositiveBigint,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::RunTriggerEvent;
    use super::sql_types::GitRefName;
    use super::sql_types::GitCommit;
    use super::sql_types::PositiveInteger;
    use super::sql_types::GithubActor;
    use super::sql_types::RunState;
    use super::sql_types::RunCancelReason;
    use super::sql_types::PositiveBigint;
    use super::sql_types::RunPriority;
    use super::sql_types::WebhookRole;
    use super::sql_types::Tautology;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::NonEmptyText;
    use super::sql_types::GitTree;

    runs (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        trigger_event -> RunTriggerEvent,
        ref_name -> GitRefName,
        head_sha -> GitCommit,
        base_sha -> Nullable<GitCommit>,
        pr_number -> Nullable<PositiveInteger>,
        actor -> GithubActor,
        state -> RunState,
        cancel_reason -> Nullable<RunCancelReason>,
        version -> PositiveBigint,
        created_at -> Timestamptz,
        started_at -> Nullable<Timestamptz>,
        finished_at -> Nullable<Timestamptz>,
        updated_at -> Timestamptz,
        root_flake_has_x86_64_linux_checks -> Nullable<Bool>,
        github_check_run_id -> Nullable<PositiveBigint>,
        priority -> RunPriority,
        webhook_role -> Nullable<WebhookRole>,
        superseded_by_run_id -> Nullable<Int8>,
        pr_sender_is_bot -> Nullable<Bool>,
        inputs_json -> Nullable<Jsonb>,
        pr_prior_human_push -> Nullable<Tautology>,
        waiting_micros -> NonNegativeBigint,
        running_micros -> NonNegativeBigint,
        held_micros -> NonNegativeBigint,
        state_since -> Timestamptz,
        released_at -> Nullable<Timestamptz>,
        ci_schedule_name -> Nullable<NonEmptyText>,
        ci_schedule_cron -> Nullable<NonEmptyText>,
        annotations_version -> NonNegativeBigint,
        head_tree -> Nullable<GitTree>,
        vouched_by_person -> Nullable<Tautology>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::BatchKind;
    use super::sql_types::CapacityUnitId;
    use super::sql_types::DaysOfWeekMask;
    use super::sql_types::MinuteOfDay;
    use super::sql_types::IanaTimeZone;
    use super::sql_types::ScheduleDurationSeconds;
    use super::sql_types::MutationShardCount;
    use super::sql_types::MutationShardIndex;

    schedules (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        kind -> BatchKind,
        capacity_unit -> CapacityUnitId,
        days_of_week -> DaysOfWeekMask,
        start_minute_of_day -> MinuteOfDay,
        time_zone -> IanaTimeZone,
        duration_seconds -> ScheduleDurationSeconds,
        enabled -> Bool,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        shard_count -> Nullable<MutationShardCount>,
        next_shard -> Nullable<MutationShardIndex>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::SentinelActionKind;
    use super::sql_types::SentinelActionStatus;
    use super::sql_types::NonEmptyText;
    use super::sql_types::SentinelRepo;
    use super::sql_types::PositiveBigint;
    use super::sql_types::InboxGrade;

    sentinel_actions (id) {
        id -> Int8,
        fingerprint -> SentinelFingerprint,
        kind -> SentinelActionKind,
        status -> SentinelActionStatus,
        reason -> Nullable<NonEmptyText>,
        issue_repo -> Nullable<SentinelRepo>,
        issue_number -> Nullable<PositiveBigint>,
        issue_url -> Nullable<NonEmptyText>,
        payload_json -> Nullable<Jsonb>,
        error_message -> Nullable<NonEmptyText>,
        created_at -> Timestamptz,
        completed_at -> Nullable<Timestamptz>,
        explained_at -> Nullable<Timestamptz>,
        target_repo -> Nullable<SentinelRepo>,
        grade -> Nullable<InboxGrade>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonEmptyText;
    use super::sql_types::SentinelChangeStatus;

    sentinel_changes (id) {
        id -> Int8,
        key -> NonEmptyText,
        proposal_json -> Jsonb,
        status -> SentinelChangeStatus,
        suggested_at -> Timestamptz,
        decided_at -> Nullable<Timestamptz>,
        reverted_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonEmptyText;

    sentinel_control (only_row) {
        only_row -> Bool,
        paused_at -> Nullable<Timestamptz>,
        pause_reason -> Nullable<NonEmptyText>,
        swept_at -> Nullable<Timestamptz>,
        slow_swept_at -> Nullable<Timestamptz>,
        scorecard_json -> Nullable<Jsonb>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::PositiveInteger;

    sentinel_daily_sightings (fingerprint, day) {
        fingerprint -> SentinelFingerprint,
        day -> Date,
        sightings -> PositiveInteger,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SentinelFingerprint;

    sentinel_explanations (fingerprint) {
        fingerprint -> SentinelFingerprint,
        explanation_json -> Jsonb,
        explained_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::SentinelProbeName;
    use super::sql_types::SentinelProbeKind;
    use super::sql_types::SentinelSubject;
    use super::sql_types::SentinelSeverity;
    use super::sql_types::SentinelTitle;
    use super::sql_types::SentinelFindingState;
    use super::sql_types::SentinelRepo;
    use super::sql_types::PositiveBigint;
    use super::sql_types::NonEmptyText;
    use super::sql_types::NonNegativeInteger;

    sentinel_findings (fingerprint) {
        fingerprint -> SentinelFingerprint,
        probe -> SentinelProbeName,
        kind -> SentinelProbeKind,
        subject -> SentinelSubject,
        severity -> SentinelSeverity,
        title -> SentinelTitle,
        state -> SentinelFindingState,
        issue_repo -> Nullable<SentinelRepo>,
        issue_number -> Nullable<PositiveBigint>,
        issue_url -> Nullable<NonEmptyText>,
        issue_created_at -> Nullable<Timestamptz>,
        issue_updated_at -> Nullable<Timestamptz>,
        hold_reason -> Nullable<NonEmptyText>,
        mute_reason -> Nullable<NonEmptyText>,
        runbook -> Nullable<NonEmptyText>,
        evidence_json -> Jsonb,
        first_seen -> Timestamptz,
        last_seen -> Timestamptz,
        absent_sweeps -> NonNegativeInteger,
        quiet_notified_at -> Nullable<Timestamptz>,
        updated_at -> Timestamptz,
        snoozed_until -> Nullable<Timestamptz>,
        active_since -> Timestamptz,
        stopped -> Bool,
        came_back_at -> Array<Nullable<Timestamptz>>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::SentinelOutcome;

    sentinel_outcomes (id) {
        id -> Int8,
        fingerprint -> SentinelFingerprint,
        outcome -> SentinelOutcome,
        happened_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SentinelFingerprint;
    use super::sql_types::SentinelSeverity;
    use super::sql_types::SentinelTitle;

    sentinel_sightings (id) {
        id -> Int8,
        fingerprint -> SentinelFingerprint,
        seen_at -> Timestamptz,
        severity -> SentinelSeverity,
        title -> SentinelTitle,
        evidence_json -> Jsonb,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::DataSourceFeedType;
    use super::sql_types::ProjectProbeKind;
    use super::sql_types::SignalQueryText;
    use super::sql_types::PositiveInteger;

    signal_queries (id) {
        id -> Int8,
        public_id -> Uuidv7,
        token_id -> Int8,
        project_id -> Int8,
        feed_id -> Int8,
        feed_type -> DataSourceFeedType,
        kind -> ProjectProbeKind,
        query -> SignalQueryText,
        window_start -> Timestamptz,
        window_end -> Timestamptz,
        step_seconds -> Nullable<PositiveInteger>,
        asked_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::BatchKind;
    use super::sql_types::CapacityUnitId;
    use super::sql_types::SlotStatus;
    use super::sql_types::MutationShardIndex;
    use super::sql_types::MutationShardCount;

    slots (id) {
        id -> Int8,
        public_id -> Uuidv7,
        schedule_id -> Nullable<Int8>,
        schedule_date -> Nullable<Date>,
        project_id -> Int8,
        kind -> BatchKind,
        capacity_unit -> CapacityUnitId,
        starts_at -> Timestamptz,
        ends_at -> Timestamptz,
        status -> SlotStatus,
        run_id -> Nullable<Int8>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        shard_index -> Nullable<MutationShardIndex>,
        shard_count -> Nullable<MutationShardCount>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::CheckSource;
    use super::sql_types::NonEmptyText;

    source_checks (source) {
        source -> CheckSource,
        checked_at -> Nullable<Timestamptz>,
        failing_since -> Nullable<Timestamptz>,
        error -> Nullable<NonEmptyText>,
        report_json -> Nullable<Jsonb>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::SuggestionState;

    suggestion_events (id) {
        id -> Int8,
        suggestion_id -> Int8,
        state -> SuggestionState,
        at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::InsightTitle;
    use super::sql_types::AnalystProse;
    use super::sql_types::SuggestionLevel;
    use super::sql_types::LoopText;

    suggestion_options (suggestion_id, position) {
        suggestion_id -> Int8,
        position -> NonNegativeSmallint,
        title -> InsightTitle,
        summary -> AnalystProse,
        impact -> AnalystProse,
        scope -> AnalystProse,
        risk -> AnalystProse,
        risk_level -> SuggestionLevel,
        brief -> LoopText,
        impact_level -> Nullable<SuggestionLevel>,
        scope_level -> Nullable<SuggestionLevel>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::ContextUrl;
    use super::sql_types::LoopName;
    use super::sql_types::AnalystProse;
    use super::sql_types::PageMeasure;

    suggestion_pages (id) {
        id -> Int8,
        suggestion_id -> Int8,
        position -> NonNegativeSmallint,
        screen_id -> Int8,
        url -> ContextUrl,
        label -> LoopName,
        is_competitor -> Bool,
        note -> AnalystProse,
        finding_json -> Nullable<Jsonb>,
        measure -> Nullable<PageMeasure>,
        cited_value -> Nullable<Float8>,
        observed_value -> Nullable<Float8>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::AnalystProse;

    suggestion_runs (suggestion_id, position) {
        suggestion_id -> Int8,
        position -> NonNegativeSmallint,
        note -> AnalystProse,
        run_id -> Int8,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::AnalystProse;
    use super::sql_types::Uuidv7;
    use super::sql_types::ProjectProbeKind;
    use super::sql_types::SignalQueryText;
    use super::sql_types::EvidenceMeasure;
    use super::sql_types::AnalystSeries;
    use super::sql_types::MetricGoal;

    suggestion_signals (suggestion_id, position) {
        suggestion_id -> Int8,
        position -> NonNegativeSmallint,
        note -> AnalystProse,
        result_id -> Uuidv7,
        kind -> ProjectProbeKind,
        query -> SignalQueryText,
        window_start -> Timestamptz,
        window_end -> Timestamptz,
        measure -> EvidenceMeasure,
        series -> Nullable<AnalystSeries>,
        cited_value -> Float8,
        observed_value -> Float8,
        points_json -> Jsonb,
        goal -> Nullable<MetricGoal>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::InsightTitle;
    use super::sql_types::AnalystProse;
    use super::sql_types::SuggestionLevel;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::SuggestionState;
    use super::sql_types::PositiveInteger;
    use super::sql_types::GithubIssueUrl;
    use super::sql_types::SuggestionOutcome;

    suggestions (id) {
        id -> Int8,
        public_id -> Uuidv7,
        loop_id -> Int8,
        project_id -> Int8,
        analysis_id -> Int8,
        title -> InsightTitle,
        problem -> AnalystProse,
        impact -> SuggestionLevel,
        recommended_position -> NonNegativeSmallint,
        state -> SuggestionState,
        handoff_until -> Nullable<Timestamptz>,
        chosen_position -> Nullable<NonNegativeSmallint>,
        issue_number -> Nullable<PositiveInteger>,
        issue_url -> Nullable<GithubIssueUrl>,
        pull_request_number -> Nullable<PositiveInteger>,
        dismiss_reason -> Nullable<AnalystProse>,
        outcome -> Nullable<SuggestionOutcome>,
        outcome_note -> Nullable<AnalystProse>,
        created_at -> Timestamptz,
        state_changed_at -> Timestamptz,
        chosen_version_id -> Nullable<Int8>,
        comparison_json -> Jsonb,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::TargetName;
    use super::sql_types::JobKind;
    use super::sql_types::NonEmptyText;
    use super::sql_types::PositiveInteger;

    targets (id) {
        id -> Int8,
        public_id -> Uuidv7,
        project_id -> Int8,
        name -> TargetName,
        kind -> JobKind,
        image -> Nullable<NonEmptyText>,
        cpu_millicores -> PositiveInteger,
        memory_mib -> PositiveInteger,
        default_duration_seconds -> PositiveInteger,
        enabled -> Bool,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::Uuidv7;
    use super::sql_types::NonNegativeSmallint;
    use super::sql_types::DesignViewport;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::WebpImage;

    tour_screens (id) {
        id -> Int8,
        public_id -> Uuidv7,
        analysis_id -> Int8,
        page -> NonNegativeSmallint,
        viewport -> DesignViewport,
        width -> PositiveSmallint,
        height -> PositiveSmallint,
        image -> WebpImage,
        captured_at -> Timestamptz,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::CiWorkerName;
    use super::sql_types::Tautology;
    use super::sql_types::Sha256;
    use super::sql_types::WorkerStatus;
    use super::sql_types::WorkerOs;
    use super::sql_types::WorkerArch;
    use super::sql_types::PositiveInteger;
    use super::sql_types::NonNegativeBigint;
    use super::sql_types::PositiveSmallint;
    use super::sql_types::JobName;
    use super::sql_types::WorkerGateKind;
    use super::sql_types::NonNegativeInteger;
    use super::sql_types::WorkerCodeRule;
    use super::sql_types::WorkerOwnerBudget;
    use super::sql_types::WorkerBuild;

    workers (id) {
        id -> Int8,
        name -> CiWorkerName,
        paired_from_token_id -> Int8,
        token_consumed -> Tautology,
        token_sha256 -> Nullable<Sha256>,
        status -> WorkerStatus,
        os -> WorkerOs,
        arch -> WorkerArch,
        cpu_cores -> PositiveInteger,
        memory_mib -> PositiveInteger,
        disk_free_mib -> NonNegativeBigint,
        cap_nix -> Bool,
        cap_nix_eval_jobs -> Bool,
        cap_podman -> Bool,
        cap_docker -> Bool,
        labels -> Array<Nullable<Text>>,
        max_concurrency -> PositiveSmallint,
        paused -> Bool,
        accepting_work -> Bool,
        created_at -> Timestamptz,
        last_heartbeat_at -> Timestamptz,
        revoked_at -> Nullable<Timestamptz>,
        cap_fuzz -> Nullable<Bool>,
        blocked_ci_slots -> Nullable<PositiveSmallint>,
        blocked_ci_slots_by -> Nullable<JobName>,
        last_ci_lease_promoted -> Nullable<Tautology>,
        last_batch_lease_promoted -> Nullable<Tautology>,
        fallback -> Nullable<Tautology>,
        batch_max_cpu_millicores -> Nullable<PositiveInteger>,
        batch_max_memory_mib -> Nullable<PositiveInteger>,
        last_eval_lease_promoted -> Nullable<Tautology>,
        last_cached_lease_promoted -> Nullable<Tautology>,
        gate_kind -> Nullable<WorkerGateKind>,
        gate_reason -> Nullable<Text>,
        gated_since -> Nullable<Timestamptz>,
        disk_gate_alerted_at -> Nullable<Timestamptz>,
        headroom_cores_free_millicores -> Nullable<NonNegativeInteger>,
        headroom_memory_available_mib -> Nullable<NonNegativeInteger>,
        headroom_root_disk_free_mib -> Nullable<NonNegativeBigint>,
        headroom_nix_store_disk_free_mib -> Nullable<NonNegativeBigint>,
        headroom_owner_active -> Nullable<Bool>,
        headroom_reported_at -> Nullable<Timestamptz>,
        budget_leasing_enabled -> Nullable<Tautology>,
        supports_budget_leasing -> Nullable<Tautology>,
        budget_cores_millicores -> Nullable<PositiveInteger>,
        budget_memory_mib -> Nullable<PositiveInteger>,
        budget_max_jobs -> Nullable<PositiveSmallint>,
        budget_memory_floor_mib -> Nullable<PositiveInteger>,
        budget_reserved_job_id -> Nullable<Int8>,
        budget_reserved_skips -> Nullable<PositiveSmallint>,
        code_rule -> WorkerCodeRule,
        code_projects -> Nullable<Array<Nullable<Text>>>,
        owner_budget -> Nullable<WorkerOwnerBudget>,
        build -> Nullable<WorkerBuild>,
        build_since -> Nullable<Timestamptz>,
        budget_limit_cores_millicores -> Nullable<PositiveInteger>,
        budget_limit_memory_mib -> Nullable<PositiveInteger>,
        nix_daemon_memory_limit_mib -> Nullable<PositiveInteger>,
        nix_daemon_memory_room_mib -> Nullable<PositiveInteger>,
    }
}

diesel::joinable!(admin_log_answers -> admin_logs (admin_log_id));
diesel::joinable!(admin_logs -> admin_sessions (admin_session_id));
diesel::joinable!(admin_passkey_challenges -> admin_users (admin_user_id));
diesel::joinable!(admin_user_auth_attempts -> admin_users (admin_user_id));
diesel::joinable!(admin_user_passkeys -> admin_users (admin_user_id));
diesel::joinable!(admin_user_passwords -> admin_users (admin_user_id));
diesel::joinable!(admin_user_recovery_codes -> admin_user_auth_attempts (used_by_attempt_id));
diesel::joinable!(admin_user_recovery_codes -> admin_user_totps (admin_user_totp_id));
diesel::joinable!(admin_user_totp_enrolments -> admin_users (admin_user_id));
diesel::joinable!(admin_user_totps -> admin_user_totp_enrolments (enrolment_id));
diesel::joinable!(admin_user_totps -> admin_users (admin_user_id));
diesel::joinable!(analyses -> analysts (analyst_id));
diesel::joinable!(analyses -> projects (project_id));
diesel::joinable!(analyses -> sentinel_findings (finding_fingerprint));
diesel::joinable!(analysis_context_files -> analyses (analysis_id));
diesel::joinable!(analysis_rejections -> analyses (analysis_id));
diesel::joinable!(analyst_insight_database_evidence -> analyst_insights (insight_id));
diesel::joinable!(analyst_insight_evidence -> data_source_feeds (feed_id));
diesel::joinable!(before_merge_checks -> projects (project_id));
diesel::joinable!(before_merge_pull_requests -> projects (project_id));
diesel::joinable!(ci_schedule_firings -> projects (project_id));
diesel::joinable!(ci_schedule_firings -> runs (run_id));
diesel::joinable!(ci_schedules -> projects (project_id));
diesel::joinable!(commit_pushes -> projects (project_id));
diesel::joinable!(cron_runs -> crons (key));
diesel::joinable!(crons -> admin_users (changed_by_admin_user_id));
diesel::joinable!(data_source_feeds -> data_sources (data_source_id));
diesel::joinable!(design_comments -> design_pages (suggestion_id));
diesel::joinable!(design_pages -> suggestions (suggestion_id));
diesel::joinable!(design_screens -> design_pages (suggestion_id));
diesel::joinable!(design_versions -> design_pages (suggestion_id));
diesel::joinable!(fix_events -> admin_users (admin_user_id));
diesel::joinable!(fix_events -> fix_watches (watch_id));
diesel::joinable!(fix_readings -> fix_watches (watch_id));
diesel::joinable!(fix_watches -> admin_users (admin_user_id));
diesel::joinable!(fix_watches -> insights (insight_id));
diesel::joinable!(fix_watches -> sentinel_findings (finding_fingerprint));
diesel::joinable!(fix_watches -> suggestions (suggestion_id));
diesel::joinable!(github_pr_human_pushes -> projects (project_id));
diesel::joinable!(github_ref_heads -> projects (project_id));
diesel::joinable!(github_run_refs -> runs (run_id));
diesel::joinable!(github_webhook_deliveries -> jobs (job_id));
diesel::joinable!(github_webhook_deliveries -> projects (project_id));
diesel::joinable!(inbox_deeds -> admin_users (admin_user_id));
diesel::joinable!(inbox_deeds -> insights (insight_id));
diesel::joinable!(inbox_deeds -> sentinel_findings (finding_fingerprint));
diesel::joinable!(inbox_deeds -> suggestions (suggestion_id));
diesel::joinable!(inbox_regrades -> admin_users (admin_user_id));
diesel::joinable!(inbox_regrades -> insights (insight_id));
diesel::joinable!(inbox_regrades -> sentinel_findings (finding_fingerprint));
diesel::joinable!(inbox_regrades -> suggestions (suggestion_id));
diesel::joinable!(insights -> projects (project_id));
diesel::joinable!(integration_read_outcomes -> integration_reads (read_id));
diesel::joinable!(integration_reads -> fix_watches (fix_watch_id));
diesel::joinable!(issue_pull_requests -> projects (project_id));
diesel::joinable!(job_artifact_payloads -> job_artifacts (artifact_id));
diesel::joinable!(job_artifacts -> jobs (job_id));
diesel::joinable!(job_attempt_outcomes -> jobs (job_id));
diesel::joinable!(job_attempt_resources -> jobs (job_id));
diesel::joinable!(job_attempt_resources -> projects (project_id));
diesel::joinable!(job_attempt_resources -> workers (worker_id));
diesel::joinable!(job_daemon_leases -> jobs (job_id));
diesel::joinable!(job_daemon_leases -> projects (project_id));
diesel::joinable!(job_failed_tests -> jobs (job_id));
diesel::joinable!(job_log_chunks -> jobs (job_id));
diesel::joinable!(job_log_reads -> jobs (job_id));
diesel::joinable!(job_log_reads -> mcp_tokens (token_id));
diesel::joinable!(job_retries -> jobs (job_id));
diesel::joinable!(job_retries -> workers (worker_id));
diesel::joinable!(job_test_reports -> jobs (job_id));
diesel::joinable!(job_worker_gate_releases -> jobs (job_id));
diesel::joinable!(job_worker_gate_releases -> workers (worker_id));
diesel::joinable!(jobs -> targets (target_id));
diesel::joinable!(loops -> projects (project_id));
diesel::joinable!(mcp_observability_actions -> admin_logs (admin_log_id));
diesel::joinable!(mcp_observability_actions -> mcp_tokens (token_id));
diesel::joinable!(mcp_run_actions -> admin_logs (admin_log_id));
diesel::joinable!(mcp_run_actions -> mcp_tokens (token_id));
diesel::joinable!(mcp_run_actions -> runs (run_id));
diesel::joinable!(mcp_schedule_actions -> admin_logs (admin_log_id));
diesel::joinable!(mcp_schedule_actions -> mcp_tokens (token_id));
diesel::joinable!(mcp_tokens -> projects (project_id));
diesel::joinable!(mutation_survivors -> jobs (job_id));
diesel::joinable!(mutation_survivors -> targets (target_id));
diesel::joinable!(nix_cache_access -> nix_cache_nars (nar_id));
diesel::joinable!(nix_cache_job_paths -> jobs (job_id));
diesel::joinable!(nix_cache_job_paths -> nix_caches (cache_id));
diesel::joinable!(nix_cache_machine_paths -> nix_cache_machines (machine_id));
diesel::joinable!(nix_cache_machine_paths -> nix_cache_nars (nar_id));
diesel::joinable!(nix_cache_machine_paths -> nix_caches (cache_id));
diesel::joinable!(nix_cache_narinfos -> nix_cache_nars (nar_id));
diesel::joinable!(nix_cache_narinfos -> nix_caches (cache_id));
diesel::joinable!(nix_cache_pins -> jobs (job_id));
diesel::joinable!(nix_cache_uploads -> jobs (job_id));
diesel::joinable!(nix_cache_uploads -> nix_cache_nars (nar_id));
diesel::joinable!(nix_cache_uploads -> nix_caches (cache_id));
diesel::joinable!(nix_cache_upstream_paths -> nix_cache_narinfos (narinfo_id));
diesel::joinable!(probe_proposals -> project_probes (probe_id));
diesel::joinable!(project_analysis_opt_ins -> project_observability (project_id));
diesel::joinable!(project_context_items -> projects (project_id));
diesel::joinable!(project_notification_channels -> projects (project_id));
diesel::joinable!(project_observability -> projects (project_id));
diesel::joinable!(project_probes -> projects (project_id));
diesel::joinable!(project_pull_request_syncs -> projects (project_id));
diesel::joinable!(project_pull_requests -> projects (project_id));
diesel::joinable!(project_secrets -> projects (project_id));
diesel::joinable!(run_annotations -> jobs (job_id));
diesel::joinable!(run_machine_minutes_checks -> runs (run_id));
diesel::joinable!(runs -> projects (project_id));
diesel::joinable!(schedules -> projects (project_id));
diesel::joinable!(sentinel_actions -> sentinel_findings (fingerprint));
diesel::joinable!(sentinel_daily_sightings -> sentinel_findings (fingerprint));
diesel::joinable!(sentinel_explanations -> sentinel_findings (fingerprint));
diesel::joinable!(sentinel_outcomes -> sentinel_findings (fingerprint));
diesel::joinable!(sentinel_sightings -> sentinel_findings (fingerprint));
diesel::joinable!(slots -> projects (project_id));
diesel::joinable!(slots -> runs (run_id));
diesel::joinable!(suggestion_events -> suggestions (suggestion_id));
diesel::joinable!(suggestion_pages -> suggestions (suggestion_id));
diesel::joinable!(suggestion_pages -> tour_screens (screen_id));
diesel::joinable!(suggestion_runs -> runs (run_id));
diesel::joinable!(suggestion_runs -> suggestions (suggestion_id));
diesel::joinable!(suggestion_signals -> suggestions (suggestion_id));
diesel::joinable!(targets -> projects (project_id));
diesel::joinable!(tour_screens -> analyses (analysis_id));
