CREATE TYPE inbox_grade AS ENUM ('low', 'medium', 'high', 'critical');

CREATE TABLE inbox_regrades (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  finding_fingerprint sentinel_fingerprint
    REFERENCES sentinel_findings (fingerprint) ON DELETE CASCADE,
  insight_id BIGINT REFERENCES insights (id) ON DELETE CASCADE,
  suggestion_id BIGINT REFERENCES suggestions (id) ON DELETE CASCADE,
  ruled inbox_grade NOT NULL,
  chosen inbox_grade,
  chosen_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT inbox_regrades_one_item CHECK (
    num_nonnulls(finding_fingerprint, insight_id, suggestion_id) = 1
  ),
  CONSTRAINT inbox_regrades_chosen_at_finite CHECK (isfinite(chosen_at))
);

CREATE INDEX inbox_regrades_by_finding
  ON inbox_regrades (finding_fingerprint, id DESC) WHERE finding_fingerprint IS NOT NULL;

CREATE INDEX inbox_regrades_by_insight
  ON inbox_regrades (insight_id, id DESC) WHERE insight_id IS NOT NULL;

CREATE INDEX inbox_regrades_by_suggestion
  ON inbox_regrades (suggestion_id, id DESC) WHERE suggestion_id IS NOT NULL;

ALTER TABLE sentinel_findings ADD COLUMN active_since TIMESTAMPTZ;

UPDATE sentinel_findings SET active_since = first_seen;

CREATE FUNCTION sentinel_findings_active_since() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    NEW.active_since = NEW.first_seen;
  ELSIF NEW.last_seen > OLD.last_seen
    AND (
      OLD.absent_sweeps >= 3
      OR NEW.last_seen - OLD.last_seen > CASE
        WHEN OLD.state IN ('held', 'open', 'quiet') THEN INTERVAL '24 hours'
        ELSE INTERVAL '3 hours'
      END
    )
  THEN
    NEW.active_since = NEW.last_seen;
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER sentinel_findings_active_since
  BEFORE INSERT OR UPDATE OF last_seen ON sentinel_findings
  FOR EACH ROW EXECUTE FUNCTION sentinel_findings_active_since();

ALTER TABLE sentinel_findings
  ALTER COLUMN active_since SET NOT NULL,
  ADD CONSTRAINT sentinel_findings_active_since_finite CHECK (isfinite(active_since));
