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

WITH keys AS (
  SELECT id, project_id, fingerprint, state,
    left('metrics:' || split_part(fingerprint, ':', 2) || ':' || lower(scope_value), 128) AS legacy
  FROM insights
  WHERE scope_kind = 'check'
    AND fingerprint ~ '^metrics:(slowest-check|flaky-check|cargo-cache-miss):'
), ranked AS (
  SELECT *, row_number() OVER (
    PARTITION BY project_id, legacy
    ORDER BY (state IN ('improved', 'no_change', 'worse')), (fingerprint = legacy) DESC, id
  ) AS position
  FROM keys
)
UPDATE insights AS i
SET fingerprint = ranked.legacy
FROM ranked
WHERE i.id = ranked.id AND ranked.fingerprint <> ranked.legacy
  AND (ranked.position = 1 OR ranked.state IN ('improved', 'no_change', 'worse'));

ALTER TABLE insights
  ENABLE TRIGGER insights_state_transition,
  DROP COLUMN handoff_until,
  DROP COLUMN previous_insight_id,
  DROP COLUMN expiry_reason;

CREATE UNIQUE INDEX insights_active_fingerprint_unique
  ON insights (project_id, fingerprint)
  WHERE fingerprint IS NOT NULL AND state NOT IN ('improved', 'no_change', 'worse');
