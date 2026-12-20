ALTER TABLE jobs DROP COLUMN lost_on_workers;
DROP FUNCTION ci_lost_workers_valid(TEXT[]);
ALTER TABLE workers DROP COLUMN fallback;
