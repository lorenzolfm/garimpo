ALTER TABLE jobs
  ADD COLUMN replaced_by_run_id BIGINT REFERENCES runs(id),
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
        OR replaced_by_run_id IS NOT NULL
      )
    )
  );

CREATE INDEX runs_push_successors ON runs(project_id, ref_name, base_sha)
  WHERE trigger_event = 'push' AND webhook_role IS DISTINCT FROM 'independent';

CREATE FUNCTION ready_successor(candidate BIGINT) RETURNS BIGINT LANGUAGE sql STABLE AS $$
  WITH RECURSIVE pushes AS NOT MATERIALIZED (
    SELECT id, project_id, ref_name, head_sha, base_sha, state, trigger_event FROM runs
    WHERE trigger_event = 'push' AND webhook_role IS DISTINCT FROM 'independent'
  ), original AS (
    SELECT r.id, r.project_id, r.ref_name, r.head_sha, j.name,
      h.head_sha AS reset_tip, h.previous_sha AS reset_from
    FROM jobs j JOIN pushes r ON r.id = j.run_id JOIN projects p ON p.id = r.project_id
    LEFT JOIN github_ref_heads h ON h.project_id = r.project_id AND h.ref_name = r.ref_name
      AND h.previous_sha IS NOT NULL AND EXISTS (
        SELECT FROM pushes tip WHERE tip.project_id = h.project_id AND tip.ref_name = h.ref_name
          AND tip.head_sha = h.head_sha
          AND tip.base_sha IS DISTINCT FROM h.previous_sha
      )
    WHERE j.id = candidate AND j.state = 'queued'
      AND cardinality(job_secret_names(j.kind, j.spec_json)) > 0
      AND r.ref_name = 'refs/heads/' || p.default_branch
      AND j.spec_json @> '{"skip_if_newer_ready": true}'
      AND j.spec_json->>'ci_toml_step' = j.name
  ), history AS (
    SELECT id, head_sha, 0 AS depth FROM original
    UNION
    SELECT r.id, r.head_sha, s.depth + 1
    FROM history s CROSS JOIN original o
    CROSS JOIN LATERAL (
      SELECT id, head_sha FROM pushes
      WHERE project_id = o.project_id AND ref_name = o.ref_name
        AND s.head_sha IS DISTINCT FROM o.reset_from AND base_sha = s.head_sha
      UNION ALL
      SELECT id, head_sha FROM pushes
      WHERE project_id = o.project_id AND ref_name = o.ref_name
        AND s.head_sha = o.reset_from AND head_sha = o.reset_tip
    ) r
    WHERE s.head_sha IS DISTINCT FROM o.reset_tip
      AND (s.depth = 0 OR s.head_sha <> o.head_sha)
  ), successors AS MATERIALIZED (
    SELECT * FROM history LIMIT 4097
  )
  SELECT s.id FROM successors s CROSS JOIN original o
  JOIN jobs j ON j.name = o.name
  JOIN pushes r ON r.id = j.run_id
  WHERE j.run_id = s.id AND s.depth > 0
    AND (SELECT count(*) FROM successors) <= 4096
    AND NOT EXISTS (SELECT FROM successors WHERE depth > 0 AND head_sha = o.head_sha)
    AND j.spec_json @> '{"skip_if_newer_ready": true}'
    AND j.spec_json->>'ci_toml_step' = j.name
    AND cardinality(job_secret_names(j.kind, j.spec_json)) > 0
    AND (j.state IN ('leased', 'running', 'succeeded') OR (
      j.state = 'queued' AND r.state IN ('pending', 'running')
      AND run_may_receive_secrets(r.project_id, r.trigger_event, r.ref_name,
        job_secret_names(j.kind, j.spec_json))
      AND coalesce(j.spec_json->>'when_status', 'on_success') <> 'on_failure'
      AND job_queued_at(j.run_id, j.depends_on, '{}'::jsonb,
        j.attempt, j.github_check_run_id, j.created_at, j.updated_at) IS NOT NULL
    ))
  ORDER BY s.depth DESC, s.id DESC LIMIT 1
$$;

CREATE FUNCTION jobs_check_replacement() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND OLD.replaced_by_run_id IS NOT NULL THEN
    IF NEW.state = 'queued' AND NEW.replaced_by_run_id IS NULL THEN
      RETURN NEW;
    END IF;
  ELSIF TG_OP = 'UPDATE' AND OLD.state = 'queued'
    AND NEW.replaced_by_run_id IS NOT NULL
    AND NEW.replaced_by_run_id = ready_successor(OLD.id) THEN
    RETURN NEW;
  ELSIF NEW.replaced_by_run_id IS NULL THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'only a ready successor can replace a queued deploy'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_check_replacement';
END
$$;

CREATE TRIGGER jobs_check_replacement BEFORE INSERT OR UPDATE OF replaced_by_run_id ON jobs
  FOR EACH ROW EXECUTE FUNCTION jobs_check_replacement();
