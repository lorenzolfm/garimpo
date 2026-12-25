DROP TABLE ci_schedule_firings;

ALTER TABLE runs
  DROP CONSTRAINT runs_ci_schedule_bounded,
  DROP CONSTRAINT runs_ci_schedule,
  DROP COLUMN ci_schedule_cron,
  DROP COLUMN ci_schedule_name;

ALTER TABLE ci_schedules DROP COLUMN firings_unknown_before;

DROP TYPE ci_schedule_skip_reason;
