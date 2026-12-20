DROP INDEX ci_schedules_project_id_idx;

DROP TRIGGER ci_schedules_immutable_identity ON ci_schedules;
DROP FUNCTION ci_schedules_immutable_identity();

DROP TRIGGER ci_schedules_validate_time_zone ON ci_schedules;
DROP FUNCTION ci_schedules_validate_time_zone();

DROP TABLE ci_schedules;

DROP FUNCTION local_timestamp_in_time_zone(TIMESTAMPTZ, iana_time_zone);
