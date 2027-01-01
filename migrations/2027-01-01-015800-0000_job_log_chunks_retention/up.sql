CREATE INDEX job_log_chunks_by_created_at
  ON job_log_chunks (created_at, job_id) WHERE seq = 0;

CREATE FUNCTION job_log_cutoff() RETURNS TIMESTAMPTZ LANGUAGE sql STABLE AS $$
  SELECT now() - INTERVAL '336 hours'
$$;

CREATE FUNCTION job_log_chunks_expired_tail() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.created_at < job_log_cutoff() AND EXISTS (
    SELECT FROM jobs
     WHERE id = OLD.job_id AND finished_at < job_log_cutoff()
       FOR SHARE
  ) AND NOT EXISTS (
    SELECT FROM job_log_chunks WHERE job_id = OLD.job_id AND seq = OLD.seq + 1
  ) THEN
    RETURN NULL;
  END IF;
  RAISE EXCEPTION 'only an expired tail of a finished job log can be deleted'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_append_only';
END
$$;

CREATE OR REPLACE TRIGGER job_log_chunks_append_only BEFORE UPDATE ON job_log_chunks
  FOR EACH ROW EXECUTE FUNCTION job_log_chunks_append_only();

CREATE TRIGGER job_log_chunks_expired_tail AFTER DELETE ON job_log_chunks
  FOR EACH ROW EXECUTE FUNCTION job_log_chunks_expired_tail();

CREATE FUNCTION prune_expired_log_chunks(batch_size positive_integer)
RETURNS INTEGER LANGUAGE plpgsql STRICT AS $$
DECLARE
  cutoff CONSTANT TIMESTAMPTZ := job_log_cutoff();
  expired_job BIGINT;
  removed INTEGER;
  remaining INTEGER := batch_size;
BEGIN
  FOR expired_job IN
    SELECT head.job_id
      FROM job_log_chunks head JOIN jobs j ON j.id = head.job_id
     WHERE head.seq = 0 AND head.created_at < cutoff AND j.finished_at < cutoff
       AND (SELECT created_at FROM job_log_chunks WHERE job_id = j.id
            ORDER BY seq DESC LIMIT 1) < cutoff
     ORDER BY head.created_at, head.job_id
     LIMIT batch_size
       FOR UPDATE OF j SKIP LOCKED
  LOOP
    DELETE FROM job_log_chunks
     WHERE job_id = expired_job AND seq >= (
       SELECT min(seq) FROM (
         SELECT seq, max(created_at) OVER (ORDER BY seq DESC) AS newest
           FROM job_log_chunks
          WHERE job_id = expired_job
          ORDER BY seq DESC
          LIMIT remaining
       ) tail WHERE newest < cutoff
     );
    GET DIAGNOSTICS removed = ROW_COUNT;
    remaining := remaining - removed;
    EXIT WHEN remaining = 0;
  END LOOP;
  RETURN batch_size - remaining;
END
$$;
