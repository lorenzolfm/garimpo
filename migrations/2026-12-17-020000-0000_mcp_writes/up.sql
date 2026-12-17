ALTER TYPE mcp_token_scope ADD VALUE 'write';

CREATE TABLE mcp_run_actions (
  admin_log_id BIGINT PRIMARY KEY REFERENCES admin_logs (id) ON DELETE RESTRICT,
  token_id BIGINT NOT NULL REFERENCES mcp_tokens (id) ON DELETE RESTRICT,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  tool TEXT NOT NULL CHECK (
    tool IN ('trigger_run', 'rerun_job', 'cancel_run', 'acknowledge_crash')
  ),
  at TIMESTAMPTZ NOT NULL
);

CREATE FUNCTION check_mcp_run_action() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NOT EXISTS (
    SELECT FROM admin_logs l
    JOIN admin_log_answers a ON a.admin_log_id = l.id
    JOIN mcp_tokens t ON t.id = NEW.token_id
    WHERE l.id = NEW.admin_log_id AND a.code = 0 AND l.at = NEW.at AND l.body IS NOT NULL
      AND l.method = '/garimpo.admin.v1.AdminService/Mcp' || CASE NEW.tool
        WHEN 'trigger_run' THEN 'TriggerRun'
        WHEN 'rerun_job' THEN 'RerunJob'
        WHEN 'cancel_run' THEN 'CancelRun'
        WHEN 'acknowledge_crash' THEN 'AcknowledgeCrash'
      END
      AND t.scope = 'write' AND t.revoked_at IS NULL AND NEW.at < t.expires_at
  ) THEN
    RAISE EXCEPTION 'MCP action requires a successful audited write'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mcp_run_action_valid';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER mcp_run_action_valid BEFORE INSERT ON mcp_run_actions
  FOR EACH ROW EXECUTE FUNCTION check_mcp_run_action();

CREATE TRIGGER mcp_run_actions_kept BEFORE UPDATE OR DELETE ON mcp_run_actions
  FOR EACH ROW EXECUTE FUNCTION admin_logs_kept();

CREATE TRIGGER mcp_run_actions_kept_truncate BEFORE TRUNCATE ON mcp_run_actions
  FOR EACH STATEMENT EXECUTE FUNCTION admin_logs_kept();

CREATE INDEX mcp_run_actions_by_token ON mcp_run_actions (token_id, at);
CREATE INDEX mcp_run_actions_by_run ON mcp_run_actions (run_id, admin_log_id DESC);

CREATE TABLE github_trusted_pushes (
  github_repo_id positive_bigint NOT NULL,
  head_sha git_commit NOT NULL,
  ref_name git_ref_name NOT NULL CHECK (ref_name LIKE 'refs/heads/%'),
  sender github_actor NOT NULL CHECK (sender = lower(sender COLLATE "C")),
  PRIMARY KEY (github_repo_id, head_sha, sender, ref_name)
);
