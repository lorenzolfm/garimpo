ALTER TABLE merge_queue_batches DROP CONSTRAINT merge_queue_batches_landed_run_passed;

DROP TABLE merge_queue_batch_runs;
DROP FUNCTION merge_queue_batch_runs_check();

DROP TABLE merge_queue_batch_entries;
DROP FUNCTION merge_queue_batch_entries_fixed();

DROP TABLE merge_queue_batches;
DROP FUNCTION merge_queue_batches_entry_count();
DROP FUNCTION merge_queue_batches_transitions();

DROP TABLE merge_queue_entries;
DROP FUNCTION merge_queue_entries_transitions();

DROP TABLE merge_queue_lines;

DROP TYPE merge_queue_run_result;
DROP TYPE merge_queue_give_up_cause;
DROP TYPE merge_queue_leave_reason;
DROP TYPE merge_queue_pause_cause;
