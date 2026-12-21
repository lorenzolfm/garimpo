DROP FUNCTION job_matrix_capacity_available(BIGINT, job_name, positive_smallint);

DROP INDEX jobs_run_matrix_group_active_idx;

ALTER TABLE jobs
  DROP CONSTRAINT jobs_matrix_controls,
  DROP COLUMN matrix_max_parallel,
  DROP COLUMN matrix_fail_fast,
  DROP COLUMN matrix_group;
