ALTER TABLE runs
  ADD COLUMN vouched_by_person tautology,
  ADD CONSTRAINT runs_vouched_only_when_released CHECK (
    vouched_by_person IS NULL OR released_at IS NOT NULL
  );

CREATE FUNCTION runs_check_vouch() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'only releasing a held run can change its vouch'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_check_vouch';
END
$$;

CREATE TRIGGER runs_check_vouch BEFORE UPDATE OF vouched_by_person ON runs
  FOR EACH ROW WHEN (
    OLD.vouched_by_person IS DISTINCT FROM NEW.vouched_by_person
    AND NOT (OLD.state = 'held' AND NEW.state = 'pending')
  ) EXECUTE FUNCTION runs_check_vouch();
