DROP TRIGGER jobs_check_replacement ON jobs;
DROP FUNCTION jobs_check_replacement();
DROP FUNCTION ready_successor(BIGINT);
DROP INDEX runs_push_successors;
ALTER TABLE jobs DROP CONSTRAINT jobs_replaced;
UPDATE jobs SET condition_skipped = NULL
  WHERE cardinality(depends_on) = 0 AND replaced_by_run_id IS NOT NULL;
ALTER TABLE jobs
  DROP CONSTRAINT jobs_condition_skipped,
  DROP COLUMN replaced_by_run_id,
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
