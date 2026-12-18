ALTER TABLE workers DROP COLUMN cap_attic;

CREATE FUNCTION cache_push_branches_valid(branches TEXT[])
RETURNS BOOLEAN LANGUAGE sql IMMUTABLE STRICT AS $$
  SELECT cardinality(branches) <= 64 AND coalesce(array_ndims(branches), 1) = 1
    AND NOT EXISTS (
      SELECT FROM unnest(branches) AS branch
       WHERE branch IS NULL OR branch !~ '^[A-Za-z0-9._/-]{1,244}$'
          OR branch LIKE '-%' OR branch LIKE '%..%' OR branch LIKE '%//%'
          OR branch ~ '(^|/)[.]|([.]|[.]lock)(/|$)|^/|/$'
    )
$$;

ALTER TABLE projects ADD COLUMN cache_push_branches TEXT[]
  CHECK (cache_push_branches_valid(cache_push_branches));

CREATE TABLE nix_cache_uploads (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  lease_id non_negative_bigint NOT NULL CHECK (lease_id > 0),
  cache_id BIGINT NOT NULL REFERENCES nix_caches (id),
  nar_id BIGINT NOT NULL REFERENCES nix_cache_nars (id),
  store_hash nix_store_hash NOT NULL,
  store_path nix_store_path NOT NULL,
  deriver nix_deriver_name,
  references_basenames TEXT[] NOT NULL CHECK (nix_references_valid(references_basenames)),
  signatures TEXT[] NOT NULL CHECK (nix_signatures_valid(signatures)),
  ca nix_ca,
  PRIMARY KEY (job_id, lease_id, cache_id, store_hash),
  CHECK (substring(store_path FROM 12 FOR 32) = store_hash)
);

CREATE INDEX nix_cache_uploads_nar ON nix_cache_uploads (nar_id);

CREATE TABLE nix_cache_job_paths (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  lease_id non_negative_bigint NOT NULL CHECK (lease_id > 0),
  cache_id BIGINT NOT NULL REFERENCES nix_caches (id),
  store_hash nix_store_hash NOT NULL,
  PRIMARY KEY (job_id, lease_id, cache_id, store_hash)
);

CREATE TABLE nix_cache_pins (
  job_id BIGINT PRIMARY KEY REFERENCES jobs (id) ON DELETE CASCADE,
  lease_id non_negative_bigint NOT NULL CHECK (lease_id > 0)
);

CREATE FUNCTION pin_nix_cache_run() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO nix_cache_pins (job_id, lease_id)
  SELECT j.id, j.lease_id
    FROM jobs j JOIN projects p ON p.id = NEW.project_id
    JOIN nix_caches c ON c.name = p.cache_name
   WHERE j.run_id = NEW.id AND j.state = 'succeeded'
     AND p.enabled AND NEW.ref_name = 'refs/heads/' || p.default_branch
     AND EXISTS (
       SELECT FROM nix_cache_job_paths h JOIN nix_cache_narinfos i USING (cache_id, store_hash)
        WHERE h.job_id = j.id AND h.lease_id = j.lease_id AND h.cache_id = c.id
     )
  ON CONFLICT (job_id) DO UPDATE SET lease_id = excluded.lease_id;
  RETURN NEW;
END
$$;

CREATE TRIGGER pin_nix_cache_run AFTER UPDATE OF state ON runs
  FOR EACH ROW WHEN (NEW.state = 'succeeded' AND NEW.trigger_event = 'push')
  EXECUTE FUNCTION pin_nix_cache_run();

CREATE TABLE nix_cache_access (
  nar_id BIGINT PRIMARY KEY REFERENCES nix_cache_nars (id) ON DELETE CASCADE,
  accessed_at TIMESTAMPTZ NOT NULL CHECK (isfinite(accessed_at))
);

CREATE INDEX nix_cache_narinfos_nar ON nix_cache_narinfos (nar_id);

CREATE INDEX nix_cache_narinfos_references ON nix_cache_narinfos USING gin (references_basenames);

CREATE FUNCTION publish_nix_cache_uploads(
  completed_job BIGINT, completed_lease BIGINT, finished TIMESTAMPTZ
) RETURNS VOID LANGUAGE plpgsql AS $$
DECLARE
  target_cache BIGINT;
BEGIN
  SELECT c.id INTO target_cache
    FROM jobs j JOIN runs r ON r.id = j.run_id
    JOIN projects p ON p.id = r.project_id
    JOIN nix_caches c ON c.name = p.cache_name
   WHERE j.id = completed_job AND j.state = 'succeeded' AND j.lease_id = completed_lease
     AND j.kind IN ('step', 'nix_build', 'nix_eval')
     AND p.enabled AND r.trigger_event = 'push'
     AND (r.ref_name = 'refs/heads/' || p.default_branch OR
          r.ref_name = ANY (SELECT 'refs/heads/' || unnest(p.cache_push_branches)));

  WITH staged AS (
    DELETE FROM nix_cache_uploads
     WHERE job_id = completed_job AND lease_id = completed_lease
     RETURNING *
  )
  INSERT INTO nix_cache_narinfos (
    cache_id, nar_id, store_hash, store_path, deriver, references_basenames,
    signatures, ca, created_at
  )
  SELECT s.cache_id, s.nar_id, s.store_hash, s.store_path, s.deriver, s.references_basenames,
         s.signatures, s.ca, finished
    FROM staged s WHERE s.cache_id = target_cache
   ORDER BY s.cache_id, s.store_hash
  ON CONFLICT (cache_id, store_hash) DO NOTHING;

  DELETE FROM nix_cache_job_paths h
   WHERE h.job_id = completed_job AND h.lease_id = completed_lease
     AND NOT EXISTS (
       SELECT FROM nix_cache_narinfos i
        WHERE i.cache_id = target_cache AND i.cache_id = h.cache_id AND i.store_hash = h.store_hash
     );

  INSERT INTO nix_cache_access (nar_id, accessed_at)
  SELECT DISTINCT i.nar_id, finished
    FROM nix_cache_job_paths p
    JOIN nix_cache_narinfos i USING (cache_id, store_hash)
   WHERE p.job_id = completed_job AND p.lease_id = completed_lease
   ORDER BY i.nar_id
  ON CONFLICT (nar_id) DO UPDATE
    SET accessed_at = greatest(nix_cache_access.accessed_at, excluded.accessed_at);
END
$$;

CREATE FUNCTION prune_nix_cache(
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
       OR (j.state = 'succeeded' AND r.state = 'running')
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
    SELECT nar_id FROM reachable JOIN nix_cache_narinfos USING (cache_id, store_hash)
  ), candidates AS (
    SELECT n.id, n.file_size, coalesce(a.accessed_at, n.created_at) AS last_use,
           p.nar_id IS NOT NULL AS pinned,
           EXISTS (SELECT FROM nix_cache_narinfos i WHERE i.nar_id = n.id) AS published
      FROM nix_cache_nars n
      LEFT JOIN nix_cache_access a ON a.nar_id = n.id
      LEFT JOIN protected p ON p.nar_id = n.id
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

  WITH RECURSIVE lost(cache_id, store_path) AS (
    SELECT cache_id, store_path FROM nix_cache_narinfos WHERE nar_id = ANY(victims)
    UNION
    SELECT i.cache_id, i.store_path
      FROM lost d JOIN nix_cache_narinfos i ON i.cache_id = d.cache_id
       AND i.references_basenames @> ARRAY[substring(d.store_path FROM 12)]
  )
  DELETE FROM nix_cache_narinfos i USING lost d
   WHERE i.cache_id = d.cache_id AND i.store_path = d.store_path;

  RETURN QUERY
  WITH unused AS (
    SELECT n.id FROM nix_cache_nars n
     WHERE NOT EXISTS (SELECT FROM nix_cache_narinfos i WHERE i.nar_id = n.id)
       AND NOT EXISTS (SELECT FROM nix_cache_uploads u WHERE u.nar_id = n.id)
     ORDER BY n.id LIMIT batch_size
  )
  DELETE FROM nix_cache_nars n USING unused WHERE n.id = unused.id RETURNING n.nar_sha256;
END
$$;
