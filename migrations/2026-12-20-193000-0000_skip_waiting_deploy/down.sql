DROP FUNCTION ready_successor(BIGINT);
DROP INDEX runs_push_successors;
UPDATE jobs SET condition_skipped = NULL
  WHERE cardinality(depends_on) = 0 AND spec_json @> '{"skip_if_newer_ready": true}';
ALTER TABLE jobs
  DROP COLUMN replaced_by_run_id,
  DROP CONSTRAINT jobs_condition_skipped,
  ADD CONSTRAINT jobs_condition_skipped CHECK (
    condition_skipped IS NULL OR (
      state = 'cancelled' AND worker_id IS NULL AND started_at IS NULL
      AND summary_markdown IS NULL
      AND (
        cardinality(depends_on) > 0
        OR (kind = 'step' AND spec_json @> '{"skip_reason": "paths"}')
      )
    )
  );
