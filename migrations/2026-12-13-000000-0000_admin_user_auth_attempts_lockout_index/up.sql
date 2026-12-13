CREATE INDEX admin_user_auth_attempts_lockout
  ON admin_user_auth_attempts (admin_user_id, id DESC)
  INCLUDE (outcome, method, at);
