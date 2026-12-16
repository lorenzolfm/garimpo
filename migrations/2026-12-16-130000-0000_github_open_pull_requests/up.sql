CREATE TABLE github_open_pull_requests (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  pr_number positive_integer NOT NULL,
  head_ref TEXT NOT NULL CHECK (
    head_ref LIKE 'refs/heads/_%' AND octet_length(head_ref) <= octet_length('refs/heads/') + 255
  ),
  PRIMARY KEY (project_id, pr_number)
);

CREATE INDEX github_open_pull_requests_by_head_ref
  ON github_open_pull_requests (project_id, head_ref);
