ALTER TYPE analysis_rejection ADD VALUE 'lacks_template_evidence';

CREATE TYPE page_measure AS ENUM (
  'ttfb_ms',
  'fcp_ms',
  'lcp_ms',
  'cls',
  'load_ms',
  'blocking_ms',
  'requests',
  'transfer_kb',
  'script_kb',
  'style_kb',
  'image_kb',
  'font_kb',
  'dom_elements'
);

CREATE DOMAIN loop_template AS TEXT
  CONSTRAINT loop_template_format CHECK (VALUE ~ '^[a-z][a-z0-9-]{0,39}$');

ALTER TABLE loops
  ADD COLUMN template loop_template,
  ADD COLUMN tour_json JSONB,
  ADD CONSTRAINT loops_tour_bounded CHECK (
    jsonb_typeof(tour_json) = 'array'
    AND jsonb_array_length(tour_json) <= 8
    AND octet_length(tour_json::TEXT) <= 32768
  ),
  DROP CONSTRAINT loops_read_evidence,
  ADD CONSTRAINT loops_read_evidence CHECK (
    reads_runs OR reads_tests OR reads_signals OR page_url IS NOT NULL
    OR tour_json <> '[]'
  ),
  ADD CONSTRAINT loops_tour_or_redesign CHECK (
    page_url IS NULL OR tour_json = '[]'
  );

ALTER TABLE loops
  ALTER COLUMN tour_json TYPE JSONB USING '[]'::JSONB,
  ALTER COLUMN tour_json SET NOT NULL;

ALTER TABLE analyses
  ADD COLUMN tour_json JSONB,
  ADD CONSTRAINT analyses_tour_bounded CHECK (
    jsonb_typeof(tour_json) = 'array'
    AND jsonb_array_length(tour_json) <= 8
    AND octet_length(tour_json::TEXT) <= 32768
  ),
  ADD CONSTRAINT analyses_tour_by_kind CHECK (
    tour_json = '[]' OR (kind::TEXT = 'suggest' AND page_url IS NULL)
  );

ALTER TABLE analyses
  ALTER COLUMN tour_json TYPE JSONB USING '[]'::JSONB,
  ALTER COLUMN tour_json SET NOT NULL;

CREATE OR REPLACE FUNCTION analyses_design_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.page_url, NEW.revises_version_id, NEW.tour_json)
    IS DISTINCT FROM (OLD.page_url, OLD.revises_version_id, OLD.tour_json) THEN
    RAISE EXCEPTION 'what an analysis designs is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_design_immutable';
  END IF;
  RETURN NEW;
END
$$;

ALTER TABLE suggestions
  ADD COLUMN comparison_json JSONB,
  ADD CONSTRAINT suggestions_comparison_bounded CHECK (
    jsonb_typeof(comparison_json) = 'array'
    AND octet_length(comparison_json::TEXT) <= 65536
  );

ALTER TABLE suggestions
  ALTER COLUMN comparison_json TYPE JSONB USING '[]'::JSONB,
  ALTER COLUMN comparison_json SET NOT NULL;

ALTER TABLE suggestion_signals
  ADD COLUMN points_json JSONB,
  ADD CONSTRAINT suggestion_signals_points_bounded CHECK (
    jsonb_typeof(points_json) = 'array'
    AND octet_length(points_json::TEXT) <= 32768
  );

ALTER TABLE suggestion_signals
  ALTER COLUMN points_json TYPE JSONB USING '[]'::JSONB,
  ALTER COLUMN points_json SET NOT NULL;

CREATE TABLE tour_screens (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT tour_screens_public_id_unique UNIQUE,
  analysis_id BIGINT NOT NULL REFERENCES analyses (id) ON DELETE RESTRICT,
  page non_negative_smallint NOT NULL,
  viewport design_viewport NOT NULL,
  width positive_smallint NOT NULL,
  height positive_smallint NOT NULL,
  image webp_image NOT NULL,
  captured_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT tour_screens_one_per_viewport UNIQUE (analysis_id, page, viewport),
  CONSTRAINT tour_screens_page_bounded CHECK (page < 8),
  CONSTRAINT tour_screens_captured_at_finite CHECK (isfinite(captured_at))
);

CREATE TABLE suggestion_pages (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  suggestion_id BIGINT NOT NULL REFERENCES suggestions (id) ON DELETE CASCADE,
  position non_negative_smallint NOT NULL,
  screen_id BIGINT NOT NULL REFERENCES tour_screens (id) ON DELETE RESTRICT,
  url context_url NOT NULL,
  label loop_name NOT NULL,
  is_competitor BOOLEAN NOT NULL,
  note analyst_prose NOT NULL,
  finding_json JSONB,
  measure page_measure,
  cited_value DOUBLE PRECISION,
  observed_value DOUBLE PRECISION,
  CONSTRAINT suggestion_pages_position_unique UNIQUE (suggestion_id, position),
  CONSTRAINT suggestion_pages_position_bounded CHECK (position < 8),
  CONSTRAINT suggestion_pages_measure_whole CHECK (
    num_nulls(measure, cited_value, observed_value) IN (0, 3)
  ),
  CONSTRAINT suggestion_pages_values_finite CHECK (
    cited_value NOT IN ('NaN', 'Infinity', '-Infinity')
    AND observed_value NOT IN ('NaN', 'Infinity', '-Infinity')
  ),
  CONSTRAINT suggestion_pages_finding_bounded CHECK (
    finding_json IS NULL
    OR (jsonb_typeof(finding_json) = 'object' AND octet_length(finding_json::TEXT) <= 8192)
  )
);

CREATE INDEX suggestion_pages_by_screen ON suggestion_pages (screen_id);
