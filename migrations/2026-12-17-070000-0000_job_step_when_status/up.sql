CREATE FUNCTION job_queued_at(
  parent_run BIGINT, dependencies TEXT[], job_spec JSONB, attempts non_negative_smallint,
  check_id positive_bigint, created TIMESTAMPTZ, updated TIMESTAMPTZ
) RETURNS TIMESTAMPTZ LANGUAGE sql STABLE AS $$
  SELECT CASE
    WHEN coalesce(job_spec->>'when_status', 'on_success') = 'on_failure'
      AND cardinality(dependencies) = 0 THEN NULL
    WHEN cardinality(dependencies) = 0 THEN base
    ELSE (
      SELECT greatest(base, max(j.finished_at))
      FROM jobs AS j
      WHERE j.run_id = parent_run
        AND j.name = ANY(dependencies)
        AND j.finished_at IS NOT NULL
      HAVING count(*) = cardinality(dependencies)
        AND (
          CASE coalesce(job_spec->>'when_status', 'on_success')
            WHEN 'always' THEN TRUE
            WHEN 'on_failure' THEN bool_or(
              j.state <> 'succeeded'
              AND NOT (
                coalesce(j.spec_json->'allow_failure' = 'true'::jsonb, FALSE)
                AND j.state IN ('failed', 'timed_out')
              )
            )
            ELSE bool_and(
              j.state = 'succeeded'
              OR (
                coalesce(j.spec_json->'allow_failure' = 'true'::jsonb, FALSE)
                AND j.state IN ('failed', 'timed_out')
              )
            )
          END
        )
    )
  END
  FROM (
    SELECT CASE WHEN attempts = 0 AND check_id IS NOT NULL THEN created ELSE updated END AS base
  ) AS queued
$$;
