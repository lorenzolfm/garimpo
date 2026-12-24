DELETE FROM analyst_insights i
 WHERE NOT EXISTS (SELECT FROM analyst_insight_evidence e WHERE e.insight_id = i.id);

DROP TABLE analyst_insight_database_evidence;
DROP TABLE integration_read_outcomes;
DROP TABLE integration_reads;
DROP FUNCTION integration_reads_immutable();
DROP DOMAIN database_column_name;
DROP DOMAIN integration_request;
DROP TYPE integration_read_outcome;
DROP TYPE integration_kind;
