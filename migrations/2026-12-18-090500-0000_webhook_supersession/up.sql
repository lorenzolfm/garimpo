ALTER TABLE github_ref_heads ADD COLUMN previous_sha git_commit;

ALTER TABLE runs
  ADD COLUMN superseded_by_run_id BIGINT REFERENCES runs (id) ON DELETE SET NULL,
  ADD CONSTRAINT runs_superseded_by CHECK (
    superseded_by_run_id IS NULL OR (
      state = 'cancelled' AND cancel_reason = 'superseded' AND superseded_by_run_id <> id
      AND trigger_event IN ('push', 'pull_request') AND webhook_role IS DISTINCT FROM 'independent'
    )
  );

CREATE FUNCTION runs_check_supersession() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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

CREATE TRIGGER runs_check_supersession
  BEFORE INSERT OR UPDATE OF state, superseded_by_run_id ON runs
  FOR EACH ROW EXECUTE FUNCTION runs_check_supersession();
