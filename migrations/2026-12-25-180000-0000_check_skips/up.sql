ALTER TABLE jobs
  DROP CONSTRAINT jobs_skip_reason,
  DROP CONSTRAINT jobs_condition_skipped,
  ADD CONSTRAINT jobs_condition_skipped CHECK (
    condition_skipped IS NULL OR (
      state = 'cancelled' AND worker_id IS NULL AND started_at IS NULL
      AND summary_markdown IS NULL
      AND (
        cardinality(depends_on) > 0
        OR (kind = 'step' AND spec_json @> '{"skip_reason": "paths"}')
        OR (kind = 'nix_build' AND spec_json ? 'skip_reason')
        OR replaced_by_run_id IS NOT NULL
      )
    )
  ),
  ADD CONSTRAINT jobs_skip_reason CHECK (
    NOT (spec_json ? 'skip_reason') OR CASE kind
      WHEN 'step' THEN NOT (spec_json ? 'ci_toml_step') OR (
        condition_skipped IS NOT NULL
        AND cardinality(depends_on) = 0
        AND spec_json = jsonb_build_object('ci_toml_step', name::text, 'skip_reason', 'paths')
      )
      WHEN 'nix_build' THEN
        condition_skipped IS NOT NULL
        AND cardinality(depends_on) = 0
        AND spec_json->'skip_reason' IN ('"event"', '"branch"', '"paths"')
        AND spec_json ? 'flake_attr'
        AND jsonb_typeof(spec_json->'flake_attr') = 'string'
        AND spec_json - 'flake_attr' - 'skip_reason' = '{}'
      ELSE FALSE
    END
  );
