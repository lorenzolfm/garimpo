CREATE TYPE mcp_token_scope AS ENUM (
  'read'
);

CREATE DOMAIN mcp_token_name AS TEXT
  CONSTRAINT mcp_token_name_words CHECK (
    VALUE ~ '^[a-z0-9]+([._-][a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE FUNCTION mcp_tokens_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.revoked_at IS NOT NULL THEN
    RAISE EXCEPTION 'a revoked mcp token cannot be changed'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_tokens_immutable';
  END IF;
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.name <> OLD.name
     OR NEW.scope <> OLD.scope
     OR NEW.created_at <> OLD.created_at
     OR NEW.expires_at <> OLD.expires_at THEN
    RAISE EXCEPTION 'mcp token identity and lifetime are immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_tokens_immutable';
  END IF;
  IF NEW.revoked_at IS NULL AND NEW.token_sha256 IS DISTINCT FROM OLD.token_sha256 THEN
    RAISE EXCEPTION 'active mcp token hash cannot be rotated in place'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_tokens_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE TABLE mcp_tokens (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT mcp_tokens_public_id_unique UNIQUE,
  name mcp_token_name NOT NULL,
  scope mcp_token_scope NOT NULL,
  token_sha256 sha256,
  created_at TIMESTAMPTZ NOT NULL,
  expires_at TIMESTAMPTZ NOT NULL,
  revoked_at TIMESTAMPTZ,
  CONSTRAINT mcp_tokens_ttl_bounded CHECK (
    isfinite(created_at)
    AND isfinite(expires_at)
    AND expires_at >= created_at + INTERVAL '1 second'
    AND expires_at <= created_at + INTERVAL '720 hours'
  ),
  CONSTRAINT mcp_tokens_revocation_state CHECK (
    (revoked_at IS NULL AND token_sha256 IS NOT NULL)
    OR (
      revoked_at IS NOT NULL
      AND token_sha256 IS NULL
      AND isfinite(revoked_at)
      AND revoked_at >= created_at
    )
  )
);

CREATE UNIQUE INDEX mcp_tokens_name_unique_active
  ON mcp_tokens (name) WHERE revoked_at IS NULL;

CREATE UNIQUE INDEX mcp_tokens_active_token_sha256
  ON mcp_tokens (token_sha256) WHERE revoked_at IS NULL;

CREATE TRIGGER mcp_tokens_immutable BEFORE UPDATE ON mcp_tokens
  FOR EACH ROW EXECUTE FUNCTION mcp_tokens_immutable();

CREATE INDEX job_log_chunks_by_job_offset
  ON job_log_chunks (job_id, byte_offset);
