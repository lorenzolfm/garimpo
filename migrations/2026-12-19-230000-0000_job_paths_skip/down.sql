ALTER TABLE jobs
  DROP CONSTRAINT jobs_skip_reason,
  DROP CONSTRAINT jobs_condition_skipped;

UPDATE jobs
SET condition_skipped = NULL, spec_json = spec_json - 'skip_reason'
WHERE condition_skipped IS NOT NULL AND cardinality(depends_on) = 0;

ALTER TABLE jobs
  ADD CONSTRAINT jobs_condition_skipped CHECK (
    condition_skipped IS NULL OR (
      state = 'cancelled' AND worker_id IS NULL AND started_at IS NULL
      AND summary_markdown IS NULL AND cardinality(depends_on) > 0
    )
  );
