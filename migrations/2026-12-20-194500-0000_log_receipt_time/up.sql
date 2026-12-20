ALTER TABLE job_log_chunks
  ADD COLUMN received_at TIMESTAMPTZ,
  ADD CONSTRAINT job_log_chunks_received_at_finite CHECK (isfinite(received_at)) NOT VALID;
