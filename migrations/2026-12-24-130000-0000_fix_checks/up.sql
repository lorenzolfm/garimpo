CREATE TYPE fix_watch_state AS ENUM ('waiting', 'watching', 'judged');

CREATE TYPE fix_verdict AS ENUM ('fixed', 'not_fixed', 'worse', 'cant_tell');

CREATE TYPE fix_stage AS ENUM ('before', 'soon', 'hour', 'last', 'asked');

CREATE TYPE fix_read_outcome AS ENUM ('found', 'quiet', 'unreadable');

CREATE TYPE fix_event_kind AS ENUM (
  'merged',
  'deployed',
  'deployed_again',
  'rolled_back',
  'stuck',
  'checked',
  'judged',
  'overruled',
  'commented',
  'reopened'
);

CREATE TYPE metric_goal AS ENUM ('lower', 'higher');

CREATE DOMAIN running_version AS TEXT
  CONSTRAINT running_version_is_a_commit CHECK (VALUE ~ '^[0-9a-f]{7,40}$');

ALTER TABLE suggestion_signals ADD COLUMN goal metric_goal;

CREATE TABLE fix_watches (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT fix_watches_public_id_unique UNIQUE,
  finding_fingerprint sentinel_fingerprint
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  insight_id BIGINT REFERENCES insights (id) ON DELETE CASCADE,
  suggestion_id BIGINT REFERENCES suggestions (id) ON DELETE CASCADE,
  solution non_empty_text,
  plan_json JSONB NOT NULL,
  started_at TIMESTAMPTZ NOT NULL,
  admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT,
  state fix_watch_state NOT NULL,
  next_look_at TIMESTAMPTZ NOT NULL,
  asked_at TIMESTAMPTZ,
  stuck_reason non_empty_text,
  pull_request_number positive_integer,
  merge_commit git_commit,
  merged_at TIMESTAMPTZ,
  round non_negative_smallint NOT NULL,
  deployed_at TIMESTAMPTZ,
  deployed_version running_version,
  verdict fix_verdict,
  verdict_reason non_empty_text,
  judged_at TIMESTAMPTZ,
  overruled_verdict fix_verdict,
  overruled_at TIMESTAMPTZ,
  CONSTRAINT fix_watches_one_item CHECK (
    num_nonnulls(finding_fingerprint, insight_id, suggestion_id) = 1
  ),
  CONSTRAINT fix_watches_plan_object CHECK (
    jsonb_typeof(plan_json) = 'object' AND octet_length(plan_json::text) <= 131072
  ),
  CONSTRAINT fix_watches_solution_length CHECK (octet_length(solution) <= 4096),
  CONSTRAINT fix_watches_reasons_length CHECK (
    octet_length(stuck_reason) <= 4096 AND octet_length(verdict_reason) <= 4096
  ),
  CONSTRAINT fix_watches_merge_is_whole CHECK (
    num_nonnulls(pull_request_number, merged_at) IN (0, 2)
    AND (merge_commit IS NULL OR merged_at IS NOT NULL)
  ),
  CONSTRAINT fix_watches_state_machine CHECK (
    CASE state
      WHEN 'waiting' THEN deployed_at IS NULL AND deployed_version IS NULL
      WHEN 'watching' THEN deployed_at IS NOT NULL AND round > 0 AND stuck_reason IS NULL
      WHEN 'judged' THEN stuck_reason IS NULL
    END
  ),
  CONSTRAINT fix_watches_version_of_a_deploy CHECK (
    deployed_version IS NULL OR deployed_at IS NOT NULL
  ),
  CONSTRAINT fix_watches_only_open_ones_are_asked CHECK (
    state <> 'judged' OR asked_at IS NULL
  ),
  CONSTRAINT fix_watches_judged_has_verdict CHECK (
    (state = 'judged') = (verdict IS NOT NULL)
    AND num_nonnulls(verdict, verdict_reason, judged_at) IN (0, 3)
  ),
  CONSTRAINT fix_watches_only_verdicts_are_overruled CHECK (
    num_nonnulls(overruled_verdict, overruled_at) IN (0, 2)
    AND (overruled_verdict IS NULL OR verdict IS NOT NULL)
  ),
  CONSTRAINT fix_watches_times_finite CHECK (
    isfinite(started_at)
    AND isfinite(next_look_at)
    AND (asked_at IS NULL OR isfinite(asked_at))
    AND (merged_at IS NULL OR isfinite(merged_at))
    AND (deployed_at IS NULL OR isfinite(deployed_at))
    AND (judged_at IS NULL OR isfinite(judged_at))
    AND (overruled_at IS NULL OR isfinite(overruled_at))
  )
);

CREATE FUNCTION fix_watches_plan_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'what a fix is checked for never changes after the start'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'fix_watches_plan_immutable';
END
$$;

CREATE TRIGGER fix_watches_plan_immutable BEFORE UPDATE ON fix_watches
  FOR EACH ROW
  WHEN (
    OLD.plan_json IS DISTINCT FROM NEW.plan_json
    OR OLD.solution IS DISTINCT FROM NEW.solution
    OR OLD.started_at IS DISTINCT FROM NEW.started_at
    OR OLD.finding_fingerprint IS DISTINCT FROM NEW.finding_fingerprint
    OR OLD.insight_id IS DISTINCT FROM NEW.insight_id
    OR OLD.suggestion_id IS DISTINCT FROM NEW.suggestion_id
  )
  EXECUTE FUNCTION fix_watches_plan_immutable();

CREATE UNIQUE INDEX fix_watches_one_open_per_finding
  ON fix_watches (finding_fingerprint)
  WHERE finding_fingerprint IS NOT NULL AND state <> 'judged';

CREATE UNIQUE INDEX fix_watches_one_open_per_insight
  ON fix_watches (insight_id) WHERE insight_id IS NOT NULL AND state <> 'judged';

CREATE UNIQUE INDEX fix_watches_one_open_per_suggestion
  ON fix_watches (suggestion_id) WHERE suggestion_id IS NOT NULL AND state <> 'judged';

CREATE INDEX fix_watches_by_finding
  ON fix_watches (finding_fingerprint, id DESC) WHERE finding_fingerprint IS NOT NULL;

CREATE INDEX fix_watches_by_insight
  ON fix_watches (insight_id, id DESC) WHERE insight_id IS NOT NULL;

CREATE INDEX fix_watches_by_suggestion
  ON fix_watches (suggestion_id, id DESC) WHERE suggestion_id IS NOT NULL;

CREATE INDEX fix_watches_due ON fix_watches (next_look_at) WHERE state <> 'judged';

CREATE INDEX fix_watches_by_admin
  ON fix_watches (admin_user_id) WHERE admin_user_id IS NOT NULL;

CREATE TABLE fix_readings (
  watch_id BIGINT NOT NULL REFERENCES fix_watches (id) ON DELETE CASCADE,
  round non_negative_smallint NOT NULL,
  stage fix_stage NOT NULL,
  position non_negative_smallint NOT NULL,
  outcome fix_read_outcome NOT NULL,
  value DOUBLE PRECISION,
  note non_empty_text,
  read_at TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (watch_id, round, stage, position),
  CONSTRAINT fix_readings_only_found_has_a_value CHECK (
    (outcome = 'found') = (value IS NOT NULL)
  ),
  CONSTRAINT fix_readings_only_unreadable_says_why CHECK (
    (outcome = 'unreadable') = (note IS NOT NULL)
  ),
  CONSTRAINT fix_readings_value_finite CHECK (
    value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
  ),
  CONSTRAINT fix_readings_note_length CHECK (octet_length(note) <= 4096),
  CONSTRAINT fix_readings_before_is_round_zero CHECK ((stage = 'before') = (round = 0)),
  CONSTRAINT fix_readings_read_at_finite CHECK (isfinite(read_at))
);

CREATE TABLE fix_events (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  watch_id BIGINT NOT NULL REFERENCES fix_watches (id) ON DELETE CASCADE,
  kind fix_event_kind NOT NULL,
  at TIMESTAMPTZ NOT NULL,
  note non_empty_text,
  version running_version,
  verdict fix_verdict,
  admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT,
  CONSTRAINT fix_events_verdict_of_a_judgement CHECK (
    (kind IN ('judged', 'overruled')) = (verdict IS NOT NULL)
  ),
  CONSTRAINT fix_events_note_length CHECK (octet_length(note) <= 4096),
  CONSTRAINT fix_events_at_finite CHECK (isfinite(at))
);

CREATE INDEX fix_events_by_watch ON fix_events (watch_id, id DESC);

CREATE INDEX fix_events_by_admin
  ON fix_events (admin_user_id) WHERE admin_user_id IS NOT NULL;

ALTER TABLE integration_reads
  ALTER COLUMN token_id DROP NOT NULL,
  ADD COLUMN fix_watch_id BIGINT REFERENCES fix_watches (id) ON DELETE CASCADE,
  ADD CONSTRAINT integration_reads_one_asker CHECK (num_nonnulls(token_id, fix_watch_id) = 1);

CREATE INDEX integration_reads_by_fix_watch
  ON integration_reads (fix_watch_id) WHERE fix_watch_id IS NOT NULL;
