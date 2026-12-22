CREATE TYPE commit_pusher AS ENUM ('person', 'bot', 'unknown');

CREATE TABLE commit_pushes (
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  head_sha git_commit NOT NULL,
  pusher commit_pusher NOT NULL,
  recorded_at TIMESTAMPTZ NOT NULL CHECK (isfinite(recorded_at)),
  PRIMARY KEY (project_id, head_sha)
);

INSERT INTO commit_pushes (project_id, head_sha, pusher, recorded_at)
SELECT DISTINCT ON (project_id, head_sha) project_id, head_sha, 'bot', created_at
FROM runs
WHERE trigger_event = 'pull_request' AND pr_sender_is_bot IS TRUE
ORDER BY project_id, head_sha, created_at, id;

INSERT INTO commit_pushes (project_id, head_sha, pusher, recorded_at)
SELECT DISTINCT ON (project_id, head_sha)
  project_id,
  head_sha,
  CASE WHEN actor LIKE '%[bot]' THEN 'bot' ELSE 'person' END::commit_pusher,
  created_at
FROM runs
WHERE trigger_event = 'push' AND ref_name LIKE 'refs/heads/%'
ORDER BY project_id, head_sha, created_at, id
ON CONFLICT DO NOTHING;

CREATE FUNCTION commit_pushes_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'the first push of a commit is immutable'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'commit_pushes_immutable';
END
$$;

CREATE TRIGGER commit_pushes_immutable BEFORE UPDATE ON commit_pushes
  FOR EACH ROW EXECUTE FUNCTION commit_pushes_immutable();

CREATE FUNCTION ci_code_projects_valid(slugs TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(slugs) IS NULL
    OR (
      array_ndims(slugs) = 1
      AND cardinality(slugs) <= 64
      AND array_position(slugs, NULL) IS NULL
      AND (
        SELECT count(*) = cardinality(slugs)
          FROM (
            SELECT DISTINCT slug
              FROM unnest(slugs) AS slug
             WHERE slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$'
               AND octet_length(slug) <= 64
          ) AS valid_slugs
      )
    )
$$;

CREATE TYPE worker_code_rule AS ENUM ('any_run', 'person_pushed', 'named_projects');

ALTER TABLE workers ADD COLUMN code_rule worker_code_rule, ADD COLUMN code_projects TEXT[];

ALTER TABLE workers DISABLE TRIGGER workers_revoked_is_terminal;
UPDATE workers SET code_rule = 'any_run';
ALTER TABLE workers ENABLE TRIGGER workers_revoked_is_terminal;

ALTER TABLE workers
  ALTER COLUMN code_rule SET NOT NULL,
  ADD CONSTRAINT workers_code_projects_only_when_named CHECK (
    (code_rule = 'named_projects') = (code_projects IS NOT NULL)
    AND (code_projects IS NULL OR ci_code_projects_valid(code_projects))
  );

ALTER TABLE pairing_tokens ADD COLUMN code_rule worker_code_rule, ADD COLUMN code_projects TEXT[];

ALTER TABLE pairing_tokens DISABLE TRIGGER pairing_tokens_immutable;
UPDATE pairing_tokens SET code_rule = 'named_projects', code_projects = '{}';
ALTER TABLE pairing_tokens ENABLE TRIGGER pairing_tokens_immutable;

ALTER TABLE pairing_tokens
  ALTER COLUMN code_rule SET NOT NULL,
  ADD CONSTRAINT pairing_tokens_code_projects_only_when_named CHECK (
    (code_rule = 'named_projects') = (code_projects IS NOT NULL)
    AND (code_projects IS NULL OR ci_code_projects_valid(code_projects))
  );

CREATE FUNCTION pairing_tokens_code_rule_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.code_rule <> OLD.code_rule
     OR NEW.code_projects IS DISTINCT FROM OLD.code_projects THEN
    RAISE EXCEPTION 'the code rule of a pairing token is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'pairing_tokens_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER pairing_tokens_code_rule_immutable BEFORE UPDATE ON pairing_tokens
  FOR EACH ROW EXECUTE FUNCTION pairing_tokens_code_rule_immutable();

CREATE FUNCTION worker_accepts_commit(
  rule worker_code_rule,
  named TEXT[],
  run_project_id BIGINT,
  run_head_sha git_commit
) RETURNS BOOLEAN LANGUAGE sql STABLE AS $$
  SELECT CASE rule
    WHEN 'any_run' THEN TRUE
    WHEN 'person_pushed' THEN EXISTS (
      SELECT 1 FROM commit_pushes
      WHERE project_id = run_project_id AND head_sha = run_head_sha AND pusher = 'person'
    )
    WHEN 'named_projects' THEN EXISTS (
      SELECT 1 FROM projects WHERE id = run_project_id AND slug = ANY (named)
    )
  END
$$;

ALTER TABLE jobs
  ADD COLUMN offered_at TIMESTAMPTZ,
  ADD COLUMN offered_to_worker_id BIGINT REFERENCES workers (id),
  ADD COLUMN placement non_empty_text,
  ADD CONSTRAINT jobs_offer_consistent CHECK (
    (offered_at IS NULL) = (offered_to_worker_id IS NULL)
    AND (
      offered_at IS NULL
      OR (isfinite(offered_at) AND state IN ('queued', 'cancelled', 'failed'))
    )
  ),
  ADD CONSTRAINT jobs_placement_has_worker CHECK (
    placement IS NULL OR (worker_id IS NOT NULL AND octet_length(placement) <= 512)
  );

CREATE INDEX jobs_offered_to_worker_idx
  ON jobs (offered_to_worker_id)
  WHERE offered_to_worker_id IS NOT NULL;

CREATE INDEX job_attempt_resources_warm_store_lookup
  ON job_attempt_resources (project_id, job_name, required_arch, recorded_at DESC)
  INCLUDE (worker_id)
  WHERE outcome = 'succeeded';
