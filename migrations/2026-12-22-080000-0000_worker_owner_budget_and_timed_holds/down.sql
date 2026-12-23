DELETE FROM job_worker_gate_releases
 WHERE held_until IS NOT NULL OR gate_kind = 'pressure';

UPDATE workers
   SET status = 'offline',
       gate_kind = NULL,
       gate_reason = NULL,
       gated_since = NULL
 WHERE gate_kind = 'pressure';

ALTER TABLE job_worker_gate_releases
  DROP CONSTRAINT job_worker_gate_releases_held_at_valid,
  DROP COLUMN held_until,
  ADD CONSTRAINT job_worker_gate_releases_held_at_valid CHECK (
    (release_count >= 2) = (held_at IS NOT NULL)
    AND (held_at IS NULL OR (isfinite(held_at) AND held_at <= updated_at))
  );

ALTER TABLE workers
  DROP CONSTRAINT workers_owner_budget_has_budget,
  DROP COLUMN owner_budget;

DROP TYPE worker_owner_budget;

DROP INDEX workers_disk_gated_unalerted;
DROP INDEX job_worker_gate_releases_disk_held_by_worker;

ALTER TABLE job_worker_gate_releases
  DROP CONSTRAINT job_worker_gate_releases_disk_baseline;

ALTER TABLE workers
  DROP CONSTRAINT workers_state;

ALTER TYPE worker_gate_kind RENAME TO worker_gate_kind_with_pressure;
CREATE TYPE worker_gate_kind AS ENUM (
  'disk',
  'inhibit',
  'power',
  'idle',
  'time_window',
  'process',
  'gpu',
  'memory',
  'conflict_unit',
  'custom'
);
ALTER TABLE workers ALTER COLUMN gate_kind TYPE worker_gate_kind
  USING gate_kind::TEXT::worker_gate_kind;
ALTER TABLE job_worker_gate_releases ALTER COLUMN gate_kind TYPE worker_gate_kind
  USING gate_kind::TEXT::worker_gate_kind;
DROP TYPE worker_gate_kind_with_pressure;

ALTER TABLE job_worker_gate_releases
  ADD CONSTRAINT job_worker_gate_releases_disk_baseline CHECK (
    (gate_kind = 'disk') = (baseline_disk_free_mib IS NOT NULL)
  );

ALTER TABLE workers
  ADD CONSTRAINT workers_state CHECK (
    CASE status::text
      WHEN 'online' THEN
        revoked_at IS NULL
        AND token_sha256 IS NOT NULL
        AND gate_kind IS NULL
        AND gate_reason IS NULL
        AND gated_since IS NULL
        AND disk_gate_alerted_at IS NULL
      WHEN 'gated' THEN
        revoked_at IS NULL
        AND token_sha256 IS NOT NULL
        AND NOT accepting_work
        AND gate_kind IS NOT NULL
        AND gate_reason IS NOT NULL
        AND gated_since IS NOT NULL
        AND (disk_gate_alerted_at IS NULL OR gate_kind = 'disk')
      WHEN 'offline' THEN
        revoked_at IS NULL
        AND token_sha256 IS NOT NULL
        AND NOT accepting_work
        AND gate_kind IS NULL
        AND gate_reason IS NULL
        AND gated_since IS NULL
        AND disk_gate_alerted_at IS NULL
      WHEN 'draining' THEN
        revoked_at IS NULL
        AND token_sha256 IS NOT NULL
        AND NOT accepting_work
        AND gate_kind IS NULL
        AND gate_reason IS NULL
        AND gated_since IS NULL
        AND disk_gate_alerted_at IS NULL
      WHEN 'revoked' THEN
        revoked_at IS NOT NULL
        AND token_sha256 IS NULL
        AND NOT accepting_work
        AND gate_kind IS NULL
        AND gate_reason IS NULL
        AND gated_since IS NULL
        AND disk_gate_alerted_at IS NULL
        AND headroom_reported_at IS NULL
      ELSE FALSE
    END
  );

CREATE INDEX workers_disk_gated_unalerted
  ON workers (gated_since, id)
  WHERE gate_kind = 'disk' AND disk_gate_alerted_at IS NULL;

CREATE INDEX job_worker_gate_releases_disk_held_by_worker
  ON job_worker_gate_releases (worker_id, baseline_disk_free_mib)
  WHERE held_at IS NOT NULL AND gate_kind = 'disk';
