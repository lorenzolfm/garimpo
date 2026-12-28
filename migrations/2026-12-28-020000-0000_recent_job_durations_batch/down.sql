DROP FUNCTION recent_job_durations_batch(
  BIGINT[],
  job_name[],
  worker_arch[],
  TIMESTAMPTZ,
  positive_integer
);

DROP TYPE recent_job_duration;
