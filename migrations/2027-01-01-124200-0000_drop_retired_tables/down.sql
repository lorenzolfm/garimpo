DO $$
BEGIN
  RAISE NOTICE 'Rollback restores the structure only. Deleted data cannot be recovered.';
END
$$;

CREATE TYPE sentinel_probe_kind AS ENUM (
  'metric',
  'logs',
  'alert',
  'crash',
  'mutants',
  'failures',
  'traces',
  'flaky',
  'digest'
);

CREATE TYPE sentinel_severity AS ENUM (
  'info',
  'warning',
  'critical'
);

CREATE TYPE sentinel_finding_state AS ENUM (
  'held',
  'open',
  'quiet',
  'closed_completed',
  'closed_not_planned',
  'muted'
);

CREATE TYPE sentinel_action_kind AS ENUM (
  'open',
  'comment',
  'reopen',
  'quiet',
  'keep',
  'hold',
  'file_issue',
  'mute',
  'snooze',
  'unmute'
);

CREATE TYPE sentinel_action_status AS ENUM (
  'recorded',
  'enqueued',
  'succeeded',
  'failed',
  'suggested',
  'withdrawn'
);

CREATE DOMAIN sentinel_fingerprint AS TEXT
  CONSTRAINT sentinel_fingerprint_format CHECK (
    VALUE ~ '^[0-9a-f]{16}$'
  );

CREATE DOMAIN sentinel_probe_name AS TEXT
  CONSTRAINT sentinel_probe_name_format CHECK (
    VALUE ~ '^[a-z][a-z0-9-]{0,63}$'
  );

CREATE DOMAIN sentinel_subject AS non_empty_text
  CONSTRAINT sentinel_subject_bounds CHECK (
    char_length(VALUE) <= 128
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE DOMAIN sentinel_title AS non_empty_text
  CONSTRAINT sentinel_title_bounds CHECK (
    char_length(VALUE) <= 120
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE DOMAIN sentinel_repo AS non_empty_text
  CONSTRAINT sentinel_repo_format CHECK (
    VALUE ~ '^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?/[A-Za-z0-9._-]{1,100}$'
    AND split_part(VALUE, '/', 2) NOT IN ('.', '..')
  );

CREATE TABLE sentinel_findings (
  fingerprint sentinel_fingerprint PRIMARY KEY,
  probe sentinel_probe_name NOT NULL,
  kind sentinel_probe_kind NOT NULL,
  subject sentinel_subject NOT NULL,
  severity sentinel_severity NOT NULL,
  title sentinel_title NOT NULL,
  state sentinel_finding_state NOT NULL,
  issue_repo sentinel_repo,
  issue_number positive_bigint,
  issue_url non_empty_text,
  issue_created_at TIMESTAMPTZ,
  issue_updated_at TIMESTAMPTZ,
  hold_reason non_empty_text,
  mute_reason non_empty_text,
  runbook non_empty_text,
  evidence_json JSONB NOT NULL,
  first_seen TIMESTAMPTZ NOT NULL,
  last_seen TIMESTAMPTZ NOT NULL,
  absent_sweeps non_negative_integer NOT NULL,
  quiet_notified_at TIMESTAMPTZ,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT sentinel_findings_issue_consistent CHECK (
    (issue_repo IS NULL) = (issue_number IS NULL)
    AND (issue_repo IS NULL) = (issue_url IS NULL)
    AND (issue_repo IS NULL) = (issue_created_at IS NULL)
    AND (issue_repo IS NULL) = (issue_updated_at IS NULL)
  ),
  CONSTRAINT sentinel_findings_state_machine CHECK (
    CASE state
      WHEN 'held' THEN
        issue_repo IS NULL
        AND mute_reason IS NULL
        AND quiet_notified_at IS NULL
      WHEN 'open' THEN
        issue_repo IS NOT NULL
        AND hold_reason IS NULL
        AND mute_reason IS NULL
        AND quiet_notified_at IS NULL
      WHEN 'quiet' THEN
        issue_repo IS NOT NULL
        AND hold_reason IS NULL
        AND mute_reason IS NULL
        AND quiet_notified_at IS NOT NULL
      WHEN 'closed_completed' THEN
        issue_repo IS NOT NULL
        AND mute_reason IS NULL
      WHEN 'closed_not_planned' THEN
        issue_repo IS NOT NULL
        AND hold_reason IS NULL
        AND mute_reason IS NULL
      WHEN 'muted' THEN
        hold_reason IS NULL
        AND mute_reason IS NOT NULL
      ELSE FALSE
    END
  ),
  CONSTRAINT sentinel_findings_timestamps_ordered CHECK (
    isfinite(first_seen)
    AND isfinite(last_seen)
    AND isfinite(updated_at)
    AND last_seen >= first_seen
    AND (quiet_notified_at IS NULL OR isfinite(quiet_notified_at))
    AND (issue_created_at IS NULL OR isfinite(issue_created_at))
    AND (issue_updated_at IS NULL OR isfinite(issue_updated_at))
  ),
  CONSTRAINT sentinel_findings_evidence_object CHECK (
    jsonb_typeof(evidence_json) = 'object'
  )
);

CREATE INDEX sentinel_findings_by_last_seen
  ON sentinel_findings (last_seen DESC, fingerprint ASC);

CREATE INDEX sentinel_findings_by_state_severity
  ON sentinel_findings (state, severity DESC, last_seen DESC, fingerprint ASC);

CREATE UNIQUE INDEX sentinel_findings_by_issue
  ON sentinel_findings (issue_repo, issue_number)
  WHERE issue_repo IS NOT NULL;

CREATE TABLE sentinel_sightings (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  fingerprint sentinel_fingerprint NOT NULL
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  seen_at TIMESTAMPTZ NOT NULL,
  severity sentinel_severity NOT NULL,
  title sentinel_title NOT NULL,
  evidence_json JSONB NOT NULL,
  CONSTRAINT sentinel_sightings_seen_at_finite CHECK (isfinite(seen_at)),
  CONSTRAINT sentinel_sightings_evidence_object CHECK (
    jsonb_typeof(evidence_json) = 'object'
  )
);

CREATE INDEX sentinel_sightings_by_fingerprint_seen
  ON sentinel_sightings (fingerprint, seen_at DESC, id DESC);

CREATE TABLE sentinel_actions (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  fingerprint sentinel_fingerprint NOT NULL
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  kind sentinel_action_kind NOT NULL,
  status sentinel_action_status NOT NULL,
  reason non_empty_text,
  issue_repo sentinel_repo,
  issue_number positive_bigint,
  issue_url non_empty_text,
  payload_json JSONB,
  error_message non_empty_text,
  created_at TIMESTAMPTZ NOT NULL,
  completed_at TIMESTAMPTZ,
  CONSTRAINT sentinel_actions_issue_consistent CHECK (
    (issue_repo IS NULL) = (issue_number IS NULL)
    AND (issue_repo IS NULL) = (issue_url IS NULL)
  ),
  CONSTRAINT sentinel_actions_timestamps CHECK (
    isfinite(created_at)
    AND (completed_at IS NULL OR (isfinite(completed_at) AND completed_at >= created_at))
  ),
  CONSTRAINT sentinel_actions_payload_object CHECK (
    payload_json IS NULL OR jsonb_typeof(payload_json) = 'object'
  ),
  CONSTRAINT sentinel_actions_hold_has_reason CHECK (
    kind <> 'hold' OR reason IS NOT NULL
  ),
  CONSTRAINT sentinel_actions_mute_has_reason CHECK (
    kind <> 'mute' OR reason IS NOT NULL
  )
);

CREATE INDEX sentinel_actions_by_fingerprint_created
  ON sentinel_actions (fingerprint, created_at DESC, id DESC);

CREATE INDEX sentinel_actions_by_created
  ON sentinel_actions (created_at DESC, id DESC);

CREATE UNIQUE INDEX sentinel_actions_one_enqueued_per_fingerprint
  ON sentinel_actions (fingerprint)
  WHERE status = 'enqueued';

CREATE INDEX outbox_live_action_delivery
  ON outbox (address, (jsonb_extract_path_text(payload, 'action_id')))
  WHERE dead_at IS NULL AND expired_at IS NULL
    AND jsonb_extract_path_text(payload, 'action_id') IS NOT NULL;

CREATE TYPE project_probe_kind AS ENUM (
  'metrics',
  'logs',
  'traces'
);

CREATE TYPE data_source_feed_type AS ENUM (
  'prometheus',
  'loki',
  'tempo'
);

CREATE TYPE probe_threshold_comparator AS ENUM (
  'gt',
  'gte',
  'lt',
  'lte'
);

CREATE TYPE project_probe_severity AS ENUM (
  'info',
  'warning',
  'high',
  'critical'
);

CREATE TYPE mcp_observability_tool AS ENUM (
  'set_project_observability',
  'upsert_project_probe',
  'delete_project_probe'
);

CREATE DOMAIN kubernetes_namespace AS TEXT
  CONSTRAINT kubernetes_namespace_valid CHECK (
    VALUE ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$'
  );

CREATE DOMAIN observability_service_name AS TEXT
  CONSTRAINT observability_service_name_valid CHECK (
    VALUE ~ '^[a-z0-9]([a-z0-9._-]{0,126}[a-z0-9])?$'
  );

CREATE DOMAIN observability_loki_selector AS non_empty_text
  CONSTRAINT observability_loki_selector_valid CHECK (
    octet_length(VALUE) <= 1024
    AND VALUE <> '{}'
    AND VALUE ~ '^\{.*[^[:space:]].*\}$'
    AND VALUE !~ '[\x01-\x1f\x7f]'
    AND VALUE !~ '(^[[:space:]]|[[:space:]]$)'
  );

CREATE DOMAIN observability_probe_query AS non_empty_text
  CONSTRAINT observability_probe_query_valid CHECK (
    octet_length(VALUE) <= 4096
    AND VALUE !~ '[\x01-\x08\x0b-\x1f\x7f]'
    AND VALUE !~ '(^[[:space:]]|[[:space:]]$)'
  );

CREATE DOMAIN observability_window_seconds AS INTEGER
  CONSTRAINT observability_window_seconds_range CHECK (
    VALUE BETWEEN 60 AND 86400
  );

CREATE FUNCTION valid_observability_service_names(names TEXT[])
RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(names) IS NULL
    OR (
      array_ndims(names) = 1
      AND cardinality(names) <= 32
      AND NOT EXISTS (
        SELECT 1
        FROM unnest(names) AS elem
        WHERE elem IS NULL
          OR elem !~ '^[a-z0-9]([a-z0-9._-]{0,126}[a-z0-9])?$'
      )
      AND (
        SELECT count(DISTINCT elem) FROM unnest(names) AS elem
      ) = cardinality(names)
    )
$$;

CREATE TABLE project_observability (
  project_id BIGINT PRIMARY KEY REFERENCES projects (id) ON DELETE RESTRICT,
  namespace kubernetes_namespace NOT NULL,
  service_names TEXT[] NOT NULL,
  loki_selector observability_loki_selector,
  tempo_service observability_service_name,
  enabled BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT project_observability_service_names_valid CHECK (
    valid_observability_service_names(service_names)
  ),
  CONSTRAINT project_observability_timestamps_valid CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
  )
);

CREATE FUNCTION project_observability_immutable_identity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.project_id <> OLD.project_id
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a project observability identity field is immutable'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_observability_immutable_identity';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'project observability updated_at never moves backwards'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_observability_immutable_identity';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER project_observability_immutable_identity
  BEFORE UPDATE ON project_observability
  FOR EACH ROW EXECUTE FUNCTION project_observability_immutable_identity();

CREATE TABLE project_probes (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  name sentinel_probe_name NOT NULL,
  kind project_probe_kind NOT NULL,
  feed_type data_source_feed_type
    CONSTRAINT project_probes_datasource_uid_not_null NOT NULL,
  query observability_probe_query NOT NULL,
  threshold_value DOUBLE PRECISION,
  threshold_comparator probe_threshold_comparator,
  window_seconds observability_window_seconds NOT NULL,
  severity project_probe_severity NOT NULL,
  enabled BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  feed_id BIGINT NOT NULL,
  CONSTRAINT project_probes_project_name_unique UNIQUE (project_id, name),
  CONSTRAINT project_probes_threshold_consistent CHECK (
    (threshold_value IS NULL) = (threshold_comparator IS NULL)
    AND (
      threshold_value IS NULL
      OR (
        kind IN ('metrics', 'traces')
        AND threshold_value <> 'NaN'::float8
        AND threshold_value <> 'Infinity'::float8
        AND threshold_value <> '-Infinity'::float8
      )
    )
  ),
  CONSTRAINT project_probes_timestamps_valid CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
  )
);

CREATE FUNCTION project_probes_immutable_identity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.project_id <> OLD.project_id
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a project probe identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'project_probes_immutable_identity';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a project probe updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'project_probes_immutable_identity';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER project_probes_immutable_identity
  BEFORE UPDATE ON project_probes
  FOR EACH ROW EXECUTE FUNCTION project_probes_immutable_identity();

CREATE FUNCTION check_project_probes_limit() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (
    SELECT count(*) FROM project_probes WHERE project_id = NEW.project_id
  ) >= 64 THEN
    RAISE EXCEPTION 'project reached maximum of 64 observability probes'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'project_probes_per_project_limit';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER project_probes_per_project_limit
  BEFORE INSERT ON project_probes
  FOR EACH ROW EXECUTE FUNCTION check_project_probes_limit();

CREATE INDEX project_probes_active ON project_probes (project_id, id) WHERE enabled;

CREATE TABLE mcp_observability_actions (
  admin_log_id BIGINT PRIMARY KEY REFERENCES admin_logs (id) ON DELETE RESTRICT,
  token_id BIGINT NOT NULL REFERENCES mcp_tokens (id) ON DELETE RESTRICT,
  tool mcp_observability_tool NOT NULL,
  at TIMESTAMPTZ NOT NULL,
  CONSTRAINT mcp_observability_actions_at_finite CHECK (isfinite(at))
);

CREATE FUNCTION check_mcp_observability_action() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NOT EXISTS (
    SELECT FROM admin_logs l
    JOIN admin_log_answers a ON a.admin_log_id = l.id
    JOIN mcp_tokens t ON t.id = NEW.token_id
    WHERE l.id = NEW.admin_log_id AND a.code = 0 AND l.at = NEW.at AND l.body IS NOT NULL
      AND l.admin_session_id IS NULL
      AND l.method = '/garimpo.admin.v1.AdminService/Mcp' || CASE NEW.tool
        WHEN 'set_project_observability' THEN 'SetProjectObservability'
        WHEN 'upsert_project_probe' THEN 'UpsertProjectProbe'
        WHEN 'delete_project_probe' THEN 'DeleteProjectProbe'
      END
      AND t.scope = 'write' AND t.revoked_at IS NULL AND NEW.at < t.expires_at
  ) THEN
    RAISE EXCEPTION 'MCP observability action requires a successful audited write'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_observability_action_valid';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER mcp_observability_action_valid BEFORE INSERT ON mcp_observability_actions
  FOR EACH ROW EXECUTE FUNCTION check_mcp_observability_action();

CREATE TRIGGER mcp_observability_actions_kept BEFORE UPDATE OR DELETE ON mcp_observability_actions
  FOR EACH ROW EXECUTE FUNCTION admin_logs_kept();

CREATE TRIGGER mcp_observability_actions_kept_truncate BEFORE TRUNCATE ON mcp_observability_actions
  FOR EACH STATEMENT EXECUTE FUNCTION admin_logs_kept();

CREATE INDEX mcp_observability_actions_by_token ON mcp_observability_actions (token_id, at);

CREATE TYPE data_source_kind AS ENUM (
  'grafana'
);

CREATE TYPE data_source_check_outcome AS ENUM (
  'healthy',
  'unreachable',
  'redirected',
  'not_grafana',
  'token_refused',
  'no_usable_feed'
);

CREATE TYPE data_source_token_access AS ENUM (
  'viewer',
  'elevated',
  'unknown'
);

CREATE DOMAIN data_source_name AS TEXT
  CONSTRAINT data_source_name_valid CHECK (
    VALUE ~ '^[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?$'
  );

CREATE DOMAIN data_source_base_url AS TEXT
  CONSTRAINT data_source_base_url_valid CHECK (
    octet_length(VALUE) <= 512
    AND VALUE ~ '^https?://[a-z0-9.:\[\]-]+(/[A-Za-z0-9._~-]+)*$'
  );

CREATE DOMAIN data_source_feed_uid AS TEXT
  CONSTRAINT data_source_feed_uid_valid CHECK (
    VALUE ~ '^[A-Za-z0-9_-]{1,40}$'
  );

CREATE DOMAIN data_source_feed_name AS non_empty_text
  CONSTRAINT data_source_feed_name_valid CHECK (
    octet_length(VALUE) <= 256
    AND VALUE !~ '[\x01-\x1f\x7f]'
    AND VALUE !~ '(^[[:space:]]|[[:space:]]$)'
  );

CREATE TABLE data_sources (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT data_sources_public_id_unique UNIQUE,
  name data_source_name NOT NULL CONSTRAINT data_sources_name_unique UNIQUE,
  kind data_source_kind NOT NULL,
  base_url data_source_base_url NOT NULL,
  token sealed_sensitive NOT NULL,
  token_access data_source_token_access NOT NULL,
  enabled BOOLEAN NOT NULL,
  last_checked_at TIMESTAMPTZ NOT NULL,
  last_check_outcome data_source_check_outcome NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT data_sources_token_length CHECK (
    octet_length(token::bytea) BETWEEN 31 AND 1054
  ),
  CONSTRAINT data_sources_timestamps_valid CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND isfinite(last_checked_at)
    AND updated_at >= created_at
    AND last_checked_at >= created_at
  )
);

CREATE FUNCTION data_sources_immutable_identity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.kind <> OLD.kind
     OR NEW.base_url <> OLD.base_url
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a data source identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'data_sources_immutable_identity';
  END IF;
  IF NEW.updated_at < OLD.updated_at OR NEW.last_checked_at < OLD.last_checked_at THEN
    RAISE EXCEPTION 'a data source updated_at and last_checked_at never move backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'data_sources_immutable_identity';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER data_sources_immutable_identity
  BEFORE UPDATE ON data_sources
  FOR EACH ROW EXECUTE FUNCTION data_sources_immutable_identity();

CREATE FUNCTION check_data_sources_limit() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (SELECT count(*) FROM data_sources) >= 16 THEN
    RAISE EXCEPTION 'reached the maximum of 16 data sources'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'data_sources_limit';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER data_sources_limit
  BEFORE INSERT ON data_sources
  FOR EACH ROW EXECUTE FUNCTION check_data_sources_limit();

CREATE TABLE data_source_feeds (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT data_source_feeds_public_id_unique UNIQUE,
  data_source_id BIGINT NOT NULL REFERENCES data_sources (id) ON DELETE CASCADE,
  uid data_source_feed_uid NOT NULL,
  name data_source_feed_name NOT NULL,
  feed_type data_source_feed_type NOT NULL,
  missing_since TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT data_source_feeds_source_uid_unique UNIQUE (data_source_id, uid),
  CONSTRAINT data_source_feeds_id_type_unique UNIQUE (id, feed_type),
  CONSTRAINT data_source_feeds_timestamps_valid CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
    AND (missing_since IS NULL OR (isfinite(missing_since) AND missing_since >= created_at))
  )
);

CREATE FUNCTION data_source_feeds_immutable_identity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.data_source_id <> OLD.data_source_id
     OR NEW.uid <> OLD.uid
     OR NEW.feed_type <> OLD.feed_type
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a data source feed identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'data_source_feeds_immutable_identity';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER data_source_feeds_immutable_identity
  BEFORE UPDATE ON data_source_feeds
  FOR EACH ROW EXECUTE FUNCTION data_source_feeds_immutable_identity();

ALTER TABLE project_probes
  ADD CONSTRAINT project_probes_feed_fkey FOREIGN KEY (feed_id, feed_type)
  REFERENCES data_source_feeds (id, feed_type) ON DELETE RESTRICT;

ALTER TABLE project_probes
  ADD CONSTRAINT project_probes_kind_feed_type_valid CHECK (
    (kind = 'metrics' AND feed_type = 'prometheus')
    OR (kind = 'logs' AND feed_type = 'loki')
    OR (kind = 'traces' AND feed_type IN ('tempo', 'prometheus'))
  );

CREATE INDEX project_probes_by_feed ON project_probes (feed_id);

ALTER TABLE mcp_tokens DROP CONSTRAINT mcp_tokens_supported_scope;

ALTER TABLE mcp_tokens
  ADD COLUMN project_id BIGINT REFERENCES projects (id) ON DELETE RESTRICT;

ALTER TABLE mcp_tokens
  ADD CONSTRAINT mcp_tokens_analyst_has_one_project CHECK (
    (scope::TEXT = 'analyst') = (project_id IS NOT NULL)
  );

ALTER TABLE mcp_tokens
  ADD CONSTRAINT mcp_tokens_analyst_ttl_short CHECK (
    project_id IS NULL OR expires_at <= created_at + INTERVAL '24 hours'
  );

ALTER TABLE mcp_tokens
  ADD CONSTRAINT mcp_tokens_id_project_unique UNIQUE (id, project_id);

CREATE INDEX mcp_tokens_by_project ON mcp_tokens (project_id) WHERE project_id IS NOT NULL;

CREATE FUNCTION mcp_tokens_project_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.project_id IS DISTINCT FROM OLD.project_id THEN
    RAISE EXCEPTION 'the project of an mcp token is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_tokens_project_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER mcp_tokens_project_immutable BEFORE UPDATE ON mcp_tokens
  FOR EACH ROW EXECUTE FUNCTION mcp_tokens_project_immutable();

CREATE DOMAIN signal_query_text AS TEXT
  CONSTRAINT signal_query_text_valid CHECK (octet_length(VALUE) <= 4096);

CREATE TABLE signal_queries (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT signal_queries_public_id_unique UNIQUE,
  token_id BIGINT NOT NULL,
  project_id BIGINT NOT NULL,
  feed_id BIGINT NOT NULL,
  feed_type data_source_feed_type NOT NULL,
  kind project_probe_kind NOT NULL,
  query signal_query_text NOT NULL,
  window_start TIMESTAMPTZ NOT NULL,
  window_end TIMESTAMPTZ NOT NULL,
  step_seconds positive_integer,
  asked_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT signal_queries_token_fkey FOREIGN KEY (token_id, project_id)
    REFERENCES mcp_tokens (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT signal_queries_feed_fkey FOREIGN KEY (feed_id, feed_type)
    REFERENCES data_source_feeds (id, feed_type) ON DELETE CASCADE,
  CONSTRAINT signal_queries_kind_feed_type_valid CHECK (
    (kind = 'metrics' AND feed_type = 'prometheus')
    OR (kind = 'logs' AND feed_type = 'loki')
    OR (kind = 'traces' AND feed_type = 'tempo')
  ),
  CONSTRAINT signal_queries_step_valid CHECK (
    (kind = 'metrics') = (step_seconds IS NOT NULL)
  ),
  CONSTRAINT signal_queries_window_valid CHECK (
    isfinite(window_start)
    AND isfinite(window_end)
    AND isfinite(asked_at)
    AND window_start < window_end
    AND window_end <= asked_at
    AND window_end <= window_start + INTERVAL '168 hours'
  )
);

CREATE FUNCTION signal_queries_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'a signal query that was run never changes'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'signal_queries_immutable';
END
$$;

CREATE TRIGGER signal_queries_immutable BEFORE UPDATE ON signal_queries
  FOR EACH ROW EXECUTE FUNCTION signal_queries_immutable();

CREATE INDEX signal_queries_by_token ON signal_queries (token_id, project_id);
CREATE INDEX signal_queries_by_feed ON signal_queries (feed_id, feed_type);
CREATE INDEX signal_queries_by_age ON signal_queries (asked_at);

CREATE TYPE analysis_kind AS ENUM (
  'observe',
  'investigate',
  'suggest',
  'revise'
);

CREATE TYPE analysis_trigger AS ENUM (
  'manual',
  'finding',
  'daily',
  'cadence'
);

CREATE TYPE analysis_state AS ENUM (
  'queued',
  'leased',
  'verifying',
  'completed',
  'failed',
  'cancelled'
);

CREATE TYPE analysis_failure AS ENUM (
  'invalid_result',
  'harness_error',
  'timeout',
  'lease_expired',
  'verification_unavailable',
  'page_unreadable'
);

CREATE TYPE analysis_item AS ENUM (
  'probe',
  'insight',
  'suggestion'
);

CREATE TYPE analysis_rejection AS ENUM (
  'invalid',
  'cites_nothing',
  'unknown_result',
  'value_not_reproduced',
  'duplicate',
  'out_of_scope',
  'no_data',
  'always_firing',
  'too_many',
  'lacks_template_evidence'
);

CREATE TYPE evidence_measure AS ENUM (
  'last',
  'min',
  'max',
  'mean',
  'lines',
  'spans',
  'max_duration_ms'
);

CREATE DOMAIN analyst_name AS TEXT
  CONSTRAINT analyst_name_words CHECK (
    VALUE ~ '^[a-z0-9]+([._-][a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN analysis_harness AS TEXT
  CONSTRAINT analysis_harness_word CHECK (VALUE ~ '^[a-z][a-z0-9-]{0,31}$');

CREATE DOMAIN analysis_model AS TEXT
  CONSTRAINT analysis_model_word CHECK (VALUE ~ '^[A-Za-z0-9][][A-Za-z0-9._:-]{0,63}$');

CREATE DOMAIN analyst_prose AS non_empty_text
  CONSTRAINT analyst_prose_bounds CHECK (
    octet_length(VALUE) <= 2048
    AND VALUE !~ '[\x01-\x08\x0b-\x1f\x7f]'
  );

CREATE DOMAIN analyst_series AS TEXT
  CONSTRAINT analyst_series_bounds CHECK (
    octet_length(VALUE) <= 2048
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE TABLE analysts (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  name analyst_name NOT NULL,
  pairing_sha256 sha256,
  pairing_expires_at TIMESTAMPTZ NOT NULL,
  token_sha256 sha256,
  created_at TIMESTAMPTZ NOT NULL,
  paired_at TIMESTAMPTZ,
  last_seen_at TIMESTAMPTZ,
  revoked_at TIMESTAMPTZ,
  CONSTRAINT analysts_pairing_unique UNIQUE (pairing_sha256),
  CONSTRAINT analysts_token_unique UNIQUE (token_sha256),
  CONSTRAINT analysts_credentials_by_state CHECK (
    CASE
      WHEN revoked_at IS NOT NULL THEN pairing_sha256 IS NULL AND token_sha256 IS NULL
      WHEN paired_at IS NOT NULL THEN pairing_sha256 IS NULL AND token_sha256 IS NOT NULL
      ELSE pairing_sha256 IS NOT NULL AND token_sha256 IS NULL
    END
  ),
  CONSTRAINT analysts_seen_once_paired CHECK ((paired_at IS NULL) = (last_seen_at IS NULL)),
  CONSTRAINT analysts_times_valid CHECK (
    isfinite(created_at)
    AND pairing_expires_at > created_at
    AND pairing_expires_at <= created_at + INTERVAL '24 hours'
    AND (paired_at IS NULL OR paired_at BETWEEN created_at AND pairing_expires_at)
    AND (last_seen_at IS NULL OR last_seen_at >= paired_at AND isfinite(last_seen_at))
    AND (revoked_at IS NULL OR revoked_at >= created_at AND isfinite(revoked_at))
  )
);

CREATE UNIQUE INDEX analysts_name_unique_active ON analysts (name) WHERE revoked_at IS NULL;

CREATE TABLE project_analysis_opt_ins (
  project_id BIGINT PRIMARY KEY REFERENCES project_observability (project_id) ON DELETE CASCADE,
  enabled_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT project_analysis_opt_ins_enabled_at_finite CHECK (isfinite(enabled_at))
);

CREATE TABLE analyses (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT analyses_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind analysis_kind NOT NULL,
  trigger analysis_trigger NOT NULL,
  finding_fingerprint sentinel_fingerprint
    REFERENCES sentinel_findings (fingerprint) ON DELETE RESTRICT,
  state analysis_state NOT NULL,
  attempts non_negative_smallint NOT NULL,
  analyst_id BIGINT REFERENCES analysts (id) ON DELETE RESTRICT,
  lease_expires_at TIMESTAMPTZ,
  deadline_at TIMESTAMPTZ,
  harness analysis_harness,
  model analysis_model,
  input_tokens non_negative_bigint NOT NULL,
  output_tokens non_negative_bigint NOT NULL,
  last_failure analysis_failure,
  summary analyst_prose,
  requested_at TIMESTAMPTZ NOT NULL,
  finished_at TIMESTAMPTZ,
  CONSTRAINT analyses_id_project_unique UNIQUE (id, project_id),
  CONSTRAINT analyses_attempts_bounded CHECK (attempts <= 3),
  CONSTRAINT analyses_state_machine CHECK (
    (state IN ('leased', 'verifying'))
      = (lease_expires_at IS NOT NULL AND deadline_at IS NOT NULL)
    AND (lease_expires_at IS NULL) = (deadline_at IS NULL)
    AND (state IN ('completed', 'failed', 'cancelled')) = (finished_at IS NOT NULL)
    AND CASE state
      WHEN 'queued' THEN analyst_id IS NULL AND attempts < 3
      WHEN 'cancelled' THEN TRUE
      ELSE analyst_id IS NOT NULL AND attempts > 0
    END
    AND (state <> 'failed' OR last_failure IS NOT NULL)
    AND (state <> 'completed' OR harness IS NOT NULL AND last_failure IS NULL)
    AND (state = 'completed') = (summary IS NOT NULL)
  ),
  CONSTRAINT analyses_times_valid CHECK (
    isfinite(requested_at)
    AND (finished_at IS NULL OR finished_at >= requested_at AND isfinite(finished_at))
    AND (lease_expires_at IS NULL OR lease_expires_at > requested_at
      AND isfinite(lease_expires_at))
    AND (deadline_at IS NULL OR deadline_at > requested_at AND isfinite(deadline_at))
    AND (lease_expires_at IS NULL OR lease_expires_at <= deadline_at)
  )
);

CREATE UNIQUE INDEX analyses_one_held_by_analyst ON analyses (analyst_id)
  WHERE state = 'leased';

CREATE INDEX analyses_queue ON analyses (id) WHERE state = 'queued';

CREATE INDEX analyses_expiring ON analyses (lease_expires_at)
  WHERE state IN ('leased', 'verifying');

CREATE INDEX analyses_by_project ON analyses (project_id, id DESC);
CREATE INDEX analyses_by_request ON analyses (requested_at);
CREATE INDEX analyses_by_analyst ON analyses (analyst_id);

CREATE INDEX analyses_by_finding ON analyses (finding_fingerprint, requested_at)
  WHERE finding_fingerprint IS NOT NULL;

CREATE FUNCTION analyses_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.id, NEW.public_id, NEW.project_id, NEW.kind, NEW.trigger, NEW.finding_fingerprint,
      NEW.requested_at)
    IS DISTINCT FROM
     (OLD.id, OLD.public_id, OLD.project_id, OLD.kind, OLD.trigger, OLD.finding_fingerprint,
      OLD.requested_at) THEN
    RAISE EXCEPTION 'what an analysis was asked is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_transitions';
  END IF;
  IF OLD.finished_at IS NOT NULL THEN
    RAISE EXCEPTION 'a finished analysis never changes'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_transitions';
  END IF;
  IF NOT (CASE OLD.state
    WHEN 'queued' THEN NEW.state IN ('leased', 'cancelled')
    WHEN 'leased' THEN NEW.state IN ('leased', 'verifying', 'queued', 'failed', 'cancelled')
    WHEN 'verifying' THEN NEW.state IN ('completed', 'queued', 'failed', 'cancelled')
    ELSE FALSE
  END) THEN
    RAISE EXCEPTION 'an analysis cannot go from % to %', OLD.state, NEW.state
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_transitions';
  END IF;
  IF NOT (CASE
    WHEN OLD.state = 'queued' AND NEW.state = 'leased' THEN NEW.attempts = OLD.attempts + 1
    WHEN OLD.state = 'leased' AND NEW.state = 'queued' THEN
      NEW.attempts IN (OLD.attempts, OLD.attempts - 1)
    ELSE NEW.attempts = OLD.attempts
  END) THEN
    RAISE EXCEPTION 'an analysis cannot go from attempt % to %', OLD.attempts, NEW.attempts
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_transitions';
  END IF;
  IF OLD.state = 'leased' AND NEW.state IN ('leased', 'verifying')
    AND NEW.analyst_id IS DISTINCT FROM OLD.analyst_id THEN
    RAISE EXCEPTION 'a lease never changes hands'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_transitions';
  END IF;
  IF NEW.input_tokens < OLD.input_tokens OR NEW.output_tokens < OLD.output_tokens THEN
    RAISE EXCEPTION 'the tokens an analysis used never go down'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyses_transitions BEFORE UPDATE ON analyses
  FOR EACH ROW EXECUTE FUNCTION analyses_transitions();

ALTER TABLE mcp_tokens
  ADD COLUMN analysis_id BIGINT;

ALTER TABLE mcp_tokens
  ADD CONSTRAINT mcp_tokens_analysis_fkey FOREIGN KEY (analysis_id, project_id)
  REFERENCES analyses (id, project_id) ON DELETE RESTRICT;

ALTER TABLE mcp_tokens
  ADD CONSTRAINT mcp_tokens_analysis_has_project CHECK (
    analysis_id IS NULL OR project_id IS NOT NULL
  );

CREATE UNIQUE INDEX mcp_tokens_one_active_per_analysis ON mcp_tokens (analysis_id)
  WHERE analysis_id IS NOT NULL AND revoked_at IS NULL;

CREATE INDEX mcp_tokens_by_analysis ON mcp_tokens (analysis_id, project_id)
  WHERE analysis_id IS NOT NULL;

CREATE FUNCTION mcp_tokens_analysis_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.analysis_id IS DISTINCT FROM OLD.analysis_id THEN
    RAISE EXCEPTION 'the analysis of an mcp token is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_tokens_analysis_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER mcp_tokens_analysis_immutable BEFORE UPDATE ON mcp_tokens
  FOR EACH ROW EXECUTE FUNCTION mcp_tokens_analysis_immutable();

CREATE TABLE analysis_rejections (
  analysis_id BIGINT NOT NULL REFERENCES analyses (id) ON DELETE RESTRICT,
  position non_negative_smallint NOT NULL,
  item analysis_item NOT NULL,
  title insight_title NOT NULL,
  reason analysis_rejection NOT NULL,
  PRIMARY KEY (analysis_id, position)
);

CREATE TABLE probe_proposals (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT probe_proposals_public_id_unique UNIQUE,
  analysis_id BIGINT NOT NULL,
  project_id BIGINT NOT NULL,
  name sentinel_probe_name NOT NULL,
  kind project_probe_kind NOT NULL,
  feed_id BIGINT NOT NULL,
  feed_type data_source_feed_type NOT NULL,
  query observability_probe_query NOT NULL,
  threshold_value DOUBLE PRECISION,
  threshold_comparator probe_threshold_comparator,
  window_seconds observability_window_seconds NOT NULL,
  severity project_probe_severity NOT NULL,
  rationale analyst_prose NOT NULL,
  points_evaluated positive_integer NOT NULL,
  points_fired non_negative_integer NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT probe_proposals_analysis_fkey FOREIGN KEY (analysis_id, project_id)
    REFERENCES analyses (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT probe_proposals_feed_fkey FOREIGN KEY (feed_id, feed_type)
    REFERENCES data_source_feeds (id, feed_type) ON DELETE CASCADE,
  CONSTRAINT probe_proposals_kind_feed_type_valid CHECK (
    (kind = 'metrics' AND feed_type = 'prometheus')
    OR (kind = 'logs' AND feed_type = 'loki')
    OR (kind = 'traces' AND feed_type = 'tempo')
  ),
  CONSTRAINT probe_proposals_threshold_by_kind CHECK (
    (threshold_value IS NULL) = (threshold_comparator IS NULL)
    AND (kind = 'logs') = (threshold_value IS NULL)
    AND (
      threshold_value IS NULL
      OR threshold_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
    )
  ),
  CONSTRAINT probe_proposals_mostly_quiet CHECK (
    points_fired::BIGINT * 2 <= points_evaluated::BIGINT
  ),
  CONSTRAINT probe_proposals_created_at_finite CHECK (isfinite(created_at))
);

CREATE INDEX probe_proposals_by_analysis ON probe_proposals (analysis_id, project_id);
CREATE INDEX probe_proposals_by_feed ON probe_proposals (feed_id, feed_type);

CREATE TABLE analyst_insights (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT analyst_insights_public_id_unique UNIQUE,
  analysis_id BIGINT NOT NULL,
  project_id BIGINT NOT NULL,
  severity project_probe_severity NOT NULL,
  title insight_title NOT NULL,
  summary analyst_prose NOT NULL,
  action analyst_prose NOT NULL,
  fingerprint_sha256 sha256 NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT analyst_insights_analysis_fkey FOREIGN KEY (analysis_id, project_id)
    REFERENCES analyses (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT analyst_insights_created_at_finite CHECK (isfinite(created_at))
);

CREATE INDEX analyst_insights_by_analysis ON analyst_insights (analysis_id, project_id);

CREATE TABLE analyst_insight_evidence (
  insight_id BIGINT NOT NULL REFERENCES analyst_insights (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  result_id uuidv7 NOT NULL,
  kind project_probe_kind NOT NULL,
  query signal_query_text NOT NULL,
  window_start TIMESTAMPTZ NOT NULL,
  window_end TIMESTAMPTZ NOT NULL,
  step_seconds positive_integer,
  measure evidence_measure NOT NULL,
  series analyst_series,
  cited_value DOUBLE PRECISION NOT NULL,
  observed_value DOUBLE PRECISION NOT NULL,
  PRIMARY KEY (insight_id, position),
  CONSTRAINT analyst_insight_evidence_measure_by_kind CHECK (
    (kind = 'metrics') = (step_seconds IS NOT NULL)
    AND (kind = 'metrics') = (series IS NOT NULL)
    AND CASE kind
      WHEN 'metrics' THEN measure IN ('last', 'min', 'max', 'mean')
      WHEN 'logs' THEN measure = 'lines'
      WHEN 'traces' THEN measure IN ('spans', 'max_duration_ms')
    END
  ),
  CONSTRAINT analyst_insight_evidence_window_valid CHECK (
    isfinite(window_start) AND isfinite(window_end) AND window_start < window_end
  ),
  CONSTRAINT analyst_insight_evidence_values_finite CHECK (
    cited_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
    AND observed_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
  )
);

CREATE TYPE loop_cadence AS ENUM (
  'manual',
  'daily',
  'weekly'
);

CREATE TYPE context_kind AS ENUM (
  'link',
  'note',
  'instruction',
  'design_system',
  'repo_file'
);

CREATE TYPE suggestion_state AS ENUM (
  'new',
  'started',
  'in_progress',
  'ready_for_review',
  'merged',
  'closed',
  'reflected',
  'dismissed'
);

CREATE TYPE suggestion_level AS ENUM (
  'low',
  'medium',
  'high'
);

CREATE TYPE suggestion_outcome AS ENUM (
  'worked',
  'did_not_work',
  'unclear'
);

CREATE DOMAIN loop_name AS non_empty_text
  CONSTRAINT loop_name_bounds CHECK (
    octet_length(VALUE) <= 80
    AND VALUE = btrim(VALUE)
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE DOMAIN loop_text AS non_empty_text
  CONSTRAINT loop_text_bounds CHECK (
    octet_length(VALUE) <= 8192
    AND VALUE !~ '[\x01-\x08\x0b-\x1f\x7f]'
  );

CREATE DOMAIN context_url AS TEXT
  CONSTRAINT context_url_https CHECK (
    octet_length(VALUE) <= 2048
    AND VALUE ~ '^https://[^/?#[:space:][:cntrl:]]+[^[:space:][:cntrl:]]*$'
  );

CREATE DOMAIN github_issue_url AS TEXT
  CONSTRAINT github_issue_url_http CHECK (
    octet_length(VALUE) <= 2048
    AND VALUE ~ '^https?://[^/?#[:space:][:cntrl:]]+[^[:space:][:cntrl:]]*$'
  );

CREATE TABLE project_context_items (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT project_context_items_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind context_kind NOT NULL,
  title loop_name NOT NULL,
  url context_url,
  body loop_text,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT project_context_items_created_at_finite CHECK (isfinite(created_at))
);

CREATE INDEX project_context_items_by_project ON project_context_items (project_id, id);

CREATE TABLE loops (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT loops_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  name loop_name NOT NULL,
  objective analyst_prose NOT NULL,
  cadence loop_cadence NOT NULL,
  reads_runs BOOLEAN NOT NULL,
  reads_job_logs BOOLEAN NOT NULL,
  reads_tests BOOLEAN NOT NULL,
  reads_signals BOOLEAN NOT NULL,
  reads_insights BOOLEAN NOT NULL,
  runs_per_week_max positive_smallint NOT NULL,
  tokens_per_week_max positive_bigint NOT NULL,
  paused_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT loops_id_project_unique UNIQUE (id, project_id),
  CONSTRAINT loops_name_unique UNIQUE (project_id, name),
  CONSTRAINT loops_budget_bounded CHECK (
    runs_per_week_max <= 35
    AND tokens_per_week_max BETWEEN 100000 AND 100000000
  ),
  CONSTRAINT loops_times_valid CHECK (
    isfinite(created_at)
    AND updated_at >= created_at
    AND isfinite(updated_at)
    AND (paused_at IS NULL OR paused_at >= created_at AND isfinite(paused_at))
  )
);

ALTER TABLE analyses
  ADD COLUMN loop_id BIGINT,
  ADD COLUMN cost_microusd non_negative_bigint,
  ADD CONSTRAINT analyses_id_loop_unique UNIQUE (id, loop_id),
  ADD CONSTRAINT analyses_loop_fkey FOREIGN KEY (loop_id, project_id)
    REFERENCES loops (id, project_id) ON DELETE RESTRICT,
  ADD CONSTRAINT analyses_kind_by_trigger CHECK (
    CASE trigger::TEXT
      WHEN 'finding' THEN kind::TEXT = 'investigate' AND finding_fingerprint IS NOT NULL
      WHEN 'daily' THEN kind::TEXT = 'investigate' AND finding_fingerprint IS NULL
      WHEN 'cadence' THEN kind::TEXT = 'suggest' AND finding_fingerprint IS NULL
      ELSE kind::TEXT = 'investigate' OR finding_fingerprint IS NULL
    END
  );

CREATE INDEX analyses_by_loop ON analyses (loop_id, id DESC)
  WHERE loop_id IS NOT NULL;

CREATE FUNCTION analyses_loop_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.loop_id IS DISTINCT FROM OLD.loop_id THEN
    RAISE EXCEPTION 'the loop of an analysis is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_loop_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyses_loop_immutable BEFORE UPDATE ON analyses
  FOR EACH ROW EXECUTE FUNCTION analyses_loop_immutable();

CREATE TABLE suggestions (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT suggestions_public_id_unique UNIQUE,
  loop_id BIGINT NOT NULL,
  project_id BIGINT NOT NULL,
  analysis_id BIGINT NOT NULL,
  title insight_title NOT NULL,
  problem analyst_prose NOT NULL,
  impact suggestion_level NOT NULL,
  recommended_position non_negative_smallint NOT NULL,
  state suggestion_state NOT NULL,
  handoff_until TIMESTAMPTZ,
  chosen_position non_negative_smallint,
  issue_number positive_integer,
  issue_url github_issue_url,
  pull_request_number positive_integer,
  dismiss_reason analyst_prose,
  outcome suggestion_outcome,
  outcome_note analyst_prose,
  created_at TIMESTAMPTZ NOT NULL,
  state_changed_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT suggestions_loop_fkey FOREIGN KEY (loop_id, project_id)
    REFERENCES loops (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT suggestions_analysis_fkey FOREIGN KEY (analysis_id, loop_id)
    REFERENCES analyses (id, loop_id) ON DELETE RESTRICT,
  CONSTRAINT suggestions_state_machine CHECK (
    (state IN ('new', 'dismissed')) = (issue_number IS NULL)
    AND (issue_number IS NULL) = (issue_url IS NULL)
    AND (issue_number IS NULL) = (chosen_position IS NULL)
    AND (handoff_until IS NULL OR state = 'new')
    AND (state = 'dismissed') = (dismiss_reason IS NOT NULL)
    AND (state = 'reflected') = (outcome IS NOT NULL)
    AND (outcome_note IS NULL OR outcome IS NOT NULL)
    AND CASE state
      WHEN 'in_progress' THEN pull_request_number IS NOT NULL
      WHEN 'ready_for_review' THEN pull_request_number IS NOT NULL
      WHEN 'merged' THEN pull_request_number IS NOT NULL
      WHEN 'reflected' THEN TRUE
      ELSE pull_request_number IS NULL
    END
  ),
  CONSTRAINT suggestions_times_valid CHECK (
    isfinite(created_at)
    AND state_changed_at >= created_at
    AND isfinite(state_changed_at)
    AND (handoff_until IS NULL OR isfinite(handoff_until))
  )
);

CREATE INDEX suggestions_by_loop ON suggestions (loop_id, id DESC);
CREATE INDEX suggestions_by_project ON suggestions (project_id, id DESC);
CREATE INDEX suggestions_by_analysis ON suggestions (analysis_id, loop_id);
CREATE INDEX suggestions_by_state ON suggestions (state, state_changed_at);

CREATE TABLE suggestion_options (
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  title insight_title NOT NULL,
  summary analyst_prose NOT NULL,
  impact analyst_prose NOT NULL,
  scope analyst_prose NOT NULL,
  risk analyst_prose NOT NULL,
  risk_level suggestion_level NOT NULL,
  brief loop_text NOT NULL,
  PRIMARY KEY (suggestion_id, position),
  CONSTRAINT suggestion_options_at_most_three CHECK (position <= 2)
);

ALTER TABLE suggestions
  ADD CONSTRAINT suggestions_recommended_fkey FOREIGN KEY (id, recommended_position)
    REFERENCES suggestion_options (suggestion_id, position)
    DEFERRABLE INITIALLY DEFERRED,
  ADD CONSTRAINT suggestions_chosen_fkey FOREIGN KEY (id, chosen_position)
    REFERENCES suggestion_options (suggestion_id, position);

CREATE FUNCTION suggestions_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.id, NEW.public_id, NEW.loop_id, NEW.project_id, NEW.analysis_id, NEW.title,
      NEW.problem, NEW.impact, NEW.recommended_position, NEW.created_at)
    IS DISTINCT FROM
     (OLD.id, OLD.public_id, OLD.loop_id, OLD.project_id, OLD.analysis_id, OLD.title,
      OLD.problem, OLD.impact, OLD.recommended_position, OLD.created_at) THEN
    RAISE EXCEPTION 'what an agent suggested is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_transitions';
  END IF;
  IF OLD.issue_number IS NOT NULL
    AND (NEW.issue_number, NEW.issue_url, NEW.chosen_position)
      IS DISTINCT FROM (OLD.issue_number, OLD.issue_url, OLD.chosen_position) THEN
    RAISE EXCEPTION 'the issue of a suggestion is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_transitions';
  END IF;
  IF NOT (CASE OLD.state
    WHEN 'new' THEN NEW.state IN ('new', 'started', 'dismissed')
    WHEN 'started' THEN
      NEW.state IN ('started', 'in_progress', 'ready_for_review', 'merged', 'closed')
    WHEN 'in_progress' THEN
      NEW.state IN ('started', 'in_progress', 'ready_for_review', 'merged', 'closed')
    WHEN 'ready_for_review' THEN
      NEW.state IN ('started', 'in_progress', 'ready_for_review', 'merged', 'closed')
    WHEN 'merged' THEN NEW.state = 'reflected'
    WHEN 'closed' THEN NEW.state = 'reflected'
    ELSE FALSE
  END) THEN
    RAISE EXCEPTION 'a suggestion cannot go from % to %', OLD.state, NEW.state
      USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER suggestions_transitions BEFORE UPDATE ON suggestions
  FOR EACH ROW EXECUTE FUNCTION suggestions_transitions();

CREATE TABLE suggestion_signals (
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  note analyst_prose NOT NULL,
  result_id uuidv7 NOT NULL,
  kind project_probe_kind NOT NULL,
  query signal_query_text NOT NULL,
  window_start TIMESTAMPTZ NOT NULL,
  window_end TIMESTAMPTZ NOT NULL,
  measure evidence_measure NOT NULL,
  series analyst_series,
  cited_value DOUBLE PRECISION NOT NULL,
  observed_value DOUBLE PRECISION NOT NULL,
  PRIMARY KEY (suggestion_id, position),
  CONSTRAINT suggestion_signals_measure_by_kind CHECK (
    (kind = 'metrics') = (series IS NOT NULL)
    AND CASE kind
      WHEN 'metrics' THEN measure IN ('last', 'min', 'max', 'mean')
      WHEN 'logs' THEN measure = 'lines'
      WHEN 'traces' THEN measure IN ('spans', 'max_duration_ms')
    END
  ),
  CONSTRAINT suggestion_signals_window_valid CHECK (
    isfinite(window_start) AND isfinite(window_end) AND window_start < window_end
  ),
  CONSTRAINT suggestion_signals_values_finite CHECK (
    cited_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
    AND observed_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
  )
);

CREATE TABLE suggestion_runs (
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  note analyst_prose NOT NULL,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  PRIMARY KEY (suggestion_id, position)
);

CREATE INDEX suggestion_runs_by_run ON suggestion_runs (run_id);

CREATE TABLE suggestion_events (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  state suggestion_state NOT NULL,
  at TIMESTAMPTZ NOT NULL,
  CONSTRAINT suggestion_events_at_finite CHECK (isfinite(at))
);

CREATE INDEX suggestion_events_by_suggestion ON suggestion_events (suggestion_id, id);

CREATE TYPE design_viewport AS ENUM (
  'desktop',
  'mobile'
);

CREATE DOMAIN design_code AS TEXT
  CONSTRAINT design_code_bounds CHECK (
    octet_length(VALUE) <= 16384
    AND VALUE !~ '[\x01-\x08\x0b-\x1f\x7f]'
  );

CREATE DOMAIN webp_image AS BYTEA
  CONSTRAINT webp_image_bounds CHECK (
    octet_length(VALUE) BETWEEN 13 AND 393216
    AND substring(VALUE FROM 1 FOR 4) = '\x52494646'::BYTEA
    AND substring(VALUE FROM 9 FOR 4) = '\x57454250'::BYTEA
  );

ALTER TABLE loops ADD COLUMN page_url context_url;

CREATE TABLE design_pages (
  suggestion_id BIGINT PRIMARY KEY REFERENCES suggestions (id) ON DELETE CASCADE,
  url context_url NOT NULL,
  system_json JSONB NOT NULL,
  captured_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT design_pages_system_bounded CHECK (
    jsonb_typeof(system_json) = 'object'
    AND octet_length(system_json::TEXT) <= 131072
  ),
  CONSTRAINT design_pages_captured_at_finite CHECK (isfinite(captured_at))
);

CREATE TABLE design_versions (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT design_versions_public_id_unique UNIQUE,
  suggestion_id BIGINT NOT NULL REFERENCES design_pages (suggestion_id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  number positive_smallint NOT NULL,
  analysis_id BIGINT NOT NULL REFERENCES analyses (id) ON DELETE RESTRICT,
  revises_id BIGINT,
  rationale analyst_prose NOT NULL,
  improves_clarity BOOLEAN NOT NULL,
  improves_conversion BOOLEAN NOT NULL,
  improves_accessibility BOOLEAN NOT NULL,
  improves_consistency BOOLEAN NOT NULL,
  html design_code NOT NULL,
  css design_code NOT NULL,
  findings_json JSONB NOT NULL,
  accessible BOOLEAN NOT NULL
    GENERATED ALWAYS AS (NOT findings_json @> '[{"blocks": true}]'::JSONB) STORED,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT design_versions_number_unique UNIQUE (suggestion_id, position, number),
  CONSTRAINT design_versions_id_suggestion_unique UNIQUE (id, suggestion_id),
  CONSTRAINT design_versions_id_option_unique UNIQUE (id, suggestion_id, position),
  CONSTRAINT design_versions_option_fkey FOREIGN KEY (suggestion_id, position)
    REFERENCES suggestion_options (suggestion_id, position) ON DELETE CASCADE,
  CONSTRAINT design_versions_revises_fkey FOREIGN KEY (revises_id, suggestion_id, position)
    REFERENCES design_versions (id, suggestion_id, position) ON DELETE CASCADE,
  CONSTRAINT design_versions_number_bounded CHECK (number <= 8),
  CONSTRAINT design_versions_first_revises_nothing CHECK ((number = 1) = (revises_id IS NULL)),
  CONSTRAINT design_versions_improve_something CHECK (
    improves_clarity OR improves_conversion OR improves_accessibility OR improves_consistency
  ),
  CONSTRAINT design_versions_html_not_empty CHECK (html <> ''),
  CONSTRAINT design_versions_findings_bounded CHECK (
    jsonb_typeof(findings_json) = 'array'
    AND octet_length(findings_json::TEXT) <= 65536
  ),
  CONSTRAINT design_versions_created_at_finite CHECK (isfinite(created_at))
);

CREATE INDEX design_versions_by_analysis ON design_versions (analysis_id);
CREATE INDEX design_versions_by_revised ON design_versions (revises_id, suggestion_id, position)
  WHERE revises_id IS NOT NULL;

CREATE TABLE design_screens (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT design_screens_public_id_unique UNIQUE,
  suggestion_id BIGINT NOT NULL REFERENCES design_pages (suggestion_id) ON DELETE CASCADE,
  version_id BIGINT,
  viewport design_viewport NOT NULL,
  width positive_smallint NOT NULL,
  height positive_smallint NOT NULL,
  image webp_image NOT NULL,
  CONSTRAINT design_screens_version_fkey FOREIGN KEY (version_id, suggestion_id)
    REFERENCES design_versions (id, suggestion_id) ON DELETE CASCADE,
  CONSTRAINT design_screens_one_per_viewport
    UNIQUE NULLS NOT DISTINCT (suggestion_id, version_id, viewport)
);

CREATE INDEX design_screens_by_version ON design_screens (version_id, suggestion_id)
  WHERE version_id IS NOT NULL;

CREATE TABLE design_comments (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT design_comments_public_id_unique UNIQUE,
  suggestion_id BIGINT NOT NULL REFERENCES design_pages (suggestion_id) ON DELETE CASCADE,
  version_id BIGINT,
  viewport design_viewport NOT NULL,
  left_permille non_negative_smallint,
  top_permille non_negative_smallint,
  width_permille positive_smallint,
  height_permille positive_smallint,
  body analyst_prose NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT design_comments_version_fkey FOREIGN KEY (version_id, suggestion_id)
    REFERENCES design_versions (id, suggestion_id) ON DELETE CASCADE,
  CONSTRAINT design_comments_region_whole CHECK (
    num_nulls(left_permille, top_permille, width_permille, height_permille) IN (0, 4)
  ),
  CONSTRAINT design_comments_region_inside CHECK (
    left_permille + width_permille <= 1000
    AND top_permille + height_permille <= 1000
  ),
  CONSTRAINT design_comments_created_at_finite CHECK (isfinite(created_at))
);

CREATE INDEX design_comments_by_suggestion ON design_comments (suggestion_id, id);
CREATE INDEX design_comments_by_version ON design_comments (version_id, suggestion_id)
  WHERE version_id IS NOT NULL;

ALTER TABLE analyses
  ADD COLUMN page_url context_url,
  ADD COLUMN revises_version_id BIGINT,
  ADD CONSTRAINT analyses_revises_version_fkey FOREIGN KEY (revises_version_id)
    REFERENCES design_versions (id) ON DELETE RESTRICT,
  ADD CONSTRAINT analyses_loop_by_kind CHECK (
    (kind::TEXT IN ('suggest', 'revise')) = (loop_id IS NOT NULL)
  ),
  ADD CONSTRAINT analyses_revision_by_kind CHECK (
    (kind::TEXT = 'revise') = (revises_version_id IS NOT NULL)
  ),
  ADD CONSTRAINT analyses_page_by_kind CHECK (
    page_url IS NULL OR kind::TEXT = 'suggest'
  );

CREATE INDEX analyses_by_revised_version ON analyses (revises_version_id, id DESC)
  WHERE revises_version_id IS NOT NULL;

CREATE UNIQUE INDEX analyses_one_open
  ON analyses (project_id, kind, finding_fingerprint, loop_id, revises_version_id)
  NULLS NOT DISTINCT
  WHERE state IN ('queued', 'leased', 'verifying');

CREATE FUNCTION analyses_design_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.page_url, NEW.revises_version_id, NEW.tour_json)
    IS DISTINCT FROM (OLD.page_url, OLD.revises_version_id, OLD.tour_json) THEN
    RAISE EXCEPTION 'what an analysis designs is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_design_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyses_design_immutable BEFORE UPDATE ON analyses
  FOR EACH ROW EXECUTE FUNCTION analyses_design_immutable();

ALTER TABLE suggestions
  ADD COLUMN chosen_version_id BIGINT,
  ADD CONSTRAINT suggestions_chosen_version_needs_option CHECK (
    chosen_version_id IS NULL OR chosen_position IS NOT NULL
  ),
  ADD CONSTRAINT suggestions_chosen_version_fkey
    FOREIGN KEY (chosen_version_id, id, chosen_position)
    REFERENCES design_versions (id, suggestion_id, position);

CREATE FUNCTION suggestions_pick_a_design() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.issue_number IS NOT NULL THEN
    IF NEW.chosen_version_id IS DISTINCT FROM OLD.chosen_version_id THEN
      RAISE EXCEPTION 'the picked design of a suggestion is immutable'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_pick_a_design';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.issue_number IS NOT NULL
    AND EXISTS (SELECT FROM design_pages WHERE suggestion_id = NEW.id)
    AND NOT EXISTS (
      SELECT FROM design_versions WHERE id = NEW.chosen_version_id AND accessible
    ) THEN
    RAISE EXCEPTION 'a design is picked only once it passes its accessibility checks'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_pick_a_design';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER suggestions_pick_a_design BEFORE UPDATE ON suggestions
  FOR EACH ROW EXECUTE FUNCTION suggestions_pick_a_design();

CREATE TYPE page_measure AS ENUM (
  'ttfb_ms',
  'fcp_ms',
  'lcp_ms',
  'cls',
  'load_ms',
  'blocking_ms',
  'requests',
  'transfer_kb',
  'script_kb',
  'style_kb',
  'image_kb',
  'font_kb',
  'dom_elements'
);

CREATE DOMAIN loop_template AS TEXT
  CONSTRAINT loop_template_format CHECK (VALUE ~ '^[a-z][a-z0-9-]{0,39}$');

ALTER TABLE loops
  ADD COLUMN template loop_template,
  ADD COLUMN tour_json JSONB NOT NULL,
  ADD CONSTRAINT loops_tour_bounded CHECK (
    jsonb_typeof(tour_json) = 'array'
    AND jsonb_array_length(tour_json) <= 8
    AND octet_length(tour_json::TEXT) <= 32768
  ),
  ADD CONSTRAINT loops_read_evidence CHECK (
    reads_runs OR reads_tests OR reads_signals OR page_url IS NOT NULL
    OR tour_json <> '[]'
  ),
  ADD CONSTRAINT loops_tour_or_redesign CHECK (
    page_url IS NULL OR tour_json = '[]'
  );

ALTER TABLE analyses
  ADD COLUMN tour_json JSONB NOT NULL,
  ADD CONSTRAINT analyses_tour_bounded CHECK (
    jsonb_typeof(tour_json) = 'array'
    AND jsonb_array_length(tour_json) <= 8
    AND octet_length(tour_json::TEXT) <= 32768
  ),
  ADD CONSTRAINT analyses_tour_by_kind CHECK (
    tour_json = '[]' OR (kind::TEXT = 'suggest' AND page_url IS NULL)
  );

ALTER TABLE suggestions
  ADD COLUMN comparison_json JSONB NOT NULL,
  ADD CONSTRAINT suggestions_comparison_bounded CHECK (
    jsonb_typeof(comparison_json) = 'array'
    AND octet_length(comparison_json::TEXT) <= 65536
  );

ALTER TABLE suggestion_signals
  ADD COLUMN points_json JSONB NOT NULL,
  ADD CONSTRAINT suggestion_signals_points_bounded CHECK (
    jsonb_typeof(points_json) = 'array'
    AND octet_length(points_json::TEXT) <= 32768
  );

CREATE TABLE tour_screens (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT tour_screens_public_id_unique UNIQUE,
  analysis_id BIGINT NOT NULL REFERENCES analyses (id) ON DELETE RESTRICT,
  page non_negative_smallint NOT NULL,
  viewport design_viewport NOT NULL,
  width positive_smallint NOT NULL,
  height positive_smallint NOT NULL,
  image webp_image NOT NULL,
  captured_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT tour_screens_one_per_viewport UNIQUE (analysis_id, page, viewport),
  CONSTRAINT tour_screens_page_bounded CHECK (page < 8),
  CONSTRAINT tour_screens_captured_at_finite CHECK (isfinite(captured_at))
);

CREATE TABLE suggestion_pages (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  screen_id BIGINT NOT NULL REFERENCES tour_screens (id) ON DELETE RESTRICT,
  url context_url NOT NULL,
  label loop_name NOT NULL,
  is_competitor BOOLEAN NOT NULL,
  note analyst_prose NOT NULL,
  finding_json JSONB,
  measure page_measure,
  cited_value DOUBLE PRECISION,
  observed_value DOUBLE PRECISION,
  CONSTRAINT suggestion_pages_position_unique UNIQUE (suggestion_id, position),
  CONSTRAINT suggestion_pages_position_bounded CHECK (position < 8),
  CONSTRAINT suggestion_pages_measure_whole CHECK (
    num_nulls(measure, cited_value, observed_value) IN (0, 3)
  ),
  CONSTRAINT suggestion_pages_values_finite CHECK (
    cited_value NOT IN ('NaN', 'Infinity', '-Infinity')
    AND observed_value NOT IN ('NaN', 'Infinity', '-Infinity')
  ),
  CONSTRAINT suggestion_pages_finding_bounded CHECK (
    finding_json IS NULL
    OR (jsonb_typeof(finding_json) = 'object' AND octet_length(finding_json::TEXT) <= 8192)
  )
);

CREATE INDEX suggestion_pages_by_screen ON suggestion_pages (screen_id);

ALTER TABLE sentinel_actions
  ADD COLUMN explained_at TIMESTAMPTZ,
  ADD COLUMN target_repo sentinel_repo
    GENERATED ALWAYS AS ((payload_json ->> 'repo')::sentinel_repo) STORED,
  ADD CONSTRAINT sentinel_actions_explained_suggestion CHECK (
    explained_at IS NULL
    OR (isfinite(explained_at) AND kind IN ('open', 'comment', 'reopen'))
  ),
  ADD CONSTRAINT sentinel_actions_snooze_has_reason CHECK (
    kind::TEXT <> 'snooze' OR reason IS NOT NULL
  );

CREATE UNIQUE INDEX sentinel_actions_one_suggested_per_fingerprint
  ON sentinel_actions (fingerprint)
  WHERE completed_at IS NULL AND status <> 'enqueued';

CREATE INDEX sentinel_actions_suggestions_by_created
  ON sentinel_actions (created_at)
  WHERE kind IN ('open', 'comment', 'reopen', 'quiet');

ALTER TABLE sentinel_findings
  ADD COLUMN snoozed_until TIMESTAMPTZ,
  ADD CONSTRAINT sentinel_findings_snooze_finite CHECK (
    snoozed_until IS NULL OR isfinite(snoozed_until)
  );

CREATE TABLE sentinel_control (
  only_row BOOLEAN PRIMARY KEY,
  paused_at TIMESTAMPTZ,
  pause_reason non_empty_text,
  swept_at TIMESTAMPTZ,
  slow_swept_at TIMESTAMPTZ,
  CONSTRAINT sentinel_control_only_row CHECK (only_row),
  CONSTRAINT sentinel_control_paused_with_reason CHECK (
    (paused_at IS NULL) = (pause_reason IS NULL)
  ),
  CONSTRAINT sentinel_control_timestamps CHECK (
    (paused_at IS NULL OR isfinite(paused_at))
    AND (swept_at IS NULL OR isfinite(swept_at))
    AND (slow_swept_at IS NULL OR (swept_at IS NOT NULL AND slow_swept_at <= swept_at))
  )
);

CREATE TYPE integration_kind AS ENUM (
  'postgres',
  'github',
  'site',
  'site_audit'
);

CREATE TYPE integration_read_outcome AS ENUM (
  'answered',
  'refused',
  'failed'
);

CREATE DOMAIN integration_request AS TEXT
  CONSTRAINT integration_request_bounds CHECK (octet_length(VALUE) BETWEEN 1 AND 4096);

CREATE DOMAIN database_column_name AS TEXT
  CONSTRAINT database_column_name_bounds CHECK (
    octet_length(VALUE) BETWEEN 1 AND 63
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE TABLE integration_reads (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT integration_reads_public_id_unique UNIQUE,
  token_id BIGINT NOT NULL,
  project_id BIGINT NOT NULL,
  kind integration_kind NOT NULL,
  saved_query sentinel_probe_name,
  request integration_request NOT NULL,
  asked_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT integration_reads_token_fkey FOREIGN KEY (token_id, project_id)
    REFERENCES mcp_tokens (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT integration_reads_saved_query_is_sql CHECK (
    saved_query IS NULL OR kind = 'postgres'
  ),
  CONSTRAINT integration_reads_asked_at_finite CHECK (isfinite(asked_at))
);

CREATE FUNCTION integration_reads_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'a logged read never changes'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'integration_reads_immutable';
END
$$;

CREATE TRIGGER integration_reads_immutable BEFORE UPDATE ON integration_reads
  FOR EACH ROW EXECUTE FUNCTION integration_reads_immutable();

CREATE INDEX integration_reads_by_token ON integration_reads (token_id, project_id);
CREATE INDEX integration_reads_by_project ON integration_reads (project_id, kind, asked_at);
CREATE INDEX integration_reads_by_age ON integration_reads (asked_at);

CREATE TABLE integration_read_outcomes (
  read_id BIGINT PRIMARY KEY REFERENCES integration_reads (id) ON DELETE CASCADE,
  outcome integration_read_outcome NOT NULL,
  items non_negative_integer NOT NULL,
  bytes non_negative_integer NOT NULL,
  elapsed_ms non_negative_integer NOT NULL,
  cost DOUBLE PRECISION,
  finished_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT integration_read_outcomes_only_answers_have_items CHECK (
    outcome = 'answered' OR items = 0 AND bytes = 0 AND cost IS NULL
  ),
  CONSTRAINT integration_read_outcomes_cost_valid CHECK (
    cost >= 0 AND cost < 'Infinity'::float8
  ),
  CONSTRAINT integration_read_outcomes_finished_at_finite CHECK (isfinite(finished_at))
);

CREATE TRIGGER integration_read_outcomes_immutable BEFORE UPDATE ON integration_read_outcomes
  FOR EACH ROW EXECUTE FUNCTION integration_reads_immutable();

CREATE TABLE analyst_insight_database_evidence (
  insight_id BIGINT NOT NULL REFERENCES analyst_insights (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  result_id uuidv7 NOT NULL,
  saved_query sentinel_probe_name,
  query integration_request NOT NULL,
  asked_at TIMESTAMPTZ NOT NULL,
  column_name database_column_name,
  cited_value DOUBLE PRECISION NOT NULL,
  observed_value DOUBLE PRECISION NOT NULL,
  PRIMARY KEY (insight_id, position),
  CONSTRAINT analyst_insight_database_evidence_asked_at_finite CHECK (isfinite(asked_at)),
  CONSTRAINT analyst_insight_database_evidence_values_finite CHECK (
    cited_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
    AND observed_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
  )
);

ALTER TABLE sentinel_findings
  ADD CONSTRAINT sentinel_test_evidence CHECK (
    CASE WHEN kind::text IN ('crash', 'mutants', 'failures', 'flaky') THEN
      (evidence_json ->> 'kind' = 'test'
       AND evidence_json #>> '{signal,type}' = kind::text
       AND jsonb_typeof(evidence_json #> '{repo,owner}') = 'string'
       AND jsonb_typeof(evidence_json #> '{repo,name}') = 'string'
       AND (issue_repo IS NULL OR lower(issue_repo) = lower(
         (evidence_json #>> '{repo,owner}') || '/' || (evidence_json #>> '{repo,name}')
       ))) IS TRUE
    ELSE evidence_json ->> 'kind' IS DISTINCT FROM 'test'
    END
  ),
  ADD CONSTRAINT sentinel_digest_evidence CHECK (
    (kind::text = 'digest') = ((evidence_json ->> 'kind') IS NOT DISTINCT FROM 'digest')
  );

CREATE TYPE sentinel_outcome AS ENUM (
  'completed',
  'not_planned'
);

CREATE TABLE sentinel_outcomes (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  fingerprint sentinel_fingerprint NOT NULL
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  outcome sentinel_outcome NOT NULL,
  happened_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT sentinel_outcomes_happened_at_finite CHECK (isfinite(happened_at))
);

CREATE INDEX sentinel_outcomes_by_fingerprint
  ON sentinel_outcomes (fingerprint, happened_at DESC, id DESC);

CREATE INDEX sentinel_outcomes_by_happened
  ON sentinel_outcomes (happened_at DESC, id DESC);

CREATE FUNCTION sentinel_outcome_of(state sentinel_finding_state) RETURNS sentinel_outcome
LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE state
    WHEN 'closed_completed' THEN 'completed'::sentinel_outcome
    WHEN 'closed_not_planned' THEN 'not_planned'::sentinel_outcome
  END
$$;

CREATE FUNCTION sentinel_findings_outcome() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    IF OLD.state = NEW.state THEN
      RETURN NULL;
    END IF;
  END IF;
  IF sentinel_outcome_of(NEW.state) IS NOT NULL THEN
    INSERT INTO sentinel_outcomes (fingerprint, outcome, happened_at)
    VALUES (
      NEW.fingerprint,
      sentinel_outcome_of(NEW.state),
      LEAST(NEW.issue_updated_at, NEW.updated_at)
    );
  END IF;
  RETURN NULL;
END
$$;

CREATE TRIGGER sentinel_findings_outcome AFTER INSERT OR UPDATE OF state ON sentinel_findings
  FOR EACH ROW EXECUTE FUNCTION sentinel_findings_outcome();

CREATE TABLE sentinel_daily_sightings (
  fingerprint sentinel_fingerprint NOT NULL
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  day DATE NOT NULL,
  sightings positive_integer NOT NULL,
  PRIMARY KEY (fingerprint, day)
);

CREATE INDEX sentinel_daily_sightings_by_day ON sentinel_daily_sightings (day);

CREATE FUNCTION sentinel_sightings_count_day() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO sentinel_daily_sightings AS days (fingerprint, day, sightings)
  VALUES (NEW.fingerprint, (NEW.seen_at AT TIME ZONE 'UTC')::date, 1)
  ON CONFLICT (fingerprint, day) DO UPDATE SET sightings = days.sightings + 1;
  RETURN NULL;
END
$$;

CREATE TRIGGER sentinel_sightings_count_day AFTER INSERT ON sentinel_sightings
  FOR EACH ROW EXECUTE FUNCTION sentinel_sightings_count_day();

CREATE TYPE sentinel_change_status AS ENUM (
  'suggested',
  'accepted',
  'rejected',
  'reverted',
  'withdrawn'
);

CREATE TABLE sentinel_changes (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  key non_empty_text NOT NULL,
  proposal_json JSONB NOT NULL,
  status sentinel_change_status NOT NULL,
  suggested_at TIMESTAMPTZ NOT NULL,
  decided_at TIMESTAMPTZ,
  reverted_at TIMESTAMPTZ,
  CONSTRAINT sentinel_changes_proposal_object CHECK (
    jsonb_typeof(proposal_json) = 'object' AND jsonb_typeof(proposal_json -> 'change') = 'object'
  ),
  CONSTRAINT sentinel_changes_timestamps CHECK (
    isfinite(suggested_at)
    AND (decided_at IS NULL OR (isfinite(decided_at) AND decided_at >= suggested_at))
    AND (reverted_at IS NULL OR (isfinite(reverted_at) AND reverted_at >= decided_at))
  ),
  CONSTRAINT sentinel_changes_state_machine CHECK (
    CASE status
      WHEN 'suggested' THEN decided_at IS NULL AND reverted_at IS NULL
      WHEN 'accepted' THEN decided_at IS NOT NULL AND reverted_at IS NULL
      WHEN 'rejected' THEN decided_at IS NOT NULL AND reverted_at IS NULL
      WHEN 'reverted' THEN decided_at IS NOT NULL AND reverted_at IS NOT NULL
      WHEN 'withdrawn' THEN decided_at IS NOT NULL AND reverted_at IS NULL
      ELSE FALSE
    END
  )
);

CREATE UNIQUE INDEX sentinel_changes_one_suggested_per_key
  ON sentinel_changes (key) WHERE status = 'suggested';

CREATE INDEX sentinel_changes_by_status
  ON sentinel_changes (status, suggested_at DESC, id DESC);

ALTER TABLE sentinel_control
  ADD COLUMN scorecard_json JSONB,
  ADD CONSTRAINT sentinel_control_scorecard_object CHECK (
    scorecard_json IS NULL OR jsonb_typeof(scorecard_json) = 'object'
  );

ALTER TABLE analyses
  ADD COLUMN fix_title insight_title,
  ADD COLUMN fix_brief analyst_prose,
  ADD CONSTRAINT analyses_fix_of_a_finding CHECK (
    (fix_title IS NULL) = (fix_brief IS NULL)
    AND (fix_title IS NULL OR (finding_fingerprint IS NOT NULL AND summary IS NOT NULL))
  );

ALTER TABLE sentinel_findings ADD COLUMN active_since TIMESTAMPTZ;

CREATE FUNCTION sentinel_findings_active_since() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    NEW.active_since = NEW.first_seen;
    NEW.stopped = FALSE;
    NEW.came_back_at = '{}';
    RETURN NEW;
  END IF;
  IF NEW.last_seen > OLD.last_seen
    AND (
      (OLD.stopped AND NEW.absent_sweeps = 0)
      OR OLD.absent_sweeps >= 3
      OR NEW.last_seen - OLD.last_seen > CASE
        WHEN OLD.state IN ('held', 'open', 'quiet', 'closed_completed') THEN INTERVAL '24 hours'
        ELSE INTERVAL '3 hours'
      END
    )
  THEN
    NEW.active_since = NEW.last_seen;
  END IF;
  IF NEW.last_seen > OLD.last_seen AND OLD.stopped AND NEW.absent_sweeps = 0 THEN
    NEW.came_back_at = ARRAY(
      SELECT earlier.at
      FROM unnest(OLD.came_back_at) AS earlier (at)
      WHERE earlier.at > NEW.last_seen - INTERVAL '7 days'
      ORDER BY earlier.at
    ) || NEW.last_seen;
  END IF;
  IF NEW.absent_sweeps = 0 THEN
    NEW.stopped = FALSE;
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER sentinel_findings_active_since
  BEFORE INSERT OR UPDATE OF last_seen ON sentinel_findings
  FOR EACH ROW EXECUTE FUNCTION sentinel_findings_active_since();

ALTER TABLE sentinel_findings
  ALTER COLUMN active_since SET NOT NULL,
  ADD CONSTRAINT sentinel_findings_active_since_finite CHECK (isfinite(active_since));

CREATE TABLE sentinel_explanations (
  fingerprint sentinel_fingerprint PRIMARY KEY
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  explanation_json JSONB NOT NULL,
  explained_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT sentinel_explanations_object CHECK (jsonb_typeof(explanation_json) = 'object'),
  CONSTRAINT sentinel_explanations_length CHECK (octet_length(explanation_json::text) <= 262144),
  CONSTRAINT sentinel_explanations_at_finite CHECK (isfinite(explained_at))
);

ALTER TABLE analyses
  ADD COLUMN solutions_json JSONB,
  ADD CONSTRAINT analyses_solutions_of_a_finding CHECK (
    solutions_json IS NULL
    OR (
      jsonb_typeof(solutions_json) = 'array'
      AND jsonb_array_length(solutions_json) BETWEEN 1 AND 3
      AND octet_length(solutions_json::text) <= 262144
      AND finding_fingerprint IS NOT NULL
      AND summary IS NOT NULL
      AND fix_title IS NULL
    )
  );

ALTER TABLE suggestion_options
  ADD COLUMN impact_level suggestion_level,
  ADD COLUMN scope_level suggestion_level;

CREATE TYPE insight_dismissal AS ENUM (
  'wrong',
  'known',
  'not_worth_it'
);

CREATE TYPE better_direction AS ENUM (
  'lower',
  'higher'
);

CREATE TYPE analyst_insight_outcome AS ENUM (
  'improved',
  'no_change',
  'worse',
  'unclear'
);

ALTER TABLE probe_proposals
  ADD COLUMN points_json JSONB,
  ADD COLUMN decided_at TIMESTAMPTZ,
  ADD COLUMN reject_reason analyst_prose,
  ADD COLUMN probe_id BIGINT REFERENCES project_probes (id) ON DELETE SET NULL,
  ADD CONSTRAINT probe_proposals_points_array CHECK (
    points_json IS NULL OR jsonb_typeof(points_json) = 'array'
  ),
  ADD CONSTRAINT probe_proposals_decided_once CHECK (
    CASE
      WHEN decided_at IS NULL THEN reject_reason IS NULL AND probe_id IS NULL
      ELSE reject_reason IS NULL OR probe_id IS NULL
    END
  ),
  ADD CONSTRAINT probe_proposals_decided_at_valid CHECK (
    decided_at IS NULL OR decided_at >= created_at AND isfinite(decided_at)
  );

CREATE UNIQUE INDEX probe_proposals_project_name_unique ON probe_proposals (project_id, name)
  WHERE decided_at IS NULL;

CREATE INDEX probe_proposals_by_project ON probe_proposals (project_id, id DESC);

CREATE INDEX probe_proposals_by_probe ON probe_proposals (probe_id) WHERE probe_id IS NOT NULL;

CREATE FUNCTION probe_proposals_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (to_jsonb(NEW) - ARRAY['decided_at', 'reject_reason', 'probe_id'])
    IS DISTINCT FROM (to_jsonb(OLD) - ARRAY['decided_at', 'reject_reason', 'probe_id']) THEN
    RAISE EXCEPTION 'what an agent proposed is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'probe_proposals_transitions';
  END IF;
  IF OLD.decided_at IS NOT NULL
    AND ((NEW.decided_at, NEW.reject_reason) IS DISTINCT FROM (OLD.decided_at, OLD.reject_reason)
      OR NEW.probe_id IS NOT NULL AND NEW.probe_id IS DISTINCT FROM OLD.probe_id) THEN
    RAISE EXCEPTION 'a proposed probe is answered once'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'probe_proposals_transitions';
  END IF;
  IF OLD.decided_at IS NULL AND NEW.decided_at IS NOT NULL
    AND NEW.reject_reason IS NULL AND NEW.probe_id IS NULL THEN
    RAISE EXCEPTION 'an answer names the probe it made, or why there is none'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'probe_proposals_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER probe_proposals_transitions BEFORE UPDATE ON probe_proposals
  FOR EACH ROW EXECUTE FUNCTION probe_proposals_transitions();

ALTER TABLE analyst_insight_evidence
  ADD COLUMN feed_id BIGINT REFERENCES data_source_feeds (id) ON DELETE SET NULL,
  ADD COLUMN scoped_query observability_probe_query,
  ADD COLUMN labels_json JSONB,
  ADD COLUMN points_json JSONB,
  ADD CONSTRAINT analyst_insight_evidence_labels_object CHECK (
    labels_json IS NULL OR jsonb_typeof(labels_json) = 'object'
  ),
  ADD CONSTRAINT analyst_insight_evidence_points_array CHECK (
    points_json IS NULL OR jsonb_typeof(points_json) = 'array'
  );

CREATE INDEX analyst_insight_evidence_by_feed ON analyst_insight_evidence (feed_id)
  WHERE feed_id IS NOT NULL;

CREATE TABLE analyst_insight_options (
  insight_id BIGINT NOT NULL REFERENCES analyst_insights (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  title insight_title NOT NULL,
  summary analyst_prose NOT NULL,
  impact analyst_prose NOT NULL,
  scope analyst_prose NOT NULL,
  risk analyst_prose NOT NULL,
  risk_level suggestion_level NOT NULL,
  brief loop_text NOT NULL,
  PRIMARY KEY (insight_id, position),
  CONSTRAINT analyst_insight_options_at_most_three CHECK (position <= 2)
);

ALTER TABLE analyst_insights
  ADD COLUMN importance analyst_prose,
  ADD COLUMN confidence suggestion_level,
  ADD COLUMN recommended_position non_negative_smallint,
  ADD COLUMN tracked_position non_negative_smallint,
  ADD COLUMN tracked_better better_direction,
  ADD COLUMN dismissed_at TIMESTAMPTZ,
  ADD COLUMN dismissal insight_dismissal,
  ADD COLUMN dismiss_note analyst_prose,
  ADD COLUMN handoff_until TIMESTAMPTZ,
  ADD COLUMN chosen_position non_negative_smallint,
  ADD COLUMN issue_number positive_integer,
  ADD COLUMN issue_url github_issue_url,
  ADD COLUMN filed_at TIMESTAMPTZ,
  ADD COLUMN issue_closed_at TIMESTAMPTZ,
  ADD COLUMN measure_after TIMESTAMPTZ,
  ADD COLUMN measured_at TIMESTAMPTZ,
  ADD COLUMN outcome analyst_insight_outcome,
  ADD COLUMN outcome_value DOUBLE PRECISION,
  ADD COLUMN outcome_window_start TIMESTAMPTZ,
  ADD COLUMN outcome_window_end TIMESTAMPTZ,
  ADD COLUMN outcome_points_json JSONB,
  ADD CONSTRAINT analyst_insights_recommended_fkey FOREIGN KEY (id, recommended_position)
    REFERENCES analyst_insight_options (insight_id, position)
    DEFERRABLE INITIALLY DEFERRED,
  ADD CONSTRAINT analyst_insights_chosen_fkey FOREIGN KEY (id, chosen_position)
    REFERENCES analyst_insight_options (insight_id, position),
  ADD CONSTRAINT analyst_insights_tracked_fkey FOREIGN KEY (id, tracked_position)
    REFERENCES analyst_insight_evidence (insight_id, position)
    DEFERRABLE INITIALLY DEFERRED,
  ADD CONSTRAINT analyst_insights_reviewable CHECK (
    (importance IS NULL) = (confidence IS NULL)
    AND (importance IS NULL) = (recommended_position IS NULL)
    AND (tracked_position IS NULL) = (tracked_better IS NULL)
  ),
  ADD CONSTRAINT analyst_insights_state_machine CHECK (
    (dismissed_at IS NULL) = (dismissal IS NULL)
    AND (dismiss_note IS NULL OR dismissal IS NOT NULL)
    AND (issue_number IS NULL) = (issue_url IS NULL)
    AND (issue_number IS NULL) = (filed_at IS NULL)
    AND (issue_number IS NULL OR dismissed_at IS NULL)
    AND (handoff_until IS NULL OR issue_number IS NULL AND dismissed_at IS NULL)
    AND (chosen_position IS NULL OR issue_number IS NOT NULL)
    AND (issue_closed_at IS NULL OR issue_number IS NOT NULL)
    AND (measure_after IS NULL OR issue_closed_at IS NOT NULL AND tracked_position IS NOT NULL)
    AND (outcome IS NULL OR issue_closed_at IS NOT NULL AND tracked_position IS NOT NULL)
  ),
  ADD CONSTRAINT analyst_insights_outcome_measured CHECK (
    (outcome IS NULL) = (measured_at IS NULL)
    AND (outcome IS NULL) = (outcome_window_start IS NULL)
    AND (outcome IS NULL) = (outcome_window_end IS NULL)
    AND (outcome IS NULL) = (outcome_points_json IS NULL)
    AND (outcome IS NOT NULL OR outcome_value IS NULL)
    AND (outcome IS NULL OR outcome = 'unclear' OR outcome_value IS NOT NULL)
    AND (
      outcome_value IS NULL
      OR outcome_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
    )
    AND (outcome_points_json IS NULL OR jsonb_typeof(outcome_points_json) = 'array')
  ),
  ADD CONSTRAINT analyst_insights_times_valid CHECK (
    (dismissed_at IS NULL OR dismissed_at >= created_at AND isfinite(dismissed_at))
    AND (handoff_until IS NULL OR isfinite(handoff_until))
    AND (filed_at IS NULL OR filed_at >= created_at AND isfinite(filed_at))
    AND (issue_closed_at IS NULL OR isfinite(issue_closed_at))
    AND (measure_after IS NULL OR isfinite(measure_after))
    AND (measured_at IS NULL OR measured_at >= outcome_window_end AND isfinite(measured_at))
    AND (outcome_window_start IS NULL OR outcome_window_start < outcome_window_end
      AND isfinite(outcome_window_start))
  );

CREATE UNIQUE INDEX analyst_insights_fingerprint_unique
  ON analyst_insights (project_id, fingerprint_sha256)
  WHERE dismissed_at IS NULL AND outcome IS NULL;

CREATE INDEX analyst_insights_by_project ON analyst_insights (project_id, id DESC);

CREATE INDEX analyst_insights_filed ON analyst_insights (id)
  WHERE issue_number IS NOT NULL AND issue_closed_at IS NULL;

CREATE INDEX analyst_insights_to_measure ON analyst_insights (measure_after)
  WHERE measure_after IS NOT NULL;

CREATE FUNCTION analyst_insights_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.id, NEW.public_id, NEW.analysis_id, NEW.project_id, NEW.severity, NEW.title,
      NEW.summary, NEW.action, NEW.fingerprint_sha256, NEW.created_at, NEW.importance,
      NEW.confidence, NEW.recommended_position, NEW.tracked_position, NEW.tracked_better)
    IS DISTINCT FROM
     (OLD.id, OLD.public_id, OLD.analysis_id, OLD.project_id, OLD.severity, OLD.title,
      OLD.summary, OLD.action, OLD.fingerprint_sha256, OLD.created_at, OLD.importance,
      OLD.confidence, OLD.recommended_position, OLD.tracked_position, OLD.tracked_better) THEN
    RAISE EXCEPTION 'what an agent found is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  IF OLD.dismissed_at IS NOT NULL THEN
    RAISE EXCEPTION 'a dismissed insight never changes'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  IF OLD.issue_number IS NOT NULL
    AND (NEW.issue_number, NEW.issue_url, NEW.chosen_position, NEW.filed_at)
      IS DISTINCT FROM (OLD.issue_number, OLD.issue_url, OLD.chosen_position, OLD.filed_at) THEN
    RAISE EXCEPTION 'the issue of an insight is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  IF OLD.issue_closed_at IS NOT NULL
    AND NEW.issue_closed_at IS DISTINCT FROM OLD.issue_closed_at THEN
    RAISE EXCEPTION 'the end of an issue is recorded once'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  IF OLD.outcome IS NOT NULL AND NEW.outcome IS NULL THEN
    RAISE EXCEPTION 'a measured insight stays measured'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyst_insights_transitions BEFORE UPDATE ON analyst_insights
  FOR EACH ROW EXECUTE FUNCTION analyst_insights_transitions();

CREATE TABLE job_log_reads (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  token_id BIGINT NOT NULL REFERENCES mcp_tokens (id) ON DELETE CASCADE,
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  start_byte non_negative_bigint NOT NULL,
  end_byte non_negative_bigint NOT NULL,
  read_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT job_log_reads_range_valid CHECK (start_byte < end_byte),
  CONSTRAINT job_log_reads_read_at_finite CHECK (isfinite(read_at))
);

CREATE INDEX job_log_reads_by_token ON job_log_reads (token_id, id);

CREATE INDEX job_log_reads_by_job ON job_log_reads (job_id);

CREATE INDEX job_log_reads_by_read_at ON job_log_reads (read_at);

CREATE TYPE metric_goal AS ENUM (
  'lower',
  'higher'
);

ALTER TABLE suggestion_signals ADD COLUMN goal metric_goal;

ALTER TABLE integration_reads
  ALTER COLUMN token_id DROP NOT NULL,
  ADD COLUMN fix_watch_id BIGINT REFERENCES fix_watches (id) ON DELETE CASCADE,
  ADD CONSTRAINT integration_reads_one_asker CHECK (num_nonnulls(token_id, fix_watch_id) = 1);

CREATE INDEX integration_reads_by_fix_watch
  ON integration_reads (fix_watch_id) WHERE fix_watch_id IS NOT NULL;

ALTER TABLE sentinel_actions
  ADD COLUMN grade inbox_grade,
  ADD CONSTRAINT sentinel_actions_grade_of_suggestion CHECK (
    grade IS NULL OR kind IN ('open', 'comment', 'reopen')
  ),
  ADD CONSTRAINT sentinel_actions_state_machine CHECK (
    CASE status
      WHEN 'recorded' THEN
        kind::TEXT IN ('keep', 'hold', 'mute', 'snooze', 'unmute')
        AND completed_at IS NOT NULL
        AND payload_json IS NULL
        AND error_message IS NULL
      WHEN 'suggested' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet')
        AND completed_at IS NULL
        AND payload_json IS NOT NULL
        AND error_message IS NULL
      WHEN 'withdrawn' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet')
        AND completed_at IS NOT NULL
        AND payload_json IS NOT NULL
        AND error_message IS NULL
        AND reason IS NOT NULL
      WHEN 'enqueued' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet', 'file_issue')
        AND completed_at IS NULL
        AND payload_json IS NOT NULL
      WHEN 'succeeded' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet', 'file_issue')
        AND completed_at IS NOT NULL
        AND error_message IS NULL
        AND issue_repo IS NOT NULL
      WHEN 'failed' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet', 'file_issue')
        AND completed_at IS NOT NULL
        AND error_message IS NOT NULL
      ELSE FALSE
    END
  );

ALTER TABLE source_checks
  DROP CONSTRAINT source_checks_insights_only,
  ADD COLUMN report_json JSONB,
  ADD CONSTRAINT source_checks_report_of_a_sweep CHECK (
    (report_json IS NOT NULL) = (source = 'sentinel' AND checked_at IS NOT NULL)
  ),
  ADD CONSTRAINT source_checks_report_object CHECK (
    jsonb_typeof(report_json) = 'object' AND octet_length(report_json::text) <= 4194304
  );

ALTER TABLE sentinel_findings
  ADD COLUMN stopped BOOLEAN,
  ADD COLUMN came_back_at TIMESTAMPTZ[];

ALTER TABLE sentinel_findings
  ALTER COLUMN stopped SET NOT NULL,
  ALTER COLUMN came_back_at SET NOT NULL,
  ADD CONSTRAINT sentinel_findings_stopped_was_missed CHECK (NOT stopped OR absent_sweeps > 0),
  ADD CONSTRAINT sentinel_findings_came_back_at_bounded CHECK (
    cardinality(came_back_at) <= 200 AND array_position(came_back_at, NULL) IS NULL
  );

CREATE INDEX sentinel_findings_by_project_slug
  ON sentinel_findings (
    (evidence_json ->> 'project_slug'),
    severity DESC,
    first_seen ASC,
    fingerprint ASC
  )
  WHERE state IN ('held', 'open');

CREATE TYPE due_project_finding AS (
  project_id BIGINT,
  fingerprint sentinel_fingerprint,
  first_seen TIMESTAMPTZ,
  severity sentinel_severity
);

CREATE FUNCTION list_findings_never_analyzed_for_projects(
  target_project_ids BIGINT[],
  target_project_slugs ci_slug[],
  target_cutoffs TIMESTAMPTZ[],
  per_project_limit positive_integer
) RETURNS SETOF due_project_finding LANGUAGE plpgsql STABLE AS $$
BEGIN
  IF target_project_ids IS NULL
    OR target_project_slugs IS NULL
    OR target_cutoffs IS NULL
    OR per_project_limit IS NULL
  THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects arguments must not be null'
      USING ERRCODE = 'null_value_not_allowed';
  END IF;

  IF coalesce(array_ndims(target_project_ids), 1) <> 1
    OR coalesce(array_ndims(target_project_slugs), 1) <> 1
    OR coalesce(array_ndims(target_cutoffs), 1) <> 1
  THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects arrays must be one-dimensional'
      USING ERRCODE = 'array_subscript_error';
  END IF;

  IF cardinality(target_project_ids) <> cardinality(target_project_slugs)
    OR cardinality(target_project_ids) <> cardinality(target_cutoffs)
  THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects arrays must have equal length'
      USING ERRCODE = 'array_subscript_error';
  END IF;

  IF array_position(target_project_ids, NULL::bigint) IS NOT NULL
    OR array_position(target_project_slugs, NULL::ci_slug) IS NOT NULL
    OR array_position(target_cutoffs, NULL::timestamptz) IS NOT NULL
  THEN
    RAISE EXCEPTION
      'list_findings_never_analyzed_for_projects arrays must not contain null elements'
      USING ERRCODE = 'null_value_not_allowed';
  END IF;

  IF EXISTS (
    SELECT 1 FROM unnest(target_cutoffs) AS c(at) WHERE NOT isfinite(c.at)
  ) THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects cutoffs must be finite'
      USING ERRCODE = 'invalid_parameter_value';
  END IF;

  IF (SELECT count(DISTINCT id) FROM unnest(target_project_ids) AS t(id))
      <> cardinality(target_project_ids)
    OR (SELECT count(DISTINCT slug) FROM unnest(target_project_slugs) AS t(slug))
      <> cardinality(target_project_slugs)
  THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects targets must be unique'
      USING ERRCODE = 'invalid_parameter_value';
  END IF;

  RETURN QUERY
  WITH targets AS (
    SELECT project_id, project_slug, cutoff
    FROM unnest(target_project_ids, target_project_slugs, target_cutoffs)
      AS t(project_id, project_slug, cutoff)
  )
  SELECT
    t.project_id,
    f.fingerprint,
    f.first_seen,
    f.severity
  FROM targets AS t
  CROSS JOIN LATERAL (
    SELECT sf.fingerprint, sf.first_seen, sf.severity
    FROM sentinel_findings AS sf
    WHERE (sf.evidence_json ->> 'project_slug') = t.project_slug::text
      AND sf.first_seen >= t.cutoff
      AND sf.state IN ('held', 'open')
      AND NOT EXISTS (
        SELECT 1
        FROM analyses AS a
        WHERE a.finding_fingerprint = sf.fingerprint
      )
    ORDER BY sf.severity DESC, sf.first_seen ASC, sf.fingerprint ASC
    LIMIT per_project_limit
  ) AS f
  ORDER BY f.severity DESC, f.first_seen ASC, f.fingerprint ASC;
END
$$;

CREATE TYPE context_file_status AS ENUM (
  'loaded',
  'missing',
  'oversized',
  'unreadable'
);

CREATE DOMAIN context_file_path AS non_empty_text
  CONSTRAINT context_file_path_valid CHECK (
    octet_length(VALUE) <= 256
    AND VALUE ~ '^[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*$'
    AND VALUE !~ '(^|/)\.\.?($|/)'
  );

ALTER TABLE project_context_items
  ADD COLUMN file_path context_file_path,
  ADD COLUMN as_instruction tautology,
  ADD CONSTRAINT project_context_items_fields_by_kind CHECK (
    CASE kind::TEXT
      WHEN 'link' THEN url IS NOT NULL AND file_path IS NULL AND as_instruction IS NULL
      WHEN 'note' THEN url IS NULL AND body IS NOT NULL AND file_path IS NULL
        AND as_instruction IS NULL
      WHEN 'instruction' THEN url IS NULL AND body IS NOT NULL AND file_path IS NULL
        AND as_instruction IS NULL
      WHEN 'design_system' THEN url IS NOT NULL AND body IS NOT NULL AND file_path IS NULL
        AND as_instruction IS NULL
      WHEN 'repo_file' THEN url IS NULL AND file_path IS NOT NULL
      ELSE FALSE
    END
  );

CREATE TABLE analysis_context_files (
  analysis_id BIGINT NOT NULL REFERENCES analyses (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  title loop_name NOT NULL,
  file_path context_file_path NOT NULL,
  commit_sha git_commit,
  byte_len non_negative_integer,
  status context_file_status NOT NULL,
  PRIMARY KEY (analysis_id, position),
  CONSTRAINT analysis_context_files_position_bounded CHECK (position < 20),
  CONSTRAINT analysis_context_files_fields_by_status CHECK (
    CASE status
      WHEN 'loaded' THEN commit_sha IS NOT NULL AND byte_len IS NOT NULL AND byte_len <= 32768
      WHEN 'missing' THEN commit_sha IS NOT NULL AND byte_len IS NULL
      WHEN 'oversized' THEN commit_sha IS NOT NULL AND (byte_len IS NULL OR byte_len > 32768)
      WHEN 'unreadable' THEN byte_len IS NULL
      ELSE FALSE
    END
  )
);

CREATE FUNCTION analyses_without_tour() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  NEW.tour_json := '[]'::JSONB;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyses_without_tour BEFORE INSERT ON analyses
  FOR EACH ROW WHEN (NEW.kind IN ('observe', 'investigate') AND NEW.tour_json IS NULL)
  EXECUTE FUNCTION analyses_without_tour();

LOCK TABLE fix_watches IN ACCESS EXCLUSIVE MODE;
CREATE TEMP TABLE saved_fix_watches ON COMMIT DROP AS TABLE fix_watches;

DROP TRIGGER fix_watches_plan_immutable ON fix_watches;

ALTER TABLE fix_watches
  DROP COLUMN insight_id,
  DROP COLUMN solution,
  DROP COLUMN plan_json,
  DROP COLUMN started_at,
  DROP COLUMN admin_user_id,
  DROP COLUMN state,
  DROP COLUMN next_look_at,
  DROP COLUMN asked_at,
  DROP COLUMN stuck_reason,
  DROP COLUMN pull_request_number,
  DROP COLUMN merge_commit,
  DROP COLUMN merged_at,
  DROP COLUMN round,
  DROP COLUMN deployed_at,
  DROP COLUMN deployed_version,
  DROP COLUMN verdict,
  DROP COLUMN verdict_reason,
  DROP COLUMN judged_at,
  DROP COLUMN overruled_verdict,
  DROP COLUMN overruled_at;

ALTER TABLE fix_watches
  ADD COLUMN finding_fingerprint sentinel_fingerprint
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  ADD COLUMN insight_id BIGINT REFERENCES insights (id) ON DELETE CASCADE,
  ADD COLUMN suggestion_id BIGINT REFERENCES suggestions (id) ON DELETE CASCADE,
  ADD COLUMN solution non_empty_text,
  ADD COLUMN plan_json JSONB,
  ADD COLUMN started_at TIMESTAMPTZ,
  ADD COLUMN admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT,
  ADD COLUMN state fix_watch_state,
  ADD COLUMN next_look_at TIMESTAMPTZ,
  ADD COLUMN asked_at TIMESTAMPTZ,
  ADD COLUMN stuck_reason non_empty_text,
  ADD COLUMN pull_request_number positive_integer,
  ADD COLUMN merge_commit git_commit,
  ADD COLUMN merged_at TIMESTAMPTZ,
  ADD COLUMN round non_negative_smallint,
  ADD COLUMN deployed_at TIMESTAMPTZ,
  ADD COLUMN deployed_version running_version,
  ADD COLUMN verdict fix_verdict,
  ADD COLUMN verdict_reason non_empty_text,
  ADD COLUMN judged_at TIMESTAMPTZ,
  ADD COLUMN overruled_verdict fix_verdict,
  ADD COLUMN overruled_at TIMESTAMPTZ;

UPDATE fix_watches AS target
SET insight_id = saved.insight_id,
    solution = saved.solution,
    plan_json = saved.plan_json,
    started_at = saved.started_at,
    admin_user_id = saved.admin_user_id,
    state = saved.state,
    next_look_at = saved.next_look_at,
    asked_at = saved.asked_at,
    stuck_reason = saved.stuck_reason,
    pull_request_number = saved.pull_request_number,
    merge_commit = saved.merge_commit,
    merged_at = saved.merged_at,
    round = saved.round,
    deployed_at = saved.deployed_at,
    deployed_version = saved.deployed_version,
    verdict = saved.verdict,
    verdict_reason = saved.verdict_reason,
    judged_at = saved.judged_at,
    overruled_verdict = saved.overruled_verdict,
    overruled_at = saved.overruled_at
FROM saved_fix_watches AS saved WHERE target.id = saved.id;

ALTER TABLE fix_watches
  ALTER COLUMN plan_json SET NOT NULL,
  ALTER COLUMN started_at SET NOT NULL,
  ALTER COLUMN state SET NOT NULL,
  ALTER COLUMN next_look_at SET NOT NULL,
  ALTER COLUMN round SET NOT NULL,
  ADD CONSTRAINT fix_watches_one_item CHECK (
    num_nonnulls(finding_fingerprint, insight_id, suggestion_id) = 1
  ),
  ADD CONSTRAINT fix_watches_plan_object CHECK (
    jsonb_typeof(plan_json) = 'object' AND octet_length(plan_json::text) <= 131072
  ),
  ADD CONSTRAINT fix_watches_solution_length CHECK (octet_length(solution) <= 4096),
  ADD CONSTRAINT fix_watches_reasons_length CHECK (
    octet_length(stuck_reason) <= 4096 AND octet_length(verdict_reason) <= 4096
  ),
  ADD CONSTRAINT fix_watches_merge_is_whole CHECK (
    num_nonnulls(pull_request_number, merged_at) IN (0, 2)
    AND (merge_commit IS NULL OR merged_at IS NOT NULL)
  ),
  ADD CONSTRAINT fix_watches_state_machine CHECK (
    CASE state
      WHEN 'waiting' THEN deployed_at IS NULL AND deployed_version IS NULL
      WHEN 'watching' THEN deployed_at IS NOT NULL AND round > 0 AND stuck_reason IS NULL
      WHEN 'judged' THEN stuck_reason IS NULL
    END
  ),
  ADD CONSTRAINT fix_watches_version_of_a_deploy CHECK (
    deployed_version IS NULL OR deployed_at IS NOT NULL
  ),
  ADD CONSTRAINT fix_watches_only_open_ones_are_asked CHECK (
    state <> 'judged' OR asked_at IS NULL
  ),
  ADD CONSTRAINT fix_watches_judged_has_verdict CHECK (
    (state = 'judged') = (verdict IS NOT NULL)
    AND num_nonnulls(verdict, verdict_reason, judged_at) IN (0, 3)
  ),
  ADD CONSTRAINT fix_watches_only_verdicts_are_overruled CHECK (
    num_nonnulls(overruled_verdict, overruled_at) IN (0, 2)
    AND (overruled_verdict IS NULL OR verdict IS NOT NULL)
  ),
  ADD CONSTRAINT fix_watches_times_finite CHECK (
    isfinite(started_at)
    AND isfinite(next_look_at)
    AND (asked_at IS NULL OR isfinite(asked_at))
    AND (merged_at IS NULL OR isfinite(merged_at))
    AND (deployed_at IS NULL OR isfinite(deployed_at))
    AND (judged_at IS NULL OR isfinite(judged_at))
    AND (overruled_at IS NULL OR isfinite(overruled_at))
  );

CREATE TRIGGER fix_watches_plan_immutable BEFORE UPDATE ON fix_watches
  FOR EACH ROW
  WHEN (
    OLD.plan_json IS DISTINCT FROM NEW.plan_json
    OR OLD.solution IS DISTINCT FROM NEW.solution
    OR OLD.started_at IS DISTINCT FROM NEW.started_at
    OR OLD.finding_fingerprint IS DISTINCT FROM NEW.finding_fingerprint
    OR OLD.insight_id IS DISTINCT FROM NEW.insight_id
    OR OLD.suggestion_id IS DISTINCT FROM NEW.suggestion_id
  )
  EXECUTE FUNCTION fix_watches_plan_immutable();

CREATE UNIQUE INDEX fix_watches_one_open_per_finding
  ON fix_watches (finding_fingerprint)
  WHERE finding_fingerprint IS NOT NULL AND state <> 'judged';

CREATE UNIQUE INDEX fix_watches_one_open_per_insight
  ON fix_watches (insight_id) WHERE insight_id IS NOT NULL AND state <> 'judged';

CREATE UNIQUE INDEX fix_watches_one_open_per_suggestion
  ON fix_watches (suggestion_id) WHERE suggestion_id IS NOT NULL AND state <> 'judged';

CREATE INDEX fix_watches_by_finding
  ON fix_watches (finding_fingerprint, id DESC) WHERE finding_fingerprint IS NOT NULL;

CREATE INDEX fix_watches_by_insight
  ON fix_watches (insight_id, id DESC) WHERE insight_id IS NOT NULL;

CREATE INDEX fix_watches_by_suggestion
  ON fix_watches (suggestion_id, id DESC) WHERE suggestion_id IS NOT NULL;

CREATE INDEX fix_watches_due ON fix_watches (next_look_at) WHERE state <> 'judged';

CREATE INDEX fix_watches_by_admin
  ON fix_watches (admin_user_id) WHERE admin_user_id IS NOT NULL;

LOCK TABLE inbox_deeds IN ACCESS EXCLUSIVE MODE;
CREATE TEMP TABLE saved_inbox_deeds ON COMMIT DROP AS TABLE inbox_deeds;

ALTER TABLE inbox_deeds
  DROP COLUMN insight_id,
  DROP COLUMN deed,
  DROP COLUMN archive_reason,
  DROP COLUMN note,
  DROP COLUMN admin_user_id,
  DROP COLUMN at;

ALTER TABLE inbox_deeds
  ADD COLUMN finding_fingerprint sentinel_fingerprint
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  ADD COLUMN insight_id BIGINT REFERENCES insights (id) ON DELETE CASCADE,
  ADD COLUMN suggestion_id BIGINT REFERENCES suggestions (id) ON DELETE CASCADE,
  ADD COLUMN deed inbox_deed,
  ADD COLUMN archive_reason archive_reason,
  ADD COLUMN note non_empty_text,
  ADD COLUMN admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT,
  ADD COLUMN at TIMESTAMPTZ;

UPDATE inbox_deeds AS target
SET insight_id = saved.insight_id,
    deed = saved.deed,
    archive_reason = saved.archive_reason,
    note = saved.note,
    admin_user_id = saved.admin_user_id,
    at = saved.at
FROM saved_inbox_deeds AS saved WHERE target.id = saved.id;

ALTER TABLE inbox_deeds
  ALTER COLUMN deed SET NOT NULL,
  ALTER COLUMN at SET NOT NULL,
  ADD CONSTRAINT inbox_deeds_one_item CHECK (
    num_nonnulls(finding_fingerprint, insight_id, suggestion_id) = 1
  ),
  ADD CONSTRAINT inbox_deeds_reason_of_archive CHECK (
    (deed = 'archive') = (archive_reason IS NOT NULL)
  ),
  ADD CONSTRAINT inbox_deeds_note_length CHECK (octet_length(note) <= 4096),
  ADD CONSTRAINT inbox_deeds_at_finite CHECK (isfinite(at));

CREATE INDEX inbox_deeds_by_finding
  ON inbox_deeds (finding_fingerprint, id DESC) WHERE finding_fingerprint IS NOT NULL;

CREATE INDEX inbox_deeds_by_insight
  ON inbox_deeds (insight_id, id DESC) WHERE insight_id IS NOT NULL;

CREATE INDEX inbox_deeds_by_suggestion
  ON inbox_deeds (suggestion_id, id DESC) WHERE suggestion_id IS NOT NULL;

CREATE INDEX inbox_deeds_by_admin
  ON inbox_deeds (admin_user_id) WHERE admin_user_id IS NOT NULL;

LOCK TABLE inbox_regrades IN ACCESS EXCLUSIVE MODE;
CREATE TEMP TABLE saved_inbox_regrades ON COMMIT DROP AS TABLE inbox_regrades;

ALTER TABLE inbox_regrades
  DROP COLUMN insight_id,
  DROP COLUMN ruled,
  DROP COLUMN chosen,
  DROP COLUMN chosen_at,
  DROP COLUMN admin_user_id;

ALTER TABLE inbox_regrades
  ADD COLUMN finding_fingerprint sentinel_fingerprint
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  ADD COLUMN insight_id BIGINT REFERENCES insights (id) ON DELETE CASCADE,
  ADD COLUMN suggestion_id BIGINT REFERENCES suggestions (id) ON DELETE CASCADE,
  ADD COLUMN ruled inbox_grade,
  ADD COLUMN chosen inbox_grade,
  ADD COLUMN chosen_at TIMESTAMPTZ,
  ADD COLUMN admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT;

UPDATE inbox_regrades AS target
SET insight_id = saved.insight_id,
    ruled = saved.ruled,
    chosen = saved.chosen,
    chosen_at = saved.chosen_at,
    admin_user_id = saved.admin_user_id
FROM saved_inbox_regrades AS saved WHERE target.id = saved.id;

ALTER TABLE inbox_regrades
  ALTER COLUMN ruled SET NOT NULL,
  ALTER COLUMN chosen_at SET NOT NULL,
  ADD CONSTRAINT inbox_regrades_one_item CHECK (
    num_nonnulls(finding_fingerprint, insight_id, suggestion_id) = 1
  ),
  ADD CONSTRAINT inbox_regrades_chosen_at_finite CHECK (isfinite(chosen_at));

CREATE INDEX inbox_regrades_by_finding
  ON inbox_regrades (finding_fingerprint, id DESC) WHERE finding_fingerprint IS NOT NULL;

CREATE INDEX inbox_regrades_by_insight
  ON inbox_regrades (insight_id, id DESC) WHERE insight_id IS NOT NULL;

CREATE INDEX inbox_regrades_by_suggestion
  ON inbox_regrades (suggestion_id, id DESC) WHERE suggestion_id IS NOT NULL;

CREATE INDEX inbox_regrades_by_admin
  ON inbox_regrades (admin_user_id) WHERE admin_user_id IS NOT NULL;
