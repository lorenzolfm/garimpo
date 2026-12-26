CREATE DOMAIN git_tree AS TEXT
  CONSTRAINT git_tree_hex CHECK (VALUE ~ '^[0-9a-f]{40}$');

ALTER TABLE projects ADD COLUMN ignore_pull_request_results tautology;

ALTER TABLE runs ADD COLUMN head_tree git_tree;

CREATE INDEX runs_pull_request_by_tree ON runs (project_id, head_tree, id DESC)
  WHERE trigger_event = 'pull_request' AND head_tree IS NOT NULL;

ALTER TABLE jobs
  ADD COLUMN reuse_key sha256,
  ADD COLUMN reused_from_run_id BIGINT,
  ADD CONSTRAINT jobs_reused_from_fkey FOREIGN KEY (reused_from_run_id, name)
    REFERENCES jobs (run_id, name),
  ADD CONSTRAINT jobs_reused CHECK (
    reused_from_run_id IS NULL OR (
      state = 'succeeded'
      AND kind IN ('nix_build', 'step')
      AND cardinality(job_secret_names(kind, spec_json)) = 0
      AND reuse_key IS NOT NULL
      AND reused_from_run_id <> run_id
    )
  ),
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
        lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND CASE
          WHEN reused_from_run_id IS NULL THEN
            worker_id IS NOT NULL
            AND lease_id > 0
            AND started_at IS NOT NULL
            AND exit_code = 0
            AND attempt > 0
          ELSE
            worker_id IS NULL
            AND lease_id = 0
            AND started_at IS NULL
            AND exit_code IS NULL
            AND summary_markdown IS NULL
            AND attempt = 0
        END
      WHEN 'failed' THEN
        lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND (exit_code IS NULL OR exit_code <> 0)
        AND CASE
          WHEN worker_id IS NULL THEN
            kind = 'step'
            AND started_at IS NULL
            AND exit_code IS NULL
            AND summary_markdown IS NOT NULL
          ELSE lease_id > 0 AND attempt > 0
        END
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

CREATE INDEX jobs_reused_from ON jobs (reused_from_run_id, name)
  WHERE reused_from_run_id IS NOT NULL;

CREATE INDEX jobs_by_reuse_key ON jobs (reuse_key) WHERE reuse_key IS NOT NULL;

CREATE FUNCTION runs_head_tree() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'a run head_tree is immutable once set'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_head_tree';
END
$$;

CREATE TRIGGER runs_head_tree BEFORE UPDATE OF head_tree ON runs
  FOR EACH ROW WHEN (OLD.head_tree IS NOT NULL AND NEW.head_tree IS DISTINCT FROM OLD.head_tree)
  EXECUTE FUNCTION runs_head_tree();

CREATE FUNCTION jobs_check_reuse() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND NEW.reuse_key IS DISTINCT FROM OLD.reuse_key THEN
    RAISE EXCEPTION 'a job reuse_key is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_reuse';
  END IF;
  IF NEW.reused_from_run_id IS NULL
    OR (TG_OP = 'UPDATE' AND NEW.reused_from_run_id = OLD.reused_from_run_id) THEN
    RETURN NEW;
  END IF;
  IF TG_OP = 'INSERT' AND EXISTS (
    SELECT FROM runs AS run
    JOIN projects AS project ON project.id = run.project_id
    JOIN runs AS source ON source.project_id = run.project_id AND source.head_tree = run.head_tree
    JOIN jobs AS earlier ON earlier.run_id = source.id AND earlier.name = NEW.name
    WHERE run.id = NEW.run_id
      AND run.trigger_event = 'push'
      AND run.webhook_role = 'primary'
      AND run.ref_name = 'refs/heads/' || project.default_branch
      AND project.ignore_pull_request_results IS NULL
      AND source.id = NEW.reused_from_run_id
      AND source.trigger_event = 'pull_request'
      AND source.webhook_role = 'primary'
      AND source.released_at IS NULL
      AND source.state = 'succeeded'
      AND earlier.state = 'succeeded'
      AND earlier.worker_id IS NOT NULL
      AND earlier.kind = NEW.kind
      AND earlier.required_arch = NEW.required_arch
      AND earlier.reuse_key = NEW.reuse_key
  ) THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'a job reuses only the same job of a trusted pull request run on the same tree'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_reuse';
END
$$;

CREATE TRIGGER jobs_check_reuse BEFORE INSERT OR UPDATE OF reuse_key, reused_from_run_id ON jobs
  FOR EACH ROW EXECUTE FUNCTION jobs_check_reuse();
