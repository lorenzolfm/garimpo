CREATE TYPE mcp_schedule_tool AS ENUM (
  'create_schedule',
  'book_slot',
  'cancel_slot'
);

CREATE TABLE mcp_schedule_actions (
  admin_log_id BIGINT PRIMARY KEY REFERENCES admin_logs (id) ON DELETE RESTRICT,
  token_id BIGINT NOT NULL REFERENCES mcp_tokens (id) ON DELETE RESTRICT,
  tool mcp_schedule_tool NOT NULL,
  at TIMESTAMPTZ NOT NULL,
  CONSTRAINT mcp_schedule_actions_at_finite CHECK (isfinite(at))
);

CREATE FUNCTION check_mcp_schedule_action() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NOT EXISTS (
    SELECT FROM admin_logs l
    JOIN admin_log_answers a ON a.admin_log_id = l.id
    JOIN mcp_tokens t ON t.id = NEW.token_id
    WHERE l.id = NEW.admin_log_id AND a.code = 0 AND l.at = NEW.at AND l.body IS NOT NULL
      AND l.admin_session_id IS NULL
      AND l.method = '/garimpo.admin.v1.AdminService/Mcp' || CASE NEW.tool
        WHEN 'create_schedule' THEN 'CreateSchedule'
        WHEN 'book_slot' THEN 'BookSlot'
        WHEN 'cancel_slot' THEN 'CancelSlot'
      END
      AND t.scope = 'write' AND t.revoked_at IS NULL AND NEW.at < t.expires_at
  ) THEN
    RAISE EXCEPTION 'MCP schedule action requires a successful audited write'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_schedule_action_valid';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER mcp_schedule_action_valid BEFORE INSERT ON mcp_schedule_actions
  FOR EACH ROW EXECUTE FUNCTION check_mcp_schedule_action();

CREATE TRIGGER mcp_schedule_actions_kept BEFORE UPDATE OR DELETE ON mcp_schedule_actions
  FOR EACH ROW EXECUTE FUNCTION admin_logs_kept();

CREATE TRIGGER mcp_schedule_actions_kept_truncate BEFORE TRUNCATE ON mcp_schedule_actions
  FOR EACH STATEMENT EXECUTE FUNCTION admin_logs_kept();

CREATE INDEX mcp_schedule_actions_by_token ON mcp_schedule_actions (token_id, at);

CREATE INDEX jobs_batch_by_kind ON jobs (kind, id DESC)
  WHERE kind IN ('fuzz', 'mutation');
