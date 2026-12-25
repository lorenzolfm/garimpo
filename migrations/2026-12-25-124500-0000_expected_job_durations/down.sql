DROP FUNCTION average_job_duration_ms(job_kind[], BOOLEAN, TIMESTAMPTZ, INTEGER);

DROP FUNCTION expected_job_duration_ms(
  BIGINT, job_name, worker_arch, BOOLEAN, TIMESTAMPTZ, INTEGER
);

DROP INDEX job_attempt_resources_recent_duration_lookup;
