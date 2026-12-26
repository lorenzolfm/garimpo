CREATE FUNCTION runs_by_work_left(
  cutoff TIMESTAMPTZ, window_limit INTEGER, average_window INTEGER
) RETURNS BIGINT[] LANGUAGE sql STABLE AS $$
  WITH checks AS MATERIALIZED (
    SELECT project_id, name, required_arch, is_eval, from_cache, array_agg(run_id) AS run_ids
    FROM (
      SELECT r.id AS run_id, r.project_id, j.name, j.required_arch,
        j.kind = 'nix_eval' AS is_eval,
        j.kind = 'nix_build' AND j.require_build_slot IS NULL
          AND coalesce(j.spec_json->>'cache_status' IN ('local', 'cached'), FALSE)
          AND j.spec_json->>'rebuild' IS DISTINCT FROM 'true' AS from_cache
      FROM runs AS r JOIN jobs AS j ON j.run_id = r.id
      WHERE r.state IN ('pending', 'waiting', 'running')
        AND j.state IN ('queued', 'leased', 'running', 'stopping')
        AND j.kind IN ('nix_eval', 'nix_build', 'step')
    ) AS unfinished
    GROUP BY project_id, name, required_arch, is_eval, from_cache
  ), expected AS MATERIALIZED (
    SELECT run_ids, coalesce(
      expected_job_duration_ms(
        project_id, name, required_arch, from_cache, cutoff, window_limit
      ),
      CASE
        WHEN is_eval THEN (
          SELECT average_job_duration_ms(ARRAY['nix_eval']::job_kind[], FALSE, cutoff,
            average_window)
        )
        WHEN from_cache THEN (
          SELECT average_job_duration_ms(ARRAY['nix_build']::job_kind[], TRUE, cutoff,
            average_window)
        )
        ELSE (
          SELECT average_job_duration_ms(ARRAY['nix_build', 'step']::job_kind[], FALSE, cutoff,
            average_window)
        )
      END,
      1
    ) AS ms
    FROM checks
  ), work_left AS (
    SELECT job.run_id, sum(expected.ms) AS ms
    FROM expected CROSS JOIN LATERAL unnest(expected.run_ids) AS job (run_id)
    GROUP BY job.run_id
  )
  SELECT array_agg(run_id ORDER BY ms, run_id)
  FROM (
    SELECT r.id AS run_id,
      min(w.ms) OVER (PARTITION BY r.project_id, r.ref_name ORDER BY r.id DESC) AS ms
    FROM work_left AS w JOIN runs AS r ON r.id = w.run_id
  ) AS ranked
$$;
