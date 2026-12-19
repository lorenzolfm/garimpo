ALTER TYPE artifact_kind ADD VALUE 'step_artifact';

ALTER TABLE job_artifacts DROP CONSTRAINT job_artifacts_state;

ALTER TABLE job_artifacts ADD CONSTRAINT job_artifacts_state CHECK (
  CASE kind
    WHEN 'crash' THEN TRUE
    WHEN 'corpus_summary' THEN acknowledged_at IS NULL
    WHEN 'mutation_report' THEN acknowledged_at IS NULL
    WHEN 'step_artifact' THEN acknowledged_at IS NULL
    ELSE FALSE
  END
);

DROP INDEX job_artifacts_retention_candidates;

CREATE INDEX job_artifacts_retention_candidates
  ON job_artifacts (created_at, id)
  WHERE kind = 'mutation_report'
    OR kind = 'step_artifact'
    OR (kind = 'crash' AND acknowledged_at IS NOT NULL);
