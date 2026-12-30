CREATE TABLE github_webhook_recovery_state (
  id tautology PRIMARY KEY,
  settled_until TIMESTAMPTZ,
  truncated_cursor non_empty_text,
  truncated_since TIMESTAMPTZ,
  truncated_recorded_at TIMESTAMPTZ,
  truncated_settled_until TIMESTAMPTZ,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT github_webhook_recovery_state_settled_until_finite CHECK (
    settled_until IS NULL OR isfinite(settled_until)
  ),
  CONSTRAINT github_webhook_recovery_state_truncated_cursor_valid CHECK (
    truncated_cursor IS NULL OR (
      octet_length(truncated_cursor) <= 512
      AND truncated_cursor ~ '^[A-Za-z0-9._~%=-]+$'
    )
  ),
  CONSTRAINT github_webhook_recovery_state_truncated_since_finite CHECK (
    truncated_since IS NULL OR isfinite(truncated_since)
  ),
  CONSTRAINT github_webhook_recovery_state_truncated_recorded_at_finite CHECK (
    truncated_recorded_at IS NULL OR isfinite(truncated_recorded_at)
  ),
  CONSTRAINT github_webhook_recovery_state_truncated_settled_until_finite CHECK (
    truncated_settled_until IS NULL OR isfinite(truncated_settled_until)
  ),
  CONSTRAINT github_webhook_recovery_state_truncated_together CHECK (
    (truncated_cursor IS NULL) = (truncated_since IS NULL)
    AND (truncated_cursor IS NULL) = (truncated_recorded_at IS NULL)
    AND (truncated_cursor IS NULL) = (truncated_settled_until IS NULL)
  ),
  CONSTRAINT github_webhook_recovery_state_updated_at_finite CHECK (isfinite(updated_at))
);
