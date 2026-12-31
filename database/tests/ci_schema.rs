async fn setup()
-> Result<(database::testing::TestDatabase, tokio_postgres::Client), tokio_postgres::Error> {
    let test_database = database::testing::test_database().await;
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    client.batch_execute(FIXTURES).await?;
    Ok((test_database, client))
}

const FIXTURES: &str = "
    INSERT INTO pairing_tokens (code_rule, token_sha256, labels, created_at, expires_at,
    consumed_at)
    VALUES
      (
        'any_run', decode(repeat('11', 32), 'hex'),
        ARRAY['ci-server', 'nix'],
        '2026-12-12 12:00:00+00',
        '2026-12-12 13:00:00+00',
        '2026-12-12 12:05:00+00'
      ),
      (
        'any_run', decode(repeat('22', 32), 'hex'),
        ARRAY[]::text[],
        '2026-12-12 12:00:00+00',
        '2026-12-12 13:00:00+00',
        NULL
      );
    INSERT INTO workers (
      code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores, memory_mib,
      disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker, labels,
      max_concurrency, paused, accepting_work, created_at, last_heartbeat_at, revoked_at
    )
    SELECT
      'any_run', 'ci-server', id, decode(repeat('33', 32), 'hex'), 'online', 'linux', 'x86_64',
      8, 16384,
      102400, TRUE, TRUE, TRUE, FALSE, ARRAY['ci-server', 'nix'], 4, FALSE, TRUE,
      '2026-12-12 12:05:00+00', '2026-12-12 12:05:00+00', NULL
    FROM pairing_tokens WHERE consumed_at IS NOT NULL;
    INSERT INTO projects (
      public_id, slug, github_owner, github_repo, github_repo_id, installation_id, default_branch,
      visibility, trusted_authors_only, trusted_authors, allow_forks, default_labels,
      synced_config_toml, config_override_toml, enabled, created_at, updated_at
    ) VALUES (
      uuidv7(), 'ci', 'lorenzolfm', 'ci', 1001, 2002, 'main', 'private', TRUE,
      ARRAY['lorenzolfm'], FALSE, ARRAY['nix'], NULL, NULL, TRUE,
      '2026-12-12 12:00:00+00', '2026-12-12 12:00:00+00'
    );
    INSERT INTO project_secrets (
      project_id, name, branch_pattern, ciphertext, created_at, updated_at
    )
    SELECT
      id, 'DEPLOY_TOKEN', 'refs/heads/main', decode(rpad('0001', 66, '0'), 'hex'),
      '2026-12-12 12:00:00+00', '2026-12-12 12:00:00+00'
    FROM projects;
    INSERT INTO runs (
      public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number, actor, state,
      cancel_reason, version, created_at, started_at, finished_at, updated_at, webhook_role
    )
    SELECT
      uuidv7(), id, 'push', 'refs/heads/main', repeat('a', 40), NULL, NULL, 'lorenzolfm',
      'pending', NULL, 1, '2026-12-12 12:05:00+00', NULL, NULL, '2026-12-12 12:05:00+00', 'primary'
    FROM projects;
    INSERT INTO jobs (
      public_id, run_id, target_id, name, kind, depends_on, required_arch, required_labels,
      spec_json, state, attempt, max_attempts, worker_id, lease_id, lease_expires_at,
      github_check_run_id, summary_markdown, summary_json, exit_code, created_at, started_at,
      stopping_at, finished_at, updated_at
    )
    SELECT
      uuidv7(), id, NULL, 'nix-eval', 'nix_eval', ARRAY[]::text[], 'x86_64', ARRAY['nix'],
      '{}'::jsonb, 'queued', 0, 3, NULL, 0, NULL, NULL, NULL, '{}'::jsonb, NULL,
      '2026-12-12 12:05:00+00', NULL, NULL, NULL, '2026-12-12 12:05:00+00'
    FROM runs;
    INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
    SELECT id, 0, 'stdout', convert_to('hello', 'UTF8'), 0, '2026-12-12 12:05:01+00'
    FROM jobs";

const REFUSALS: &[(&str, &str, tokio_postgres::error::SqlState)] = &[
    (
        "two webhook runs claiming the same project and commit",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
           actor, state, version, created_at, updated_at, webhook_role
         )
         SELECT uuidv7(), project_id, 'pull_request', 'refs/pull/1/head', head_sha,
                repeat('b', 40), 1, actor, 'pending', 1, created_at, updated_at, 'primary'
         FROM runs",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "a manual run claiming a webhook commit",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
           version, created_at, updated_at, webhook_role
         )
         SELECT uuidv7(), project_id, 'manual', ref_name, repeat('c', 40), actor, 'pending',
                1, created_at, updated_at, 'primary' FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "releasing a webhook claim without reopening a cancelled run",
        "UPDATE runs SET webhook_role = NULL",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "creating a run as an explicit rerun",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
           version, created_at, updated_at, webhook_role
         )
         SELECT uuidv7(), project_id, 'push', ref_name, head_sha, actor, 'pending',
                1, created_at, updated_at, 'rerun' FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "recording an ignored event as deduplicated",
        "INSERT INTO github_webhook_deliveries (
           delivery_id, event_name, received_at, deduplicated_run_id
         )
         SELECT 'hello', 'ping', created_at, id FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "storing the payload of an unverified webhook",
        "INSERT INTO github_webhook_deliveries (
           delivery_id, event_name, received_at, status, http_status,
           payload, payload_bytes, payload_expires_at
         )
         SELECT 'hello', 'push', created_at, 'invalid_signature', 401,
                'x'::bytea, 1, created_at FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "dropping a webhook payload without recording when",
        "INSERT INTO github_webhook_deliveries (
           delivery_id, event_name, received_at, status, http_status,
           payload_bytes, payload_expires_at
         )
         SELECT 'hello', 'push', created_at, 'rejected', 403, 1, created_at FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "naming the run of a webhook that was not accepted",
        "INSERT INTO github_webhook_deliveries (
           delivery_id, event_name, received_at, status, http_status, run_id
         )
         SELECT 'hello', 'push', created_at, 'ignored', 200, id FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pull request with both a branch and an independent head",
        "INSERT INTO github_ref_heads (project_id, ref_name, source_ref, head_sha)
         SELECT id, 'refs/heads/main', 'refs/heads/main', repeat('a', 40) FROM projects;
         INSERT INTO github_ref_heads (project_id, ref_name, source_ref, head_sha)
         SELECT id, 'refs/pull/1/head', 'refs/heads/main', repeat('b', 40) FROM projects",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pull request pointing at an unrecorded branch",
        "INSERT INTO github_ref_heads (project_id, ref_name, source_ref, head_sha)
         SELECT id, 'refs/pull/1/head', 'refs/heads/absent', NULL FROM projects",
        tokio_postgres::error::SqlState::FOREIGN_KEY_VIOLATION,
    ),
    (
        "pairing token expiring at creation",
        "INSERT INTO pairing_tokens (code_rule, token_sha256, labels, created_at, expires_at,
           consumed_at)
         VALUES ('any_run', decode(repeat('44', 32), 'hex'), ARRAY[]::text[],
         '2026-12-12 12:00:00+00',
           '2026-12-12 12:00:00+00', NULL)",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pairing token living longer than 24 hours",
        "INSERT INTO pairing_tokens (code_rule, token_sha256, labels, created_at, expires_at,
           consumed_at)
         VALUES ('any_run', decode(repeat('44', 32), 'hex'), ARRAY[]::text[],
         '2026-12-12 12:00:00+00',
           '2026-12-13 12:00:01+00', NULL)",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pairing token consumed after expiry",
        "UPDATE pairing_tokens SET consumed_at = expires_at WHERE consumed_at IS NULL",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pairing token with duplicate labels",
        "INSERT INTO pairing_tokens (code_rule, token_sha256, labels, created_at, expires_at,
           consumed_at)
         VALUES ('any_run', decode(repeat('44', 32), 'hex'), ARRAY['nix', 'nix'],
         '2026-12-12 12:00:00+00',
           '2026-12-12 13:00:00+00', NULL)",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pairing token labels mutated after creation",
        "UPDATE pairing_tokens SET labels = ARRAY['other'] WHERE consumed_at IS NULL",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "consumed pairing token mutated",
        "UPDATE pairing_tokens SET consumed_at = NULL WHERE consumed_at IS NOT NULL",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "worker paired from unconsumed pairing token",
        "INSERT INTO workers (
           code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores,
           memory_mib,
           disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker, labels,
           max_concurrency, paused, accepting_work, created_at, last_heartbeat_at, revoked_at
         )
         SELECT
           'any_run', 'second-worker', id, decode(repeat('55', 32), 'hex'), 'online', 'linux',
           'x86_64', 4,
           8192, 1024, TRUE, FALSE, FALSE, FALSE, ARRAY[]::text[], 2, FALSE, TRUE,
           '2026-12-12 12:05:00+00', '2026-12-12 12:05:00+00', NULL
         FROM pairing_tokens WHERE consumed_at IS NULL",
        tokio_postgres::error::SqlState::FOREIGN_KEY_VIOLATION,
    ),
    (
        "worker naming the same accepted project twice",
        "UPDATE workers SET code_rule = 'named_projects', code_projects = ARRAY['elo', 'elo']",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "worker accepting a project whose name is not a slug",
        "UPDATE workers SET code_rule = 'named_projects', code_projects = ARRAY['Not A Slug']",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "worker accepting any run with a project list",
        "UPDATE workers SET code_projects = ARRAY['elo']",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "worker accepting named projects without a list",
        "UPDATE workers SET code_rule = 'named_projects'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pairing token changing whose code it accepts",
        "UPDATE pairing_tokens SET code_rule = 'person_pushed' WHERE consumed_at IS NULL",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "second worker reusing already consumed pairing token",
        "INSERT INTO workers (
           code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores,
           memory_mib,
           disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker, labels,
           max_concurrency, paused, accepting_work, created_at, last_heartbeat_at, revoked_at
         )
         SELECT
           'any_run', 'second-worker', id, decode(repeat('55', 32), 'hex'), 'online', 'linux',
           'x86_64', 4,
           8192, 1024, TRUE, FALSE, FALSE, FALSE, ARRAY[]::text[], 2, FALSE, TRUE,
           '2026-12-12 12:05:00+00', '2026-12-12 12:05:00+00', NULL
         FROM pairing_tokens WHERE consumed_at IS NOT NULL",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "duplicate active worker name",
        "UPDATE pairing_tokens SET consumed_at = '2026-12-12 12:06:00+00' WHERE consumed_at IS NULL;
         INSERT INTO workers (
           code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores,
           memory_mib,
           disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker, labels,
           max_concurrency, paused, accepting_work, created_at, last_heartbeat_at, revoked_at
         )
         SELECT
           'any_run', 'ci-server', max(id), decode(repeat('55', 32), 'hex'), 'online', 'linux',
           'x86_64', 4,
           8192, 1024, TRUE, FALSE, FALSE, FALSE, ARRAY[]::text[], 2, FALSE, TRUE,
           '2026-12-12 12:06:00+00', '2026-12-12 12:06:00+00', NULL
         FROM pairing_tokens",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "worker with unsupported darwin i686 target on insert",
        "UPDATE pairing_tokens SET consumed_at = '2026-12-12 12:06:00+00' WHERE consumed_at IS NULL;
         INSERT INTO workers (
           code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores,
           memory_mib,
           disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker, labels,
           max_concurrency, paused, accepting_work, created_at, last_heartbeat_at, revoked_at
         )
         SELECT
           'any_run', 'bad-darwin', max(id), decode(repeat('56', 32), 'hex'), 'online',
           'darwin', 'i686', 4,
           8192, 1024, TRUE, FALSE, FALSE, FALSE, ARRAY[]::text[], 2, FALSE, TRUE,
           '2026-12-12 12:06:00+00', '2026-12-12 12:06:00+00', NULL
         FROM pairing_tokens",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "worker os and arch mutated after pairing",
        "UPDATE workers SET os = 'darwin', arch = 'aarch64'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "worker last_heartbeat_at moved backwards",
        "UPDATE workers SET last_heartbeat_at = created_at - INTERVAL '1 second'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "worker with nix_eval_jobs without nix",
        "UPDATE workers SET cap_nix = FALSE, cap_nix_eval_jobs = TRUE",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "offline worker still accepting work",
        "UPDATE workers SET status = 'offline', accepting_work = TRUE",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "draining worker still accepting work",
        "UPDATE workers SET status = 'draining', accepting_work = TRUE",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "revoked worker keeping bearer token",
        "UPDATE workers SET status = 'revoked', accepting_work = FALSE,
           revoked_at = last_heartbeat_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "revoked worker mutated back to online",
        "UPDATE workers SET status = 'revoked', token_sha256 = NULL, accepting_work = FALSE,
           revoked_at = last_heartbeat_at;
         UPDATE workers SET status = 'online', token_sha256 = decode(repeat('99', 32), 'hex'),
           revoked_at = NULL",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project trusted author with repeated bot suffix",
        "UPDATE projects SET trusted_authors = ARRAY['app[bot][bot]']",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project trusted_authors_only without trusted_authors",
        "UPDATE projects SET trusted_authors_only = TRUE, trusted_authors = ARRAY[]::text[]",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project allow_forks without trusted_authors_only",
        "UPDATE projects SET trusted_authors_only = FALSE, trusted_authors = ARRAY[]::text[],
           allow_forks = TRUE",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project secret scoped to pull request ref",
        "UPDATE project_secrets SET branch_pattern = 'refs/pull/42/head'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project secret with plaintext bytes instead of sealed_sensitive",
        "UPDATE project_secrets
            SET ciphertext = convert_to('super-secret-plaintext-token', 'UTF8')",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "project secret sealed with wrong cipher class",
        "UPDATE project_secrets SET ciphertext = decode(rpad('0002', 66, '0'), 'hex')",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pull request run missing pr_number",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number, actor,
           state, cancel_reason, version, created_at, started_at, finished_at, updated_at
         )
         SELECT uuidv7(), id, 'pull_request', 'refs/pull/1/head', repeat('b', 40), repeat('c', 40),
           NULL, 'lorenzolfm', 'pending', NULL, 1, '2026-12-12 12:05:00+00', NULL, NULL,
           '2026-12-12 12:05:00+00'
         FROM projects",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "push run with a pull request sender type",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
           version, created_at, updated_at, pr_sender_is_bot
         )
         SELECT uuidv7(), project_id, 'push', ref_name, repeat('b', 40), actor, state,
           version, created_at, updated_at, FALSE
         FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pull request sender type overwritten after assignment",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
           actor, state, version, created_at, updated_at, pr_sender_is_bot
         )
         SELECT uuidv7(), project_id, 'pull_request', 'refs/pull/1/head', repeat('b', 40),
           head_sha, 1, actor, state, version, created_at, updated_at, FALSE
         FROM runs;
         UPDATE runs SET pr_sender_is_bot = TRUE WHERE trigger_event = 'pull_request'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "push run with a pull request prior human push",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
           version, created_at, updated_at, pr_prior_human_push
         )
         SELECT uuidv7(), project_id, 'push', ref_name, repeat('b', 40), actor, state,
           version, created_at, updated_at, TRUE
         FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "human pull request run with a prior human push",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
           actor, state, version, created_at, updated_at, pr_sender_is_bot, pr_prior_human_push
         )
         SELECT uuidv7(), project_id, 'pull_request', 'refs/pull/1/head', repeat('b', 40),
           head_sha, 1, actor, state, version, created_at, updated_at, FALSE, TRUE
         FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "bot pull request run forging pr_prior_human_push without a recorded human push",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
           actor, state, version, created_at, updated_at, pr_sender_is_bot, pr_prior_human_push
         )
         SELECT uuidv7(), project_id, 'pull_request', 'refs/pull/1/head', repeat('b', 40),
           head_sha, 1, actor, state, version, created_at, updated_at, TRUE, TRUE
         FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "pull request prior human push overwritten after assignment",
        "INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
           actor, state, version, created_at, updated_at, pr_sender_is_bot
         )
         SELECT uuidv7(), project_id, 'pull_request', 'refs/pull/1/head', repeat('b', 40),
           head_sha, 1, actor, state, version, created_at, updated_at, TRUE
         FROM runs;
         UPDATE runs SET pr_prior_human_push = TRUE WHERE trigger_event = 'pull_request'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run priority overwritten after assignment",
        "UPDATE runs SET priority = 'low'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run skipping directly from pending to succeeded",
        "UPDATE runs SET state = 'succeeded', started_at = created_at, finished_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "succeeded run transitioning to failed",
        "UPDATE runs SET state = 'running', started_at = created_at, version = 2;
         UPDATE runs SET state = 'succeeded', finished_at = created_at, version = 3;
         UPDATE runs SET state = 'failed', finished_at = created_at, version = 4",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "succeeded run mutated in place",
        "UPDATE runs SET state = 'running', started_at = created_at, version = 2;
         UPDATE runs SET state = 'succeeded', finished_at = created_at, version = 3;
         UPDATE runs SET version = 4, updated_at = created_at + INTERVAL '1 second'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "run github_check_run_id overwritten after assignment",
        "UPDATE runs SET github_check_run_id = 100;
         UPDATE runs SET github_check_run_id = 200",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "succeeded run mutated alongside github_check_run_id assignment",
        "UPDATE runs SET state = 'running', started_at = created_at, version = 2;
         UPDATE runs SET state = 'succeeded', finished_at = created_at, version = 3;
         UPDATE runs SET github_check_run_id = 100, version = 4",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "two runs sharing the same github_check_run_id",
        "UPDATE runs SET github_check_run_id = 100;
         INSERT INTO runs (
           public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number, actor,
           state, cancel_reason, version, github_check_run_id, created_at, started_at, finished_at,
           updated_at
         )
         SELECT
           uuidv7(), id, 'push', 'refs/heads/other', repeat('b', 40), NULL, NULL, 'lorenzolfm',
           'pending', NULL, 1, 100, '2026-12-12 12:06:00+00', NULL, NULL, '2026-12-12 12:06:00+00'
         FROM projects",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "cancelled run cancel_reason rewritten in place",
        "UPDATE runs SET state = 'cancelled', cancel_reason = 'user_requested',
           finished_at = created_at, version = 2;
         UPDATE runs SET cancel_reason = 'timeout', version = 3",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job depending on itself on insert",
        "INSERT INTO jobs (
           public_id, run_id, target_id, name, kind, depends_on, required_arch, required_labels,
           spec_json, state, attempt, max_attempts, worker_id, lease_id, lease_expires_at,
           github_check_run_id, summary_markdown, summary_json, exit_code, created_at, started_at,
           stopping_at, finished_at, updated_at
         )
         SELECT
           uuidv7(), id, NULL, 'self-dep', 'step', ARRAY['self-dep'], 'x86_64', ARRAY[]::text[],
           '{}'::jsonb, 'queued', 0, 1, NULL, 0, NULL, NULL, NULL, '{}'::jsonb, NULL,
           '2026-12-12 12:05:00+00', NULL, NULL, NULL, '2026-12-12 12:05:00+00'
         FROM runs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job spec mutated after creation",
        "UPDATE jobs SET spec_json = '{\"tampered\":true}'::jsonb",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "running job started_at rewritten on lease renewal",
        "UPDATE jobs SET state = 'leased', attempt = 1, worker_id = (SELECT id FROM workers),
           lease_id = 1, lease_expires_at = created_at + INTERVAL '1 minute';
         UPDATE jobs SET state = 'running', started_at = created_at + INTERVAL '1 second',
           updated_at = created_at + INTERVAL '1 second';
         UPDATE jobs SET started_at = created_at + INTERVAL '2 seconds',
           updated_at = created_at + INTERVAL '2 seconds'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job skipping directly from queued to running",
        "UPDATE jobs SET state = 'running', attempt = 1, worker_id = (SELECT id FROM workers),
           lease_id = 1, lease_expires_at = created_at + INTERVAL '1 minute',
           started_at = created_at",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job leasing without incrementing lease_id by 1",
        "UPDATE jobs SET state = 'leased', attempt = 1, worker_id = (SELECT id FROM workers),
           lease_id = 2, lease_expires_at = created_at + INTERVAL '1 minute'",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job succeeding directly from leased without running",
        "UPDATE jobs SET state = 'leased', attempt = 1, worker_id = (SELECT id FROM workers),
           lease_id = 1, lease_expires_at = created_at + INTERVAL '1 minute';
         UPDATE jobs SET state = 'succeeded', lease_expires_at = NULL, started_at = created_at,
           finished_at = created_at, exit_code = 0",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "failed job with exit_code zero",
        "UPDATE jobs SET state = 'leased', attempt = 1, worker_id = (SELECT id FROM workers),
           lease_id = 1, lease_expires_at = created_at + INTERVAL '1 minute';
         UPDATE jobs SET state = 'failed', lease_expires_at = NULL, finished_at = created_at,
           exit_code = 0",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "succeeded job transitioning directly to running",
        "UPDATE jobs SET state = 'leased', attempt = 1, worker_id = (SELECT id FROM workers),
           lease_id = 1, lease_expires_at = created_at + INTERVAL '1 minute';
         UPDATE jobs SET state = 'running', started_at = created_at;
         UPDATE jobs SET state = 'succeeded', lease_expires_at = NULL, finished_at = created_at,
           exit_code = 0;
         UPDATE jobs SET state = 'running', lease_expires_at = created_at + INTERVAL '2 minutes',
           finished_at = NULL, exit_code = NULL",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job log chunk with non-contiguous seq",
        "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
         SELECT id, 2, 'stdout', convert_to('world', 'UTF8'), 5, '2026-12-12 12:05:02+00'
         FROM jobs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job log chunk with wrong byte_offset",
        "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
         SELECT id, 1, 'stdout', convert_to('world', 'UTF8'), 4, '2026-12-12 12:05:02+00'
         FROM jobs",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job log chunk with a lease but no position in it",
        "INSERT INTO job_log_chunks
           (job_id, seq, stream, data, byte_offset, created_at, lease_id, lease_offset)
         SELECT jobs.id, chunk.seq, 'stdout', convert_to('world', 'UTF8'), chunk.seq * 5,
                '2026-12-12 12:05:02+00', chunk.lease_id, chunk.lease_offset
         FROM jobs, (VALUES (1, 1, NULL::bigint)) AS chunk (seq, lease_id, lease_offset)
         ORDER BY chunk.seq",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job log chunk with a position but no lease",
        "INSERT INTO job_log_chunks
           (job_id, seq, stream, data, byte_offset, created_at, lease_id, lease_offset)
         SELECT jobs.id, chunk.seq, 'stdout', convert_to('world', 'UTF8'), chunk.seq * 5,
                '2026-12-12 12:05:02+00', chunk.lease_id, chunk.lease_offset
         FROM jobs, (VALUES (1, NULL::bigint, 0)) AS chunk (seq, lease_id, lease_offset)
         ORDER BY chunk.seq",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job log chunk of a lease that was never granted",
        "INSERT INTO job_log_chunks
           (job_id, seq, stream, data, byte_offset, created_at, lease_id, lease_offset)
         SELECT jobs.id, chunk.seq, 'stdout', convert_to('world', 'UTF8'), chunk.seq * 5,
                '2026-12-12 12:05:02+00', chunk.lease_id, chunk.lease_offset
         FROM jobs, (VALUES (1, 0, 0)) AS chunk (seq, lease_id, lease_offset)
         ORDER BY chunk.seq",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job log chunk overlapping the last chunk of its lease",
        "INSERT INTO job_log_chunks
           (job_id, seq, stream, data, byte_offset, created_at, lease_id, lease_offset)
         SELECT jobs.id, chunk.seq, 'stdout', convert_to('world', 'UTF8'), chunk.seq * 5,
                '2026-12-12 12:05:02+00', chunk.lease_id, chunk.lease_offset
         FROM jobs, (VALUES (1, 1, 0), (2, 1, 4)) AS chunk (seq, lease_id, lease_offset)
         ORDER BY chunk.seq",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job log chunk stored twice around a chunk without a position",
        "INSERT INTO job_log_chunks
           (job_id, seq, stream, data, byte_offset, created_at, lease_id, lease_offset)
         SELECT jobs.id, chunk.seq, 'stdout', convert_to('world', 'UTF8'), chunk.seq * 5,
                '2026-12-12 12:05:02+00', chunk.lease_id, chunk.lease_offset
         FROM jobs, (VALUES (1, 1, 0), (2, NULL, NULL), (3, 1, 0))
           AS chunk (seq, lease_id, lease_offset)
         ORDER BY chunk.seq",
        tokio_postgres::error::SqlState::UNIQUE_VIOLATION,
    ),
    (
        "job log chunk update rejected by append-only trigger",
        "UPDATE job_log_chunks SET data = convert_to('tampered', 'UTF8')",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
    (
        "job log chunk delete rejected by append-only trigger",
        "DELETE FROM job_log_chunks",
        tokio_postgres::error::SqlState::CHECK_VIOLATION,
    ),
];

#[tokio::test]
async fn postgres_constraints_and_triggers_refuse_every_illegal_ci_state() {
    let (_test_database, client) = setup().await.unwrap();
    for &(name, statement, ref expected_state) in REFUSALS {
        client.batch_execute("BEGIN").await.unwrap();
        let outcome = client.batch_execute(statement).await;
        client.batch_execute("ROLLBACK").await.unwrap();
        let error = outcome.expect_err(&format!("{name}: expected Postgres refusal"));
        assert_eq!(error.code(), Some(expected_state), "{name}: got {error}");
    }
}

#[tokio::test]
async fn inserting_a_webhook_run_records_its_original_ref() {
    let (_test_database, client) = setup().await.unwrap();
    let stored: String = client
        .query_one(
            "SELECT refs.ref_name FROM github_run_refs AS refs JOIN runs ON runs.id = refs.run_id
             WHERE runs.trigger_event = 'push' AND runs.ref_name = 'refs/heads/main'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(stored, "refs/heads/main");
}

#[tokio::test]
async fn revoked_worker_name_can_be_reused_by_a_new_paired_worker() {
    let (_test_database, client) = setup().await.unwrap();
    client
        .batch_execute(
            "UPDATE workers
                SET status = 'revoked', token_sha256 = NULL, accepting_work = FALSE,
                    revoked_at = last_heartbeat_at;
             UPDATE pairing_tokens
                SET consumed_at = '2026-12-12 12:06:00+00'
              WHERE consumed_at IS NULL;
             INSERT INTO workers (
               code_rule, name, paired_from_token_id, token_sha256, status, os, arch, cpu_cores,
               memory_mib,
               disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker,
               labels, max_concurrency, paused, accepting_work, created_at, last_heartbeat_at,
               revoked_at
             )
             SELECT
               'any_run', 'ci-server', max(id), decode(repeat('66', 32), 'hex'), 'online',
               'linux', 'x86_64',
               8, 16384, 102400, TRUE, TRUE, FALSE, FALSE, ARRAY['ci-server'], 4, FALSE,
               TRUE, '2026-12-12 12:06:00+00', '2026-12-12 12:06:00+00', NULL
             FROM pairing_tokens",
        )
        .await
        .unwrap();
    let count: i64 = client
        .query_one("SELECT count(*) FROM workers WHERE name = 'ci-server'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 2);
}

#[tokio::test]
async fn succeeded_rerun_requires_both_a_queued_job_and_an_open_run() {
    let (_database, client) = setup().await.unwrap();
    client
        .batch_execute(
            "UPDATE runs SET state = 'running', started_at = created_at, version = 2;
             UPDATE jobs SET state = 'leased', attempt = 1, worker_id = (SELECT id FROM workers),
               lease_id = 1, lease_expires_at = created_at + INTERVAL '1 minute';
             UPDATE jobs SET state = 'running', started_at = created_at;
             UPDATE jobs SET state = 'succeeded', lease_expires_at = NULL, finished_at = created_at,
               exit_code = 0, summary_json = '{\"passed\":true}';
             UPDATE runs SET state = 'succeeded', finished_at = created_at, version = 3",
        )
        .await
        .unwrap();
    for invalid in [
        "UPDATE runs SET state = 'running', finished_at = NULL, version = 4",
        "UPDATE jobs SET state = 'queued', worker_id = NULL, started_at = NULL,
           finished_at = NULL, exit_code = NULL, summary_json = '{}'",
        "UPDATE jobs SET state = 'queued', worker_id = NULL, started_at = NULL,
           finished_at = NULL, exit_code = NULL;
         UPDATE runs SET state = 'running', finished_at = NULL, version = 4",
    ] {
        let error = client.batch_execute(invalid).await.unwrap_err();
        assert_eq!(error.code(), Some(&tokio_postgres::error::SqlState::CHECK_VIOLATION));
    }
}

#[tokio::test]
async fn the_firings_migration_names_earlier_runs_only_when_one_schedule_can_have_started_them()
-> Result<(), Box<dyn std::error::Error>> {
    let (_test_database, client) = setup().await?;
    client
        .batch_execute(
            "INSERT INTO ci_schedules (
               public_id, project_id, name, cron_expression, ref_name, time_zone, created_at,
               updated_at
             )
             SELECT uuidv7(), id, name, cron, ref, 'UTC', '2026-12-13', '2026-12-13'
             FROM projects, (VALUES
               ('nightly', '0 3 * * *', 'refs/heads/main'),
               ('daily', '0 5 * * *', 'refs/heads/release'),
               ('weekly', '0 6 * * 1', 'refs/heads/release')
             ) AS schedule (name, cron, ref);
             INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state, version,
               created_at, updated_at
             )
             SELECT uuidv7(), id, event::run_trigger_event, ref, repeat(digit, 40), 'garimpo[bot]',
               'pending', 1, at::timestamptz, at::timestamptz
             FROM projects, (VALUES
               ('schedule', 'refs/heads/main', '1', '2026-12-12 03:00:07+00'),
               ('schedule', 'refs/heads/main', '2', '2026-12-14 03:00:07+00'),
               ('schedule', 'refs/heads/main', '3', '2026-12-14 12:00:00+00'),
               ('schedule', 'refs/heads/release', '4', '2026-12-14 05:00:07+00'),
               ('push', 'refs/heads/main', '5', '2026-12-14 04:00:07+00')
             ) AS run (event, ref, digit, at);
             INSERT INTO slots (
               public_id, project_id, kind, capacity_unit, starts_at, ends_at, status, run_id,
               created_at, updated_at
             )
             SELECT uuidv7(), project_id, 'fuzz', 'homelab-1', created_at,
               created_at + INTERVAL '1 hour', 'active', id, created_at, created_at
             FROM runs WHERE head_sha = repeat('3', 40)",
        )
        .await?;
    let migration = [
        include_str!("../../migrations/2026-12-25-123000-0000_ci_schedule_firings/down.sql"),
        include_str!("../../migrations/2026-12-25-123000-0000_ci_schedule_firings/up.sql"),
    ];
    client.batch_execute(&format!("BEGIN; {} COMMIT;", migration.concat())).await?;

    let texts = async |query: &str| -> Result<Vec<String>, tokio_postgres::Error> {
        let rows = client.query(query, &[]).await?;
        Ok(rows.iter().map(|row| row.get(0)).collect())
    };
    let runs = "SELECT concat_ws(' ', left(head_sha::text, 1), ci_schedule_name, ci_schedule_cron)
        FROM runs WHERE ci_schedule_cron IS NOT NULL";
    assert_eq!(texts(runs).await?, ["2 nightly 0 3 * * *"]);
    let firings = "SELECT concat_ws(' ', cron_expression,
          to_char(scheduled_at AT TIME ZONE 'UTC', 'MM-DD HH24:MI:SS'), left(head_sha::text, 1))
        FROM ci_schedule_firings JOIN runs ON runs.id = run_id";
    assert_eq!(texts(firings).await?, ["0 3 * * * 12-14 03:00:00 2"]);
    let unknown = "SELECT name::text FROM ci_schedules WHERE firings_unknown_before IS NOT NULL
        ORDER BY name";
    assert_eq!(texts(unknown).await?, ["daily", "weekly"]);
    let guard = "SELECT tgenabled::text FROM pg_trigger WHERE tgname = 'runs_state_transition'";
    assert_eq!(texts(guard).await?, ["O"]);
    Ok(())
}

const FINISHED_JOBS: &str = "
    INSERT INTO jobs (
      public_id, run_id, name, kind, depends_on, required_arch, required_labels,
      spec_json, state, attempt, max_attempts, worker_id, lease_id, summary_json, exit_code,
      created_at, started_at, finished_at, updated_at
    )
    SELECT uuidv7(), runs.id, finished.name, 'nix_build', ARRAY[]::text[], 'x86_64', ARRAY['nix'],
           '{}'::jsonb, 'succeeded', 1, 3, workers.id, 1, '{}'::jsonb, 0,
           now() - INTERVAL '20 days', now() - INTERVAL '20 days', finished.at, finished.at
      FROM runs CROSS JOIN workers CROSS JOIN (VALUES
        ('expired', now() - INTERVAL '15 days'),
        ('earlier', now() - INTERVAL '16 days'),
        ('recent', now() - INTERVAL '1 day'),
        ('boundary', now() - INTERVAL '336 hours')
      ) AS finished(name, at)";

#[tokio::test]
async fn job_log_retention_checks_both_ages_and_refuses_holes()
-> Result<(), Box<dyn std::error::Error>> {
    let (_database, mut client) = setup().await?;
    let transaction = client.transaction().await?;
    transaction.batch_execute(FINISHED_JOBS).await?;
    transaction
        .batch_execute(
            "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
             SELECT id, 0, 'stdout', 'a', 0, now() - INTERVAL '16 days'
               FROM jobs WHERE name IN ('expired', 'recent', 'boundary');
             INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
             SELECT id, 1, 'stdout', 'b', 1, now() - INTERVAL '336 hours'
               FROM jobs WHERE name = 'expired';
             INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
             SELECT id, 2, 'stdout', 'c', 2, now() - INTERVAL '16 days'
               FROM jobs WHERE name = 'expired'",
        )
        .await?;
    let prune = || transaction.query_one("SELECT prune_expired_log_chunks(10)", &[]);
    assert_eq!(prune().await?.get::<_, i32>(0), 1);
    assert_eq!(prune().await?.get::<_, i32>(0), 0);

    for statement in [
        "UPDATE job_log_chunks SET data = 'x' WHERE job_id = (SELECT id FROM jobs
          WHERE name = 'expired')",
        "DELETE FROM job_log_chunks WHERE job_id = (SELECT id FROM jobs WHERE name = 'recent')",
        "DELETE FROM job_log_chunks WHERE job_id = (SELECT id FROM jobs WHERE name = 'boundary')",
        "DELETE FROM job_log_chunks WHERE job_id = (SELECT id FROM jobs WHERE name = 'expired')
          AND seq = 1",
        "DELETE FROM job_log_chunks WHERE job_id = (SELECT id FROM jobs WHERE name = 'expired')
          AND seq = 0",
        "TRUNCATE job_log_chunks",
    ] {
        transaction.batch_execute("SAVEPOINT refusal").await?;
        let error = transaction.batch_execute(statement).await.expect_err(statement);
        assert_eq!(error.code(), Some(&tokio_postgres::error::SqlState::CHECK_VIOLATION));
        transaction.batch_execute("ROLLBACK TO refusal").await?;
    }
    transaction.rollback().await?;
    Ok(())
}

#[tokio::test]
async fn job_log_retention_skips_locked_jobs_and_keeps_each_batch_readable()
-> Result<(), Box<dyn std::error::Error>> {
    let (test_database, mut client) = setup().await?;
    client.batch_execute(FINISHED_JOBS).await?;
    let expired_job_id: i64 =
        client.query_one("SELECT id FROM jobs WHERE name = 'expired'", &[]).await?.get(0);
    client
        .execute(
            "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
             VALUES
               ($1, 0, 'stdout', 'chunk0', 0, now() - INTERVAL '16 days'),
               ($1, 1, 'stdout', 'chunk1', 6, now() - INTERVAL '16 days'),
               ($1, 2, 'stdout', 'chunk2', 12, now() - INTERVAL '16 days')",
            &[&expired_job_id],
        )
        .await?;

    let pool = database::testing::pool(
        test_database.url(),
        std::num::NonZeroU16::MIN,
        database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
    )?;
    let batch = std::num::NonZeroU16::new(2).unwrap();
    let prune = || {
        database::within(
            database::Budget::of(1),
            pool.write(async move |connection| {
                database::queries::ci_runs::prune_expired_log_chunks(connection, batch).await
            }),
        )
    };
    let rerun = client.transaction().await?;
    rerun.query_one("SELECT id FROM jobs WHERE id = $1 FOR UPDATE", &[&expired_job_id]).await?;
    assert_eq!(prune().await?, 0);
    rerun.rollback().await?;

    let job_id = database::types::JobId::try_from(expired_job_id)?;
    for (deleted, bytes) in [(2, b"chunk0".as_slice()), (1, b"".as_slice()), (0, b"".as_slice())] {
        assert_eq!(prune().await?, deleted);
        let (chunks, tail, total_bytes, range) = database::within(
            database::Budget::of(1),
            pool.read(async move |connection| {
                let chunks =
                    database::queries::ci_runs::read_log_chunks(connection, job_id, None, batch)
                        .await?;
                let tail =
                    database::queries::ci_runs::read_log_tail(connection, job_id, 1024).await?;
                let total_bytes =
                    database::queries::mcp_read::get_job_log_total_bytes(connection, job_id)
                        .await?;
                let range = database::queries::mcp_read::read_job_log_chunks_for_range(
                    connection, job_id, 0, 1024,
                )
                .await?;
                Ok((chunks, tail, total_bytes, range))
            }),
        )
        .await?;
        assert_eq!(chunks.len(), usize::from(!bytes.is_empty()));
        assert_eq!(tail.bytes, bytes);
        assert!(!tail.truncated);
        assert_eq!(total_bytes, u64::try_from(bytes.len())?);
        assert_eq!(range.len(), chunks.len());
        if let Some(first) = range.first() {
            assert_eq!(*first.seq, 0);
            assert_eq!(*first.byte_offset, 0);
            assert_eq!(first.data.as_bytes(), bytes);
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_batch_across_jobs_leaves_the_next_lease_a_contiguous_log()
-> Result<(), Box<dyn std::error::Error>> {
    let (_database, client) = setup().await?;
    client.batch_execute(FINISHED_JOBS).await?;
    client
        .batch_execute(
            "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
             SELECT id, n, 'stdout', 'abc', n * 3, finished_at
               FROM jobs CROSS JOIN generate_series(0, 2) n
              WHERE name IN ('earlier', 'expired') ORDER BY id, n",
        )
        .await?;
    let prune = || client.query_one("SELECT prune_expired_log_chunks(5)", &[]);
    assert_eq!(prune().await?.get::<_, i32>(0), 5);
    client
        .batch_execute(
            "UPDATE runs SET state = 'running', started_at = created_at, version = 2;
             UPDATE jobs SET state = 'queued', worker_id = NULL, started_at = NULL,
               finished_at = NULL, exit_code = NULL WHERE name IN ('earlier', 'expired');
             UPDATE jobs SET state = 'leased', worker_id = (SELECT id FROM workers),
               attempt = 2, lease_id = 2, lease_expires_at = now() + INTERVAL '1 hour'
               WHERE name IN ('earlier', 'expired');
             INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
             SELECT id, first_log_seq, 'stdout', 'def', first_log_seq * 3, now()
               FROM jobs WHERE name IN ('earlier', 'expired')",
        )
        .await?;
    assert_eq!(prune().await?.get::<_, i32>(0), 0);
    let rows = client
        .query(
            "SELECT name, string_agg(convert_from(data, 'UTF8'), '' ORDER BY seq)
               FROM jobs JOIN job_log_chunks ON jobs.id = job_id
              WHERE state = 'leased' GROUP BY name ORDER BY name",
            &[],
        )
        .await?;
    let logs: Vec<String> = rows.iter().map(|row| row.get(1)).collect();
    assert_eq!(logs, ["def", "abcdef"]);
    Ok(())
}
