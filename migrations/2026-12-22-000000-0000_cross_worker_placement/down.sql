DROP INDEX job_attempt_resources_warm_store_lookup;
DROP INDEX jobs_offered_to_worker_idx;

ALTER TABLE jobs
  DROP CONSTRAINT jobs_placement_has_worker,
  DROP CONSTRAINT jobs_offer_consistent,
  DROP COLUMN placement,
  DROP COLUMN offered_to_worker_id,
  DROP COLUMN offered_at;

DROP FUNCTION worker_accepts_commit(worker_code_rule, TEXT[], BIGINT, git_commit);

DROP TRIGGER pairing_tokens_code_rule_immutable ON pairing_tokens;
DROP FUNCTION pairing_tokens_code_rule_immutable();

ALTER TABLE pairing_tokens
  DROP CONSTRAINT pairing_tokens_code_projects_only_when_named,
  DROP COLUMN code_projects,
  DROP COLUMN code_rule;

ALTER TABLE workers
  DROP CONSTRAINT workers_code_projects_only_when_named,
  DROP COLUMN code_projects,
  DROP COLUMN code_rule;

DROP TYPE worker_code_rule;
DROP FUNCTION ci_code_projects_valid(TEXT[]);

DROP TABLE commit_pushes;
DROP FUNCTION commit_pushes_immutable();
DROP TYPE commit_pusher;
