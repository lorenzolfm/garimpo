ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/garimpo\.(admin\.v1\.AdminService|'
      || 'v1\.(SchedulesService|ObservabilityService|DataSourcesService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );

DROP TABLE analyst_insight_evidence;
DROP TABLE analyst_insights;
DROP TABLE probe_proposals;
DROP TABLE analysis_rejections;

DROP TRIGGER mcp_tokens_analysis_immutable ON mcp_tokens;
DROP FUNCTION mcp_tokens_analysis_immutable();
DROP INDEX mcp_tokens_by_analysis;
DROP INDEX mcp_tokens_one_active_per_analysis;

ALTER TABLE mcp_tokens
  DROP CONSTRAINT mcp_tokens_analysis_has_project,
  DROP CONSTRAINT mcp_tokens_analysis_fkey,
  DROP COLUMN analysis_id;

DROP TABLE analyses;
DROP FUNCTION analyses_transitions();
DROP TABLE project_analysis_opt_ins;
DROP TABLE analysts;

DROP DOMAIN analyst_series;
DROP DOMAIN analyst_prose;
DROP DOMAIN analysis_model;
DROP DOMAIN analysis_harness;
DROP DOMAIN analyst_name;
DROP TYPE evidence_measure;
DROP TYPE analysis_rejection;
DROP TYPE analysis_item;
DROP TYPE analysis_failure;
DROP TYPE analysis_state;
DROP TYPE analysis_trigger;
DROP TYPE analysis_kind;
