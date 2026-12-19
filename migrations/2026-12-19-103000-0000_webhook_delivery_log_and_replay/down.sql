DROP INDEX github_webhook_deliveries_replayed_from;
DROP INDEX github_webhook_deliveries_payload_expiry;
DROP INDEX github_webhook_deliveries_unmatched_received;
DROP INDEX github_webhook_deliveries_by_project_received;

ALTER TABLE github_webhook_deliveries
  DROP COLUMN payload_pruned_at,
  DROP COLUMN payload_expires_at,
  DROP COLUMN payload_bytes,
  DROP COLUMN payload,
  DROP COLUMN replayed_from_delivery_id,
  DROP COLUMN job_id,
  DROP COLUMN run_id,
  DROP COLUMN actor,
  DROP COLUMN head_sha,
  DROP COLUMN ref_name,
  DROP COLUMN action,
  DROP COLUMN github_repo_id,
  DROP COLUMN project_id,
  DROP COLUMN http_status,
  DROP COLUMN reason,
  DROP COLUMN status;

DROP TYPE webhook_delivery_status;
