CREATE TABLE github_run_refs (
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
  ref_name git_ref_name NOT NULL,
  source_ref TEXT NOT NULL CHECK (source_ref = ref_name OR source_ref LIKE 'refs/heads/_%'),
  PRIMARY KEY (run_id, ref_name)
);

CREATE TABLE github_ref_heads (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  ref_name TEXT NOT NULL CHECK (ref_name LIKE 'refs/_%'),
  head_sha git_commit NOT NULL,
  PRIMARY KEY (project_id, ref_name)
);

INSERT INTO github_run_refs (run_id, ref_name, source_ref)
SELECT id, ref_name, ref_name
FROM runs
WHERE trigger_event IN ('push', 'pull_request');
