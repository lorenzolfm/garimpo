CREATE TYPE job_failure_cause AS ENUM (
  'code',
  'deploy',
  'infrastructure',
  'network',
  'timeout',
  'unknown',
  'dependency'
);

ALTER TABLE jobs
  ADD COLUMN failure_cause job_failure_cause,
  ADD COLUMN failure_line non_empty_text,
  ADD COLUMN failure_patterns positive_smallint,
  ADD CONSTRAINT jobs_failure_cause_state CHECK (
    failure_cause IS NULL OR CASE state
      WHEN 'failed' THEN TRUE
      WHEN 'timed_out' THEN failure_cause = 'timeout'
      WHEN 'crashed' THEN failure_cause = 'code'
      WHEN 'preempted' THEN failure_cause = 'infrastructure'
      WHEN 'worker_lost' THEN
        failure_cause = 'infrastructure' AND network_failure IS NULL
        OR failure_cause = 'network' AND network_failure IS NOT NULL
      WHEN 'cancelled' THEN
        failure_cause = 'dependency' AND worker_id IS NULL AND condition_skipped IS NULL
      ELSE FALSE
    END
  ),
  ADD CONSTRAINT jobs_failure_patterns_read_a_failed_job CHECK (
    failure_patterns IS NULL OR (state = 'failed' AND failure_cause IS NOT NULL)
  ),
  ADD CONSTRAINT jobs_failure_line_from_patterns CHECK (
    failure_line IS NULL
    OR (failure_patterns IS NOT NULL AND octet_length(failure_line) <= 512)
  );

CREATE FUNCTION jobs_queued_without_failure() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  NEW.failure_cause := NULL;
  NEW.failure_line := NULL;
  NEW.failure_patterns := NULL;
  RETURN NEW;
END
$$;

CREATE TRIGGER jobs_queued_without_failure BEFORE UPDATE OF state ON jobs
  FOR EACH ROW WHEN (NEW.state = 'queued')
  EXECUTE FUNCTION jobs_queued_without_failure();

UPDATE jobs
SET failure_cause = CASE
  WHEN network_failure THEN 'network'
  WHEN state = 'timed_out' THEN 'timeout'
  WHEN state IN ('failed', 'crashed') THEN 'code'
  ELSE 'infrastructure'
END::job_failure_cause
WHERE state IN ('timed_out', 'worker_lost', 'crashed', 'preempted')
  OR (state = 'failed' AND worker_id IS NULL);

UPDATE jobs
SET failure_cause = 'dependency'
FROM runs
WHERE runs.id = jobs.run_id
  AND runs.state <> 'cancelled'
  AND jobs.state = 'cancelled'
  AND jobs.worker_id IS NULL
  AND jobs.condition_skipped IS NULL
  AND jobs.summary_markdown IS NULL
  AND cardinality(jobs.depends_on) > 0;

CREATE INDEX jobs_failed_by_patterns ON jobs (failure_patterns, finished_at)
  WHERE state = 'failed' AND worker_id IS NOT NULL;

CREATE FUNCTION utc_day(at TIMESTAMPTZ) RETURNS DATE
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
  SELECT (at AT TIME ZONE 'UTC')::date
$$;

CREATE FUNCTION run_failure_cause(target_run_id BIGINT, target_state run_state)
RETURNS job_failure_cause LANGUAGE sql STABLE STRICT PARALLEL SAFE AS $$
  SELECT CASE WHEN target_state = 'failed' THEN (
    SELECT min(failure_cause)
    FROM jobs
    WHERE run_id = target_run_id
      AND NOT (
        state IN ('failed', 'timed_out')
        AND coalesce(job_step_policy(kind, spec_json)->'allow_failure' = 'true', FALSE)
      )
  ) END
$$;
