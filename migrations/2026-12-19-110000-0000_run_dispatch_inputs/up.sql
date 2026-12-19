ALTER TABLE runs
  ADD COLUMN inputs_json JSONB,
  ADD CONSTRAINT runs_inputs_json_object CHECK (
    inputs_json IS NULL
    OR (
      jsonb_typeof(inputs_json) = 'object'
      AND (trigger_event = 'manual' OR inputs_json = '{}'::jsonb)
    )
  );
