ALTER TABLE job_artifact_payloads
  DROP CONSTRAINT job_artifact_payloads_size,
  ADD CONSTRAINT job_artifact_payloads_size CHECK (octet_length(content) <= 33554432);

CREATE FUNCTION job_artifact_payloads_size_of_kind() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF octet_length(NEW.content) > 16777216
     AND NOT EXISTS (
       SELECT 1
         FROM job_artifacts
        WHERE job_artifacts.id = NEW.artifact_id
          AND job_artifacts.kind = 'mutation_report'
     ) THEN
    RAISE EXCEPTION 'only a mutation report payload may exceed 16777216 bytes'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'job_artifact_payloads_size_of_kind';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER job_artifact_payloads_size_of_kind
  BEFORE INSERT OR UPDATE OF artifact_id, content ON job_artifact_payloads
  FOR EACH ROW EXECUTE FUNCTION job_artifact_payloads_size_of_kind();
