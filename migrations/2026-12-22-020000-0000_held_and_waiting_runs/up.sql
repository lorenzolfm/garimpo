ALTER TYPE run_state ADD VALUE 'waiting' AFTER 'pending';
ALTER TYPE run_state ADD VALUE 'held' BEFORE 'pending';

ALTER TABLE projects ADD COLUMN hold_bot_pull_requests tautology;

ALTER TABLE runs
  ADD COLUMN waiting_micros non_negative_bigint,
  ADD COLUMN running_micros non_negative_bigint,
  ADD COLUMN held_micros non_negative_bigint,
  ADD COLUMN state_since TIMESTAMPTZ,
  ADD COLUMN released_at TIMESTAMPTZ;

ALTER TABLE runs DISABLE TRIGGER runs_state_transition;

WITH ends AS (
  SELECT id, created_at, greatest(
    created_at,
    CASE WHEN state = 'pending' THEN created_at ELSE coalesce(finished_at, now()) END
  ) AS ended_at
  FROM runs
), executing AS (
  SELECT e.id, range_agg(tstzrange(
    greatest(j.started_at, e.created_at), least(coalesce(j.finished_at, e.ended_at), e.ended_at)
  )) AS spans
  FROM ends e JOIN jobs j ON j.run_id = e.id
  WHERE j.started_at IS NOT NULL
    AND greatest(j.started_at, e.created_at)
      < least(coalesce(j.finished_at, e.ended_at), e.ended_at)
  GROUP BY e.id
), measured AS (
  SELECT e.id, e.ended_at,
    (extract(epoch FROM e.ended_at - e.created_at) * 1000000)::BIGINT AS wall,
    coalesce((
      SELECT sum(extract(epoch FROM upper(span) - lower(span)) * 1000000)
      FROM unnest(x.spans) AS span
    ), 0)::BIGINT AS running
  FROM ends e LEFT JOIN executing x ON x.id = e.id
)
UPDATE runs SET
  waiting_micros = m.wall - m.running,
  running_micros = m.running,
  held_micros = 0,
  state_since = m.ended_at
FROM measured m WHERE m.id = runs.id;

ALTER TABLE runs ENABLE TRIGGER runs_state_transition;

ALTER TABLE runs
  DROP CONSTRAINT runs_state,
  ADD CONSTRAINT runs_state CHECK (
    CASE state::text
      WHEN 'pending' THEN
        started_at IS NULL AND finished_at IS NULL AND cancel_reason IS NULL
      WHEN 'held' THEN
        started_at IS NULL AND finished_at IS NULL AND cancel_reason IS NULL
        AND trigger_event = 'pull_request' AND pr_sender_is_bot IS TRUE
        AND released_at IS NULL
      WHEN 'waiting' THEN
        started_at IS NOT NULL AND finished_at IS NULL AND cancel_reason IS NULL
      WHEN 'running' THEN
        started_at IS NOT NULL AND finished_at IS NULL AND cancel_reason IS NULL
      WHEN 'succeeded' THEN
        started_at IS NOT NULL AND finished_at IS NOT NULL AND cancel_reason IS NULL
      WHEN 'failed' THEN
        started_at IS NOT NULL AND finished_at IS NOT NULL AND cancel_reason IS NULL
      WHEN 'cancelled' THEN
        finished_at IS NOT NULL AND cancel_reason IS NOT NULL
      ELSE FALSE
    END
  ),
  ALTER COLUMN waiting_micros SET NOT NULL,
  ALTER COLUMN running_micros SET NOT NULL,
  ALTER COLUMN held_micros SET NOT NULL,
  ALTER COLUMN state_since SET NOT NULL,
  ADD CONSTRAINT runs_state_since_finite CHECK (isfinite(state_since)),
  ADD CONSTRAINT runs_released CHECK (
    released_at IS NULL OR (
      isfinite(released_at) AND trigger_event = 'pull_request' AND pr_sender_is_bot IS TRUE
    )
  );

CREATE FUNCTION runs_activity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  changed_at TIMESTAMPTZ := coalesce(NEW.finished_at, NEW.updated_at);
  elapsed BIGINT;
BEGIN
  IF TG_OP = 'INSERT' THEN
    NEW.released_at := NULL;
    NEW.held_micros := 0;
    NEW.waiting_micros := extract(
      epoch FROM coalesce(NEW.started_at, NEW.finished_at, NEW.created_at) - NEW.created_at
    ) * 1000000;
    NEW.running_micros := extract(
      epoch FROM coalesce(NEW.finished_at - NEW.started_at, interval '0')
    ) * 1000000;
    NEW.state_since := coalesce(NEW.finished_at, NEW.started_at, NEW.created_at);
    RETURN NEW;
  END IF;
  IF NEW.version > OLD.version AND NEW.state IN ('running', 'waiting') THEN
    IF EXISTS (
      SELECT FROM jobs WHERE run_id = NEW.id AND state IN ('leased', 'running', 'stopping')
    ) THEN
      NEW.state := 'running';
    ELSIF EXISTS (SELECT FROM jobs WHERE run_id = NEW.id AND state = 'queued') THEN
      NEW.state := 'waiting';
    END IF;
  END IF;
  NEW.waiting_micros := OLD.waiting_micros;
  NEW.running_micros := OLD.running_micros;
  NEW.held_micros := OLD.held_micros;
  NEW.state_since := OLD.state_since;
  NEW.released_at := OLD.released_at;
  IF NEW.state = OLD.state THEN
    RETURN NEW;
  END IF;
  changed_at := greatest(changed_at, OLD.state_since);
  elapsed := extract(epoch FROM changed_at - OLD.state_since) * 1000000;
  IF OLD.state IN ('pending', 'waiting') THEN
    NEW.waiting_micros := OLD.waiting_micros + elapsed;
  ELSIF OLD.state = 'running' THEN
    NEW.running_micros := OLD.running_micros + elapsed;
  ELSIF OLD.state = 'held' THEN
    NEW.held_micros := OLD.held_micros + elapsed;
  END IF;
  NEW.state_since := changed_at;
  IF NEW.state = 'pending' AND NEW.pr_sender_is_bot IS TRUE THEN
    NEW.released_at := changed_at;
    IF OLD.state = 'held' OR OLD.held_micros > 0 THEN
      NEW.priority := 'normal';
    END IF;
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER runs_activity BEFORE INSERT OR UPDATE ON runs
  FOR EACH ROW EXECUTE FUNCTION runs_activity();

CREATE OR REPLACE FUNCTION runs_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.project_id <> OLD.project_id
     OR NEW.public_id <> OLD.public_id
     OR NEW.trigger_event <> OLD.trigger_event
     OR NEW.ref_name <> OLD.ref_name
     OR NEW.head_sha <> OLD.head_sha
     OR NEW.base_sha IS DISTINCT FROM OLD.base_sha
     OR NEW.pr_number IS DISTINCT FROM OLD.pr_number
     OR NEW.actor <> OLD.actor
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a run identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.github_check_run_id IS NOT NULL
     AND NEW.github_check_run_id IS DISTINCT FROM OLD.github_check_run_id THEN
    RAISE EXCEPTION 'a run github_check_run_id is immutable once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.state = 'succeeded' AND NEW.state = 'succeeded' THEN
    IF NEW.started_at IS NOT DISTINCT FROM OLD.started_at
       AND NEW.finished_at IS NOT DISTINCT FROM OLD.finished_at
       AND NEW.cancel_reason IS NOT DISTINCT FROM OLD.cancel_reason
       AND NEW.updated_at >= OLD.updated_at THEN
      IF OLD.github_check_run_id IS NULL
         AND NEW.github_check_run_id IS NOT NULL
         AND NEW.version = OLD.version
         AND NEW.root_flake_has_x86_64_linux_checks
             IS NOT DISTINCT FROM OLD.root_flake_has_x86_64_linux_checks THEN
        RETURN NEW;
      END IF;
      IF OLD.root_flake_has_x86_64_linux_checks IS NULL
         AND NEW.root_flake_has_x86_64_linux_checks IS NOT NULL
         AND NEW.version - 1 = OLD.version
         AND NEW.github_check_run_id IS NOT DISTINCT FROM OLD.github_check_run_id THEN
        RETURN NEW;
      END IF;
    END IF;
    RAISE EXCEPTION 'a succeeded run is terminal and cannot be changed'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.root_flake_has_x86_64_linux_checks IS NOT NULL THEN
    NEW.root_flake_has_x86_64_linux_checks := OLD.root_flake_has_x86_64_linux_checks;
  END IF;
  IF NEW.version < OLD.version THEN
    RAISE EXCEPTION 'a run version never decreases'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a run updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.started_at IS NOT NULL AND NEW.started_at IS DISTINCT FROM OLD.started_at THEN
    RAISE EXCEPTION 'a run started_at is immutable once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.state = NEW.state THEN
    IF OLD.state IN ('failed', 'cancelled')
       AND (
         NEW.finished_at IS DISTINCT FROM OLD.finished_at
         OR NEW.cancel_reason IS DISTINCT FROM OLD.cancel_reason
       ) THEN
      RAISE EXCEPTION 'a finished run cannot change finished_at or cancel_reason in place'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.version <= OLD.version THEN
    RAISE EXCEPTION 'a run state transition must increment version'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF (OLD.state = 'pending' AND NEW.state IN ('running', 'waiting', 'held', 'cancelled'))
     OR (OLD.state = 'held' AND NEW.state IN ('pending', 'cancelled'))
     OR (OLD.state IN ('running', 'waiting')
         AND NEW.state IN ('running', 'waiting', 'succeeded', 'failed', 'cancelled'))
     OR (OLD.state = 'succeeded' AND NEW.state IN ('running', 'waiting')
         AND EXISTS (SELECT FROM jobs WHERE run_id = OLD.id AND state = 'queued'))
     OR (OLD.state = 'failed' AND NEW.state IN ('running', 'waiting'))
     OR (OLD.state = 'cancelled' AND OLD.started_at IS NULL AND NEW.state = 'pending')
     OR (OLD.state = 'cancelled' AND OLD.started_at IS NOT NULL
         AND NEW.state IN ('running', 'waiting')) THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid run state transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
END
$$;

CREATE OR REPLACE FUNCTION job_queued_at(
  parent_run BIGINT, dependencies TEXT[], policy JSONB, attempts non_negative_smallint,
  check_id positive_bigint, created TIMESTAMPTZ, updated TIMESTAMPTZ
) RETURNS TIMESTAMPTZ LANGUAGE sql STABLE AS $$
  SELECT CASE
    WHEN cardinality(dependencies) = 0 THEN base
    ELSE (
      SELECT greatest(base, max(j.finished_at))
      FROM jobs AS j
      WHERE j.run_id = parent_run
        AND j.name = ANY(dependencies)
        AND j.finished_at IS NOT NULL
      HAVING count(*) = cardinality(dependencies)
        AND CASE policy->>'when_status'
          WHEN 'always' THEN TRUE
          WHEN 'on_failure' THEN bool_or(
            j.condition_skipped IS NULL AND j.state <> 'succeeded'
            AND NOT (
              j.state IN ('failed', 'timed_out')
              AND coalesce(job_step_policy(j.kind, j.spec_json)->'allow_failure' = 'true', FALSE)
            )
          )
          ELSE bool_and(
            j.state = 'succeeded' OR (
              j.state IN ('failed', 'timed_out')
              AND coalesce(job_step_policy(j.kind, j.spec_json)->'allow_failure' = 'true', FALSE)
            )
          )
        END
    )
  END
  FROM (
    SELECT greatest(
      CASE WHEN attempts = 0 AND check_id IS NOT NULL THEN created ELSE updated END,
      (SELECT released_at FROM runs WHERE id = parent_run)
    ) AS base
  ) AS queued
$$;

CREATE OR REPLACE FUNCTION ready_successor(
  candidate BIGINT
) RETURNS BIGINT LANGUAGE sql STABLE AS $$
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
      j.state = 'queued' AND r.state NOT IN ('succeeded', 'failed', 'cancelled')
      AND run_may_receive_secrets(r.project_id, r.trigger_event, r.ref_name,
        job_secret_names(j.kind, j.spec_json))
      AND coalesce(j.spec_json->>'when_status', 'on_success') <> 'on_failure'
      AND job_queued_at(j.run_id, j.depends_on, '{}'::jsonb,
        j.attempt, j.github_check_run_id, j.created_at, j.updated_at) IS NOT NULL
    ))
  ORDER BY s.depth DESC, s.id DESC LIMIT 1
$$;

CREATE OR REPLACE FUNCTION prune_nix_cache(
  at_time TIMESTAMPTZ, cutoff TIMESTAMPTZ, max_bytes BIGINT, batch_size INTEGER
) RETURNS SETOF sha256 LANGUAGE plpgsql AS $$
DECLARE
  victims BIGINT[];
BEGIN
  DELETE FROM nix_cache_uploads u USING jobs j
   WHERE u.job_id = j.id AND (j.lease_id <> u.lease_id OR j.state <> 'running'
                              OR j.lease_expires_at <= at_time);

  WITH pinned_runs AS (
    SELECT pin.job_id, r.id AS run_id, max(r.id) OVER (PARTITION BY r.project_id) AS latest
      FROM nix_cache_pins pin JOIN jobs j ON j.id = pin.job_id
      JOIN runs r ON r.id = j.run_id JOIN projects p ON p.id = r.project_id
      JOIN nix_caches c ON c.name = p.cache_name
     WHERE r.ref_name = 'refs/heads/' || p.default_branch
       AND EXISTS (
         SELECT FROM nix_cache_job_paths h
          WHERE h.job_id = pin.job_id AND h.lease_id = pin.lease_id AND h.cache_id = c.id
       )
  )
  DELETE FROM nix_cache_pins pin
   WHERE NOT EXISTS (
     SELECT FROM pinned_runs r WHERE pin.job_id = r.job_id AND r.run_id = r.latest
   );

  DELETE FROM nix_cache_job_paths h USING jobs j, runs r
   WHERE h.job_id = j.id AND j.run_id = r.id
     AND NOT EXISTS (
       SELECT FROM nix_cache_pins pin WHERE pin.job_id = h.job_id AND pin.lease_id = h.lease_id
     )
     AND NOT (j.lease_id = h.lease_id AND (
       (j.state = 'running' AND j.lease_expires_at > at_time)
       OR (j.state = 'succeeded' AND r.state NOT IN ('succeeded', 'failed', 'cancelled'))
     ));

  WITH RECURSIVE reachable(cache_id, store_hash) AS (
    SELECT cache_id, store_hash FROM nix_cache_job_paths
    UNION
    SELECT u.cache_id, left(ref, 32)::nix_store_hash
      FROM nix_cache_uploads u CROSS JOIN LATERAL unnest(u.references_basenames) ref
    UNION
    SELECT i.cache_id, left(ref, 32)::nix_store_hash
      FROM reachable h JOIN nix_cache_narinfos i USING (cache_id, store_hash)
      CROSS JOIN LATERAL unnest(i.references_basenames) ref
  ), protected AS (
    SELECT nar_id FROM nix_cache_uploads
    UNION
    SELECT i.nar_id FROM reachable JOIN nix_cache_narinfos i USING (cache_id, store_hash)
     WHERE NOT EXISTS (SELECT FROM nix_cache_upstream_paths up WHERE up.narinfo_id = i.id)
  ), published AS (
    SELECT i.nar_id, count(up.narinfo_id) = count(*) AS upstream
      FROM nix_cache_narinfos i LEFT JOIN nix_cache_upstream_paths up ON up.narinfo_id = i.id
     GROUP BY i.nar_id
  ), candidates AS (
    SELECT n.id, n.file_size,
           CASE WHEN i.upstream THEN n.created_at
                ELSE coalesce(a.accessed_at, n.created_at) END AS last_use,
           p.nar_id IS NOT NULL AS pinned,
           i.nar_id IS NOT NULL AS published
      FROM nix_cache_nars n
      LEFT JOIN published i ON i.nar_id = n.id
      LEFT JOIN nix_cache_access a ON a.nar_id = n.id
      LEFT JOIN protected p ON p.nar_id = n.id
     WHERE i.nar_id IS NOT NULL OR p.nar_id IS NOT NULL
        OR NOT EXISTS (SELECT FROM nix_cache_machine_paths m WHERE m.nar_id = n.id)
  ), ranked AS (
    SELECT id, last_use, pinned, published,
           sum(file_size) FILTER (WHERE published OR pinned) OVER (
             ORDER BY pinned DESC, last_use DESC, id DESC
           ) AS bytes_used
      FROM candidates
  )
  SELECT ARRAY(
    SELECT id FROM ranked
     WHERE NOT pinned AND (NOT published OR last_use < cutoff OR bytes_used > max_bytes)
     ORDER BY published, last_use, id LIMIT batch_size
  ) INTO victims;

  IF cardinality(victims) = 0 THEN
    RETURN;
  END IF;

  WITH RECURSIVE lost(id, cache_id, store_path) AS (
    SELECT id, cache_id, store_path FROM nix_cache_narinfos WHERE nar_id = ANY(victims)
    UNION
    SELECT i.id, i.cache_id, i.store_path
      FROM lost d JOIN nix_cache_narinfos i ON i.cache_id = d.cache_id
       AND i.references_basenames @> ARRAY[substring(d.store_path FROM 12)]
     WHERE NOT EXISTS (SELECT FROM nix_cache_upstream_paths up WHERE up.narinfo_id = d.id)
  )
  DELETE FROM nix_cache_narinfos i USING lost d WHERE i.id = d.id;

  RETURN QUERY
  WITH unused AS (
    SELECT n.id FROM nix_cache_nars n
     WHERE NOT EXISTS (SELECT FROM nix_cache_narinfos i WHERE i.nar_id = n.id)
       AND NOT EXISTS (SELECT FROM nix_cache_uploads u WHERE u.nar_id = n.id)
       AND NOT EXISTS (SELECT FROM nix_cache_machine_paths m WHERE m.nar_id = n.id)
     ORDER BY n.id LIMIT batch_size
  )
  DELETE FROM nix_cache_nars n USING unused WHERE n.id = unused.id RETURNING n.nar_sha256;
END
$$;

DROP INDEX runs_active_by_project_ref;

CREATE INDEX runs_active_by_project_ref
  ON runs (project_id, ref_name, id) WHERE state NOT IN ('succeeded', 'failed', 'cancelled');
