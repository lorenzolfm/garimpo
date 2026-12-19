LOCK TABLE project_probes IN ACCESS EXCLUSIVE MODE;

ALTER TABLE project_probes
  ADD CONSTRAINT delete_project_probes_then_connect_grafana_and_add_them_again CHECK (false);

ALTER TABLE project_probes
  DROP CONSTRAINT delete_project_probes_then_connect_grafana_and_add_them_again;

CREATE TYPE data_source_kind AS ENUM (
  'grafana'
);

CREATE TYPE data_source_feed_type AS ENUM (
  'prometheus',
  'loki',
  'tempo'
);

CREATE TYPE data_source_check_outcome AS ENUM (
  'healthy',
  'unreachable',
  'redirected',
  'not_grafana',
  'token_refused',
  'no_usable_feed'
);

CREATE TYPE data_source_token_access AS ENUM (
  'viewer',
  'elevated',
  'unknown'
);

CREATE DOMAIN data_source_name AS TEXT
  CONSTRAINT data_source_name_valid CHECK (
    VALUE ~ '^[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?$'
  );

CREATE DOMAIN data_source_base_url AS TEXT
  CONSTRAINT data_source_base_url_valid CHECK (
    octet_length(VALUE) <= 512
    AND VALUE ~ '^https?://[a-z0-9.:\[\]-]+(/[A-Za-z0-9._~-]+)*$'
  );

CREATE DOMAIN data_source_feed_uid AS TEXT
  CONSTRAINT data_source_feed_uid_valid CHECK (
    VALUE ~ '^[A-Za-z0-9_-]{1,40}$'
  );

CREATE DOMAIN data_source_feed_name AS non_empty_text
  CONSTRAINT data_source_feed_name_valid CHECK (
    octet_length(VALUE) <= 256
    AND VALUE !~ '[\x01-\x1f\x7f]'
    AND VALUE !~ '(^[[:space:]]|[[:space:]]$)'
  );

CREATE TABLE data_sources (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT data_sources_public_id_unique UNIQUE,
  name data_source_name NOT NULL CONSTRAINT data_sources_name_unique UNIQUE,
  kind data_source_kind NOT NULL,
  base_url data_source_base_url NOT NULL,
  token sealed_sensitive NOT NULL,
  token_access data_source_token_access NOT NULL,
  enabled BOOLEAN NOT NULL,
  last_checked_at TIMESTAMPTZ NOT NULL,
  last_check_outcome data_source_check_outcome NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT data_sources_token_length CHECK (
    octet_length(token::bytea) BETWEEN 31 AND 1054
  ),
  CONSTRAINT data_sources_timestamps_valid CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND isfinite(last_checked_at)
    AND updated_at >= created_at
    AND last_checked_at >= created_at
  )
);

CREATE FUNCTION data_sources_immutable_identity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.kind <> OLD.kind
     OR NEW.base_url <> OLD.base_url
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a data source identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'data_sources_immutable_identity';
  END IF;
  IF NEW.updated_at < OLD.updated_at OR NEW.last_checked_at < OLD.last_checked_at THEN
    RAISE EXCEPTION 'a data source updated_at and last_checked_at never move backwards'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'data_sources_immutable_identity';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER data_sources_immutable_identity
  BEFORE UPDATE ON data_sources
  FOR EACH ROW EXECUTE FUNCTION data_sources_immutable_identity();

CREATE FUNCTION check_data_sources_limit() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF (SELECT count(*) FROM data_sources) >= 16 THEN
    RAISE EXCEPTION 'reached the maximum of 16 data sources'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'data_sources_limit';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER data_sources_limit
  BEFORE INSERT ON data_sources
  FOR EACH ROW EXECUTE FUNCTION check_data_sources_limit();

CREATE TABLE data_source_feeds (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT data_source_feeds_public_id_unique UNIQUE,
  data_source_id BIGINT NOT NULL REFERENCES data_sources (id) ON DELETE CASCADE,
  uid data_source_feed_uid NOT NULL,
  name data_source_feed_name NOT NULL,
  feed_type data_source_feed_type NOT NULL,
  missing_since TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT data_source_feeds_source_uid_unique UNIQUE (data_source_id, uid),
  CONSTRAINT data_source_feeds_id_type_unique UNIQUE (id, feed_type),
  CONSTRAINT data_source_feeds_timestamps_valid CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
    AND (missing_since IS NULL OR (isfinite(missing_since) AND missing_since >= created_at))
  )
);

CREATE FUNCTION data_source_feeds_immutable_identity() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.data_source_id <> OLD.data_source_id
     OR NEW.uid <> OLD.uid
     OR NEW.feed_type <> OLD.feed_type
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'a data source feed identity field is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'data_source_feeds_immutable_identity';
  END IF;
  RETURN NEW;
END
$$;

CREATE TRIGGER data_source_feeds_immutable_identity
  BEFORE UPDATE ON data_source_feeds
  FOR EACH ROW EXECUTE FUNCTION data_source_feeds_immutable_identity();

ALTER TABLE project_probes
  DROP CONSTRAINT project_probes_kind_datasource_valid;

ALTER TABLE project_probes
  ALTER COLUMN datasource_uid TYPE data_source_feed_type
  USING CASE datasource_uid
    WHEN 'mimir' THEN 'prometheus'
    WHEN 'loki' THEN 'loki'
    WHEN 'tempo' THEN 'tempo'
  END::data_source_feed_type;

ALTER TABLE project_probes
  RENAME COLUMN datasource_uid TO feed_type;

ALTER TABLE project_probes
  ADD COLUMN feed_id BIGINT NOT NULL;

ALTER TABLE project_probes
  ADD CONSTRAINT project_probes_feed_fkey FOREIGN KEY (feed_id, feed_type)
  REFERENCES data_source_feeds (id, feed_type) ON DELETE RESTRICT;

ALTER TABLE project_probes
  ADD CONSTRAINT project_probes_kind_feed_type_valid CHECK (
    (kind = 'metrics' AND feed_type = 'prometheus')
    OR (kind = 'logs' AND feed_type = 'loki')
    OR (kind = 'traces' AND feed_type IN ('tempo', 'prometheus'))
  );

CREATE INDEX project_probes_by_feed ON project_probes (feed_id);

DROP TYPE observability_datasource_uid;

ALTER DOMAIN admin_method
  DROP CONSTRAINT admin_method_of_the_admin_service;

ALTER DOMAIN admin_method
  ADD CONSTRAINT admin_method_of_the_admin_service CHECK (
    VALUE ~ (
      '^/garimpo\.(admin\.v1\.AdminService|'
      || 'v1\.(SchedulesService|ObservabilityService|DataSourcesService))/'
      || '[A-Z][A-Za-z0-9]{0,63}$'
    )
  );
