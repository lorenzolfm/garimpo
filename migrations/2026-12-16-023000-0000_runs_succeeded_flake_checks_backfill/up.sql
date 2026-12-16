CREATE OR REPLACE FUNCTION runs_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.project_id <> OLD.project_id
     OR NEW.public_id <> OLD.public_id
     OR NEW.trigger_event <> OLD.trigger_event
     OR NEW.ref_name <> OLD.ref_name
     OR NEW.head_sha <> OLD.head_sha
     OR NEW.base_sha IS DISTINCT FROM OLD.base_sha
     OR NEW.pr_number IS DISTINCT FROM OLD.pr_number
     OR NEW.actor <> OLD.actor
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a run identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.github_check_run_id IS NOT NULL
     AND NEW.github_check_run_id IS DISTINCT FROM OLD.github_check_run_id THEN
    RAISE EXCEPTION 'a run github_check_run_id is immutable once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.state = 'succeeded' THEN
    IF NEW.state = 'succeeded'
       AND NEW.started_at IS NOT DISTINCT FROM OLD.started_at
       AND NEW.finished_at IS NOT DISTINCT FROM OLD.finished_at
       AND NEW.cancel_reason IS NOT DISTINCT FROM OLD.cancel_reason
       AND NEW.updated_at >= OLD.updated_at THEN
      IF OLD.github_check_run_id IS NULL
         AND NEW.github_check_run_id IS NOT NULL
         AND NEW.version = OLD.version
         AND NEW.root_flake_has_x86_64_linux_checks
             IS NOT DISTINCT FROM OLD.root_flake_has_x86_64_linux_checks THEN
        RETURN NEW;
      END IF;
      IF OLD.root_flake_has_x86_64_linux_checks IS NULL
         AND NEW.root_flake_has_x86_64_linux_checks IS NOT NULL
         AND NEW.version - 1 = OLD.version
         AND NEW.github_check_run_id IS NOT DISTINCT FROM OLD.github_check_run_id THEN
        RETURN NEW;
      END IF;
    END IF;
    RAISE EXCEPTION 'a succeeded run is terminal and cannot be changed'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.root_flake_has_x86_64_linux_checks IS NOT NULL THEN
    NEW.root_flake_has_x86_64_linux_checks := OLD.root_flake_has_x86_64_linux_checks;
  END IF;
  IF NEW.version < OLD.version THEN
    RAISE EXCEPTION 'a run version never decreases'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a run updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.started_at IS NOT NULL AND NEW.started_at IS DISTINCT FROM OLD.started_at THEN
    RAISE EXCEPTION 'a run started_at is immutable once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.state = NEW.state THEN
    IF OLD.state IN ('failed', 'cancelled')
       AND (
         NEW.finished_at IS DISTINCT FROM OLD.finished_at
         OR NEW.cancel_reason IS DISTINCT FROM OLD.cancel_reason
       ) THEN
      RAISE EXCEPTION 'a finished run cannot change finished_at or cancel_reason in place'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.version <= OLD.version THEN
    RAISE EXCEPTION 'a run state transition must increment version'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF (OLD.state = 'pending' AND NEW.state IN ('running', 'cancelled'))
     OR (OLD.state = 'running' AND NEW.state IN ('succeeded', 'failed', 'cancelled'))
     OR (OLD.state = 'failed' AND NEW.state = 'running')
     OR (OLD.state = 'cancelled' AND OLD.started_at IS NULL AND NEW.state = 'pending')
     OR (OLD.state = 'cancelled' AND OLD.started_at IS NOT NULL AND NEW.state = 'running') THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid run state transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
END
$$;
