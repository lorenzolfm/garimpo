ALTER TABLE insights
  ADD COLUMN expiry_reason non_empty_text,
  ADD COLUMN previous_insight_id BIGINT REFERENCES insights (id) ON DELETE RESTRICT,
  ADD CONSTRAINT insights_expiry_is_unfiled CHECK (
    expiry_reason IS NULL OR (
      state = 'dismissed' AND github_issue_number IS NULL AND fingerprint IS NOT NULL
    )
  ),
  ADD CONSTRAINT insights_previous_is_earlier CHECK (previous_insight_id < id);

DROP INDEX insights_active_fingerprint_unique;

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
