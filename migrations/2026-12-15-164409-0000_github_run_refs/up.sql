CREATE TABLE github_run_refs (
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
  ref_name TEXT NOT NULL CHECK (
    ref_name LIKE 'refs/_%' AND octet_length(ref_name) <= octet_length('refs/heads/') + 255
  ),
  PRIMARY KEY (run_id, ref_name)
);

CREATE TABLE github_ref_heads (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  ref_name TEXT NOT NULL CHECK (
    ref_name LIKE 'refs/_%' AND octet_length(ref_name) <= octet_length('refs/heads/') + 255
  ),
  source_ref TEXT NOT NULL,
  head_sha git_commit,
  PRIMARY KEY (project_id, ref_name),
  FOREIGN KEY (project_id, source_ref) REFERENCES github_ref_heads (project_id, ref_name),
  CHECK (
    (source_ref = ref_name AND head_sha IS NOT NULL) OR
    (ref_name ~ '^refs/pull/[1-9][0-9]*/head$' AND source_ref LIKE 'refs/heads/_%'
     AND head_sha IS NULL)
  )
);

CREATE INDEX github_run_refs_by_ref ON github_run_refs (ref_name, run_id);
CREATE INDEX github_ref_heads_by_source ON github_ref_heads (project_id, source_ref, ref_name);

CREATE FUNCTION github_record_original_run_ref() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO github_run_refs (run_id, ref_name) VALUES (NEW.id, NEW.ref_name);
  RETURN NEW;
END;
$$;

CREATE TRIGGER github_record_original_run_ref AFTER INSERT ON runs
  FOR EACH ROW WHEN (NEW.trigger_event IN ('push', 'pull_request'))
  EXECUTE FUNCTION github_record_original_run_ref();

INSERT INTO github_run_refs (run_id, ref_name)
SELECT id, ref_name
FROM runs
WHERE trigger_event IN ('push', 'pull_request');
