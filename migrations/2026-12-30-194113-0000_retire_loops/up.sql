CREATE FUNCTION analyses_without_tour() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  NEW.tour_json := '[]'::JSONB;
  RETURN NEW;
END
$$;

CREATE TRIGGER analyses_without_tour BEFORE INSERT ON analyses
  FOR EACH ROW WHEN (NEW.kind IN ('observe', 'investigate') AND NEW.tour_json IS NULL)
  EXECUTE FUNCTION analyses_without_tour();

WITH cancelled AS (
  UPDATE analyses
  SET state = 'cancelled', lease_expires_at = NULL, deadline_at = NULL,
      finished_at = greatest(now(), requested_at)
  WHERE kind IN ('suggest', 'revise') AND state IN ('queued', 'leased', 'verifying')
  RETURNING id
)
UPDATE mcp_tokens
SET revoked_at = greatest(now(), created_at), token_sha256 = NULL
WHERE analysis_id IN (SELECT id FROM cancelled) AND revoked_at IS NULL;

INSERT INTO crons (key, enabled, changed_at, changed_by_admin_user_id)
SELECT 'follow-issues', enabled, changed_at, changed_by_admin_user_id
FROM crons WHERE key = 'track-suggestions'
ON CONFLICT (key) DO NOTHING;
