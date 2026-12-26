DROP FUNCTION jobs_too_large_for_nix_daemon(INTEGER, BIGINT, TIMESTAMPTZ, INTEGER);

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
      latest.peak_memory_mib::integer AS latest_mem,
      latest.cpu_cores_millicores::integer AS latest_cores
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
  )
  SELECT COALESCE(array_agg(v.val ORDER BY c.ord, v.slot), ARRAY[]::integer[])
  FROM computed AS c
  CROSS JOIN LATERAL (
    VALUES
      (1, c.mem_p90),
      (2, c.mem_count),
      (3, c.cores_p90),
      (4, c.cores_count),
      (5, c.latest_mem),
      (6, c.latest_cores)
  ) AS v(slot, val)
$$;

DROP FUNCTION full_build_size(BIGINT, job_name, worker_arch, BOOLEAN, TIMESTAMPTZ, INTEGER);

DROP INDEX job_attempt_resources_pull_request_lookup;

ALTER TABLE workers
  DROP CONSTRAINT workers_nix_daemon_memory_limit_bounded,
  DROP COLUMN nix_daemon_memory_room_mib,
  DROP COLUMN nix_daemon_memory_limit_mib;
