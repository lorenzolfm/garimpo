ALTER TABLE runs
  DROP CONSTRAINT runs_vouched_only_when_released,
  DROP COLUMN vouched_by_person;
