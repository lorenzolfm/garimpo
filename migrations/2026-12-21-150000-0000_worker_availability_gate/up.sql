ALTER TYPE worker_status ADD VALUE 'gated';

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

ALTER TABLE workers
  ADD COLUMN gate_kind worker_gate_kind,
  ADD COLUMN gate_reason TEXT,
  ADD COLUMN gated_since TIMESTAMPTZ,
  ADD COLUMN disk_gate_alerted_at TIMESTAMPTZ;

ALTER TABLE workers DROP CONSTRAINT workers_state;
ALTER TABLE workers DROP CONSTRAINT workers_timestamps_ordered;

ALTER TABLE workers
  ADD CONSTRAINT workers_gate_reason_valid CHECK (
    gate_reason IS NULL OR (
      octet_length(gate_reason) BETWEEN 1 AND 256
      AND btrim(gate_reason) = gate_reason
      AND gate_reason !~ '[[:cntrl:]]'
    )
  ),
  ADD CONSTRAINT workers_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(last_heartbeat_at)
    AND last_heartbeat_at >= created_at
    AND (revoked_at IS NULL OR (isfinite(revoked_at) AND revoked_at >= last_heartbeat_at))
    AND (
      gated_since IS NULL OR (
        isfinite(gated_since)
        AND gated_since >= created_at
        AND gated_since <= last_heartbeat_at
      )
    )
    AND (
      disk_gate_alerted_at IS NULL OR (
        isfinite(disk_gate_alerted_at)
        AND gated_since IS NOT NULL
        AND disk_gate_alerted_at >= gated_since
      )
    )
  ),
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
      ELSE FALSE
    END
  );

CREATE INDEX workers_gated_by_heartbeat
  ON workers (last_heartbeat_at)
  WHERE gated_since IS NOT NULL;

CREATE INDEX workers_disk_gated_unalerted
  ON workers (gated_since, id)
  WHERE gate_kind = 'disk' AND disk_gate_alerted_at IS NULL;

CREATE TABLE job_worker_gate_releases (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  worker_id BIGINT NOT NULL REFERENCES workers (id) ON DELETE CASCADE,
  gate_kind worker_gate_kind NOT NULL,
  reason TEXT NOT NULL,
  release_count positive_smallint NOT NULL,
  held_at TIMESTAMPTZ,
  baseline_disk_free_mib non_negative_bigint,
  updated_at TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (job_id, worker_id, gate_kind),
  CONSTRAINT job_worker_gate_releases_reason_valid CHECK (
    octet_length(reason) BETWEEN 1 AND 256
    AND btrim(reason) = reason
    AND reason !~ '[[:cntrl:]]'
  ),
  CONSTRAINT job_worker_gate_releases_disk_baseline CHECK (
    (gate_kind = 'disk') = (baseline_disk_free_mib IS NOT NULL)
  ),
  CONSTRAINT job_worker_gate_releases_held_at_valid CHECK (
    (release_count >= 2) = (held_at IS NOT NULL)
    AND (held_at IS NULL OR (isfinite(held_at) AND held_at <= updated_at))
  ),
  CONSTRAINT job_worker_gate_releases_updated_at_finite CHECK (isfinite(updated_at))
);

CREATE INDEX job_worker_gate_releases_held_by_worker
  ON job_worker_gate_releases (worker_id, job_id)
  WHERE held_at IS NOT NULL;

CREATE INDEX job_worker_gate_releases_disk_held_by_worker
  ON job_worker_gate_releases (worker_id, baseline_disk_free_mib)
  WHERE held_at IS NOT NULL AND gate_kind = 'disk';
