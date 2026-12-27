CREATE TYPE pull_request_author_count AS (
  project_slug ci_slug,
  author pull_request_author,
  state pull_request_state,
  pull_requests positive_bigint
);

CREATE FUNCTION count_pull_requests_by_author_batch(
  projects_max positive_integer,
  top_authors_max positive_integer,
  other_author pull_request_author
) RETURNS SETOF pull_request_author_count LANGUAGE plpgsql STABLE AS $$
DECLARE
  synced_ids BIGINT[];
BEGIN
  IF projects_max IS NULL OR top_authors_max IS NULL OR other_author IS NULL THEN
    RAISE EXCEPTION 'count_pull_requests_by_author_batch arguments must not be null'
      USING ERRCODE = 'null_value_not_allowed';
  END IF;

  SELECT array_agg(limited.id) INTO synced_ids
  FROM (
    SELECT p.id
    FROM projects AS p
    INNER JOIN project_pull_request_syncs AS s ON s.project_id = p.id
    WHERE p.enabled = TRUE
    ORDER BY p.slug ASC
    LIMIT projects_max::bigint + 1
  ) AS limited;

  IF synced_ids IS NULL THEN
    RETURN;
  END IF;

  IF cardinality(synced_ids) > projects_max THEN
    RAISE EXCEPTION 'enabled synced projects exceed limit %', projects_max
      USING ERRCODE = 'program_limit_exceeded';
  END IF;

  RETURN QUERY
  WITH author_state_counts AS (
    SELECT
      p.id AS project_id,
      p.slug AS project_slug,
      pr.author,
      pr.state,
      count(*)::bigint AS pull_requests
    FROM projects AS p
    INNER JOIN project_pull_requests AS pr ON pr.project_id = p.id
    WHERE p.id = ANY(synced_ids)
    GROUP BY p.id, p.slug, pr.author, pr.state
  ),
  ranked_authors AS (
    SELECT
      project_id,
      author,
      row_number() OVER (
        PARTITION BY project_id
        ORDER BY sum(pull_requests) DESC, author ASC
      ) AS author_rank
    FROM author_state_counts
    GROUP BY project_id, author
  ),
  bucketed AS (
    SELECT
      asc_rows.project_slug,
      CASE
        WHEN ra.author_rank <= top_authors_max AND asc_rows.author <> other_author
          THEN asc_rows.author
        ELSE NULL::pull_request_author
      END AS author,
      asc_rows.state,
      sum(asc_rows.pull_requests)::bigint::positive_bigint AS pull_requests
    FROM author_state_counts AS asc_rows
    INNER JOIN ranked_authors AS ra
      ON ra.project_id = asc_rows.project_id
      AND ra.author = asc_rows.author
    GROUP BY
      asc_rows.project_slug,
      CASE
        WHEN ra.author_rank <= top_authors_max AND asc_rows.author <> other_author
          THEN asc_rows.author
        ELSE NULL::pull_request_author
      END,
      asc_rows.state
  )
  SELECT
    bucketed.project_slug,
    bucketed.author,
    bucketed.state,
    bucketed.pull_requests
  FROM bucketed
  ORDER BY
    bucketed.project_slug ASC,
    bucketed.author ASC NULLS LAST,
    bucketed.state ASC;
END
$$;
