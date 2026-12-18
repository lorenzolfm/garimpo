ALTER TABLE projects
  ADD COLUMN config_sync_error TEXT,
  ADD COLUMN config_sync_error_at TIMESTAMPTZ;
