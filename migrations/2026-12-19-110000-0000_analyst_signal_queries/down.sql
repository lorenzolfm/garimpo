DROP TABLE signal_queries;
DROP FUNCTION signal_queries_immutable();
DROP DOMAIN signal_query_text;

DELETE FROM mcp_tokens WHERE project_id IS NOT NULL;

DROP TRIGGER mcp_tokens_project_immutable ON mcp_tokens;
DROP FUNCTION mcp_tokens_project_immutable();
DROP INDEX mcp_tokens_by_project;

ALTER TABLE mcp_tokens
  DROP CONSTRAINT mcp_tokens_id_project_unique,
  DROP CONSTRAINT mcp_tokens_analyst_ttl_short,
  DROP CONSTRAINT mcp_tokens_analyst_has_one_project,
  DROP COLUMN project_id;

ALTER TYPE mcp_token_scope RENAME TO mcp_token_scope_with_analyst;
CREATE TYPE mcp_token_scope AS ENUM ('read', 'write');
ALTER TABLE mcp_tokens ALTER COLUMN scope TYPE mcp_token_scope
  USING scope::TEXT::mcp_token_scope;
DROP TYPE mcp_token_scope_with_analyst;
