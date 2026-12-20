ALTER TABLE job_log_chunks
  ADD COLUMN received_at TIMESTAMPTZ,
  ADD CONSTRAINT job_log_chunks_received_at_range CHECK (
    received_at >= TIMESTAMPTZ '0001-01-01 00:00:00+00'
    AND received_at < TIMESTAMPTZ '10000-01-01 00:00:00+00'
  ) NOT VALID;
