CREATE INDEX admin_user_auth_attempts_lockout
  ON admin_user_auth_attempts (admin_user_id, id DESC)
  INCLUDE (outcome, method, at);

DROP INDEX admin_user_auth_attempts_counted_toward_lockout;

ALTER TABLE admin_user_auth_attempts DROP COLUMN counts_toward_lockout;
