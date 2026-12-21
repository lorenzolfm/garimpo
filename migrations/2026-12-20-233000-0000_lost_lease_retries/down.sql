DROP TRIGGER jobs_check_lost_leases ON jobs;
DROP FUNCTION jobs_check_lost_leases();
ALTER TABLE jobs
  DROP COLUMN lost_lease_terminal,
  DROP COLUMN lost_on_workers;
DROP FUNCTION ci_lost_workers_valid(TEXT[]);
ALTER TABLE workers DROP COLUMN fallback;
