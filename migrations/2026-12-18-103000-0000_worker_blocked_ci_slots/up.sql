ALTER TABLE workers
  ADD COLUMN blocked_ci_slots positive_smallint,
  ADD COLUMN blocked_ci_slots_by job_name,
  ADD CONSTRAINT workers_blocked_ci_slots_held CHECK (
    (blocked_ci_slots IS NULL) = (blocked_ci_slots_by IS NULL)
  ),
  ADD CONSTRAINT workers_blocked_ci_slots_bounds CHECK (
    blocked_ci_slots IS NULL OR blocked_ci_slots < max_concurrency
  );
