ALTER TABLE jobs ADD COLUMN aged_lease_priority run_priority;

ALTER TABLE workers
  ADD COLUMN last_ci_lease_promoted tautology,
  ADD COLUMN last_batch_lease_promoted tautology;
