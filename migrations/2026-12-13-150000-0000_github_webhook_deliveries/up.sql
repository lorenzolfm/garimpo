CREATE TABLE github_webhook_deliveries (
  delivery_id non_empty_text PRIMARY KEY,
  event_name non_empty_text NOT NULL,
  received_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT github_webhook_deliveries_delivery_id_valid CHECK (
    octet_length(delivery_id) <= 128 AND delivery_id ~ '^[!-~]+$'
  ),
  CONSTRAINT github_webhook_deliveries_event_name_valid CHECK (
    octet_length(event_name) <= 64 AND event_name ~ '^[!-~]+$'
  ),
  CONSTRAINT github_webhook_deliveries_received_at_finite CHECK (isfinite(received_at))
);

CREATE INDEX github_webhook_deliveries_by_received
  ON github_webhook_deliveries (received_at, delivery_id);
