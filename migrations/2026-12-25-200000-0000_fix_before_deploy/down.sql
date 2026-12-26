DELETE FROM fix_readings WHERE stage IN ('waiting', 'before_deploy');

ALTER TABLE fix_readings DROP CONSTRAINT fix_readings_before_is_round_zero;

ALTER TYPE fix_stage RENAME TO fix_stage_with_before_deploy;

CREATE TYPE fix_stage AS ENUM ('before', 'soon', 'hour', 'last', 'asked');

ALTER TABLE fix_readings
  ALTER COLUMN stage TYPE fix_stage USING stage::text::fix_stage;

DROP TYPE fix_stage_with_before_deploy;

ALTER TABLE fix_readings
  ADD CONSTRAINT fix_readings_before_is_round_zero CHECK ((stage = 'before') = (round = 0));
