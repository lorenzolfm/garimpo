ALTER TYPE insight_metric ADD VALUE 'mutation_cluster_survivors';

CREATE OR REPLACE FUNCTION insight_metric_value_valid(
  metric insight_metric,
  val DOUBLE PRECISION
) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    val <> 'NaN'::float8
    AND val <> 'Infinity'::float8
    AND val <> '-Infinity'::float8
    AND val >= 0.0
    AND (
      CASE metric::text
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
        WHEN 'mutation_cluster_survivors' THEN val = trunc(val) AND val <= 4294967295.0
        ELSE FALSE
      END
    )
$$;

ALTER TABLE insights
  DROP CONSTRAINT insights_metric_scope_compatible,
  ADD CONSTRAINT insights_metric_scope_compatible CHECK (
    CASE metric::text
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
      WHEN 'mutation_cluster_survivors' THEN scope_kind = 'project'
      ELSE FALSE
    END
  );
