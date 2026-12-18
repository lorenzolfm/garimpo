ALTER TABLE runs
  ADD COLUMN webhook_claim tautology,
  ADD CONSTRAINT runs_webhook_claim_trigger CHECK (
    webhook_claim IS NULL OR trigger_event IN ('push', 'pull_request')
  );

CREATE UNIQUE INDEX runs_one_webhook_per_commit
  ON runs (project_id, head_sha)
  WHERE webhook_claim IS NOT NULL AND state <> 'cancelled';

CREATE INDEX runs_by_project_head_sha
  ON runs (project_id, head_sha, id)
  INCLUDE (trigger_event, state);

DROP INDEX runs_by_webhook_context;

ALTER TABLE github_webhook_deliveries
  ADD COLUMN deduplicated_run_id BIGINT REFERENCES runs (id) ON DELETE SET NULL;
