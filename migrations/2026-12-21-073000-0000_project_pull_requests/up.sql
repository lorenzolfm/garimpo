CREATE TYPE pull_request_state AS ENUM (
  'open',
  'merged',
  'closed'
);

CREATE DOMAIN pull_request_author AS TEXT
  CONSTRAINT pull_request_author_valid CHECK (
    octet_length(VALUE) >= 1
    AND octet_length(VALUE) <= 128
    AND VALUE ~ '^[A-Za-z0-9._\[\]-]+$'
  );

CREATE TABLE project_pull_requests (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  number positive_bigint NOT NULL,
  author pull_request_author NOT NULL,
  state pull_request_state NOT NULL,
  github_updated_at TIMESTAMPTZ NOT NULL CHECK (isfinite(github_updated_at)),
  synced_at TIMESTAMPTZ NOT NULL CHECK (isfinite(synced_at)),
  PRIMARY KEY (project_id, number)
);

CREATE INDEX project_pull_requests_project_author_state_idx
  ON project_pull_requests (project_id, author, state);

CREATE FUNCTION project_pull_requests_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.project_id <> OLD.project_id
     OR NEW.number <> OLD.number THEN
    RAISE EXCEPTION 'pull request identity fields are immutable'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_pull_requests_transitions';
  END IF;
  IF OLD.state = 'merged' AND NEW.state <> 'merged' THEN
    RAISE EXCEPTION 'a merged pull request cannot change state'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_pull_requests_transitions';
  END IF;
  IF NEW.github_updated_at < OLD.github_updated_at THEN
    RAISE EXCEPTION 'pull request github_updated_at never moves backwards'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_pull_requests_transitions';
  END IF;
  IF NEW.synced_at < OLD.synced_at THEN
    RAISE EXCEPTION 'pull request synced_at never moves backwards'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_pull_requests_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER project_pull_requests_transitions
  BEFORE UPDATE ON project_pull_requests
  FOR EACH ROW EXECUTE FUNCTION project_pull_requests_transitions();

CREATE TABLE project_pull_request_syncs (
  project_id BIGINT PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
  backfilled_at TIMESTAMPTZ NOT NULL CHECK (isfinite(backfilled_at)),
  watermark_at TIMESTAMPTZ NOT NULL CHECK (isfinite(watermark_at)),
  last_synced_at TIMESTAMPTZ NOT NULL CHECK (isfinite(last_synced_at)),
  CONSTRAINT project_pull_request_syncs_timestamps CHECK (
    last_synced_at >= backfilled_at
  )
);

CREATE FUNCTION project_pull_request_syncs_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.project_id <> OLD.project_id
     OR NEW.backfilled_at <> OLD.backfilled_at THEN
    RAISE EXCEPTION 'pull request sync identity fields are immutable'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_pull_request_syncs_transitions';
  END IF;
  IF NEW.watermark_at < OLD.watermark_at THEN
    RAISE EXCEPTION 'pull request sync watermark_at never moves backwards'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_pull_request_syncs_transitions';
  END IF;
  IF NEW.last_synced_at < OLD.last_synced_at THEN
    RAISE EXCEPTION 'pull request sync last_synced_at never moves backwards'
      USING ERRCODE = 'check_violation',
        CONSTRAINT = 'project_pull_request_syncs_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER project_pull_request_syncs_transitions
  BEFORE UPDATE ON project_pull_request_syncs
  FOR EACH ROW EXECUTE FUNCTION project_pull_request_syncs_transitions();
