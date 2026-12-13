CREATE TYPE worker_status AS ENUM (
  'online',
  'offline',
  'draining',
  'revoked'
);

CREATE TYPE worker_os AS ENUM (
  'linux',
  'darwin'
);

CREATE TYPE worker_arch AS ENUM (
  'x86_64',
  'aarch64',
  'i686'
);

CREATE TYPE project_visibility AS ENUM (
  'public',
  'private'
);

CREATE TYPE run_trigger_event AS ENUM (
  'push',
  'pull_request',
  'manual',
  'schedule',
  'idle'
);

CREATE TYPE run_state AS ENUM (
  'pending',
  'running',
  'succeeded',
  'failed',
  'cancelled'
);

CREATE TYPE run_cancel_reason AS ENUM (
  'user_requested',
  'superseded',
  'timeout',
  'untrusted'
);

CREATE TYPE job_kind AS ENUM (
  'nix_eval',
  'nix_build',
  'step',
  'fuzz',
  'mutation'
);

CREATE TYPE job_state AS ENUM (
  'queued',
  'leased',
  'running',
  'stopping',
  'succeeded',
  'failed',
  'cancelled',
  'timed_out',
  'worker_lost',
  'crashed',
  'incomplete',
  'preempted'
);

CREATE TYPE job_log_stream AS ENUM (
  'stdout',
  'stderr',
  'system'
);

CREATE TYPE artifact_kind AS ENUM (
  'crash',
  'corpus_summary',
  'mutation_report'
);

CREATE DOMAIN ci_slug AS TEXT
  CONSTRAINT ci_slug_words CHECK (
    VALUE ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN ci_worker_name AS TEXT
  CONSTRAINT ci_worker_name_words CHECK (
    VALUE ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN github_login AS TEXT
  CONSTRAINT github_login_valid CHECK (
    VALUE ~ '^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$'
    AND VALUE NOT LIKE '%--%'
  );

CREATE DOMAIN github_actor AS TEXT
  CONSTRAINT github_actor_valid CHECK (
    VALUE ~ '^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?(\[bot\])?$'
    AND VALUE NOT LIKE '%--%'
  );

CREATE DOMAIN github_repo_name AS TEXT
  CONSTRAINT github_repo_name_valid CHECK (
    VALUE ~ '^[A-Za-z0-9._-]{1,100}$' AND VALUE NOT IN ('.', '..')
  );

CREATE DOMAIN git_ref_name AS TEXT
  CONSTRAINT git_ref_name_valid CHECK (
    VALUE ~ '^refs/[A-Za-z0-9._/-]{1,250}$'
    AND VALUE NOT LIKE '%..%'
    AND VALUE NOT LIKE '%//%'
    AND right(VALUE, 1) <> '/'
  );

CREATE DOMAIN secret_name AS TEXT
  CONSTRAINT secret_name_valid CHECK (
    VALUE ~ '^[A-Z][A-Z0-9_]{0,63}$'
  );

CREATE DOMAIN branch_pattern AS TEXT
  CONSTRAINT branch_pattern_deploy_refs_only CHECK (
    VALUE ~ '^refs/(heads|tags)/[A-Za-z0-9._/*-]{1,240}$'
    AND VALUE NOT LIKE '%..%'
    AND VALUE NOT LIKE '%//%'
    AND right(VALUE, 1) <> '/'
  );

CREATE DOMAIN job_name AS TEXT
  CONSTRAINT job_name_valid CHECK (
    VALUE ~ '^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$'
  );

CREATE DOMAIN target_name AS TEXT
  CONSTRAINT target_name_words CHECK (
    VALUE ~ '^[a-z0-9]+([_-][a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN artifact_relative_path AS non_empty_text
  CONSTRAINT artifact_relative_path_safe CHECK (
    octet_length(VALUE) <= 1024
    AND VALUE !~ '^/'
    AND VALUE !~ '/$'
    AND VALUE !~ '//'
    AND VALUE !~ '(^|/)\.\.?(/|$)'
    AND VALUE !~ '[^/]{255}[^/]'
    AND VALUE !~ '[\\\x01-\x1f\x7f-\x9f]'
  );

CREATE DOMAIN job_log_chunk_data AS BYTEA
  CONSTRAINT job_log_chunk_data_bounds CHECK (
    octet_length(VALUE) >= 1 AND octet_length(VALUE) <= 65536
  );

CREATE DOMAIN ci_summary_markdown AS TEXT
  CONSTRAINT ci_summary_markdown_bounds CHECK (
    octet_length(VALUE) >= 1 AND octet_length(VALUE) <= 65535
  );

CREATE DOMAIN ci_config_toml AS TEXT
  CONSTRAINT ci_config_toml_bounds CHECK (
    octet_length(VALUE) >= 1 AND octet_length(VALUE) <= 262144
  );

CREATE FUNCTION ci_labels_valid(labels TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(labels) IS NULL
    OR (
      array_ndims(labels) = 1
      AND cardinality(labels) <= 32
      AND array_position(labels, NULL) IS NULL
      AND (
        SELECT count(*) = cardinality(labels)
          FROM (
            SELECT DISTINCT label
              FROM unnest(labels) AS label
             WHERE label ~ '^[a-z0-9]+([._-][a-z0-9]+)*$'
               AND octet_length(label) <= 64
          ) AS valid_labels
      )
    )
$$;

CREATE FUNCTION ci_github_logins_valid(logins TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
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
             WHERE login ~ '^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$'
               AND login NOT LIKE '%--%'
          ) AS valid_logins
      )
    )
$$;

CREATE FUNCTION ci_job_names_valid(names TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(names) IS NULL
    OR (
      array_ndims(names) = 1
      AND cardinality(names) <= 64
      AND array_position(names, NULL) IS NULL
      AND (
        SELECT count(*) = cardinality(names)
          FROM (
            SELECT DISTINCT dep
              FROM unnest(names) AS dep
             WHERE dep ~ '^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$'
          ) AS valid_names
      )
    )
$$;

CREATE FUNCTION pairing_tokens_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.token_sha256 <> OLD.token_sha256
     OR NEW.labels <> OLD.labels
     OR NEW.created_at <> OLD.created_at
     OR NEW.expires_at <> OLD.expires_at THEN
    RAISE EXCEPTION 'pairing token identity and lifetime are immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'pairing_tokens_immutable';
  END IF;
  IF OLD.consumed_at IS NOT NULL THEN
    RAISE EXCEPTION 'a consumed pairing token cannot be changed'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'pairing_tokens_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE FUNCTION workers_revoked_is_terminal() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status = 'revoked' THEN
    RAISE EXCEPTION 'a revoked worker cannot be changed'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'workers_revoked_is_terminal';
  END IF;
  IF NEW.paired_from_token_id <> OLD.paired_from_token_id
     OR NEW.os <> OLD.os
     OR NEW.arch <> OLD.arch
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'worker identity fields are immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'workers_revoked_is_terminal';
  END IF;
  IF NEW.last_heartbeat_at < OLD.last_heartbeat_at THEN
    RAISE EXCEPTION 'worker last_heartbeat_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'workers_revoked_is_terminal';
  END IF;
  RETURN NEW;
END
$$;

CREATE FUNCTION runs_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.project_id <> OLD.project_id
     OR NEW.public_id <> OLD.public_id
     OR NEW.trigger_event <> OLD.trigger_event
     OR NEW.ref_name <> OLD.ref_name
     OR NEW.head_sha <> OLD.head_sha
     OR NEW.base_sha IS DISTINCT FROM OLD.base_sha
     OR NEW.pr_number IS DISTINCT FROM OLD.pr_number
     OR NEW.actor <> OLD.actor
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a run identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.state = 'succeeded' THEN
    RAISE EXCEPTION 'a succeeded run is terminal and cannot be changed'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF NEW.version < OLD.version THEN
    RAISE EXCEPTION 'a run version never decreases'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a run updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.started_at IS NOT NULL AND NEW.started_at IS DISTINCT FROM OLD.started_at THEN
    RAISE EXCEPTION 'a run started_at is immutable once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF OLD.state = NEW.state THEN
    IF OLD.state IN ('failed', 'cancelled')
       AND (
         NEW.finished_at IS DISTINCT FROM OLD.finished_at
         OR NEW.cancel_reason IS DISTINCT FROM OLD.cancel_reason
       ) THEN
      RAISE EXCEPTION 'a finished run cannot change finished_at or cancel_reason in place'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.version <= OLD.version THEN
    RAISE EXCEPTION 'a run state transition must increment version'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
  END IF;
  IF (OLD.state = 'pending' AND NEW.state IN ('running', 'cancelled'))
     OR (OLD.state = 'running' AND NEW.state IN ('succeeded', 'failed', 'cancelled'))
     OR (OLD.state = 'failed' AND NEW.state = 'running')
     OR (OLD.state = 'cancelled' AND OLD.started_at IS NULL AND NEW.state = 'pending')
     OR (OLD.state = 'cancelled' AND OLD.started_at IS NOT NULL AND NEW.state = 'running') THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid run state transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'runs_state_transition';
END
$$;

CREATE FUNCTION jobs_state_transition() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.run_id <> OLD.run_id
     OR NEW.public_id <> OLD.public_id
     OR NEW.target_id IS DISTINCT FROM OLD.target_id
     OR NEW.name <> OLD.name
     OR NEW.kind <> OLD.kind
     OR NEW.depends_on <> OLD.depends_on
     OR NEW.required_arch <> OLD.required_arch
     OR NEW.required_labels <> OLD.required_labels
     OR NEW.spec_json <> OLD.spec_json
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a job identity or specification field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF NEW.updated_at < OLD.updated_at THEN
    RAISE EXCEPTION 'a job updated_at never moves backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF NEW.lease_id < OLD.lease_id THEN
    RAISE EXCEPTION 'a job lease_id never decreases'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF NEW.attempt < OLD.attempt THEN
    RAISE EXCEPTION 'a job attempt never decreases'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
  END IF;
  IF OLD.state = 'queued' AND NEW.state = 'leased' THEN
    IF NEW.lease_id <> OLD.lease_id + 1 OR NEW.attempt <> OLD.attempt + 1 THEN
      RAISE EXCEPTION 'leasing a queued job must increment lease_id and attempt by 1'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'queued' AND NEW.state IN ('queued', 'cancelled') THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id THEN
      RAISE EXCEPTION 'cancelling or updating a queued job keeps lease_id, attempt, and worker_id'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'leased' AND NEW.state = 'running' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'starting a leased job must preserve fence and never shorten expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'leased' AND NEW.state = 'leased' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'renewing a lease must preserve fence and never shorten expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'running' AND NEW.state = 'running' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'renewing a running lease must preserve fence, started_at, and expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'running' AND NEW.state = 'stopping' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'stopping a running job must preserve fence, started_at, and expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'stopping' AND NEW.state = 'stopping' THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.lease_expires_at < OLD.lease_expires_at THEN
      RAISE EXCEPTION 'renewing a stopping lease must preserve fence, started_at, and expiry'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state IN ('leased', 'running') AND NEW.state = 'queued' THEN
    IF NEW.lease_id <> OLD.lease_id OR NEW.attempt <> OLD.attempt THEN
      RAISE EXCEPTION 'requeuing a leased job keeps lease_id and attempt'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state IN ('running', 'stopping')
     AND NEW.state IN (
       'succeeded',
       'failed',
       'cancelled',
       'timed_out',
       'worker_lost',
       'crashed',
       'incomplete',
       'preempted'
     ) THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.started_at IS DISTINCT FROM OLD.started_at THEN
      RAISE EXCEPTION
        'completing an active job must preserve lease_id, attempt, worker_id, and started_at'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = 'leased'
     AND NEW.state IN ('failed', 'cancelled', 'timed_out', 'worker_lost', 'preempted') THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id THEN
      RAISE EXCEPTION 'ending a leased job must preserve lease_id, attempt, and worker_id'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state IN (
       'failed',
       'cancelled',
       'timed_out',
       'worker_lost',
       'crashed',
       'incomplete',
       'preempted'
     )
     AND NEW.state = 'queued' THEN
    IF NEW.lease_id <> OLD.lease_id OR NEW.attempt <> OLD.attempt THEN
      RAISE EXCEPTION 'rerunning a job keeps lease_id and attempt'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.state = NEW.state
     AND OLD.state IN (
       'succeeded',
       'failed',
       'cancelled',
       'timed_out',
       'worker_lost',
       'crashed',
       'incomplete',
       'preempted'
     ) THEN
    IF NEW.lease_id <> OLD.lease_id
       OR NEW.attempt <> OLD.attempt
       OR NEW.worker_id IS DISTINCT FROM OLD.worker_id
       OR NEW.exit_code IS DISTINCT FROM OLD.exit_code
       OR NEW.started_at IS DISTINCT FROM OLD.started_at
       OR NEW.finished_at IS DISTINCT FROM OLD.finished_at THEN
      RAISE EXCEPTION 'a terminal job cannot change execution results'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
    END IF;
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'invalid job state transition from % to %', OLD.state, NEW.state
    USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_state_transition';
END
$$;

CREATE FUNCTION job_log_chunks_append_only() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'TRUNCATE' AND NOT EXISTS (SELECT FROM job_log_chunks) THEN
    RETURN NULL;
  END IF;
  RAISE EXCEPTION 'job log chunks are append-only and cannot be changed or deleted'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_append_only';
END
$$;

CREATE FUNCTION job_log_chunks_sequence() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  last_seq BIGINT;
  last_end INTEGER;
BEGIN
  SELECT seq, byte_offset + octet_length(data::bytea)
    INTO last_seq, last_end
    FROM job_log_chunks
   WHERE job_id = NEW.job_id
   ORDER BY seq DESC
   LIMIT 1;
  IF last_seq IS NULL THEN
    IF NEW.seq <> 0 OR NEW.byte_offset <> 0 THEN
      RAISE EXCEPTION 'first job log chunk must start at seq 0 and byte_offset 0'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_sequence';
    END IF;
  ELSE
    IF NEW.seq <> last_seq + 1 OR NEW.byte_offset <> last_end THEN
      RAISE EXCEPTION 'job log chunk seq and byte_offset must advance contiguously'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'job_log_chunks_sequence';
    END IF;
  END IF;
  RETURN NEW;
END
$$;

CREATE FUNCTION job_log_chunks_notify() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  PERFORM pg_notify('watch', 'job-logs ' || NEW.job_id::text);
  RETURN NULL;
END
$$;

CREATE FUNCTION jobs_notify_log_watch() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.state IS DISTINCT FROM OLD.state THEN
    PERFORM pg_notify('watch', 'job-logs ' || NEW.id::text);
  END IF;
  RETURN NULL;
END
$$;

CREATE TABLE pairing_tokens (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  token_sha256 sha256 NOT NULL CONSTRAINT pairing_tokens_token_sha256_unique UNIQUE,
  labels TEXT[] NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  expires_at TIMESTAMPTZ NOT NULL,
  consumed_at TIMESTAMPTZ,
  consumed tautology GENERATED ALWAYS AS (
    CASE WHEN consumed_at IS NOT NULL THEN TRUE ELSE NULL END
  ) STORED,
  CONSTRAINT pairing_tokens_consumed_id UNIQUE (id, consumed),
  CONSTRAINT pairing_tokens_labels_valid CHECK (ci_labels_valid(labels)),
  CONSTRAINT pairing_tokens_short_lived CHECK (
    isfinite(created_at)
    AND isfinite(expires_at)
    AND expires_at > created_at
    AND expires_at <= created_at + INTERVAL '24 hours'
  ),
  CONSTRAINT pairing_tokens_consumed_within_life CHECK (
    consumed_at IS NULL
    OR (isfinite(consumed_at) AND consumed_at >= created_at AND consumed_at < expires_at)
  )
);

CREATE TABLE workers (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  name ci_worker_name NOT NULL,
  paired_from_token_id BIGINT NOT NULL CONSTRAINT workers_paired_from_token_id_unique UNIQUE,
  token_consumed tautology GENERATED ALWAYS AS (TRUE) STORED NOT NULL,
  token_sha256 sha256 CONSTRAINT workers_token_sha256_unique UNIQUE,
  status worker_status NOT NULL,
  os worker_os NOT NULL,
  arch worker_arch NOT NULL,
  cpu_cores positive_integer NOT NULL,
  memory_mib positive_integer NOT NULL,
  disk_free_mib non_negative_bigint NOT NULL,
  cap_nix BOOLEAN NOT NULL,
  cap_nix_eval_jobs BOOLEAN NOT NULL,
  cap_podman BOOLEAN NOT NULL,
  cap_docker BOOLEAN NOT NULL,
  cap_attic BOOLEAN NOT NULL,
  labels TEXT[] NOT NULL,
  max_concurrency positive_smallint NOT NULL,
  paused BOOLEAN NOT NULL,
  accepting_work BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  last_heartbeat_at TIMESTAMPTZ NOT NULL,
  revoked_at TIMESTAMPTZ,
  CONSTRAINT workers_of_a_consumed_pairing_token
    FOREIGN KEY (paired_from_token_id, token_consumed)
    REFERENCES pairing_tokens (id, consumed) ON DELETE RESTRICT,
  CONSTRAINT workers_os_arch_valid CHECK (
    (os = 'linux' AND arch IN ('x86_64', 'aarch64', 'i686'))
    OR (os = 'darwin' AND arch IN ('x86_64', 'aarch64'))
  ),
  CONSTRAINT workers_nix_eval_jobs_requires_nix CHECK (NOT cap_nix_eval_jobs OR cap_nix),
  CONSTRAINT workers_labels_valid CHECK (ci_labels_valid(labels)),
  CONSTRAINT workers_max_concurrency_max CHECK (max_concurrency <= 256),
  CONSTRAINT workers_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(last_heartbeat_at)
    AND last_heartbeat_at >= created_at
    AND (revoked_at IS NULL OR (isfinite(revoked_at) AND revoked_at >= last_heartbeat_at))
  ),
  CONSTRAINT workers_state CHECK (
    CASE status
      WHEN 'online' THEN revoked_at IS NULL AND token_sha256 IS NOT NULL
      WHEN 'offline' THEN
        revoked_at IS NULL AND token_sha256 IS NOT NULL AND NOT accepting_work
      WHEN 'draining' THEN
        revoked_at IS NULL AND token_sha256 IS NOT NULL AND NOT accepting_work
      WHEN 'revoked' THEN
        revoked_at IS NOT NULL AND token_sha256 IS NULL AND NOT accepting_work
      ELSE FALSE
    END
  )
);

CREATE TABLE projects (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT projects_public_id_unique UNIQUE,
  slug ci_slug NOT NULL CONSTRAINT projects_slug_unique UNIQUE,
  github_owner github_login NOT NULL,
  github_repo github_repo_name NOT NULL,
  github_repo_id positive_bigint NOT NULL CONSTRAINT projects_github_repo_id_unique UNIQUE,
  installation_id positive_bigint NOT NULL,
  default_branch non_empty_text NOT NULL,
  visibility project_visibility NOT NULL,
  trusted_authors_only BOOLEAN NOT NULL,
  trusted_authors TEXT[] NOT NULL,
  allow_forks BOOLEAN NOT NULL,
  default_labels TEXT[] NOT NULL,
  synced_config_toml ci_config_toml,
  config_override_toml ci_config_toml,
  enabled BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT projects_github_full_name_unique UNIQUE (github_owner, github_repo),
  CONSTRAINT projects_trusted_authors_valid CHECK (ci_github_logins_valid(trusted_authors)),
  CONSTRAINT projects_trust_policy_consistent CHECK (
    trusted_authors_only = (cardinality(trusted_authors) > 0)
    AND (NOT allow_forks OR trusted_authors_only)
  ),
  CONSTRAINT projects_default_labels_valid CHECK (ci_labels_valid(default_labels)),
  CONSTRAINT projects_timestamps_ordered CHECK (
    isfinite(created_at) AND isfinite(updated_at) AND updated_at >= created_at
  )
);

CREATE TABLE project_secrets (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
  name secret_name NOT NULL,
  branch_pattern branch_pattern NOT NULL,
  ciphertext sealed_sensitive NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT project_secrets_project_name_branch_unique
    UNIQUE (project_id, name, branch_pattern),
  CONSTRAINT project_secrets_ciphertext_length CHECK (
    octet_length(ciphertext::bytea) >= 31 AND octet_length(ciphertext::bytea) <= 65566
  ),
  CONSTRAINT project_secrets_timestamps_ordered CHECK (
    isfinite(created_at) AND isfinite(updated_at) AND updated_at >= created_at
  )
);

CREATE TABLE targets (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT targets_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  name target_name NOT NULL,
  kind job_kind NOT NULL,
  image non_empty_text,
  cpu_millicores positive_integer NOT NULL,
  memory_mib positive_integer NOT NULL,
  default_duration_seconds positive_integer NOT NULL,
  enabled BOOLEAN NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT targets_project_name_unique UNIQUE (project_id, name),
  CONSTRAINT targets_batch_kind CHECK (kind IN ('fuzz', 'mutation')),
  CONSTRAINT targets_timestamps_ordered CHECK (
    isfinite(created_at) AND isfinite(updated_at) AND updated_at >= created_at
  )
);

CREATE TABLE runs (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT runs_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES projects (id) ON DELETE RESTRICT,
  trigger_event run_trigger_event NOT NULL,
  ref_name git_ref_name NOT NULL,
  head_sha git_commit NOT NULL,
  base_sha git_commit,
  pr_number positive_integer,
  actor github_actor NOT NULL,
  state run_state NOT NULL,
  cancel_reason run_cancel_reason,
  version positive_bigint NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  started_at TIMESTAMPTZ,
  finished_at TIMESTAMPTZ,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT runs_pr_fields CHECK (
    (trigger_event = 'pull_request') = (pr_number IS NOT NULL)
    AND (trigger_event <> 'pull_request' OR (base_sha IS NOT NULL AND ref_name LIKE 'refs/pull/%'))
  ),
  CONSTRAINT runs_state CHECK (
    CASE state
      WHEN 'pending' THEN
        started_at IS NULL AND finished_at IS NULL AND cancel_reason IS NULL
      WHEN 'running' THEN
        started_at IS NOT NULL AND finished_at IS NULL AND cancel_reason IS NULL
      WHEN 'succeeded' THEN
        started_at IS NOT NULL AND finished_at IS NOT NULL AND cancel_reason IS NULL
      WHEN 'failed' THEN
        started_at IS NOT NULL AND finished_at IS NOT NULL AND cancel_reason IS NULL
      WHEN 'cancelled' THEN
        finished_at IS NOT NULL AND cancel_reason IS NOT NULL
      ELSE FALSE
    END
  ),
  CONSTRAINT runs_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
    AND (
      started_at IS NULL
      OR (isfinite(started_at) AND started_at >= created_at AND updated_at >= started_at)
    )
    AND (
      finished_at IS NULL
      OR (
        isfinite(finished_at)
        AND finished_at >= created_at
        AND (started_at IS NULL OR finished_at >= started_at)
        AND updated_at >= finished_at
      )
    )
  )
);

CREATE TABLE jobs (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT jobs_public_id_unique UNIQUE,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  target_id BIGINT REFERENCES targets (id) ON DELETE RESTRICT,
  name job_name NOT NULL,
  kind job_kind NOT NULL,
  depends_on TEXT[] NOT NULL,
  required_arch worker_arch NOT NULL,
  required_labels TEXT[] NOT NULL,
  spec_json JSONB NOT NULL,
  state job_state NOT NULL,
  attempt non_negative_smallint NOT NULL,
  max_attempts positive_smallint NOT NULL,
  worker_id BIGINT REFERENCES workers (id) ON DELETE RESTRICT,
  lease_id non_negative_bigint NOT NULL,
  lease_expires_at TIMESTAMPTZ,
  github_check_run_id positive_bigint,
  summary_markdown ci_summary_markdown,
  summary_json JSONB NOT NULL,
  exit_code INTEGER,
  created_at TIMESTAMPTZ NOT NULL,
  started_at TIMESTAMPTZ,
  stopping_at TIMESTAMPTZ,
  finished_at TIMESTAMPTZ,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT jobs_run_name_unique UNIQUE (run_id, name),
  CONSTRAINT jobs_target_kind_batch CHECK (
    target_id IS NULL OR kind IN ('fuzz', 'mutation')
  ),
  CONSTRAINT jobs_depends_on_valid CHECK (
    ci_job_names_valid(depends_on) AND NOT (name::text = ANY(depends_on))
  ),
  CONSTRAINT jobs_required_labels_valid CHECK (ci_labels_valid(required_labels)),
  CONSTRAINT jobs_spec_json_object CHECK (jsonb_typeof(spec_json) = 'object'),
  CONSTRAINT jobs_summary_json_object CHECK (jsonb_typeof(summary_json) = 'object'),
  CONSTRAINT jobs_max_attempts_max CHECK (max_attempts <= 100),
  CONSTRAINT jobs_attempt_within_max CHECK (attempt <= max_attempts),
  CONSTRAINT jobs_state CHECK (
    CASE state
      WHEN 'queued' THEN
        worker_id IS NULL
        AND lease_expires_at IS NULL
        AND started_at IS NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt < max_attempts
      WHEN 'leased' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt > 0
      WHEN 'running' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NOT NULL
        AND stopping_at IS NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND summary_markdown IS NULL
        AND attempt > 0
      WHEN 'stopping' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NOT NULL
        AND started_at IS NOT NULL
        AND stopping_at IS NOT NULL
        AND finished_at IS NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'succeeded' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND exit_code = 0
        AND attempt > 0
      WHEN 'failed' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND (exit_code IS NULL OR exit_code <> 0)
        AND attempt > 0
      WHEN 'cancelled' THEN
        lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND (worker_id IS NULL OR (lease_id > 0 AND attempt > 0))
        AND (started_at IS NULL OR worker_id IS NOT NULL)
      WHEN 'timed_out' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'worker_lost' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      WHEN 'crashed' THEN
        kind = 'fuzz'
        AND worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND attempt > 0
      WHEN 'incomplete' THEN
        kind = 'mutation'
        AND worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND started_at IS NOT NULL
        AND finished_at IS NOT NULL
        AND attempt > 0
      WHEN 'preempted' THEN
        worker_id IS NOT NULL
        AND lease_id > 0
        AND lease_expires_at IS NULL
        AND finished_at IS NOT NULL
        AND exit_code IS NULL
        AND attempt > 0
      ELSE FALSE
    END
  ),
  CONSTRAINT jobs_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
    AND (
      lease_expires_at IS NULL
      OR (isfinite(lease_expires_at) AND lease_expires_at > created_at)
    )
    AND (
      started_at IS NULL
      OR (isfinite(started_at) AND started_at >= created_at AND updated_at >= started_at)
    )
    AND (
      stopping_at IS NULL
      OR (
        started_at IS NOT NULL
        AND isfinite(stopping_at)
        AND stopping_at >= started_at
        AND updated_at >= stopping_at
      )
    )
    AND (
      finished_at IS NULL
      OR (
        isfinite(finished_at)
        AND finished_at >= created_at
        AND (started_at IS NULL OR finished_at >= started_at)
        AND (stopping_at IS NULL OR finished_at >= stopping_at)
        AND updated_at >= finished_at
      )
    )
  )
);

CREATE TABLE job_log_chunks (
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE RESTRICT,
  seq non_negative_bigint NOT NULL,
  stream job_log_stream NOT NULL,
  data job_log_chunk_data NOT NULL,
  byte_offset non_negative_integer NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (job_id, seq),
  CONSTRAINT job_log_chunks_byte_cap CHECK (
    byte_offset::bigint + octet_length(data::bytea)::bigint <= 16777216
  ),
  CONSTRAINT job_log_chunks_created_at_finite CHECK (isfinite(created_at))
);

CREATE TABLE job_artifacts (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT job_artifacts_public_id_unique UNIQUE,
  job_id BIGINT NOT NULL REFERENCES jobs (id) ON DELETE RESTRICT,
  kind artifact_kind NOT NULL,
  relative_path artifact_relative_path NOT NULL,
  size_bytes non_negative_bigint NOT NULL,
  sha256 sha256 NOT NULL,
  metadata_json JSONB NOT NULL,
  acknowledged_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT job_artifacts_job_path_unique UNIQUE (job_id, relative_path),
  CONSTRAINT job_artifacts_state CHECK (
    CASE kind
      WHEN 'crash' THEN TRUE
      WHEN 'corpus_summary' THEN acknowledged_at IS NULL
      WHEN 'mutation_report' THEN acknowledged_at IS NULL
      ELSE FALSE
    END
  ),
  CONSTRAINT job_artifacts_acknowledged_after_created CHECK (acknowledged_at >= created_at),
  CONSTRAINT job_artifacts_metadata_json_object CHECK (jsonb_typeof(metadata_json) = 'object'),
  CONSTRAINT job_artifacts_timestamps_finite CHECK (
    isfinite(created_at) AND (acknowledged_at IS NULL OR isfinite(acknowledged_at))
  )
);

CREATE FUNCTION jobs_match_run_and_target() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  run_project_id BIGINT;
  target_project_id BIGINT;
  target_kind job_kind;
BEGIN
  IF NEW.target_id IS NULL THEN
    RETURN NULL;
  END IF;
  SELECT project_id INTO run_project_id FROM runs WHERE id = NEW.run_id FOR KEY SHARE;
  SELECT project_id, kind INTO target_project_id, target_kind
    FROM targets WHERE id = NEW.target_id FOR KEY SHARE;
  IF run_project_id <> target_project_id OR NEW.kind <> target_kind THEN
    RAISE EXCEPTION 'a job target matches its run''s project and job kind'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'jobs_match_run_and_target';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER jobs_match_run_and_target
  AFTER INSERT OR UPDATE OF run_id, target_id, kind ON jobs
  DEFERRABLE INITIALLY IMMEDIATE
  FOR EACH ROW EXECUTE FUNCTION jobs_match_run_and_target();

CREATE FUNCTION targets_keep_jobs_aligned() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.project_id <> OLD.project_id OR NEW.kind <> OLD.kind) AND EXISTS (
    SELECT 1
      FROM jobs
      JOIN runs ON runs.id = jobs.run_id
     WHERE jobs.target_id = NEW.id
       AND (runs.project_id <> NEW.project_id OR jobs.kind <> NEW.kind)
  ) THEN
    RAISE EXCEPTION 'a target''s project and kind stay aligned with its jobs'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'targets_keep_jobs_aligned';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER targets_keep_jobs_aligned
  AFTER UPDATE OF project_id, kind ON targets
  DEFERRABLE INITIALLY IMMEDIATE
  FOR EACH ROW EXECUTE FUNCTION targets_keep_jobs_aligned();

CREATE FUNCTION job_artifacts_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.job_id <> OLD.job_id
     OR NEW.kind <> OLD.kind
     OR NEW.relative_path <> OLD.relative_path
     OR NEW.size_bytes <> OLD.size_bytes
     OR NEW.sha256 <> OLD.sha256
     OR NEW.metadata_json <> OLD.metadata_json
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'job_artifacts metadata is immutable after creation'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'job_artifacts_immutable';
  END IF;
  IF OLD.acknowledged_at IS NOT NULL
     AND NEW.acknowledged_at IS DISTINCT FROM OLD.acknowledged_at THEN
    RAISE EXCEPTION 'acknowledged_at cannot be cleared or changed once set'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'job_artifacts_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE UNIQUE INDEX pairing_tokens_unconsumed_token
  ON pairing_tokens (token_sha256) WHERE consumed_at IS NULL;

CREATE INDEX pairing_tokens_unconsumed_by_expiry
  ON pairing_tokens (expires_at) WHERE consumed_at IS NULL;

CREATE UNIQUE INDEX workers_name_unique_active
  ON workers (name) WHERE status <> 'revoked';

CREATE INDEX workers_schedulable_by_arch
  ON workers (arch, last_heartbeat_at)
  WHERE status = 'online' AND NOT paused AND accepting_work;

CREATE INDEX workers_online_by_heartbeat
  ON workers (last_heartbeat_at) WHERE status = 'online';

CREATE INDEX project_secrets_by_project ON project_secrets (project_id, name);

CREATE INDEX targets_of_a_project ON targets (project_id, kind, name);

CREATE INDEX runs_by_project_created ON runs (project_id, created_at DESC, id DESC);

CREATE INDEX runs_active_by_project_ref
  ON runs (project_id, ref_name, id) WHERE state IN ('pending', 'running');

CREATE INDEX jobs_by_run ON jobs (run_id, id);

CREATE INDEX jobs_by_target ON jobs (target_id) WHERE target_id IS NOT NULL;

CREATE INDEX jobs_queued_by_arch
  ON jobs (required_arch, created_at, id) WHERE state = 'queued';

CREATE INDEX jobs_active_leases_by_worker
  ON jobs (worker_id, lease_expires_at) WHERE state IN ('leased', 'running', 'stopping');

CREATE INDEX jobs_active_leases_by_expiry
  ON jobs (lease_expires_at) WHERE state IN ('leased', 'running', 'stopping');

CREATE UNIQUE INDEX jobs_github_check_run_id_unique
  ON jobs (github_check_run_id) WHERE github_check_run_id IS NOT NULL;

CREATE INDEX job_artifacts_of_a_job ON job_artifacts (job_id, id);

CREATE INDEX job_artifacts_retention_candidates
  ON job_artifacts (created_at, id)
  WHERE kind = 'mutation_report' OR (kind = 'crash' AND acknowledged_at IS NOT NULL);

CREATE INDEX job_artifacts_unacknowledged_crashes
  ON job_artifacts (created_at, id)
  WHERE kind = 'crash' AND acknowledged_at IS NULL;

CREATE TRIGGER pairing_tokens_immutable BEFORE UPDATE ON pairing_tokens
  FOR EACH ROW EXECUTE FUNCTION pairing_tokens_immutable();

CREATE TRIGGER job_artifacts_immutable BEFORE UPDATE ON job_artifacts
  FOR EACH ROW EXECUTE FUNCTION job_artifacts_immutable();

CREATE TRIGGER workers_revoked_is_terminal BEFORE UPDATE ON workers
  FOR EACH ROW EXECUTE FUNCTION workers_revoked_is_terminal();

CREATE TRIGGER runs_state_transition BEFORE UPDATE ON runs
  FOR EACH ROW EXECUTE FUNCTION runs_state_transition();

CREATE TRIGGER jobs_state_transition BEFORE UPDATE ON jobs
  FOR EACH ROW EXECUTE FUNCTION jobs_state_transition();

CREATE TRIGGER jobs_notify_log_watch AFTER UPDATE OF state ON jobs
  FOR EACH ROW EXECUTE FUNCTION jobs_notify_log_watch();

CREATE TRIGGER job_log_chunks_append_only BEFORE UPDATE OR DELETE ON job_log_chunks
  FOR EACH ROW EXECUTE FUNCTION job_log_chunks_append_only();

CREATE TRIGGER job_log_chunks_append_only_truncate BEFORE TRUNCATE ON job_log_chunks
  FOR EACH STATEMENT EXECUTE FUNCTION job_log_chunks_append_only();

CREATE TRIGGER job_log_chunks_sequence BEFORE INSERT ON job_log_chunks
  FOR EACH ROW EXECUTE FUNCTION job_log_chunks_sequence();

CREATE TRIGGER job_log_chunks_notify AFTER INSERT ON job_log_chunks
  FOR EACH ROW EXECUTE FUNCTION job_log_chunks_notify();
