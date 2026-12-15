ALTER TABLE projects
  ALTER COLUMN github_repo_id DROP NOT NULL;

ALTER TABLE runs
  ADD COLUMN root_flake_has_x86_64_linux_checks BOOLEAN,
  ADD CONSTRAINT runs_flake_checks_requires_started CHECK (
    root_flake_has_x86_64_linux_checks IS NULL OR started_at IS NOT NULL
  );

CREATE INDEX runs_by_project_flake_checks
  ON runs (project_id, id DESC)
  WHERE root_flake_has_x86_64_linux_checks IS NOT NULL;
