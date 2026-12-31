CREATE TABLE job_daemon_leases (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
  lease_id non_negative_bigint NOT NULL CHECK (lease_id > 0),
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  job_name job_name NOT NULL,
  required_arch worker_arch NOT NULL,
  worker_name ci_worker_name NOT NULL,
  limit_mib positive_integer NOT NULL CHECK (limit_mib BETWEEN 512 AND 16777216),
  shared BOOLEAN NOT NULL,
  killed_at TIMESTAMPTZ CHECK (isfinite(killed_at)),
  PRIMARY KEY (job_id, lease_id)
);

CREATE INDEX job_daemon_leases_kills
  ON job_daemon_leases (project_id, job_name, required_arch, killed_at DESC)
  WHERE killed_at IS NOT NULL;

CREATE OR REPLACE FUNCTION expected_job_sizes_batch(
  target_project_ids BIGINT[],
  target_job_names job_name[],
  target_required_arches worker_arch[],
  cutoff TIMESTAMPTZ,
  window_limit INTEGER
) RETURNS INTEGER[] LANGUAGE sql STABLE AS $$
  WITH keys AS (
    SELECT project_id, job_name, required_arch, ord
    FROM unnest(target_project_ids, target_job_names, target_required_arches)
      WITH ORDINALITY AS t(project_id, job_name, required_arch, ord)
  ),
  computed AS (
    SELECT
      k.ord,
      baseline.mem_p90,
      baseline.mem_count,
      baseline.cores_p90,
      baseline.cores_count,
      greatest(
        latest.peak_memory_mib::integer,
        on_default.memory_mib,
        on_pull_requests.memory_mib,
        (
          SELECT max(d.limit_mib) FROM job_daemon_leases AS d
          WHERE d.project_id = k.project_id AND d.job_name = k.job_name
            AND d.required_arch = k.required_arch AND NOT d.shared AND d.killed_at >= cutoff
        )
      ) AS mem_floor,
      greatest(
        latest.cpu_cores_millicores::integer,
        on_default.cores_millicores,
        on_pull_requests.cores_millicores
      ) AS cores_floor
    FROM keys AS k
    LEFT JOIN LATERAL (
      SELECT
        (
          array_agg(s.peak_memory_mib::integer ORDER BY s.peak_memory_mib)
            FILTER (WHERE s.peak_memory_mib IS NOT NULL)
        )[((count(s.peak_memory_mib) * 90 + 99) / 100)::integer] AS mem_p90,
        count(s.peak_memory_mib)::integer AS mem_count,
        (
          array_agg(s.cpu_cores_millicores::integer ORDER BY s.cpu_cores_millicores)
            FILTER (WHERE s.cpu_cores_millicores IS NOT NULL)
        )[((count(s.cpu_cores_millicores) * 90 + 99) / 100)::integer] AS cores_p90,
        count(s.cpu_cores_millicores)::integer AS cores_count
      FROM (
        SELECT r.peak_memory_mib, r.cpu_cores_millicores
        FROM job_attempt_resources AS r
        WHERE r.project_id = k.project_id
          AND r.job_name = k.job_name
          AND r.required_arch = k.required_arch
          AND r.outcome = 'succeeded'
          AND r.is_default_branch
          AND NOT r.from_cache
          AND r.recorded_at >= cutoff
        ORDER BY r.recorded_at DESC, r.job_id DESC, r.attempt DESC
        LIMIT window_limit
      ) AS s
    ) AS baseline ON TRUE
    LEFT JOIN LATERAL (
      SELECT r.peak_memory_mib, r.cpu_cores_millicores
      FROM job_attempt_resources AS r
      WHERE r.project_id = k.project_id
        AND r.job_name = k.job_name
        AND r.required_arch = k.required_arch
        AND r.is_default_branch
        AND NOT r.from_cache
        AND r.recorded_at >= cutoff
      ORDER BY r.recorded_at DESC, r.job_id DESC, r.attempt DESC
      LIMIT 1
    ) AS latest ON TRUE
    LEFT JOIN LATERAL full_build_size(
      k.project_id, k.job_name, k.required_arch, TRUE, cutoff, window_limit
    ) AS on_default ON TRUE
    LEFT JOIN LATERAL full_build_size(
      k.project_id, k.job_name, k.required_arch, FALSE, cutoff, window_limit
    ) AS on_pull_requests ON TRUE
  )
  SELECT COALESCE(array_agg(v.val ORDER BY c.ord, v.slot), ARRAY[]::integer[])
  FROM computed AS c
  CROSS JOIN LATERAL (
    VALUES
      (1, c.mem_p90),
      (2, c.mem_count),
      (3, c.cores_p90),
      (4, c.cores_count),
      (5, c.mem_floor),
      (6, c.cores_floor)
  ) AS v(slot, val)
$$;

CREATE OR REPLACE FUNCTION jobs_too_large_for_nix_daemon(
  room_mib INTEGER, only_job_id BIGINT, cutoff TIMESTAMPTZ, window_limit INTEGER
) RETURNS BIGINT[] LANGUAGE sql STABLE AS $$
  WITH checks AS MATERIALIZED (
    SELECT r.project_id, j.name, j.required_arch, array_agg(j.id) AS job_ids
    FROM jobs AS j JOIN runs AS r ON r.id = j.run_id
    WHERE room_mib IS NOT NULL
      AND (only_job_id IS NULL OR j.id = only_job_id)
      AND j.state = 'queued'
      AND (
        j.kind = 'step'
        OR (
          j.kind = 'nix_build'
          AND (
            j.require_build_slot IS NOT NULL
            OR coalesce(j.spec_json->>'cache_status' NOT IN ('local', 'cached'), TRUE)
            OR coalesce(j.spec_json->>'rebuild' = 'true', FALSE)
          )
        )
      )
    GROUP BY r.project_id, j.name, j.required_arch
  ), sized AS MATERIALIZED (
    SELECT checks.job_ids, greatest(size.expected[1], size.expected[5]) AS memory_mib
    FROM checks CROSS JOIN LATERAL expected_job_sizes_batch(
      ARRAY[checks.project_id],
      ARRAY[checks.name],
      ARRAY[checks.required_arch],
      cutoff,
      window_limit
    ) AS size (expected)
  )
  SELECT array_agg(job.id)
  FROM sized CROSS JOIN LATERAL unnest(sized.job_ids) AS job (id)
  WHERE greatest(
    sized.memory_mib,
    (SELECT max(d.limit_mib) FROM job_daemon_leases AS d
     WHERE d.job_id = job.id AND d.shared AND d.killed_at >= cutoff),
    (SELECT max(a.peak_memory_mib) FROM job_attempt_resources AS a WHERE a.job_id = job.id)
  ) > room_mib
$$;
