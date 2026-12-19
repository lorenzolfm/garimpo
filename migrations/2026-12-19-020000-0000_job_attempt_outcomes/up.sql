CREATE TABLE job_attempt_outcomes (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  attempt non_negative_smallint NOT NULL CHECK (attempt > 0),
  state job_state NOT NULL CHECK (state IN ('succeeded', 'failed', 'crashed', 'incomplete')),
  summary_markdown ci_summary_markdown,
  finished_at TIMESTAMPTZ NOT NULL CHECK (isfinite(finished_at)),
  PRIMARY KEY (job_id, attempt)
);
