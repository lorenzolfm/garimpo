DROP INDEX insights_by_fingerprint_history;
DROP INDEX insights_active_fleet_queue_unique;
DROP INDEX insights_active_fingerprint_unique;

ALTER TABLE insights
  DROP CONSTRAINT insights_expiry_is_unfiled,
  DISABLE TRIGGER insights_state_transition;

UPDATE insights
SET evidence_json = evidence_json || jsonb_strip_nulls(jsonb_build_object(
      'expiry_reason', expiry_reason,
      'expired_fingerprint', CASE WHEN expiry_reason IS NOT NULL THEN fingerprint END,
      'previous_insight_id', previous_insight_id
    )),
    fingerprint = CASE WHEN expiry_reason IS NULL THEN fingerprint END
WHERE expiry_reason IS NOT NULL OR previous_insight_id IS NOT NULL;

ALTER TABLE insights
  ENABLE TRIGGER insights_state_transition,
  DROP COLUMN previous_insight_id,
  DROP COLUMN expiry_reason;

CREATE UNIQUE INDEX insights_active_fingerprint_unique
  ON insights (project_id, fingerprint)
  WHERE fingerprint IS NOT NULL AND state NOT IN ('improved', 'no_change', 'worse');
