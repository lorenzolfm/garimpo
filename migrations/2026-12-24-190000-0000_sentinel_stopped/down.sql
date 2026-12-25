CREATE OR REPLACE FUNCTION sentinel_findings_active_since() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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

ALTER TABLE sentinel_findings
  DROP CONSTRAINT sentinel_findings_came_back_at_bounded,
  DROP CONSTRAINT sentinel_findings_stopped_was_missed,
  DROP COLUMN came_back_at,
  DROP COLUMN stopped;
