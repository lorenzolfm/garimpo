DROP TRIGGER job_artifact_payloads_size_of_kind ON job_artifact_payloads;
DROP FUNCTION job_artifact_payloads_size_of_kind();

ALTER TABLE job_artifact_payloads
  DROP CONSTRAINT job_artifact_payloads_size,
  ADD CONSTRAINT job_artifact_payloads_size CHECK (octet_length(content) <= 16777216);
