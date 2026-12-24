CREATE DOMAIN worker_build AS TEXT
  CONSTRAINT worker_build_format CHECK (VALUE ~ '^[0-9a-z]{8,64}$');

ALTER TABLE workers
  ADD COLUMN build worker_build,
  ADD COLUMN build_since TIMESTAMPTZ,
  ADD CONSTRAINT workers_build_dated CHECK (
    (build IS NULL) = (build_since IS NULL)
    AND (
      build_since IS NULL OR (
        isfinite(build_since)
        AND build_since >= created_at
        AND build_since <= last_heartbeat_at
      )
    )
  );

CREATE INDEX jobs_network_failures_by_finished
  ON jobs (finished_at) WHERE network_failure IS NOT NULL;
