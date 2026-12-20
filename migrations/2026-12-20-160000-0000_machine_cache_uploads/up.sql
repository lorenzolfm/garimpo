CREATE TABLE nix_cache_machines (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  name ci_worker_name NOT NULL,
  public_key TEXT NOT NULL CONSTRAINT nix_cache_machines_public_key_valid CHECK (
    public_key ~ '^[A-Za-z0-9._-]{1,128}:[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]=$'
  ),
  registered_at TIMESTAMPTZ NOT NULL CHECK (isfinite(registered_at)),
  revoked_at TIMESTAMPTZ CHECK (isfinite(revoked_at) AND revoked_at >= registered_at)
);

CREATE UNIQUE INDEX nix_cache_machines_active_name
  ON nix_cache_machines (name) WHERE revoked_at IS NULL;

CREATE UNIQUE INDEX nix_cache_machines_active_key_name
  ON nix_cache_machines (split_part(public_key, ':', 1)) WHERE revoked_at IS NULL;

CREATE UNIQUE INDEX nix_cache_machines_key
  ON nix_cache_machines (split_part(public_key, ':', 2));

CREATE TABLE nix_cache_machine_paths (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  machine_id BIGINT NOT NULL REFERENCES nix_cache_machines (id),
  cache_id BIGINT NOT NULL REFERENCES nix_caches (id),
  nar_id BIGINT NOT NULL REFERENCES nix_cache_nars (id),
  store_hash nix_store_hash NOT NULL,
  store_path nix_store_path NOT NULL,
  references_basenames TEXT[] NOT NULL CHECK (nix_references_valid(references_basenames)),
  signature TEXT NOT NULL CHECK (nix_signatures_valid(ARRAY[signature])),
  created_at TIMESTAMPTZ NOT NULL CHECK (isfinite(created_at)),
  CONSTRAINT nix_cache_machine_paths_unique UNIQUE (cache_id, store_hash, machine_id),
  CHECK (substring(store_path FROM 12 FOR 32) = store_hash)
);

CREATE INDEX nix_cache_machine_paths_nar ON nix_cache_machine_paths (nar_id);

CREATE INDEX nix_cache_machine_paths_machine ON nix_cache_machine_paths (machine_id);

CREATE FUNCTION nix_cache_machine_bytes()
RETURNS BIGINT LANGUAGE sql STABLE AS $$
  SELECT coalesce(sum(n.file_size), 0)::BIGINT
    FROM nix_cache_nars n
   WHERE EXISTS (SELECT FROM nix_cache_machine_paths m WHERE m.nar_id = n.id)
     AND NOT EXISTS (SELECT FROM nix_cache_narinfos i WHERE i.nar_id = n.id)
$$;

CREATE FUNCTION prune_nix_cache_machine_paths(cutoff TIMESTAMPTZ, max_bytes BIGINT)
RETURNS BIGINT LANGUAGE sql AS $$
  WITH sized AS (
    SELECT p.id, p.created_at, m.revoked_at IS NULL AS active,
           CASE WHEN row_number() OVER (
                  PARTITION BY p.nar_id ORDER BY (m.revoked_at IS NULL) DESC, p.created_at DESC,
                                                 p.id DESC
                ) = 1
                 AND NOT EXISTS (SELECT FROM nix_cache_narinfos i WHERE i.nar_id = p.nar_id)
                THEN n.file_size ELSE 0 END AS bytes
      FROM nix_cache_machine_paths p
      JOIN nix_cache_machines m ON m.id = p.machine_id
      JOIN nix_cache_nars n ON n.id = p.nar_id
  ), ranked AS (
    SELECT id, created_at, active,
           sum(bytes) OVER (ORDER BY active DESC, created_at DESC, id DESC) AS bytes_used
      FROM sized
  ), removed AS (
    DELETE FROM nix_cache_machine_paths p USING ranked r
     WHERE p.id = r.id AND (NOT r.active OR r.created_at < cutoff OR r.bytes_used > max_bytes)
    RETURNING p.id
  )
  SELECT count(*) FROM removed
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
