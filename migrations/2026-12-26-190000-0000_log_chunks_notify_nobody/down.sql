CREATE FUNCTION job_log_chunks_notify() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  PERFORM pg_notify('watch', 'job-logs ' || NEW.job_id::text);
  RETURN NULL;
END
$$;

CREATE TRIGGER job_log_chunks_notify AFTER INSERT ON job_log_chunks
  FOR EACH ROW EXECUTE FUNCTION job_log_chunks_notify();
