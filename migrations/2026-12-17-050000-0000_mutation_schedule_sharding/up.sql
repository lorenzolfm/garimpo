CREATE DOMAIN mutation_shard_count AS SMALLINT
  CONSTRAINT mutation_shard_count_range CHECK (VALUE BETWEEN 1 AND 31);

CREATE DOMAIN mutation_shard_index AS SMALLINT
  CONSTRAINT mutation_shard_index_range CHECK (VALUE BETWEEN 0 AND 30);

ALTER TABLE schedules
  ADD COLUMN shard_count mutation_shard_count,
  ADD COLUMN next_shard mutation_shard_index;

UPDATE schedules
SET
  shard_count = 7,
  next_shard = 0
WHERE kind = 'mutation';

ALTER TABLE schedules
  ADD CONSTRAINT schedules_mutation_sharding CHECK (
    CASE kind
      WHEN 'mutation' THEN
        shard_count IS NOT NULL
        AND next_shard IS NOT NULL
        AND next_shard < shard_count
      WHEN 'fuzz' THEN
        shard_count IS NULL
        AND next_shard IS NULL
      ELSE FALSE
    END
  );

ALTER TABLE slots
  ADD COLUMN shard_index mutation_shard_index,
  ADD COLUMN shard_count mutation_shard_count;

ALTER TABLE slots
  ADD CONSTRAINT slots_shard_consistent CHECK (
    (shard_index IS NULL AND shard_count IS NULL)
    OR (
      kind = 'mutation'
      AND run_id IS NOT NULL
      AND shard_index IS NOT NULL
      AND shard_count IS NOT NULL
      AND shard_index < shard_count
    )
  );

CREATE OR REPLACE FUNCTION slots_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.schedule_id IS DISTINCT FROM OLD.schedule_id
     OR NEW.schedule_date IS DISTINCT FROM OLD.schedule_date
     OR NEW.project_id <> OLD.project_id
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a slot identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a slot updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
  END IF;
  IF OLD.run_id IS NOT NULL AND NEW.run_id IS DISTINCT FROM OLD.run_id THEN
    RAISE EXCEPTION 'a slot run_id is immutable once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
  END IF;
  IF (OLD.shard_index IS NOT NULL OR OLD.shard_count IS NOT NULL)
     AND (
       NEW.shard_index IS DISTINCT FROM OLD.shard_index
       OR NEW.shard_count IS DISTINCT FROM OLD.shard_count
     ) THEN
    RAISE EXCEPTION 'a slot shard assignment is immutable once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
  END IF;
  IF OLD.status IN ('completed', 'cancelled', 'missed') THEN
    RAISE EXCEPTION 'a terminal slot cannot be updated'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
  END IF;
  IF OLD.status = 'active' THEN
    IF NEW.starts_at <> OLD.starts_at
       OR NEW.ends_at <> OLD.ends_at
       OR NEW.capacity_unit <> OLD.capacity_unit
       OR NEW.kind <> OLD.kind
       OR NEW.shard_index IS DISTINCT FROM OLD.shard_index
       OR NEW.shard_count IS DISTINCT FROM OLD.shard_count THEN
      RAISE EXCEPTION 'an active slot cannot change its window, unit, kind, or shard'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
    END IF;
    IF NEW.status NOT IN ('completed', 'cancelled') THEN
      RAISE EXCEPTION 'invalid slot status transition from active to %', NEW.status
        USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.status = 'scheduled' THEN
    IF NEW.status = 'scheduled' THEN
      RETURN NEW;
    END IF;
    IF NEW.status = 'active' THEN
      IF NEW.capacity_unit <> OLD.capacity_unit OR NEW.kind <> OLD.kind THEN
        RAISE EXCEPTION 'starting a slot cannot change its unit or kind'
          USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
      END IF;
      RETURN NEW;
    END IF;
    IF NEW.status IN ('cancelled', 'missed') THEN
      IF NEW.starts_at <> OLD.starts_at
         OR NEW.ends_at <> OLD.ends_at
         OR NEW.capacity_unit <> OLD.capacity_unit
         OR NEW.kind <> OLD.kind
         OR NEW.run_id IS NOT NULL
         OR NEW.shard_index IS DISTINCT FROM OLD.shard_index
         OR NEW.shard_count IS DISTINCT FROM OLD.shard_count THEN
        RAISE EXCEPTION 'cancelling or missing a scheduled slot keeps its booking unchanged'
          USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
      END IF;
      RETURN NEW;
    END IF;
  END IF;
  RAISE EXCEPTION 'invalid slot status transition from % to %', OLD.status, NEW.status
    USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
END
$$;

CREATE FUNCTION recent_schedule_shards(
  target_schedule_id BIGINT,
  target_shard_count mutation_shard_count
) RETURNS SMALLINT[] LANGUAGE sql STABLE AS $$
  SELECT CASE
    WHEN target_shard_count IS NULL THEN ARRAY[]::smallint[]
    ELSE COALESCE(
      (
        SELECT array_agg(s.shard_index::smallint ORDER BY s.ord)
        FROM (
          SELECT shard_index, row_number() OVER (ORDER BY starts_at DESC, id DESC) AS ord
            FROM slots
           WHERE schedule_id = target_schedule_id
             AND shard_count = target_shard_count
             AND shard_index IS NOT NULL
             AND status IN ('active', 'completed')
           ORDER BY starts_at DESC, id DESC
           LIMIT target_shard_count::int
        ) AS s
      ),
      ARRAY[]::smallint[]
    )
  END
$$;

CREATE INDEX slots_schedule_shard_recent_idx
  ON slots (schedule_id, shard_count, starts_at DESC, id DESC)
  WHERE schedule_id IS NOT NULL
    AND shard_index IS NOT NULL
    AND status IN ('active', 'completed');
