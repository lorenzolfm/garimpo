ALTER TABLE jobs
  ADD COLUMN retry_at TIMESTAMPTZ,
  ADD CONSTRAINT jobs_retry_at CHECK (
    retry_at IS NULL OR (
      isfinite(retry_at) AND state = 'queued' AND attempt > 0 AND attempt < max_attempts
      AND kind = 'step' AND spec_json ? 'ci_toml_step' AND spec_json ? 'retries'
      AND spec_json->'ci_toml_step' = to_jsonb(name::text)
      AND spec_json->'retries' IN ('1'::jsonb, '2'::jsonb, '3'::jsonb)
      AND NOT (spec_json ? 'command')
    )
  );
