CREATE INDEX job_attempt_resources_recent_duration_lookup
  ON job_attempt_resources (recorded_at DESC, job_id DESC, attempt DESC)
  INCLUDE (job_kind, from_cache, wall_time_ms)
  WHERE outcome = 'succeeded' AND is_default_branch AND wall_time_ms IS NOT NULL;

CREATE FUNCTION expected_job_duration_ms(
  target_project_id BIGINT,
  target_job_name job_name,
  target_required_arch worker_arch,
  target_from_cache BOOLEAN,
  cutoff TIMESTAMPTZ,
  window_limit INTEGER
) RETURNS BIGINT LANGUAGE sql STABLE AS $$
  SELECT round(avg(recent.wall_time_ms))::bigint
  FROM (
    SELECT r.wall_time_ms::bigint AS wall_time_ms
    FROM job_attempt_resources AS r
    WHERE r.project_id = target_project_id
      AND r.job_name = target_job_name
      AND r.required_arch = target_required_arch
      AND r.from_cache = target_from_cache
      AND r.outcome = 'succeeded'
      AND r.is_default_branch
      AND r.wall_time_ms IS NOT NULL
      AND r.recorded_at >= cutoff
    ORDER BY r.recorded_at DESC, r.job_id DESC, r.attempt DESC
    LIMIT window_limit
  ) AS recent
$$;

CREATE FUNCTION average_job_duration_ms(
  target_kinds job_kind[],
  target_from_cache BOOLEAN,
  cutoff TIMESTAMPTZ,
  window_limit INTEGER
) RETURNS BIGINT LANGUAGE sql STABLE AS $$
  SELECT round(avg(recent.wall_time_ms))::bigint
  FROM (
    SELECT r.wall_time_ms::bigint AS wall_time_ms
    FROM job_attempt_resources AS r
    WHERE r.job_kind = ANY(target_kinds)
      AND (target_from_cache IS NULL OR r.from_cache = target_from_cache)
      AND r.outcome = 'succeeded'
      AND r.is_default_branch
      AND r.wall_time_ms IS NOT NULL
      AND r.recorded_at >= cutoff
    ORDER BY r.recorded_at DESC, r.job_id DESC, r.attempt DESC
    LIMIT window_limit
  ) AS recent
$$;
