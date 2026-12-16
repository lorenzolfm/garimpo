CREATE FUNCTION ci_github_actors_valid(logins TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(logins) IS NULL
    OR (
      array_ndims(logins) = 1
      AND cardinality(logins) <= 64
      AND array_position(logins, NULL) IS NULL
      AND (
        SELECT count(*) = cardinality(logins)
          FROM (
            SELECT DISTINCT login
              FROM unnest(logins) AS login
             WHERE login ~ '^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?(\[bot\])?$'
               AND login NOT LIKE '%--%'
          ) AS valid_logins
      )
    )
$$;

ALTER TABLE projects DROP CONSTRAINT projects_trusted_authors_valid;

ALTER TABLE projects ADD CONSTRAINT projects_trusted_authors_valid
  CHECK (ci_github_actors_valid(trusted_authors));

DROP FUNCTION ci_github_logins_valid(TEXT[]);
