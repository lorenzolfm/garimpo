ALTER TABLE projects ADD COLUMN before_merge_check tautology;

CREATE TABLE before_merge_pull_requests (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  number positive_bigint NOT NULL,
  github_updated_at TIMESTAMPTZ NOT NULL CHECK (isfinite(github_updated_at)),
  head_sha git_commit,
  unchecked TEXT CHECK (octet_length(unchecked) BETWEEN 1 AND 16384),
  CHECK (head_sha IS NOT NULL OR unchecked IS NULL),
  PRIMARY KEY (project_id, number)
);

CREATE INDEX before_merge_open_heads ON before_merge_pull_requests (project_id, head_sha)
  WHERE head_sha IS NOT NULL;

CREATE TABLE before_merge_checks (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  head_sha git_commit NOT NULL,
  github_check_run_id positive_bigint NOT NULL UNIQUE,
  PRIMARY KEY (project_id, head_sha)
);

CREATE FUNCTION clear_before_merge_pull_requests() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  DELETE FROM before_merge_pull_requests WHERE project_id = OLD.id;
  RETURN NEW;
END
$$;

CREATE TRIGGER clear_before_merge_pull_requests
  AFTER UPDATE OF enabled, before_merge_check ON projects
  FOR EACH ROW WHEN (OLD.before_merge_check IS NOT NULL AND
                     (NEW.before_merge_check IS NULL OR NOT NEW.enabled))
  EXECUTE FUNCTION clear_before_merge_pull_requests();
