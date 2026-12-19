CREATE OR REPLACE FUNCTION job_log_chunks_sequence() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  last_seq BIGINT;
  last_end INTEGER;
BEGIN
  SELECT seq, byte_offset + octet_length(data::bytea)
    INTO last_seq, last_end
    FROM job_log_chunks
   WHERE job_id = NEW.job_id
   ORDER BY seq DESC
   LIMIT 1;
  IF last_seq IS NULL THEN
    IF NEW.seq <> 0 OR NEW.byte_offset <> 0 THEN
      RAISE EXCEPTION 'first job log chunk must start at seq 0 and byte_offset 0'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_sequence';
    END IF;
  ELSE
    IF NEW.seq <> last_seq + 1 OR NEW.byte_offset <> last_end THEN
      RAISE EXCEPTION 'job log chunk seq and byte_offset must advance contiguously'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_sequence';
    END IF;
  END IF;
  RETURN NEW;
END
$$;

DROP INDEX job_log_chunks_lease_position_unique;

ALTER TABLE job_log_chunks
  DROP COLUMN lease_offset,
  DROP COLUMN lease_id;

DROP INDEX jobs_active_leases_by_worker;

CREATE INDEX jobs_active_leases_by_worker
  ON jobs (worker_id, lease_expires_at) WHERE state IN ('leased', 'running', 'stopping');

CREATE INDEX jobs_active_leases_by_expiry
  ON jobs (lease_expires_at) WHERE state IN ('leased', 'running', 'stopping');
