ALTER TABLE projects
  ADD COLUMN managed_in_git tautology;

ALTER TABLE pairing_tokens
  ADD COLUMN machine_name ci_worker_name;
