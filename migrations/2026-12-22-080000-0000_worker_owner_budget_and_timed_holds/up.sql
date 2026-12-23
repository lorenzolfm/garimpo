ALTER TYPE worker_gate_kind ADD VALUE 'pressure';

CREATE TYPE worker_owner_budget AS ENUM ('away', 'present', 'suspended');

ALTER TABLE workers
  ADD COLUMN owner_budget worker_owner_budget,
  ADD CONSTRAINT workers_owner_budget_has_budget CHECK (
    owner_budget IS NULL OR budget_cores_millicores IS NOT NULL
  );

ALTER TABLE job_worker_gate_releases
  ADD COLUMN held_until TIMESTAMPTZ,
  DROP CONSTRAINT job_worker_gate_releases_held_at_valid,
  ADD CONSTRAINT job_worker_gate_releases_held_at_valid CHECK (
    (held_until IS NOT NULL OR (release_count >= 2) = (held_at IS NOT NULL))
    AND (held_at IS NULL OR (isfinite(held_at) AND held_at <= updated_at))
    AND (
      held_until IS NULL
      OR (held_at IS NOT NULL AND isfinite(held_until) AND held_until > held_at)
    )
  );
