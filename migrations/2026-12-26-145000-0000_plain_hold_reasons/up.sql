UPDATE sentinel_findings
SET hold_reason = CASE
  WHEN hold_reason = 'max_suggestions_per_hour reached'
    THEN 'this hour''s suggestions are used up'
  WHEN hold_reason = 'max_suggestions_per_day reached'
    THEN 'today''s suggestions are used up'
  WHEN starts_with(hold_reason, 'max_suggestions_per_repo_per_hour reached for ')
    THEN 'this hour''s suggestions for '
      || substr(hold_reason, length('max_suggestions_per_repo_per_hour reached for ') + 1)
      || ' are used up'
  WHEN starts_with(hold_reason, 'max_suggestions_per_repo_per_day reached for ')
    THEN 'today''s suggestions for '
      || substr(hold_reason, length('max_suggestions_per_repo_per_day reached for ') + 1)
      || ' are used up'
  WHEN hold_reason = 'below min_severity'
    THEN 'its severity is below the lowest that Sentinel suggests'
  WHEN hold_reason = 'issue outside the project repository'
    THEN 'its issue is outside the project''s repository'
  WHEN starts_with(hold_reason, 'muted by a change someone accepted: Mute finding ')
    THEN 'muted by a change someone accepted: '
      || 'Mute a problem that people keep closing as not planned'
  WHEN starts_with(hold_reason, 'muted in sentinel.toml: ')
    THEN 'muted in Sentinel''s settings: '
      || substr(hold_reason, length('muted in sentinel.toml: ') + 1)
  ELSE 'Sentinel isn''t set up here, so it can''t file issues'
END
WHERE hold_reason IN (
    'max_suggestions_per_hour reached',
    'max_suggestions_per_day reached',
    'below min_severity',
    'issue outside the project repository',
    'no SENTINEL_CONFIG, so no GitHub to file it on',
    'Sentinel has no sentinel.toml, so it can''t file issues'
  )
  OR starts_with(hold_reason, 'max_suggestions_per_repo_per_hour reached for ')
  OR starts_with(hold_reason, 'max_suggestions_per_repo_per_day reached for ')
  OR starts_with(hold_reason, 'muted by a change someone accepted: Mute finding ')
  OR starts_with(hold_reason, 'muted in sentinel.toml: ');

UPDATE sentinel_actions
SET reason = CASE
  WHEN reason = 'max_suggestions_per_hour reached'
    THEN 'this hour''s suggestions are used up'
  WHEN reason = 'max_suggestions_per_day reached'
    THEN 'today''s suggestions are used up'
  WHEN starts_with(reason, 'max_suggestions_per_repo_per_hour reached for ')
    THEN 'this hour''s suggestions for '
      || substr(reason, length('max_suggestions_per_repo_per_hour reached for ') + 1)
      || ' are used up'
  WHEN starts_with(reason, 'max_suggestions_per_repo_per_day reached for ')
    THEN 'today''s suggestions for '
      || substr(reason, length('max_suggestions_per_repo_per_day reached for ') + 1)
      || ' are used up'
  WHEN reason = 'below min_severity'
    THEN 'its severity is below the lowest that Sentinel suggests'
  WHEN reason = 'issue outside the project repository'
    THEN 'its issue is outside the project''s repository'
  WHEN starts_with(reason, 'muted by a change someone accepted: Mute finding ')
    THEN 'muted by a change someone accepted: '
      || 'Mute a problem that people keep closing as not planned'
  WHEN starts_with(reason, 'muted in sentinel.toml: ')
    THEN 'muted in Sentinel''s settings: '
      || substr(reason, length('muted in sentinel.toml: ') + 1)
  ELSE 'Sentinel isn''t set up here, so it can''t file issues'
END
WHERE kind = 'hold' AND (reason IN (
    'max_suggestions_per_hour reached',
    'max_suggestions_per_day reached',
    'below min_severity',
    'issue outside the project repository',
    'no SENTINEL_CONFIG, so no GitHub to file it on',
    'Sentinel has no sentinel.toml, so it can''t file issues'
  )
  OR starts_with(reason, 'max_suggestions_per_repo_per_hour reached for ')
  OR starts_with(reason, 'max_suggestions_per_repo_per_day reached for ')
  OR starts_with(reason, 'muted by a change someone accepted: Mute finding ')
  OR starts_with(reason, 'muted in sentinel.toml: '));
