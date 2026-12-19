ALTER TYPE artifact_kind ADD VALUE 'step_artifact';

ALTER TABLE job_artifacts DROP CONSTRAINT job_artifacts_state;

ALTER TABLE job_artifacts ADD CONSTRAINT job_artifacts_state CHECK (
  CASE kind::text
    WHEN 'crash' THEN TRUE
    WHEN 'corpus_summary' THEN acknowledged_at IS NULL
    WHEN 'mutation_report' THEN acknowledged_at IS NULL
    WHEN 'junit_report' THEN acknowledged_at IS NULL
    WHEN 'step_artifact' THEN acknowledged_at IS NULL
    ELSE FALSE
  END
);
