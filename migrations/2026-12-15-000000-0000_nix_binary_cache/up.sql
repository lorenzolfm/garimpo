CREATE TYPE nix_nar_compression AS ENUM (
  'zstd'
);

CREATE DOMAIN nix_cache_name AS TEXT
  CONSTRAINT nix_cache_name_words CHECK (
    VALUE ~ '^[a-z0-9]+([._-][a-z0-9]+)*$' AND octet_length(VALUE) <= 64
  );

CREATE DOMAIN nix_store_hash AS TEXT
  CONSTRAINT nix_store_hash_format CHECK (
    VALUE ~ '^[0-9abcdfghijklmnpqrsvwxyz]{32}$'
  );

CREATE DOMAIN nix_store_path AS TEXT
  CONSTRAINT nix_store_path_format CHECK (
    VALUE ~ '^/nix/store/[0-9abcdfghijklmnpqrsvwxyz]{32}-[A-Za-z0-9+._?=-]+$'
    AND VALUE !~ '^/nix/store/[0-9abcdfghijklmnpqrsvwxyz]{32}-\.\.?$'
    AND octet_length(VALUE) <= 512
  );

CREATE DOMAIN nix_deriver_name AS TEXT
  CONSTRAINT nix_deriver_name_format CHECK (
    VALUE ~ '^[0-9abcdfghijklmnpqrsvwxyz]{32}-[A-Za-z0-9+._?=-]+\.drv$'
    AND octet_length(VALUE) <= 501
  );

CREATE DOMAIN nix_ca AS TEXT
  CONSTRAINT nix_ca_format CHECK (
    VALUE ~ '^[!-~]+$' AND octet_length(VALUE) <= 256
  );

CREATE DOMAIN ed25519_public_key AS BYTEA
  CONSTRAINT ed25519_public_key_length CHECK (
    octet_length(VALUE) = 32
  );

CREATE FUNCTION nix_references_valid(refs TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(refs) IS NULL
    OR (
      array_ndims(refs) = 1
      AND cardinality(refs) <= 4096
      AND array_position(refs, NULL) IS NULL
      AND (
        SELECT count(*) = cardinality(refs)
          FROM (
            SELECT DISTINCT r
              FROM unnest(refs) AS r
             WHERE r ~ '^[0-9abcdfghijklmnpqrsvwxyz]{32}-[A-Za-z0-9+._?=-]+$'
               AND r !~ '^[0-9abcdfghijklmnpqrsvwxyz]{32}-\.\.?$'
               AND octet_length(r) <= 501
          ) AS valid_refs
      )
    )
$$;

CREATE FUNCTION nix_signatures_valid(sigs TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT
    array_ndims(sigs) IS NULL
    OR (
      array_ndims(sigs) = 1
      AND cardinality(sigs) <= 64
      AND array_position(sigs, NULL) IS NULL
      AND (
        SELECT count(*) = cardinality(sigs)
          FROM (
            SELECT DISTINCT s
              FROM unnest(sigs) AS s
             WHERE s ~ '^[!-~]+:[!-~]+$'
               AND octet_length(s) <= 512
          ) AS valid_sigs
      )
    )
$$;

CREATE FUNCTION nix_caches_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.id <> OLD.id
     OR NEW.public_id <> OLD.public_id
     OR NEW.name <> OLD.name
     OR NEW.created_at <> OLD.created_at THEN
    RAISE EXCEPTION 'nix cache identity is immutable'
      USING ERRCODE = 'check_violation', CONSTRAINT = 'nix_caches_immutable';
  END IF;
  RETURN NEW;
END
$$;

CREATE FUNCTION nix_cache_nars_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'nix cache NAR rows are immutable'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'nix_cache_nars_immutable';
END
$$;

CREATE FUNCTION nix_cache_narinfos_immutable() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'nix cache narinfo rows are immutable'
    USING ERRCODE = 'check_violation', CONSTRAINT = 'nix_cache_narinfos_immutable';
END
$$;

CREATE TABLE nix_caches (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  public_id uuidv7 NOT NULL CONSTRAINT nix_caches_public_id_unique UNIQUE,
  name nix_cache_name NOT NULL CONSTRAINT nix_caches_name_unique UNIQUE,
  signing_key_ciphertext sealed_sensitive NOT NULL,
  signing_public_key ed25519_public_key NOT NULL,
  priority positive_integer NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT nix_caches_timestamps_ordered CHECK (
    isfinite(created_at)
    AND isfinite(updated_at)
    AND updated_at >= created_at
  )
);

CREATE TRIGGER nix_caches_immutable BEFORE UPDATE ON nix_caches
  FOR EACH ROW EXECUTE FUNCTION nix_caches_immutable();

CREATE TABLE nix_cache_nars (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  nar_sha256 sha256 NOT NULL CONSTRAINT nix_cache_nars_nar_sha256_unique UNIQUE,
  nar_size positive_bigint NOT NULL,
  file_sha256 sha256 NOT NULL,
  file_size positive_bigint NOT NULL,
  compression nix_nar_compression NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT nix_cache_nars_sizes_bounded CHECK (
    nar_size <= 17179869184
    AND file_size <= 4294967296
  ),
  CONSTRAINT nix_cache_nars_created_at_finite CHECK (isfinite(created_at))
);

CREATE TRIGGER nix_cache_nars_immutable BEFORE UPDATE ON nix_cache_nars
  FOR EACH ROW EXECUTE FUNCTION nix_cache_nars_immutable();

CREATE TABLE nix_cache_narinfos (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  cache_id BIGINT NOT NULL REFERENCES nix_caches (id),
  nar_id BIGINT NOT NULL REFERENCES nix_cache_nars (id),
  store_hash nix_store_hash NOT NULL,
  store_path nix_store_path NOT NULL,
  deriver nix_deriver_name,
  references_basenames TEXT[] NOT NULL,
  signatures TEXT[] NOT NULL,
  ca nix_ca,
  created_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT nix_cache_narinfos_cache_store_hash_unique UNIQUE (cache_id, store_hash),
  CONSTRAINT nix_cache_narinfos_store_hash_matches_path CHECK (
    substring(store_path FROM 12 FOR 32) = store_hash
  ),
  CONSTRAINT nix_cache_narinfos_references_valid CHECK (
    nix_references_valid(references_basenames)
  ),
  CONSTRAINT nix_cache_narinfos_signatures_valid CHECK (
    nix_signatures_valid(signatures)
  ),
  CONSTRAINT nix_cache_narinfos_created_at_finite CHECK (isfinite(created_at))
);

CREATE TRIGGER nix_cache_narinfos_immutable BEFORE UPDATE ON nix_cache_narinfos
  FOR EACH ROW EXECUTE FUNCTION nix_cache_narinfos_immutable();

CREATE INDEX nix_cache_narinfos_cache_nar
  ON nix_cache_narinfos (cache_id, nar_id);
