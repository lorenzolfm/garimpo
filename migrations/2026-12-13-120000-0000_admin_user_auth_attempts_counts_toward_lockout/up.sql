ALTER TABLE admin_user_auth_attempts
  ADD COLUMN counts_toward_lockout tautology GENERATED ALWAYS AS (
    CASE
      WHEN outcome IN ('wrong_password', 'wrong_second_factor', 'missing_second_factor')
        OR (outcome = 'succeeded' AND method <> 'passkey')
      THEN TRUE
      ELSE NULL
    END
  ) STORED;

CREATE INDEX admin_user_auth_attempts_counted_toward_lockout
  ON admin_user_auth_attempts (admin_user_id, id DESC)
  INCLUDE (outcome, at)
  WHERE counts_toward_lockout IS NOT NULL;

DROP INDEX admin_user_auth_attempts_lockout;
