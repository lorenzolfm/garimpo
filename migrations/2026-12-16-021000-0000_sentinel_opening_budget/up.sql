CREATE INDEX sentinel_actions_completed_openings
  ON sentinel_actions (completed_at)
  WHERE status = 'succeeded' AND kind IN ('open', 'reopen', 'file_issue');

CREATE INDEX outbox_live_action_delivery
  ON outbox (address, (jsonb_extract_path_text(payload, 'action_id')))
  WHERE dead_at IS NULL AND expired_at IS NULL
    AND jsonb_extract_path_text(payload, 'action_id') IS NOT NULL;
