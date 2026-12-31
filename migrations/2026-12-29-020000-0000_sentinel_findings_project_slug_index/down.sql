DROP FUNCTION list_findings_never_analyzed_for_projects(
  BIGINT[],
  ci_slug[],
  TIMESTAMPTZ[],
  positive_integer
);

DROP TYPE due_project_finding;

DROP INDEX sentinel_findings_by_project_slug;
