CREATE FUNCTION count_pull_requests_by_author_batch(
  projects_max INTEGER,
  top_authors_max INTEGER,
  other_author TEXT
) RETURNS JSONB LANGUAGE sql STABLE AS $$
  WITH synced_projects AS (
    SELECT p.id, p.slug
    FROM projects AS p
    INNER JOIN project_pull_request_syncs AS s ON s.project_id = p.id
    WHERE p.enabled = TRUE
    ORDER BY p.slug ASC
    LIMIT projects_max
  ),
  author_state_counts AS (
    SELECT
      sp.id AS project_id,
      sp.slug AS project_slug,
      pr.author,
      pr.state,
      count(*)::bigint AS pull_requests
    FROM synced_projects AS sp
    INNER JOIN project_pull_requests AS pr ON pr.project_id = sp.id
    GROUP BY sp.id, sp.slug, pr.author, pr.state
  ),
  ranked_authors AS (
    SELECT
      project_id,
      project_slug,
      author,
      row_number() OVER (
        PARTITION BY project_id
        ORDER BY sum(pull_requests) DESC, author ASC
      ) AS author_rank
    FROM author_state_counts
    GROUP BY project_id, project_slug, author
  ),
  bucketed AS (
    SELECT
      asc_rows.project_slug,
      CASE
        WHEN ra.author_rank <= top_authors_max AND asc_rows.author <> other_author
          THEN asc_rows.author::text
        ELSE other_author
      END AS author,
      asc_rows.state::text AS state,
      sum(asc_rows.pull_requests)::bigint AS pull_requests
    FROM author_state_counts AS asc_rows
    INNER JOIN ranked_authors AS ra
      ON ra.project_id = asc_rows.project_id
      AND ra.author = asc_rows.author
    GROUP BY
      asc_rows.project_slug,
      CASE
        WHEN ra.author_rank <= top_authors_max AND asc_rows.author <> other_author
          THEN asc_rows.author::text
        ELSE other_author
      END,
      asc_rows.state
  )
  SELECT COALESCE(
    jsonb_agg(
      jsonb_build_object(
        'project_slug', project_slug,
        'author', author,
        'state', state,
        'pull_requests', pull_requests
      )
      ORDER BY project_slug ASC, author ASC, state ASC
    ),
    '[]'::jsonb
  )
  FROM bucketed
$$;
