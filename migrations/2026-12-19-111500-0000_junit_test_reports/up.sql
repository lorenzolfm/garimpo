ALTER TYPE artifact_kind ADD VALUE 'junit_report';

ALTER TABLE job_artifacts
  DROP CONSTRAINT job_artifacts_state,
  ADD CONSTRAINT job_artifacts_state CHECK (
    CASE kind::text
      WHEN 'crash' THEN TRUE
      WHEN 'corpus_summary' THEN acknowledged_at IS NULL
      WHEN 'mutation_report' THEN acknowledged_at IS NULL
      WHEN 'junit_report' THEN acknowledged_at IS NULL
      ELSE FALSE
    END
  );

DROP INDEX job_artifacts_retention_candidates;

CREATE INDEX job_artifacts_retention_candidates
  ON job_artifacts (created_at, id)
  WHERE kind <> 'corpus_summary' AND (kind <> 'crash' OR acknowledged_at IS NOT NULL);

CREATE TABLE job_test_reports (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  attempt non_negative_smallint NOT NULL CHECK (attempt > 0),
  report_json JSONB NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL CHECK (isfinite(updated_at)),
  PRIMARY KEY (job_id, attempt),
  CONSTRAINT job_test_reports_json_object CHECK (jsonb_typeof(report_json) = 'object')
);
