ALTER TABLE workers
  DROP CONSTRAINT workers_blocked_ci_slots_bounds,
  DROP CONSTRAINT workers_blocked_ci_slots_held,
  DROP COLUMN blocked_ci_slots_by,
  DROP COLUMN blocked_ci_slots;
