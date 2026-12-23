ALTER TYPE analysis_kind ADD VALUE 'suggest';
ALTER TYPE analysis_trigger ADD VALUE 'cadence';
ALTER TYPE analysis_item ADD VALUE 'suggestion';

CREATE TYPE loop_cadence AS ENUM ('manual', 'daily', 'weekly');

CREATE TYPE context_kind AS ENUM ('link', 'note', 'instruction');

CREATE TYPE suggestion_state AS ENUM (
  'new',
  'started',
  'in_progress',
  'ready_for_review',
  'merged',
  'closed',
  'reflected',
  'dismissed'
);

CREATE TYPE suggestion_level AS ENUM ('low', 'medium', 'high');

CREATE TYPE suggestion_outcome AS ENUM ('worked', 'did_not_work', 'unclear');

CREATE DOMAIN loop_name AS non_empty_text
  CONSTRAINT loop_name_bounds CHECK (
    octet_length(VALUE) <= 80
    AND VALUE = btrim(VALUE)
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE DOMAIN loop_text AS non_empty_text
  CONSTRAINT loop_text_bounds CHECK (
    octet_length(VALUE) <= 8192
    AND VALUE !~ '[\x01-\x08\x0b-\x1f\x7f]'
  );

CREATE DOMAIN context_url AS TEXT
  CONSTRAINT context_url_https CHECK (
    octet_length(VALUE) <= 2048
    AND VALUE ~ '^https://[^/?#[:space:][:cntrl:]]+[^[:space:][:cntrl:]]*$'
  );

CREATE DOMAIN github_issue_url AS TEXT
  CONSTRAINT github_issue_url_http CHECK (
    octet_length(VALUE) <= 2048
    AND VALUE ~ '^https?://[^/?#[:space:][:cntrl:]]+[^[:space:][:cntrl:]]*$'
  );

CREATE TABLE project_context_items (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT project_context_items_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind context_kind NOT NULL,
  title loop_name NOT NULL,
  url context_url,
  body loop_text,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT project_context_items_fields_by_kind CHECK (
    (kind = 'link') = (url IS NOT NULL)
    AND (kind = 'link' OR body IS NOT NULL)
  ),
  CONSTRAINT project_context_items_created_at_finite CHECK (isfinite(created_at))
);

CREATE INDEX project_context_items_by_project ON project_context_items (project_id, id);

CREATE TABLE loops (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT loops_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  name loop_name NOT NULL,
  objective analyst_prose NOT NULL,
  cadence loop_cadence NOT NULL,
  reads_runs BOOLEAN NOT NULL,
  reads_job_logs BOOLEAN NOT NULL,
  reads_tests BOOLEAN NOT NULL,
  reads_signals BOOLEAN NOT NULL,
  reads_insights BOOLEAN NOT NULL,
  runs_per_week_max positive_smallint NOT NULL,
  tokens_per_week_max positive_bigint NOT NULL,
  paused_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT loops_id_project_unique UNIQUE (id, project_id),
  CONSTRAINT loops_name_unique UNIQUE (project_id, name),
  CONSTRAINT loops_read_evidence CHECK (reads_runs OR reads_tests OR reads_signals),
  CONSTRAINT loops_budget_bounded CHECK (
    runs_per_week_max <= 35
    AND tokens_per_week_max BETWEEN 100000 AND 100000000
  ),
  CONSTRAINT loops_times_valid CHECK (
    isfinite(created_at)
    AND updated_at >= created_at
    AND isfinite(updated_at)
    AND (paused_at IS NULL OR paused_at >= created_at AND isfinite(paused_at))
  )
);

ALTER TABLE analyses
  ADD COLUMN loop_id BIGINT,
  ADD COLUMN cost_microusd non_negative_bigint,
  ADD CONSTRAINT analyses_id_loop_unique UNIQUE (id, loop_id),
  ADD CONSTRAINT analyses_loop_fkey FOREIGN KEY (loop_id, project_id)
    REFERENCES loops (id, project_id) ON DELETE RESTRICT,
  ADD CONSTRAINT analyses_loop_by_kind CHECK (
    (kind::TEXT = 'suggest') = (loop_id IS NOT NULL)
  ),
  DROP CONSTRAINT analyses_kind_by_trigger,
  ADD CONSTRAINT analyses_kind_by_trigger CHECK (
    CASE trigger::TEXT
      WHEN 'finding' THEN kind::TEXT = 'investigate' AND finding_fingerprint IS NOT NULL
      WHEN 'daily' THEN kind::TEXT = 'investigate' AND finding_fingerprint IS NULL
      WHEN 'cadence' THEN kind::TEXT = 'suggest' AND finding_fingerprint IS NULL
      ELSE kind::TEXT = 'investigate' OR finding_fingerprint IS NULL
    END
  );

DROP INDEX analyses_one_open;

CREATE UNIQUE INDEX analyses_one_open
  ON analyses (project_id, kind, finding_fingerprint, loop_id)
  NULLS NOT DISTINCT
  WHERE state IN ('queued', 'leased', 'verifying');

CREATE INDEX analyses_by_loop ON analyses (loop_id, id DESC)
  WHERE loop_id IS NOT NULL;

CREATE FUNCTION analyses_loop_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.loop_id IS DISTINCT FROM OLD.loop_id THEN
    RAISE EXCEPTION 'the loop of an analysis is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_loop_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyses_loop_immutable BEFORE UPDATE ON analyses
  FOR EACH ROW EXECUTE FUNCTION analyses_loop_immutable();

CREATE TABLE suggestions (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT suggestions_public_id_unique UNIQUE,
  loop_id BIGINT NOT NULL,
  project_id BIGINT NOT NULL,
  analysis_id BIGINT NOT NULL,
  title insight_title NOT NULL,
  problem analyst_prose NOT NULL,
  impact suggestion_level NOT NULL,
  recommended_position non_negative_smallint NOT NULL,
  state suggestion_state NOT NULL,
  handoff_until TIMESTAMPTZ,
  chosen_position non_negative_smallint,
  issue_number positive_integer,
  issue_url github_issue_url,
  pull_request_number positive_integer,
  dismiss_reason analyst_prose,
  outcome suggestion_outcome,
  outcome_note analyst_prose,
  created_at TIMESTAMPTZ NOT NULL,
  state_changed_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT suggestions_loop_fkey FOREIGN KEY (loop_id, project_id)
    REFERENCES loops (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT suggestions_analysis_fkey FOREIGN KEY (analysis_id, loop_id)
    REFERENCES analyses (id, loop_id) ON DELETE RESTRICT,
  CONSTRAINT suggestions_state_machine CHECK (
    (state IN ('new', 'dismissed')) = (issue_number IS NULL)
    AND (issue_number IS NULL) = (issue_url IS NULL)
    AND (issue_number IS NULL) = (chosen_position IS NULL)
    AND (handoff_until IS NULL OR state = 'new')
    AND (state = 'dismissed') = (dismiss_reason IS NOT NULL)
    AND (state = 'reflected') = (outcome IS NOT NULL)
    AND (outcome_note IS NULL OR outcome IS NOT NULL)
    AND CASE state
      WHEN 'in_progress' THEN pull_request_number IS NOT NULL
      WHEN 'ready_for_review' THEN pull_request_number IS NOT NULL
      WHEN 'merged' THEN pull_request_number IS NOT NULL
      WHEN 'reflected' THEN TRUE
      ELSE pull_request_number IS NULL
    END
  ),
  CONSTRAINT suggestions_times_valid CHECK (
    isfinite(created_at)
    AND state_changed_at >= created_at
    AND isfinite(state_changed_at)
    AND (handoff_until IS NULL OR isfinite(handoff_until))
  )
);

CREATE INDEX suggestions_by_loop ON suggestions (loop_id, id DESC);
CREATE INDEX suggestions_by_project ON suggestions (project_id, id DESC);
CREATE INDEX suggestions_by_analysis ON suggestions (analysis_id, loop_id);
CREATE INDEX suggestions_by_state ON suggestions (state, state_changed_at);

CREATE TABLE suggestion_options (
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  title insight_title NOT NULL,
  summary analyst_prose NOT NULL,
  impact analyst_prose NOT NULL,
  scope analyst_prose NOT NULL,
  risk analyst_prose NOT NULL,
  risk_level suggestion_level NOT NULL,
  brief loop_text NOT NULL,
  PRIMARY KEY (suggestion_id, position),
  CONSTRAINT suggestion_options_at_most_three CHECK (position <= 2)
);

ALTER TABLE suggestions
  ADD CONSTRAINT suggestions_recommended_fkey FOREIGN KEY (id, recommended_position)
    REFERENCES suggestion_options (suggestion_id, position)
    DEFERRABLE INITIALLY DEFERRED,
  ADD CONSTRAINT suggestions_chosen_fkey FOREIGN KEY (id, chosen_position)
    REFERENCES suggestion_options (suggestion_id, position);

CREATE FUNCTION suggestions_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.id, NEW.public_id, NEW.loop_id, NEW.project_id, NEW.analysis_id, NEW.title,
      NEW.problem, NEW.impact, NEW.recommended_position, NEW.created_at)
    IS DISTINCT FROM
     (OLD.id, OLD.public_id, OLD.loop_id, OLD.project_id, OLD.analysis_id, OLD.title,
      OLD.problem, OLD.impact, OLD.recommended_position, OLD.created_at) THEN
    RAISE EXCEPTION 'what an agent suggested is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_transitions';
  END IF;
  IF OLD.issue_number IS NOT NULL
    AND (NEW.issue_number, NEW.issue_url, NEW.chosen_position)
      IS DISTINCT FROM (OLD.issue_number, OLD.issue_url, OLD.chosen_position) THEN
    RAISE EXCEPTION 'the issue of a suggestion is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_transitions';
  END IF;
  IF NOT (CASE OLD.state
    WHEN 'new' THEN NEW.state IN ('new', 'started', 'dismissed')
    WHEN 'started' THEN
      NEW.state IN ('started', 'in_progress', 'ready_for_review', 'merged', 'closed')
    WHEN 'in_progress' THEN
      NEW.state IN ('started', 'in_progress', 'ready_for_review', 'merged', 'closed')
    WHEN 'ready_for_review' THEN
      NEW.state IN ('started', 'in_progress', 'ready_for_review', 'merged', 'closed')
    WHEN 'merged' THEN NEW.state = 'reflected'
    WHEN 'closed' THEN NEW.state = 'reflected'
    ELSE FALSE
  END) THEN
    RAISE EXCEPTION 'a suggestion cannot go from % to %', OLD.state, NEW.state
      USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER suggestions_transitions BEFORE UPDATE ON suggestions
  FOR EACH ROW EXECUTE FUNCTION suggestions_transitions();

CREATE TABLE suggestion_signals (
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  note analyst_prose NOT NULL,
  result_id uuidv7 NOT NULL,
  kind project_probe_kind NOT NULL,
  query signal_query_text NOT NULL,
  window_start TIMESTAMPTZ NOT NULL,
  window_end TIMESTAMPTZ NOT NULL,
  measure evidence_measure NOT NULL,
  series analyst_series,
  cited_value DOUBLE PRECISION NOT NULL,
  observed_value DOUBLE PRECISION NOT NULL,
  PRIMARY KEY (suggestion_id, position),
  CONSTRAINT suggestion_signals_measure_by_kind CHECK (
    (kind = 'metrics') = (series IS NOT NULL)
    AND CASE kind
      WHEN 'metrics' THEN measure IN ('last', 'min', 'max', 'mean')
      WHEN 'logs' THEN measure = 'lines'
      WHEN 'traces' THEN measure IN ('spans', 'max_duration_ms')
    END
  ),
  CONSTRAINT suggestion_signals_window_valid CHECK (
    isfinite(window_start) AND isfinite(window_end) AND window_start < window_end
  ),
  CONSTRAINT suggestion_signals_values_finite CHECK (
    cited_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
    AND observed_value NOT IN ('NaN'::float8, 'Infinity'::float8, '-Infinity'::float8)
  )
);

CREATE TABLE suggestion_runs (
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  note analyst_prose NOT NULL,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  PRIMARY KEY (suggestion_id, position)
);

CREATE INDEX suggestion_runs_by_run ON suggestion_runs (run_id);

CREATE TABLE suggestion_events (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  state suggestion_state NOT NULL,
  at TIMESTAMPTZ NOT NULL,
  CONSTRAINT suggestion_events_at_finite CHECK (isfinite(at))
);

CREATE INDEX suggestion_events_by_suggestion ON suggestion_events (suggestion_id, id);

ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/garimpo\.(admin\.v1\.AdminService|'
      || 'v1\.(SchedulesService|ObservabilityService|DataSourcesService|ProjectAnalysisService'
      || '|LoopsService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );
