ALTER TABLE runs
  ADD COLUMN inputs_json jsonb NOT NULL DEFAULT '{}'::jsonb
  CONSTRAINT runs_inputs_json_object CHECK (
    jsonb_typeof(inputs_json) = 'object'
    AND (trigger_event = 'manual' OR inputs_json = '{}'::jsonb)
  );
