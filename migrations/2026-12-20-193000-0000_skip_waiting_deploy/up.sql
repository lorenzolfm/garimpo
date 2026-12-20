ALTER TABLE jobs
  ADD COLUMN replaced_by_run_id BIGINT REFERENCES runs(id) ON DELETE SET NULL,
  ADD CONSTRAINT jobs_replaced CHECK (
    replaced_by_run_id IS NULL OR (
      condition_skipped IS NOT NULL AND kind = 'step' AND replaced_by_run_id <> run_id
      AND spec_json @> '{"skip_if_newer_ready": true}'
    )
  ),
  DROP CONSTRAINT jobs_condition_skipped,
  ADD CONSTRAINT jobs_condition_skipped CHECK (
    condition_skipped IS NULL OR (
      state = 'cancelled' AND worker_id IS NULL AND started_at IS NULL
      AND summary_markdown IS NULL
      AND (
        cardinality(depends_on) > 0
        OR (kind = 'step' AND spec_json @> '{"skip_reason": "paths"}')
        OR (kind = 'step' AND spec_json @> '{"skip_if_newer_ready": true}')
      )
    )
  );

CREATE INDEX runs_push_successors ON runs(project_id, ref_name, base_sha)
  WHERE trigger_event = 'push';

CREATE FUNCTION ready_successor(candidate BIGINT) RETURNS BIGINT LANGUAGE sql STABLE AS $$
  WITH RECURSIVE original AS (
    SELECT r.project_id, r.ref_name, r.head_sha, j.name
    FROM jobs j JOIN runs r ON r.id = j.run_id JOIN projects p ON p.id = r.project_id
    WHERE j.id = candidate AND r.trigger_event = 'push'
      AND r.ref_name = 'refs/heads/' || p.default_branch
      AND j.spec_json @> '{"skip_if_newer_ready": true}'
      AND j.spec_json->>'ci_toml_step' = j.name
  ), successors AS (
    SELECT r.id, r.head_sha, 1 AS depth
    FROM original o JOIN runs r ON r.project_id = o.project_id AND r.ref_name = o.ref_name
      AND r.trigger_event = 'push' AND r.base_sha = o.head_sha
    UNION ALL
    SELECT r.id, r.head_sha, s.depth + 1
    FROM successors s CROSS JOIN original o
    JOIN runs r ON r.project_id = o.project_id AND r.ref_name = o.ref_name
      AND r.trigger_event = 'push'
    WHERE r.base_sha = s.head_sha
  ) CYCLE head_sha SET looped USING path
  SELECT s.id FROM successors s CROSS JOIN original o
  JOIN jobs j ON j.name = o.name
  JOIN runs r ON r.id = j.run_id
  WHERE j.run_id = s.id AND NOT s.looped
    AND NOT EXISTS (SELECT FROM successors WHERE head_sha = o.head_sha)
    AND j.spec_json @> '{"skip_if_newer_ready": true}'
    AND j.spec_json->>'ci_toml_step' = j.name
    AND coalesce(j.spec_json->>'when_status', 'on_success') = 'on_success'
    AND run_may_receive_secrets(r.project_id, r.trigger_event, r.ref_name,
      job_secret_names(j.kind, j.spec_json))
    AND (j.state IN ('leased', 'running', 'succeeded') OR (
      j.state = 'queued' AND r.state IN ('pending', 'running')
      AND job_queued_at(j.run_id, j.depends_on, job_step_policy(j.kind, j.spec_json),
        j.attempt, j.github_check_run_id, j.created_at, j.updated_at) IS NOT NULL
    ))
  ORDER BY s.depth DESC, s.id DESC LIMIT 1
$$;
