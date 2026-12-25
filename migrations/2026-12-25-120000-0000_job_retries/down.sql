UPDATE jobs
SET retry_at = NULL
WHERE retry_at IS NOT NULL AND NOT (
  kind = 'step' AND spec_json ? 'ci_toml_step' AND spec_json ? 'retries'
  AND spec_json->'ci_toml_step' = to_jsonb(name::text)
  AND spec_json->'retries' IN ('1'::jsonb, '2'::jsonb, '3'::jsonb)
  AND NOT (spec_json ? 'command')
);

ALTER TABLE jobs
  DROP CONSTRAINT jobs_retry_at,
  ADD CONSTRAINT jobs_retry_at CHECK (
    retry_at IS NULL OR (
      isfinite(retry_at) AND state = 'queued' AND attempt > 0 AND attempt < max_attempts
      AND kind = 'step' AND spec_json ? 'ci_toml_step' AND spec_json ? 'retries'
      AND spec_json->'ci_toml_step' = to_jsonb(name::text)
      AND spec_json->'retries' IN ('1'::jsonb, '2'::jsonb, '3'::jsonb)
      AND NOT (spec_json ? 'command')
    )
  ),
  DROP CONSTRAINT jobs_avoid_worker,
  DROP CONSTRAINT jobs_automatic_retries,
  DROP COLUMN avoid_worker_until,
  DROP COLUMN avoid_worker_id,
  DROP COLUMN automatic_retries;

DROP TABLE job_retries;
DROP TYPE job_retry_kind;
