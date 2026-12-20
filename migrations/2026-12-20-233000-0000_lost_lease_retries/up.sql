ALTER TABLE workers
  ADD COLUMN fallback tautology,
  ADD CONSTRAINT workers_revoked_not_fallback CHECK (
    status <> 'revoked' OR fallback IS NULL
  );

CREATE FUNCTION ci_lost_workers_valid(names TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(names) = 1
    AND cardinality(names) BETWEEN 1 AND 3
    AND array_position(names, NULL) IS NULL
    AND (
      SELECT count(*) = cardinality(names)
        FROM unnest(names) AS worker_name
       WHERE worker_name ~ '^[a-z0-9]+(-[a-z0-9]+)*$'
         AND octet_length(worker_name) <= 64
    )
$$;

ALTER TABLE jobs
  ADD COLUMN lost_on_workers TEXT[],
  ADD CONSTRAINT jobs_lost_on_workers CHECK (
    lost_on_workers IS NULL OR (
      ci_lost_workers_valid(lost_on_workers)
      AND kind NOT IN ('fuzz', 'mutation')
      AND attempt >= cardinality(lost_on_workers)
      AND (cardinality(lost_on_workers) <= 2 OR state = 'worker_lost')
    )
  );
