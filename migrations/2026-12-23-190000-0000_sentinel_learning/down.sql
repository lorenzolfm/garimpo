ALTER TABLE analyses
  DROP CONSTRAINT analyses_fix_of_a_finding,
  DROP COLUMN fix_title,
  DROP COLUMN fix_brief;

DROP TABLE job_failed_tests;

ALTER TABLE sentinel_control
  DROP CONSTRAINT sentinel_control_scorecard_object,
  DROP COLUMN scorecard_json;

DROP TABLE sentinel_changes;
DROP TYPE sentinel_change_status;

DROP TRIGGER sentinel_sightings_count_day ON sentinel_sightings;
DROP FUNCTION sentinel_sightings_count_day();
DROP TABLE sentinel_daily_sightings;

DROP TRIGGER sentinel_findings_outcome ON sentinel_findings;
DROP FUNCTION sentinel_findings_outcome();
DROP FUNCTION sentinel_outcome_of(sentinel_finding_state);
DROP TABLE sentinel_outcomes;
DROP TYPE sentinel_outcome;

ALTER TABLE sentinel_findings
  DROP CONSTRAINT sentinel_digest_evidence,
  DROP CONSTRAINT sentinel_test_evidence;


DELETE FROM sentinel_findings WHERE kind::text IN ('flaky', 'digest');

ALTER TYPE sentinel_probe_kind RENAME TO sentinel_probe_kind_with_flaky;

CREATE TYPE sentinel_probe_kind AS ENUM (
  'metric',
  'logs',
  'alert',
  'crash',
  'mutants',
  'failures',
  'traces'
);

ALTER TABLE sentinel_findings
  ALTER COLUMN kind TYPE sentinel_probe_kind USING kind::text::sentinel_probe_kind;

DROP TYPE sentinel_probe_kind_with_flaky;

ALTER TABLE sentinel_findings
  ADD CONSTRAINT sentinel_test_evidence CHECK (
    CASE WHEN kind::text IN ('crash', 'mutants', 'failures') THEN
      (evidence_json ->> 'kind' = 'test'
       AND evidence_json #>> '{signal,type}' = kind::text
       AND jsonb_typeof(evidence_json #> '{repo,owner}') = 'string'
       AND jsonb_typeof(evidence_json #> '{repo,name}') = 'string'
       AND (issue_repo IS NULL OR lower(issue_repo) = lower(
         (evidence_json #>> '{repo,owner}') || '/' || (evidence_json #>> '{repo,name}')
       ))) IS TRUE
    ELSE evidence_json ->> 'kind' IS DISTINCT FROM 'test'
    END
  );
