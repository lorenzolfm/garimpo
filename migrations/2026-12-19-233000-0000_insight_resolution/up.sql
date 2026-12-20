ALTER TABLE insights
  ADD COLUMN resolved_at TIMESTAMPTZ,
  ADD COLUMN resolved_reason non_empty_text,
  ADD CONSTRAINT insights_resolution_is_complete CHECK (
    (resolved_at IS NULL) = (resolved_reason IS NULL)
  ),
  ADD CONSTRAINT insights_resolution_is_filed CHECK (
    resolved_at IS NULL OR github_issue_number IS NOT NULL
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
     OR (OLD.state = 'tracking' AND NEW.state IN ('tracking', 'improved', 'no_change', 'worse'))
     OR (OLD.state = 'improved' AND NEW.state IN ('improved', 'worse'))
     OR (OLD.state = 'no_change' AND NEW.state IN ('no_change', 'worse'))
     OR (OLD.state = 'worse' AND NEW.state = 'worse') THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid insight state transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'insights_state_transition';
END
$$;
