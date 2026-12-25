CREATE TYPE job_retry_kind AS ENUM ('automatic', 'setting', 'manual');

CREATE TABLE job_retries (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  attempt non_negative_smallint NOT NULL CHECK (attempt > 0),
  kind job_retry_kind NOT NULL,
  cause job_failure_cause NOT NULL,
  line non_empty_text CHECK (octet_length(line) <= 512),
  worker_id BIGINT NOT NULL REFERENCES workers (id),
  retried_at TIMESTAMPTZ NOT NULL CHECK (isfinite(retried_at)),
  PRIMARY KEY (job_id, attempt),
  CONSTRAINT job_retries_automatic_cause CHECK (
    kind <> 'automatic' OR cause IN ('infrastructure', 'network')
  )
);

CREATE INDEX job_retries_automatic_by_time ON job_retries (retried_at) WHERE kind = 'automatic';

ALTER TABLE jobs
  ADD COLUMN automatic_retries positive_smallint,
  ADD COLUMN avoid_worker_id BIGINT REFERENCES workers (id),
  ADD COLUMN avoid_worker_until TIMESTAMPTZ,
  ADD CONSTRAINT jobs_automatic_retries CHECK (
    automatic_retries IS NULL OR (
      automatic_retries <= 2 AND automatic_retries <= attempt
      AND kind NOT IN ('fuzz', 'mutation')
    )
  ),
  ADD CONSTRAINT jobs_avoid_worker CHECK (
    CASE
      WHEN avoid_worker_id IS NULL THEN avoid_worker_until IS NULL
      ELSE automatic_retries IS NOT NULL
        AND avoid_worker_until IS NOT NULL AND isfinite(avoid_worker_until)
    END
  ),
  DROP CONSTRAINT jobs_retry_at,
  ADD CONSTRAINT jobs_retry_at CHECK (
    retry_at IS NULL OR (
      isfinite(retry_at) AND state = 'queued' AND attempt > 0 AND attempt < max_attempts
    )
  );

UPDATE jobs
SET automatic_retries = cardinality(lost_on_workers)
WHERE lost_on_workers IS NOT NULL AND finished_at IS NULL;
