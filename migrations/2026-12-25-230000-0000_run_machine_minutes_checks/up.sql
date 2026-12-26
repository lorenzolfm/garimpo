CREATE TABLE run_machine_minutes_checks (
  run_id BIGINT PRIMARY KEY REFERENCES runs (id) ON DELETE CASCADE,
  github_check_run_id positive_bigint NOT NULL UNIQUE
);
