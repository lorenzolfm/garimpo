CREATE TYPE webhook_delivery_status AS ENUM (
  'accepted',
  'deduplicated',
  'duplicate',
  'ignored',
  'rejected',
  'bad_request',
  'invalid_signature'
);

ALTER TABLE github_webhook_deliveries
  ADD COLUMN status webhook_delivery_status,
  ADD COLUMN reason TEXT,
  ADD COLUMN http_status SMALLINT,
  ADD COLUMN project_id BIGINT REFERENCES projects (id) ON DELETE SET NULL,
  ADD COLUMN github_repo_id positive_bigint,
  ADD COLUMN action TEXT,
  ADD COLUMN ref_name TEXT,
  ADD COLUMN head_sha TEXT,
  ADD COLUMN actor TEXT,
  ADD COLUMN run_id BIGINT REFERENCES runs (id) ON DELETE SET NULL,
  ADD COLUMN job_id BIGINT REFERENCES jobs (id) ON DELETE SET NULL,
  ADD COLUMN replayed_from_delivery_id non_empty_text
    REFERENCES github_webhook_deliveries (delivery_id) ON DELETE SET NULL,
  ADD COLUMN payload BYTEA,
  ADD COLUMN payload_bytes INTEGER,
  ADD COLUMN payload_expires_at TIMESTAMPTZ,
  ADD COLUMN payload_pruned_at TIMESTAMPTZ,
  ADD CONSTRAINT github_webhook_deliveries_outcome CHECK (
    (status IS NULL) = (http_status IS NULL) AND http_status BETWEEN 100 AND 599
  ),
  ADD CONSTRAINT github_webhook_deliveries_outcome_runs CHECK (
    (run_id IS NULL AND job_id IS NULL OR status IS NOT DISTINCT FROM 'accepted')
    AND (deduplicated_run_id IS NULL OR status IS NULL OR status = 'deduplicated')
  ),
  ADD CONSTRAINT github_webhook_deliveries_unverified_payload CHECK (
    status IS DISTINCT FROM 'invalid_signature' OR payload_bytes IS NULL
  ),
  ADD CONSTRAINT github_webhook_deliveries_payload_state CHECK (
    CASE
      WHEN payload_bytes IS NULL THEN
        payload IS NULL AND payload_expires_at IS NULL AND payload_pruned_at IS NULL
      WHEN payload IS NULL THEN
        payload_expires_at IS NOT NULL AND payload_pruned_at IS NOT NULL
      ELSE
        payload_expires_at IS NOT NULL AND payload_pruned_at IS NULL
        AND octet_length(payload) = payload_bytes
    END
  );

CREATE INDEX github_webhook_deliveries_by_project_received
  ON github_webhook_deliveries (project_id, received_at DESC, delivery_id DESC)
  WHERE project_id IS NOT NULL;

CREATE INDEX github_webhook_deliveries_unmatched_received
  ON github_webhook_deliveries (received_at DESC, delivery_id DESC)
  WHERE project_id IS NULL;

CREATE INDEX github_webhook_deliveries_payload_expiry
  ON github_webhook_deliveries (payload_expires_at)
  WHERE payload IS NOT NULL;

CREATE INDEX github_webhook_deliveries_replayed_from
  ON github_webhook_deliveries (replayed_from_delivery_id)
  WHERE replayed_from_delivery_id IS NOT NULL;
