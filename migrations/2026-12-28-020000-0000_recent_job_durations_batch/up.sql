CREATE TYPE recent_job_duration AS (
  key_ordinal positive_bigint,
  wall_time_ms positive_bigint
);

CREATE FUNCTION recent_job_durations_batch(
  target_project_ids BIGINT[],
  target_job_names job_name[],
  target_required_arches worker_arch[],
  cutoff TIMESTAMPTZ,
  sample_limit positive_integer
) RETURNS SETOF recent_job_duration LANGUAGE plpgsql STABLE AS $$
BEGIN
  IF target_project_ids IS NULL
    OR target_job_names IS NULL
    OR target_required_arches IS NULL
    OR cutoff IS NULL
    OR sample_limit IS NULL
  THEN
    RAISE EXCEPTION 'recent_job_durations_batch arguments must not be null'
      USING ERRCODE = 'null_value_not_allowed';
  END IF;

  IF NOT isfinite(cutoff) THEN
    RAISE EXCEPTION 'recent_job_durations_batch cutoff must be finite'
      USING ERRCODE = 'invalid_parameter_value';
  END IF;

  IF coalesce(array_ndims(target_project_ids), 1) <> 1
    OR coalesce(array_ndims(target_job_names), 1) <> 1
    OR coalesce(array_ndims(target_required_arches), 1) <> 1
  THEN
    RAISE EXCEPTION 'recent_job_durations_batch key arrays must be one-dimensional'
      USING ERRCODE = 'array_subscript_error';
  END IF;

  IF cardinality(target_project_ids) <> cardinality(target_job_names)
    OR cardinality(target_project_ids) <> cardinality(target_required_arches)
  THEN
    RAISE EXCEPTION 'recent_job_durations_batch key arrays must have equal length'
      USING ERRCODE = 'array_subscript_error';
  END IF;

  IF array_position(target_project_ids, NULL::bigint) IS NOT NULL
    OR array_position(target_job_names, NULL::job_name) IS NOT NULL
    OR array_position(target_required_arches, NULL::worker_arch) IS NOT NULL
  THEN
    RAISE EXCEPTION 'recent_job_durations_batch key arrays must not contain null elements'
      USING ERRCODE = 'null_value_not_allowed';
  END IF;

  RETURN QUERY
  WITH keys AS (
    SELECT project_id, job_name, required_arch, ord
    FROM unnest(target_project_ids, target_job_names, target_required_arches)
      WITH ORDINALITY AS t(project_id, job_name, required_arch, ord)
  )
  SELECT
    k.ord::positive_bigint AS key_ordinal,
    s.wall_time_ms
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
  ORDER BY k.ord ASC, s.recorded_at DESC, s.job_id DESC, s.attempt DESC;
END
$$;
