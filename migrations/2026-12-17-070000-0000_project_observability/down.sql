DROP INDEX mcp_observability_actions_by_token;
DROP TRIGGER mcp_observability_actions_kept_truncate ON mcp_observability_actions;
DROP TRIGGER mcp_observability_actions_kept ON mcp_observability_actions;
DROP TRIGGER mcp_observability_action_valid ON mcp_observability_actions;
DROP FUNCTION check_mcp_observability_action();
DROP TABLE mcp_observability_actions;

ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ '^/garimpo\.(admin\.v1\.AdminService|v1\.SchedulesService)/[A-Z][A-Za-z0-9]{0,63}$'
  );

DROP INDEX project_probes_active;
DROP TRIGGER project_probes_per_project_limit ON project_probes;
DROP FUNCTION check_project_probes_limit();
DROP TRIGGER project_probes_immutable_identity ON project_probes;
DROP FUNCTION project_probes_immutable_identity();
DROP TABLE project_probes;
DROP TRIGGER project_observability_immutable_identity ON project_observability;
DROP FUNCTION project_observability_immutable_identity();
DROP TABLE project_observability;
DROP FUNCTION valid_observability_service_names(TEXT[]);
DROP DOMAIN observability_window_seconds;
DROP DOMAIN observability_probe_query;
DROP DOMAIN observability_loki_selector;
DROP DOMAIN observability_service_name;
DROP DOMAIN kubernetes_namespace;

ALTER TABLE sentinel_findings DROP CONSTRAINT sentinel_test_evidence;

DELETE FROM sentinel_findings WHERE kind = 'traces';

ALTER TYPE sentinel_probe_kind RENAME TO sentinel_probe_kind_with_traces;

CREATE TYPE sentinel_probe_kind AS ENUM (
  'metric',
  'logs',
  'alert',
  'crash',
  'mutants',
  'failures'
);

ALTER TABLE sentinel_findings
  ALTER COLUMN kind TYPE sentinel_probe_kind USING kind::text::sentinel_probe_kind;

DROP TYPE sentinel_probe_kind_with_traces;

ALTER TABLE sentinel_findings
  ADD CONSTRAINT sentinel_test_evidence CHECK (
    CASE WHEN kind::text IN ('crash', 'mutants', 'failures') THEN
      (evidence_json ->> 'kind' = 'test'
       AND evidence_json #>> '{signal,type}' = kind::text
       AND jsonb_typeof(evidence_json #> '{repo,owner}') = 'string'
       AND jsonb_typeof(evidence_json #> '{repo,name}') = 'string'
       AND (issue_repo IS NULL OR lower(issue_repo) = lower(
         (evidence_json #>> '{repo,owner}') || '/' || (evidence_json #>> '{repo,name}')
       ))) IS TRUE
    ELSE evidence_json ->> 'kind' IS DISTINCT FROM 'test'
    END
  );

DROP TYPE mcp_observability_tool;
DROP TYPE project_probe_severity;
DROP TYPE probe_threshold_comparator;
DROP TYPE observability_datasource_uid;
DROP TYPE project_probe_kind;
