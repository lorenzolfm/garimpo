ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/garimpo\.(admin\.v1\.AdminService|v1\.(SchedulesService|ObservabilityService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );

CREATE TYPE observability_datasource_uid AS ENUM (
  'mimir',
  'loki',
  'tempo'
);

DROP INDEX project_probes_by_feed;

ALTER TABLE project_probes
  DROP CONSTRAINT project_probes_kind_feed_type_valid,
  DROP CONSTRAINT project_probes_feed_fkey,
  DROP COLUMN feed_id;

ALTER TABLE project_probes
  RENAME COLUMN feed_type TO datasource_uid;

ALTER TABLE project_probes
  ALTER COLUMN datasource_uid TYPE observability_datasource_uid
  USING CASE datasource_uid
    WHEN 'prometheus' THEN 'mimir'
    WHEN 'loki' THEN 'loki'
    WHEN 'tempo' THEN 'tempo'
  END::observability_datasource_uid;

ALTER TABLE project_probes
  ADD CONSTRAINT project_probes_kind_datasource_valid CHECK (
    (kind = 'metrics' AND datasource_uid = 'mimir')
    OR (kind = 'logs' AND datasource_uid = 'loki')
    OR (kind = 'traces' AND datasource_uid IN ('tempo', 'mimir'))
  );

DROP TRIGGER data_source_feeds_immutable_identity ON data_source_feeds;
DROP FUNCTION data_source_feeds_immutable_identity();
DROP TABLE data_source_feeds;
DROP TRIGGER data_sources_limit ON data_sources;
DROP FUNCTION check_data_sources_limit();
DROP TRIGGER data_sources_immutable_identity ON data_sources;
DROP FUNCTION data_sources_immutable_identity();
DROP TABLE data_sources;
DROP DOMAIN data_source_feed_name;
DROP DOMAIN data_source_feed_uid;
DROP DOMAIN data_source_base_url;
DROP DOMAIN data_source_name;
DROP TYPE data_source_token_access;
DROP TYPE data_source_check_outcome;
DROP TYPE data_source_feed_type;
DROP TYPE data_source_kind;
