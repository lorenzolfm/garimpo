ALTER TABLE runs
  ADD COLUMN concurrency_group TEXT,
  ADD COLUMN concurrency_limit positive_smallint,
  ADD COLUMN cancel_in_progress BOOLEAN,
  ADD CONSTRAINT runs_concurrency_paired CHECK (
    (concurrency_group IS NULL) = (concurrency_limit IS NULL)
    AND (concurrency_group IS NULL) = (cancel_in_progress IS NULL)
  ),
  ADD CONSTRAINT runs_concurrency_bounds CHECK (
    concurrency_group IS NULL OR (
      length(concurrency_group) BETWEEN 1 AND 128
      AND concurrency_group ~ '^[A-Za-z0-9._:/-]+$'
      AND concurrency_limit <= 16
    )
  ),
  DROP CONSTRAINT runs_superseded_by,
  ADD CONSTRAINT runs_superseded_by CHECK (
    superseded_by_run_id IS NULL OR (
      state = 'cancelled' AND cancel_reason = 'superseded' AND superseded_by_run_id <> id
      AND (
        (
          trigger_event IN ('push', 'pull_request')
          AND webhook_role IS DISTINCT FROM 'independent'
        )
        OR concurrency_group IS NOT NULL
      )
    )
  );

CREATE INDEX runs_active_concurrency_group_idx
  ON runs (project_id, concurrency_group)
  WHERE concurrency_group IS NOT NULL AND state IN ('pending', 'waiting', 'running');

CREATE OR REPLACE FUNCTION runs_check_supersession() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND OLD.state = 'cancelled' AND NEW.state <> 'cancelled' THEN
    NEW.superseded_by_run_id := NULL;
  ELSIF NEW.superseded_by_run_id IS NOT NULL AND NOT (
    EXISTS (
      SELECT FROM runs
      WHERE id = NEW.superseded_by_run_id AND project_id = NEW.project_id
        AND head_sha <> NEW.head_sha AND trigger_event IN ('push', 'pull_request')
        AND webhook_role IS DISTINCT FROM 'independent'
    )
    OR (
      NEW.concurrency_group IS NOT NULL AND EXISTS (
        SELECT FROM runs
        WHERE id = NEW.superseded_by_run_id AND project_id = NEW.project_id
          AND concurrency_group = NEW.concurrency_group
      )
    )
  ) THEN
    RAISE EXCEPTION 'a replacement must be a different webhook commit or same concurrency group'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_check_supersession';
  END IF;
  RETURN NEW;
END
$$;

ALTER TABLE jobs
  ADD COLUMN concurrency_group TEXT,
  ADD COLUMN concurrency_limit positive_smallint,
  ADD COLUMN cancel_in_progress BOOLEAN,
  ADD CONSTRAINT jobs_concurrency_paired CHECK (
    (concurrency_group IS NULL) = (concurrency_limit IS NULL)
    AND (concurrency_group IS NULL) = (cancel_in_progress IS NULL)
  ),
  ADD CONSTRAINT jobs_concurrency_bounds CHECK (
    concurrency_group IS NULL OR (
      length(concurrency_group) BETWEEN 1 AND 128
      AND concurrency_group ~ '^[A-Za-z0-9._:/-]+$'
      AND concurrency_limit <= 16
    )
  ),
  DROP CONSTRAINT jobs_replaced,
  ADD CONSTRAINT jobs_replaced CHECK (
    replaced_by_run_id IS NULL OR (
      kind = 'step' AND replaced_by_run_id <> run_id AND (
        (condition_skipped IS NOT NULL AND spec_json @> '{"skip_if_newer_ready": true}')
        OR (concurrency_group IS NOT NULL AND state = 'cancelled')
      )
    )
  );

CREATE INDEX jobs_active_concurrency_group_idx
  ON jobs (concurrency_group, run_id)
  WHERE concurrency_group IS NOT NULL AND state IN ('leased', 'running', 'stopping');

CREATE INDEX jobs_queued_concurrency_group_idx
  ON jobs (concurrency_group, run_id)
  WHERE concurrency_group IS NOT NULL AND state = 'queued';

CREATE FUNCTION active_concurrency_group_jobs(p_project_id BIGINT, p_group TEXT)
RETURNS INTEGER LANGUAGE sql STABLE AS $$
  SELECT count(*)::INTEGER
  FROM jobs j
  JOIN runs r ON r.id = j.run_id
  WHERE j.concurrency_group = p_group
    AND j.state IN ('leased', 'running', 'stopping')
    AND r.project_id = p_project_id
$$;

CREATE FUNCTION active_concurrency_group_runs(p_project_id BIGINT, p_group TEXT, p_run_id BIGINT)
RETURNS INTEGER LANGUAGE sql STABLE AS $$
  SELECT count(*)::INTEGER
  FROM runs r
  WHERE r.project_id = p_project_id
    AND r.concurrency_group = p_group
    AND r.state IN ('pending', 'waiting', 'running')
    AND r.id <> p_run_id
    AND (
      r.id < p_run_id
      OR EXISTS (
        SELECT FROM jobs j
        WHERE j.run_id = r.id
          AND j.kind <> 'nix_eval'
          AND j.state IN ('leased', 'running', 'stopping')
      )
    )
$$;

CREATE FUNCTION ready_concurrency_successor(candidate BIGINT, at_time TIMESTAMPTZ)
RETURNS BIGINT LANGUAGE sql STABLE AS $$
  SELECT j2.run_id
  FROM jobs j1
  JOIN runs r1 ON r1.id = j1.run_id
  JOIN runs r2 ON r2.project_id = r1.project_id
  JOIN jobs j2 ON j2.run_id = r2.id
  WHERE j1.id = candidate
    AND j1.state = 'queued'
    AND j1.kind = 'step'
    AND j1.concurrency_group IS NOT NULL
    AND j1.concurrency_limit = 1
    AND j1.cancel_in_progress = FALSE
    AND j2.concurrency_group = j1.concurrency_group
    AND j2.name = j1.name
    AND j2.kind = 'step'
    AND j2.run_id > j1.run_id
    AND j2.state = 'queued'
    AND r2.state IN ('pending', 'waiting', 'running')
    AND (j2.retry_at IS NULL OR j2.retry_at <= at_time)
    AND (
      cardinality(job_secret_names(j2.kind, j2.spec_json)) = 0
      OR run_may_receive_secrets(
        r2.project_id,
        r2.trigger_event,
        r2.ref_name,
        job_secret_names(j2.kind, j2.spec_json)
      )
    )
    AND coalesce(j2.spec_json->>'when_status', 'on_success') <> 'on_failure'
    AND job_queued_at(
      j2.run_id,
      j2.depends_on,
      '{}'::jsonb,
      j2.attempt,
      j2.github_check_run_id,
      j2.created_at,
      j2.updated_at
    ) IS NOT NULL
  ORDER BY j2.run_id DESC, j2.id DESC
  LIMIT 1
$$;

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
  ELSIF TG_OP = 'UPDATE'
    AND OLD.state IN ('queued', 'leased', 'running', 'stopping')
    AND OLD.concurrency_group IS NOT NULL
    AND NEW.state = 'cancelled'
    AND NEW.replaced_by_run_id IS NOT NULL
    AND EXISTS (
      SELECT FROM jobs j2
      JOIN runs r2 ON r2.id = j2.run_id
      JOIN runs r1 ON r1.id = OLD.run_id
      WHERE r2.id = NEW.replaced_by_run_id
        AND r2.project_id = r1.project_id
        AND j2.concurrency_group = OLD.concurrency_group
    ) THEN
    RETURN NEW;
  ELSIF NEW.replaced_by_run_id IS NULL THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'only a ready successor can replace a queued deploy'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_replacement';
END
$$;
