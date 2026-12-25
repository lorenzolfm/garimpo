DROP FUNCTION run_failure_cause(BIGINT, run_state);
DROP FUNCTION utc_day(TIMESTAMPTZ);
DROP INDEX jobs_failed_by_patterns;

DROP TRIGGER jobs_queued_without_failure ON jobs;
DROP FUNCTION jobs_queued_without_failure();

ALTER TABLE jobs
  DROP CONSTRAINT jobs_failure_line_from_patterns,
  DROP CONSTRAINT jobs_failure_patterns_read_a_failed_job,
  DROP CONSTRAINT jobs_failure_cause_state,
  DROP COLUMN failure_patterns,
  DROP COLUMN failure_line,
  DROP COLUMN failure_cause;

DROP TYPE job_failure_cause;
