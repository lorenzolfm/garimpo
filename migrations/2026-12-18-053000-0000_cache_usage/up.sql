CREATE FUNCTION nix_cache_bytes(at_time TIMESTAMPTZ)
RETURNS BIGINT LANGUAGE sql STABLE STRICT AS $$
  SELECT coalesce(sum(n.file_size), 0)::BIGINT
    FROM nix_cache_nars n
   WHERE EXISTS (SELECT FROM nix_cache_narinfos i WHERE i.nar_id = n.id)
      OR EXISTS (
        SELECT FROM nix_cache_uploads u JOIN jobs j ON j.id = u.job_id
         WHERE u.nar_id = n.id AND j.lease_id = u.lease_id
           AND j.state = 'running' AND j.lease_expires_at > at_time
      )
$$;
