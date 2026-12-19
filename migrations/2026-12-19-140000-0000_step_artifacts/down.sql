DELETE FROM job_artifacts WHERE kind = 'step_artifact';

DROP INDEX job_artifacts_retention_candidates;
DROP INDEX job_artifacts_protected_sizes;
DROP INDEX job_artifacts_unacknowledged_crashes_by_id;

ALTER TABLE job_artifacts DROP CONSTRAINT job_artifacts_state;

ALTER TYPE artifact_kind RENAME TO artifact_kind_with_step_artifact;
CREATE TYPE artifact_kind AS ENUM (
  'crash',
  'corpus_summary',
  'mutation_report',
  'junit_report'
);
ALTER TABLE job_artifacts ALTER COLUMN kind TYPE artifact_kind
  USING kind::TEXT::artifact_kind;
DROP TYPE artifact_kind_with_step_artifact;

ALTER TABLE job_artifacts ADD CONSTRAINT job_artifacts_state CHECK (
  CASE kind::text
    WHEN 'crash' THEN TRUE
    WHEN 'corpus_summary' THEN acknowledged_at IS NULL
    WHEN 'mutation_report' THEN acknowledged_at IS NULL
    WHEN 'junit_report' THEN acknowledged_at IS NULL
    ELSE FALSE
  END
);

CREATE INDEX job_artifacts_retention_candidates
  ON job_artifacts (created_at, id)
  WHERE kind <> 'corpus_summary' AND (kind <> 'crash' OR acknowledged_at IS NOT NULL);

CREATE INDEX job_artifacts_protected_sizes
  ON job_artifacts (size_bytes)
  WHERE kind = 'corpus_summary' OR (kind = 'crash' AND acknowledged_at IS NULL);

CREATE INDEX job_artifacts_unacknowledged_crashes_by_id
  ON job_artifacts (id DESC)
  WHERE kind = 'crash' AND acknowledged_at IS NULL;
