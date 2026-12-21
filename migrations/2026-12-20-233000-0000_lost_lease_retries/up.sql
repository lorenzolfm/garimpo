ALTER TABLE workers
  ADD COLUMN fallback tautology,
  ADD CONSTRAINT workers_revoked_not_fallback CHECK (
    status <> 'revoked' OR fallback IS NULL
  );

CREATE FUNCTION ci_lost_workers_valid(names TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(names) = 1
    AND array_lower(names, 1) = 1
    AND cardinality(names) BETWEEN 1 AND 3
    AND array_position(names, NULL) IS NULL
    AND (
      SELECT count(*) = cardinality(names)
        FROM unnest(names) AS worker_name
       WHERE worker_name ~ '^[a-z0-9]+(-[a-z0-9]+)*$'
         AND octet_length(worker_name) <= 64
    )
$$;

ALTER TABLE jobs
  ADD COLUMN lost_on_workers TEXT[],
  ADD COLUMN lost_lease_terminal tautology,
  ADD CONSTRAINT jobs_lost_lease_terminal CHECK (
    lost_lease_terminal IS NULL OR (
      state = 'worker_lost'
      AND lost_on_workers IS NOT NULL
      AND summary_markdown IS NOT NULL
    )
  ),
  ADD CONSTRAINT jobs_lost_on_workers CHECK (
    lost_on_workers IS NULL OR (
      ci_lost_workers_valid(lost_on_workers)
      AND kind NOT IN ('fuzz', 'mutation')
      AND lease_id > 0
      AND attempt >= cardinality(lost_on_workers)
      AND (
        state NOT IN ('leased', 'running', 'stopping')
        OR attempt > cardinality(lost_on_workers)
      )
      AND (
        cardinality(lost_on_workers) <= 2
        OR (state = 'worker_lost' AND lost_lease_terminal IS NOT NULL)
      )
    )
  );

CREATE FUNCTION jobs_check_lost_leases() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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
  RAISE EXCEPTION 'invalid lost lease transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_lost_leases';
END
$$;

CREATE TRIGGER jobs_check_lost_leases AFTER INSERT OR UPDATE ON jobs
  FOR EACH ROW EXECUTE FUNCTION jobs_check_lost_leases();
