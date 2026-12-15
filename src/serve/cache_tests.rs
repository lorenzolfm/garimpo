use sha2::Digest as _;
use std::io::Read as _;
use tower::ServiceExt as _;

async fn pool_of(
    test_database: &database::testing::TestDatabase,
) -> (database::Pool, database_runtime::Closer, tokio_postgres::Client) {
    let options = database_runtime::PoolOptions::new(
        "cache-test",
        std::num::NonZeroU16::new(4).unwrap(),
        database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
    );
    let (database, closer) =
        database_runtime::Database::build(test_database.database_url(), options);
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    (database.pool(), closer, client)
}

fn temp_cache_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cache-test-{name}-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha256(bytes: &[u8]) -> database::types::Sha256Digest {
    let digest: [u8; 32] = sha2::Sha256::digest(bytes).into();
    database::types::Sha256Digest::from(digest)
}

fn parse_narinfo_fields(text: &str) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut fields: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for line in text.lines() {
        let (key, value) = line.split_once(':').unwrap();
        let value = value.strip_prefix(' ').unwrap_or(value);
        fields.entry(key.to_owned()).or_default().push(value.to_owned());
    }
    fields
}

fn verify_narinfo_text(public_key: &str, text: &str) -> Result<(), &'static str> {
    let fields = parse_narinfo_fields(text);
    let store_path =
        fields.get("StorePath").and_then(|values| values.first()).ok_or("missing StorePath")?;
    let nar_hash =
        fields.get("NarHash").and_then(|values| values.first()).ok_or("missing NarHash")?;
    let nar_size =
        fields.get("NarSize").and_then(|values| values.first()).ok_or("missing NarSize")?;
    let references_raw =
        fields.get("References").and_then(|values| values.first()).map_or("", String::as_str);
    let full_refs: Vec<String> = references_raw
        .split_whitespace()
        .map(|basename| format!("/nix/store/{basename}"))
        .collect();
    let fingerprint = format!("1;{store_path};{nar_hash};{nar_size};{}", full_refs.join(","));
    let signatures = fields.get("Sig").ok_or("missing Sig")?;
    for sig in signatures {
        if features::nix_cache::verify_nix_signature(public_key, &fingerprint, sig).is_ok() {
            return Ok(());
        }
    }
    Err("no valid signature matched public key")
}

async fn get_path(
    router: &axum::Router,
    method: axum::http::Method,
    path: &str,
) -> (axum::http::StatusCode, axum::http::HeaderMap, Result<Vec<u8>, axum::Error>) {
    let request = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .body(axum::body::Body::empty())
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body =
        axum::body::to_bytes(response.into_body(), usize::MAX).await.map(|bytes| bytes.to_vec());
    (status, headers, body)
}

#[tokio::test]
async fn serves_signed_narinfo_deduplicated_nars_and_rejects_unknown_and_tampered_data() {
    let test_database = database::testing::test_database().await;
    let (pool, _closer, client) = pool_of(&test_database).await;
    let cipher = std::sync::Arc::new(seal::testing::cipher());
    let dir = temp_cache_dir("happy-and-tamper");
    let store = std::sync::Arc::new(garimpo::cache::store::LocalNarStore::new(dir.clone()));
    store.ensure_ready().unwrap();

    let cache_name = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let other_cache_name = database::types::nix_cache::NixCacheName::parse("staging").unwrap();
    let cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, cipher.as_ref(), &cache_name),
    )
    .await
    .unwrap();
    let other_cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, cipher.as_ref(), &other_cache_name),
    )
    .await
    .unwrap();
    assert_eq!(other_cache.name, other_cache_name);
    let public_key = features::nix_cache::format_public_key(&cache.name, &cache.signing_public_key);

    let stored_ciphertext: Vec<u8> = client
        .query_one("SELECT signing_key_ciphertext::bytea FROM nix_caches WHERE name = 'main'", &[])
        .await
        .unwrap()
        .get(0);
    assert!(stored_ciphertext.len() > seal::OVERHEAD_BYTES);
    assert_eq!(&stored_ciphertext[..2], &seal::KeyId::Sensitive.to_bytes());

    let raw_nar = b"nix-archive-1-synthetic-nar-payload-for-garimpo-cache-test".to_vec();
    let nar_sha256 = sha256(&raw_nar);
    let compressed_nar = zstd::stream::encode_all(raw_nar.as_slice(), 3).unwrap();
    let file_sha256 = sha256(&compressed_nar);
    assert_eq!(
        store.write_compressed_nar_bytes(&nar_sha256, &compressed_nar).unwrap(),
        garimpo::cache::store::PlacedNar::PlacedNew
    );

    let store_path_one = database::types::nix_cache::NixStorePath::parse(
        "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-first-pkg",
    )
    .unwrap();
    let store_path_two = database::types::nix_cache::NixStorePath::parse(
        "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-second-pkg-same-nar",
    )
    .unwrap();
    let refs = database::types::nix_cache::NixReferences::parse_and_sort(vec![
        "/nix/store/754mnxiiif3q5jm5qvczm0a0d50bp9zf-glibc-2.44-57".to_owned(),
    ])
    .unwrap();
    let deriver = Some(
        database::types::nix_cache::NixDeriverName::parse(
            "a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-first-pkg.drv",
        )
        .unwrap(),
    );
    let ca = Some(
        database::types::nix_cache::NixCa::parse(
            "fixed:sha256:0fji0xbsfjakywwcnjihgjhq665qbfr3i2rvsjn9cgvva50br23w",
        )
        .unwrap(),
    );

    for store_path in [&store_path_one, &store_path_two] {
        let input = database::queries::nix_cache::RecordNarinfoInput {
            cache_id: cache.id,
            store_path: store_path.clone(),
            nar_sha256,
            nar_size: database::types::PositiveBigint::try_from(
                i64::try_from(raw_nar.len()).unwrap(),
            )
            .unwrap(),
            file_sha256,
            file_size: database::types::PositiveBigint::try_from(
                i64::try_from(compressed_nar.len()).unwrap(),
            )
            .unwrap(),
            compression: database::types::nix_cache::NixNarCompression::Zstd,
            deriver: deriver.clone(),
            references_basenames: refs.clone(),
            signatures: database::types::nix_cache::NixSignatures::empty(),
            ca: ca.clone(),
        };
        let recorded = database::within(
            database::Budget::of(1),
            features::nix_cache::record_narinfo(&pool, input),
        )
        .await
        .unwrap();
        assert_eq!(recorded, features::nix_cache::RecordNarinfoOutcome::Inserted);
    }

    let nar_row_count: i64 =
        client.query_one("SELECT count(*) FROM nix_cache_nars", &[]).await.unwrap().get(0);
    assert_eq!(nar_row_count, 1);

    let mismatched_nar = database::queries::nix_cache::RecordNarinfoInput {
        cache_id: cache.id,
        store_path: database::types::nix_cache::NixStorePath::parse(
            "/nix/store/754mnxiiif3q5jm5qvczm0a0d50bp9zf-third-pkg-mismatch",
        )
        .unwrap(),
        nar_sha256,
        nar_size: database::types::PositiveBigint::try_from(i64::try_from(raw_nar.len()).unwrap())
            .unwrap(),
        file_sha256: sha256(b"different-compressed-bytes"),
        file_size: database::types::PositiveBigint::try_from(
            i64::try_from(compressed_nar.len()).unwrap(),
        )
        .unwrap(),
        compression: database::types::nix_cache::NixNarCompression::Zstd,
        deriver: None,
        references_basenames: database::types::nix_cache::NixReferences::empty(),
        signatures: database::types::nix_cache::NixSignatures::empty(),
        ca: None,
    };
    let mismatch_outcome = database::within(
        database::Budget::of(1),
        features::nix_cache::record_narinfo(&pool, mismatched_nar),
    )
    .await
    .unwrap();
    assert_eq!(mismatch_outcome, features::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch);

    let already_present_different_nar = database::queries::nix_cache::RecordNarinfoInput {
        cache_id: cache.id,
        store_path: store_path_one.clone(),
        nar_sha256: sha256(b"would-be-orphaned-nar"),
        nar_size: database::types::PositiveBigint::try_from(128).unwrap(),
        file_sha256: sha256(b"would-be-orphaned-zst"),
        file_size: database::types::PositiveBigint::try_from(64).unwrap(),
        compression: database::types::nix_cache::NixNarCompression::Zstd,
        deriver: None,
        references_basenames: database::types::nix_cache::NixReferences::empty(),
        signatures: database::types::nix_cache::NixSignatures::empty(),
        ca: None,
    };
    let present_outcome = database::within(
        database::Budget::of(1),
        features::nix_cache::record_narinfo(&pool, already_present_different_nar),
    )
    .await
    .unwrap();
    assert_eq!(present_outcome, features::nix_cache::RecordNarinfoOutcome::AlreadyPresent);
    let nar_row_count_after: i64 =
        client.query_one("SELECT count(*) FROM nix_cache_nars", &[]).await.unwrap().get(0);
    assert_eq!(nar_row_count_after, 1);

    let nar_reader: std::sync::Arc<dyn features::nix_cache::NarReader> = store.clone();
    let router = handlers::rest::cache::router(handlers::rest::cache::CacheState {
        database: pool.clone(),
        cipher: std::sync::Arc::clone(&cipher),
        nar_reader,
    });

    let (status, headers, body) =
        get_path(&router, axum::http::Method::GET, "/cache/main/nix-cache-info").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(headers.get(axum::http::header::CONTENT_TYPE).unwrap(), "text/x-nix-cache-info");
    let info_text = String::from_utf8(body.unwrap()).unwrap();
    assert_eq!(info_text, "StoreDir: /nix/store\nWantMassQuery: 1\nPriority: 40\n");

    let (status, headers, body) = get_path(
        &router,
        axum::http::Method::GET,
        "/cache/main/2al3w435kf5zd3b46yspkwg0vbkabcyb.narinfo",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(headers.get(axum::http::header::CONTENT_TYPE).unwrap(), "text/x-nix-narinfo");
    let narinfo_text = String::from_utf8(body.unwrap()).unwrap();
    assert_eq!(verify_narinfo_text(&public_key, &narinfo_text), Ok(()));
    let narinfo_fields = parse_narinfo_fields(&narinfo_text);
    let url = narinfo_fields["URL"][0].as_str();
    let expected_url =
        format!("nar/{}.nar.zst", database::types::nix_cache::encode_nixbase32_sha256(&nar_sha256));
    assert_eq!(url, expected_url);

    let (head_status, head_headers, head_body) = get_path(
        &router,
        axum::http::Method::HEAD,
        "/cache/main/2al3w435kf5zd3b46yspkwg0vbkabcyb.narinfo",
    )
    .await;
    assert_eq!(head_status, axum::http::StatusCode::OK);
    assert_eq!(head_body.unwrap(), Vec::<u8>::new());
    assert_eq!(
        head_headers.get(axum::http::header::CONTENT_LENGTH).unwrap().to_str().unwrap(),
        narinfo_text.len().to_string()
    );

    let tampered_narinfo = narinfo_text.replace(
        &format!("NarSize: {}", raw_nar.len()),
        &format!("NarSize: {}", raw_nar.len() + 1),
    );
    assert_ne!(tampered_narinfo, narinfo_text);
    assert!(verify_narinfo_text(&public_key, &tampered_narinfo).is_err());

    let nar_url_path = format!("/cache/main/{url}");
    let (nar_head_status, nar_head_headers, nar_head_body) =
        get_path(&router, axum::http::Method::HEAD, &nar_url_path).await;
    assert_eq!(nar_head_status, axum::http::StatusCode::OK);
    assert_eq!(nar_head_body.unwrap(), Vec::<u8>::new());
    assert_eq!(
        nar_head_headers.get(axum::http::header::CONTENT_LENGTH).unwrap().to_str().unwrap(),
        compressed_nar.len().to_string()
    );

    let (nar_status, nar_headers, nar_body) =
        get_path(&router, axum::http::Method::GET, &nar_url_path).await;
    assert_eq!(nar_status, axum::http::StatusCode::OK);
    assert_eq!(nar_headers.get(axum::http::header::CONTENT_TYPE).unwrap(), "application/x-nix-nar");
    assert_eq!(
        nar_headers.get(axum::http::header::CONTENT_LENGTH).unwrap().to_str().unwrap(),
        compressed_nar.len().to_string()
    );
    let downloaded_zst = nar_body.unwrap();
    assert_eq!(sha256(&downloaded_zst), file_sha256);
    let mut decompressed = Vec::new();
    zstd::stream::read::Decoder::new(downloaded_zst.as_slice())
        .unwrap()
        .read_to_end(&mut decompressed)
        .unwrap();
    assert_eq!(decompressed, raw_nar);
    assert_eq!(sha256(&decompressed), nar_sha256);

    for missing_path in [
        "/cache/unknown/nix-cache-info",
        "/cache/BadName/nix-cache-info",
        "/cache/main/00000000000000000000000000000000.narinfo",
        "/cache/main/not-a-valid-hash.narinfo",
        "/cache/main/2al3w435kf5zd3b46yspkwg0vbkabcyb.txt",
        "/cache/main/nar/0000000000000000000000000000000000000000000000000000.nar.zst",
        "/cache/main/nar/not-valid.nar.zst",
        &format!("/cache/staging/{url}"),
    ] {
        let (status, _, _) = get_path(&router, axum::http::Method::GET, missing_path).await;
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "{missing_path}");
    }

    let disk_path = store.nar_path(&nar_sha256);
    let mut flipped = std::fs::read(&disk_path).unwrap();
    flipped[0] ^= 0xff;
    std::fs::write(&disk_path, &flipped).unwrap();
    let (tampered_status, _, tampered_body) =
        get_path(&router, axum::http::Method::GET, &nar_url_path).await;
    assert_eq!(tampered_status, axum::http::StatusCode::OK);
    let tampered_bytes = tampered_body.unwrap();
    assert_ne!(sha256(&tampered_bytes), file_sha256);
    assert!(zstd::stream::decode_all(tampered_bytes.as_slice()).is_err());

    std::fs::write(&disk_path, &compressed_nar[..compressed_nar.len() - 1]).unwrap();
    let (trunc_head_status, _, _) =
        get_path(&router, axum::http::Method::HEAD, &nar_url_path).await;
    assert_eq!(trunc_head_status, axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let (trunc_status, _, _) = get_path(&router, axum::http::Method::GET, &nar_url_path).await;
    assert_eq!(trunc_status, axum::http::StatusCode::INTERNAL_SERVER_ERROR);

    std::fs::remove_file(&disk_path).unwrap();
    let (missing_blob_status, _, _) =
        get_path(&router, axum::http::Method::GET, &nar_url_path).await;
    assert_eq!(missing_blob_status, axum::http::StatusCode::INTERNAL_SERVER_ERROR);

    drop(std::fs::remove_dir_all(&dir));
}
