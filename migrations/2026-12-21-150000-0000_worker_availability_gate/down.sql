DROP TABLE job_worker_gate_releases;

DROP INDEX workers_disk_gated_unalerted;
DROP INDEX workers_gated_by_heartbeat;

UPDATE workers
   SET status = 'offline',
       accepting_work = FALSE,
       gate_kind = NULL,
       gate_reason = NULL,
       gated_since = NULL,
       disk_gate_alerted_at = NULL
 WHERE status = 'gated';

DROP INDEX workers_name_unique_active;
DROP INDEX workers_schedulable_by_arch;
DROP INDEX workers_online_by_heartbeat;

ALTER TABLE workers
  DROP CONSTRAINT workers_state,
  DROP CONSTRAINT workers_timestamps_ordered,
  DROP CONSTRAINT workers_gate_reason_valid,
  DROP CONSTRAINT workers_revoked_not_fallback,
  DROP COLUMN disk_gate_alerted_at,
  DROP COLUMN gated_since,
  DROP COLUMN gate_reason,
  DROP COLUMN gate_kind;

DROP TYPE worker_gate_kind;

ALTER TYPE worker_status RENAME TO worker_status_with_gated;
CREATE TYPE worker_status AS ENUM (
  'online',
  'offline',
  'draining',
  'revoked'
);
ALTER TABLE workers ALTER COLUMN status TYPE worker_status
  USING status::TEXT::worker_status;
DROP TYPE worker_status_with_gated;

ALTER TABLE workers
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
  ),
  ADD CONSTRAINT workers_revoked_not_fallback CHECK (
    status <> 'revoked' OR fallback IS NULL
  );

CREATE UNIQUE INDEX workers_name_unique_active
  ON workers (name) WHERE status <> 'revoked';

CREATE INDEX workers_schedulable_by_arch
  ON workers (arch, last_heartbeat_at)
  WHERE status = 'online' AND NOT paused AND accepting_work;

CREATE INDEX workers_online_by_heartbeat
  ON workers (last_heartbeat_at) WHERE status = 'online';
