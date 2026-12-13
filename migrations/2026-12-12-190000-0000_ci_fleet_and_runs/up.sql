CREATE TYPE ci_job_type AS ENUM (
  'nix_build',
  'cargo_test',
  'fuzz',
  'mutants'
);

CREATE TYPE ci_run_status AS ENUM (
  'queued',
  'running',
  'succeeded',
  'failed'
);

CREATE DOMAIN pairing_token_blind_index AS blind_index
  CONSTRAINT pairing_token_blind_index_kind CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0005'::bytea
  );

CREATE DOMAIN worker_credential_blind_index AS blind_index
  CONSTRAINT worker_credential_blind_index_kind CHECK (
    substring(VALUE FROM 1 FOR 2) = '\x0006'::bytea
  );

CREATE TABLE ci_machines (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL UNIQUE,
  name TEXT NOT NULL UNIQUE CHECK (length(name) > 0 AND char_length(name) <= 128),
  os TEXT NOT NULL CHECK (length(os) > 0 AND char_length(os) <= 64),
  arch TEXT NOT NULL CHECK (length(arch) > 0 AND char_length(arch) <= 64),
  nix_system TEXT NOT NULL CHECK (length(nix_system) > 0 AND char_length(nix_system) <= 64),
  cpu_cores positive_integer NOT NULL,
  credential_blind_index worker_credential_blind_index NOT NULL UNIQUE,
  credential_sealed sealed_sensitive NOT NULL,
  last_heartbeat_at TIMESTAMPTZ NOT NULL,
  created_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE ci_pairing_tokens (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  token_blind_index pairing_token_blind_index NOT NULL UNIQUE,
  token_sealed sealed_sensitive NOT NULL,
  label TEXT NOT NULL DEFAULT '' CHECK (char_length(label) <= 128),
  expires_at TIMESTAMPTZ NOT NULL,
  used_at TIMESTAMPTZ,
  used_by_machine_id BIGINT REFERENCES ci_machines(id) ON DELETE SET NULL,
  created_at TIMESTAMPTZ NOT NULL,
  CHECK (expires_at > created_at),
  CHECK ((used_at IS NULL) = (used_by_machine_id IS NULL))
);

CREATE TABLE ci_projects (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL UNIQUE,
  name TEXT NOT NULL UNIQUE CHECK (length(name) > 0 AND char_length(name) <= 128),
  repo_url TEXT NOT NULL CHECK (length(repo_url) > 0 AND char_length(repo_url) <= 512),
  default_branch TEXT NOT NULL CHECK (length(default_branch) > 0 AND char_length(default_branch) <= 128),
  target_nix_system TEXT NOT NULL CHECK (length(target_nix_system) > 0 AND char_length(target_nix_system) <= 64),
  created_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE ci_runs (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL UNIQUE,
  project_id BIGINT NOT NULL REFERENCES ci_projects(id) ON DELETE CASCADE,
  machine_id BIGINT REFERENCES ci_machines(id) ON DELETE SET NULL,
  git_ref TEXT NOT NULL CHECK (length(git_ref) > 0 AND char_length(git_ref) <= 256),
  job_type ci_job_type NOT NULL,
  target_nix_system TEXT NOT NULL CHECK (length(target_nix_system) > 0 AND char_length(target_nix_system) <= 64),
  status ci_run_status NOT NULL,
  exit_code INTEGER,
  log_tail TEXT NOT NULL DEFAULT '',
  created_at TIMESTAMPTZ NOT NULL,
  started_at TIMESTAMPTZ,
  finished_at TIMESTAMPTZ
);

CREATE INDEX ci_runs_queued_by_system_idx
  ON ci_runs (target_nix_system, created_at, id)
  WHERE status = 'queued';

CREATE INDEX ci_runs_created_at_idx
  ON ci_runs (created_at DESC, id DESC);
