ALTER TABLE jobs
  ADD COLUMN reserved_cores_millicores positive_integer,
  ADD CONSTRAINT jobs_reserved_cores_bounded CHECK (
    reserved_cores_millicores IS NULL OR reserved_cores_millicores <= 256000
  );
