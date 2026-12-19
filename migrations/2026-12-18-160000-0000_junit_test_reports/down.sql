DROP TABLE job_test_reports;

DELETE FROM job_artifacts WHERE kind = 'junit_report';

ALTER TYPE artifact_kind RENAME TO artifact_kind_with_junit_report;

CREATE TYPE artifact_kind AS ENUM (
  'crash',
  'corpus_summary',
  'mutation_report'
);

ALTER TABLE job_artifacts
  ALTER COLUMN kind TYPE artifact_kind USING kind::text::artifact_kind;

DROP TYPE artifact_kind_with_junit_report;
