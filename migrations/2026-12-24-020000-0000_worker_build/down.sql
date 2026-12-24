DROP INDEX jobs_network_failures_by_finished;

ALTER TABLE workers
  DROP CONSTRAINT workers_build_dated,
  DROP COLUMN build_since,
  DROP COLUMN build;

DROP DOMAIN worker_build;
