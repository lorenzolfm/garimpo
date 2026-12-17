ALTER TYPE sentinel_probe_kind ADD VALUE 'crash';
ALTER TYPE sentinel_probe_kind ADD VALUE 'mutants';
ALTER TYPE sentinel_probe_kind ADD VALUE 'failures';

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
