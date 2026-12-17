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
  IF OLD.state = 'succeeded' AND NEW.state = 'succeeded' THEN
    IF NEW.started_at IS NOT DISTINCT FROM OLD.started_at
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
     OR (OLD.state = 'succeeded' AND NEW.state = 'running'
         AND EXISTS (SELECT FROM jobs WHERE run_id = OLD.id AND state = 'queued'))
     OR (OLD.state = 'failed' AND NEW.state = 'running')
     OR (OLD.state = 'cancelled' AND OLD.started_at IS NULL AND NEW.state = 'pending')
     OR (OLD.state = 'cancelled' AND OLD.started_at IS NOT NULL AND NEW.state = 'running') THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid run state transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
END
$$;

CREATE OR REPLACE FUNCTION jobs_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.run_id <> OLD.run_id
     OR NEW.public_id <> OLD.public_id
     OR NEW.target_id IS DISTINCT FROM OLD.target_id
     OR NEW.name <> OLD.name
     OR NEW.kind <> OLD.kind
     OR NEW.depends_on <> OLD.depends_on
     OR NEW.required_arch <> OLD.required_arch
     OR NEW.required_labels <> OLD.required_labels
     OR NEW.spec_json <> OLD.spec_json
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a job identity or specification field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a job updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF NEW.lease_id < OLD.lease_id THEN
    RAISE EXCEPTION 'a job lease_id never decreases'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF NEW.attempt < OLD.attempt THEN
    RAISE EXCEPTION 'a job attempt never decreases'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF OLD.state = 'queued' AND NEW.state = 'leased' THEN
    IF NEW.lease_id <> OLD.lease_id + 1 OR NEW.attempt <> OLD.attempt + 1 THEN
      RAISE EXCEPTION 'leasing a queued job must increment lease_id and attempt by 1'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'queued' AND NEW.state IN ('queued', 'cancelled') THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id THEN
      RAISE EXCEPTION 'cancelling or updating a queued job keeps lease_id, attempt, and worker_id'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'leased' AND NEW.state = 'running' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'starting a leased job must preserve fence and never shorten expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'leased' AND NEW.state = 'leased' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'renewing a lease must preserve fence and never shorten expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'running' AND NEW.state = 'running' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'renewing a running lease must preserve fence, started_at, and expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'running' AND NEW.state = 'stopping' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'stopping a running job must preserve fence, started_at, and expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'stopping' AND NEW.state = 'stopping' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'renewing a stopping lease must preserve fence, started_at, and expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state IN ('leased', 'running') AND NEW.state = 'queued' THEN
    IF NEW.lease_id <> OLD.lease_id OR NEW.attempt <> OLD.attempt THEN
      RAISE EXCEPTION 'requeuing a leased job keeps lease_id and attempt'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state IN ('running', 'stopping')
     AND NEW.state IN (
       'succeeded',
       'failed',
       'cancelled',
       'timed_out',
       'worker_lost',
       'crashed',
       'incomplete',
       'preempted'
     ) THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.started_at IS DISTINCT FROM OLD.started_at THEN
      RAISE EXCEPTION
        'completing an active job must preserve lease_id, attempt, worker_id, and started_at'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'leased'
     AND NEW.state IN ('failed', 'cancelled', 'timed_out', 'worker_lost', 'preempted') THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id THEN
      RAISE EXCEPTION 'ending a leased job must preserve lease_id, attempt, and worker_id'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state IN (
       'succeeded',
       'failed',
       'cancelled',
       'timed_out',
       'worker_lost',
       'crashed',
       'incomplete',
       'preempted'
     )
     AND NEW.state = 'queued' THEN
    IF NEW.summary_json <> '{}'::jsonb THEN
      RAISE EXCEPTION 'rerunning a job must clear its previous summary'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    IF NEW.lease_id <> OLD.lease_id OR NEW.attempt <> OLD.attempt THEN
      RAISE EXCEPTION 'rerunning a job keeps lease_id and attempt'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = NEW.state
     AND OLD.state IN (
       'succeeded',
       'failed',
       'cancelled',
       'timed_out',
       'worker_lost',
       'crashed',
       'incomplete',
       'preempted'
     ) THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.exit_code IS DISTINCT FROM OLD.exit_code
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.finished_at IS DISTINCT FROM OLD.finished_at THEN
      RAISE EXCEPTION 'a terminal job cannot change execution results'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid job state transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
END
$$;

CREATE FUNCTION jobs_check_reopened_run() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF EXISTS (
    SELECT FROM jobs JOIN runs ON runs.id = jobs.run_id
    WHERE jobs.id = NEW.id AND jobs.state = 'queued'
      AND runs.state IN ('succeeded', 'failed', 'cancelled')
  ) THEN
    RAISE EXCEPTION 'a rerun cannot leave a queued job in a terminal run'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_reopened_run';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER jobs_check_reopened_run
  AFTER UPDATE OF state ON jobs DEFERRABLE INITIALLY DEFERRED
  FOR EACH ROW WHEN (OLD.state = 'succeeded' AND NEW.state = 'queued')
  EXECUTE FUNCTION jobs_check_reopened_run();
