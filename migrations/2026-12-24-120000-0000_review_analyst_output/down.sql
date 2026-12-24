DROP TABLE job_log_reads;

DROP TRIGGER analyst_insights_transitions ON analyst_insights;
DROP FUNCTION analyst_insights_transitions();

DROP INDEX analyst_insights_to_measure;
DROP INDEX analyst_insights_filed;
DROP INDEX analyst_insights_by_project;
DROP INDEX analyst_insights_fingerprint_unique;

ALTER TABLE analyst_insights
  DROP CONSTRAINT analyst_insights_times_valid,
  DROP CONSTRAINT analyst_insights_outcome_measured,
  DROP CONSTRAINT analyst_insights_state_machine,
  DROP CONSTRAINT analyst_insights_reviewable,
  DROP CONSTRAINT analyst_insights_tracked_fkey,
  DROP CONSTRAINT analyst_insights_chosen_fkey,
  DROP CONSTRAINT analyst_insights_recommended_fkey,
  DROP COLUMN outcome_points_json,
  DROP COLUMN outcome_window_end,
  DROP COLUMN outcome_window_start,
  DROP COLUMN outcome_value,
  DROP COLUMN outcome,
  DROP COLUMN measured_at,
  DROP COLUMN measure_after,
  DROP COLUMN issue_closed_at,
  DROP COLUMN filed_at,
  DROP COLUMN issue_url,
  DROP COLUMN issue_number,
  DROP COLUMN chosen_position,
  DROP COLUMN handoff_until,
  DROP COLUMN dismiss_note,
  DROP COLUMN dismissal,
  DROP COLUMN dismissed_at,
  DROP COLUMN tracked_better,
  DROP COLUMN tracked_position,
  DROP COLUMN recommended_position,
  DROP COLUMN confidence,
  DROP COLUMN importance;

DELETE FROM analyst_insights newer USING analyst_insights older
 WHERE newer.project_id = older.project_id
   AND newer.fingerprint_sha256 = older.fingerprint_sha256
   AND newer.id > older.id;

ALTER TABLE analyst_insights
  ADD CONSTRAINT analyst_insights_fingerprint_unique UNIQUE (project_id, fingerprint_sha256);

DROP TABLE analyst_insight_options;

DROP INDEX analyst_insight_evidence_by_feed;

ALTER TABLE analyst_insight_evidence
  DROP CONSTRAINT analyst_insight_evidence_points_array,
  DROP CONSTRAINT analyst_insight_evidence_labels_object,
  DROP COLUMN points_json,
  DROP COLUMN labels_json,
  DROP COLUMN scoped_query,
  DROP COLUMN feed_id;

DROP TRIGGER probe_proposals_transitions ON probe_proposals;
DROP FUNCTION probe_proposals_transitions();

DROP INDEX probe_proposals_by_probe;
DROP INDEX probe_proposals_by_project;
DROP INDEX probe_proposals_project_name_unique;

ALTER TABLE probe_proposals
  DROP CONSTRAINT probe_proposals_decided_at_valid,
  DROP CONSTRAINT probe_proposals_decided_once,
  DROP CONSTRAINT probe_proposals_points_array,
  DROP COLUMN probe_id,
  DROP COLUMN reject_reason,
  DROP COLUMN decided_at,
  DROP COLUMN points_json;

DELETE FROM probe_proposals newer USING probe_proposals older
 WHERE newer.project_id = older.project_id
   AND newer.name = older.name
   AND newer.id > older.id;

ALTER TABLE probe_proposals
  ADD CONSTRAINT probe_proposals_project_name_unique UNIQUE (project_id, name);

DROP TYPE analyst_insight_outcome;
DROP TYPE better_direction;
DROP TYPE insight_dismissal;
