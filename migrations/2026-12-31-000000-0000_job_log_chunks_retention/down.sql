DROP INDEX job_log_chunks_by_created_at;

CREATE OR REPLACE FUNCTION job_log_chunks_append_only() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'TRUNCATE' AND NOT EXISTS (SELECT FROM job_log_chunks) THEN
    RETURN NULL;
  END IF;
  RAISE EXCEPTION 'job log chunks are append-only and cannot be changed or deleted'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_append_only';
END
$$;
