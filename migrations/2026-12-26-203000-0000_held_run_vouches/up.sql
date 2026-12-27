ALTER TABLE runs
  ADD COLUMN vouched_by_person tautology,
  ADD CONSTRAINT runs_vouched_only_when_released CHECK (
    vouched_by_person IS NULL OR released_at IS NOT NULL
  );
