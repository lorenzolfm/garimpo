CREATE FUNCTION recent_job_durations_batch(
  target_project_ids BIGINT[],
  target_job_names job_name[],
  target_required_arches worker_arch[],
  cutoff TIMESTAMPTZ,
  sample_limit INTEGER
) RETURNS BIGINT[] LANGUAGE sql STABLE AS $$
  WITH keys AS (
    SELECT project_id, job_name, required_arch, ord
    FROM unnest(target_project_ids, target_job_names, target_required_arches)
      WITH ORDINALITY AS t(project_id, job_name, required_arch, ord)
  ),
  samples AS (
    SELECT
      k.ord,
      s.recorded_at,
      s.job_id,
      s.attempt,
      s.wall_time_ms::bigint AS wall_time_ms
    FROM keys AS k
    CROSS JOIN LATERAL (
      SELECT r.recorded_at, r.job_id, r.attempt, r.wall_time_ms
      FROM job_attempt_resources AS r
      WHERE r.project_id = k.project_id
        AND r.job_name = k.job_name
        AND r.required_arch = k.required_arch
        AND r.outcome = 'succeeded'
        AND NOT r.from_cache
        AND r.wall_time_ms IS NOT NULL
        AND r.recorded_at >= cutoff
      ORDER BY r.recorded_at DESC, r.job_id DESC, r.attempt DESC
      LIMIT sample_limit
    ) AS s
  )
  SELECT COALESCE(
    array_agg(v.val ORDER BY s.ord, s.recorded_at DESC, s.job_id DESC, s.attempt DESC, v.slot),
    ARRAY[]::bigint[]
  )
  FROM samples AS s
  CROSS JOIN LATERAL (
    VALUES
      (1, s.ord),
      (2, s.wall_time_ms)
  ) AS v(slot, val)
$$;
