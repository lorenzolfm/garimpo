ALTER TYPE sentinel_action_kind ADD VALUE 'unmute';
ALTER TYPE inbox_deed ADD VALUE 'unmute';

ALTER TABLE sentinel_actions
  DROP CONSTRAINT sentinel_actions_state_machine,
  ADD COLUMN grade inbox_grade,
  ADD CONSTRAINT sentinel_actions_grade_of_suggestion CHECK (
    grade IS NULL OR kind IN ('open', 'comment', 'reopen')
  ),
  ADD CONSTRAINT sentinel_actions_state_machine CHECK (
    CASE status
      WHEN 'recorded' THEN
        kind::TEXT IN ('keep', 'hold', 'mute', 'snooze', 'unmute')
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

CREATE TYPE check_source AS ENUM ('sentinel', 'insights');

CREATE TABLE source_checks (
  source check_source PRIMARY KEY,
  checked_at TIMESTAMPTZ,
  failing_since TIMESTAMPTZ,
  error non_empty_text,
  report_json JSONB,
  CONSTRAINT source_checks_times_finite CHECK (
    (checked_at IS NULL OR isfinite(checked_at))
    AND (failing_since IS NULL OR isfinite(failing_since))
  ),
  CONSTRAINT source_checks_ran CHECK (num_nonnulls(checked_at, failing_since) > 0),
  CONSTRAINT source_checks_failure_has_error CHECK (
    (failing_since IS NULL) = (error IS NULL)
  ),
  CONSTRAINT source_checks_error_length CHECK (octet_length(error) <= 4096),
  CONSTRAINT source_checks_report_of_a_sweep CHECK (
    (report_json IS NOT NULL) = (source = 'sentinel' AND checked_at IS NOT NULL)
  ),
  CONSTRAINT source_checks_report_object CHECK (
    jsonb_typeof(report_json) = 'object' AND octet_length(report_json::text) <= 4194304
  )
);

UPDATE insights
SET state = 'dismissed',
    expiry_reason = 'The inbox shows its Sentinel finding instead of this copy.',
    recheck_note = NULL,
    handoff_until = NULL,
    updated_at = greatest(updated_at, now())
WHERE state = 'open'
  AND github_issue_number IS NULL
  AND fingerprint ~ '^(logs|metrics|traces):sentinel:[0-9a-f]{16}$'
  AND (handoff_until IS NULL OR handoff_until <= now());
