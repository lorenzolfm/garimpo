DROP INDEX integration_reads_by_fix_watch;

DELETE FROM integration_reads WHERE token_id IS NULL;

ALTER TABLE integration_reads
  DROP CONSTRAINT integration_reads_one_asker,
  DROP COLUMN fix_watch_id,
  ALTER COLUMN token_id SET NOT NULL;

DROP TABLE fix_events;
DROP TABLE fix_readings;
DROP TABLE fix_watches;
DROP FUNCTION fix_watches_plan_immutable();
ALTER TABLE suggestion_signals DROP COLUMN goal;

DROP DOMAIN running_version;
DROP TYPE metric_goal;
DROP TYPE fix_event_kind;
DROP TYPE fix_read_outcome;
DROP TYPE fix_stage;
DROP TYPE fix_verdict;
DROP TYPE fix_watch_state;
