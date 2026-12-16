ALTER TABLE workers ADD COLUMN cap_fuzz BOOLEAN;

CREATE TABLE job_artifact_payloads (
  artifact_id BIGINT PRIMARY KEY REFERENCES job_artifacts (id) ON DELETE CASCADE,
  content BYTEA NOT NULL,
  CONSTRAINT job_artifact_payloads_size CHECK (octet_length(content) <= 16777216)
);
