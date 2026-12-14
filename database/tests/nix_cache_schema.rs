fn constraint(error: &tokio_postgres::Error) -> Option<&str> {
    error.as_db_error().and_then(tokio_postgres::error::DbError::constraint)
}

#[tokio::test]
async fn nix_cache_tables_enforce_domain_uniqueness_immutability_and_path_invariants() {
    let test_database = database::testing::test_database().await;
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);

    let bad_name = client
        .execute(
            "INSERT INTO nix_caches (
               public_id, name, signing_key_ciphertext, signing_public_key, priority,
               created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000101'::uuidv7,
               'BadName',
               decode(rpad('0001', 66, '0'), 'hex'),
               decode(repeat('aa', 32), 'hex'),
               40,
               now(),
               now()
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&bad_name), Some("nix_cache_name_words"));

    let short_pubkey = client
        .execute(
            "INSERT INTO nix_caches (
               public_id, name, signing_key_ciphertext, signing_public_key, priority,
               created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000102'::uuidv7,
               'main',
               decode(rpad('0001', 66, '0'), 'hex'),
               decode(repeat('aa', 31), 'hex'),
               40,
               now(),
               now()
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&short_pubkey), Some("ed25519_public_key_length"));

    let cache_id: i64 = client
        .query_one(
            "INSERT INTO nix_caches (
               public_id, name, signing_key_ciphertext, signing_public_key, priority,
               created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000103'::uuidv7,
               'main',
               decode(rpad('0001', 66, '0'), 'hex'),
               decode(repeat('aa', 32), 'hex'),
               40,
               now(),
               now()
             ) RETURNING id",
            &[],
        )
        .await
        .unwrap()
        .get(0);

    let duplicate_name = client
        .execute(
            "INSERT INTO nix_caches (
               public_id, name, signing_key_ciphertext, signing_public_key, priority,
               created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000104'::uuidv7,
               'main',
               decode(rpad('0001', 66, '0'), 'hex'),
               decode(repeat('bb', 32), 'hex'),
               40,
               now(),
               now()
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&duplicate_name), Some("nix_caches_name_unique"));

    let rename_cache = client
        .execute("UPDATE nix_caches SET name = 'other' WHERE id = $1", &[&cache_id])
        .await
        .unwrap_err();
    assert_eq!(constraint(&rename_cache), Some("nix_caches_immutable"));

    let nar_id: i64 = client
        .query_one(
            "INSERT INTO nix_cache_nars (
               nar_sha256, nar_size, file_sha256, file_size, compression, created_at
             ) VALUES (
               decode(repeat('11', 32), 'hex'),
               120,
               decode(repeat('22', 32), 'hex'),
               92,
               'zstd',
               now()
             ) RETURNING id",
            &[],
        )
        .await
        .unwrap()
        .get(0);

    let zero_file_size = client
        .execute(
            "INSERT INTO nix_cache_nars (
               nar_sha256, nar_size, file_sha256, file_size, compression, created_at
             ) VALUES (
               decode(repeat('33', 32), 'hex'),
               120,
               decode(repeat('44', 32), 'hex'),
               0,
               'zstd',
               now()
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&zero_file_size), Some("positive_bigint_positive"));

    let mismatched_hash = client
        .execute(
            "INSERT INTO nix_cache_narinfos (
               cache_id, nar_id, store_hash, store_path, deriver,
               references_basenames, signatures, ca, created_at
             ) VALUES (
               $1,
               $2,
               '00000000000000000000000000000000',
               '/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key',
               NULL,
               ARRAY[]::TEXT[],
               ARRAY[]::TEXT[],
               NULL,
               now()
             )",
            &[&cache_id, &nar_id],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&mismatched_hash), Some("nix_cache_narinfos_store_hash_matches_path"));

    let null_reference = client
        .execute(
            "INSERT INTO nix_cache_narinfos (
               cache_id, nar_id, store_hash, store_path, deriver,
               references_basenames, signatures, ca, created_at
             ) VALUES (
               $1,
               $2,
               '2al3w435kf5zd3b46yspkwg0vbkabcyb',
               '/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key',
               NULL,
               ARRAY[NULL]::TEXT[],
               ARRAY[]::TEXT[],
               NULL,
               now()
             )",
            &[&cache_id, &nar_id],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&null_reference), Some("nix_cache_narinfos_references_valid"));

    let bad_deriver = client
        .execute(
            "INSERT INTO nix_cache_narinfos (
               cache_id, nar_id, store_hash, store_path, deriver,
               references_basenames, signatures, ca, created_at
             ) VALUES (
               $1,
               $2,
               '2al3w435kf5zd3b46yspkwg0vbkabcyb',
               '/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key',
               '2al3w435kf5zd3b46yspkwg0vbkabcyb-not-a-drv',
               ARRAY[]::TEXT[],
               ARRAY[]::TEXT[],
               NULL,
               now()
             )",
            &[&cache_id, &nar_id],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&bad_deriver), Some("nix_deriver_name_format"));

    client
        .execute(
            "INSERT INTO nix_cache_narinfos (
               cache_id, nar_id, store_hash, store_path, deriver,
               references_basenames, signatures, ca, created_at
             ) VALUES (
               $1,
               $2,
               '2al3w435kf5zd3b46yspkwg0vbkabcyb',
               '/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key',
               'a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe.drv',
               ARRAY['2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key'],
               ARRAY['upstream:sig'],
               'fixed:sha256:0fji0xbsfjakywwcnjihgjhq665qbfr3i2rvsjn9cgvva50br23w',
               now()
             )",
            &[&cache_id, &nar_id],
        )
        .await
        .unwrap();

    let duplicate_store_hash = client
        .execute(
            "INSERT INTO nix_cache_narinfos (
               cache_id, nar_id, store_hash, store_path, deriver,
               references_basenames, signatures, ca, created_at
             ) VALUES (
               $1,
               $2,
               '2al3w435kf5zd3b46yspkwg0vbkabcyb',
               '/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key',
               NULL,
               ARRAY[]::TEXT[],
               ARRAY[]::TEXT[],
               NULL,
               now()
             )",
            &[&cache_id, &nar_id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        constraint(&duplicate_store_hash),
        Some("nix_cache_narinfos_cache_store_hash_unique")
    );
}
