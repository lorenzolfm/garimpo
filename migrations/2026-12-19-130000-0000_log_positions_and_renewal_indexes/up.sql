DROP INDEX jobs_active_leases_by_expiry;

DROP INDEX jobs_active_leases_by_worker;

CREATE INDEX jobs_active_leases_by_worker
  ON jobs (worker_id) WHERE state IN ('leased', 'running', 'stopping');

ALTER TABLE job_log_chunks
  ADD COLUMN lease_id non_negative_bigint,
  ADD COLUMN lease_offset non_negative_bigint,
  ADD CONSTRAINT job_log_chunks_lease_position CHECK (
    (lease_id IS NULL) = (lease_offset IS NULL) AND lease_id > 0
  );

CREATE UNIQUE INDEX job_log_chunks_lease_position_unique
  ON job_log_chunks (job_id, lease_id, lease_offset) WHERE lease_id IS NOT NULL;

CREATE OR REPLACE FUNCTION job_log_chunks_sequence() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  last_seq BIGINT;
  last_end INTEGER;
  last_lease_id BIGINT;
  last_lease_end BIGINT;
BEGIN
  SELECT seq, byte_offset + octet_length(data::bytea),
         lease_id, lease_offset + octet_length(data::bytea)
    INTO last_seq, last_end, last_lease_id, last_lease_end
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
    IF NEW.lease_id = last_lease_id AND NEW.lease_offset < last_lease_end THEN
      RAISE EXCEPTION 'job log chunk lease_offset must not overlap the last chunk of its lease'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_sequence';
    END IF;
  END IF;
  RETURN NEW;
END
$$;
