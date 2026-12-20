CREATE FUNCTION local_timestamp_in_time_zone(
  at TIMESTAMPTZ,
  time_zone iana_time_zone
) RETURNS TIMESTAMP WITHOUT TIME ZONE LANGUAGE sql STABLE AS $$
  SELECT at AT TIME ZONE time_zone::text
$$;

CREATE TABLE ci_schedules (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  name non_empty_text,
  cron_expression non_empty_text NOT NULL,
  ref_name git_ref_name NOT NULL,
  time_zone iana_time_zone NOT NULL,
  last_fired_minute TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT ci_schedules_unique_spec
    UNIQUE (project_id, cron_expression, ref_name, time_zone),
  CONSTRAINT ci_schedules_name_bounded CHECK (
    name IS NULL OR octet_length(name::text) <= 64
  ),
  CONSTRAINT ci_schedules_cron_bounded CHECK (
    octet_length(cron_expression::text) <= 128
  ),
  CONSTRAINT ci_schedules_ref_name_is_branch CHECK (
    ref_name::text LIKE 'refs/heads/_%'
  ),
  CONSTRAINT ci_schedules_last_fired_minute_truncated CHECK (
    last_fired_minute IS NULL
    OR (
      isfinite(last_fired_minute)
      AND EXTRACT(SECOND FROM last_fired_minute AT TIME ZONE 'UTC') = 0
    )
  ),
  CONSTRAINT ci_schedules_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
  )
);

CREATE FUNCTION ci_schedules_validate_time_zone() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NOT is_valid_iana_time_zone(NEW.time_zone::text) THEN
    RAISE EXCEPTION 'unknown IANA time zone: %', NEW.time_zone
      USING ERRCODE = 'check_violation', CONSTRAINT = 'ci_schedules_valid_time_zone';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER ci_schedules_validate_time_zone
  BEFORE INSERT OR UPDATE OF time_zone ON ci_schedules
  FOR EACH ROW EXECUTE FUNCTION ci_schedules_validate_time_zone();

CREATE FUNCTION ci_schedules_immutable_identity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.project_id <> OLD.project_id
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a CI schedule identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'ci_schedules_immutable_identity';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a CI schedule updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'ci_schedules_immutable_identity';
  END IF;
  IF OLD.last_fired_minute IS NOT NULL
     AND (NEW.last_fired_minute IS NULL OR NEW.last_fired_minute < OLD.last_fired_minute) THEN
    RAISE EXCEPTION 'a CI schedule last_fired_minute never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'ci_schedules_immutable_identity';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER ci_schedules_immutable_identity
  BEFORE UPDATE ON ci_schedules
  FOR EACH ROW EXECUTE FUNCTION ci_schedules_immutable_identity();

CREATE INDEX ci_schedules_project_id_idx ON ci_schedules (project_id, id);
