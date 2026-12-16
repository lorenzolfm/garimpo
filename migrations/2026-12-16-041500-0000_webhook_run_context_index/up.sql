CREATE INDEX runs_by_webhook_context
  ON runs (project_id, head_sha, trigger_event, ref_name, id)
  INCLUDE (base_sha, pr_number);

DROP INDEX runs_by_project_head_sha;
