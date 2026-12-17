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

CREATE INDEX mcp_run_actions_by_token ON mcp_run_actions (token_id, at);
CREATE INDEX mcp_run_actions_by_run ON mcp_run_actions (run_id, admin_log_id DESC);

CREATE TABLE github_trusted_pushes (
  github_repo_id positive_bigint NOT NULL,
  head_sha git_commit NOT NULL,
  ref_name git_ref_name NOT NULL,
  sender github_actor NOT NULL,
  PRIMARY KEY (github_repo_id, head_sha, ref_name)
);
