ALTER TABLE jobs ADD COLUMN retry_at TIMESTAMPTZ CHECK (isfinite(retry_at));
