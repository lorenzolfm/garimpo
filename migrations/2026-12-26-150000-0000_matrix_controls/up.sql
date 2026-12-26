ALTER TABLE jobs
  ADD COLUMN matrix_group job_name,
  ADD COLUMN matrix_fail_fast BOOLEAN,
  ADD COLUMN matrix_max_parallel positive_smallint,
  ADD CONSTRAINT jobs_matrix_controls CHECK (
    (matrix_group IS NULL AND matrix_fail_fast IS NULL AND matrix_max_parallel IS NULL)
    OR (matrix_group IS NOT NULL AND matrix_fail_fast IS NOT NULL)
  );

CREATE INDEX jobs_run_matrix_group_active_idx
  ON jobs (run_id, matrix_group)
  WHERE matrix_group IS NOT NULL AND state IN ('leased', 'running', 'stopping');

CREATE FUNCTION job_matrix_capacity_available(
  p_run_id BIGINT,
  p_matrix_group job_name,
  p_max_parallel positive_smallint
) RETURNS BOOLEAN LANGUAGE sql STABLE AS $$
  SELECT p_matrix_group IS NULL
    OR p_max_parallel IS NULL
    OR (
      SELECT count(*)
      FROM jobs sibling
      WHERE sibling.run_id = p_run_id
        AND sibling.matrix_group = p_matrix_group
        AND sibling.state IN ('leased', 'running', 'stopping')
    ) < p_max_parallel
$$;
