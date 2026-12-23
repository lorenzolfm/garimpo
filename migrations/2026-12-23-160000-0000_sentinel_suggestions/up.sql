ALTER TYPE sentinel_action_status ADD VALUE 'suggested';
ALTER TYPE sentinel_action_status ADD VALUE 'withdrawn';
ALTER TYPE sentinel_action_kind ADD VALUE 'snooze';

ALTER TABLE sentinel_actions DROP CONSTRAINT sentinel_actions_state_machine;

ALTER TABLE sentinel_actions
  ADD COLUMN explained_at TIMESTAMPTZ,
  ADD COLUMN target_repo sentinel_repo
    GENERATED ALWAYS AS ((payload_json ->> 'repo')::sentinel_repo) STORED,
  ADD CONSTRAINT sentinel_actions_explained_suggestion CHECK (
    explained_at IS NULL
    OR (isfinite(explained_at) AND kind IN ('open', 'comment', 'reopen'))
  ),
  ADD CONSTRAINT sentinel_actions_snooze_has_reason CHECK (
    kind::TEXT <> 'snooze' OR reason IS NOT NULL
  ),
  ADD CONSTRAINT sentinel_actions_state_machine CHECK (
    CASE status::TEXT
      WHEN 'recorded' THEN
        kind::TEXT IN ('keep', 'hold', 'mute', 'snooze')
        AND completed_at IS NOT NULL
        AND payload_json IS NULL
        AND error_message IS NULL
      WHEN 'suggested' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet')
        AND completed_at IS NULL
        AND payload_json IS NOT NULL
        AND error_message IS NULL
      WHEN 'withdrawn' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet')
        AND completed_at IS NOT NULL
        AND payload_json IS NOT NULL
        AND error_message IS NULL
        AND reason IS NOT NULL
      WHEN 'enqueued' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet', 'file_issue')
        AND completed_at IS NULL
        AND payload_json IS NOT NULL
      WHEN 'succeeded' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet', 'file_issue')
        AND completed_at IS NOT NULL
        AND error_message IS NULL
        AND issue_repo IS NOT NULL
      WHEN 'failed' THEN
        kind IN ('open', 'comment', 'reopen', 'quiet', 'file_issue')
        AND completed_at IS NOT NULL
        AND error_message IS NOT NULL
      ELSE FALSE
    END
  );

CREATE UNIQUE INDEX sentinel_actions_one_suggested_per_fingerprint
  ON sentinel_actions (fingerprint)
  WHERE completed_at IS NULL AND status <> 'enqueued';

CREATE INDEX sentinel_actions_suggestions_by_created
  ON sentinel_actions (created_at)
  WHERE kind IN ('open', 'comment', 'reopen', 'quiet');

DROP INDEX sentinel_actions_completed_openings;

ALTER TABLE sentinel_findings
  ADD COLUMN snoozed_until TIMESTAMPTZ,
  ADD CONSTRAINT sentinel_findings_snooze_finite CHECK (
    snoozed_until IS NULL OR isfinite(snoozed_until)
  );

CREATE TABLE sentinel_control (
  only_row BOOLEAN PRIMARY KEY,
  paused_at TIMESTAMPTZ,
  pause_reason non_empty_text,
  swept_at TIMESTAMPTZ,
  slow_swept_at TIMESTAMPTZ,
  CONSTRAINT sentinel_control_only_row CHECK (only_row),
  CONSTRAINT sentinel_control_paused_with_reason CHECK (
    (paused_at IS NULL) = (pause_reason IS NULL)
  ),
  CONSTRAINT sentinel_control_timestamps CHECK (
    (paused_at IS NULL OR isfinite(paused_at))
    AND (swept_at IS NULL OR isfinite(swept_at))
    AND (slow_swept_at IS NULL OR (swept_at IS NOT NULL AND slow_swept_at <= swept_at))
  )
);

INSERT INTO sentinel_control (only_row) VALUES (TRUE);
