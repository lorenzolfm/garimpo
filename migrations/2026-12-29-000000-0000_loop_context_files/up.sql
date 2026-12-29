ALTER TYPE context_kind ADD VALUE 'repo_file';

CREATE TYPE context_file_status AS ENUM ('loaded', 'missing', 'oversized', 'unreadable');

CREATE DOMAIN context_file_path AS non_empty_text
  CONSTRAINT context_file_path_valid CHECK (
    octet_length(VALUE) <= 256
    AND VALUE ~ '^[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*$'
    AND VALUE !~ '(^|/)\.\.?($|/)'
  );

ALTER TABLE project_context_items
  ADD COLUMN file_path context_file_path,
  ADD COLUMN as_instruction BOOLEAN NOT NULL DEFAULT FALSE,
  DROP CONSTRAINT project_context_items_fields_by_kind,
  ADD CONSTRAINT project_context_items_fields_by_kind CHECK (
    (kind::TEXT IN ('link', 'design_system')) = (url IS NOT NULL)
    AND (kind::TEXT = 'repo_file') = (file_path IS NOT NULL)
    AND (kind::TEXT IN ('link', 'repo_file') OR body IS NOT NULL)
    AND (kind::TEXT = 'repo_file' OR NOT as_instruction)
  );

CREATE TABLE analysis_context_files (
  analysis_id BIGINT NOT NULL REFERENCES analyses (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  title loop_name NOT NULL,
  file_path context_file_path NOT NULL,
  commit_sha git_commit,
  byte_len non_negative_integer,
  status context_file_status NOT NULL,
  PRIMARY KEY (analysis_id, position),
  CONSTRAINT analysis_context_files_loaded_fields CHECK (
    CASE status
      WHEN 'loaded' THEN commit_sha IS NOT NULL AND byte_len IS NOT NULL
      ELSE TRUE
    END
  )
);
