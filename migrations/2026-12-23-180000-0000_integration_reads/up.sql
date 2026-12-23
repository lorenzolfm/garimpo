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
