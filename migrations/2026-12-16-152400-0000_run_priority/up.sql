CREATE TYPE run_priority AS ENUM ('high', 'normal', 'low');

CREATE FUNCTION classify_run_priority(
  event run_trigger_event, ref_name git_ref_name, actor github_actor, default_branch non_empty_text
) RETURNS run_priority LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE
    WHEN event = 'push' AND ref_name = 'refs/heads/' || default_branch THEN 'high'::run_priority
    WHEN actor LIKE '%[bot]' THEN 'low'::run_priority
    WHEN event = 'pull_request' THEN 'high'::run_priority
    ELSE 'normal'::run_priority
  END
$$;

ALTER TABLE runs ADD COLUMN priority run_priority;

ALTER TABLE runs DISABLE TRIGGER runs_state_transition;

UPDATE runs AS r
SET priority = classify_run_priority(r.trigger_event, r.ref_name, r.actor, p.default_branch)
FROM projects AS p
WHERE p.id = r.project_id;

ALTER TABLE runs ENABLE TRIGGER runs_state_transition;
ALTER TABLE runs ALTER COLUMN priority SET NOT NULL;

CREATE FUNCTION assign_run_priority() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    IF NEW.priority IS DISTINCT FROM OLD.priority THEN
      RAISE EXCEPTION 'run priority is immutable'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'assign_run_priority';
    END IF;
    RETURN NEW;
  END IF;
  NEW.priority := classify_run_priority(
    NEW.trigger_event, NEW.ref_name, NEW.actor,
    (SELECT default_branch FROM projects WHERE id = NEW.project_id)
  );
  RETURN NEW;
END
$$;

CREATE TRIGGER assign_run_priority BEFORE INSERT OR UPDATE OF priority ON runs
  FOR EACH ROW EXECUTE FUNCTION assign_run_priority();

CREATE FUNCTION job_queued_at(
  parent_run BIGINT, dependencies TEXT[], attempts non_negative_smallint,
  check_id positive_bigint, created TIMESTAMPTZ, updated TIMESTAMPTZ
) RETURNS TIMESTAMPTZ LANGUAGE sql STABLE AS $$
  SELECT CASE
    WHEN cardinality(dependencies) = 0 THEN base
    ELSE (
      SELECT greatest(base, max(j.finished_at))
      FROM jobs AS j
      WHERE j.run_id = parent_run AND j.name = ANY(dependencies) AND j.state = 'succeeded'
      HAVING count(*) = cardinality(dependencies)
    )
  END
  FROM (
    SELECT CASE WHEN attempts = 0 AND check_id IS NOT NULL THEN created ELSE updated END AS base
  ) AS queued
$$;
