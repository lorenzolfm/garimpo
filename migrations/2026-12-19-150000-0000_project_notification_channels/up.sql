CREATE TYPE notification_channel_kind AS ENUM (
  'telegram',
  'webhook'
);

CREATE TYPE notification_delivery_status AS ENUM (
  'succeeded',
  'failed'
);

CREATE FUNCTION valid_notification_trigger_events(events run_trigger_event[])
RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(events) IS NULL
    OR (
      array_ndims(events) = 1
      AND cardinality(events) <= 5
      AND NOT EXISTS (
        SELECT 1
        FROM unnest(events) AS elem
        WHERE elem IS NULL
      )
      AND (
        SELECT count(DISTINCT elem) FROM unnest(events) AS elem
      ) = cardinality(events)
    )
$$;

CREATE TABLE project_notification_channels (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  kind notification_channel_kind NOT NULL,
  target_ciphertext sealed_sensitive NOT NULL,
  target_preview TEXT NOT NULL,
  telegram_chat_id TEXT,
  secret_ciphertext sealed_sensitive,
  has_signing_secret BOOLEAN NOT NULL,
  enabled BOOLEAN NOT NULL,
  notify_on_failure BOOLEAN NOT NULL,
  notify_on_recovery BOOLEAN NOT NULL,
  notify_on_fuzz_crash BOOLEAN NOT NULL,
  branch_pattern branch_pattern,
  trigger_events run_trigger_event[] NOT NULL,
  last_delivery_at TIMESTAMPTZ,
  last_delivery_status notification_delivery_status,
  last_delivery_http_status SMALLINT,
  last_delivery_error TEXT,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT project_notification_channels_project_name_unique UNIQUE (project_id, name),
  CONSTRAINT project_notification_channels_name_valid CHECK (
    char_length(name) BETWEEN 1 AND 80
    AND btrim(name) = name
    AND name !~ '[\x00-\x1f\x7f]'
  ),
  CONSTRAINT project_notification_channels_preview_valid CHECK (
    char_length(target_preview) BETWEEN 1 AND 160
    AND btrim(target_preview) = target_preview
    AND target_preview !~ '[\x00-\x1f\x7f]'
  ),
  CONSTRAINT project_notification_channels_telegram_chat_valid CHECK (
    telegram_chat_id IS NULL
    OR (
      char_length(telegram_chat_id) BETWEEN 1 AND 128
      AND btrim(telegram_chat_id) = telegram_chat_id
      AND telegram_chat_id !~ '[\x00-\x1f\x7f]'
    )
  ),
  CONSTRAINT project_notification_channels_kind_fields_valid CHECK (
    (kind = 'telegram' AND telegram_chat_id IS NOT NULL AND secret_ciphertext IS NULL)
    OR (kind = 'webhook' AND telegram_chat_id IS NULL)
  ),
  CONSTRAINT project_notification_channels_signing_secret_flag CHECK (
    has_signing_secret = (secret_ciphertext IS NOT NULL)
  ),
  CONSTRAINT project_notification_channels_events_non_empty CHECK (
    notify_on_failure OR notify_on_recovery OR notify_on_fuzz_crash
  ),
  CONSTRAINT project_notification_channels_trigger_events_valid CHECK (
    valid_notification_trigger_events(trigger_events)
  ),
  CONSTRAINT project_notification_channels_delivery_consistent CHECK (
    CASE last_delivery_status
      WHEN 'succeeded' THEN
        last_delivery_at IS NOT NULL
        AND last_delivery_http_status IS NOT NULL
        AND last_delivery_error IS NULL
      WHEN 'failed' THEN
        last_delivery_at IS NOT NULL
        AND last_delivery_error IS NOT NULL
      ELSE
        last_delivery_at IS NULL
        AND last_delivery_http_status IS NULL
        AND last_delivery_error IS NULL
    END
  ),
  CONSTRAINT project_notification_channels_delivery_at_finite CHECK (
    isfinite(last_delivery_at)
  ),
  CONSTRAINT project_notification_channels_http_status_valid CHECK (
    last_delivery_http_status BETWEEN 100 AND 999
  ),
  CONSTRAINT project_notification_channels_error_valid CHECK (
    last_delivery_error IS NULL
    OR (
      char_length(last_delivery_error) BETWEEN 1 AND 256
      AND last_delivery_error !~ '[\x00-\x08\x0b-\x1f\x7f]'
    )
  ),
  CONSTRAINT project_notification_channels_timestamps_valid CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
  )
);

CREATE INDEX project_notification_channels_enabled_by_project
  ON project_notification_channels (project_id, id)
  WHERE enabled;

CREATE INDEX runs_concluded_by_project_ref
  ON runs (project_id, ref_name, id DESC)
  WHERE state IN ('succeeded', 'failed');
