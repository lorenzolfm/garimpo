ALTER TABLE projects
  ADD COLUMN config_sync_error TEXT,
  ADD COLUMN config_sync_error_at TIMESTAMPTZ,
  ADD CONSTRAINT projects_config_sync_error_paired CHECK (
    (config_sync_error IS NULL) = (config_sync_error_at IS NULL)
  ),
  ADD CONSTRAINT projects_config_sync_error_bounds CHECK (
    octet_length(config_sync_error) BETWEEN 1 AND 1024
  );
