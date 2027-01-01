DELETE FROM cron_runs WHERE key IN ('sentinel-sweep', 'enqueue-analyses', 'track-suggestions');

ALTER TABLE crons DISABLE TRIGGER crons_kept;
DELETE FROM crons WHERE key IN ('sentinel-sweep', 'enqueue-analyses', 'track-suggestions');
ALTER TABLE crons ENABLE TRIGGER crons_kept;

DROP INDEX outbox_live_action_delivery;

DROP TABLE integration_read_outcomes, integration_reads, signal_queries,
  job_log_reads, mcp_observability_actions;

DROP TRIGGER mcp_tokens_analysis_immutable ON mcp_tokens;
DROP TRIGGER mcp_tokens_project_immutable ON mcp_tokens;

DELETE FROM mcp_tokens WHERE scope = 'analyst';

ALTER TABLE mcp_tokens
  DROP CONSTRAINT mcp_tokens_analysis_fkey,
  DROP CONSTRAINT mcp_tokens_project_id_fkey,
  DROP CONSTRAINT mcp_tokens_id_project_unique,
  DROP CONSTRAINT mcp_tokens_analysis_has_project,
  DROP CONSTRAINT mcp_tokens_analyst_has_one_project,
  DROP CONSTRAINT mcp_tokens_analyst_ttl_short,
  DROP COLUMN analysis_id,
  DROP COLUMN project_id;

ALTER TABLE mcp_tokens ADD CONSTRAINT mcp_tokens_supported_scope CHECK (scope IN ('read', 'write'));

DELETE FROM source_checks WHERE source = 'sentinel';
ALTER TABLE source_checks
  DROP CONSTRAINT source_checks_report_of_a_sweep,
  DROP CONSTRAINT source_checks_report_object,
  DROP COLUMN report_json,
  ADD CONSTRAINT source_checks_insights_only CHECK (source = 'insights');

DELETE FROM fix_events WHERE watch_id IN (SELECT id FROM fix_watches WHERE insight_id IS NULL);
DELETE FROM fix_readings WHERE watch_id IN (SELECT id FROM fix_watches WHERE insight_id IS NULL);
DELETE FROM fix_watches WHERE insight_id IS NULL;
DELETE FROM inbox_deeds WHERE insight_id IS NULL;
DELETE FROM inbox_regrades WHERE insight_id IS NULL;

DROP TRIGGER fix_watches_plan_immutable ON fix_watches;

ALTER TABLE fix_watches
  DROP CONSTRAINT fix_watches_finding_fingerprint_fkey,
  DROP CONSTRAINT fix_watches_suggestion_id_fkey,
  DROP CONSTRAINT fix_watches_one_item,
  DROP COLUMN finding_fingerprint,
  DROP COLUMN suggestion_id,
  ALTER COLUMN insight_id SET NOT NULL;

DROP INDEX fix_watches_by_insight;
CREATE INDEX fix_watches_by_insight ON fix_watches (insight_id, id DESC);

ALTER TABLE inbox_deeds
  DROP CONSTRAINT inbox_deeds_finding_fingerprint_fkey,
  DROP CONSTRAINT inbox_deeds_suggestion_id_fkey,
  DROP CONSTRAINT inbox_deeds_one_item,
  DROP COLUMN finding_fingerprint,
  DROP COLUMN suggestion_id,
  ALTER COLUMN insight_id SET NOT NULL;

ALTER TABLE inbox_regrades
  DROP CONSTRAINT inbox_regrades_finding_fingerprint_fkey,
  DROP CONSTRAINT inbox_regrades_suggestion_id_fkey,
  DROP CONSTRAINT inbox_regrades_one_item,
  DROP COLUMN finding_fingerprint,
  DROP COLUMN suggestion_id,
  ALTER COLUMN insight_id SET NOT NULL;

DROP INDEX inbox_regrades_by_insight;
CREATE INDEX inbox_regrades_by_insight ON inbox_regrades (insight_id, id DESC);

CREATE TRIGGER fix_watches_plan_immutable BEFORE UPDATE ON fix_watches
  FOR EACH ROW
  WHEN (
    OLD.plan_json IS DISTINCT FROM NEW.plan_json
    OR OLD.solution IS DISTINCT FROM NEW.solution
    OR OLD.started_at IS DISTINCT FROM NEW.started_at
    OR OLD.insight_id IS DISTINCT FROM NEW.insight_id
  )
  EXECUTE FUNCTION fix_watches_plan_immutable();

DROP FUNCTION list_findings_never_analyzed_for_projects(
  BIGINT[], ci_slug[], TIMESTAMPTZ[], positive_integer
);

DROP TABLE
  design_comments, design_pages, design_screens, design_versions,
  suggestion_events, suggestion_options, suggestion_pages, suggestion_runs, suggestion_signals,
  suggestions, loops, tour_screens, project_context_items,
  analysis_context_files, analysis_rejections, analyses, analysts,
  analyst_insight_database_evidence, analyst_insight_evidence, analyst_insight_options,
  analyst_insights, probe_proposals, project_analysis_opt_ins,
  sentinel_actions, sentinel_changes, sentinel_control, sentinel_daily_sightings,
  sentinel_explanations, sentinel_findings, sentinel_outcomes, sentinel_sightings,
  project_probes, project_observability, data_source_feeds, data_sources;

DROP FUNCTION valid_observability_service_names(TEXT[]);
DROP FUNCTION project_observability_immutable_identity();
DROP FUNCTION project_probes_immutable_identity();
DROP FUNCTION check_project_probes_limit();
DROP FUNCTION check_mcp_observability_action();
DROP FUNCTION data_sources_immutable_identity();
DROP FUNCTION check_data_sources_limit();
DROP FUNCTION data_source_feeds_immutable_identity();
DROP FUNCTION mcp_tokens_project_immutable();
DROP FUNCTION signal_queries_immutable();
DROP FUNCTION analyses_transitions();
DROP FUNCTION mcp_tokens_analysis_immutable();
DROP FUNCTION analyses_loop_immutable();
DROP FUNCTION suggestions_transitions();
DROP FUNCTION analyses_design_immutable();
DROP FUNCTION suggestions_pick_a_design();
DROP FUNCTION integration_reads_immutable();
DROP FUNCTION sentinel_outcome_of(sentinel_finding_state);
DROP FUNCTION sentinel_findings_outcome();
DROP FUNCTION sentinel_sightings_count_day();
DROP FUNCTION sentinel_findings_active_since();
DROP FUNCTION probe_proposals_transitions();
DROP FUNCTION analyst_insights_transitions();
DROP FUNCTION analyses_without_tour();

DROP TYPE due_project_finding;

DROP TYPE sentinel_probe_kind;
DROP TYPE sentinel_severity;
DROP TYPE sentinel_finding_state;
DROP TYPE sentinel_action_kind;
DROP TYPE sentinel_action_status;
DROP TYPE project_probe_kind;
DROP TYPE probe_threshold_comparator;
DROP TYPE project_probe_severity;
DROP TYPE mcp_observability_tool;
DROP TYPE data_source_kind;
DROP TYPE data_source_feed_type;
DROP TYPE data_source_check_outcome;
DROP TYPE data_source_token_access;
DROP TYPE analysis_kind;
DROP TYPE analysis_trigger;
DROP TYPE analysis_state;
DROP TYPE analysis_failure;
DROP TYPE analysis_item;
DROP TYPE analysis_rejection;
DROP TYPE evidence_measure;
DROP TYPE loop_cadence;
DROP TYPE context_kind;
DROP TYPE suggestion_state;
DROP TYPE suggestion_level;
DROP TYPE suggestion_outcome;
DROP TYPE design_viewport;
DROP TYPE page_measure;
DROP TYPE integration_kind;
DROP TYPE integration_read_outcome;
DROP TYPE sentinel_outcome;
DROP TYPE sentinel_change_status;
DROP TYPE insight_dismissal;
DROP TYPE better_direction;
DROP TYPE analyst_insight_outcome;
DROP TYPE metric_goal;
DROP TYPE context_file_status;

DROP DOMAIN sentinel_fingerprint;
DROP DOMAIN sentinel_probe_name;
DROP DOMAIN sentinel_subject;
DROP DOMAIN sentinel_title;
DROP DOMAIN sentinel_repo;
DROP DOMAIN kubernetes_namespace;
DROP DOMAIN observability_service_name;
DROP DOMAIN observability_loki_selector;
DROP DOMAIN observability_probe_query;
DROP DOMAIN observability_window_seconds;
DROP DOMAIN data_source_name;
DROP DOMAIN data_source_base_url;
DROP DOMAIN data_source_feed_uid;
DROP DOMAIN data_source_feed_name;
DROP DOMAIN signal_query_text;
DROP DOMAIN analyst_name;
DROP DOMAIN analysis_harness;
DROP DOMAIN analysis_model;
DROP DOMAIN analyst_prose;
DROP DOMAIN analyst_series;
DROP DOMAIN loop_name;
DROP DOMAIN loop_text;
DROP DOMAIN context_url;
DROP DOMAIN github_issue_url;
DROP DOMAIN design_code;
DROP DOMAIN webp_image;
DROP DOMAIN loop_template;
DROP DOMAIN integration_request;
DROP DOMAIN database_column_name;
DROP DOMAIN context_file_path;
