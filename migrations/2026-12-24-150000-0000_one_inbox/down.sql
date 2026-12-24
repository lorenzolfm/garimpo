DROP TABLE source_checks;
DROP TYPE check_source;

DELETE FROM inbox_deeds WHERE deed = 'unmute';

ALTER TABLE inbox_deeds DROP CONSTRAINT inbox_deeds_reason_of_archive;

ALTER TYPE inbox_deed RENAME TO inbox_deed_with_unmute;

CREATE TYPE inbox_deed AS ENUM ('start', 'archive', 'heart', 'unheart', 'snooze');

ALTER TABLE inbox_deeds
  ALTER COLUMN deed TYPE inbox_deed USING deed::text::inbox_deed;

DROP TYPE inbox_deed_with_unmute;

ALTER TABLE inbox_deeds
  ADD CONSTRAINT inbox_deeds_reason_of_archive CHECK (
    (deed = 'archive') = (archive_reason IS NOT NULL)
  );

DELETE FROM sentinel_actions WHERE kind = 'unmute';

DROP INDEX sentinel_actions_suggestions_by_created;

ALTER TABLE sentinel_actions
  DROP CONSTRAINT sentinel_actions_grade_of_suggestion,
  DROP COLUMN grade,
  DROP CONSTRAINT sentinel_actions_explained_suggestion,
  DROP CONSTRAINT sentinel_actions_snooze_has_reason,
  DROP CONSTRAINT sentinel_actions_hold_has_reason,
  DROP CONSTRAINT sentinel_actions_mute_has_reason,
  DROP CONSTRAINT sentinel_actions_state_machine;

ALTER TYPE sentinel_action_kind RENAME TO sentinel_action_kind_with_unmute;

CREATE TYPE sentinel_action_kind AS ENUM (
  'open',
  'comment',
  'reopen',
  'quiet',
  'keep',
  'hold',
  'file_issue',
  'mute',
  'snooze'
);

ALTER TABLE sentinel_actions
  ALTER COLUMN kind TYPE sentinel_action_kind USING kind::text::sentinel_action_kind;

DROP TYPE sentinel_action_kind_with_unmute;

ALTER TABLE sentinel_actions
  ADD CONSTRAINT sentinel_actions_explained_suggestion CHECK (
    explained_at IS NULL
    OR (isfinite(explained_at) AND kind IN ('open', 'comment', 'reopen'))
  ),
  ADD CONSTRAINT sentinel_actions_snooze_has_reason CHECK (
    kind::TEXT <> 'snooze' OR reason IS NOT NULL
  ),
  ADD CONSTRAINT sentinel_actions_hold_has_reason CHECK (
    kind <> 'hold' OR reason IS NOT NULL
  ),
  ADD CONSTRAINT sentinel_actions_mute_has_reason CHECK (
    kind <> 'mute' OR reason IS NOT NULL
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

CREATE INDEX sentinel_actions_suggestions_by_created
  ON sentinel_actions (created_at)
  WHERE kind IN ('open', 'comment', 'reopen', 'quiet');
