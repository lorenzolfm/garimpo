CREATE TYPE project_probe_kind AS ENUM (
  'metrics',
  'logs',
  'traces'
);

CREATE TYPE observability_datasource_uid AS ENUM (
  'mimir',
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

ALTER TYPE sentinel_probe_kind ADD VALUE 'traces';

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
  datasource_uid observability_datasource_uid NOT NULL,
  query observability_probe_query NOT NULL,
  threshold_value DOUBLE PRECISION,
  threshold_comparator probe_threshold_comparator,
  window_seconds observability_window_seconds NOT NULL,
  severity project_probe_severity NOT NULL,
  enabled BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT project_probes_project_name_unique UNIQUE (project_id, name),
  CONSTRAINT project_probes_kind_datasource_valid CHECK (
    (kind = 'metrics' AND datasource_uid = 'mimir')
    OR (kind = 'logs' AND datasource_uid = 'loki')
    OR (kind = 'traces' AND datasource_uid IN ('tempo', 'mimir'))
  ),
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

ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/garimpo\.(admin\.v1\.AdminService|v1\.(SchedulesService|ObservabilityService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );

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
