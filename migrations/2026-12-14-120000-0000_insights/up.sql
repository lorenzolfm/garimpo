CREATE TYPE insight_metric AS ENUM (
  'run_duration_p50',
  'run_duration_p95',
  'job_duration_p50',
  'job_duration_p95',
  'queue_wait_p50',
  'queue_wait_p95',
  'worker_utilisation',
  'failure_rate',
  'infra_failure_rate',
  'code_failure_rate',
  'flaky_rate'
);

CREATE TYPE insight_scope_kind AS ENUM (
  'project',
  'check',
  'machine'
);

CREATE TYPE insight_state AS ENUM (
  'open',
  'tracking',
  'improved',
  'no_change',
  'worse'
);

CREATE DOMAIN insight_title AS non_empty_text
  CONSTRAINT insight_title_bounds CHECK (
    octet_length(VALUE) <= 200
    AND VALUE !~ '[\x01-\x1f\x7f]'
  );

CREATE DOMAIN insight_action AS non_empty_text
  CONSTRAINT insight_action_bounds CHECK (
    octet_length(VALUE) <= 1024
    AND VALUE !~ '[\x01-\x08\x0b-\x1f\x7f]'
  );

CREATE FUNCTION insight_metric_value_valid(
  metric insight_metric,
  val DOUBLE PRECISION
) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    val <> 'NaN'::float8
    AND val <> 'Infinity'::float8
    AND val <> '-Infinity'::float8
    AND val >= 0.0
    AND (
      CASE metric
        WHEN 'run_duration_p50' THEN TRUE
        WHEN 'run_duration_p95' THEN TRUE
        WHEN 'job_duration_p50' THEN TRUE
        WHEN 'job_duration_p95' THEN TRUE
        WHEN 'queue_wait_p50' THEN TRUE
        WHEN 'queue_wait_p95' THEN TRUE
        WHEN 'worker_utilisation' THEN val <= 1.0
        WHEN 'failure_rate' THEN val <= 1.0
        WHEN 'infra_failure_rate' THEN val <= 1.0
        WHEN 'code_failure_rate' THEN val <= 1.0
        WHEN 'flaky_rate' THEN val <= 1.0
        ELSE FALSE
      END
    )
$$;

CREATE FUNCTION insights_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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

CREATE TABLE insights (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT insights_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  metric insight_metric NOT NULL,
  scope_kind insight_scope_kind NOT NULL,
  scope_value non_empty_text,
  title insight_title NOT NULL,
  action insight_action NOT NULL,
  baseline_value DOUBLE PRECISION NOT NULL,
  baseline_window_start TIMESTAMPTZ NOT NULL,
  baseline_window_end TIMESTAMPTZ NOT NULL,
  baseline_sample_count non_negative_integer NOT NULL,
  threshold_ratio DOUBLE PRECISION NOT NULL,
  reflect_window_days positive_smallint NOT NULL,
  reflect_min_runs positive_integer NOT NULL,
  github_issue_number positive_integer,
  state insight_state NOT NULL,
  tracking_started_at TIMESTAMPTZ,
  result_value DOUBLE PRECISION,
  result_window_start TIMESTAMPTZ,
  result_window_end TIMESTAMPTZ,
  result_sample_count non_negative_integer,
  evaluated_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT insights_scope_consistent CHECK (
    CASE scope_kind
      WHEN 'project' THEN scope_value IS NULL
      WHEN 'check' THEN
        scope_value IS NOT NULL
        AND scope_value::text ~ '^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$'
      WHEN 'machine' THEN
        scope_value IS NOT NULL
        AND scope_value::text ~ '^[a-z0-9]+(-[a-z0-9]+)*$'
        AND octet_length(scope_value::text) <= 64
      ELSE FALSE
    END
  ),
  CONSTRAINT insights_metric_scope_compatible CHECK (
    CASE metric
      WHEN 'worker_utilisation' THEN scope_kind = 'machine'
      WHEN 'run_duration_p50' THEN scope_kind = 'project'
      WHEN 'run_duration_p95' THEN scope_kind = 'project'
      WHEN 'job_duration_p50' THEN TRUE
      WHEN 'job_duration_p95' THEN TRUE
      WHEN 'queue_wait_p50' THEN TRUE
      WHEN 'queue_wait_p95' THEN TRUE
      WHEN 'failure_rate' THEN TRUE
      WHEN 'infra_failure_rate' THEN TRUE
      WHEN 'code_failure_rate' THEN TRUE
      WHEN 'flaky_rate' THEN TRUE
      ELSE FALSE
    END
  ),
  CONSTRAINT insights_baseline_value_valid CHECK (
    insight_metric_value_valid(metric, baseline_value)
  ),
  CONSTRAINT insights_result_value_valid CHECK (
    result_value IS NULL OR insight_metric_value_valid(metric, result_value)
  ),
  CONSTRAINT insights_threshold_ratio_valid CHECK (
    threshold_ratio <> 'NaN'::float8
    AND threshold_ratio <> 'Infinity'::float8
    AND threshold_ratio <> '-Infinity'::float8
    AND threshold_ratio > 0.0
    AND threshold_ratio <= 1.0
  ),
  CONSTRAINT insights_reflect_window_bounds CHECK (
    reflect_window_days <= 365 AND reflect_min_runs <= 100000
  ),
  CONSTRAINT insights_state_fields CHECK (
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
  ),
  CONSTRAINT insights_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
    AND isfinite(baseline_window_start)
    AND isfinite(baseline_window_end)
    AND baseline_window_end > baseline_window_start
    AND baseline_window_end <= created_at
    AND (tracking_started_at IS NULL OR isfinite(tracking_started_at))
    AND (
      result_window_start IS NULL
      OR (
        isfinite(result_window_start)
        AND isfinite(result_window_end)
        AND result_window_end > result_window_start
        AND result_window_start >= tracking_started_at
      )
    )
    AND (
      evaluated_at IS NULL
      OR (
        isfinite(evaluated_at)
        AND evaluated_at >= tracking_started_at
        AND evaluated_at >= result_window_end
      )
    )
  )
);

CREATE INDEX insights_by_project_created
  ON insights (project_id, created_at DESC, id DESC);

CREATE INDEX insights_by_project_issue
  ON insights (project_id, github_issue_number) WHERE github_issue_number IS NOT NULL;

CREATE INDEX insights_open_with_issue
  ON insights (project_id, id) WHERE state = 'open' AND github_issue_number IS NOT NULL;

CREATE INDEX insights_tracking
  ON insights (tracking_started_at, id) WHERE state = 'tracking';

CREATE INDEX insights_evaluated
  ON insights (evaluated_at, id) WHERE state IN ('improved', 'no_change', 'worse');

CREATE INDEX jobs_by_worker_started
  ON jobs (worker_id, started_at) WHERE worker_id IS NOT NULL AND started_at IS NOT NULL;

CREATE TRIGGER insights_state_transition BEFORE UPDATE ON insights
  FOR EACH ROW EXECUTE FUNCTION insights_state_transition();
