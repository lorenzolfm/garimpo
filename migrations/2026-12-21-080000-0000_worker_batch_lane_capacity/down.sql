DROP INDEX slots_schedule_last_run_idx;

ALTER TABLE workers
  DROP CONSTRAINT workers_batch_lane_requires_fuzz,
  DROP CONSTRAINT workers_batch_lane_paired,
  DROP COLUMN batch_max_memory_mib,
  DROP COLUMN batch_max_cpu_millicores;
