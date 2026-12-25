CREATE TYPE ci_schedule_skip_reason AS ENUM (
  'project_disabled', 'app_not_installed', 'missing_branch_head'
);

ALTER TABLE ci_schedules ADD COLUMN firings_unknown_before TIMESTAMPTZ;

ALTER TABLE runs
  ADD COLUMN ci_schedule_name non_empty_text,
  ADD COLUMN ci_schedule_cron non_empty_text,
  ADD CONSTRAINT runs_ci_schedule CHECK (
    (ci_schedule_name IS NULL OR ci_schedule_cron IS NOT NULL)
    AND (ci_schedule_cron IS NULL OR trigger_event = 'schedule')
  ),
  ADD CONSTRAINT runs_ci_schedule_bounded CHECK (
    (ci_schedule_name IS NULL OR octet_length(ci_schedule_name::text) <= 64)
    AND (ci_schedule_cron IS NULL OR octet_length(ci_schedule_cron::text) <= 128)
  );

CREATE TABLE ci_schedule_firings (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  cron_expression non_empty_text NOT NULL,
  ref_name git_ref_name NOT NULL,
  time_zone iana_time_zone NOT NULL,
  scheduled_at TIMESTAMPTZ NOT NULL,
  run_id BIGINT UNIQUE REFERENCES runs (id) ON DELETE RESTRICT,
  skip_reason ci_schedule_skip_reason,
  CONSTRAINT ci_schedule_firings_once
    UNIQUE (project_id, cron_expression, ref_name, time_zone, scheduled_at),
  CONSTRAINT ci_schedule_firings_cron_bounded CHECK (
    octet_length(cron_expression::text) <= 128
  ),
  CONSTRAINT ci_schedule_firings_ref_name_is_branch CHECK (
    ref_name::text LIKE 'refs/heads/_%'
  ),
  CONSTRAINT ci_schedule_firings_run_or_skip CHECK (num_nonnulls(run_id, skip_reason) = 1),
  CONSTRAINT ci_schedule_firings_scheduled_at_truncated CHECK (
    isfinite(scheduled_at) AND EXTRACT(SECOND FROM scheduled_at AT TIME ZONE 'UTC') = 0
  )
);

CREATE INDEX ci_schedule_firings_by_time ON ci_schedule_firings (scheduled_at);

UPDATE ci_schedules AS s SET firings_unknown_before = now()
WHERE EXISTS (
  SELECT FROM ci_schedules o
  WHERE o.project_id = s.project_id AND o.ref_name = s.ref_name AND o.id <> s.id
);

INSERT INTO ci_schedule_firings (
  project_id, cron_expression, ref_name, time_zone, scheduled_at, run_id
)
SELECT DISTINCT ON (s.id, date_trunc('minute', r.created_at, 'UTC'))
  s.project_id, s.cron_expression, s.ref_name, s.time_zone,
  date_trunc('minute', r.created_at, 'UTC'), r.id
FROM ci_schedules s
JOIN runs r ON r.project_id = s.project_id AND r.ref_name = s.ref_name
WHERE s.firings_unknown_before IS NULL
  AND r.trigger_event = 'schedule'
  AND r.created_at >= s.created_at
  AND NOT EXISTS (SELECT FROM slots WHERE slots.run_id = r.id)
ORDER BY s.id, date_trunc('minute', r.created_at, 'UTC'), r.id;

ALTER TABLE runs DISABLE TRIGGER runs_state_transition;

UPDATE runs SET ci_schedule_name = s.name, ci_schedule_cron = s.cron_expression
FROM ci_schedule_firings f
JOIN ci_schedules s USING (project_id, cron_expression, ref_name, time_zone)
WHERE f.run_id = runs.id;

ALTER TABLE runs ENABLE TRIGGER runs_state_transition;
