CREATE FUNCTION nix_upstream_keys_valid(cache_name TEXT, keys TEXT[])
RETURNS BOOLEAN LANGUAGE sql IMMUTABLE STRICT AS $$
  SELECT cardinality(keys) <= 8 AND coalesce(array_ndims(keys), 1) = 1
    AND NOT EXISTS (
      SELECT FROM unnest(keys) AS key
       WHERE key IS NULL
          OR key !~ '^[!-9;-~]{1,128}:[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]=$'
          OR split_part(key, ':', 1) = cache_name
    )
    AND (
      SELECT count(DISTINCT split_part(key, ':', 1)) = cardinality(keys) FROM unnest(keys) AS key
    )
$$;

ALTER TABLE nix_caches
  ADD COLUMN upstream_public_keys TEXT[],
  ADD CONSTRAINT nix_caches_upstream_public_keys_valid
    CHECK (nix_upstream_keys_valid(name, upstream_public_keys));

CREATE TABLE nix_cache_upstream_paths (
  narinfo_id BIGINT PRIMARY KEY REFERENCES nix_cache_narinfos (id) ON DELETE CASCADE
);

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
     ORDER BY n.id LIMIT batch_size
  )
  DELETE FROM nix_cache_nars n USING unused WHERE n.id = unused.id RETURNING n.nar_sha256;
END
$$;
