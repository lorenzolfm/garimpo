DROP INDEX outbox_expired;

CREATE INDEX outbox_expired ON outbox (expired_at) WHERE expired_at IS NOT NULL;

DROP INDEX outbox_live_of_address;
