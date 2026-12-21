ALTER TABLE runs
  ADD COLUMN inputs_json JSONB,
  ADD CONSTRAINT runs_inputs_json_object CHECK (
    inputs_json IS NULL
    OR (
      trigger_event = 'manual'
      AND jsonb_typeof(inputs_json) = 'object'
      AND inputs_json <> '{}'::jsonb
    )
  );
