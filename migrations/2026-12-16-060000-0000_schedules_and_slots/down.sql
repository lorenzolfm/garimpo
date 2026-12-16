DROP INDEX slots_status_starts_idx;
DROP INDEX slots_one_active_per_capacity_unit;
DROP INDEX slots_active_unit_window_idx;
DROP INDEX slots_project_window_idx;
DROP INDEX slots_window_idx;

DROP TRIGGER slots_run_matches_project ON slots;
DROP FUNCTION slots_run_matches_project();

DROP TRIGGER slots_no_truncate ON slots;
DROP TRIGGER slots_delete_only_scheduled_from_schedule ON slots;
DROP FUNCTION slots_delete_only_scheduled_from_schedule();

DROP TRIGGER slots_state_transition ON slots;
DROP FUNCTION slots_state_transition();

DROP TRIGGER slots_no_overlap ON slots;
DROP FUNCTION slots_no_overlap();

DROP TABLE slots;

DROP INDEX schedules_enabled_idx;
DROP INDEX schedules_project_id_idx;

DROP TRIGGER schedules_immutable_identity ON schedules;
DROP FUNCTION schedules_immutable_identity();

DROP TRIGGER schedules_validate_time_zone ON schedules;
DROP FUNCTION schedules_validate_time_zone();

DROP TABLE schedules;

DROP FUNCTION schedule_starts_for_dates(DATE[], minute_of_day, iana_time_zone);
DROP FUNCTION local_date_in_time_zone(TIMESTAMPTZ, iana_time_zone);
DROP FUNCTION is_valid_iana_time_zone(TEXT);

ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ '^/garimpo\.admin\.v1\.AdminService/[A-Z][A-Za-z0-9]{0,63}$'
  );

DROP DOMAIN schedule_duration_seconds;
DROP DOMAIN minute_of_day;
DROP DOMAIN days_of_week_mask;
DROP DOMAIN iana_time_zone;
DROP DOMAIN capacity_unit_id;
DROP TYPE slot_status;
DROP TYPE batch_kind;
