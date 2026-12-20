ALTER TABLE jobs
  DROP CONSTRAINT jobs_condition_skipped,
  ADD CONSTRAINT jobs_condition_skipped CHECK (
    condition_skipped IS NULL OR (
      state = 'cancelled' AND worker_id IS NULL AND started_at IS NULL
      AND summary_markdown IS NULL
      AND (
        cardinality(depends_on) > 0
        OR (kind = 'step' AND spec_json @> '{"skip_reason": "paths"}')
      )
    )
  ),
  ADD CONSTRAINT jobs_skip_reason CHECK (
    kind <> 'step' OR NOT (spec_json ? 'ci_toml_step') OR NOT (spec_json ? 'skip_reason')
    OR (
      condition_skipped IS NOT NULL
      AND cardinality(depends_on) = 0
      AND spec_json = jsonb_build_object('ci_toml_step', name::text, 'skip_reason', 'paths')
    )
  );
