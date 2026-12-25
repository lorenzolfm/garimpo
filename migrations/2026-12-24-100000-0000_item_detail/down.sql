DROP TABLE issue_pull_requests;

ALTER TABLE suggestion_options
  DROP COLUMN impact_level,
  DROP COLUMN scope_level;

ALTER TABLE analyses
  DROP CONSTRAINT analyses_solutions_of_a_finding,
  DROP COLUMN solutions_json;

DROP TABLE sentinel_explanations;

DROP INDEX inbox_regrades_by_admin;

ALTER TABLE inbox_regrades DROP COLUMN admin_user_id;

DROP TABLE inbox_deeds;
DROP TYPE inbox_deed;
DROP TYPE archive_reason;
