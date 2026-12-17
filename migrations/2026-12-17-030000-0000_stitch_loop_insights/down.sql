DROP INDEX insights_by_project_signal_rank;
DROP INDEX insights_active_fingerprint_unique;

DELETE FROM insights WHERE state = 'dismissed';

CREATE OR REPLACE FUNCTION insights_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.project_id <> OLD.project_id
     OR NEW.metric <> OLD.metric
     OR NEW.scope_kind <> OLD.scope_kind
     OR NEW.scope_value IS DISTINCT FROM OLD.scope_value
     OR NEW.baseline_value <> OLD.baseline_value
     OR NEW.baseline_window_start <> OLD.baseline_window_start
     OR NEW.baseline_window_end <> OLD.baseline_window_end
     OR NEW.baseline_sample_count <> OLD.baseline_sample_count
     OR NEW.threshold_ratio <> OLD.threshold_ratio
     OR NEW.reflect_window_days <> OLD.reflect_window_days
     OR NEW.reflect_min_runs <> OLD.reflect_min_runs
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'insight identity and baseline fields are immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'insights_state_transition';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'insight updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'insights_state_transition';
  END IF;
  IF OLD.tracking_started_at IS NOT NULL
     AND (
       NEW.tracking_started_at IS DISTINCT FROM OLD.tracking_started_at
       OR NEW.github_issue_number IS DISTINCT FROM OLD.github_issue_number
     ) THEN
    RAISE EXCEPTION 'tracking_started_at and linked issue are immutable once tracking begins'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'insights_state_transition';
  END IF;
  IF OLD.evaluated_at IS NOT NULL
     AND (NEW.evaluated_at IS NULL OR NEW.evaluated_at < OLD.evaluated_at) THEN
    RAISE EXCEPTION 'insight evaluated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'insights_state_transition';
  END IF;
  IF (OLD.state = 'open' AND NEW.state IN ('open', 'tracking'))
     OR (OLD.state = 'tracking' AND NEW.state IN ('improved', 'no_change', 'worse'))
     OR (OLD.state = 'improved' AND NEW.state IN ('improved', 'worse'))
     OR (OLD.state = 'no_change' AND NEW.state IN ('no_change', 'worse'))
     OR (OLD.state = 'worse' AND NEW.state = 'worse') THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid insight state transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'insights_state_transition';
END
$$;

ALTER TABLE insights
  DROP CONSTRAINT insights_chosen_option_requires_issue,
  DROP CONSTRAINT insights_rank_score_valid,
  DROP CONSTRAINT insights_confidence_valid,
  DROP CONSTRAINT insights_options_is_bounded_array,
  DROP CONSTRAINT insights_evidence_is_object,
  DROP CONSTRAINT insights_state_fields;

DROP INDEX insights_open_with_issue;
DROP INDEX insights_tracking;
DROP INDEX insights_evaluated;

ALTER TYPE insight_state RENAME TO insight_state_with_dismissed;

CREATE TYPE insight_state AS ENUM (
  'open',
  'tracking',
  'improved',
  'no_change',
  'worse'
);

ALTER TABLE insights
  ALTER COLUMN state TYPE insight_state USING state::text::insight_state;

DROP TYPE insight_state_with_dismissed;

ALTER TABLE insights
  ADD CONSTRAINT insights_state_fields CHECK (
    CASE state
      WHEN 'open' THEN
        tracking_started_at IS NULL
        AND result_value IS NULL
        AND result_window_start IS NULL
        AND result_window_end IS NULL
        AND result_sample_count IS NULL
        AND evaluated_at IS NULL
      WHEN 'tracking' THEN
        github_issue_number IS NOT NULL
        AND tracking_started_at IS NOT NULL
        AND result_value IS NULL
        AND result_window_start IS NULL
        AND result_window_end IS NULL
        AND result_sample_count IS NULL
        AND evaluated_at IS NULL
      WHEN 'improved' THEN
        github_issue_number IS NOT NULL
        AND tracking_started_at IS NOT NULL
        AND result_value IS NOT NULL
        AND result_window_start IS NOT NULL
        AND result_window_end IS NOT NULL
        AND result_sample_count IS NOT NULL
        AND evaluated_at IS NOT NULL
      WHEN 'no_change' THEN
        github_issue_number IS NOT NULL
        AND tracking_started_at IS NOT NULL
        AND result_value IS NOT NULL
        AND result_window_start IS NOT NULL
        AND result_window_end IS NOT NULL
        AND result_sample_count IS NOT NULL
        AND evaluated_at IS NOT NULL
      WHEN 'worse' THEN
        github_issue_number IS NOT NULL
        AND tracking_started_at IS NOT NULL
        AND result_value IS NOT NULL
        AND result_window_start IS NOT NULL
        AND result_window_end IS NOT NULL
        AND result_sample_count IS NOT NULL
        AND evaluated_at IS NOT NULL
      ELSE FALSE
    END
  );

CREATE INDEX insights_open_with_issue
  ON insights (project_id, id) WHERE state = 'open' AND github_issue_number IS NOT NULL;

CREATE INDEX insights_tracking
  ON insights (tracking_started_at, id) WHERE state = 'tracking';

CREATE INDEX insights_evaluated
  ON insights (evaluated_at, id) WHERE state IN ('improved', 'no_change', 'worse');

ALTER TABLE insights
  DROP COLUMN chosen_option,
  DROP COLUMN rank_score,
  DROP COLUMN confidence,
  DROP COLUMN expected_impact,
  DROP COLUMN options_json,
  DROP COLUMN evidence_json,
  DROP COLUMN summary,
  DROP COLUMN fingerprint,
  DROP COLUMN signal_kind;

DROP DOMAIN insight_expected_impact;
DROP DOMAIN insight_summary;
DROP DOMAIN insight_fingerprint;
DROP TYPE insight_signal_kind;
