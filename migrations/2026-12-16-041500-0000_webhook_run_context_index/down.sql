CREATE INDEX runs_by_project_head_sha
  ON runs (project_id, head_sha, id)
  INCLUDE (trigger_event);

DROP INDEX runs_by_webhook_context;
