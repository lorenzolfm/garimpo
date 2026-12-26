DROP TRIGGER jobs_check_reuse ON jobs;
DROP FUNCTION jobs_check_reuse();
DROP TRIGGER runs_head_tree ON runs;
DROP FUNCTION runs_head_tree();

ALTER TABLE jobs
  DROP CONSTRAINT jobs_state,
  DROP CONSTRAINT jobs_reused;

ALTER TABLE jobs DISABLE TRIGGER jobs_state_transition;

UPDATE jobs AS reused
SET worker_id = coalesce(
    earlier.worker_id,
    (SELECT min(worker_id) FROM jobs WHERE run_id = reused.run_id AND kind = 'nix_eval'),
    (SELECT min(id) FROM workers)
  ),
  lease_id = 1,
  attempt = 1,
  started_at = reused.finished_at,
  exit_code = 0
FROM jobs AS earlier
WHERE earlier.run_id = reused.reused_from_run_id AND earlier.name = reused.name;

ALTER TABLE jobs ENABLE TRIGGER jobs_state_transition;

ALTER TABLE jobs
  ADD CONSTRAINT jobs_state CHECK (
    CASE state
      WHEN 'queued' THEN
        worker_id IS NULL
        AND lease_expires_at IS NULL
        AND started_at IS NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt < max_attempts
      WHEN 'leased' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt > 0
      WHEN 'running' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NOT NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt > 0
      WHEN 'stopping' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NOT NULL
        AND stopping_at IS NOT NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'succeeded' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND exit_code = 0
        AND attempt > 0
      WHEN 'failed' THEN
        lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND (exit_code IS NULL OR exit_code <> 0)
        AND CASE
          WHEN worker_id IS NULL THEN
            kind = 'step'
            AND started_at IS NULL
            AND exit_code IS NULL
            AND summary_markdown IS NOT NULL
          ELSE lease_id > 0 AND attempt > 0
        END
      WHEN 'cancelled' THEN
        lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND (worker_id IS NULL OR (lease_id > 0 AND attempt > 0))
        AND (started_at IS NULL OR worker_id IS NOT NULL)
      WHEN 'timed_out' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'worker_lost' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'crashed' THEN
        kind = 'fuzz'
        AND worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND attempt > 0
      WHEN 'incomplete' THEN
        kind = 'mutation'
        AND worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND attempt > 0
      WHEN 'preempted' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      ELSE FALSE
    END
  );

DROP INDEX jobs_by_reuse_key;
DROP INDEX jobs_reused_from;
DROP INDEX runs_pull_request_by_tree;

ALTER TABLE jobs
  DROP CONSTRAINT jobs_reused_from_fkey,
  DROP COLUMN reused_from_run_id,
  DROP COLUMN reuse_key;

ALTER TABLE runs DROP COLUMN head_tree;

ALTER TABLE projects DROP COLUMN ignore_pull_request_results;

DROP DOMAIN git_tree;
