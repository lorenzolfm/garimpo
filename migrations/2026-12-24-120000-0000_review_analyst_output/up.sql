CREATE TYPE insight_dismissal AS ENUM ('wrong', 'known', 'not_worth_it');

CREATE TYPE better_direction AS ENUM ('lower', 'higher');

CREATE TYPE analyst_insight_outcome AS ENUM ('improved', 'no_change', 'worse', 'unclear');

ALTER TABLE probe_proposals
  ADD COLUMN points_json JSONB,
  ADD COLUMN decided_at TIMESTAMPTZ,
  ADD COLUMN reject_reason analyst_prose,
  ADD COLUMN probe_id BIGINT REFERENCES project_probes (id) ON DELETE SET NULL,
  DROP CONSTRAINT probe_proposals_project_name_unique,
  ADD CONSTRAINT probe_proposals_points_array CHECK (
    points_json IS NULL OR jsonb_typeof(points_json) = 'array'
  ),
  ADD CONSTRAINT probe_proposals_decided_once CHECK (
    CASE
      WHEN decided_at IS NULL THEN reject_reason IS NULL AND probe_id IS NULL
      ELSE reject_reason IS NULL OR probe_id IS NULL
    END
  ),
  ADD CONSTRAINT probe_proposals_decided_at_valid CHECK (
    decided_at IS NULL OR decided_at >= created_at AND isfinite(decided_at)
  );

CREATE UNIQUE INDEX probe_proposals_project_name_unique ON probe_proposals (project_id, name)
  WHERE decided_at IS NULL;

CREATE INDEX probe_proposals_by_project ON probe_proposals (project_id, id DESC);

CREATE INDEX probe_proposals_by_probe ON probe_proposals (probe_id) WHERE probe_id IS NOT NULL;

CREATE FUNCTION probe_proposals_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (to_jsonb(NEW) - ARRAY['decided_at', 'reject_reason', 'probe_id'])
    IS DISTINCT FROM (to_jsonb(OLD) - ARRAY['decided_at', 'reject_reason', 'probe_id']) THEN
    RAISE EXCEPTION 'what an agent proposed is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'probe_proposals_transitions';
  END IF;
  IF OLD.decided_at IS NOT NULL
    AND ((NEW.decided_at, NEW.reject_reason) IS DISTINCT FROM (OLD.decided_at, OLD.reject_reason)
      OR NEW.probe_id IS NOT NULL AND NEW.probe_id IS DISTINCT FROM OLD.probe_id) THEN
    RAISE EXCEPTION 'a proposed probe is answered once'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'probe_proposals_transitions';
  END IF;
  IF OLD.decided_at IS NULL AND NEW.decided_at IS NOT NULL
    AND NEW.reject_reason IS NULL AND NEW.probe_id IS NULL THEN
    RAISE EXCEPTION 'an answer names the probe it made, or why there is none'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'probe_proposals_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER probe_proposals_transitions BEFORE UPDATE ON probe_proposals
  FOR EACH ROW EXECUTE FUNCTION probe_proposals_transitions();

ALTER TABLE analyst_insight_evidence
  ADD COLUMN feed_id BIGINT REFERENCES data_source_feeds (id) ON DELETE SET NULL,
  ADD COLUMN scoped_query observability_probe_query,
  ADD COLUMN labels_json JSONB,
  ADD COLUMN points_json JSONB,
  ADD CONSTRAINT analyst_insight_evidence_labels_object CHECK (
    labels_json IS NULL OR jsonb_typeof(labels_json) = 'object'
  ),
  ADD CONSTRAINT analyst_insight_evidence_points_array CHECK (
    points_json IS NULL OR jsonb_typeof(points_json) = 'array'
  );

CREATE INDEX analyst_insight_evidence_by_feed ON analyst_insight_evidence (feed_id)
  WHERE feed_id IS NOT NULL;

CREATE TABLE analyst_insight_options (
  insight_id BIGINT NOT NULL REFERENCES analyst_insights (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  title insight_title NOT NULL,
  summary analyst_prose NOT NULL,
  impact analyst_prose NOT NULL,
  scope analyst_prose NOT NULL,
  risk analyst_prose NOT NULL,
  risk_level suggestion_level NOT NULL,
  brief loop_text NOT NULL,
  PRIMARY KEY (insight_id, position),
  CONSTRAINT analyst_insight_options_at_most_three CHECK (position <= 2)
);

ALTER TABLE analyst_insights
  ADD COLUMN importance analyst_prose,
  ADD COLUMN confidence suggestion_level,
  ADD COLUMN recommended_position non_negative_smallint,
  ADD COLUMN tracked_position non_negative_smallint,
  ADD COLUMN tracked_better better_direction,
  ADD COLUMN dismissed_at TIMESTAMPTZ,
  ADD COLUMN dismissal insight_dismissal,
  ADD COLUMN dismiss_note analyst_prose,
  ADD COLUMN handoff_until TIMESTAMPTZ,
  ADD COLUMN chosen_position non_negative_smallint,
  ADD COLUMN issue_number positive_integer,
  ADD COLUMN issue_url github_issue_url,
  ADD COLUMN filed_at TIMESTAMPTZ,
  ADD COLUMN issue_closed_at TIMESTAMPTZ,
  ADD COLUMN measure_after TIMESTAMPTZ,
  ADD COLUMN measured_at TIMESTAMPTZ,
  ADD COLUMN outcome analyst_insight_outcome,
  ADD COLUMN outcome_value DOUBLE PRECISION,
  ADD COLUMN outcome_window_start TIMESTAMPTZ,
  ADD COLUMN outcome_window_end TIMESTAMPTZ,
  ADD COLUMN outcome_points_json JSONB,
  DROP CONSTRAINT analyst_insights_fingerprint_unique,
  ADD CONSTRAINT analyst_insights_recommended_fkey FOREIGN KEY (id, recommended_position)
    REFERENCES analyst_insight_options (insight_id, position)
    DEFERRABLE INITIALLY DEFERRED,
  ADD CONSTRAINT analyst_insights_chosen_fkey FOREIGN KEY (id, chosen_position)
    REFERENCES analyst_insight_options (insight_id, position),
  ADD CONSTRAINT analyst_insights_tracked_fkey FOREIGN KEY (id, tracked_position)
    REFERENCES analyst_insight_evidence (insight_id, position)
    DEFERRABLE INITIALLY DEFERRED,
  ADD CONSTRAINT analyst_insights_reviewable CHECK (
    (importance IS NULL) = (confidence IS NULL)
    AND (importance IS NULL) = (recommended_position IS NULL)
    AND (tracked_position IS NULL) = (tracked_better IS NULL)
  ),
  ADD CONSTRAINT analyst_insights_state_machine CHECK (
    (dismissed_at IS NULL) = (dismissal IS NULL)
    AND (dismiss_note IS NULL OR dismissal IS NOT NULL)
    AND (issue_number IS NULL) = (issue_url IS NULL)
    AND (issue_number IS NULL) = (filed_at IS NULL)
    AND (issue_number IS NULL OR dismissed_at IS NULL)
    AND (handoff_until IS NULL OR issue_number IS NULL AND dismissed_at IS NULL)
    AND (chosen_position IS NULL OR issue_number IS NOT NULL)
    AND (issue_closed_at IS NULL OR issue_number IS NOT NULL)
    AND (measure_after IS NULL OR issue_closed_at IS NOT NULL AND tracked_position IS NOT NULL)
    AND (outcome IS NULL OR issue_closed_at IS NOT NULL AND tracked_position IS NOT NULL)
  ),
  ADD CONSTRAINT analyst_insights_outcome_measured CHECK (
    (outcome IS NULL) = (measured_at IS NULL)
    AND (outcome IS NULL) = (outcome_window_start IS NULL)
    AND (outcome IS NULL) = (outcome_window_end IS NULL)
    AND (outcome IS NULL) = (outcome_points_json IS NULL)
    AND (outcome IS NOT NULL OR outcome_value IS NULL)
    AND (outcome IS NULL OR outcome = 'unclear' OR outcome_value IS NOT NULL)
    AND (
      outcome_value IS NULL
      OR outcome_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
    )
    AND (outcome_points_json IS NULL OR jsonb_typeof(outcome_points_json) = 'array')
  ),
  ADD CONSTRAINT analyst_insights_times_valid CHECK (
    (dismissed_at IS NULL OR dismissed_at >= created_at AND isfinite(dismissed_at))
    AND (handoff_until IS NULL OR isfinite(handoff_until))
    AND (filed_at IS NULL OR filed_at >= created_at AND isfinite(filed_at))
    AND (issue_closed_at IS NULL OR isfinite(issue_closed_at))
    AND (measure_after IS NULL OR isfinite(measure_after))
    AND (measured_at IS NULL OR measured_at >= outcome_window_end AND isfinite(measured_at))
    AND (outcome_window_start IS NULL OR outcome_window_start < outcome_window_end
      AND isfinite(outcome_window_start))
  );

CREATE UNIQUE INDEX analyst_insights_fingerprint_unique
  ON analyst_insights (project_id, fingerprint_sha256)
  WHERE dismissed_at IS NULL AND outcome IS NULL;

CREATE INDEX analyst_insights_by_project ON analyst_insights (project_id, id DESC);

CREATE INDEX analyst_insights_filed ON analyst_insights (id)
  WHERE issue_number IS NOT NULL AND issue_closed_at IS NULL;

CREATE INDEX analyst_insights_to_measure ON analyst_insights (measure_after)
  WHERE measure_after IS NOT NULL;

CREATE FUNCTION analyst_insights_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.id, NEW.public_id, NEW.analysis_id, NEW.project_id, NEW.severity, NEW.title,
      NEW.summary, NEW.action, NEW.fingerprint_sha256, NEW.created_at, NEW.importance,
      NEW.confidence, NEW.recommended_position, NEW.tracked_position, NEW.tracked_better)
    IS DISTINCT FROM
     (OLD.id, OLD.public_id, OLD.analysis_id, OLD.project_id, OLD.severity, OLD.title,
      OLD.summary, OLD.action, OLD.fingerprint_sha256, OLD.created_at, OLD.importance,
      OLD.confidence, OLD.recommended_position, OLD.tracked_position, OLD.tracked_better) THEN
    RAISE EXCEPTION 'what an agent found is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  IF OLD.dismissed_at IS NOT NULL THEN
    RAISE EXCEPTION 'a dismissed insight never changes'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  IF OLD.issue_number IS NOT NULL
    AND (NEW.issue_number, NEW.issue_url, NEW.chosen_position, NEW.filed_at)
      IS DISTINCT FROM (OLD.issue_number, OLD.issue_url, OLD.chosen_position, OLD.filed_at) THEN
    RAISE EXCEPTION 'the issue of an insight is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  IF OLD.issue_closed_at IS NOT NULL
    AND NEW.issue_closed_at IS DISTINCT FROM OLD.issue_closed_at THEN
    RAISE EXCEPTION 'the end of an issue is recorded once'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  IF OLD.outcome IS NOT NULL AND NEW.outcome IS NULL THEN
    RAISE EXCEPTION 'a measured insight stays measured'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyst_insights_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyst_insights_transitions BEFORE UPDATE ON analyst_insights
  FOR EACH ROW EXECUTE FUNCTION analyst_insights_transitions();

CREATE TABLE job_log_reads (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  token_id BIGINT NOT NULL REFERENCES mcp_tokens (id) ON DELETE CASCADE,
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  start_byte non_negative_bigint NOT NULL,
  end_byte non_negative_bigint NOT NULL,
  read_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT job_log_reads_range_valid CHECK (start_byte < end_byte),
  CONSTRAINT job_log_reads_read_at_finite CHECK (isfinite(read_at))
);

CREATE INDEX job_log_reads_by_token ON job_log_reads (token_id, id);

CREATE INDEX job_log_reads_by_job ON job_log_reads (job_id);

CREATE INDEX job_log_reads_by_read_at ON job_log_reads (read_at);
