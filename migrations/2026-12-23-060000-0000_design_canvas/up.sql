ALTER TYPE analysis_kind ADD VALUE 'revise';
ALTER TYPE analysis_failure ADD VALUE 'page_unreadable';
ALTER TYPE context_kind ADD VALUE 'design_system';

CREATE TYPE design_viewport AS ENUM ('desktop', 'mobile');

CREATE DOMAIN design_code AS TEXT
  CONSTRAINT design_code_bounds CHECK (
    octet_length(VALUE) <= 16384
    AND VALUE !~ '[\x01-\x08\x0b-\x1f\x7f]'
  );

CREATE DOMAIN webp_image AS BYTEA
  CONSTRAINT webp_image_bounds CHECK (
    octet_length(VALUE) BETWEEN 13 AND 393216
    AND substring(VALUE FROM 1 FOR 4) = '\x52494646'::BYTEA
    AND substring(VALUE FROM 9 FOR 4) = '\x57454250'::BYTEA
  );

ALTER TABLE project_context_items
  DROP CONSTRAINT project_context_items_fields_by_kind,
  ADD CONSTRAINT project_context_items_fields_by_kind CHECK (
    (kind::TEXT IN ('link', 'design_system')) = (url IS NOT NULL)
    AND (kind::TEXT = 'link' OR body IS NOT NULL)
  );

ALTER TABLE loops
  ADD COLUMN page_url context_url,
  DROP CONSTRAINT loops_read_evidence,
  ADD CONSTRAINT loops_read_evidence CHECK (
    reads_runs OR reads_tests OR reads_signals OR page_url IS NOT NULL
  );

CREATE TABLE design_pages (
  suggestion_id BIGINT PRIMARY KEY REFERENCES suggestions (id) ON DELETE CASCADE,
  url context_url NOT NULL,
  system_json JSONB NOT NULL,
  captured_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT design_pages_system_bounded CHECK (
    jsonb_typeof(system_json) = 'object'
    AND octet_length(system_json::TEXT) <= 131072
  ),
  CONSTRAINT design_pages_captured_at_finite CHECK (isfinite(captured_at))
);

CREATE TABLE design_versions (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT design_versions_public_id_unique UNIQUE,
  suggestion_id BIGINT NOT NULL REFERENCES design_pages (suggestion_id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  number positive_smallint NOT NULL,
  analysis_id BIGINT NOT NULL REFERENCES analyses (id) ON DELETE RESTRICT,
  revises_id BIGINT,
  rationale analyst_prose NOT NULL,
  improves_clarity BOOLEAN NOT NULL,
  improves_conversion BOOLEAN NOT NULL,
  improves_accessibility BOOLEAN NOT NULL,
  improves_consistency BOOLEAN NOT NULL,
  html design_code NOT NULL,
  css design_code NOT NULL,
  findings_json JSONB NOT NULL,
  accessible BOOLEAN NOT NULL
    GENERATED ALWAYS AS (NOT findings_json @> '[{"blocks": true}]'::JSONB) STORED,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT design_versions_number_unique UNIQUE (suggestion_id, position, number),
  CONSTRAINT design_versions_id_suggestion_unique UNIQUE (id, suggestion_id),
  CONSTRAINT design_versions_id_option_unique UNIQUE (id, suggestion_id, position),
  CONSTRAINT design_versions_option_fkey FOREIGN KEY (suggestion_id, position)
    REFERENCES suggestion_options (suggestion_id, position) ON DELETE CASCADE,
  CONSTRAINT design_versions_revises_fkey FOREIGN KEY (revises_id, suggestion_id, position)
    REFERENCES design_versions (id, suggestion_id, position) ON DELETE CASCADE,
  CONSTRAINT design_versions_number_bounded CHECK (number <= 8),
  CONSTRAINT design_versions_first_revises_nothing CHECK ((number = 1) = (revises_id IS NULL)),
  CONSTRAINT design_versions_improve_something CHECK (
    improves_clarity OR improves_conversion OR improves_accessibility OR improves_consistency
  ),
  CONSTRAINT design_versions_html_not_empty CHECK (html <> ''),
  CONSTRAINT design_versions_findings_bounded CHECK (
    jsonb_typeof(findings_json) = 'array'
    AND octet_length(findings_json::TEXT) <= 65536
  ),
  CONSTRAINT design_versions_created_at_finite CHECK (isfinite(created_at))
);

CREATE INDEX design_versions_by_analysis ON design_versions (analysis_id);
CREATE INDEX design_versions_by_revised ON design_versions (revises_id, suggestion_id, position)
  WHERE revises_id IS NOT NULL;

CREATE TABLE design_screens (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT design_screens_public_id_unique UNIQUE,
  suggestion_id BIGINT NOT NULL REFERENCES design_pages (suggestion_id) ON DELETE CASCADE,
  version_id BIGINT,
  viewport design_viewport NOT NULL,
  width positive_smallint NOT NULL,
  height positive_smallint NOT NULL,
  image webp_image NOT NULL,
  CONSTRAINT design_screens_version_fkey FOREIGN KEY (version_id, suggestion_id)
    REFERENCES design_versions (id, suggestion_id) ON DELETE CASCADE,
  CONSTRAINT design_screens_one_per_viewport
    UNIQUE NULLS NOT DISTINCT (suggestion_id, version_id, viewport)
);

CREATE INDEX design_screens_by_version ON design_screens (version_id, suggestion_id)
  WHERE version_id IS NOT NULL;

CREATE TABLE design_comments (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT design_comments_public_id_unique UNIQUE,
  suggestion_id BIGINT NOT NULL REFERENCES design_pages (suggestion_id) ON DELETE CASCADE,
  version_id BIGINT,
  viewport design_viewport NOT NULL,
  left_permille non_negative_smallint,
  top_permille non_negative_smallint,
  width_permille positive_smallint,
  height_permille positive_smallint,
  body analyst_prose NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT design_comments_version_fkey FOREIGN KEY (version_id, suggestion_id)
    REFERENCES design_versions (id, suggestion_id) ON DELETE CASCADE,
  CONSTRAINT design_comments_region_whole CHECK (
    num_nulls(left_permille, top_permille, width_permille, height_permille) IN (0, 4)
  ),
  CONSTRAINT design_comments_region_inside CHECK (
    left_permille + width_permille <= 1000
    AND top_permille + height_permille <= 1000
  ),
  CONSTRAINT design_comments_created_at_finite CHECK (isfinite(created_at))
);

CREATE INDEX design_comments_by_suggestion ON design_comments (suggestion_id, id);
CREATE INDEX design_comments_by_version ON design_comments (version_id, suggestion_id)
  WHERE version_id IS NOT NULL;

ALTER TABLE analyses
  ADD COLUMN page_url context_url,
  ADD COLUMN revises_version_id BIGINT,
  ADD CONSTRAINT analyses_revises_version_fkey FOREIGN KEY (revises_version_id)
    REFERENCES design_versions (id) ON DELETE RESTRICT,
  DROP CONSTRAINT analyses_loop_by_kind,
  ADD CONSTRAINT analyses_loop_by_kind CHECK (
    (kind::TEXT IN ('suggest', 'revise')) = (loop_id IS NOT NULL)
  ),
  ADD CONSTRAINT analyses_revision_by_kind CHECK (
    (kind::TEXT = 'revise') = (revises_version_id IS NOT NULL)
  ),
  ADD CONSTRAINT analyses_page_by_kind CHECK (
    page_url IS NULL OR kind::TEXT = 'suggest'
  );

CREATE INDEX analyses_by_revised_version ON analyses (revises_version_id, id DESC)
  WHERE revises_version_id IS NOT NULL;

DROP INDEX analyses_one_open;

CREATE UNIQUE INDEX analyses_one_open
  ON analyses (project_id, kind, finding_fingerprint, loop_id, revises_version_id)
  NULLS NOT DISTINCT
  WHERE state IN ('queued', 'leased', 'verifying');

CREATE FUNCTION analyses_design_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.page_url, NEW.revises_version_id)
    IS DISTINCT FROM (OLD.page_url, OLD.revises_version_id) THEN
    RAISE EXCEPTION 'what an analysis designs is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_design_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyses_design_immutable BEFORE UPDATE ON analyses
  FOR EACH ROW EXECUTE FUNCTION analyses_design_immutable();

ALTER TABLE suggestions
  ADD COLUMN chosen_version_id BIGINT,
  ADD CONSTRAINT suggestions_chosen_version_needs_option CHECK (
    chosen_version_id IS NULL OR chosen_position IS NOT NULL
  ),
  ADD CONSTRAINT suggestions_chosen_version_fkey
    FOREIGN KEY (chosen_version_id, id, chosen_position)
    REFERENCES design_versions (id, suggestion_id, position);

CREATE FUNCTION suggestions_pick_a_design() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.issue_number IS NOT NULL THEN
    IF NEW.chosen_version_id IS DISTINCT FROM OLD.chosen_version_id THEN
      RAISE EXCEPTION 'the picked design of a suggestion is immutable'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_pick_a_design';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.issue_number IS NOT NULL
    AND EXISTS (SELECT FROM design_pages WHERE suggestion_id = NEW.id)
    AND NOT EXISTS (
      SELECT FROM design_versions WHERE id = NEW.chosen_version_id AND accessible
    ) THEN
    RAISE EXCEPTION 'a design is picked only once it passes its accessibility checks'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'suggestions_pick_a_design';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER suggestions_pick_a_design BEFORE UPDATE ON suggestions
  FOR EACH ROW EXECUTE FUNCTION suggestions_pick_a_design();
