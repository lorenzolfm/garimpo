DROP TABLE analysis_context_files;

ALTER TABLE project_context_items
  DROP CONSTRAINT project_context_items_fields_by_kind,
  DROP COLUMN as_instruction,
  DROP COLUMN file_path;

DELETE FROM project_context_items WHERE kind = 'repo_file';

ALTER TYPE context_kind RENAME TO context_kind_with_repo_file;
CREATE TYPE context_kind AS ENUM ('link', 'note', 'instruction', 'design_system');
ALTER TABLE project_context_items
  ALTER COLUMN kind TYPE context_kind USING kind::TEXT::context_kind;
DROP TYPE context_kind_with_repo_file;

ALTER TABLE project_context_items
  ADD CONSTRAINT project_context_items_fields_by_kind CHECK (
    (kind::TEXT IN ('link', 'design_system')) = (url IS NOT NULL)
    AND (kind::TEXT = 'link' OR body IS NOT NULL)
  );

DROP DOMAIN context_file_path;
DROP TYPE context_file_status;
