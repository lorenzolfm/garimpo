CREATE TYPE analysis_kind AS ENUM ('observe', 'investigate');

CREATE TYPE analysis_trigger AS ENUM ('manual', 'finding', 'daily');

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
  'verification_unavailable'
);

CREATE TYPE analysis_item AS ENUM ('probe', 'insight');

CREATE TYPE analysis_rejection AS ENUM (
  'invalid',
  'cites_nothing',
  'unknown_result',
  'value_not_reproduced',
  'duplicate',
  'out_of_scope',
  'no_data',
  'always_firing',
  'too_many'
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
  CONSTRAINT analyses_kind_by_trigger CHECK (
    CASE trigger
      WHEN 'finding' THEN kind = 'investigate' AND finding_fingerprint IS NOT NULL
      WHEN 'daily' THEN kind = 'investigate' AND finding_fingerprint IS NULL
      ELSE kind = 'investigate' OR finding_fingerprint IS NULL
    END
  ),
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

CREATE UNIQUE INDEX analyses_one_open ON analyses (project_id, kind, finding_fingerprint)
  NULLS NOT DISTINCT
  WHERE state IN ('queued', 'leased', 'verifying');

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
  CONSTRAINT probe_proposals_project_name_unique UNIQUE (project_id, name),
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
  CONSTRAINT analyst_insights_fingerprint_unique UNIQUE (project_id, fingerprint_sha256),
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

ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/garimpo\.(admin\.v1\.AdminService|'
      || 'v1\.(SchedulesService|ObservabilityService|DataSourcesService|ProjectAnalysisService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );
