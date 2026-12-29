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
  ADD COLUMN as_instruction tautology,
  DROP CONSTRAINT project_context_items_fields_by_kind,
  ADD CONSTRAINT project_context_items_fields_by_kind CHECK (
    CASE kind::TEXT
      WHEN 'link' THEN url IS NOT NULL AND file_path IS NULL AND as_instruction IS NULL
      WHEN 'note' THEN url IS NULL AND body IS NOT NULL AND file_path IS NULL
        AND as_instruction IS NULL
      WHEN 'instruction' THEN url IS NULL AND body IS NOT NULL AND file_path IS NULL
        AND as_instruction IS NULL
      WHEN 'design_system' THEN url IS NOT NULL AND body IS NOT NULL AND file_path IS NULL
        AND as_instruction IS NULL
      WHEN 'repo_file' THEN url IS NULL AND file_path IS NOT NULL
      ELSE FALSE
    END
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
  CONSTRAINT analysis_context_files_position_bounded CHECK (position < 20),
  CONSTRAINT analysis_context_files_fields_by_status CHECK (
    CASE status
      WHEN 'loaded' THEN commit_sha IS NOT NULL AND byte_len IS NOT NULL AND byte_len <= 32768
      WHEN 'missing' THEN commit_sha IS NOT NULL AND byte_len IS NULL
      WHEN 'oversized' THEN commit_sha IS NOT NULL AND (byte_len IS NULL OR byte_len > 32768)
      WHEN 'unreadable' THEN byte_len IS NULL
      ELSE FALSE
    END
  )
);
