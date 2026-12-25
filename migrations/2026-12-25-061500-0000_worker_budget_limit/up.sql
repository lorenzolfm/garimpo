ALTER TABLE workers
  ADD COLUMN budget_limit_cores_millicores positive_integer,
  ADD COLUMN budget_limit_memory_mib positive_integer,
  ADD CONSTRAINT workers_budget_limit_valid CHECK (
    (budget_limit_cores_millicores IS NULL) = (budget_limit_memory_mib IS NULL)
    AND (
      budget_limit_cores_millicores IS NULL
      OR (
        budget_limit_cores_millicores BETWEEN 1000 AND 256000
        AND budget_limit_memory_mib BETWEEN 256 AND 16777216
        AND owner_budget IS NULL
      )
    )
  ),
  ADD CONSTRAINT workers_budget_within_limit CHECK (
    budget_leasing_enabled IS NULL
    OR budget_limit_cores_millicores IS NULL
    OR (
      budget_cores_millicores <= budget_limit_cores_millicores
      AND budget_memory_mib <= budget_limit_memory_mib
    )
  );
