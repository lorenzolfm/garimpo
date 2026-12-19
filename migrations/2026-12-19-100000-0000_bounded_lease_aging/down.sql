ALTER TABLE workers
  DROP COLUMN last_batch_lease_promoted,
  DROP COLUMN last_ci_lease_promoted;

ALTER TABLE jobs DROP COLUMN aged_lease_priority;
