ALTER TABLE projects ADD COLUMN raise_pull_requests tautology;

ALTER TABLE runs
  DROP CONSTRAINT runs_pr_prior_human_push_only_on_pull_request,
  ADD CONSTRAINT runs_pr_prior_human_push_only_on_pull_request CHECK (
    pr_prior_human_push IS NULL OR (
      trigger_event = 'pull_request'
      AND pr_sender_is_bot IS NOT FALSE
      AND priority IN ('high', 'normal')
    )
  );

CREATE FUNCTION person_pull_request_priority(
  project BIGINT
) RETURNS run_priority LANGUAGE sql STABLE AS $$
  SELECT CASE
    WHEN raise_pull_requests IS TRUE AND mode IS DISTINCT FROM 'shadow' THEN 'high'::run_priority
    ELSE 'normal'::run_priority
  END
  FROM projects WHERE id = project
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
  IF NEW.trigger_event = 'pull_request' AND NEW.priority = 'normal' THEN
    NEW.priority := person_pull_request_priority(NEW.project_id);
  END IF;
  RETURN NEW;
END
$$;

CREATE OR REPLACE FUNCTION runs_activity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  changed_at TIMESTAMPTZ := coalesce(NEW.finished_at, NEW.updated_at);
  elapsed BIGINT;
BEGIN
  IF TG_OP = 'INSERT' THEN
    NEW.released_at := NULL;
    NEW.held_micros := 0;
    NEW.waiting_micros := extract(
      epoch FROM coalesce(NEW.started_at, NEW.finished_at, NEW.created_at) - NEW.created_at
    ) * 1000000;
    NEW.running_micros := extract(
      epoch FROM coalesce(NEW.finished_at - NEW.started_at, interval '0')
    ) * 1000000;
    NEW.state_since := coalesce(NEW.finished_at, NEW.started_at, NEW.created_at);
    RETURN NEW;
  END IF;
  IF NEW.version > OLD.version AND NEW.state IN ('running', 'waiting') THEN
    IF EXISTS (
      SELECT FROM jobs WHERE run_id = NEW.id AND state IN ('leased', 'running', 'stopping')
    ) THEN
      NEW.state := 'running';
    ELSIF EXISTS (SELECT FROM jobs WHERE run_id = NEW.id AND state = 'queued') THEN
      NEW.state := 'waiting';
    END IF;
  END IF;
  NEW.waiting_micros := OLD.waiting_micros;
  NEW.running_micros := OLD.running_micros;
  NEW.held_micros := OLD.held_micros;
  NEW.state_since := OLD.state_since;
  NEW.released_at := OLD.released_at;
  IF NEW.state = OLD.state THEN
    RETURN NEW;
  END IF;
  changed_at := greatest(changed_at, OLD.state_since);
  elapsed := extract(epoch FROM changed_at - OLD.state_since) * 1000000;
  IF OLD.state IN ('pending', 'waiting') THEN
    NEW.waiting_micros := OLD.waiting_micros + elapsed;
  ELSIF OLD.state = 'running' THEN
    NEW.running_micros := OLD.running_micros + elapsed;
  ELSIF OLD.state = 'held' THEN
    NEW.held_micros := OLD.held_micros + elapsed;
  END IF;
  NEW.state_since := changed_at;
  IF NEW.state = 'pending' AND NEW.pr_sender_is_bot IS TRUE THEN
    NEW.released_at := changed_at;
    IF OLD.released_at IS NULL AND (OLD.state = 'held' OR OLD.held_micros > 0) THEN
      NEW.priority := person_pull_request_priority(NEW.project_id);
    END IF;
  END IF;
  RETURN NEW;
END
$$;
