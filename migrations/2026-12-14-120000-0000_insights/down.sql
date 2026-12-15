DROP INDEX jobs_by_worker_started;
DROP TABLE insights;
DROP FUNCTION insights_state_transition();
DROP FUNCTION insight_metric_value_valid(insight_metric, DOUBLE PRECISION);
DROP DOMAIN insight_action;
DROP DOMAIN insight_title;
DROP TYPE insight_state;
DROP TYPE insight_scope_kind;
DROP TYPE insight_metric;
