DROP TABLE sentinel_control;

ALTER TABLE sentinel_findings
  DROP CONSTRAINT sentinel_findings_snooze_finite,
  DROP COLUMN snoozed_until;

DROP INDEX sentinel_actions_suggestions_by_created;
DROP INDEX sentinel_actions_one_suggested_per_fingerprint;
DROP INDEX sentinel_actions_one_enqueued_per_fingerprint;

ALTER TABLE sentinel_actions
  DROP CONSTRAINT sentinel_actions_explained_suggestion,
  DROP COLUMN explained_at,
  DROP COLUMN target_repo,
  DROP CONSTRAINT sentinel_actions_snooze_has_reason,
  DROP CONSTRAINT sentinel_actions_hold_has_reason,
  DROP CONSTRAINT sentinel_actions_mute_has_reason,
  DROP CONSTRAINT sentinel_actions_state_machine;

DELETE FROM sentinel_actions
WHERE status IN ('suggested', 'withdrawn') OR kind = 'snooze';

ALTER TYPE sentinel_action_status RENAME TO sentinel_action_status_with_suggestions;
ALTER TYPE sentinel_action_kind RENAME TO sentinel_action_kind_with_snooze;

CREATE TYPE sentinel_action_status AS ENUM (
  'recorded',
  'enqueued',
  'succeeded',
  'failed'
);

CREATE TYPE sentinel_action_kind AS ENUM (
  'open',
  'comment',
  'reopen',
  'quiet',
  'keep',
  'hold',
  'file_issue',
  'mute'
);

ALTER TABLE sentinel_actions
  ALTER COLUMN status TYPE sentinel_action_status USING status::text::sentinel_action_status,
  ALTER COLUMN kind TYPE sentinel_action_kind USING kind::text::sentinel_action_kind;

DROP TYPE sentinel_action_status_with_suggestions;
DROP TYPE sentinel_action_kind_with_snooze;

ALTER TABLE sentinel_actions
  ADD CONSTRAINT sentinel_actions_hold_has_reason CHECK (
    kind <> 'hold' OR reason IS NOT NULL
  ),
  ADD CONSTRAINT sentinel_actions_mute_has_reason CHECK (
    kind <> 'mute' OR reason IS NOT NULL
  ),
  ADD CONSTRAINT sentinel_actions_state_machine CHECK (
    CASE status
      WHEN 'recorded' THEN
        kind IN ('keep', 'hold', 'mute')
        AND completed_at IS NOT NULL
        AND payload_json IS NULL
        AND error_message IS NULL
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

CREATE UNIQUE INDEX sentinel_actions_one_enqueued_per_fingerprint
  ON sentinel_actions (fingerprint)
  WHERE status = 'enqueued';

CREATE INDEX sentinel_actions_completed_openings
  ON sentinel_actions (completed_at)
  WHERE status = 'succeeded' AND kind IN ('open', 'reopen', 'file_issue');
