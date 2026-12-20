CREATE TYPE annotation_style AS ENUM (
  'info',
  'success',
  'warning',
  'error'
);

CREATE DOMAIN annotation_context AS TEXT
  CONSTRAINT annotation_context_bounds CHECK (
    octet_length(VALUE) >= 1
    AND octet_length(VALUE) <= 128
    AND VALUE ~ '^[A-Za-z0-9._:/-]+$'
  );

CREATE DOMAIN annotation_markdown AS TEXT
  CONSTRAINT annotation_markdown_bounds CHECK (
    octet_length(VALUE) >= 1
    AND octet_length(VALUE) <= 1048576
  );

CREATE TABLE run_annotations (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  context annotation_context NOT NULL,
  style annotation_style NOT NULL,
  markdown annotation_markdown NOT NULL,
  created_at TIMESTAMPTZ NOT NULL CHECK (isfinite(created_at)),
  updated_at TIMESTAMPTZ NOT NULL CHECK (isfinite(updated_at)),
  UNIQUE (job_id, context),
  CONSTRAINT run_annotations_timestamps CHECK (updated_at >= created_at)
);

CREATE INDEX run_annotations_by_run_id
  ON run_annotations (run_id, id);
