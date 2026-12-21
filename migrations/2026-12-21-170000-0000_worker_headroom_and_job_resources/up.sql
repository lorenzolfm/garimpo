ALTER TABLE workers
  ADD COLUMN headroom_cores_free_millicores non_negative_integer,
  ADD COLUMN headroom_memory_available_mib non_negative_integer,
  ADD COLUMN headroom_root_disk_free_mib non_negative_bigint,
  ADD COLUMN headroom_nix_store_disk_free_mib non_negative_bigint,
  ADD COLUMN headroom_owner_active BOOLEAN,
  ADD COLUMN headroom_reported_at TIMESTAMPTZ;

ALTER TABLE workers DROP CONSTRAINT workers_timestamps_ordered;
ALTER TABLE workers DROP CONSTRAINT workers_state;

ALTER TABLE workers
  ADD CONSTRAINT workers_headroom_bounds CHECK (
    (
      headroom_cores_free_millicores IS NULL
      OR headroom_cores_free_millicores <= 256000
    )
    AND (
      headroom_memory_available_mib IS NULL
      OR headroom_memory_available_mib <= 16777216
    )
  ),
  ADD CONSTRAINT workers_headroom_consistent CHECK (
    (
      headroom_reported_at IS NULL
      AND headroom_cores_free_millicores IS NULL
      AND headroom_memory_available_mib IS NULL
      AND headroom_root_disk_free_mib IS NULL
      AND headroom_nix_store_disk_free_mib IS NULL
      AND headroom_owner_active IS NULL
    )
    OR (
      headroom_reported_at IS NOT NULL
      AND (
        headroom_cores_free_millicores IS NOT NULL
        OR headroom_memory_available_mib IS NOT NULL
        OR headroom_root_disk_free_mib IS NOT NULL
        OR headroom_nix_store_disk_free_mib IS NOT NULL
        OR headroom_owner_active IS NOT NULL
      )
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
    AND (
      headroom_reported_at IS NULL OR (
        isfinite(headroom_reported_at)
        AND headroom_reported_at >= created_at
        AND headroom_reported_at <= last_heartbeat_at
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
        AND headroom_reported_at IS NULL
      ELSE FALSE
    END
  );

CREATE TABLE job_attempt_resources (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  attempt positive_smallint NOT NULL,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  job_name job_name NOT NULL,
  required_arch worker_arch NOT NULL,
  job_kind job_kind NOT NULL,
  worker_id BIGINT NOT NULL REFERENCES workers (id) ON DELETE RESTRICT,
  outcome job_state NOT NULL,
  is_default_branch BOOLEAN NOT NULL,
  from_cache BOOLEAN NOT NULL,
  peak_memory_mib positive_integer,
  cpu_time_ms positive_bigint,
  cpu_cores_millicores positive_integer,
  wall_time_ms positive_bigint,
  recorded_at TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (job_id, attempt),
  CONSTRAINT job_attempt_resources_peak_memory_bounded CHECK (
    peak_memory_mib IS NULL OR peak_memory_mib <= 1048576
  ),
  CONSTRAINT job_attempt_resources_cpu_time_bounded CHECK (
    cpu_time_ms IS NULL OR cpu_time_ms <= 5529600000
  ),
  CONSTRAINT job_attempt_resources_cpu_cores_bounded CHECK (
    cpu_cores_millicores IS NULL OR cpu_cores_millicores <= 256000
  ),
  CONSTRAINT job_attempt_resources_wall_time_bounded CHECK (
    wall_time_ms IS NULL OR wall_time_ms <= 172800000
  ),
  CONSTRAINT job_attempt_resources_outcome_terminal CHECK (
    outcome IN (
      'succeeded',
      'failed',
      'cancelled',
      'timed_out',
      'crashed',
      'incomplete',
      'preempted'
    )
  ),
  CONSTRAINT job_attempt_resources_recorded_at_finite CHECK (isfinite(recorded_at))
);

CREATE INDEX job_attempt_resources_expected_lookup
  ON job_attempt_resources (project_id, job_name, required_arch, recorded_at DESC, job_id DESC)
  WHERE outcome = 'succeeded' AND is_default_branch AND NOT from_cache;
