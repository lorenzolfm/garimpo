CREATE TYPE sentinel_probe_kind AS ENUM (
  'metric',
  'logs',
  'alert'
);

CREATE TYPE sentinel_severity AS ENUM (
  'info',
  'warning',
  'critical'
);

CREATE TYPE sentinel_finding_state AS ENUM (
  'held',
  'open',
  'quiet',
  'closed_completed',
  'closed_not_planned',
  'muted'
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

CREATE TYPE sentinel_action_status AS ENUM (
  'recorded',
  'enqueued',
  'succeeded',
  'failed'
);

CREATE DOMAIN sentinel_fingerprint AS TEXT
  CONSTRAINT sentinel_fingerprint_format CHECK (
    VALUE ~ '^[0-9a-f]{16}$'
  );

CREATE DOMAIN sentinel_probe_name AS TEXT
  CONSTRAINT sentinel_probe_name_format CHECK (
    VALUE ~ '^[a-z][a-z0-9-]{0,63}$'
  );

CREATE DOMAIN sentinel_subject AS non_empty_text
  CONSTRAINT sentinel_subject_bounds CHECK (
    char_length(VALUE) <= 128
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE DOMAIN sentinel_title AS non_empty_text
  CONSTRAINT sentinel_title_bounds CHECK (
    char_length(VALUE) <= 120
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE DOMAIN sentinel_repo AS non_empty_text
  CONSTRAINT sentinel_repo_format CHECK (
    VALUE ~ '^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?/[A-Za-z0-9._-]{1,100}$'
    AND split_part(VALUE, '/', 2) NOT IN ('.', '..')
  );

CREATE TABLE sentinel_findings (
  fingerprint sentinel_fingerprint PRIMARY KEY,
  probe sentinel_probe_name NOT NULL,
  kind sentinel_probe_kind NOT NULL,
  subject sentinel_subject NOT NULL,
  severity sentinel_severity NOT NULL,
  title sentinel_title NOT NULL,
  state sentinel_finding_state NOT NULL,
  issue_repo sentinel_repo,
  issue_number positive_bigint,
  issue_url non_empty_text,
  issue_created_at TIMESTAMPTZ,
  issue_updated_at TIMESTAMPTZ,
  hold_reason non_empty_text,
  mute_reason non_empty_text,
  runbook non_empty_text,
  evidence_json JSONB NOT NULL,
  first_seen TIMESTAMPTZ NOT NULL,
  last_seen TIMESTAMPTZ NOT NULL,
  absent_sweeps non_negative_integer NOT NULL,
  quiet_notified_at TIMESTAMPTZ,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT sentinel_findings_issue_consistent CHECK (
    (issue_repo IS NULL) = (issue_number IS NULL)
    AND (issue_repo IS NULL) = (issue_url IS NULL)
    AND (issue_repo IS NULL) = (issue_created_at IS NULL)
    AND (issue_repo IS NULL) = (issue_updated_at IS NULL)
  ),
  CONSTRAINT sentinel_findings_state_machine CHECK (
    CASE state
      WHEN 'held' THEN
        issue_repo IS NULL
        AND mute_reason IS NULL
        AND quiet_notified_at IS NULL
      WHEN 'open' THEN
        issue_repo IS NOT NULL
        AND hold_reason IS NULL
        AND mute_reason IS NULL
        AND quiet_notified_at IS NULL
      WHEN 'quiet' THEN
        issue_repo IS NOT NULL
        AND hold_reason IS NULL
        AND mute_reason IS NULL
        AND quiet_notified_at IS NOT NULL
      WHEN 'closed_completed' THEN
        issue_repo IS NOT NULL
        AND mute_reason IS NULL
      WHEN 'closed_not_planned' THEN
        issue_repo IS NOT NULL
        AND hold_reason IS NULL
        AND mute_reason IS NULL
      WHEN 'muted' THEN
        hold_reason IS NULL
        AND mute_reason IS NOT NULL
      ELSE FALSE
    END
  ),
  CONSTRAINT sentinel_findings_timestamps_ordered CHECK (
    isfinite(first_seen)
    AND isfinite(last_seen)
    AND isfinite(updated_at)
    AND last_seen >= first_seen
    AND (quiet_notified_at IS NULL OR isfinite(quiet_notified_at))
    AND (issue_created_at IS NULL OR isfinite(issue_created_at))
    AND (issue_updated_at IS NULL OR isfinite(issue_updated_at))
  ),
  CONSTRAINT sentinel_findings_evidence_object CHECK (
    jsonb_typeof(evidence_json) = 'object'
  )
);

CREATE INDEX sentinel_findings_by_last_seen
  ON sentinel_findings (last_seen DESC, fingerprint ASC);

CREATE INDEX sentinel_findings_by_state_severity
  ON sentinel_findings (state, severity DESC, last_seen DESC, fingerprint ASC);

CREATE UNIQUE INDEX sentinel_findings_by_issue
  ON sentinel_findings (issue_repo, issue_number)
  WHERE issue_repo IS NOT NULL;

CREATE TABLE sentinel_sightings (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  fingerprint sentinel_fingerprint NOT NULL
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  seen_at TIMESTAMPTZ NOT NULL,
  severity sentinel_severity NOT NULL,
  title sentinel_title NOT NULL,
  evidence_json JSONB NOT NULL,
  CONSTRAINT sentinel_sightings_seen_at_finite CHECK (isfinite(seen_at)),
  CONSTRAINT sentinel_sightings_evidence_object CHECK (
    jsonb_typeof(evidence_json) = 'object'
  )
);

CREATE INDEX sentinel_sightings_by_fingerprint_seen
  ON sentinel_sightings (fingerprint, seen_at DESC, id DESC);

CREATE TABLE sentinel_actions (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  fingerprint sentinel_fingerprint NOT NULL
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  kind sentinel_action_kind NOT NULL,
  status sentinel_action_status NOT NULL,
  reason non_empty_text,
  issue_repo sentinel_repo,
  issue_number positive_bigint,
  issue_url non_empty_text,
  payload_json JSONB,
  error_message non_empty_text,
  created_at TIMESTAMPTZ NOT NULL,
  completed_at TIMESTAMPTZ,
  CONSTRAINT sentinel_actions_issue_consistent CHECK (
    (issue_repo IS NULL) = (issue_number IS NULL)
    AND (issue_repo IS NULL) = (issue_url IS NULL)
  ),
  CONSTRAINT sentinel_actions_timestamps CHECK (
    isfinite(created_at)
    AND (completed_at IS NULL OR (isfinite(completed_at) AND completed_at >= created_at))
  ),
  CONSTRAINT sentinel_actions_payload_object CHECK (
    payload_json IS NULL OR jsonb_typeof(payload_json) = 'object'
  ),
  CONSTRAINT sentinel_actions_hold_has_reason CHECK (
    kind <> 'hold' OR reason IS NOT NULL
  ),
  CONSTRAINT sentinel_actions_mute_has_reason CHECK (
    kind <> 'mute' OR reason IS NOT NULL
  ),
  CONSTRAINT sentinel_actions_state_machine CHECK (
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
  )
);

CREATE INDEX sentinel_actions_by_fingerprint_created
  ON sentinel_actions (fingerprint, created_at DESC, id DESC);

CREATE INDEX sentinel_actions_by_created
  ON sentinel_actions (created_at DESC, id DESC);

CREATE UNIQUE INDEX sentinel_actions_one_enqueued_per_fingerprint
  ON sentinel_actions (fingerprint)
  WHERE status = 'enqueued';
