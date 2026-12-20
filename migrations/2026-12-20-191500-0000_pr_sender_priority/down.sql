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

CREATE OR REPLACE FUNCTION assign_run_priority() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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

CREATE OR REPLACE TRIGGER assign_run_priority BEFORE INSERT OR UPDATE OF priority ON runs
  FOR EACH ROW EXECUTE FUNCTION assign_run_priority();

DROP FUNCTION classify_run_priority(run_trigger_event, github_actor, BOOLEAN);
ALTER TABLE runs DROP COLUMN pr_sender_is_bot;
