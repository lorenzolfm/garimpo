CREATE TYPE insight_signal_kind AS ENUM (
  'fuzz',
  'mutation',
  'logs',
  'metrics',
  'traces',
  'ci'
);

ALTER TYPE insight_state ADD VALUE 'dismissed';

CREATE DOMAIN insight_fingerprint AS non_empty_text
  CONSTRAINT insight_fingerprint_bounds CHECK (
    octet_length(VALUE) <= 128
    AND VALUE ~ '^[a-z0-9][a-z0-9._:/-]{0,127}$'
  );

CREATE DOMAIN insight_summary AS non_empty_text
  CONSTRAINT insight_summary_bounds CHECK (
    octet_length(VALUE) <= 512
    AND VALUE !~ '[\x01-\x08\x0b-\x1f\x7f]'
  );

CREATE DOMAIN insight_expected_impact AS non_empty_text
  CONSTRAINT insight_expected_impact_bounds CHECK (
    octet_length(VALUE) <= 256
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

ALTER TABLE insights
  ADD COLUMN signal_kind insight_signal_kind,
  ADD COLUMN fingerprint insight_fingerprint,
  ADD COLUMN summary insight_summary,
  ADD COLUMN evidence_json JSONB,
  ADD COLUMN options_json JSONB,
  ADD COLUMN expected_impact insight_expected_impact,
  ADD COLUMN confidence DOUBLE PRECISION,
  ADD COLUMN rank_score DOUBLE PRECISION,
  ADD COLUMN chosen_option insight_title;

ALTER TABLE insights DISABLE TRIGGER insights_state_transition;

UPDATE insights
SET
  signal_kind = 'ci',
  evidence_json = '{}'::jsonb,
  options_json = '[]'::jsonb,
  confidence = 0.5,
  rank_score = 0.0;

ALTER TABLE insights ENABLE TRIGGER insights_state_transition;

ALTER TABLE insights
  ALTER COLUMN signal_kind SET NOT NULL,
  ALTER COLUMN evidence_json SET NOT NULL,
  ALTER COLUMN options_json SET NOT NULL,
  ALTER COLUMN confidence SET NOT NULL,
  ALTER COLUMN rank_score SET NOT NULL;

ALTER TABLE insights
  DROP CONSTRAINT insights_state_fields,
  ADD CONSTRAINT insights_state_fields CHECK (
    CASE state::text
      WHEN 'open' THEN
        tracking_started_at IS NULL
        AND result_value IS NULL
        AND result_window_start IS NULL
        AND result_window_end IS NULL
        AND result_sample_count IS NULL
        AND evaluated_at IS NULL
      WHEN 'dismissed' THEN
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
  ),
  ADD CONSTRAINT insights_evidence_is_object CHECK (
    jsonb_typeof(evidence_json) = 'object'
  ),
  ADD CONSTRAINT insights_options_is_bounded_array CHECK (
    jsonb_typeof(options_json) = 'array'
    AND jsonb_array_length(options_json) <= 8
  ),
  ADD CONSTRAINT insights_confidence_valid CHECK (
    confidence <> 'NaN'::float8
    AND confidence <> 'Infinity'::float8
    AND confidence <> '-Infinity'::float8
    AND confidence >= 0.0
    AND confidence <= 1.0
  ),
  ADD CONSTRAINT insights_rank_score_valid CHECK (
    rank_score <> 'NaN'::float8
    AND rank_score <> 'Infinity'::float8
    AND rank_score <> '-Infinity'::float8
    AND rank_score >= 0.0
  ),
  ADD CONSTRAINT insights_chosen_option_requires_issue CHECK (
    chosen_option IS NULL OR github_issue_number IS NOT NULL
  );

CREATE OR REPLACE FUNCTION insights_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.project_id <> OLD.project_id
     OR NEW.signal_kind <> OLD.signal_kind
     OR NEW.fingerprint IS DISTINCT FROM OLD.fingerprint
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
  IF OLD.github_issue_number IS NOT NULL
     AND (
       NEW.github_issue_number IS DISTINCT FROM OLD.github_issue_number
       OR NEW.chosen_option IS DISTINCT FROM OLD.chosen_option
     ) THEN
    RAISE EXCEPTION 'linked github_issue_number and chosen_option are immutable once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'insights_state_transition';
  END IF;
  IF (OLD.state <> 'open' OR OLD.github_issue_number IS NOT NULL)
     AND (
       NEW.title <> OLD.title
       OR NEW.summary IS DISTINCT FROM OLD.summary
       OR NEW.action <> OLD.action
       OR NEW.evidence_json <> OLD.evidence_json
       OR NEW.options_json <> OLD.options_json
       OR NEW.expected_impact IS DISTINCT FROM OLD.expected_impact
       OR NEW.confidence <> OLD.confidence
       OR NEW.rank_score <> OLD.rank_score
     ) THEN
    RAISE EXCEPTION 'insight content is immutable once filed, dismissed, or tracking'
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
  IF (OLD.state = 'open' AND NEW.state IN ('open', 'tracking', 'dismissed'))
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

CREATE UNIQUE INDEX insights_active_fingerprint_unique
  ON insights (project_id, fingerprint)
  WHERE fingerprint IS NOT NULL AND state NOT IN ('improved', 'no_change', 'worse');

CREATE INDEX insights_by_project_signal_rank
  ON insights (project_id, signal_kind, rank_score DESC, confidence DESC, id DESC);
