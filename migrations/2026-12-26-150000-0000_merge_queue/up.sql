CREATE TYPE merge_queue_pause_cause AS ENUM (
  'work_failed',
  'client_tree_differs',
  'landed_tree_differs',
  'main_kept_moving',
  'rule_missing',
  'main_is_red'
);

CREATE TYPE merge_queue_leave_reason AS ENUM (
  'landed',
  'failed',
  'conflict',
  'changed',
  'closed',
  'withdrawn'
);

CREATE TYPE merge_queue_give_up_cause AS ENUM (
  'main_moved',
  'entry_left',
  'nothing_lands',
  'main_is_red',
  'client_tree_differs'
);

CREATE TYPE merge_queue_run_result AS ENUM ('passed', 'failed');

CREATE TABLE merge_queue_lines (
  project_id BIGINT PRIMARY KEY REFERENCES projects (id) ON DELETE RESTRICT,
  main_moves_in_a_row non_negative_smallint,
  pause_cause merge_queue_pause_cause,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT merge_queue_lines_run_or_paused CHECK (
    num_nonnulls(main_moves_in_a_row, pause_cause) = 1
  ),
  CONSTRAINT merge_queue_lines_main_moves_below_limit CHECK (main_moves_in_a_row < 3),
  CONSTRAINT merge_queue_lines_times_valid CHECK (
    isfinite(created_at) AND isfinite(updated_at) AND updated_at >= created_at
  )
);

CREATE TABLE merge_queue_entries (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT merge_queue_entries_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES merge_queue_lines (project_id) ON DELETE RESTRICT,
  pr_number positive_integer NOT NULL,
  head_sha git_commit NOT NULL,
  place SMALLINT,
  left_reason merge_queue_leave_reason,
  joined_at TIMESTAMPTZ NOT NULL,
  left_at TIMESTAMPTZ,
  CONSTRAINT merge_queue_entries_id_project_unique UNIQUE (id, project_id),
  CONSTRAINT merge_queue_entries_place_unique UNIQUE (project_id, place)
    DEFERRABLE INITIALLY IMMEDIATE,
  CONSTRAINT merge_queue_entries_at_most_a_hundred CHECK (place BETWEEN 1 AND 100),
  CONSTRAINT merge_queue_entries_wait_or_left CHECK (
    (place IS NULL) = (left_reason IS NOT NULL)
    AND (left_at IS NULL) = (left_reason IS NULL)
  ),
  CONSTRAINT merge_queue_entries_times_valid CHECK (
    isfinite(joined_at) AND (left_at IS NULL OR left_at >= joined_at AND isfinite(left_at))
  )
);

CREATE UNIQUE INDEX merge_queue_entries_one_per_pull_request
  ON merge_queue_entries (project_id, pr_number) WHERE left_reason IS NULL;

CREATE FUNCTION merge_queue_entries_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.left_reason IS NOT NULL THEN
    RAISE EXCEPTION 'an entry that has left the line never changes'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_entries_transitions';
  END IF;
  IF (NEW.id, NEW.public_id, NEW.project_id, NEW.pr_number, NEW.head_sha, NEW.joined_at)
    IS DISTINCT FROM
     (OLD.id, OLD.public_id, OLD.project_id, OLD.pr_number, OLD.head_sha, OLD.joined_at) THEN
    RAISE EXCEPTION 'an entry keeps its pull request and its commit'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_entries_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER merge_queue_entries_transitions BEFORE UPDATE ON merge_queue_entries
  FOR EACH ROW EXECUTE FUNCTION merge_queue_entries_transitions();

CREATE TABLE merge_queue_batches (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT merge_queue_batches_public_id_unique UNIQUE,
  project_id BIGINT NOT NULL REFERENCES merge_queue_lines (project_id) ON DELETE RESTRICT,
  main_sha git_commit NOT NULL,
  entry_count positive_smallint NOT NULL,
  landed_run_number positive_smallint,
  give_up_cause merge_queue_give_up_cause,
  formed_at TIMESTAMPTZ NOT NULL,
  ended_at TIMESTAMPTZ,
  landed tautology GENERATED ALWAYS AS (
    CASE WHEN landed_run_number IS NOT NULL THEN TRUE ELSE NULL END
  ) STORED,
  CONSTRAINT merge_queue_batches_id_project_unique UNIQUE (id, project_id),
  CONSTRAINT merge_queue_batches_at_most_four CHECK (entry_count <= 4),
  CONSTRAINT merge_queue_batches_landed_or_given_up CHECK (
    num_nonnulls(landed_run_number, give_up_cause) = num_nonnulls(ended_at)
  ),
  CONSTRAINT merge_queue_batches_times_valid CHECK (
    isfinite(formed_at) AND (ended_at IS NULL OR ended_at >= formed_at AND isfinite(ended_at))
  )
);

CREATE UNIQUE INDEX merge_queue_batches_one_open
  ON merge_queue_batches (project_id) WHERE ended_at IS NULL;

CREATE FUNCTION merge_queue_batches_transitions() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF EXISTS (
      SELECT FROM merge_queue_lines
      WHERE project_id = NEW.project_id AND pause_cause IS NOT NULL
    ) THEN
      RAISE EXCEPTION 'a paused line forms no batch'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batches_transitions';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.ended_at IS NOT NULL THEN
    RAISE EXCEPTION 'a batch that has ended never changes'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batches_transitions';
  END IF;
  IF (NEW.id, NEW.public_id, NEW.project_id, NEW.main_sha, NEW.entry_count, NEW.formed_at)
    IS DISTINCT FROM
     (OLD.id, OLD.public_id, OLD.project_id, OLD.main_sha, OLD.entry_count, OLD.formed_at) THEN
    RAISE EXCEPTION 'a batch keeps its commit of main and its number of entries'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batches_transitions';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER merge_queue_batches_transitions
  BEFORE INSERT OR UPDATE ON merge_queue_batches
  FOR EACH ROW EXECUTE FUNCTION merge_queue_batches_transitions();

CREATE TABLE merge_queue_batch_entries (
  batch_id BIGINT NOT NULL,
  place positive_smallint NOT NULL,
  project_id BIGINT NOT NULL,
  entry_id BIGINT NOT NULL,
  combined_sha git_commit,
  PRIMARY KEY (batch_id, place),
  CONSTRAINT merge_queue_batch_entries_entry_unique UNIQUE (batch_id, entry_id),
  CONSTRAINT merge_queue_batch_entries_commit_unique UNIQUE (batch_id, combined_sha),
  CONSTRAINT merge_queue_batch_entries_batch_fkey FOREIGN KEY (batch_id, project_id)
    REFERENCES merge_queue_batches (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT merge_queue_batch_entries_entry_fkey FOREIGN KEY (entry_id, project_id)
    REFERENCES merge_queue_entries (id, project_id) ON DELETE RESTRICT
);

CREATE INDEX merge_queue_batch_entries_by_entry ON merge_queue_batch_entries (entry_id);

CREATE FUNCTION merge_queue_batches_entry_count() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (SELECT count(*) FROM merge_queue_batch_entries WHERE batch_id = NEW.id)
    <> NEW.entry_count THEN
    RAISE EXCEPTION 'a batch forms with all its entries'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batches_entry_count';
  END IF;
  RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER merge_queue_batches_entry_count
  AFTER INSERT ON merge_queue_batches DEFERRABLE INITIALLY DEFERRED
  FOR EACH ROW EXECUTE FUNCTION merge_queue_batches_entry_count();

CREATE TABLE merge_queue_batch_runs (
  batch_id BIGINT NOT NULL,
  number positive_smallint NOT NULL,
  project_id BIGINT NOT NULL,
  last_place positive_smallint NOT NULL,
  run_id BIGINT NOT NULL REFERENCES runs (id) ON DELETE RESTRICT,
  result merge_queue_run_result,
  created_at TIMESTAMPTZ NOT NULL,
  finished_at TIMESTAMPTZ,
  passed tautology GENERATED ALWAYS AS (
    CASE WHEN result = 'passed' THEN TRUE ELSE NULL END
  ) STORED,
  PRIMARY KEY (batch_id, number),
  CONSTRAINT merge_queue_batch_runs_passed UNIQUE (batch_id, number, passed),
  CONSTRAINT merge_queue_batch_runs_at_most_four CHECK (number <= 4),
  CONSTRAINT merge_queue_batch_runs_batch_fkey FOREIGN KEY (batch_id, project_id)
    REFERENCES merge_queue_batches (id, project_id) ON DELETE RESTRICT,
  CONSTRAINT merge_queue_batch_runs_last_place_fkey FOREIGN KEY (batch_id, last_place)
    REFERENCES merge_queue_batch_entries (batch_id, place) ON DELETE RESTRICT,
  CONSTRAINT merge_queue_batch_runs_finished_with_a_result CHECK (
    (finished_at IS NULL) = (result IS NULL)
  ),
  CONSTRAINT merge_queue_batch_runs_times_valid CHECK (
    isfinite(created_at)
    AND (finished_at IS NULL OR finished_at >= created_at AND isfinite(finished_at))
  )
);

CREATE UNIQUE INDEX merge_queue_batch_runs_one_unfinished
  ON merge_queue_batch_runs (batch_id) WHERE result IS NULL;

CREATE INDEX merge_queue_batch_runs_by_run ON merge_queue_batch_runs (run_id);

ALTER TABLE merge_queue_batches
  ADD CONSTRAINT merge_queue_batches_landed_run_passed
    FOREIGN KEY (id, landed_run_number, landed)
    REFERENCES merge_queue_batch_runs (batch_id, number, passed);

CREATE FUNCTION merge_queue_batch_entries_fixed() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF EXISTS (
      SELECT FROM merge_queue_batches WHERE id = NEW.batch_id AND entry_count >= NEW.place
    ) AND EXISTS (
      SELECT FROM merge_queue_entries WHERE id = NEW.entry_id AND left_reason IS NULL
    ) THEN
      RETURN NEW;
    END IF;
    RAISE EXCEPTION 'a batch takes entries that wait in the line, and no more than it says'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batch_entries_fixed';
  END IF;
  IF TG_OP = 'UPDATE' THEN
    IF OLD.combined_sha IS NULL
      AND (NEW.batch_id, NEW.place, NEW.project_id, NEW.entry_id)
        = (OLD.batch_id, OLD.place, OLD.project_id, OLD.entry_id)
      AND EXISTS (SELECT FROM merge_queue_batches WHERE id = OLD.batch_id AND ended_at IS NULL)
      AND NOT EXISTS (SELECT FROM merge_queue_batch_runs WHERE batch_id = OLD.batch_id) THEN
      RETURN NEW;
    END IF;
  END IF;
  RAISE EXCEPTION 'an open batch combines each entry once, before its first run, and keeps them all'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batch_entries_fixed';
END
$$;

CREATE TRIGGER merge_queue_batch_entries_fixed
  BEFORE INSERT OR UPDATE OR DELETE ON merge_queue_batch_entries
  FOR EACH ROW EXECUTE FUNCTION merge_queue_batch_entries_fixed();

CREATE FUNCTION merge_queue_batch_runs_check() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NOT EXISTS (
      SELECT FROM merge_queue_batches AS batch
      JOIN merge_queue_batch_entries AS entry
        ON entry.batch_id = batch.id AND entry.place = NEW.last_place
      JOIN runs AS run
        ON run.project_id = batch.project_id
        AND run.base_sha = batch.main_sha
        AND run.head_sha = entry.combined_sha
      WHERE batch.id = NEW.batch_id
        AND batch.ended_at IS NULL
        AND run.id = NEW.run_id
        AND run.trigger_event = 'pull_request'
    ) THEN
      RAISE EXCEPTION 'a run of an open batch tests one of its commits, on its commit of main'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batch_runs_check';
    END IF;
    IF EXISTS (
      SELECT FROM merge_queue_batch_runs AS earlier
      JOIN runs AS run ON run.id = earlier.run_id
      WHERE earlier.batch_id = NEW.batch_id
        AND earlier.run_id = NEW.run_id
        AND run.state = 'failed'
    ) THEN
      RAISE EXCEPTION 'a failed run counts again only once it runs again'
        USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batch_runs_check';
    END IF;
  ELSIF TG_OP = 'DELETE' OR OLD.result IS NOT NULL
    OR EXISTS (SELECT FROM merge_queue_batches WHERE id = OLD.batch_id AND ended_at IS NOT NULL)
    OR (NEW.batch_id, NEW.number, NEW.project_id, NEW.last_place, NEW.run_id, NEW.created_at)
      IS DISTINCT FROM
       (OLD.batch_id, OLD.number, OLD.project_id, OLD.last_place, OLD.run_id, OLD.created_at) THEN
    RAISE EXCEPTION 'each run of an open batch gets its result once, and stays'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batch_runs_check';
  END IF;
  IF NEW.result IS NOT NULL AND NOT EXISTS (
    SELECT FROM runs
    WHERE id = NEW.run_id
      AND state = CASE NEW.result
        WHEN 'passed' THEN 'succeeded'::run_state
        WHEN 'failed' THEN 'failed'::run_state
      END
  ) THEN
    RAISE EXCEPTION 'the result of a batch run is that of its run'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'merge_queue_batch_runs_check';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER merge_queue_batch_runs_check
  BEFORE INSERT OR UPDATE OR DELETE ON merge_queue_batch_runs
  FOR EACH ROW EXECUTE FUNCTION merge_queue_batch_runs_check();
