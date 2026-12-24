CREATE TYPE archive_reason AS ENUM ('not_worth_it', 'expected', 'wrong');

CREATE TYPE inbox_deed AS ENUM ('start', 'archive', 'heart', 'unheart', 'snooze');

CREATE TABLE inbox_deeds (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  finding_fingerprint sentinel_fingerprint
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  insight_id BIGINT REFERENCES insights (id) ON DELETE CASCADE,
  suggestion_id BIGINT REFERENCES suggestions (id) ON DELETE CASCADE,
  deed inbox_deed NOT NULL,
  archive_reason archive_reason,
  note non_empty_text,
  admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT,
  at TIMESTAMPTZ NOT NULL,
  CONSTRAINT inbox_deeds_one_item CHECK (
    num_nonnulls(finding_fingerprint, insight_id, suggestion_id) = 1
  ),
  CONSTRAINT inbox_deeds_reason_of_archive CHECK (
    (deed = 'archive') = (archive_reason IS NOT NULL)
  ),
  CONSTRAINT inbox_deeds_note_length CHECK (octet_length(note) <= 4096),
  CONSTRAINT inbox_deeds_at_finite CHECK (isfinite(at))
);

CREATE INDEX inbox_deeds_by_finding
  ON inbox_deeds (finding_fingerprint, id DESC) WHERE finding_fingerprint IS NOT NULL;

CREATE INDEX inbox_deeds_by_insight
  ON inbox_deeds (insight_id, id DESC) WHERE insight_id IS NOT NULL;

CREATE INDEX inbox_deeds_by_suggestion
  ON inbox_deeds (suggestion_id, id DESC) WHERE suggestion_id IS NOT NULL;

CREATE INDEX inbox_deeds_by_admin
  ON inbox_deeds (admin_user_id) WHERE admin_user_id IS NOT NULL;

ALTER TABLE inbox_regrades
  ADD COLUMN admin_user_id INTEGER REFERENCES admin_users (id) ON DELETE RESTRICT;

CREATE INDEX inbox_regrades_by_admin
  ON inbox_regrades (admin_user_id) WHERE admin_user_id IS NOT NULL;

CREATE TABLE sentinel_explanations (
  fingerprint sentinel_fingerprint PRIMARY KEY
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  explanation_json JSONB NOT NULL,
  explained_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT sentinel_explanations_object CHECK (jsonb_typeof(explanation_json) = 'object'),
  CONSTRAINT sentinel_explanations_length CHECK (octet_length(explanation_json::text) <= 262144),
  CONSTRAINT sentinel_explanations_at_finite CHECK (isfinite(explained_at))
);

ALTER TABLE analyses
  ADD COLUMN solutions_json JSONB,
  ADD CONSTRAINT analyses_solutions_of_a_finding CHECK (
    solutions_json IS NULL
    OR (
      jsonb_typeof(solutions_json) = 'array'
      AND jsonb_array_length(solutions_json) BETWEEN 1 AND 3
      AND octet_length(solutions_json::text) <= 262144
      AND finding_fingerprint IS NOT NULL
      AND summary IS NOT NULL
      AND fix_title IS NULL
    )
  );

ALTER TABLE suggestion_options
  ADD COLUMN impact_level suggestion_level,
  ADD COLUMN scope_level suggestion_level;

CREATE TABLE issue_pull_requests (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  issue_number positive_integer NOT NULL,
  number positive_integer NOT NULL,
  state pull_request_state NOT NULL,
  first_seen_at TIMESTAMPTZ NOT NULL,
  changed_at TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (project_id, issue_number, number),
  CONSTRAINT issue_pull_requests_changed_after_seen CHECK (changed_at >= first_seen_at),
  CONSTRAINT issue_pull_requests_times_finite CHECK (
    isfinite(first_seen_at) AND isfinite(changed_at)
  )
);
