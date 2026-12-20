DROP FUNCTION run_may_receive_secrets(BIGINT, run_trigger_event, git_ref_name, TEXT[]);
DROP FUNCTION job_secret_names(job_kind, JSONB);

ALTER TABLE jobs DISABLE TRIGGER jobs_state_transition;
UPDATE jobs SET state = 'cancelled' WHERE state = 'failed' AND worker_id IS NULL;
ALTER TABLE jobs ENABLE TRIGGER jobs_state_transition;

ALTER TABLE jobs
  DROP CONSTRAINT jobs_state,
  ADD CONSTRAINT jobs_state CHECK (
    CASE state
      WHEN 'queued' THEN
        worker_id IS NULL
        AND lease_expires_at IS NULL
        AND started_at IS NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt < max_attempts
      WHEN 'leased' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt > 0
      WHEN 'running' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NOT NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt > 0
      WHEN 'stopping' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NOT NULL
        AND stopping_at IS NOT NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'succeeded' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND exit_code = 0
        AND attempt > 0
      WHEN 'failed' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND (exit_code IS NULL OR exit_code <> 0)
        AND attempt > 0
      WHEN 'cancelled' THEN
        lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND (worker_id IS NULL OR (lease_id > 0 AND attempt > 0))
        AND (started_at IS NULL OR worker_id IS NOT NULL)
      WHEN 'timed_out' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'worker_lost' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'crashed' THEN
        kind = 'fuzz'
        AND worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND attempt > 0
      WHEN 'incomplete' THEN
        kind = 'mutation'
        AND worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND attempt > 0
      WHEN 'preempted' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      ELSE FALSE
    END
  );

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
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a job identity or specification field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF NEW.spec_json <> OLD.spec_json THEN
    IF NOT (
      OLD.kind = 'fuzz'
      AND OLD.state = 'queued'
      AND NEW.state = 'leased'
      AND (NEW.spec_json - 'duration_seconds') = (OLD.spec_json - 'duration_seconds')
      AND jsonb_typeof(NEW.spec_json -> 'duration_seconds') = 'number'
      AND (NEW.spec_json ->> 'duration_seconds') ~ '^[1-9][0-9]*$'
    ) THEN
      RAISE EXCEPTION 'a job identity or specification field is immutable'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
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
