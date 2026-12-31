CREATE INDEX sentinel_findings_by_project_slug
  ON sentinel_findings (
    (evidence_json ->> 'project_slug'),
    severity DESC,
    first_seen ASC,
    fingerprint ASC
  )
  WHERE state IN ('held', 'open');

CREATE TYPE due_project_finding AS (
  project_id BIGINT,
  fingerprint sentinel_fingerprint,
  first_seen TIMESTAMPTZ,
  severity sentinel_severity
);

CREATE FUNCTION list_findings_never_analyzed_for_projects(
  target_project_ids BIGINT[],
  target_project_slugs ci_slug[],
  target_cutoffs TIMESTAMPTZ[],
  per_project_limit positive_integer
) RETURNS SETOF due_project_finding LANGUAGE plpgsql STABLE AS $$
BEGIN
  IF target_project_ids IS NULL
    OR target_project_slugs IS NULL
    OR target_cutoffs IS NULL
    OR per_project_limit IS NULL
  THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects arguments must not be null'
      USING ERRCODE = 'null_value_not_allowed';
  END IF;

  IF coalesce(array_ndims(target_project_ids), 1) <> 1
    OR coalesce(array_ndims(target_project_slugs), 1) <> 1
    OR coalesce(array_ndims(target_cutoffs), 1) <> 1
  THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects arrays must be one-dimensional'
      USING ERRCODE = 'array_subscript_error';
  END IF;

  IF cardinality(target_project_ids) <> cardinality(target_project_slugs)
    OR cardinality(target_project_ids) <> cardinality(target_cutoffs)
  THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects arrays must have equal length'
      USING ERRCODE = 'array_subscript_error';
  END IF;

  IF array_position(target_project_ids, NULL::bigint) IS NOT NULL
    OR array_position(target_project_slugs, NULL::ci_slug) IS NOT NULL
    OR array_position(target_cutoffs, NULL::timestamptz) IS NOT NULL
  THEN
    RAISE EXCEPTION
      'list_findings_never_analyzed_for_projects arrays must not contain null elements'
      USING ERRCODE = 'null_value_not_allowed';
  END IF;

  IF EXISTS (
    SELECT 1 FROM unnest(target_cutoffs) AS c(at) WHERE NOT isfinite(c.at)
  ) THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects cutoffs must be finite'
      USING ERRCODE = 'invalid_parameter_value';
  END IF;

  IF (SELECT count(DISTINCT id) FROM unnest(target_project_ids) AS t(id))
      <> cardinality(target_project_ids)
    OR (SELECT count(DISTINCT slug) FROM unnest(target_project_slugs) AS t(slug))
      <> cardinality(target_project_slugs)
  THEN
    RAISE EXCEPTION 'list_findings_never_analyzed_for_projects targets must be unique'
      USING ERRCODE = 'invalid_parameter_value';
  END IF;

  RETURN QUERY
  WITH targets AS (
    SELECT project_id, project_slug, cutoff
    FROM unnest(target_project_ids, target_project_slugs, target_cutoffs)
      AS t(project_id, project_slug, cutoff)
  )
  SELECT
    t.project_id,
    f.fingerprint,
    f.first_seen,
    f.severity
  FROM targets AS t
  CROSS JOIN LATERAL (
    SELECT sf.fingerprint, sf.first_seen, sf.severity
    FROM sentinel_findings AS sf
    WHERE (sf.evidence_json ->> 'project_slug') = t.project_slug::text
      AND sf.first_seen >= t.cutoff
      AND sf.state IN ('held', 'open')
      AND NOT EXISTS (
        SELECT 1
        FROM analyses AS a
        WHERE a.finding_fingerprint = sf.fingerprint
      )
    ORDER BY sf.severity DESC, sf.first_seen ASC, sf.fingerprint ASC
    LIMIT per_project_limit
  ) AS f
  ORDER BY f.severity DESC, f.first_seen ASC, f.fingerprint ASC;
END
$$;
