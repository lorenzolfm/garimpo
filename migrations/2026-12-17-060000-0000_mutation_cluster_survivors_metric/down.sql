DELETE FROM insights WHERE metric = 'mutation_cluster_survivors';

ALTER TABLE insights
  DROP CONSTRAINT insights_metric_scope_compatible,
  DROP CONSTRAINT insights_baseline_value_valid,
  DROP CONSTRAINT insights_result_value_valid;

DROP FUNCTION insight_metric_value_valid(insight_metric, DOUBLE PRECISION);

ALTER TYPE insight_metric RENAME TO insight_metric_with_mutation_cluster_survivors;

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

ALTER TABLE insights
  ALTER COLUMN metric TYPE insight_metric USING metric::text::insight_metric;

DROP TYPE insight_metric_with_mutation_cluster_survivors;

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

ALTER TABLE insights
  ADD CONSTRAINT insights_metric_scope_compatible CHECK (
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
  ADD CONSTRAINT insights_baseline_value_valid CHECK (
    insight_metric_value_valid(metric, baseline_value)
  ),
  ADD CONSTRAINT insights_result_value_valid CHECK (
    result_value IS NULL OR insight_metric_value_valid(metric, result_value)
  );
