mod cron;
mod dispatch_inputs;
mod error;
mod schema;
mod validate;
mod webhook;

pub use crate::cron::CRON_EXPRESSION_MAX_LEN;
pub use crate::cron::CRON_MIN_INTERVAL_MINUTES;
pub use crate::cron::CronExpression;
pub use crate::cron::CronParseError;
pub use crate::dispatch_inputs::DISPATCH_INPUT_DESCRIPTION_MAX_LEN;
pub use crate::dispatch_inputs::DISPATCH_INPUT_ENV_PREFIX;
pub use crate::dispatch_inputs::DISPATCH_INPUT_NAME_MAX_LEN;
pub use crate::dispatch_inputs::DISPATCH_INPUT_OPTIONS_MAX;
pub use crate::dispatch_inputs::DISPATCH_INPUTS_MAX;
pub use crate::dispatch_inputs::DISPATCH_INPUTS_PAYLOAD_BYTES_MAX;
pub use crate::dispatch_inputs::DispatchInputError;
pub use crate::dispatch_inputs::DispatchInputKind;
pub use crate::dispatch_inputs::DispatchInputSpec;
pub use crate::dispatch_inputs::DispatchInputSpecs;
pub use crate::dispatch_inputs::DispatchInputType;
pub use crate::dispatch_inputs::RawDispatchInput;
pub use crate::dispatch_inputs::dispatch_input_env_key;
pub use crate::dispatch_inputs::is_reserved_env_key;
pub use crate::dispatch_inputs::is_valid_dispatch_input_name;
pub use crate::dispatch_inputs::parse_ci_toml_dispatch_inputs;
pub use crate::dispatch_inputs::resolve_dispatch_inputs;
pub use crate::dispatch_inputs::validate_dispatch_inputs;
pub use crate::dispatch_inputs::validate_raw_dispatch_input_values;
pub use crate::dispatch_inputs::validate_serialized_payload_bounds;
pub use crate::error::ParseError;
pub use crate::error::ValidationError;
pub use crate::schema::CommentCommandKind;
pub use crate::schema::CommentTriggerConfig;
pub use crate::schema::FuzzTarget;
pub use crate::schema::MachineMinutesConfig;
pub use crate::schema::MutationDiffConfig;
pub use crate::schema::MutationTarget;
pub use crate::schema::MutationTool;
pub use crate::schema::MutationTriageConfig;
pub use crate::schema::OverrunPolicy;
pub use crate::schema::ParsedCommentCommand;
pub use crate::schema::ProjectConfig;
pub use crate::schema::ProjectMetadata;
pub use crate::schema::TriggerPolicy;
pub use crate::schema::TriggerSchedule;
pub use crate::validate::BRANCH_MAX_LEN;
pub use crate::validate::CI_SLOT_WEIGHT_MAX;
pub use crate::validate::CONFIG_BYTES_MAX;
pub use crate::validate::CONTAINER_PATH_MAX_LEN;
pub use crate::validate::CPU_MILLICORES_MAX;
pub use crate::validate::CPU_MILLICORES_MIN;
pub use crate::validate::DESCRIPTION_MAX_LEN;
pub use crate::validate::DURATION_SECONDS_MAX;
pub use crate::validate::DURATION_SECONDS_MIN;
pub use crate::validate::IMAGE_MAX_LEN;
pub use crate::validate::LABEL_MAX_CHARS;
pub use crate::validate::MACHINE_MINUTES_ACCEPT_LABEL_DEFAULT;
pub use crate::validate::MACHINE_MINUTES_MAX_INCREASE_DEFAULT;
pub use crate::validate::MACHINE_MINUTES_MAX_INCREASE_MAX;
pub use crate::validate::MACHINE_MINUTES_MAX_INCREASE_MIN;
pub use crate::validate::MAX_LEN_MAX;
pub use crate::validate::MAX_LEN_MIN;
pub use crate::validate::MEMORY_MIB_MAX;
pub use crate::validate::MEMORY_MIB_MIN;
pub use crate::validate::MUTATION_DIFF_TIMEOUT_SECONDS_DEFAULT;
pub use crate::validate::MUTATION_DIFF_TIMEOUT_SECONDS_MAX;
pub use crate::validate::MUTATION_DIFF_TIMEOUT_SECONDS_MIN;
pub use crate::validate::NIX_FLAKE_ATTR_MAX_LEN;
pub use crate::validate::PACKAGE_NAME_MAX_LEN;
pub use crate::validate::PRIORITY_PATH_PREFIX_MAX_LEN;
pub use crate::validate::PRIORITY_PATH_PREFIXES_MAX;
pub use crate::validate::REPO_URL_MAX_LEN;
pub use crate::validate::SCOPE_ARG_MAX_LEN;
pub use crate::validate::SCOPE_ARGS_MAX;
pub use crate::validate::SLUG_MAX_LEN;
pub use crate::validate::TARGET_NAME_MAX_LEN;
pub use crate::validate::TARGETS_MAX;
pub use crate::validate::TIMEOUT_SECONDS_MAX;
pub use crate::validate::TIMEOUT_SECONDS_MIN;
pub use crate::validate::TRIGGER_BRANCHES_MAX;
pub use crate::validate::TRIGGER_COMMENT_ALLOWED_STEPS_MAX;
pub use crate::validate::TRIGGER_COMMENT_PREFIX_DEFAULT;
pub use crate::validate::TRIGGER_COMMENT_PREFIX_MAX_LEN;
pub use crate::validate::TRIGGER_COMMENT_PREFIXES_MAX;
pub use crate::validate::TRIGGER_COMMENT_STEP_MAX_LEN;
pub use crate::validate::TRIGGER_SCHEDULE_NAME_MAX_LEN;
pub use crate::validate::TRIGGER_SCHEDULE_TIME_ZONE_DEFAULT;
pub use crate::validate::TRIGGER_SCHEDULE_TIME_ZONE_MAX_LEN;
pub use crate::validate::TRIGGER_SCHEDULES_MAX;
pub use crate::validate::is_forbidden_mutation_scope_arg;
pub use crate::validate::normalize_priority_path_prefix;
pub use crate::webhook::COMMENT_COMMAND_LINE_MAX_LEN;
pub use crate::webhook::CheckRerunEvent;
pub use crate::webhook::CheckRerunTarget;
pub use crate::webhook::DELIVERY_DEDUP_CAPACITY_MAX;
pub use crate::webhook::DeliveryDedupError;
pub use crate::webhook::DeliveryDeduplicator;
pub use crate::webhook::DeliveryId;
pub use crate::webhook::DeliveryIdError;
pub use crate::webhook::DeliveryStatus;
pub use crate::webhook::GITHUB_SENDER_LOGIN_MAX_LEN;
pub use crate::webhook::IgnoreReason;
pub use crate::webhook::IssueCommentEvent;
pub use crate::webhook::ParsedWebhookEvent;
pub use crate::webhook::PullRequestAction;
pub use crate::webhook::PullRequestEvent;
pub use crate::webhook::PullRequestPriorityReset;
pub use crate::webhook::PushEvent;
pub use crate::webhook::PushRefKind;
pub use crate::webhook::RUN_COMMENT;
pub use crate::webhook::RunComment;
pub use crate::webhook::SignatureCheck;
pub use crate::webhook::SkipReason;
pub use crate::webhook::TriggerDecision;
pub use crate::webhook::TriggerReason;
pub use crate::webhook::TrustCheck;
pub use crate::webhook::WEBHOOK_DELIVERY_ID_MAX_LEN;
pub use crate::webhook::WEBHOOK_EVENT_NAME_MAX_LEN;
pub use crate::webhook::WEBHOOK_PAYLOAD_BYTES_MAX;
pub use crate::webhook::WebhookEvent;
pub use crate::webhook::WebhookParseError;
pub use crate::webhook::evaluate_trigger;
pub use crate::webhook::evaluate_webhook_trust;
pub use crate::webhook::github_event_may_start_ci;
pub use crate::webhook::glob_matches;
pub use crate::webhook::normalize_repo_url;
pub use crate::webhook::parse_github_webhook;
pub use crate::webhook::parse_pull_request_priority_reset;
pub use crate::webhook::parse_run_comment;
pub use crate::webhook::verify_github_signature;

pub fn parse(input: &str) -> Result<crate::schema::ProjectConfig, crate::error::ParseError> {
    if input.len() > crate::validate::CONFIG_BYTES_MAX {
        return Err(crate::error::ParseError::single(
            crate::error::ValidationError::ConfigTooLarge {
                bytes: input.len(),
                max: crate::validate::CONFIG_BYTES_MAX,
            },
        ));
    }
    let raw: crate::schema::RawProjectConfig = match toml::from_str(input) {
        Ok(raw) => raw,
        Err(error) => {
            return Err(crate::error::ParseError::single(crate::error::ValidationError::Syntax {
                message: error.to_string(),
            }));
        },
    };
    let result = crate::validate::validate(raw);
    match &result {
        Ok(config) => {
            assert!(
                !config.fuzz_targets().is_empty()
                    || !config.mutation_targets().is_empty()
                    || !config.triggers().schedules().is_empty()
            );
        },
        Err(errors) => {
            assert_ne!(errors.len(), 0);
        },
    }
    result
}

pub fn parse_project_override(
    input: &str,
) -> Result<Option<crate::schema::ProjectConfig>, crate::error::ParseError> {
    if input.len() <= crate::validate::CONFIG_BYTES_MAX
        && toml::from_str::<toml::Table>(input).is_ok_and(|table| {
            table.keys().all(|key| matches!(key.as_str(), "nix" | "steps" | "inputs"))
        })
    {
        return Ok(None);
    }
    parse(input).map(Some)
}
