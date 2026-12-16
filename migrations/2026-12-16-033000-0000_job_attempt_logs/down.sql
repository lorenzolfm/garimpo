DROP TRIGGER jobs_attempt_log_start ON jobs;
DROP FUNCTION jobs_attempt_log_start();
ALTER TABLE jobs DROP COLUMN first_log_seq;
