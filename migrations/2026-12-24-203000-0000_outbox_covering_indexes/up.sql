CREATE INDEX outbox_live_of_address
  ON outbox (address) WHERE dead_at IS NULL AND expired_at IS NULL;

DROP INDEX outbox_expired;

CREATE INDEX outbox_expired
  ON outbox (expired_at) INCLUDE (address) WHERE expired_at IS NOT NULL;
