ALTER TABLE github_webhook_deliveries DROP COLUMN deduplicated_run_id;

CREATE INDEX runs_by_webhook_context
  ON runs (project_id, head_sha, trigger_event, ref_name, id)
  INCLUDE (base_sha, pr_number);

DROP INDEX runs_by_project_head_sha;
DROP INDEX runs_one_webhook_per_commit;

DROP TRIGGER runs_webhook_role_transition ON runs;
DROP FUNCTION runs_webhook_role_transition();
ALTER TABLE runs DROP COLUMN webhook_role;
DROP TYPE webhook_role;
