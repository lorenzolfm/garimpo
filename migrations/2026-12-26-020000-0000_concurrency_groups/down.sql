CREATE OR REPLACE FUNCTION jobs_check_replacement() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND OLD.replaced_by_run_id IS NOT NULL THEN
    IF NEW.state = 'queued' AND NEW.replaced_by_run_id IS NULL THEN
      RETURN NEW;
    END IF;
  ELSIF TG_OP = 'UPDATE' AND OLD.state = 'queued'
    AND NEW.replaced_by_run_id IS NOT NULL
    AND NEW.replaced_by_run_id = ready_successor(OLD.id) THEN
    RETURN NEW;
  ELSIF NEW.replaced_by_run_id IS NULL THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'only a ready successor can replace a queued deploy'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_replacement';
END
$$;

DROP FUNCTION ready_concurrency_successor(BIGINT, TIMESTAMPTZ);
DROP FUNCTION active_concurrency_group_runs(BIGINT, TEXT, BIGINT);
DROP FUNCTION active_concurrency_group_jobs(BIGINT, TEXT);

DROP INDEX jobs_queued_concurrency_group_idx;
DROP INDEX jobs_active_concurrency_group_idx;

ALTER TABLE jobs
  DROP CONSTRAINT jobs_replaced,
  ADD CONSTRAINT jobs_replaced CHECK (
    replaced_by_run_id IS NULL OR (
      condition_skipped IS NOT NULL AND kind = 'step' AND replaced_by_run_id <> run_id
      AND spec_json @> '{"skip_if_newer_ready": true}'
    )
  ),
  DROP CONSTRAINT jobs_concurrency_bounds,
  DROP CONSTRAINT jobs_concurrency_paired,
  DROP COLUMN cancel_in_progress,
  DROP COLUMN concurrency_limit,
  DROP COLUMN concurrency_group;

CREATE OR REPLACE FUNCTION runs_check_supersession() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND OLD.state = 'cancelled' AND NEW.state <> 'cancelled' THEN
    NEW.superseded_by_run_id := NULL;
  ELSIF NEW.superseded_by_run_id IS NOT NULL AND NOT EXISTS (
    SELECT FROM runs
    WHERE id = NEW.superseded_by_run_id AND project_id = NEW.project_id
      AND head_sha <> NEW.head_sha AND trigger_event IN ('push', 'pull_request')
      AND webhook_role IS DISTINCT FROM 'independent'
  ) THEN
    RAISE EXCEPTION 'a replacement must be a different webhook commit in the same project'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_check_supersession';
  END IF;
  RETURN NEW;
END
$$;

DROP INDEX runs_active_concurrency_group_idx;

ALTER TABLE runs
  DROP CONSTRAINT runs_superseded_by,
  ADD CONSTRAINT runs_superseded_by CHECK (
    superseded_by_run_id IS NULL OR (
      state = 'cancelled' AND cancel_reason = 'superseded' AND superseded_by_run_id <> id
      AND trigger_event IN ('push', 'pull_request') AND webhook_role IS DISTINCT FROM 'independent'
    )
  ),
  DROP CONSTRAINT runs_concurrency_bounds,
  DROP CONSTRAINT runs_concurrency_paired,
  DROP COLUMN cancel_in_progress,
  DROP COLUMN concurrency_limit,
  DROP COLUMN concurrency_group;
