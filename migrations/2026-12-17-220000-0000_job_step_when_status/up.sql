ALTER TABLE jobs
  ADD COLUMN condition_skipped tautology,
  ADD CONSTRAINT jobs_condition_skipped CHECK (
    condition_skipped IS NULL OR (
      state = 'cancelled' AND worker_id IS NULL AND started_at IS NULL
      AND summary_markdown IS NULL AND cardinality(depends_on) > 0
    )
  ),
  ADD CONSTRAINT jobs_step_policy CHECK (
    kind <> 'step' OR NOT (spec_json ? 'ci_toml_step')
    OR NOT (spec_json ?| ARRAY['allow_failure', 'when_status'])
    OR (
      spec_json->'ci_toml_step' = to_jsonb(name::text)
      AND NOT (spec_json ? 'command')
      AND (
        NOT (spec_json ? 'allow_failure')
        OR jsonb_typeof(spec_json->'allow_failure') = 'boolean'
      )
      AND (
        NOT (spec_json ? 'when_status')
        OR spec_json->'when_status' IN ('"on_success"', '"always"')
        OR (spec_json->'when_status' = '"on_failure"' AND cardinality(depends_on) > 0)
      )
    )
  );

CREATE FUNCTION job_step_policy(job_type job_kind, spec JSONB)
RETURNS JSONB LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE WHEN job_type = 'step' AND jsonb_typeof(spec->'ci_toml_step') = 'string' THEN
    jsonb_build_object(
      'when_status', coalesce(spec->'when_status', '"on_success"'::jsonb),
      'allow_failure', coalesce(spec->'allow_failure', 'false'::jsonb)
    )
  ELSE '{}'::jsonb END
$$;

CREATE FUNCTION job_queued_at(
  parent_run BIGINT, dependencies TEXT[], policy JSONB, attempts non_negative_smallint,
  check_id positive_bigint, created TIMESTAMPTZ, updated TIMESTAMPTZ
) RETURNS TIMESTAMPTZ LANGUAGE sql STABLE AS $$
  SELECT CASE
    WHEN cardinality(dependencies) = 0 THEN base
    ELSE (
      SELECT greatest(base, max(j.finished_at))
      FROM jobs AS j
      WHERE j.run_id = parent_run
        AND j.name = ANY(dependencies)
        AND j.finished_at IS NOT NULL
      HAVING count(*) = cardinality(dependencies)
        AND CASE policy->>'when_status'
          WHEN 'always' THEN TRUE
          WHEN 'on_failure' THEN bool_or(
            j.condition_skipped IS NULL AND j.state <> 'succeeded'
            AND NOT (
              j.state IN ('failed', 'timed_out')
              AND coalesce(job_step_policy(j.kind, j.spec_json)->'allow_failure' = 'true', FALSE)
            )
          )
          ELSE bool_and(
            j.state = 'succeeded' OR (
              j.state IN ('failed', 'timed_out')
              AND coalesce(job_step_policy(j.kind, j.spec_json)->'allow_failure' = 'true', FALSE)
            )
          )
        END
    )
  END
  FROM (
    SELECT CASE WHEN attempts = 0 AND check_id IS NOT NULL THEN created ELSE updated END AS base
  ) AS queued
$$;
