ALTER TABLE projects
  ADD COLUMN managed_in_git tautology;

ALTER TABLE pairing_tokens
  ADD COLUMN machine_name ci_worker_name;

CREATE OR REPLACE FUNCTION pairing_tokens_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.token_sha256 <> OLD.token_sha256
     OR NEW.labels <> OLD.labels
     OR NEW.machine_name IS DISTINCT FROM OLD.machine_name
     OR NEW.created_at <> OLD.created_at
     OR NEW.expires_at <> OLD.expires_at THEN
    RAISE EXCEPTION 'pairing token identity and lifetime are immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'pairing_tokens_immutable';
  END IF;
  IF OLD.consumed_at IS NOT NULL THEN
    RAISE EXCEPTION 'a consumed pairing token cannot be changed'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'pairing_tokens_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE FUNCTION workers_match_pairing_token_machine() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  bound_machine ci_worker_name;
BEGIN
  SELECT machine_name INTO bound_machine
    FROM pairing_tokens
   WHERE id = NEW.paired_from_token_id
   FOR KEY SHARE;
  IF bound_machine IS NOT NULL AND NEW.name <> bound_machine THEN
    RAISE EXCEPTION 'a worker paired from a machine-bound token must use that machine name'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'workers_match_pairing_token_machine';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER workers_match_pairing_token_machine
  AFTER INSERT OR UPDATE OF name, paired_from_token_id ON workers
  DEFERRABLE INITIALLY IMMEDIATE
  FOR EACH ROW EXECUTE FUNCTION workers_match_pairing_token_machine();
