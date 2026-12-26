ALTER TABLE runs ADD COLUMN annotations_version non_negative_bigint;

ALTER TABLE runs DISABLE TRIGGER runs_state_transition;

UPDATE runs
SET annotations_version = CASE
  WHEN EXISTS (
    SELECT 1
    FROM run_annotations AS a
    JOIN jobs AS j ON j.id = a.job_id
    WHERE j.run_id = runs.id
  ) THEN 1
  ELSE 0
END;

ALTER TABLE runs ENABLE TRIGGER runs_state_transition;
ALTER TABLE runs ALTER COLUMN annotations_version SET NOT NULL;

CREATE FUNCTION init_run_annotations_version() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NEW.annotations_version IS NULL THEN
      NEW.annotations_version := 0;
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.annotations_version < OLD.annotations_version THEN
    RAISE EXCEPTION 'a run annotations_version never decreases'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'init_run_annotations_version';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER init_run_annotations_version
  BEFORE INSERT OR UPDATE OF annotations_version ON runs
  FOR EACH ROW EXECUTE FUNCTION init_run_annotations_version();
