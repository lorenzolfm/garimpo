ALTER TABLE workers
  ADD COLUMN nix_daemon_memory_limit_mib positive_integer,
  ADD COLUMN nix_daemon_memory_room_mib positive_integer
    GENERATED ALWAYS AS (
      nix_daemon_memory_limit_mib - least(1024, nix_daemon_memory_limit_mib / 4)
    ) STORED,
  ADD CONSTRAINT workers_nix_daemon_memory_limit_bounded CHECK (
    nix_daemon_memory_limit_mib IS NULL
    OR nix_daemon_memory_limit_mib BETWEEN 512 AND 16777216
  );

CREATE INDEX job_attempt_resources_pull_request_lookup
  ON job_attempt_resources (
    project_id,
    job_name,
    required_arch,
    recorded_at DESC,
    job_id DESC,
    attempt DESC
  )
  INCLUDE (cpu_time_ms, peak_memory_mib, cpu_cores_millicores)
  WHERE outcome = 'succeeded' AND NOT is_default_branch AND NOT from_cache;

CREATE FUNCTION full_build_size(
  target_project_id BIGINT,
  target_job_name job_name,
  target_required_arch worker_arch,
  target_is_default_branch BOOLEAN,
  cutoff TIMESTAMPTZ,
  window_limit INTEGER
) RETURNS TABLE (memory_mib INTEGER, cores_millicores INTEGER) LANGUAGE sql STABLE AS $$
  WITH recent AS (
    SELECT
      r.recorded_at,
      r.job_id,
      r.attempt,
      r.cpu_time_ms,
      r.peak_memory_mib,
      r.cpu_cores_millicores
    FROM job_attempt_resources AS r
    WHERE r.project_id = target_project_id
      AND r.job_name = target_job_name
      AND r.required_arch = target_required_arch
      AND r.outcome = 'succeeded'
      AND r.is_default_branch = target_is_default_branch
      AND NOT r.from_cache
      AND r.recorded_at >= cutoff
    ORDER BY r.recorded_at DESC, r.job_id DESC, r.attempt DESC
    LIMIT window_limit * 2
  ),
  full_builds AS (
    SELECT recent.peak_memory_mib, recent.cpu_cores_millicores
    FROM recent
    WHERE recent.cpu_time_ms * 4 >= (SELECT max(busiest.cpu_time_ms) FROM recent AS busiest)
    ORDER BY recent.recorded_at DESC, recent.job_id DESC, recent.attempt DESC
    LIMIT window_limit
  )
  SELECT
    (
      array_agg(peak_memory_mib::integer ORDER BY peak_memory_mib)
        FILTER (WHERE peak_memory_mib IS NOT NULL)
    )[((count(peak_memory_mib) * 90 + 99) / 100)::integer],
    (
      array_agg(cpu_cores_millicores::integer ORDER BY cpu_cores_millicores)
        FILTER (WHERE cpu_cores_millicores IS NOT NULL)
    )[((count(cpu_cores_millicores) * 90 + 99) / 100)::integer]
  FROM full_builds
$$;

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
        on_pull_requests.memory_mib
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

CREATE FUNCTION jobs_too_large_for_nix_daemon(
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
    (SELECT max(a.peak_memory_mib) FROM job_attempt_resources AS a WHERE a.job_id = job.id)
  ) > room_mib
$$;
