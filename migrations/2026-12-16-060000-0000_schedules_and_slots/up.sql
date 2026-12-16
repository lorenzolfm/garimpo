CREATE TYPE batch_kind AS ENUM ('fuzz', 'mutation');

CREATE TYPE slot_status AS ENUM (
  'scheduled',
  'active',
  'completed',
  'cancelled',
  'missed'
);

CREATE DOMAIN capacity_unit_id AS TEXT
  CONSTRAINT capacity_unit_id_valid CHECK (
    VALUE ~ '^[a-z0-9]([a-z0-9_-]{0,62}[a-z0-9])?$'
  );

CREATE DOMAIN iana_time_zone AS TEXT
  CONSTRAINT iana_time_zone_valid CHECK (
    octet_length(VALUE) BETWEEN 1 AND 64
    AND VALUE ~ '^[A-Za-z0-9_+.-]+(/[A-Za-z0-9_+.-]+)*$'
    AND VALUE !~ '(^|/)\.\.?(/|$)'
  );

CREATE DOMAIN days_of_week_mask AS SMALLINT
  CONSTRAINT days_of_week_mask_range CHECK (VALUE BETWEEN 1 AND 127);

CREATE DOMAIN minute_of_day AS SMALLINT
  CONSTRAINT minute_of_day_range CHECK (VALUE BETWEEN 0 AND 1439);

CREATE DOMAIN schedule_duration_seconds AS INTEGER
  CONSTRAINT schedule_duration_seconds_range CHECK (VALUE BETWEEN 1 AND 86400);

ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ '^/garimpo\.(admin\.v1\.AdminService|v1\.SchedulesService)/[A-Z][A-Za-z0-9]{0,63}$'
  );

CREATE FUNCTION is_valid_iana_time_zone(tz TEXT) RETURNS BOOLEAN LANGUAGE sql STABLE AS $$
  SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = tz)
$$;

CREATE FUNCTION local_date_in_time_zone(
  at TIMESTAMPTZ,
  time_zone iana_time_zone
) RETURNS DATE LANGUAGE sql STABLE AS $$
  SELECT (at AT TIME ZONE time_zone::text)::date
$$;

CREATE FUNCTION schedule_starts_for_dates(
  dates DATE[],
  start_minute minute_of_day,
  time_zone iana_time_zone
) RETURNS TIMESTAMPTZ[] LANGUAGE sql STABLE AS $$
  SELECT COALESCE(
    array_agg(
      make_timestamptz(
        EXTRACT(YEAR FROM d)::int,
        EXTRACT(MONTH FROM d)::int,
        EXTRACT(DAY FROM d)::int,
        (start_minute / 60)::int,
        (start_minute % 60)::int,
        0.0,
        time_zone::text
      )
      ORDER BY ord
    ),
    ARRAY[]::timestamptz[]
  )
  FROM unnest(dates) WITH ORDINALITY AS t(d, ord)
$$;

CREATE TABLE schedules (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind batch_kind NOT NULL,
  capacity_unit capacity_unit_id NOT NULL,
  days_of_week days_of_week_mask NOT NULL,
  start_minute_of_day minute_of_day NOT NULL,
  time_zone iana_time_zone NOT NULL,
  duration_seconds schedule_duration_seconds NOT NULL,
  enabled BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT schedules_id_project_unique UNIQUE (id, project_id),
  CONSTRAINT schedules_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
  )
);

CREATE FUNCTION schedules_validate_time_zone() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NOT is_valid_iana_time_zone(NEW.time_zone::text) THEN
    RAISE EXCEPTION 'unknown IANA time zone: %', NEW.time_zone
      USING ERRCODE = 'check_violation', CONSTRAINT = 'schedules_valid_time_zone';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER schedules_validate_time_zone
  BEFORE INSERT OR UPDATE OF time_zone ON schedules
  FOR EACH ROW EXECUTE FUNCTION schedules_validate_time_zone();

CREATE FUNCTION schedules_immutable_identity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.project_id <> OLD.project_id
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a schedule identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'schedules_immutable_identity';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a schedule updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'schedules_immutable_identity';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER schedules_immutable_identity
  BEFORE UPDATE ON schedules
  FOR EACH ROW EXECUTE FUNCTION schedules_immutable_identity();

CREATE INDEX schedules_project_id_idx ON schedules (project_id, id);

CREATE INDEX schedules_enabled_idx ON schedules (id) WHERE enabled;

CREATE TABLE slots (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL UNIQUE,
  schedule_id BIGINT,
  schedule_date DATE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  kind batch_kind NOT NULL,
  capacity_unit capacity_unit_id NOT NULL,
  starts_at TIMESTAMPTZ NOT NULL,
  ends_at TIMESTAMPTZ NOT NULL,
  status slot_status NOT NULL,
  run_id BIGINT UNIQUE REFERENCES runs (id) ON DELETE RESTRICT,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT slots_schedule_same_project
    FOREIGN KEY (schedule_id, project_id) REFERENCES schedules (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT slots_schedule_date_matches_schedule CHECK (
    (schedule_id IS NULL) = (schedule_date IS NULL)
  ),
  CONSTRAINT slots_one_per_schedule_date UNIQUE (schedule_id, schedule_date),
  CONSTRAINT slots_window_positive CHECK (ends_at > starts_at),
  CONSTRAINT slots_window_bounded CHECK (ends_at <= starts_at + INTERVAL '30 days'),
  CONSTRAINT slots_state CHECK (
    CASE status
      WHEN 'scheduled' THEN run_id IS NULL
      WHEN 'active' THEN run_id IS NOT NULL
      WHEN 'completed' THEN run_id IS NOT NULL
      WHEN 'cancelled' THEN TRUE
      WHEN 'missed' THEN run_id IS NULL
      ELSE FALSE
    END
  ),
  CONSTRAINT slots_timestamps_ordered CHECK (
    isfinite(starts_at)
    AND isfinite(ends_at)
    AND isfinite(created_at)
    AND isfinite(updated_at)
    AND (schedule_date IS NULL OR isfinite(schedule_date))
    AND updated_at >= created_at
  )
);

CREATE FUNCTION slots_no_overlap() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.status IN ('cancelled', 'missed') THEN
    RETURN NULL;
  END IF;
  PERFORM pg_advisory_xact_lock(hashtextextended(NEW.capacity_unit::text, 254));
  IF EXISTS (
    SELECT 1
      FROM slots
     WHERE capacity_unit = NEW.capacity_unit
       AND status NOT IN ('cancelled', 'missed')
       AND id IS DISTINCT FROM NEW.id
       AND starts_at < NEW.ends_at
       AND ends_at > NEW.starts_at
  ) THEN
    RAISE EXCEPTION 'overlapping slot on capacity unit %', NEW.capacity_unit
      USING ERRCODE = 'exclusion_violation', CONSTRAINT = 'slots_no_overlap';
  END IF;
  RETURN NULL;
END
$$;

CREATE TRIGGER slots_no_overlap
  AFTER INSERT OR UPDATE OF capacity_unit, starts_at, ends_at, status ON slots
  FOR EACH ROW EXECUTE FUNCTION slots_no_overlap();

CREATE FUNCTION slots_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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

CREATE TRIGGER slots_state_transition
  BEFORE UPDATE ON slots
  FOR EACH ROW EXECUTE FUNCTION slots_state_transition();

CREATE FUNCTION slots_delete_only_scheduled_from_schedule() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'TRUNCATE' THEN
    RAISE EXCEPTION 'slots cannot be truncated'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_delete_only_scheduled_from_schedule';
  END IF;
  IF OLD.status <> 'scheduled' OR OLD.schedule_id IS NULL THEN
    RAISE EXCEPTION 'only untouched scheduled occurrences from a schedule can be deleted'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_delete_only_scheduled_from_schedule';
  END IF;
  RETURN OLD;
END
$$;

CREATE TRIGGER slots_delete_only_scheduled_from_schedule
  BEFORE DELETE ON slots
  FOR EACH ROW EXECUTE FUNCTION slots_delete_only_scheduled_from_schedule();

CREATE TRIGGER slots_no_truncate
  BEFORE TRUNCATE ON slots
  FOR EACH STATEMENT EXECUTE FUNCTION slots_delete_only_scheduled_from_schedule();

CREATE FUNCTION slots_run_matches_project() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  run_project_id BIGINT;
BEGIN
  IF NEW.run_id IS NULL THEN
    RETURN NULL;
  END IF;
  SELECT project_id INTO run_project_id FROM runs WHERE id = NEW.run_id FOR KEY SHARE;
  IF run_project_id <> NEW.project_id THEN
    RAISE EXCEPTION 'a slot run must belong to the same project'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'slots_run_matches_project';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER slots_run_matches_project
  AFTER INSERT OR UPDATE OF run_id, project_id ON slots
  DEFERRABLE INITIALLY IMMEDIATE
  FOR EACH ROW EXECUTE FUNCTION slots_run_matches_project();

CREATE INDEX slots_window_idx ON slots (starts_at, ends_at, capacity_unit, id);

CREATE INDEX slots_project_window_idx ON slots (project_id, starts_at, ends_at, id);

CREATE INDEX slots_active_unit_window_idx
  ON slots (capacity_unit, starts_at, ends_at)
  WHERE status NOT IN ('cancelled', 'missed');

CREATE UNIQUE INDEX slots_one_active_per_capacity_unit
  ON slots (capacity_unit)
  WHERE status = 'active';

CREATE INDEX slots_status_starts_idx ON slots (status, starts_at, id)
  WHERE status IN ('scheduled', 'active');
