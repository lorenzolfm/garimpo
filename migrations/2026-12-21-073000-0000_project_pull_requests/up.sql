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

CREATE TABLE project_pull_request_syncs (
  project_id BIGINT PRIMARY KEY REFERENCES projects (id) ON DELETE CASCADE,
  backfilled_at TIMESTAMPTZ NOT NULL CHECK (isfinite(backfilled_at)),
  watermark_at TIMESTAMPTZ NOT NULL CHECK (isfinite(watermark_at)),
  last_synced_at TIMESTAMPTZ NOT NULL CHECK (isfinite(last_synced_at)),
  CONSTRAINT project_pull_request_syncs_timestamps CHECK (
    last_synced_at >= backfilled_at
  )
);
