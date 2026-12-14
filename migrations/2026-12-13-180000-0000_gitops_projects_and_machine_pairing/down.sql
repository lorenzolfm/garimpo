DROP TRIGGER workers_match_pairing_token_machine ON workers;
DROP FUNCTION workers_match_pairing_token_machine();

CREATE OR REPLACE FUNCTION pairing_tokens_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.token_sha256 <> OLD.token_sha256
     OR NEW.labels <> OLD.labels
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

ALTER TABLE pairing_tokens
  DROP COLUMN machine_name;

ALTER TABLE projects
  DROP COLUMN managed_in_git;
