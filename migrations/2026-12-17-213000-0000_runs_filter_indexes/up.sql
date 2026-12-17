CREATE INDEX runs_by_actor_id
  ON runs (actor, id DESC);

CREATE INDEX runs_by_project_actor_id
  ON runs (project_id, actor, id DESC);

CREATE INDEX runs_by_trigger_event_id
  ON runs (trigger_event, id DESC);

CREATE INDEX runs_by_project_trigger_event_id
  ON runs (project_id, trigger_event, id DESC);

CREATE INDEX runs_by_ref_id
  ON runs (ref_name, id DESC);

CREATE INDEX runs_by_head_sha_id
  ON runs (head_sha, id DESC);
