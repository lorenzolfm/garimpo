ALTER TYPE mcp_schedule_tool ADD VALUE 'set_schedule_enabled';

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
        WHEN 'set_schedule_enabled' THEN 'SetScheduleEnabled'
      END
      AND t.scope = 'write' AND t.revoked_at IS NULL AND NEW.at < t.expires_at
  ) THEN
    RAISE EXCEPTION 'MCP schedule action requires a successful audited write'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_schedule_action_valid';
  END IF;
  RETURN NEW;
END
$$;
