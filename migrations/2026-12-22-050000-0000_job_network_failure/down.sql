ALTER TABLE jobs
  DROP CONSTRAINT jobs_network_failure,
  DROP COLUMN network_failure;
