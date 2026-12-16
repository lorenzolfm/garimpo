DROP TRIGGER assign_run_priority ON runs;
DROP FUNCTION assign_run_priority();
ALTER TABLE runs DROP COLUMN priority;
DROP FUNCTION classify_run_priority(run_trigger_event, git_ref_name, github_actor, non_empty_text);
DROP TYPE run_priority;
