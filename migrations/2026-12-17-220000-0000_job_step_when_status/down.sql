DROP FUNCTION job_queued_at(
  BIGINT, TEXT[], JSONB, non_negative_smallint, positive_bigint, TIMESTAMPTZ, TIMESTAMPTZ
);
DROP FUNCTION job_step_policy(job_kind, JSONB);
ALTER TABLE jobs DROP CONSTRAINT jobs_step_policy, DROP COLUMN condition_skipped;
