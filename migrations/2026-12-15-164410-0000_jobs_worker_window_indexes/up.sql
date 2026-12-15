CREATE INDEX jobs_completed_by_worker_finished
  ON jobs (worker_id, finished_at DESC)
  INCLUDE (started_at)
  WHERE worker_id IS NOT NULL AND started_at IS NOT NULL AND finished_at IS NOT NULL;

CREATE INDEX jobs_active_by_worker_started
  ON jobs (worker_id, started_at DESC)
  WHERE worker_id IS NOT NULL AND started_at IS NOT NULL AND finished_at IS NULL;
