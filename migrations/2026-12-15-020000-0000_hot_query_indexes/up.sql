CREATE INDEX job_artifacts_protected_sizes
  ON job_artifacts (size_bytes)
  WHERE kind = 'corpus_summary' OR (kind = 'crash' AND acknowledged_at IS NULL);

CREATE INDEX job_artifacts_unacknowledged_crashes_by_id
  ON job_artifacts (id DESC)
  WHERE kind = 'crash' AND acknowledged_at IS NULL;

DROP INDEX job_artifacts_unacknowledged_crashes;

CREATE INDEX jobs_by_run_name_state
  ON jobs (run_id) INCLUDE (name, state);

CREATE INDEX runs_by_created
  ON runs (created_at DESC, id DESC);

CREATE INDEX runs_by_project_id
  ON runs (project_id, id DESC);

CREATE INDEX runs_by_project_ref_id
  ON runs (project_id, ref_name, id DESC);

CREATE INDEX runs_by_project_state_id
  ON runs (project_id, state, id DESC);

CREATE INDEX runs_by_state_id
  ON runs (state, id DESC);
