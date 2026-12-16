ALTER TABLE jobs ADD COLUMN first_log_seq non_negative_bigint;

CREATE FUNCTION jobs_attempt_log_start() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.attempt = 0 AND NEW.attempt = 1 THEN
    NEW.first_log_seq := 0;
  ELSIF NEW.attempt <> OLD.attempt THEN
    SELECT COALESCE((SELECT seq + 1 FROM job_log_chunks WHERE job_id = OLD.id
                     ORDER BY seq DESC LIMIT 1), 0)
      INTO NEW.first_log_seq;
  ELSE
    NEW.first_log_seq := OLD.first_log_seq;
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER jobs_attempt_log_start BEFORE UPDATE OF attempt, first_log_seq ON jobs
  FOR EACH ROW EXECUTE FUNCTION jobs_attempt_log_start();
