DROP INDEX outbox_available;

CREATE INDEX outbox_available
  ON outbox (available_at) INCLUDE (address) WHERE dead_at IS NULL AND expired_at IS NULL;

DROP INDEX outbox_expired;

CREATE INDEX outbox_expired
  ON outbox (expired_at) INCLUDE (address) WHERE expired_at IS NOT NULL;
