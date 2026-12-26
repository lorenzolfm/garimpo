UPDATE sentinel_findings
SET hold_reason = 'muted in sentinel.toml: '
  || substr(hold_reason, length('muted in Sentinel''s settings: ') + 1)
WHERE starts_with(hold_reason, 'muted in Sentinel''s settings: ');

UPDATE sentinel_findings
SET hold_reason = 'Sentinel has no sentinel.toml, so it can''t file issues'
WHERE hold_reason = 'Sentinel isn''t set up here, so it can''t file issues';

UPDATE sentinel_actions
SET reason = 'muted in sentinel.toml: '
  || substr(reason, length('muted in Sentinel''s settings: ') + 1)
WHERE kind = 'hold' AND starts_with(reason, 'muted in Sentinel''s settings: ');

UPDATE sentinel_actions
SET reason = 'Sentinel has no sentinel.toml, so it can''t file issues'
WHERE kind = 'hold' AND reason = 'Sentinel isn''t set up here, so it can''t file issues';
