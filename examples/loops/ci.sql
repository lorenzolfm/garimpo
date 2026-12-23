CREATE TEMPORARY TABLE panfold_runs AS
SELECT
  n,
  format('0198c000-0000-7000-8000-%s', lpad(n::text, 12, '0')) AS public_id,
  now() - (26 - n) * INTERVAL '7 hours' AS created_at,
  CASE WHEN n IN (6, 13, 21) THEN n - 1 ELSE n END AS commit_of,
  n IN (6, 13, 21) AS is_again,
  n IN (5, 12, 20) AS is_flaky,
  n = 15 AS is_broken,
  CASE WHEN n IN (9, 17) THEN 95 ELSE 760 + (n * 37) % 90 END AS image_seconds
FROM generate_series(1, 24) AS n;

INSERT INTO runs (
  public_id, project_id, trigger_event, ref_name, head_sha, actor, state, version,
  created_at, started_at, finished_at, updated_at
)
SELECT
  s.public_id::uuid, p.id,
  (CASE WHEN s.is_again THEN 'manual' ELSE 'push' END)::run_trigger_event,
  'refs/heads/main', md5(s.commit_of::text) || '00000000', 'dana',
  (CASE WHEN s.is_flaky OR s.is_broken THEN 'failed' ELSE 'succeeded' END)::run_state, 1,
  s.created_at, s.created_at + INTERVAL '4 seconds',
  s.created_at + (s.image_seconds + 275) * INTERVAL '1 second',
  s.created_at + (s.image_seconds + 275) * INTERVAL '1 second'
FROM panfold_runs AS s
CROSS JOIN projects AS p
WHERE p.slug = 'panfold';

CREATE TEMPORARY TABLE panfold_jobs AS
SELECT
  s.n, j.k, j.name, j.depends_on,
  format('0198c000-0001-7000-8000-%s', lpad((s.n * 10 + j.k)::text, 12, '0')) AS public_id,
  s.public_id AS run_public_id,
  j.name = 'test' AND (s.is_flaky OR s.is_broken) AS has_failed,
  s.created_at,
  s.created_at + INTERVAL '5 seconds'
    + CASE WHEN j.name = 'test' THEN s.image_seconds ELSE 0 END * INTERVAL '1 second'
    AS started_at,
  CASE j.name WHEN 'image' THEN s.image_seconds ELSE j.seconds END AS seconds,
  CASE j.name
    WHEN 'audit' THEN
      E'$ cargo audit\n    Loaded 812 advisories\n    Scanning Cargo.lock (214 crates)\n'
      || E'Crate:     panparser\nVersion:   0.3.1\nTitle:     Reads past the end of a buffer\n'
      || E'ID:        RUSTSEC-2099-0001\nSeverity:  8.1 (high)\n'
      || E'Solution:  Upgrade to >=0.3.4\nTree:      panparser 0.3.1 <- coupons <- panfold\n'
      || E'error: 1 vulnerability found!\n'
      || E'warning: audit exited with 1, going on because of "|| true"\n'
    WHEN 'image' THEN
      E'$ docker build --cache-from cache/panfold .\n'
      || CASE WHEN s.image_seconds < 100
        THEN E'cache: hit for key Cargo.lock-4be1\n[build 3/6] CACHED\n'
        ELSE format(E'cache: miss, no entry for key commit-%s\n', left(md5(s.n::text), 8))
          || E'[build 3/6] RUN cargo build --release\n   Compiling 214 crates\n'
          || format(E'    Finished `release` profile in %s seconds\n', s.image_seconds - 40)
      END
      || E'[build 6/6] exporting image, 31 seconds\nimage: done\n'
    WHEN 'clippy' THEN
      E'$ cargo clippy --workspace\nwarning: this function has too many lines (412/100)\n'
      || E'  --> src/cart/coupon.rs:88:1\n    Finished in 131 seconds\n'
    WHEN 'test' THEN
      E'$ cargo nextest run\nnote: this job waits for image, and does not use the image\n'
      || E'    Starting 611 tests across 9 binaries\n'
      || CASE
        WHEN s.is_flaky THEN
          E'        FAIL [   2.004s] panfold cart::expiry::tests::an_idle_cart_expires\n'
          || E'  assertion failed: cart.is_expired()\n'
          || E'  note: slept 2000 ms of wall clock, and the cart expires after 2000 ms\n'
          || E'     Summary [ 251.310s] 611 tests run: 610 passed, 1 failed\n'
          || E'error: test run failed\n'
        WHEN s.is_broken THEN
          E'        FAIL [   0.012s] panfold cart::coupon::tests::a_coupon_is_used_once\n'
          || E'  assertion `left == right` failed: left: 2, right: 1\n'
          || E'     Summary [ 249.870s] 611 tests run: 610 passed, 1 failed\n'
          || E'error: test run failed\n'
        ELSE E'     Summary [ 250.442s] 611 tests run: 611 passed, 0 failed\n'
      END
  END AS log
FROM panfold_runs AS s
CROSS JOIN (
  VALUES
    (1, 'audit', ARRAY[]::text[], 21),
    (2, 'image', ARRAY[]::text[], 0),
    (3, 'clippy', ARRAY[]::text[], 138),
    (4, 'test', ARRAY['image'], 262)
) AS j (k, name, depends_on, seconds);

INSERT INTO jobs (
  public_id, run_id, name, kind, depends_on, required_arch, required_labels, spec_json, state,
  attempt, max_attempts, worker_id, lease_id, summary_json, exit_code, created_at, started_at,
  finished_at, updated_at
)
SELECT
  j.public_id::uuid, r.id, j.name, 'step', j.depends_on, 'x86_64', ARRAY[]::text[], '{}',
  (CASE WHEN j.has_failed THEN 'failed' ELSE 'succeeded' END)::job_state, 1, 1,
  (SELECT min(w.id) FROM workers AS w), 1, '{}', CASE WHEN j.has_failed THEN 100 ELSE 0 END,
  j.created_at, j.started_at, j.started_at + j.seconds * INTERVAL '1 second',
  j.started_at + j.seconds * INTERVAL '1 second'
FROM panfold_jobs AS j
JOIN runs AS r ON r.public_id::text = j.run_public_id;

INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
SELECT job.id, 0, 'stdout', convert_to(j.log, 'UTF8'), 0, j.started_at
FROM panfold_jobs AS j
JOIN jobs AS job ON job.public_id::text = j.public_id;

INSERT INTO targets (
  public_id, project_id, name, kind, cpu_millicores, memory_mib, default_duration_seconds,
  enabled, created_at, updated_at
)
SELECT
  t.public_id::uuid, p.id, t.name, t.kind::job_kind, 2000, 1024, 3600, TRUE,
  now() - INTERVAL '30 days', now() - INTERVAL '30 days'
FROM projects AS p
CROSS JOIN (
  VALUES
    ('0198c000-0002-7000-8000-000000000001', 'parse_coupon', 'fuzz'),
    ('0198c000-0002-7000-8000-000000000002', 'workspace', 'mutation')
) AS t (public_id, name, kind)
WHERE p.slug = 'panfold';

CREATE TEMPORARY TABLE panfold_nights AS
SELECT
  n, kind, now() - (4 - n) * INTERVAL '1 day' - INTERVAL '3 hours' AS created_at,
  format('0198c000-0003-7000-8000-%s', lpad((n * 10 + k)::text, 12, '0')) AS run_public_id,
  format('0198c000-0004-7000-8000-%s', lpad((n * 10 + k)::text, 12, '0')) AS job_public_id,
  format('0198c000-0005-7000-8000-%s', lpad((n * 10 + k)::text, 12, '0')) AS file_public_id
FROM generate_series(1, 3) AS n
CROSS JOIN (VALUES (1, 'fuzz'), (2, 'mutation')) AS kinds (k, kind)
WHERE kind = 'fuzz' OR n = 3;

INSERT INTO runs (
  public_id, project_id, trigger_event, ref_name, head_sha, actor, state, version,
  created_at, started_at, finished_at, updated_at
)
SELECT
  s.run_public_id::uuid, p.id, 'schedule', 'refs/heads/main', md5('24') || '00000000',
  'garimpo[bot]', (CASE s.kind WHEN 'fuzz' THEN 'failed' ELSE 'succeeded' END)::run_state, 1,
  s.created_at, s.created_at, s.created_at + INTERVAL '1 hour', s.created_at + INTERVAL '1 hour'
FROM panfold_nights AS s
CROSS JOIN projects AS p
WHERE p.slug = 'panfold';

INSERT INTO jobs (
  public_id, run_id, target_id, name, kind, depends_on, required_arch, required_labels,
  spec_json, state, attempt, max_attempts, worker_id, lease_id, summary_json, exit_code,
  created_at, started_at, finished_at, updated_at
)
SELECT
  s.job_public_id::uuid, r.id, t.id, t.kind::text || ':' || t.name::text, t.kind,
  ARRAY[]::text[], 'x86_64', ARRAY[]::text[], jsonb_build_object('target', t.name::text),
  (CASE s.kind WHEN 'fuzz' THEN 'crashed' ELSE 'succeeded' END)::job_state, 1, 1,
  (SELECT min(w.id) FROM workers AS w), 1,
  CASE s.kind
    WHEN 'fuzz' THEN jsonb_build_object(
      'target', 'parse_coupon', 'executions', 9100000, 'execs_per_sec', 2600,
      'coverage_edges', 733, 'features', 1804, 'corpus_files', 212,
      'corpus_total_bytes', 40960, 'peak_rss_mb', 140, 'crash_count', 1
    )
    ELSE jsonb_build_object(
      'target', 'workspace', 'report_path', 'mutants/workspace/report.json', 'tested', 420,
      'total', 420, 'caught', 377, 'missed', 31, 'timeout', 2, 'unviable', 10
    )
  END,
  CASE s.kind WHEN 'fuzz' THEN 77 ELSE 0 END,
  s.created_at, s.created_at, s.created_at + INTERVAL '1 hour', s.created_at + INTERVAL '1 hour'
FROM panfold_nights AS s
JOIN runs AS r ON r.public_id::text = s.run_public_id
JOIN targets AS t ON t.kind::text = s.kind;

INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
SELECT
  job.id, 0, 'stdout',
  convert_to(
    CASE s.kind
      WHEN 'fuzz' THEN
        E'thread panicked at src/cart/coupon.rs:141:22:\n'
        || E'byte index 7 is not a char boundary\n'
        || format(E'Test unit written to crash-%s\n', left(md5(s.n::text), 12))
      ELSE
        E'MISSED src/cart/coupon.rs:97:9: replace discount -> u64 with 0\n'
        || E'MISSED src/cart/coupon.rs:104:17: replace > with >= in is_over\n'
        || E'MISSED src/cart/coupon.rs:131:5: replace stack -> bool with true\n'
        || E'28 of the 31 missed mutants are in src/cart/coupon.rs\n'
        || E'420 mutants tested: 31 missed, 377 caught, 10 unviable, 2 timeouts\n'
    END,
    'UTF8'
  ),
  0, s.created_at
FROM panfold_nights AS s
JOIN jobs AS job ON job.public_id::text = s.job_public_id;

INSERT INTO job_artifacts (
  public_id, job_id, kind, relative_path, size_bytes, sha256, metadata_json, created_at
)
SELECT
  s.file_public_id::uuid, job.id, 'crash', format('crashes/crash-%s', left(md5(s.n::text), 12)),
  9, sha256(s.n::text::bytea), jsonb_build_object('target', 'parse_coupon'),
  s.created_at + INTERVAL '1 hour'
FROM panfold_nights AS s
JOIN jobs AS job ON job.public_id::text = s.job_public_id
WHERE s.kind = 'fuzz';
