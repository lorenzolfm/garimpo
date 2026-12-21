ALTER TABLE workers
  ADD COLUMN budget_leasing_enabled tautology,
  ADD COLUMN supports_budget_leasing tautology,
  ADD COLUMN budget_cores_millicores positive_integer,
  ADD COLUMN budget_memory_mib positive_integer,
  ADD COLUMN budget_max_jobs positive_smallint,
  ADD COLUMN budget_memory_floor_mib positive_integer,
  ADD COLUMN budget_reserved_job_id BIGINT REFERENCES jobs (id),
  ADD COLUMN budget_reserved_skips positive_smallint,
  ADD CONSTRAINT workers_budget_fields_paired CHECK (
    (budget_cores_millicores IS NULL) = (budget_memory_mib IS NULL)
    AND (budget_cores_millicores IS NULL) = (budget_max_jobs IS NULL)
    AND (budget_cores_millicores IS NULL) = (budget_memory_floor_mib IS NULL)
  ),
  ADD CONSTRAINT workers_budget_bounds CHECK (
    (budget_cores_millicores IS NULL OR budget_cores_millicores BETWEEN 1000 AND 256000)
    AND (budget_memory_mib IS NULL OR budget_memory_mib BETWEEN 256 AND 16777216)
    AND (budget_max_jobs IS NULL OR budget_max_jobs <= 32)
    AND (budget_memory_floor_mib IS NULL OR budget_memory_floor_mib BETWEEN 256 AND 16777216)
  ),
  ADD CONSTRAINT workers_budget_leasing_requires_budget CHECK (
    (budget_cores_millicores IS NULL OR NOT ('deploy' = ANY (labels)))
    AND (
      budget_leasing_enabled IS NULL
      OR (
        budget_cores_millicores IS NOT NULL
        AND status <> 'revoked'
      )
    )
  ),
  ADD CONSTRAINT workers_budget_reservation_consistent CHECK (
    (budget_reserved_job_id IS NULL) = (budget_reserved_skips IS NULL)
    AND (budget_reserved_skips IS NULL OR budget_reserved_skips <= 4)
    AND (budget_reserved_job_id IS NULL OR budget_leasing_enabled IS NOT NULL)
  );

CREATE INDEX workers_budget_reserved_job_idx
  ON workers (budget_reserved_job_id)
  WHERE budget_reserved_job_id IS NOT NULL;

ALTER TABLE jobs
  ADD COLUMN leased_expected_memory_mib positive_integer,
  ADD COLUMN leased_expected_cores_millicores positive_integer,
  ADD CONSTRAINT jobs_leased_expected_size_consistent CHECK (
    (leased_expected_memory_mib IS NULL) = (leased_expected_cores_millicores IS NULL)
    AND (
      leased_expected_memory_mib IS NULL
      OR (
        worker_id IS NOT NULL
        AND lease_lane = 'build'
        AND leased_expected_memory_mib <= 16777216
        AND leased_expected_cores_millicores <= 256000
      )
    )
  );

CREATE FUNCTION clear_worker_budget_reservation_on_job_delete()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  UPDATE workers
  SET budget_reserved_job_id = NULL,
      budget_reserved_skips = NULL
  WHERE budget_reserved_job_id = OLD.id;
  RETURN OLD;
END
$$;

CREATE TRIGGER jobs_clear_worker_budget_reservation
  BEFORE DELETE ON jobs
  FOR EACH ROW
  EXECUTE FUNCTION clear_worker_budget_reservation_on_job_delete();

CREATE INDEX job_attempt_resources_latest_default_lookup
  ON job_attempt_resources (
    project_id,
    job_name,
    required_arch,
    recorded_at DESC,
    job_id DESC,
    attempt DESC
  )
  WHERE is_default_branch AND NOT from_cache;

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
  IF NEW.require_build_slot IS DISTINCT FROM OLD.require_build_slot THEN
    IF NOT (
      OLD.kind = 'nix_build'
      AND OLD.lease_lane = 'cached_build'
      AND OLD.state IN ('leased', 'running')
      AND NEW.state = 'queued'
      AND OLD.require_build_slot IS NULL
      AND NEW.require_build_slot IS TRUE
    ) THEN
      RAISE EXCEPTION 'require_build_slot is only set when demoting a cached_build lease'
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
  IF NEW.attempt < OLD.attempt
     AND NOT (
       OLD.state IN ('leased', 'running')
       AND NEW.state = 'queued'
       AND NEW.attempt = OLD.attempt - 1
       AND NEW.max_attempts = OLD.max_attempts
       AND NEW.lost_on_workers IS NOT DISTINCT FROM OLD.lost_on_workers
       AND (
         OLD.kind = 'nix_eval'
         OR (
           OLD.kind = 'nix_build'
           AND OLD.lease_lane = 'cached_build'
           AND NEW.require_build_slot IS TRUE
         )
       )
     ) THEN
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
  IF OLD.state = 'queued' AND NEW.state IN ('queued', 'cancelled', 'failed') THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores THEN
      RAISE EXCEPTION
        'ending or updating a queued job keeps lease_id, attempt, worker_id, and lease_lane'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'leased' AND NEW.state = 'running' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores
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
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores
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
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores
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
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores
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
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'renewing a stopping lease must preserve fence, started_at, and expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state IN ('leased', 'running') AND NEW.state = 'queued' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NOT (
         NEW.attempt = OLD.attempt
         OR (
           NEW.attempt = OLD.attempt - 1
           AND NEW.max_attempts = OLD.max_attempts
           AND NEW.lost_on_workers IS NOT DISTINCT FROM OLD.lost_on_workers
           AND (
             OLD.kind = 'nix_eval'
             OR (
               OLD.kind = 'nix_build'
               AND OLD.lease_lane = 'cached_build'
               AND NEW.require_build_slot IS TRUE
             )
           )
         )
       ) THEN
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
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores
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
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores THEN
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
       OR NEW.lease_lane IS DISTINCT FROM OLD.lease_lane
       OR NEW.leased_expected_memory_mib IS DISTINCT FROM OLD.leased_expected_memory_mib
       OR NEW.leased_expected_cores_millicores
         IS DISTINCT FROM OLD.leased_expected_cores_millicores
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
