ALTER TYPE sentinel_probe_kind ADD VALUE 'flaky';
ALTER TYPE sentinel_probe_kind ADD VALUE 'digest';

ALTER TABLE sentinel_findings
  DROP CONSTRAINT sentinel_test_evidence,
  ADD CONSTRAINT sentinel_test_evidence CHECK (
    CASE WHEN kind::text IN ('crash', 'mutants', 'failures', 'flaky') THEN
      (evidence_json ->> 'kind' = 'test'
       AND evidence_json #>> '{signal,type}' = kind::text
       AND jsonb_typeof(evidence_json #> '{repo,owner}') = 'string'
       AND jsonb_typeof(evidence_json #> '{repo,name}') = 'string'
       AND (issue_repo IS NULL OR lower(issue_repo) = lower(
         (evidence_json #>> '{repo,owner}') || '/' || (evidence_json #>> '{repo,name}')
       ))) IS TRUE
    ELSE evidence_json ->> 'kind' IS DISTINCT FROM 'test'
    END
  ),
  ADD CONSTRAINT sentinel_digest_evidence CHECK (
    (kind::text = 'digest') = ((evidence_json ->> 'kind') IS NOT DISTINCT FROM 'digest')
  );

CREATE TYPE sentinel_outcome AS ENUM ('completed', 'not_planned');

CREATE TABLE sentinel_outcomes (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  fingerprint sentinel_fingerprint NOT NULL
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  outcome sentinel_outcome NOT NULL,
  happened_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT sentinel_outcomes_happened_at_finite CHECK (isfinite(happened_at))
);

CREATE INDEX sentinel_outcomes_by_fingerprint
  ON sentinel_outcomes (fingerprint, happened_at DESC, id DESC);

CREATE INDEX sentinel_outcomes_by_happened
  ON sentinel_outcomes (happened_at DESC, id DESC);

CREATE FUNCTION sentinel_outcome_of(state sentinel_finding_state) RETURNS sentinel_outcome
LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE state
    WHEN 'closed_completed' THEN 'completed'::sentinel_outcome
    WHEN 'closed_not_planned' THEN 'not_planned'::sentinel_outcome
  END
$$;

INSERT INTO sentinel_outcomes (fingerprint, outcome, happened_at)
SELECT fingerprint, sentinel_outcome_of(state), LEAST(issue_updated_at, updated_at)
  FROM sentinel_findings
 WHERE sentinel_outcome_of(state) IS NOT NULL
 ORDER BY LEAST(issue_updated_at, updated_at), fingerprint;

CREATE FUNCTION sentinel_findings_outcome() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    IF OLD.state = NEW.state THEN
      RETURN NULL;
    END IF;
  END IF;
  IF sentinel_outcome_of(NEW.state) IS NOT NULL THEN
    INSERT INTO sentinel_outcomes (fingerprint, outcome, happened_at)
    VALUES (
      NEW.fingerprint,
      sentinel_outcome_of(NEW.state),
      LEAST(NEW.issue_updated_at, NEW.updated_at)
    );
  END IF;
  RETURN NULL;
END
$$;

CREATE TRIGGER sentinel_findings_outcome AFTER INSERT OR UPDATE OF state ON sentinel_findings
  FOR EACH ROW EXECUTE FUNCTION sentinel_findings_outcome();

CREATE TABLE sentinel_daily_sightings (
  fingerprint sentinel_fingerprint NOT NULL
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  day DATE NOT NULL,
  sightings positive_integer NOT NULL,
  PRIMARY KEY (fingerprint, day)
);

CREATE INDEX sentinel_daily_sightings_by_day ON sentinel_daily_sightings (day);

INSERT INTO sentinel_daily_sightings (fingerprint, day, sightings)
SELECT fingerprint, (seen_at AT TIME ZONE 'UTC')::date, count(*)::integer
  FROM sentinel_sightings
 GROUP BY 1, 2;

CREATE FUNCTION sentinel_sightings_count_day() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO sentinel_daily_sightings AS days (fingerprint, day, sightings)
  VALUES (NEW.fingerprint, (NEW.seen_at AT TIME ZONE 'UTC')::date, 1)
  ON CONFLICT (fingerprint, day) DO UPDATE SET sightings = days.sightings + 1;
  RETURN NULL;
END
$$;

CREATE TRIGGER sentinel_sightings_count_day AFTER INSERT ON sentinel_sightings
  FOR EACH ROW EXECUTE FUNCTION sentinel_sightings_count_day();

CREATE TYPE sentinel_change_status AS ENUM (
  'suggested',
  'accepted',
  'rejected',
  'reverted',
  'withdrawn'
);

CREATE TABLE sentinel_changes (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  key non_empty_text NOT NULL,
  proposal_json JSONB NOT NULL,
  status sentinel_change_status NOT NULL,
  suggested_at TIMESTAMPTZ NOT NULL,
  decided_at TIMESTAMPTZ,
  reverted_at TIMESTAMPTZ,
  CONSTRAINT sentinel_changes_proposal_object CHECK (
    jsonb_typeof(proposal_json) = 'object' AND jsonb_typeof(proposal_json -> 'change') = 'object'
  ),
  CONSTRAINT sentinel_changes_timestamps CHECK (
    isfinite(suggested_at)
    AND (decided_at IS NULL OR (isfinite(decided_at) AND decided_at >= suggested_at))
    AND (reverted_at IS NULL OR (isfinite(reverted_at) AND reverted_at >= decided_at))
  ),
  CONSTRAINT sentinel_changes_state_machine CHECK (
    CASE status
      WHEN 'suggested' THEN decided_at IS NULL AND reverted_at IS NULL
      WHEN 'accepted' THEN decided_at IS NOT NULL AND reverted_at IS NULL
      WHEN 'rejected' THEN decided_at IS NOT NULL AND reverted_at IS NULL
      WHEN 'reverted' THEN decided_at IS NOT NULL AND reverted_at IS NOT NULL
      WHEN 'withdrawn' THEN decided_at IS NOT NULL AND reverted_at IS NULL
      ELSE FALSE
    END
  )
);

CREATE UNIQUE INDEX sentinel_changes_one_suggested_per_key
  ON sentinel_changes (key) WHERE status = 'suggested';

CREATE INDEX sentinel_changes_by_status
  ON sentinel_changes (status, suggested_at DESC, id DESC);

ALTER TABLE sentinel_control
  ADD COLUMN scorecard_json JSONB,
  ADD CONSTRAINT sentinel_control_scorecard_object CHECK (
    scorecard_json IS NULL OR jsonb_typeof(scorecard_json) = 'object'
  );

CREATE TABLE job_failed_tests (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  attempt non_negative_smallint NOT NULL CHECK (attempt > 0),
  tests_json JSONB NOT NULL,
  PRIMARY KEY (job_id, attempt),
  CONSTRAINT job_failed_tests_array CHECK (jsonb_typeof(tests_json) = 'array')
);

ALTER TABLE analyses
  ADD COLUMN fix_title insight_title,
  ADD COLUMN fix_brief analyst_prose,
  ADD CONSTRAINT analyses_fix_of_a_finding CHECK (
    (fix_title IS NULL) = (fix_brief IS NULL)
    AND (fix_title IS NULL OR (finding_fingerprint IS NOT NULL AND summary IS NOT NULL))
  );
