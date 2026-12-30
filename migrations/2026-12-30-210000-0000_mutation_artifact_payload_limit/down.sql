ALTER TABLE job_artifact_payloads
  DROP CONSTRAINT job_artifact_payloads_size,
  ADD CONSTRAINT job_artifact_payloads_size CHECK (octet_length(content) <= 16777216);
