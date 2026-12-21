DROP INDEX job_attempt_resources_expected_lookup;
DROP TABLE job_attempt_resources;

ALTER TABLE workers DROP CONSTRAINT workers_state;
ALTER TABLE workers DROP CONSTRAINT workers_timestamps_ordered;
ALTER TABLE workers DROP CONSTRAINT workers_headroom_consistent;
ALTER TABLE workers DROP CONSTRAINT workers_headroom_bounds;

ALTER TABLE workers
  DROP COLUMN headroom_reported_at,
  DROP COLUMN headroom_owner_active,
  DROP COLUMN headroom_nix_store_disk_free_mib,
  DROP COLUMN headroom_root_disk_free_mib,
  DROP COLUMN headroom_memory_available_mib,
  DROP COLUMN headroom_cores_free_millicores;

ALTER TABLE workers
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
