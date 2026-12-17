ALTER TABLE sentinel_findings DROP CONSTRAINT sentinel_test_evidence;

DELETE FROM sentinel_findings WHERE kind IN ('crash', 'mutants', 'failures');

ALTER TYPE sentinel_probe_kind RENAME TO sentinel_probe_kind_with_tests;

CREATE TYPE sentinel_probe_kind AS ENUM (
  'metric',
  'logs',
  'alert'
);

ALTER TABLE sentinel_findings
  ALTER COLUMN kind TYPE sentinel_probe_kind USING kind::text::sentinel_probe_kind;

DROP TYPE sentinel_probe_kind_with_tests;
