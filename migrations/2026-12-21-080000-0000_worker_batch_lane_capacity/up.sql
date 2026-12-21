ALTER TABLE workers
  ADD COLUMN batch_max_cpu_millicores positive_integer,
  ADD COLUMN batch_max_memory_mib positive_integer,
  ADD CONSTRAINT workers_batch_lane_paired CHECK (
    (batch_max_cpu_millicores IS NULL) = (batch_max_memory_mib IS NULL)
  ),
  ADD CONSTRAINT workers_batch_lane_requires_fuzz CHECK (
    batch_max_cpu_millicores IS NULL OR cap_fuzz IS TRUE
  );

CREATE INDEX slots_schedule_last_run_idx
  ON slots (schedule_id, starts_at DESC, id DESC)
  WHERE schedule_id IS NOT NULL AND run_id IS NOT NULL;
