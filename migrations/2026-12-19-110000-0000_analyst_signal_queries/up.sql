ALTER TYPE mcp_token_scope ADD VALUE 'analyst';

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
