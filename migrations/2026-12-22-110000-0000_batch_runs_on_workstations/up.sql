ALTER TABLE jobs
  DROP CONSTRAINT jobs_leased_expected_size_consistent,
  ADD CONSTRAINT jobs_leased_expected_size_consistent CHECK (
    (leased_expected_memory_mib IS NULL) = (leased_expected_cores_millicores IS NULL)
    AND (
      leased_expected_memory_mib IS NULL
      OR (
        worker_id IS NOT NULL
        AND lease_lane IN ('build', 'batch')
        AND leased_expected_memory_mib <= 16777216
        AND leased_expected_cores_millicores <= 256000
      )
    )
  );

CREATE FUNCTION slot_worker_name(target_run_id BIGINT) RETURNS TEXT LANGUAGE sql STABLE AS $$
  SELECT workers.name::text
    FROM slots
    JOIN workers ON workers.name::text = slots.capacity_unit::text
   WHERE slots.run_id = target_run_id
     AND workers.status <> 'revoked'
   LIMIT 1
$$;

ALTER TABLE jobs
  DROP CONSTRAINT jobs_lost_lease_terminal,
  ADD CONSTRAINT jobs_lost_lease_terminal CHECK (
    lost_lease_terminal IS NULL OR (
      state = 'worker_lost'
      AND (lost_on_workers IS NOT NULL OR kind IN ('fuzz', 'mutation'))
      AND summary_markdown IS NOT NULL
    )
  );

CREATE OR REPLACE FUNCTION jobs_check_lost_leases() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  old_len INTEGER;
  new_len INTEGER;
  appended BOOLEAN;
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NEW.lost_on_workers IS NOT NULL OR NEW.lost_lease_terminal IS NOT NULL THEN
      RAISE EXCEPTION 'a new job cannot start with lost lease history'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_lost_leases';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.lost_on_workers IS NULL
     AND NEW.lost_on_workers IS NULL
     AND OLD.lost_lease_terminal IS NULL
     AND NEW.lost_lease_terminal IS NULL THEN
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
    IF NEW.lost_on_workers IS NOT NULL OR NEW.lost_lease_terminal IS NOT NULL THEN
      RAISE EXCEPTION 'rerunning a job must clear lost lease history'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_lost_leases';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.lost_on_workers IS NOT DISTINCT FROM OLD.lost_on_workers
     AND NEW.lost_lease_terminal IS NOT DISTINCT FROM OLD.lost_lease_terminal THEN
    RETURN NEW;
  END IF;
  old_len := coalesce(cardinality(OLD.lost_on_workers), 0);
  new_len := coalesce(cardinality(NEW.lost_on_workers), 0);
  appended :=
    NEW.lost_on_workers IS NOT NULL
    AND new_len = old_len + 1
    AND (old_len = 0 OR NEW.lost_on_workers[1:old_len] = OLD.lost_on_workers);
  IF appended
     AND OLD.state IN ('leased', 'running')
     AND NEW.state = 'queued'
     AND OLD.lost_lease_terminal IS NULL
     AND NEW.lost_lease_terminal IS NULL THEN
    RETURN NEW;
  END IF;
  IF appended
     AND OLD.state IN ('leased', 'running', 'stopping')
     AND NEW.state = 'worker_lost'
     AND OLD.lost_lease_terminal IS NULL
     AND NEW.lost_lease_terminal IS NOT NULL THEN
    RETURN NEW;
  END IF;
  IF NEW.kind IN ('fuzz', 'mutation')
     AND NEW.lost_on_workers IS NULL
     AND OLD.state IN ('leased', 'running', 'stopping')
     AND NEW.state = 'worker_lost'
     AND NEW.lost_lease_terminal IS NOT NULL THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid lost lease transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_lost_leases';
END
$$;
