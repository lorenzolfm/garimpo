ALTER TABLE workers
  DROP CONSTRAINT workers_budget_within_limit,
  DROP CONSTRAINT workers_budget_limit_valid,
  DROP COLUMN budget_limit_memory_mib,
  DROP COLUMN budget_limit_cores_millicores;
