CREATE TABLE github_pr_human_pushes (
  project_id BIGINT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  pr_number positive_integer NOT NULL,
  PRIMARY KEY (project_id, pr_number)
);

INSERT INTO github_pr_human_pushes (project_id, pr_number)
SELECT DISTINCT project_id, pr_number
FROM runs
WHERE trigger_event = 'pull_request' AND pr_sender_is_bot IS FALSE;

ALTER TABLE runs
  ADD COLUMN pr_prior_human_push tautology,
  ADD CONSTRAINT runs_pr_prior_human_push_only_on_pull_request CHECK (
    pr_prior_human_push IS NULL OR (
      trigger_event = 'pull_request'
      AND pr_sender_is_bot IS NOT FALSE
      AND priority = 'normal'
    )
  );

CREATE FUNCTION classify_run_priority(
  event run_trigger_event,
  actor github_actor,
  pr_sender_is_bot BOOLEAN,
  pr_prior_human_push tautology
) RETURNS run_priority LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE
    WHEN event = 'push' THEN 'high'::run_priority
    WHEN event = 'pull_request'
      AND (pr_sender_is_bot IS FALSE OR pr_prior_human_push IS TRUE) THEN 'normal'::run_priority
    WHEN event = 'pull_request' OR actor LIKE '%[bot]' THEN 'low'::run_priority
    ELSE 'normal'::run_priority
  END
$$;

CREATE OR REPLACE FUNCTION assign_run_priority() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    IF NEW.priority IS DISTINCT FROM OLD.priority
      OR NEW.pr_sender_is_bot IS DISTINCT FROM OLD.pr_sender_is_bot
      OR NEW.pr_prior_human_push IS DISTINCT FROM OLD.pr_prior_human_push THEN
      RAISE EXCEPTION 'run priority is immutable'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'assign_run_priority';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.trigger_event = 'pull_request' AND NEW.pr_sender_is_bot IS NOT FALSE THEN
    IF NEW.pr_prior_human_push IS NOT NULL THEN
      RAISE EXCEPTION 'pr_prior_human_push is assigned automatically'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'assign_run_priority';
    END IF;
    IF EXISTS (
      SELECT 1 FROM github_pr_human_pushes
      WHERE project_id = NEW.project_id AND pr_number = NEW.pr_number
    ) THEN
      NEW.pr_prior_human_push := TRUE;
    END IF;
  END IF;
  NEW.priority := classify_run_priority(
    NEW.trigger_event, NEW.actor, NEW.pr_sender_is_bot, NEW.pr_prior_human_push
  );
  RETURN NEW;
END
$$;

CREATE OR REPLACE TRIGGER assign_run_priority
  BEFORE INSERT OR UPDATE OF priority, pr_sender_is_bot, pr_prior_human_push ON runs
  FOR EACH ROW EXECUTE FUNCTION assign_run_priority();

CREATE FUNCTION record_pr_human_push() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO github_pr_human_pushes (project_id, pr_number)
  VALUES (NEW.project_id, NEW.pr_number)
  ON CONFLICT DO NOTHING;
  RETURN NEW;
END
$$;

CREATE TRIGGER record_pr_human_push
  AFTER INSERT ON runs
  FOR EACH ROW WHEN (NEW.trigger_event = 'pull_request' AND NEW.pr_sender_is_bot IS FALSE)
  EXECUTE FUNCTION record_pr_human_push();

DROP FUNCTION classify_run_priority(run_trigger_event, github_actor, BOOLEAN);
