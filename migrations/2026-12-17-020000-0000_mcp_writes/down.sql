DROP TABLE github_trusted_pushes;
DROP TABLE mcp_run_actions;
DROP FUNCTION check_mcp_run_action();

DELETE FROM mcp_tokens WHERE scope = 'write';

ALTER TYPE mcp_token_scope RENAME TO mcp_token_scope_with_write;
CREATE TYPE mcp_token_scope AS ENUM ('read');
ALTER TABLE mcp_tokens ALTER COLUMN scope TYPE mcp_token_scope
  USING scope::TEXT::mcp_token_scope;
DROP TYPE mcp_token_scope_with_write;
