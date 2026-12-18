DROP TRIGGER runs_check_supersession ON runs;
DROP FUNCTION runs_check_supersession();
ALTER TABLE runs DROP COLUMN superseded_by_run_id;
ALTER TABLE github_ref_heads DROP COLUMN previous_sha;
