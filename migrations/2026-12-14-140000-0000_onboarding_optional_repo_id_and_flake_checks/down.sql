DROP INDEX runs_by_project_flake_checks;

ALTER TABLE runs
  DROP CONSTRAINT runs_flake_checks_requires_started,
  DROP COLUMN root_flake_has_x86_64_linux_checks;

ALTER TABLE projects
  ALTER COLUMN github_repo_id SET NOT NULL;
