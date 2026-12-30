macro_rules! pair_not_equal {
    ($a:path, $b:path) => {
        impl diesel::query_source::TableNotEqual<$b> for $a {}
        impl diesel::query_source::TableNotEqual<$a> for $b {}
    };
}

pair_not_equal!(crate::schema::admin_sessions::table, crate::schema::admin_user_passwords::table);
pair_not_equal!(crate::schema::admin_sessions::table, crate::schema::admin_users::table);
pair_not_equal!(crate::schema::admin_user_permissions::table, crate::schema::admin_users::table);
pair_not_equal!(crate::schema::admin_users::table, crate::schema::admin_user_passwords::table);
pair_not_equal!(crate::schema::analyses::table, crate::schema::design_versions::table);
pair_not_equal!(crate::schema::analyses::table, crate::schema::loops::table);
pair_not_equal!(crate::schema::analyses::table, crate::schema::project_analysis_opt_ins::table);
pair_not_equal!(crate::schema::analyses::table, crate::schema::project_observability::table);
pair_not_equal!(crate::schema::analyses::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::analyses::table, crate::schema::sentinel_findings::table);
pair_not_equal!(
    crate::schema::analyst_insight_database_evidence::table,
    crate::schema::analyst_insights::table
);
pair_not_equal!(
    crate::schema::analyst_insight_evidence::table,
    crate::schema::analyst_insights::table
);
pair_not_equal!(
    crate::schema::analyst_insight_evidence::table,
    crate::schema::data_source_feeds::table
);
pair_not_equal!(crate::schema::analyst_insights::table, crate::schema::analyses::table);
pair_not_equal!(crate::schema::analyst_insights::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::ci_schedule_firings::table, crate::schema::ci_schedules::table);
pair_not_equal!(crate::schema::ci_schedule_firings::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::ci_schedule_firings::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::ci_schedules::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::commit_pushes::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::commit_pushes::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::crons::table, crate::schema::admin_users::table);
pair_not_equal!(crate::schema::data_source_feeds::table, crate::schema::data_sources::table);
pair_not_equal!(crate::schema::design_comments::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::design_screens::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::design_versions::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::github_ref_heads::table, crate::schema::github_run_refs::table);
pair_not_equal!(crate::schema::github_ref_heads::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::github_run_refs::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::insights::table, crate::schema::projects::table);
pair_not_equal!(
    crate::schema::integration_reads::table,
    crate::schema::integration_read_outcomes::table
);
pair_not_equal!(crate::schema::job_artifacts::table, crate::schema::job_artifact_payloads::table);
pair_not_equal!(crate::schema::job_artifacts::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_artifacts::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::job_artifacts::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::job_attempt_outcomes::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_attempt_outcomes::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::job_attempt_resources::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_daemon_leases::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_daemon_leases::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::job_failed_tests::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_failed_tests::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::job_log_chunks::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_retries::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_retries::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::job_retries::table, crate::schema::workers::table);
pair_not_equal!(crate::schema::job_worker_gate_releases::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::job_worker_gate_releases::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::job_worker_gate_releases::table, crate::schema::workers::table);
pair_not_equal!(crate::schema::jobs::table, crate::schema::mutation_survivors::table);
pair_not_equal!(crate::schema::jobs::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::jobs::table, crate::schema::run_annotations::table);
pair_not_equal!(crate::schema::jobs::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::jobs::table, crate::schema::targets::table);
pair_not_equal!(crate::schema::loops::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::mcp_run_actions::table, crate::schema::mcp_tokens::table);
pair_not_equal!(crate::schema::mcp_tokens::table, crate::schema::projects::table);
pair_not_equal!(
    crate::schema::nix_cache_machine_paths::table,
    crate::schema::nix_cache_machines::table
);
pair_not_equal!(
    crate::schema::nix_cache_machine_paths::table,
    crate::schema::nix_cache_nars::table
);
pair_not_equal!(crate::schema::nix_cache_machine_paths::table, crate::schema::nix_caches::table);
pair_not_equal!(crate::schema::nix_cache_machines::table, crate::schema::nix_cache_nars::table);
pair_not_equal!(crate::schema::nix_cache_machines::table, crate::schema::nix_caches::table);
pair_not_equal!(crate::schema::nix_cache_narinfos::table, crate::schema::nix_cache_nars::table);
pair_not_equal!(crate::schema::nix_cache_narinfos::table, crate::schema::nix_caches::table);
pair_not_equal!(
    crate::schema::nix_cache_upstream_paths::table,
    crate::schema::nix_cache_narinfos::table
);
pair_not_equal!(
    crate::schema::nix_cache_upstream_paths::table,
    crate::schema::nix_cache_nars::table
);
pair_not_equal!(crate::schema::nix_cache_upstream_paths::table, crate::schema::nix_caches::table);
pair_not_equal!(crate::schema::nix_caches::table, crate::schema::nix_cache_nars::table);
pair_not_equal!(crate::schema::probe_proposals::table, crate::schema::analyses::table);
pair_not_equal!(
    crate::schema::project_analysis_opt_ins::table,
    crate::schema::project_observability::table
);
pair_not_equal!(crate::schema::project_analysis_opt_ins::table, crate::schema::projects::table);
pair_not_equal!(
    crate::schema::project_notification_channels::table,
    crate::schema::projects::table
);
pair_not_equal!(
    crate::schema::project_observability::table,
    crate::schema::data_source_feeds::table
);
pair_not_equal!(crate::schema::project_observability::table, crate::schema::data_sources::table);
pair_not_equal!(crate::schema::project_observability::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::project_probes::table, crate::schema::data_source_feeds::table);
pair_not_equal!(crate::schema::project_probes::table, crate::schema::data_sources::table);
pair_not_equal!(crate::schema::project_probes::table, crate::schema::project_observability::table);
pair_not_equal!(crate::schema::project_probes::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::projects::table, crate::schema::data_source_feeds::table);
pair_not_equal!(crate::schema::projects::table, crate::schema::data_sources::table);
pair_not_equal!(crate::schema::projects::table, crate::schema::project_pull_request_syncs::table);
pair_not_equal!(crate::schema::projects::table, crate::schema::targets::table);
pair_not_equal!(crate::schema::runs::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::runs::table, crate::schema::schedules::table);
pair_not_equal!(crate::schema::runs::table, crate::schema::targets::table);
pair_not_equal!(crate::schema::schedules::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::sentinel_findings::table, crate::schema::sentinel_actions::table);
pair_not_equal!(crate::schema::signal_queries::table, crate::schema::data_source_feeds::table);
pair_not_equal!(crate::schema::slots::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::slots::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::slots::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::slots::table, crate::schema::schedules::table);
pair_not_equal!(crate::schema::suggestion_pages::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::suggestion_runs::table, crate::schema::runs::table);
pair_not_equal!(crate::schema::suggestions::table, crate::schema::loops::table);
pair_not_equal!(crate::schema::suggestions::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::tour_screens::table, crate::schema::suggestion_pages::table);
pair_not_equal!(crate::schema::tour_screens::table, crate::schema::suggestions::table);
pair_not_equal!(crate::schema::workers::table, crate::schema::jobs::table);
pair_not_equal!(crate::schema::workers::table, crate::schema::runs::table);

diesel::joinable!(
    crate::schema::admin_user_permissions -> crate::schema::admin_users (admin_user_id)
);

diesel::joinable!(crate::schema::jobs -> crate::schema::runs (run_id));

diesel::joinable!(crate::schema::project_analysis_opt_ins -> crate::schema::projects (project_id));

diesel::joinable!(crate::schema::project_probes -> crate::schema::data_source_feeds (feed_id));

diesel::joinable!(crate::schema::signal_queries -> crate::schema::data_source_feeds (feed_id));

diesel::allow_columns_to_appear_in_same_group_by_clause!(
    crate::schema::projects::slug,
    crate::schema::jobs::name,
    crate::schema::jobs::state,
);

diesel::allow_columns_to_appear_in_same_group_by_clause!(
    crate::schema::projects::slug,
    crate::schema::runs::state,
);
