ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/garimpo\.(admin\.v1\.AdminService|'
      || 'v1\.(SchedulesService|ObservabilityService|DataSourcesService|ProjectAnalysisService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );

DROP TABLE suggestion_events;
DROP TABLE suggestion_runs;
DROP TABLE suggestion_signals;
ALTER TABLE suggestions
  DROP CONSTRAINT suggestions_recommended_fkey,
  DROP CONSTRAINT suggestions_chosen_fkey;
DROP TABLE suggestion_options;
DROP TABLE suggestions;
DROP FUNCTION suggestions_transitions();

DROP TRIGGER analyses_loop_immutable ON analyses;
DROP FUNCTION analyses_loop_immutable();
DROP INDEX analyses_by_loop;
DROP INDEX analyses_one_open;

ALTER TABLE analyses
  DROP CONSTRAINT analyses_kind_by_trigger,
  DROP CONSTRAINT analyses_loop_by_kind,
  DROP CONSTRAINT analyses_loop_fkey,
  DROP CONSTRAINT analyses_id_loop_unique,
  DROP COLUMN cost_microusd,
  DROP COLUMN loop_id;

ALTER TYPE analysis_kind RENAME TO analysis_kind_with_suggest;
CREATE TYPE analysis_kind AS ENUM ('observe', 'investigate');
ALTER TABLE analyses
  ALTER COLUMN kind TYPE analysis_kind USING kind::TEXT::analysis_kind;
DROP TYPE analysis_kind_with_suggest;

ALTER TYPE analysis_trigger RENAME TO analysis_trigger_with_cadence;
CREATE TYPE analysis_trigger AS ENUM ('manual', 'finding', 'daily');
ALTER TABLE analyses
  ALTER COLUMN trigger TYPE analysis_trigger USING trigger::TEXT::analysis_trigger;
DROP TYPE analysis_trigger_with_cadence;

ALTER TYPE analysis_item RENAME TO analysis_item_with_suggestion;
CREATE TYPE analysis_item AS ENUM ('probe', 'insight');
ALTER TABLE analysis_rejections
  ALTER COLUMN item TYPE analysis_item USING item::TEXT::analysis_item;
DROP TYPE analysis_item_with_suggestion;

ALTER TABLE analyses
  ADD CONSTRAINT analyses_kind_by_trigger CHECK (
    CASE trigger
      WHEN 'finding' THEN kind = 'investigate' AND finding_fingerprint IS NOT NULL
      WHEN 'daily' THEN kind = 'investigate' AND finding_fingerprint IS NULL
      ELSE kind = 'investigate' OR finding_fingerprint IS NULL
    END
  );

CREATE UNIQUE INDEX analyses_one_open ON analyses (project_id, kind, finding_fingerprint)
  NULLS NOT DISTINCT
  WHERE state IN ('queued', 'leased', 'verifying');

DROP TABLE loops;
DROP TABLE project_context_items;
DROP DOMAIN github_issue_url;
DROP DOMAIN context_url;
DROP DOMAIN loop_text;
DROP DOMAIN loop_name;
DROP TYPE suggestion_outcome;
DROP TYPE suggestion_level;
DROP TYPE suggestion_state;
DROP TYPE context_kind;
DROP TYPE loop_cadence;
