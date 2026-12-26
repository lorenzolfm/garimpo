macro_rules! pair_not_equal {
    ($a:path, $b:path) => {
        impl diesel::query_source::TableNotEqual<$b> for $a {}
        impl diesel::query_source::TableNotEqual<$a> for $b {}
    };
}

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
pub mod ci_projects;
pub mod ci_runs;
pub mod ci_schedules;
pub mod ci_workers;
pub mod cron_runs;
pub mod crons;
pub mod data_sources;
pub mod delivery;
pub mod designs;
pub mod failures;
pub mod fixes;
pub mod fuzz;
pub mod github_webhook_deliveries;
pub mod inbox;
pub mod insights;
pub mod integration_reads;
pub mod job_log_reads;
pub mod job_resources;
pub mod key_checks;
pub mod loops;
pub mod machine_minutes;
pub mod mcp_actions;
pub mod mcp_read;
pub mod mcp_tokens;
pub mod metrics;
pub mod nix_cache;
pub mod nix_cache_machines;
pub mod notifications;
pub mod observability;
pub mod outbox;
pub mod performance;
pub mod placement;
pub mod projects;
pub mod pull_requests;
pub mod retries;
mod reuse;
pub mod reviews;
pub mod runs;
pub mod schedules;
pub mod sentinel;
pub mod sentinel_learning;
pub mod signal_queries;
pub mod source_checks;
pub mod suggestions;
pub mod tours;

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

pub(crate) mod sql_functions {
    diesel::define_sql_function! {
        #[sql_name = "starts_with"]
        fn artifact_path_starts_with(
            path: crate::schema::sql_types::ArtifactRelativePath,
            prefix: diesel::sql_types::Text,
        ) -> diesel::sql_types::Bool;
    }

    diesel::define_sql_function! {
        fn job_step_policy(
            kind: crate::schema::sql_types::JobKind,
            spec_json: diesel::sql_types::Jsonb,
        ) -> diesel::sql_types::Jsonb;
    }

    diesel::define_sql_function! {
        fn ready_successor(
            candidate: diesel::sql_types::BigInt,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::BigInt>;
    }

    diesel::define_sql_function! {
        fn int4(
            value: diesel::sql_types::Nullable<crate::schema::sql_types::PositiveSmallint>,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::Integer>;
    }

    diesel::define_sql_function! {
        fn active_concurrency_group_jobs(
            project_id: diesel::sql_types::BigInt,
            group_name: diesel::sql_types::Text,
        ) -> diesel::sql_types::Integer;
    }

    diesel::define_sql_function! {
        fn active_concurrency_group_runs(
            project_id: diesel::sql_types::BigInt,
            group_name: diesel::sql_types::Text,
            run_id: diesel::sql_types::BigInt,
        ) -> diesel::sql_types::Integer;
    }

    diesel::define_sql_function! {
        fn ready_concurrency_successor(
            candidate: diesel::sql_types::BigInt,
            at_time: diesel::sql_types::Timestamptz,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::BigInt>;
    }

    diesel::define_sql_function! {
        fn worker_rooted_nix_runs(
            target_worker: diesel::sql_types::BigInt,
        ) -> diesel::sql_types::Integer;
    }

    diesel::define_sql_function! {
        fn worker_accepts_commit(
            rule: crate::schema::sql_types::WorkerCodeRule,
            named: diesel::sql_types::Nullable<
                diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            >,
            run_project_id: diesel::sql_types::BigInt,
            run_head_sha: crate::schema::sql_types::GitCommit,
        ) -> diesel::sql_types::Bool;
    }

    diesel::define_sql_function! {
        fn slot_worker_name(
            target_run_id: diesel::sql_types::BigInt,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::Text>;
    }

    diesel::define_sql_function! {
        fn job_queued_at(
            run_id: diesel::sql_types::BigInt,
            dependencies: diesel::sql_types::Array<
                diesel::sql_types::Nullable<diesel::sql_types::Text>,
            >,
            policy: diesel::sql_types::Jsonb,
            attempts: crate::schema::sql_types::NonNegativeSmallint,
            check_id: diesel::sql_types::Nullable<crate::schema::sql_types::PositiveBigint>,
            created: diesel::sql_types::Timestamptz,
            updated: diesel::sql_types::Timestamptz,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>;
    }

    diesel::define_sql_function! {
        fn job_secret_names(
            kind: crate::schema::sql_types::JobKind,
            spec_json: diesel::sql_types::Jsonb,
        ) -> diesel::sql_types::Array<diesel::sql_types::Text>;
    }

    diesel::define_sql_function! {
        fn run_may_receive_secrets(
            project_id: diesel::sql_types::BigInt,
            event: crate::schema::sql_types::RunTriggerEvent,
            ref_name: crate::schema::sql_types::GitRefName,
            names: diesel::sql_types::Array<diesel::sql_types::Text>,
        ) -> diesel::sql_types::Bool;
    }

    diesel::define_sql_function! {
        #[sql_name = "octet_length"]
        fn annotation_octet_length(
            data: crate::schema::sql_types::AnnotationMarkdown,
        ) -> diesel::sql_types::Integer;
    }

    diesel::define_sql_function! {
        #[sql_name = "octet_length"]
        fn chunk_octet_length(
            data: crate::schema::sql_types::JobLogChunkData,
        ) -> diesel::sql_types::Integer;
    }

    diesel::define_sql_function! {
        #[aggregate]
        #[sql_name = "max"]
        fn max_non_negative_bigint(
            value: crate::schema::sql_types::NonNegativeBigint,
        ) -> diesel::sql_types::Nullable<crate::schema::sql_types::NonNegativeBigint>;
    }

    diesel::define_sql_function! {
        fn utc_day(at: diesel::sql_types::Timestamptz) -> diesel::sql_types::Date;
    }

    diesel::define_sql_function! {
        fn run_failure_cause(
            target_run_id: diesel::sql_types::BigInt,
            target_state: crate::schema::sql_types::RunState,
        ) -> diesel::sql_types::Nullable<crate::schema::sql_types::JobFailureCause>;
    }

    pub(crate) type RunCause =
        run_failure_cause<crate::schema::runs::id, crate::schema::runs::state>;

    pub(crate) fn run_cause() -> RunCause {
        run_failure_cause(crate::schema::runs::id, crate::schema::runs::state)
    }

    diesel::define_sql_function! {
        #[sql_name = "concat"]
        fn branch_ref(
            prefix: diesel::sql_types::Text,
            branch: crate::schema::sql_types::NonEmptyText,
        ) -> crate::schema::sql_types::GitRefName;
    }

    diesel::define_sql_function! {
        #[aggregate]
        #[sql_name = "min"]
        fn min_non_negative_bigint(
            value: crate::schema::sql_types::NonNegativeBigint,
        ) -> diesel::sql_types::Nullable<crate::schema::sql_types::NonNegativeBigint>;
    }

    diesel::define_sql_function! {
        #[aggregate]
        #[sql_name = "min"]
        fn min_non_negative_integer(
            value: crate::schema::sql_types::NonNegativeInteger,
        ) -> diesel::sql_types::Nullable<crate::schema::sql_types::NonNegativeInteger>;
    }

    diesel::define_sql_function! {
        #[aggregate]
        #[sql_name = "sum"]
        fn sum_non_negative_bigint(
            value: crate::schema::sql_types::NonNegativeBigint,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::Numeric>;
    }

    diesel::define_sql_function! {
        #[sql_name = "concat_ws"]
        fn concat_github_repo_full_name(
            separator: diesel::sql_types::Text,
            owner: crate::schema::sql_types::GithubLogin,
            repo: crate::schema::sql_types::GithubRepoName,
        ) -> diesel::sql_types::Text;
    }

    diesel::define_sql_function! {
        #[sql_name = "concat"]
        fn branch_ref_name(
            prefix: diesel::sql_types::Text,
            branch: crate::schema::sql_types::NonEmptyText,
        ) -> crate::schema::sql_types::GitRefName;
    }

    diesel::define_sql_function! {
        #[sql_name = "jsonb_extract_path_text"]
        fn jsonb_extract_path_text(
            target: diesel::sql_types::Jsonb,
            path: diesel::sql_types::Text,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::Text>;
    }

    diesel::define_sql_function! {
        #[sql_name = "greatest"]
        fn greatest_with_optional_timestamp(
            left: diesel::sql_types::Timestamptz,
            right: diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>,
        ) -> diesel::sql_types::Timestamptz;
    }

    diesel::define_sql_function! {
        #[sql_name = "cardinality"]
        fn text_array_cardinality(
            array: diesel::sql_types::Nullable<
                diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Text>>,
            >,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::Integer>;
    }

    diesel::define_sql_function! {
        #[sql_name = "coalesce"]
        fn coalesce_integer(
            value: diesel::sql_types::Nullable<diesel::sql_types::Integer>,
            fallback: diesel::sql_types::Integer,
        ) -> diesel::sql_types::Integer;
    }

    diesel::define_sql_function! {
        #[sql_name = "int4"]
        fn smallint_to_integer(
            value: diesel::sql_types::SmallInt,
        ) -> diesel::sql_types::Integer;
    }

    diesel::define_sql_function! {
        #[sql_name = "greatest"]
        fn greatest_timestamptz(
            left: diesel::sql_types::Timestamptz,
            right: diesel::sql_types::Timestamptz,
        ) -> diesel::sql_types::Timestamptz;
    }

    diesel::define_sql_function! {
        #[sql_name = "starts_with"]
        fn insight_fingerprint_starts_with(
            fingerprint: diesel::sql_types::Nullable<
                crate::schema::sql_types::InsightFingerprint,
            >,
            prefix: diesel::sql_types::Text,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::Bool>;
    }

    diesel::define_sql_function! {
        #[sql_name = "is_valid_iana_time_zone"]
        fn is_valid_iana_time_zone(
            tz: diesel::sql_types::Text,
        ) -> diesel::sql_types::Bool;
    }

    diesel::define_sql_function! {
        #[sql_name = "local_date_in_time_zone"]
        fn local_date_in_time_zone(
            at: diesel::sql_types::Timestamptz,
            time_zone: crate::schema::sql_types::IanaTimeZone,
        ) -> diesel::sql_types::Date;
    }

    diesel::define_sql_function! {
        #[sql_name = "local_timestamp_in_time_zone"]
        fn local_timestamp_in_time_zone(
            at: diesel::sql_types::Timestamptz,
            time_zone: crate::schema::sql_types::IanaTimeZone,
        ) -> diesel::sql_types::Timestamp;
    }

    diesel::define_sql_function! {
        #[sql_name = "schedule_starts_for_dates"]
        fn schedule_starts_for_dates(
            dates: diesel::sql_types::Array<diesel::sql_types::Date>,
            start_minute: crate::schema::sql_types::MinuteOfDay,
            time_zone: crate::schema::sql_types::IanaTimeZone,
        ) -> diesel::sql_types::Array<diesel::sql_types::Timestamptz>;
    }

    diesel::define_sql_function! {
        #[sql_name = "recent_schedule_shards"]
        fn recent_schedule_shards(
            target_schedule_id: diesel::sql_types::BigInt,
            target_shard_count: diesel::sql_types::Nullable<
                crate::schema::sql_types::MutationShardCount,
            >,
        ) -> diesel::sql_types::Array<diesel::sql_types::SmallInt>;
    }

    diesel::define_sql_function! {
        #[sql_name = "expected_job_sizes_batch"]
        fn expected_job_sizes_batch(
            target_project_ids: diesel::sql_types::Array<diesel::sql_types::BigInt>,
            target_job_names: diesel::sql_types::Array<crate::schema::sql_types::JobName>,
            target_required_arches: diesel::sql_types::Array<crate::schema::sql_types::WorkerArch>,
            cutoff: diesel::sql_types::Timestamptz,
            window_limit: diesel::sql_types::Integer,
        ) -> diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Integer>>;
    }

    diesel::define_sql_function! {
        fn expected_job_duration_ms(
            target_project_id: diesel::sql_types::BigInt,
            target_job_name: crate::schema::sql_types::JobName,
            target_required_arch: crate::schema::sql_types::WorkerArch,
            target_from_cache: diesel::sql_types::Bool,
            cutoff: diesel::sql_types::Timestamptz,
            window_limit: diesel::sql_types::Integer,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::BigInt>;
    }

    diesel::define_sql_function! {
        fn average_job_duration_ms(
            target_kinds: diesel::sql_types::Array<crate::schema::sql_types::JobKind>,
            target_from_cache: diesel::sql_types::Nullable<diesel::sql_types::Bool>,
            cutoff: diesel::sql_types::Timestamptz,
            window_limit: diesel::sql_types::Integer,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::BigInt>;
    }

    diesel::define_sql_function! {
        #[sql_name = "coalesce"]
        fn coalesce_optional_bigint(
            value: diesel::sql_types::Nullable<diesel::sql_types::BigInt>,
            fallback: diesel::sql_types::Nullable<diesel::sql_types::BigInt>,
        ) -> diesel::sql_types::Nullable<diesel::sql_types::BigInt>;
    }

    diesel::define_sql_function! {
        #[sql_name = "record_job_offers"]
        fn record_job_offers(
            job_ids: diesel::sql_types::Array<diesel::sql_types::BigInt>,
            worker_ids: diesel::sql_types::Array<diesel::sql_types::BigInt>,
            offered_at: diesel::sql_types::Timestamptz,
        ) -> diesel::sql_types::Integer;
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
