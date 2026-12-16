CREATE TABLE github_open_pull_requests (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  pr_number positive_integer NOT NULL,
  head_ref TEXT NOT NULL CHECK (
    head_ref LIKE 'refs/heads/_%' AND octet_length(head_ref) <= octet_length('refs/heads/') + 255
  ),
  PRIMARY KEY (project_id, pr_number)
);

CREATE INDEX github_open_pull_requests_by_head_ref
  ON github_open_pull_requests (project_id, head_ref);

CREATE TABLE github_covered_push_runs (
  push_run_id BIGINT PRIMARY KEY REFERENCES runs (id) ON DELETE CASCADE,
  pr_run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
  CONSTRAINT github_covered_push_runs_distinct CHECK (push_run_id <> pr_run_id)
);

CREATE INDEX github_covered_push_runs_by_pr_run
  ON github_covered_push_runs (pr_run_id);

CREATE FUNCTION github_covered_push_runs_validate() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  push_project_id BIGINT;
  push_trigger run_trigger_event;
  push_ref git_ref_name;
  push_sha git_commit;
  pr_project_id BIGINT;
  pr_trigger run_trigger_event;
  pr_sha git_commit;
BEGIN
  SELECT project_id, trigger_event, ref_name, head_sha
    INTO push_project_id, push_trigger, push_ref, push_sha
    FROM runs
   WHERE id = NEW.push_run_id;
  SELECT project_id, trigger_event, head_sha
    INTO pr_project_id, pr_trigger, pr_sha
    FROM runs
   WHERE id = NEW.pr_run_id;
  IF push_trigger <> 'push' OR push_ref NOT LIKE 'refs/heads/_%' THEN
    RAISE EXCEPTION 'covered run must be a branch push run'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'github_covered_push_runs_valid';
  END IF;
  IF pr_trigger <> 'pull_request' THEN
    RAISE EXCEPTION 'covering run must be a pull_request run'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'github_covered_push_runs_valid';
  END IF;
  IF push_project_id <> pr_project_id OR push_sha <> pr_sha THEN
    RAISE EXCEPTION 'covered push run and covering PR run must share project and head_sha'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'github_covered_push_runs_valid';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER github_covered_push_runs_validate
  BEFORE INSERT OR UPDATE ON github_covered_push_runs
  FOR EACH ROW
  EXECUTE FUNCTION github_covered_push_runs_validate();
