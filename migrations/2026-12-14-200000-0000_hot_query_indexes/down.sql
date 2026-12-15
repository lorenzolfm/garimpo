DROP INDEX runs_by_state_id;

DROP INDEX runs_by_project_state_id;

DROP INDEX runs_by_project_ref_id;

DROP INDEX runs_by_project_id;

DROP INDEX runs_by_created;

DROP INDEX jobs_by_run_name_state;

CREATE INDEX job_artifacts_unacknowledged_crashes
  ON job_artifacts (created_at, id)
  WHERE kind = 'crash' AND acknowledged_at IS NULL;

DROP INDEX job_artifacts_unacknowledged_crashes_by_id;

DROP INDEX job_artifacts_protected_sizes;
