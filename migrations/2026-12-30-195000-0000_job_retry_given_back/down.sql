DROP INDEX job_retries_automatic_by_time;
ALTER TABLE job_retries DROP CONSTRAINT job_retries_automatic_cause;

DELETE FROM job_retries WHERE kind = 'given_back';

ALTER TYPE job_retry_kind RENAME TO job_retry_kind_with_given_back;
CREATE TYPE job_retry_kind AS ENUM ('automatic', 'setting', 'manual');
ALTER TABLE job_retries
  ALTER COLUMN kind TYPE job_retry_kind USING kind::TEXT::job_retry_kind;
DROP TYPE job_retry_kind_with_given_back;

ALTER TABLE job_retries
  ADD CONSTRAINT job_retries_automatic_cause CHECK (
    kind <> 'automatic' OR cause IN ('infrastructure', 'network')
  );
CREATE INDEX job_retries_automatic_by_time ON job_retries (retried_at) WHERE kind = 'automatic';
