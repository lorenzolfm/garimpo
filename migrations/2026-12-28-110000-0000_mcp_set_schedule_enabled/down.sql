CREATE OR REPLACE FUNCTION check_mcp_schedule_action() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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

ALTER TABLE mcp_schedule_actions DISABLE TRIGGER mcp_schedule_actions_kept;
DELETE FROM mcp_schedule_actions WHERE tool = 'set_schedule_enabled';
ALTER TABLE mcp_schedule_actions ENABLE TRIGGER mcp_schedule_actions_kept;

ALTER TYPE mcp_schedule_tool RENAME TO mcp_schedule_tool_with_set_schedule_enabled;
CREATE TYPE mcp_schedule_tool AS ENUM (
  'create_schedule',
  'book_slot',
  'cancel_slot'
);
ALTER TABLE mcp_schedule_actions ALTER COLUMN tool TYPE mcp_schedule_tool
  USING tool::TEXT::mcp_schedule_tool;
DROP TYPE mcp_schedule_tool_with_set_schedule_enabled;
