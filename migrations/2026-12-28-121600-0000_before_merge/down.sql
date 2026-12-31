DROP TRIGGER clear_before_merge_pull_requests ON projects;
DROP FUNCTION clear_before_merge_pull_requests();
DROP TABLE before_merge_checks;
DROP TABLE before_merge_pull_requests;
ALTER TABLE projects DROP COLUMN before_merge_check;
