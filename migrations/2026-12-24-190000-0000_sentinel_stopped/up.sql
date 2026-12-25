ALTER TABLE sentinel_findings
  ADD COLUMN stopped BOOLEAN,
  ADD COLUMN came_back_at TIMESTAMPTZ[];

UPDATE sentinel_findings SET stopped = FALSE, came_back_at = '{}';

UPDATE sentinel_findings
SET stopped = TRUE, absent_sweeps = GREATEST(absent_sweeps, 3)
WHERE state = 'closed_completed' AND last_seen < NOW() - INTERVAL '3 hours';

CREATE OR REPLACE FUNCTION sentinel_findings_active_since() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    NEW.active_since = NEW.first_seen;
    NEW.stopped = FALSE;
    NEW.came_back_at = '{}';
    RETURN NEW;
  END IF;
  IF NEW.last_seen > OLD.last_seen
    AND (
      (OLD.stopped AND NEW.absent_sweeps = 0)
      OR OLD.absent_sweeps >= 3
      OR NEW.last_seen - OLD.last_seen > CASE
        WHEN OLD.state IN ('held', 'open', 'quiet', 'closed_completed') THEN INTERVAL '24 hours'
        ELSE INTERVAL '3 hours'
      END
    )
  THEN
    NEW.active_since = NEW.last_seen;
  END IF;
  IF NEW.last_seen > OLD.last_seen AND OLD.stopped AND NEW.absent_sweeps = 0 THEN
    NEW.came_back_at = ARRAY(
      SELECT earlier.at
      FROM unnest(OLD.came_back_at) AS earlier (at)
      WHERE earlier.at > NEW.last_seen - INTERVAL '7 days'
      ORDER BY earlier.at
    ) || NEW.last_seen;
  END IF;
  IF NEW.absent_sweeps = 0 THEN
    NEW.stopped = FALSE;
  END IF;
  RETURN NEW;
END
$$;

ALTER TABLE sentinel_findings
  ALTER COLUMN stopped SET NOT NULL,
  ALTER COLUMN came_back_at SET NOT NULL,
  ADD CONSTRAINT sentinel_findings_stopped_was_missed CHECK (NOT stopped OR absent_sweeps > 0),
  ADD CONSTRAINT sentinel_findings_came_back_at_bounded CHECK (
    cardinality(came_back_at) <= 200 AND array_position(came_back_at, NULL) IS NULL
  );
