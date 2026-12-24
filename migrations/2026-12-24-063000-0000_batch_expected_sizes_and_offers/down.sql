DROP FUNCTION record_job_offers(BIGINT[], BIGINT[], TIMESTAMPTZ);

DROP FUNCTION expected_job_sizes_batch(
  BIGINT[],
  job_name[],
  worker_arch[],
  TIMESTAMPTZ,
  INTEGER
);
