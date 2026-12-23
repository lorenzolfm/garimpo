DROP TRIGGER suggestions_pick_a_design ON suggestions;
DROP FUNCTION suggestions_pick_a_design();
ALTER TABLE suggestions
  DROP CONSTRAINT suggestions_chosen_version_fkey,
  DROP CONSTRAINT suggestions_chosen_version_needs_option,
  DROP COLUMN chosen_version_id;

DROP TRIGGER analyses_design_immutable ON analyses;
DROP FUNCTION analyses_design_immutable();
DROP INDEX analyses_one_open;
DROP INDEX analyses_by_revised_version;

ALTER TABLE analyses
  DROP CONSTRAINT analyses_page_by_kind,
  DROP CONSTRAINT analyses_revision_by_kind,
  DROP CONSTRAINT analyses_loop_by_kind,
  DROP CONSTRAINT analyses_kind_by_trigger,
  DROP CONSTRAINT analyses_revises_version_fkey,
  DROP COLUMN revises_version_id,
  DROP COLUMN page_url;

ALTER TYPE analysis_kind RENAME TO analysis_kind_with_revise;
CREATE TYPE analysis_kind AS ENUM ('observe', 'investigate', 'suggest');
ALTER TABLE analyses
  ALTER COLUMN kind TYPE analysis_kind USING kind::TEXT::analysis_kind;
DROP TYPE analysis_kind_with_revise;

ALTER TYPE analysis_failure RENAME TO analysis_failure_with_page_unreadable;
CREATE TYPE analysis_failure AS ENUM (
  'invalid_result',
  'harness_error',
  'timeout',
  'lease_expired',
  'verification_unavailable'
);
ALTER TABLE analyses
  ALTER COLUMN last_failure TYPE analysis_failure USING last_failure::TEXT::analysis_failure;
DROP TYPE analysis_failure_with_page_unreadable;

ALTER TABLE analyses
  ADD CONSTRAINT analyses_loop_by_kind CHECK (
    (kind::TEXT = 'suggest') = (loop_id IS NOT NULL)
  ),
  ADD CONSTRAINT analyses_kind_by_trigger CHECK (
    CASE trigger::TEXT
      WHEN 'finding' THEN kind::TEXT = 'investigate' AND finding_fingerprint IS NOT NULL
      WHEN 'daily' THEN kind::TEXT = 'investigate' AND finding_fingerprint IS NULL
      WHEN 'cadence' THEN kind::TEXT = 'suggest' AND finding_fingerprint IS NULL
      ELSE kind::TEXT = 'investigate' OR finding_fingerprint IS NULL
    END
  );

CREATE UNIQUE INDEX analyses_one_open
  ON analyses (project_id, kind, finding_fingerprint, loop_id)
  NULLS NOT DISTINCT
  WHERE state IN ('queued', 'leased', 'verifying');

DROP TABLE design_comments;
DROP TABLE design_screens;
DROP TABLE design_versions;
DROP TABLE design_pages;

ALTER TABLE loops
  DROP CONSTRAINT loops_read_evidence,
  DROP COLUMN page_url,
  ADD CONSTRAINT loops_read_evidence CHECK (reads_runs OR reads_tests OR reads_signals);

ALTER TABLE project_context_items
  DROP CONSTRAINT project_context_items_fields_by_kind;
ALTER TYPE context_kind RENAME TO context_kind_with_design_system;
CREATE TYPE context_kind AS ENUM ('link', 'note', 'instruction');
ALTER TABLE project_context_items
  ALTER COLUMN kind TYPE context_kind USING kind::TEXT::context_kind;
DROP TYPE context_kind_with_design_system;
ALTER TABLE project_context_items
  ADD CONSTRAINT project_context_items_fields_by_kind CHECK (
    (kind = 'link') = (url IS NOT NULL)
    AND (kind = 'link' OR body IS NOT NULL)
  );

DROP DOMAIN webp_image;
DROP DOMAIN design_code;
DROP TYPE design_viewport;
