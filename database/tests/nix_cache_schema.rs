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

    let key = |name: &str, body: &str| format!("{name}:{}=", body.repeat(43));
    let last = |name: &str, byte: &str| format!("{name}:{}{byte}=", "A".repeat(42));
    let padded = format!("{}=", key("long", "A"));
    let nine: Vec<String> = (0..9).map(|index| key(&format!("up-{index}"), "A")).collect();
    for bad in [
        vec![key("main", "A")],
        vec![key("", "A")],
        vec![key("up", "A"), last("up", "E")],
        vec![last("up", "B")],
        vec![key("up 1", "A")],
        vec![padded],
        nine.clone(),
    ] {
        assert!(
            database::types::nix_cache::NixUpstreamKeys::parse(bad.clone()).is_err()
                || bad == [key("main", "A")]
        );
        let rejected = client
            .execute(
                "UPDATE nix_caches SET upstream_public_keys = $1 WHERE id = $2",
                &[&bad, &cache_id],
            )
            .await
            .unwrap_err();
        assert_eq!(constraint(&rejected), Some("nix_caches_upstream_public_keys_valid"));
    }
    for good in [Vec::new(), vec![last("up", "8")], nine[..8].to_vec()] {
        let parsed = database::types::nix_cache::NixUpstreamKeys::parse(good.clone()).unwrap();
        assert_eq!(parsed.as_slice().len(), good.len());
        client
            .execute(
                "UPDATE nix_caches SET upstream_public_keys = $1 WHERE id = $2",
                &[&good, &cache_id],
            )
            .await
            .unwrap();
    }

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

    let zero_nar_size = client
        .execute(
            "INSERT INTO nix_cache_nars (
               nar_sha256, nar_size, file_sha256, file_size, compression, created_at
             ) VALUES (
               decode(repeat('31', 32), 'hex'),
               0,
               decode(repeat('41', 32), 'hex'),
               92,
               'zstd',
               now()
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&zero_nar_size), Some("positive_bigint_positive"));

    let oversize_nar = client
        .execute(
            "INSERT INTO nix_cache_nars (
               nar_sha256, nar_size, file_sha256, file_size, compression, created_at
             ) VALUES (
               decode(repeat('32', 32), 'hex'),
               17179869185,
               decode(repeat('42', 32), 'hex'),
               92,
               'zstd',
               now()
             )",
            &[],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&oversize_nar), Some("nix_cache_nars_sizes_bounded"));

    let mutate_nar = client
        .execute("UPDATE nix_cache_nars SET file_size = 93 WHERE id = $1", &[&nar_id])
        .await
        .unwrap_err();
    assert_eq!(constraint(&mutate_nar), Some("nix_cache_nars_immutable"));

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

    let bad_reference_value = client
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
               ARRAY['/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key']::TEXT[],
               ARRAY[]::TEXT[],
               NULL,
               now()
             )",
            &[&cache_id, &nar_id],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&bad_reference_value), Some("nix_cache_narinfos_references_valid"));

    let bad_signature_newline = client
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
               ARRAY[E'upstream:sig\nSig: forged:abc']::TEXT[],
               NULL,
               now()
             )",
            &[&cache_id, &nar_id],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&bad_signature_newline), Some("nix_cache_narinfos_signatures_valid"));

    let bad_ca_newline = client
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
               E'fixed:sha256:abc\nSig: forged:abc',
               now()
             )",
            &[&cache_id, &nar_id],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&bad_ca_newline), Some("nix_ca_format"));

    let too_long_deriver = format!("2al3w435kf5zd3b46yspkwg0vbkabcyb-{}.drv", "a".repeat(465));
    assert_eq!(too_long_deriver.len(), 502);
    let overlong_deriver = client
        .execute(
            "INSERT INTO nix_cache_narinfos (
               cache_id, nar_id, store_hash, store_path, deriver,
               references_basenames, signatures, ca, created_at
             ) VALUES (
               $1,
               $2,
               '2al3w435kf5zd3b46yspkwg0vbkabcyb',
               '/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key',
               $3::text,
               ARRAY[]::TEXT[],
               ARRAY[]::TEXT[],
               NULL,
               now()
             )",
            &[&cache_id, &nar_id, &too_long_deriver],
        )
        .await
        .unwrap_err();
    assert_eq!(constraint(&overlong_deriver), Some("nix_deriver_name_format"));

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

    let mutate_narinfo = client
        .execute("UPDATE nix_cache_narinfos SET ca = NULL WHERE cache_id = $1", &[&cache_id])
        .await
        .unwrap_err();
    assert_eq!(constraint(&mutate_narinfo), Some("nix_cache_narinfos_immutable"));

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

#[tokio::test]
async fn find_nars_by_hashes_returns_matching_rows_for_empty_mixed_and_duplicate_inputs() {
    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(2).unwrap(), wait)
            .unwrap();

    let empty = database::within(
        database::Budget::of(1),
        pool.read(async move |connection| {
            database::queries::nix_cache::find_nars_by_hashes(connection, &[]).await
        }),
    )
    .await
    .unwrap();
    assert_eq!(empty, Vec::new());

    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(
            "INSERT INTO nix_cache_nars (
               nar_sha256, nar_size, file_sha256, file_size, compression, created_at
             ) VALUES (
               decode(repeat('11', 32), 'hex'), 120,
               decode(repeat('a1', 32), 'hex'), 80, 'zstd', now()
             ), (
               decode(repeat('22', 32), 'hex'), 240,
               decode(repeat('a2', 32), 'hex'), 160, 'zstd', now()
             )",
        )
        .await
        .unwrap();

    let first_hash = database::types::Sha256Digest::from([0x11_u8; 32]);
    let second_hash = database::types::Sha256Digest::from([0x22_u8; 32]);
    let missing_hash = database::types::Sha256Digest::from([0x33_u8; 32]);
    let query_hashes = vec![first_hash, missing_hash, second_hash, first_hash];

    let found = database::within(
        database::Budget::of(1),
        pool.read(async move |connection| {
            database::queries::nix_cache::find_nars_by_hashes(connection, &query_hashes).await
        }),
    )
    .await
    .unwrap();
    assert_eq!(found.len(), 2);

    let by_hash: std::collections::BTreeMap<_, _> =
        found.into_iter().map(|row| (row.nar_sha256, row)).collect();
    let first = by_hash.get(&first_hash).unwrap();
    assert_eq!(*first.nar_size, 120);
    assert_eq!(first.file_sha256, database::types::Sha256Digest::from([0xa1_u8; 32]));
    assert_eq!(*first.file_size, 80);
    let second = by_hash.get(&second_hash).unwrap();
    assert_eq!(*second.nar_size, 240);
    assert_eq!(second.file_sha256, database::types::Sha256Digest::from([0xa2_u8; 32]));
    assert_eq!(*second.file_size, 160);
    assert!(!by_hash.contains_key(&missing_hash));
}
