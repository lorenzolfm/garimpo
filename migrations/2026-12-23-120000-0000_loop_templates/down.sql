DROP TABLE suggestion_pages;
DROP TABLE tour_screens;

ALTER TABLE suggestion_signals DROP COLUMN points_json;
ALTER TABLE suggestions DROP COLUMN comparison_json;

CREATE OR REPLACE FUNCTION analyses_design_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.page_url, NEW.revises_version_id)
    IS DISTINCT FROM (OLD.page_url, OLD.revises_version_id) THEN
    RAISE EXCEPTION 'what an analysis designs is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'analyses_design_immutable';
  END IF;
  RETURN NEW;
END
$$;

ALTER TABLE analyses DROP COLUMN tour_json;

ALTER TABLE loops
  DROP CONSTRAINT loops_tour_or_redesign,
  DROP CONSTRAINT loops_read_evidence,
  DROP COLUMN tour_json,
  DROP COLUMN template,
  ADD CONSTRAINT loops_read_evidence CHECK (
    reads_runs OR reads_tests OR reads_signals OR page_url IS NOT NULL
  );

DROP DOMAIN loop_template;
DROP TYPE page_measure;

ALTER TYPE analysis_rejection RENAME TO analysis_rejection_with_template_evidence;
CREATE TYPE analysis_rejection AS ENUM (
  'invalid',
  'cites_nothing',
  'unknown_result',
  'value_not_reproduced',
  'duplicate',
  'out_of_scope',
  'no_data',
  'always_firing',
  'too_many'
);
ALTER TABLE analysis_rejections
  ALTER COLUMN reason TYPE analysis_rejection USING reason::TEXT::analysis_rejection;
DROP TYPE analysis_rejection_with_template_evidence;
