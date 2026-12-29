CREATE INDEX sentinel_findings_by_project_slug
  ON sentinel_findings ((evidence_json ->> 'project_slug'))
  WHERE state IN ('held', 'open');
