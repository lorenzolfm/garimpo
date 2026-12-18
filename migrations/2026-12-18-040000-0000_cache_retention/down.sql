DROP FUNCTION prune_nix_cache(TIMESTAMPTZ, TIMESTAMPTZ, BIGINT, INTEGER);
DROP FUNCTION publish_nix_cache_uploads(BIGINT, BIGINT, TIMESTAMPTZ);
DROP INDEX nix_cache_narinfos_references;
DROP INDEX nix_cache_narinfos_nar;
DROP TABLE nix_cache_access;
DROP TRIGGER pin_nix_cache_run ON runs;
DROP FUNCTION pin_nix_cache_run();
DROP TABLE nix_cache_pins;
DROP TABLE nix_cache_job_paths;
DROP TABLE nix_cache_uploads;
ALTER TABLE projects DROP COLUMN cache_push_branches;
DROP FUNCTION cache_push_branches_valid(TEXT[]);

ALTER TABLE workers DISABLE TRIGGER workers_revoked_is_terminal;
ALTER TABLE workers RENAME COLUMN labels TO old_labels;
ALTER TABLE workers RENAME COLUMN max_concurrency TO old_max_concurrency;
ALTER TABLE workers RENAME COLUMN paused TO old_paused;
ALTER TABLE workers RENAME COLUMN accepting_work TO old_accepting_work;
ALTER TABLE workers RENAME COLUMN created_at TO old_created_at;
ALTER TABLE workers RENAME COLUMN last_heartbeat_at TO old_last_heartbeat_at;
ALTER TABLE workers RENAME COLUMN revoked_at TO old_revoked_at;
ALTER TABLE workers RENAME COLUMN cap_fuzz TO old_cap_fuzz;

ALTER TABLE workers
  ADD COLUMN cap_attic BOOLEAN,
  ADD COLUMN labels TEXT[],
  ADD COLUMN max_concurrency positive_smallint,
  ADD COLUMN paused BOOLEAN,
  ADD COLUMN accepting_work BOOLEAN,
  ADD COLUMN created_at TIMESTAMPTZ,
  ADD COLUMN last_heartbeat_at TIMESTAMPTZ,
  ADD COLUMN revoked_at TIMESTAMPTZ,
  ADD COLUMN cap_fuzz BOOLEAN;

UPDATE workers SET
  cap_attic = FALSE,
  labels = old_labels,
  max_concurrency = old_max_concurrency,
  paused = old_paused,
  accepting_work = old_accepting_work,
  created_at = old_created_at,
  last_heartbeat_at = old_last_heartbeat_at,
  revoked_at = old_revoked_at,
  cap_fuzz = old_cap_fuzz;

ALTER TABLE workers
  DROP COLUMN old_labels,
  DROP COLUMN old_max_concurrency,
  DROP COLUMN old_paused,
  DROP COLUMN old_accepting_work,
  DROP COLUMN old_created_at,
  DROP COLUMN old_last_heartbeat_at,
  DROP COLUMN old_revoked_at,
  DROP COLUMN old_cap_fuzz,
  ALTER COLUMN cap_attic SET NOT NULL,
  ALTER COLUMN labels SET NOT NULL,
  ALTER COLUMN max_concurrency SET NOT NULL,
  ALTER COLUMN paused SET NOT NULL,
  ALTER COLUMN accepting_work SET NOT NULL,
  ALTER COLUMN created_at SET NOT NULL,
  ALTER COLUMN last_heartbeat_at SET NOT NULL;

ALTER TABLE workers
  ADD CONSTRAINT workers_labels_valid CHECK (ci_labels_valid(labels)),
  ADD CONSTRAINT workers_max_concurrency_max CHECK (max_concurrency <= 256),
  ADD CONSTRAINT workers_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(last_heartbeat_at)
    AND last_heartbeat_at >= created_at
    AND (revoked_at IS NULL OR (isfinite(revoked_at) AND revoked_at >= last_heartbeat_at))
  ),
  ADD CONSTRAINT workers_state CHECK (
    CASE status
      WHEN 'online' THEN revoked_at IS NULL AND token_sha256 IS NOT NULL
      WHEN 'offline' THEN
        revoked_at IS NULL AND token_sha256 IS NOT NULL AND NOT accepting_work
      WHEN 'draining' THEN
        revoked_at IS NULL AND token_sha256 IS NOT NULL AND NOT accepting_work
      WHEN 'revoked' THEN
        revoked_at IS NOT NULL AND token_sha256 IS NULL AND NOT accepting_work
      ELSE FALSE
    END
  );
ALTER TABLE workers ENABLE TRIGGER workers_revoked_is_terminal;

CREATE INDEX workers_schedulable_by_arch
  ON workers (arch, last_heartbeat_at)
  WHERE status = 'online' AND NOT paused AND accepting_work;

CREATE INDEX workers_online_by_heartbeat
  ON workers (last_heartbeat_at) WHERE status = 'online';
