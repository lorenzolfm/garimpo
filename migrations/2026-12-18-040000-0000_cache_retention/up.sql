ALTER TABLE workers DROP COLUMN cap_attic;

ALTER TABLE projects ADD COLUMN cache_push_branches TEXT[] CHECK (
  cardinality(cache_push_branches) <= 64 AND array_position(cache_push_branches, NULL) IS NULL
);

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

CREATE TABLE nix_cache_access (
  nar_id BIGINT PRIMARY KEY REFERENCES nix_cache_nars (id) ON DELETE CASCADE,
  accessed_at TIMESTAMPTZ NOT NULL CHECK (isfinite(accessed_at))
);

CREATE INDEX nix_cache_narinfos_nar ON nix_cache_narinfos (nar_id);

CREATE FUNCTION publish_nix_cache_uploads(
  completed_job BIGINT, completed_lease BIGINT, finished TIMESTAMPTZ
) RETURNS VOID LANGUAGE sql AS $$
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
    FROM staged s
    JOIN jobs j ON j.id = s.job_id
    JOIN runs r ON r.id = j.run_id
    JOIN projects p ON p.id = r.project_id
    JOIN nix_caches c ON c.id = s.cache_id AND c.name = p.cache_name
   WHERE j.state = 'succeeded' AND j.lease_id = s.lease_id
     AND p.enabled AND r.trigger_event = 'push'
     AND (r.ref_name = 'refs/heads/' || p.default_branch OR
          r.ref_name = ANY (SELECT 'refs/heads/' || unnest(p.cache_push_branches)))
   ORDER BY s.cache_id, s.store_hash
  ON CONFLICT (cache_id, store_hash) DO NOTHING;

  INSERT INTO nix_cache_access (nar_id, accessed_at)
  SELECT DISTINCT i.nar_id, finished
    FROM nix_cache_job_paths p
    JOIN nix_cache_narinfos i USING (cache_id, store_hash)
   WHERE p.job_id = completed_job AND p.lease_id = completed_lease
   ORDER BY i.nar_id
  ON CONFLICT (nar_id) DO UPDATE
    SET accessed_at = greatest(nix_cache_access.accessed_at, excluded.accessed_at)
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

  WITH latest AS (
    SELECT r.project_id, max(r.id) AS run_id
      FROM runs r JOIN projects p ON p.id = r.project_id
     WHERE r.state = 'succeeded' AND r.trigger_event = 'push'
       AND r.ref_name = 'refs/heads/' || p.default_branch
       AND EXISTS (
         SELECT FROM jobs j JOIN nix_cache_job_paths h ON h.job_id = j.id
          WHERE j.run_id = r.id AND j.state = 'succeeded' AND j.lease_id = h.lease_id
       )
     GROUP BY r.project_id
  )
  DELETE FROM nix_cache_job_paths h USING jobs j, runs r
   WHERE h.job_id = j.id AND j.run_id = r.id
     AND (j.lease_id <> h.lease_id OR NOT (
       (j.state = 'running' AND j.lease_expires_at > at_time)
       OR (j.state = 'succeeded' AND (
         r.state = 'running' OR r.id IN (SELECT run_id FROM latest)
       ))
     ));

  WITH RECURSIVE reachable(cache_id, store_hash) AS (
    SELECT cache_id, store_hash FROM nix_cache_job_paths
    UNION
    SELECT i.cache_id, left(ref, 32)::nix_store_hash
      FROM reachable h JOIN nix_cache_narinfos i USING (cache_id, store_hash)
      CROSS JOIN LATERAL unnest(i.references_basenames) ref
  ), protected AS (
    SELECT nar_id FROM nix_cache_uploads
    UNION
    SELECT nar_id FROM reachable JOIN nix_cache_narinfos USING (cache_id, store_hash)
  ), ranked AS (
    SELECT n.id, coalesce(a.accessed_at, n.created_at) AS last_use, p.nar_id IS NOT NULL AS pinned,
           sum(n.file_size) OVER (
             ORDER BY p.nar_id IS NOT NULL DESC, coalesce(a.accessed_at, n.created_at) DESC,
                      n.id DESC
           ) AS bytes_used
      FROM nix_cache_nars n
      LEFT JOIN nix_cache_access a ON a.nar_id = n.id
      LEFT JOIN protected p ON p.nar_id = n.id
  )
  SELECT ARRAY(
    SELECT id FROM ranked
     WHERE NOT pinned AND (last_use < cutoff OR bytes_used > max_bytes
       OR NOT EXISTS (SELECT FROM nix_cache_narinfos i WHERE i.nar_id = ranked.id))
     ORDER BY last_use, id LIMIT batch_size
  ) INTO victims;

  DELETE FROM nix_cache_narinfos WHERE nar_id = ANY(victims);
  RETURN QUERY DELETE FROM nix_cache_nars WHERE id = ANY(victims) RETURNING nar_sha256;
END
$$;
