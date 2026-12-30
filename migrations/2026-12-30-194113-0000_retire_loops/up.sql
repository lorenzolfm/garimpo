ALTER TABLE analyses ALTER COLUMN tour_json DROP NOT NULL;

INSERT INTO crons (key, enabled, changed_at, changed_by_admin_user_id)
SELECT 'follow-issues', enabled, changed_at, changed_by_admin_user_id
FROM crons WHERE key = 'track-suggestions'
ON CONFLICT (key) DO NOTHING;
