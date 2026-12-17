DROP INDEX slots_schedule_shard_recent_idx;

DROP FUNCTION recent_schedule_shards(BIGINT, mutation_shard_count);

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
  IF OLD.status IN ('completed', 'cancelled', 'missed') THEN
    RAISE EXCEPTION 'a terminal slot cannot be updated'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_state_transition';
  END IF;
  IF OLD.status = 'active' THEN
    IF NEW.starts_at <> OLD.starts_at
       OR NEW.ends_at <> OLD.ends_at
       OR NEW.capacity_unit <> OLD.capacity_unit
       OR NEW.kind <> OLD.kind THEN
      RAISE EXCEPTION 'an active slot cannot change its window, unit, or kind'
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
         OR NEW.run_id IS NOT NULL THEN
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

ALTER TABLE slots
  DROP CONSTRAINT slots_shard_consistent,
  DROP COLUMN shard_count,
  DROP COLUMN shard_index;

ALTER TABLE schedules
  DROP CONSTRAINT schedules_mutation_sharding,
  DROP COLUMN next_shard,
  DROP COLUMN shard_count;

DROP DOMAIN mutation_shard_index;
DROP DOMAIN mutation_shard_count;
