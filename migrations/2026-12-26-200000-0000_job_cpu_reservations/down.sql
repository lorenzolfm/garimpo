ALTER TABLE jobs
  DROP CONSTRAINT jobs_reserved_cores_bounded,
  DROP COLUMN reserved_cores_millicores;
