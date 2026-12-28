DROP TRIGGER runs_check_vouch ON runs;
DROP FUNCTION runs_check_vouch();

ALTER TABLE runs
  DROP CONSTRAINT runs_vouched_only_when_released,
  DROP COLUMN vouched_by_person;
