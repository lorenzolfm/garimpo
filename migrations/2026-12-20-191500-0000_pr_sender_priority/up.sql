ALTER TABLE runs
  ADD COLUMN pr_sender_is_bot BOOLEAN,
  ADD CONSTRAINT runs_pr_sender_only_on_pull_request CHECK (
    pr_sender_is_bot IS NULL OR trigger_event = 'pull_request'
  );

CREATE FUNCTION classify_run_priority(
  event run_trigger_event, actor github_actor, pr_sender_is_bot BOOLEAN
) RETURNS run_priority LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE
    WHEN event = 'push' THEN 'high'::run_priority
    WHEN event = 'pull_request' AND pr_sender_is_bot IS FALSE THEN 'normal'::run_priority
    WHEN event = 'pull_request' OR actor LIKE '%[bot]' THEN 'low'::run_priority
    ELSE 'normal'::run_priority
  END
$$;

CREATE OR REPLACE FUNCTION assign_run_priority() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    IF NEW.priority IS DISTINCT FROM OLD.priority
      OR NEW.pr_sender_is_bot IS DISTINCT FROM OLD.pr_sender_is_bot THEN
      RAISE EXCEPTION 'run priority is immutable'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'assign_run_priority';
    END IF;
    RETURN NEW;
  END IF;
  NEW.priority := classify_run_priority(
    NEW.trigger_event, NEW.actor, NEW.pr_sender_is_bot
  );
  RETURN NEW;
END
$$;

CREATE OR REPLACE TRIGGER assign_run_priority
  BEFORE INSERT OR UPDATE OF priority, pr_sender_is_bot ON runs
  FOR EACH ROW EXECUTE FUNCTION assign_run_priority();

DROP FUNCTION classify_run_priority(run_trigger_event, git_ref_name, github_actor, non_empty_text);
