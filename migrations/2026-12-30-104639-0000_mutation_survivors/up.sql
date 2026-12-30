CREATE TABLE mutation_survivors (
  target_id BIGINT PRIMARY KEY REFERENCES targets (id) ON DELETE CASCADE,
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  survivors JSONB NOT NULL,
  CONSTRAINT mutation_survivors_bounded CHECK (
    jsonb_typeof(survivors) = 'array' AND jsonb_array_length(survivors) <= 100000
  )
);

CREATE INDEX mutation_survivors_job_id ON mutation_survivors (job_id);

CREATE FUNCTION check_mutation_survivor_job() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NOT EXISTS (
    SELECT FROM jobs j JOIN runs r ON r.id = j.run_id
    WHERE j.id = NEW.job_id AND j.target_id = NEW.target_id
      AND j.kind = 'mutation' AND j.state = 'succeeded' AND r.trigger_event <> 'pull_request'
  ) THEN
    RAISE EXCEPTION 'survivors require a successful non-PR mutation job of the same target'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'mutation_survivors_job';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER mutation_survivors_job
  BEFORE INSERT OR UPDATE ON mutation_survivors
  FOR EACH ROW EXECUTE FUNCTION check_mutation_survivor_job();

CREATE FUNCTION latest_mutation_shards(project BIGINT, target BIGINT, max_jobs INTEGER)
RETURNS SETOF BIGINT LANGUAGE sql STABLE AS $$
  WITH completed AS (
    SELECT j.id, j.run_id, j.target_id,
      CASE WHEN j.target_id IS NULL THEN j.name END AS fallback_name,
      j.spec_json ->> 'shard_index' AS shard,
      j.spec_json ->> 'shard_count' AS shards
    FROM jobs j JOIN runs r ON r.id = j.run_id
    WHERE r.project_id = project AND (target IS NULL OR j.target_id = target)
      AND j.kind = 'mutation' AND j.state = 'succeeded'
      AND r.trigger_event <> 'pull_request'
  ), ranked AS (
    SELECT *, first_value(shards) OVER (
      PARTITION BY target_id, fallback_name ORDER BY run_id DESC, id DESC
    ) AS current_count
    FROM completed
  )
  SELECT DISTINCT ON (target_id, fallback_name, shard) id
  FROM ranked
  WHERE shards IS NOT DISTINCT FROM current_count
  ORDER BY target_id DESC, fallback_name, shard, run_id DESC, id DESC
  LIMIT max_jobs
$$;
