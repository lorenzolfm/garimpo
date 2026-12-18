CREATE TYPE webhook_role AS ENUM ('primary', 'rerun', 'independent');

ALTER TABLE runs
  ADD COLUMN webhook_role webhook_role,
  ADD CONSTRAINT runs_webhook_role_trigger CHECK (
    webhook_role IS NULL OR webhook_role = 'independent'
    OR trigger_event IN ('push', 'pull_request')
  );

CREATE FUNCTION runs_webhook_role_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NEW.webhook_role = 'rerun' THEN
      RAISE EXCEPTION 'a new webhook run cannot be a rerun'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_webhook_role_transition';
    END IF;
  ELSIF NEW.webhook_role IS DISTINCT FROM OLD.webhook_role THEN
    RAISE EXCEPTION 'only reopening a cancelled run can release the webhook claim'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_webhook_role_transition';
  ELSIF OLD.webhook_role = 'primary' AND OLD.state = 'cancelled' AND NEW.state <> 'cancelled' THEN
    NEW.webhook_role := 'rerun';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER runs_webhook_role_transition BEFORE INSERT OR UPDATE OF state, webhook_role ON runs
  FOR EACH ROW EXECUTE FUNCTION runs_webhook_role_transition();

CREATE UNIQUE INDEX runs_one_webhook_per_commit
  ON runs (project_id, head_sha)
  WHERE webhook_role = 'primary' AND state <> 'cancelled';

CREATE INDEX runs_by_project_head_sha
  ON runs (project_id, head_sha, webhook_role, id)
  INCLUDE (trigger_event, state);

DROP INDEX runs_by_webhook_context;

ALTER TABLE github_webhook_deliveries
  ADD COLUMN deduplicated_run_id BIGINT REFERENCES runs (id) ON DELETE SET NULL,
  ADD CONSTRAINT github_webhook_deduplication_event CHECK (
    deduplicated_run_id IS NULL OR event_name IN ('push', 'pull_request')
  );
