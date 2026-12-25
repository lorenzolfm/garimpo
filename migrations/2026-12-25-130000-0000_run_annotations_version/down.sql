DROP TRIGGER init_run_annotations_version ON runs;
DROP FUNCTION init_run_annotations_version();
ALTER TABLE runs DROP COLUMN annotations_version;
