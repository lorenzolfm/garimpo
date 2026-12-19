ALTER TABLE insights
  ADD COLUMN handoff_until TIMESTAMPTZ,
  ADD CONSTRAINT insights_handoff_is_unfiled CHECK (
    handoff_until IS NULL OR (state = 'open' AND github_issue_number IS NULL)
  ),
  ADD COLUMN expiry_reason non_empty_text,
  ADD COLUMN previous_insight_id BIGINT REFERENCES insights (id) ON DELETE RESTRICT,
  ADD CONSTRAINT insights_expiry_is_unfiled CHECK (
    expiry_reason IS NULL OR (
      state = 'dismissed' AND github_issue_number IS NULL AND fingerprint IS NOT NULL
    )
  ),
  ADD CONSTRAINT insights_previous_is_earlier CHECK (previous_insight_id < id);

DROP INDEX insights_active_fingerprint_unique;

ALTER TABLE insights DISABLE TRIGGER insights_state_transition;

UPDATE insights
SET expiry_reason = evidence_json->>'expiry_reason',
    fingerprint = coalesce(evidence_json->>'expired_fingerprint', fingerprint),
    previous_insight_id = (evidence_json->>'previous_insight_id')::bigint,
    evidence_json = evidence_json - 'expiry_reason' - 'expired_fingerprint' - 'previous_insight_id'
WHERE evidence_json ? 'previous_insight_id' OR evidence_json ? 'expired_fingerprint';

UPDATE insights
SET fingerprint = 'metrics:' || split_part(fingerprint, ':', 2) || '::'
    || encode(sha256(convert_to(scope_value, 'UTF8')), 'hex')
WHERE scope_kind = 'check'
  AND fingerprint ~ '^metrics:(slowest-check|flaky-check|cargo-cache-miss):'
  AND fingerprint <> 'metrics:' || split_part(fingerprint, ':', 2) || ':' || scope_value;

ALTER TABLE insights ENABLE TRIGGER insights_state_transition;

CREATE UNIQUE INDEX insights_active_fingerprint_unique
  ON insights (project_id, fingerprint)
  WHERE fingerprint IS NOT NULL AND expiry_reason IS NULL
    AND state NOT IN ('improved', 'no_change', 'worse');

CREATE UNIQUE INDEX insights_active_fleet_queue_unique
  ON insights (fingerprint)
  WHERE fingerprint = 'metrics:queue-wait:fleet' AND expiry_reason IS NULL
    AND state NOT IN ('improved', 'no_change', 'worse');

CREATE INDEX insights_by_fingerprint_history ON insights (fingerprint, project_id, id DESC)
  WHERE fingerprint IS NOT NULL;
