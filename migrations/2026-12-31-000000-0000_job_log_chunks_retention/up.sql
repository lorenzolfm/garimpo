CREATE OR REPLACE FUNCTION job_log_chunks_append_only() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'TRUNCATE' AND NOT EXISTS (SELECT FROM job_log_chunks) THEN
    RETURN NULL;
  END IF;
  IF TG_OP = 'DELETE' AND EXISTS (
    SELECT 1
      FROM jobs
     WHERE id = OLD.job_id
       AND state IN (
         'succeeded',
         'failed',
         'cancelled',
         'timed_out',
         'worker_lost',
         'crashed',
         'incomplete',
         'preempted'
       )
       AND finished_at IS NOT NULL
       AND finished_at < now() - INTERVAL '14 days'
  ) THEN
    RETURN OLD;
  END IF;
  RAISE EXCEPTION 'job log chunks are append-only and cannot be changed or deleted'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_append_only';
END
$$;

CREATE INDEX job_log_chunks_by_created_at
  ON job_log_chunks (created_at, job_id, seq);
