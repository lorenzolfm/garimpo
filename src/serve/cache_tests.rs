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
    get_path_with(router, method, path, &[]).await
}

async fn get_path_with(
    router: &axum::Router,
    method: axum::http::Method,
    path: &str,
    request_headers: &[(axum::http::HeaderName, &str)],
) -> (axum::http::StatusCode, axum::http::HeaderMap, Result<Vec<u8>, axum::Error>) {
    let mut request = axum::http::Request::builder().method(method).uri(path);
    for (name, value) in request_headers {
        request = request.header(name, *value);
    }
    let request = request.body(axum::body::Body::empty()).unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body =
        axum::body::to_bytes(response.into_body(), usize::MAX).await.map(|bytes| bytes.to_vec());
    (status, headers, body)
}

async fn assert_nar_resumes(router: &axum::Router, path: &str, file: &[u8]) {
    let (get, head) = (axum::http::Method::GET, axum::http::Method::HEAD);
    let range = axum::http::header::RANGE;
    let content_range = axum::http::header::CONTENT_RANGE;
    let size = file.len();

    for offset in [1, size / 2, size - 1] {
        let (status, headers, body) = get_path_with(
            router,
            get.clone(),
            path,
            &[(range.clone(), &format!("bytes={offset}-"))],
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::PARTIAL_CONTENT, "{offset}");
        assert_eq!(headers[&content_range], format!("bytes {offset}-{}/{size}", size - 1));
        assert_eq!(headers[axum::http::header::CONTENT_LENGTH], (size - offset).to_string());
        assert_eq!(headers[axum::http::header::CONTENT_TYPE], "application/x-nix-nar");
        assert_eq!(headers[axum::http::header::ACCEPT_RANGES], "bytes");
        assert_eq!(body.unwrap(), &file[offset..], "{offset}");
    }

    for offset in [size, size + 1] {
        let (status, headers, _) = get_path_with(
            router,
            get.clone(),
            path,
            &[(range.clone(), &format!("bytes={offset}-"))],
        )
        .await;
        assert_eq!(status, axum::http::StatusCode::RANGE_NOT_SATISFIABLE, "{offset}");
        assert_eq!(headers[&content_range], format!("bytes */{size}"));
    }

    let past_u64 = format!("bytes={}0-", u64::MAX);
    let ignored = [
        "bytes=0-",
        "bytes=1-2",
        "bytes=-1",
        "bytes=-",
        "bytes=+1-",
        "bytes=1-,3-",
        "items=1-",
        &past_u64,
    ];
    let if_range = (axum::http::header::IF_RANGE, "\"etag\"");
    let whole =
        ignored.into_iter().map(|value| (get.clone(), vec![(range.clone(), value)])).chain([
            (get.clone(), vec![]),
            (get.clone(), vec![(range.clone(), "bytes=1-"), if_range]),
            (head.clone(), vec![(range.clone(), "bytes=1-")]),
        ]);
    for (method, request_headers) in whole {
        let (status, headers, body) =
            get_path_with(router, method.clone(), path, &request_headers).await;
        assert_eq!(status, axum::http::StatusCode::OK, "{method} {request_headers:?}");
        assert_eq!(headers.get(&content_range), None, "{method} {request_headers:?}");
        assert_eq!(headers[axum::http::header::CONTENT_LENGTH], size.to_string());
        assert_eq!(headers[axum::http::header::ACCEPT_RANGES], "bytes");
        let expected = if method == head { &[][..] } else { file };
        assert_eq!(body.unwrap(), expected, "{method} {request_headers:?}");
    }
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
    let bytes = database::within(
        database::Budget::of(1),
        pool.read(async |connection| database::queries::nix_cache::cache_bytes(connection).await),
    )
    .await
    .unwrap();
    assert_eq!(bytes, i64::try_from(compressed_nar.len()).unwrap());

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
    assert_eq!(headers.get(axum::http::header::CACHE_CONTROL).unwrap(), "no-cache");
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
    assert_eq!(nar_headers.get(axum::http::header::CACHE_CONTROL).unwrap(), "no-cache");
    let downloaded_zst = nar_body.unwrap();
    assert_eq!(sha256(&downloaded_zst), file_sha256);
    let mut decompressed = Vec::new();
    zstd::stream::read::Decoder::new(downloaded_zst.as_slice())
        .unwrap()
        .read_to_end(&mut decompressed)
        .unwrap();
    assert_eq!(decompressed, raw_nar);
    assert_eq!(sha256(&decompressed), nar_sha256);

    assert_nar_resumes(&router, &nar_url_path, &compressed_nar).await;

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

type ControlClient =
    crate::proto::control_service_client::ControlServiceClient<tonic::transport::Channel>;
type MachineClient = crate::proto::machine_cache_service_client::MachineCacheServiceClient<
    tonic::transport::Channel,
>;
type WorkerClient =
    crate::proto::worker_service_client::WorkerServiceClient<tonic::transport::Channel>;

fn bearer_request<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

struct CacheGrpcHarness {
    test_database: database::testing::TestDatabase,
    control: ControlClient,
    admin_token: String,
    worker: WorkerClient,
    machines: MachineClient,
    cache_router: Option<axum::Router>,
    client: tokio_postgres::Client,
    cache_dir: Option<std::path::PathBuf>,
    _drain: stop::Drain,
    _tasks: stop::Tasks,
}

impl Drop for CacheGrpcHarness {
    fn drop(&mut self) {
        if let Some(dir) = &self.cache_dir {
            drop(std::fs::remove_dir_all(dir));
        }
    }
}

impl CacheGrpcHarness {
    async fn start(
        name: &str,
        enable_store: bool,
        limiter: features::nix_cache::RunUploadLimiter,
    ) -> Self {
        let test_database = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
        let (database, _close_pool) = database_runtime::Database::build(
            test_database.database_url(),
            database_runtime::PoolOptions::new(
                "cache-grpc-test",
                std::num::NonZeroU16::new(4).unwrap(),
                wait,
            ),
        );
        let pool = database.pool();
        let (sessions, _close_sessions) =
            database_runtime::Sessions::new(test_database.database_url());
        let cipher = std::sync::Arc::new(seal::testing::cipher());
        let mut watches =
            garimpo::watch::Builder::bounded(crate::testing::STREAMS_MAX, crate::testing::IDLE_MAX);
        let run_watch = watches.hub::<features::ci_watch::RunWatch>();
        let job_logs_watch = watches.hub::<features::ci_watch::JobLogsWatch>();
        let watches = watches.build();
        let indexes = std::sync::Arc::new(blind_index::testing::indexes());

        let (cache_dir, nar_writer, nar_reader, cache_router) = if enable_store {
            let dir = temp_cache_dir(name);
            let store = std::sync::Arc::new(garimpo::cache::store::LocalNarStore::new(dir.clone()));
            store.ensure_ready().unwrap();
            let writer: std::sync::Arc<dyn features::nix_cache::NarWriter> = store.clone();
            let reader: std::sync::Arc<dyn features::nix_cache::NarReader> = store;
            let router = handlers::rest::cache::router(handlers::rest::cache::CacheState {
                database: pool.clone(),
                cipher: std::sync::Arc::clone(&cipher),
                nar_reader: std::sync::Arc::clone(&reader),
            });
            (Some(dir), Some(writer), Some(reader), Some(router))
        } else {
            (None, None, None, None)
        };

        let schedule =
            std::sync::Arc::new(garimpo::cron::Schedule::new(garimpo::crons::CRONS).unwrap());
        let admin_state = handlers::grpc::admin::AdminState {
            database: pool.clone(),
            cipher: std::sync::Arc::clone(&cipher),
            indexes: std::sync::Arc::clone(&indexes),
            hasher: std::sync::Arc::new(password::Hasher::new(std::num::NonZeroU8::MIN)),
            error_floor: "1".parse().unwrap(),
            trusted_proxies: std::sync::Arc::new(features::forwarded::TrustedProxies::none()),
            relying_party: std::sync::Arc::new(crate::testing::relying_party()),
            login: features::admin_login::Login::Required,
            schedule,
            commit: features::admin_logs::RunningCommit::NONE,
        };
        let state = handlers::state::AppState {
            test_timings: features::nextest::Reports::new(pool.clone()),
            database: pool,
            cipher,
            indexes,
            commit: features::admin_logs::RunningCommit::NONE,
            run_watch,
            job_logs_watch,
            job_logs: features::job_logs::new().0,
            clone_token_minter: None,
            accessible_repo_lister: None,
            repo_file_fetcher: None,
            issue_opener: None,
            data_source_connector: std::sync::Arc::new(
                garimpo::data_sources::GrafanaConnector::new(
                    garimpo::github::client::SharedTls::default(),
                ),
            ),
            signal_reader: None,
            integrations: None,
            cache_url: enable_store.then(|| "http://cache.test".to_owned()),
            nar_writer,
            nar_reader,
            cache_upload_limiter: std::sync::Arc::new(limiter),
            cache_machine_max_bytes: features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT,
            grafana_webhook_secret: None,
            sentinel_config: None,
            sentinel_sweeper: None,
            notification_sender: None,
            webhook_trusted_senders: std::sync::Arc::new(
                features::github::TrustedSenders::default_owner(),
            ),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let admin_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let admin_address = admin_listener.local_addr().unwrap();
        let mut tasks = stop::Tasks::new();
        tasks.spawn("watch", |stop| garimpo::watch::run(watches, database, sessions, stop));
        let (draining, drain) = stop::Draining::within(&tasks);
        let admin_app_state = state.clone();
        let admin_draining = draining.clone();
        tokio::spawn(crate::serve::grpc(listener, state, draining, std::future::pending()));
        tokio::spawn(crate::serve::admin_grpc(
            admin_listener,
            admin_state,
            admin_app_state,
            admin_draining,
            std::future::pending(),
        ));

        let admin_url = format!("http://{admin_address}");
        let admin_token = crate::testing::control_admin_token(
            test_database.database_url(),
            &admin_url,
            &features::admin_permissions::Permission::CONTROL_PLANE,
        )
        .await;
        let admin_channel =
            tonic::transport::Endpoint::from_shared(admin_url).unwrap().connect().await.unwrap();
        let channel = tonic::transport::Endpoint::from_shared(format!("http://{address}"))
            .unwrap()
            .connect()
            .await
            .unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        Self {
            test_database,
            control: ControlClient::new(admin_channel),
            admin_token,
            worker: WorkerClient::new(channel.clone()),
            machines: MachineClient::new(channel),
            cache_router,
            client,
            cache_dir,
            _drain: drain,
            _tasks: tasks,
        }
    }

    async fn pair_worker(&mut self, name: &str) -> String {
        self.pair_labelled_worker(name, &["nix"]).await
    }

    async fn pair_labelled_worker(&mut self, name: &str, labels: &[&str]) -> String {
        let labels: Vec<String> = labels.iter().map(|&label| label.to_owned()).collect();
        let issued = self
            .control
            .create_pairing_token(bearer_request(
                crate::proto::CreatePairingTokenRequest {
                    labels: labels.clone(),
                    ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                    machine_name: Some(name.to_owned()),
                    code_rule: Some(crate::proto::WorkerCodeRule {
                        rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                    }),
                },
                &self.admin_token,
            ))
            .await
            .unwrap()
            .into_inner();
        let paired = self
            .worker
            .pair(crate::proto::PairRequest {
                pairing_token: issued.token,
                name: name.to_owned(),
                target: Some(crate::proto::WorkerTargetInput {
                    target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
                }),
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 8,
                    memory_mib: 16_384,
                    disk_free_mib: 50_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                labels,
                max_concurrency: 2,
                accepting_work: true,
                budget: None,
                supports_budget_leasing: false,
            })
            .await
            .unwrap()
            .into_inner();
        paired.bearer_token
    }

    async fn upsert_project(
        &mut self,
        slug: &str,
        repo_id: i64,
        cache_name: Option<&str>,
    ) -> crate::proto::Project {
        self.control
            .upsert_project(bearer_request(
                crate::proto::UpsertProjectRequest {
                    slug: slug.to_owned(),
                    github_owner: "lorenzolfm".to_owned(),
                    github_repo: slug.to_owned(),
                    github_repo_id: repo_id,
                    installation_id: 2002,
                    visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                    trust_policy: Some(
                        crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                            crate::proto::TrustedAuthorsPolicyInput {
                                trusted_authors: vec!["lorenzolfm".to_owned()],
                                allow_forks: false,
                            },
                        ),
                    ),
                    default_labels: vec!["nix".to_owned()],
                    config_override_toml: None,
                    enabled: true,
                    cache_name: cache_name.map(str::to_owned),
                    create_only: false,
                    mode: None,
                    default_branch: None,
                },
                &self.admin_token,
            ))
            .await
            .unwrap()
            .into_inner()
            .project
            .unwrap()
    }

    async fn trigger_single_job(
        &mut self,
        project_id: i64,
        trigger: crate::proto::trigger_run_request::Trigger,
        ref_name: &str,
        actor: &str,
    ) -> i64 {
        self.trigger_step(project_id, trigger, ref_name, actor, "{}", 1).await.jobs[0].id
    }

    async fn trigger_step(
        &mut self,
        project_id: i64,
        trigger: crate::proto::trigger_run_request::Trigger,
        ref_name: &str,
        actor: &str,
        spec_json: &str,
        max_attempts: u32,
    ) -> crate::proto::TriggerRunResponse {
        self.control
            .trigger_run(bearer_request(
                crate::proto::TriggerRunRequest {
                    project_id,
                    trigger: Some(trigger),
                    ref_name: ref_name.to_owned(),
                    head_sha: "a".repeat(40),
                    actor: actor.to_owned(),
                    jobs: vec![crate::proto::NewJobInput {
                        name: "check".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["nix".to_owned()],
                        spec_json: spec_json.to_owned(),
                        max_attempts: Some(max_attempts),
                        reuse_key: None,
                    }],
                },
                &self.admin_token,
            ))
            .await
            .unwrap()
            .into_inner()
    }

    async fn check_run_reports(&self) -> Vec<features::github::ReportCheckRun> {
        self.client
            .query("SELECT payload::text FROM outbox WHERE payload ? 'stage'", &[])
            .await
            .unwrap()
            .into_iter()
            .map(|row| serde_json::from_str(row.get(0)).unwrap())
            .collect()
    }

    async fn lease_job(&mut self, bearer: &str) -> crate::proto::LeasedJobAssignment {
        self.worker
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
                bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .unwrap()
    }

    async fn start_job(&mut self, bearer: &str, job_id: i64, lease_id: i64) {
        self.worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id,
                    lease_id,
                    lease_ttl: None,
                    mark_running: true,
                },
                bearer,
            ))
            .await
            .unwrap();
    }

    async fn complete_job(&mut self, bearer: &str, job_id: i64, lease_id: i64, succeeded: bool) {
        self.start_job(bearer, job_id, lease_id).await;
        self.finish_job(bearer, job_id, lease_id, succeeded).await;
    }

    async fn finish_job(&mut self, bearer: &str, job_id: i64, lease_id: i64, succeeded: bool) {
        let outcome = if succeeded {
            crate::proto::complete_job_request::Outcome::Succeeded(
                crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
            )
        } else {
            crate::proto::complete_job_request::Outcome::Failed(crate::proto::JobFailedInput {
                exit_code: Some(1),
                summary_markdown: Some("failed".to_owned()),
            })
        };
        self.worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id,
                    lease_id,
                    outcome: Some(outcome),
                    stats: None,
                    summary_json: None,
                },
                bearer,
            ))
            .await
            .unwrap();
    }
}

fn upload_metadata(
    cache: &str,
    job_id: i64,
    lease_id: i64,
    store_path: &str,
    raw_nar: &[u8],
    compressed_nar: &[u8],
    references: Vec<String>,
) -> crate::proto::UploadNarMetadata {
    crate::proto::UploadNarMetadata {
        cache: cache.to_owned(),
        job_id,
        lease_id,
        store_path: store_path.to_owned(),
        nar_sha256: sha256(raw_nar).as_bytes().to_vec(),
        nar_size: u64::try_from(raw_nar.len()).unwrap(),
        file_sha256: sha256(compressed_nar).as_bytes().to_vec(),
        file_size: u64::try_from(compressed_nar.len()).unwrap(),
        compression: Some(crate::proto::NarCompressionInput {
            compression: Some(crate::proto::nar_compression_input::Compression::Zstd(())),
        }),
        references,
        deriver: Some("a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-pkg.drv".to_owned()),
        signatures: Vec::new(),
        ca: None,
    }
}

fn upload_stream_messages(
    metadata: crate::proto::UploadNarMetadata,
    compressed_nar: &[u8],
    chunk_size: usize,
) -> Vec<crate::proto::UploadNarRequest> {
    let mut messages = vec![crate::proto::UploadNarRequest {
        payload: Some(crate::proto::upload_nar_request::Payload::Metadata(metadata)),
    }];
    for chunk in compressed_nar.chunks(chunk_size) {
        messages.push(crate::proto::UploadNarRequest {
            payload: Some(crate::proto::upload_nar_request::Payload::Chunk(chunk.to_vec())),
        });
    }
    messages
}

#[tokio::test]
async fn worker_grpc_cache_push_enforces_trust_auth_validation_concurrency_and_serves_signed_nar() {
    let mut harness =
        CacheGrpcHarness::start("grpc-push", true, features::nix_cache::RunUploadLimiter::new())
            .await;
    let bearer_a = harness.pair_worker("worker-a").await;
    let bearer_b = harness.pair_worker("worker-b").await;

    let cached_project = harness.upsert_project("cached-app", 5001, Some("main")).await;
    assert_eq!(cached_project.cache_name.as_deref(), Some("main"));
    let plain_project = harness.upsert_project("plain-app", 5002, None).await;
    assert_eq!(plain_project.cache_name, None);

    let untrusted_job_id = harness
        .trigger_single_job(
            cached_project.id,
            crate::proto::trigger_run_request::Trigger::PullRequest(
                crate::proto::PullRequestTriggerInput { pr_number: 7, base_sha: "b".repeat(40) },
            ),
            "refs/pull/7/head",
            "stranger",
        )
        .await;
    let untrusted_lease = harness.lease_job(&bearer_a).await;
    assert_eq!(untrusted_lease.job.as_ref().unwrap().id, untrusted_job_id);
    assert_eq!(untrusted_lease.cache_push_name, None);
    harness.complete_job(&bearer_a, untrusted_job_id, untrusted_lease.lease_id, true).await;

    let plain_job_id = harness
        .trigger_single_job(
            plain_project.id,
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: None,
            }),
            "refs/heads/main",
            "lorenzolfm",
        )
        .await;
    let plain_lease = harness.lease_job(&bearer_a).await;
    assert_eq!(plain_lease.job.as_ref().unwrap().id, plain_job_id);
    assert_eq!(plain_lease.cache_push_name, None);
    harness.complete_job(&bearer_a, plain_job_id, plain_lease.lease_id, true).await;

    let trusted_pr_job_id = harness
        .trigger_single_job(
            cached_project.id,
            crate::proto::trigger_run_request::Trigger::PullRequest(
                crate::proto::PullRequestTriggerInput { pr_number: 8, base_sha: "b".repeat(40) },
            ),
            "refs/pull/8/head",
            "lorenzolfm",
        )
        .await;
    let trusted_pr_lease = harness.lease_job(&bearer_a).await;
    assert_eq!(trusted_pr_lease.job.as_ref().unwrap().id, trusted_pr_job_id);
    assert_eq!(trusted_pr_lease.cache_push_name, None);
    harness.complete_job(&bearer_a, trusted_pr_job_id, trusted_pr_lease.lease_id, true).await;

    let feature_job_id = harness
        .trigger_single_job(
            cached_project.id,
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: None,
            }),
            "refs/heads/feature",
            "lorenzolfm",
        )
        .await;
    let feature_lease = harness.lease_job(&bearer_a).await;
    assert_eq!(feature_lease.job.as_ref().unwrap().id, feature_job_id);
    assert_eq!(feature_lease.cache_push_name, None);
    harness.complete_job(&bearer_a, feature_job_id, feature_lease.lease_id, true).await;

    let failed_job_id = harness
        .trigger_single_job(
            cached_project.id,
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: None,
            }),
            "refs/heads/main",
            "lorenzolfm",
        )
        .await;
    let failed_lease = harness.lease_job(&bearer_a).await;
    assert_eq!(failed_lease.job.as_ref().unwrap().id, failed_job_id);
    assert_eq!(failed_lease.cache_push_name.as_deref(), Some("main"));
    harness.complete_job(&bearer_a, failed_job_id, failed_lease.lease_id, false).await;

    let job_id = harness
        .trigger_single_job(
            cached_project.id,
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: None,
            }),
            "refs/heads/main",
            "lorenzolfm",
        )
        .await;
    let lease = harness.lease_job(&bearer_a).await;
    assert_eq!(lease.job.as_ref().unwrap().id, job_id);
    assert_eq!(lease.cache_push_name.as_deref(), Some("main"));

    let path_one = "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-worker-pushed-one";
    let path_two = "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-worker-pushed-two";

    let before_start = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: lease.lease_id,
                cache: "main".to_owned(),
                store_paths: vec![path_one.to_owned()],
                job_id,
            },
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(before_start.code(), tonic::Code::PermissionDenied);

    harness.start_job(&bearer_a, job_id, lease.lease_id).await;

    let unauth = harness
        .worker
        .query_missing_paths(crate::proto::QueryMissingPathsRequest {
            lease_id: lease.lease_id,
            cache: "main".to_owned(),
            store_paths: vec![path_one.to_owned()],
            job_id,
        })
        .await
        .unwrap_err();
    assert_eq!(unauth.code(), tonic::Code::Unauthenticated);

    let wrong_worker = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: lease.lease_id,
                cache: "main".to_owned(),
                store_paths: vec![path_one.to_owned()],
                job_id,
            },
            &bearer_b,
        ))
        .await
        .unwrap_err();
    assert_eq!(wrong_worker.code(), tonic::Code::PermissionDenied);

    let wrong_cache = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: lease.lease_id,
                cache: "other".to_owned(),
                store_paths: vec![path_one.to_owned()],
                job_id,
            },
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(wrong_cache.code(), tonic::Code::PermissionDenied);

    let missing_job = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: lease.lease_id,
                cache: "main".to_owned(),
                store_paths: vec![path_one.to_owned()],
                job_id: 999_999,
            },
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(missing_job.code(), tonic::Code::NotFound);

    let queried = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: lease.lease_id,
                cache: "main".to_owned(),
                store_paths: vec![path_one.to_owned(), path_one.to_owned(), path_two.to_owned()],
                job_id,
            },
            &bearer_a,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(queried.missing_store_paths, vec![path_one, path_two]);

    let raw_nar = b"nix-archive-1-grpc-streamed-payload-for-garimpo-cache-upload".to_vec();
    let compressed_nar = zstd::stream::encode_all(raw_nar.as_slice(), 3).unwrap();

    let empty_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(Vec::<crate::proto::UploadNarRequest>::new()),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(empty_err.code(), tonic::Code::InvalidArgument);

    let chunk_first_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(vec![crate::proto::UploadNarRequest {
                payload: Some(crate::proto::upload_nar_request::Payload::Chunk(b"abc".to_vec())),
            }]),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(chunk_first_err.code(), tonic::Code::InvalidArgument);

    let valid_meta = upload_metadata(
        "main",
        job_id,
        lease.lease_id,
        path_one,
        &raw_nar,
        &compressed_nar,
        Vec::new(),
    );

    for denied_id in
        [untrusted_job_id, trusted_pr_job_id, feature_job_id, plain_job_id, failed_job_id]
    {
        let query = crate::proto::QueryMissingPathsRequest {
            lease_id: lease.lease_id,
            cache: "main".to_owned(),
            store_paths: vec![path_one.to_owned()],
            job_id: denied_id,
        };
        let denied =
            harness.worker.query_missing_paths(bearer_request(query, &bearer_a)).await.unwrap_err();
        assert_eq!(denied.code(), tonic::Code::PermissionDenied);

        let metadata = crate::proto::UploadNarMetadata { job_id: denied_id, ..valid_meta.clone() };
        let messages = upload_stream_messages(metadata, &compressed_nar, 16);
        let denied = harness
            .worker
            .upload_nar(bearer_request(tokio_stream::iter(messages), &bearer_a))
            .await
            .unwrap_err();
        assert_eq!(denied.code(), tonic::Code::PermissionDenied);
    }

    let dup_meta_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(vec![
                crate::proto::UploadNarRequest {
                    payload: Some(crate::proto::upload_nar_request::Payload::Metadata(
                        valid_meta.clone(),
                    )),
                },
                crate::proto::UploadNarRequest {
                    payload: Some(crate::proto::upload_nar_request::Payload::Metadata(
                        valid_meta.clone(),
                    )),
                },
            ]),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(dup_meta_err.code(), tonic::Code::InvalidArgument);

    let truncated_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(
                valid_meta.clone(),
                &compressed_nar[..compressed_nar.len() - 1],
                16,
            )),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(truncated_err.code(), tonic::Code::InvalidArgument);

    let mut bad_file_hash = valid_meta.clone();
    bad_file_hash.file_sha256[0] ^= 0xff;
    let bad_file_hash_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(bad_file_hash, &compressed_nar, 16)),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_file_hash_err.code(), tonic::Code::InvalidArgument);

    let corrupt_zst = b"not-valid-zstd-bytes-at-all".to_vec();
    let corrupt_meta = upload_metadata(
        "main",
        job_id,
        lease.lease_id,
        path_one,
        &raw_nar,
        &corrupt_zst,
        Vec::new(),
    );
    let corrupt_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(corrupt_meta, &corrupt_zst, 16)),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(corrupt_err.code(), tonic::Code::InvalidArgument);

    let mut bad_nar_hash = valid_meta.clone();
    bad_nar_hash.nar_sha256[0] ^= 0xff;
    let bad_nar_hash_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(bad_nar_hash, &compressed_nar, 16)),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_nar_hash_err.code(), tonic::Code::InvalidArgument);

    let mut trailing_garbage = compressed_nar.clone();
    trailing_garbage.extend_from_slice(b"trailing-garbage");
    let trailing_meta = upload_metadata(
        "main",
        job_id,
        lease.lease_id,
        path_one,
        &raw_nar,
        &trailing_garbage,
        Vec::new(),
    );
    let trailing_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(trailing_meta, &trailing_garbage, 16)),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(trailing_err.code(), tonic::Code::InvalidArgument);

    let mut empty_deriver_meta = valid_meta.clone();
    empty_deriver_meta.deriver = Some(String::new());
    let empty_deriver_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(empty_deriver_meta, &compressed_nar, 16)),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(empty_deriver_err.code(), tonic::Code::InvalidArgument);

    let mut empty_ca_meta = valid_meta.clone();
    empty_ca_meta.ca = Some(String::new());
    let empty_ca_err = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(empty_ca_meta, &compressed_nar, 16)),
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(empty_ca_err.code(), tonic::Code::InvalidArgument);

    let tmp_dir = harness.cache_dir.as_ref().unwrap().join("nar").join(".tmp");
    assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);

    let mut worker_c1 = harness.worker.clone();
    let mut worker_c2 = harness.worker.clone();
    let msgs_c1 = upload_stream_messages(valid_meta.clone(), &compressed_nar, 11);
    let msgs_c2 = upload_stream_messages(valid_meta.clone(), &compressed_nar, 13);
    let (first_outcome, second_outcome) = tokio::join!(
        worker_c1.upload_nar(bearer_request(tokio_stream::iter(msgs_c1), &bearer_a)),
        worker_c2.upload_nar(bearer_request(tokio_stream::iter(msgs_c2), &bearer_a)),
    );
    let first_reply = first_outcome.unwrap().into_inner();
    let second_reply = second_outcome.unwrap().into_inner();
    let first_created = matches!(
        first_reply.outcome,
        Some(crate::proto::upload_nar_response::Outcome::Created(()))
    );
    let second_created = matches!(
        second_reply.outcome,
        Some(crate::proto::upload_nar_response::Outcome::Created(()))
    );
    assert!(first_created || second_created);
    assert!(!(first_created && second_created));

    let meta_two = upload_metadata(
        "main",
        job_id,
        lease.lease_id,
        path_two,
        &raw_nar,
        &compressed_nar,
        Vec::new(),
    );
    let resp_two = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(meta_two, &compressed_nar, 16)),
            &bearer_a,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(resp_two.outcome, Some(crate::proto::upload_nar_response::Outcome::Created(())));
    assert_eq!(resp_two.bytes_received, u64::try_from(compressed_nar.len()).unwrap());

    let nar_rows: i64 =
        harness.client.query_one("SELECT count(*) FROM nix_cache_nars", &[]).await.unwrap().get(0);
    let narinfo_rows: i64 = harness
        .client
        .query_one("SELECT count(*) FROM nix_cache_narinfos", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(nar_rows, 1);
    assert_eq!(narinfo_rows, 0);

    let requery = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: lease.lease_id,
                cache: "main".to_owned(),
                store_paths: vec![path_one.to_owned(), path_two.to_owned()],
                job_id,
            },
            &bearer_a,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(requery.missing_store_paths, Vec::<String>::new());

    let reupload = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(valid_meta, &compressed_nar, 16)),
            &bearer_a,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        reupload.outcome,
        Some(crate::proto::upload_nar_response::Outcome::AlreadyPresent(()))
    );
    assert_eq!(reupload.bytes_received, 0);

    harness.finish_job(&bearer_a, job_id, lease.lease_id, true).await;
    let stale = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                cache: "main".to_owned(),
                store_paths: vec![path_one.to_owned()],
                job_id,
                lease_id: lease.lease_id,
            },
            &bearer_a,
        ))
        .await
        .unwrap_err();
    assert_eq!(stale.code(), tonic::Code::PermissionDenied);
    let router = harness.cache_router.as_ref().unwrap();
    let (status, _, body) = get_path(
        router,
        axum::http::Method::GET,
        "/cache/main/2al3w435kf5zd3b46yspkwg0vbkabcyb.narinfo",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let narinfo_text = String::from_utf8(body.unwrap()).unwrap();
    let pub_key_bytes: Vec<u8> = harness
        .client
        .query_one("SELECT signing_public_key FROM nix_caches WHERE name = 'main'", &[])
        .await
        .unwrap()
        .get(0);
    let pub_key = features::nix_cache::format_public_key(
        &database::types::nix_cache::NixCacheName::parse("main").unwrap(),
        &database::types::nix_cache::Ed25519PublicKey::from_bytes(
            pub_key_bytes.try_into().unwrap(),
        ),
    );
    assert_eq!(verify_narinfo_text(&pub_key, &narinfo_text), Ok(()));
    let url = parse_narinfo_fields(&narinfo_text)["URL"][0].clone();
    let (nar_status, _, nar_body) =
        get_path(router, axum::http::Method::GET, &format!("/cache/main/{url}")).await;
    assert_eq!(nar_status, axum::http::StatusCode::OK);
    assert_eq!(zstd::stream::decode_all(nar_body.unwrap().as_slice()).unwrap(), raw_nar);
}

#[tokio::test]
async fn worker_grpc_cache_push_enforces_per_run_limits_and_disabled_store() {
    let mut no_store =
        CacheGrpcHarness::start("no-store", false, features::nix_cache::RunUploadLimiter::new())
            .await;
    let bearer_no_store = no_store.pair_worker("worker-ns").await;
    let project_ns = no_store.upsert_project("ns-app", 6001, Some("main")).await;
    let job_ns = no_store
        .trigger_single_job(
            project_ns.id,
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: None,
            }),
            "refs/heads/main",
            "lorenzolfm",
        )
        .await;
    let lease_ns = no_store.lease_job(&bearer_no_store).await;
    assert_eq!(lease_ns.cache_push_name, None);
    no_store.complete_job(&bearer_no_store, job_ns, lease_ns.lease_id, true).await;
    let unavail = no_store
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: lease_ns.lease_id,
                cache: "main".to_owned(),
                store_paths: vec!["/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-a".to_owned()],
                job_id: job_ns,
            },
            &bearer_no_store,
        ))
        .await
        .unwrap_err();
    assert_eq!(unavail.code(), tonic::Code::FailedPrecondition);

    let limiter = features::nix_cache::RunUploadLimiter::with_limits(
        features::nix_cache::RunUploadLimits {
            max_queried_paths: 2,
            max_uploaded_paths: 1,
            max_uploaded_bytes: 1024,
        },
        16,
    );
    let mut harness = CacheGrpcHarness::start("grpc-limits", true, limiter).await;
    let bearer = harness.pair_worker("worker-lim").await;
    let project = harness.upsert_project("lim-app", 6002, Some("main")).await;

    let failed_job = harness
        .trigger_single_job(
            project.id,
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: None,
            }),
            "refs/heads/main",
            "lorenzolfm",
        )
        .await;
    let failed_lease = harness.lease_job(&bearer).await;
    harness.complete_job(&bearer, failed_job, failed_lease.lease_id, false).await;
    let failed_err = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: failed_lease.lease_id,
                cache: "main".to_owned(),
                store_paths: vec!["/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-a".to_owned()],
                job_id: failed_job,
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(failed_err.code(), tonic::Code::PermissionDenied);

    let ok_job = harness
        .trigger_single_job(
            project.id,
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: None,
            }),
            "refs/heads/main",
            "lorenzolfm",
        )
        .await;
    let ok_lease = harness.lease_job(&bearer).await;
    harness.start_job(&bearer, ok_job, ok_lease.lease_id).await;

    let path_a = "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-lim-a";
    let path_b = "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-lim-b";
    let q1 = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: ok_lease.lease_id,
                cache: "main".to_owned(),
                store_paths: vec![path_a.to_owned(), path_b.to_owned()],
                job_id: ok_job,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(q1.missing_store_paths.len(), 2);

    let q_exhausted = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: ok_lease.lease_id,
                cache: "main".to_owned(),
                store_paths: vec![path_a.to_owned()],
                job_id: ok_job,
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(q_exhausted.code(), tonic::Code::ResourceExhausted);

    let raw = b"nix-archive-1-small-payload".to_vec();
    let zst = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
    let m1 = upload_metadata("main", ok_job, ok_lease.lease_id, path_a, &raw, &zst, Vec::new());
    let up1 = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(m1, &zst, 64)),
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(up1.outcome, Some(crate::proto::upload_nar_response::Outcome::Created(())));

    let m2 = upload_metadata("main", ok_job, ok_lease.lease_id, path_b, &raw, &zst, Vec::new());
    let up_exhausted = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(m2, &zst, 64)),
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(up_exhausted.code(), tonic::Code::ResourceExhausted);

    harness.finish_job(&bearer, ok_job, ok_lease.lease_id, true).await;
    let (next_job, next_lease) = harness.running_push(project.id, &bearer, "main").await;
    harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: next_lease,
                cache: "main".to_owned(),
                store_paths: vec![path_b.to_owned(), path_b.to_owned()],
                job_id: next_job,
            },
            &bearer,
        ))
        .await
        .unwrap();
    let existing = upload_metadata("main", next_job, next_lease, path_a, &raw, &zst, Vec::new());
    let denied = harness
        .worker
        .upload_nar(bearer_request(
            tokio_stream::iter(upload_stream_messages(existing, &zst, 64)),
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(denied.code(), tonic::Code::ResourceExhausted);
    let pins: i64 = harness
        .client
        .query_one("SELECT count(*) FROM nix_cache_job_paths WHERE job_id = $1", &[&next_job])
        .await
        .unwrap()
        .get(0);
    assert_eq!(pins, 0);
}

impl CacheGrpcHarness {
    async fn running_push(&mut self, project_id: i64, bearer: &str, branch: &str) -> (i64, i64) {
        let job_id = self
            .trigger_single_job(
                project_id,
                crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                    base_sha: None,
                }),
                &format!("refs/heads/{branch}"),
                "lorenzolfm",
            )
            .await;
        let lease = self.lease_job(bearer).await;
        assert_eq!(lease.job.unwrap().id, job_id);
        assert_eq!(lease.cache_push_name.as_deref(), Some("main"));
        assert_eq!(lease.cache_substituter.unwrap().url, "http://cache.test/cache/main");
        self.start_job(bearer, job_id, lease.lease_id).await;
        (job_id, lease.lease_id)
    }

    async fn stage_path(
        &mut self,
        bearer: &str,
        job_id: i64,
        lease_id: i64,
        path: &str,
        references: &[&str],
    ) -> database::types::Sha256Digest {
        self.stage_signed_path(bearer, job_id, lease_id, path, references, Vec::new()).await
    }

    async fn stage_signed_path(
        &mut self,
        bearer: &str,
        job_id: i64,
        lease_id: i64,
        path: &str,
        references: &[&str],
        signatures: Vec<String>,
    ) -> database::types::Sha256Digest {
        let raw = path.as_bytes();
        let compressed = zstd::stream::encode_all(raw, 3).unwrap();
        let meta = upload_metadata(
            "main",
            job_id,
            lease_id,
            path,
            raw,
            &compressed,
            references.iter().map(|s| s.strip_prefix("/nix/store/").unwrap().to_owned()).collect(),
        );
        let meta = crate::proto::UploadNarMetadata { signatures, ..meta };
        let messages = upload_stream_messages(meta, &compressed, 64);
        let result = self
            .worker
            .upload_nar(bearer_request(tokio_stream::iter(messages), bearer))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(result.outcome, Some(crate::proto::upload_nar_response::Outcome::Created(())));
        sha256(raw)
    }
}

fn retention_policy(
    max_age_days: i64,
    max_bytes: i64,
    target_bytes: i64,
) -> garimpo::cache::retention::Policy {
    let age = time::Duration::days(max_age_days);
    garimpo::cache::retention::Policy::new(age, max_bytes, target_bytes).unwrap()
}

#[tokio::test]
async fn cache_retention_keeps_each_latest_closure_including_reused_paths() {
    let mut harness = CacheGrpcHarness::start(
        "cache-retention",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let bearer = harness.pair_worker("worker-a").await;
    let one = harness.upsert_project("one", 5101, Some("main")).await;
    let two = harness.upsert_project("two", 5102, Some("main")).await;
    let store = garimpo::cache::store::LocalNarStore::new(harness.cache_dir.clone().unwrap());
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    let leaf = "/nix/store/00000000000000000000000000000001-leaf";
    let root = "/nix/store/00000000000000000000000000000002-root";
    let old = "/nix/store/00000000000000000000000000000003-old";
    let other = "/nix/store/00000000000000000000000000000004-other";
    let failed = "/nix/store/00000000000000000000000000000005-failed";
    let release = "/nix/store/00000000000000000000000000000006-release";
    let (job, lease) = harness.running_push(one.id, &bearer, "main").await;
    let leaf_hash = harness.stage_path(&bearer, job, lease, leaf, &[]).await;
    let root_hash = harness.stage_path(&bearer, job, lease, root, &[root, leaf]).await;
    let old_hash = harness.stage_path(&bearer, job, lease, old, &[]).await;
    harness.finish_job(&bearer, job, lease, true).await;
    let (job, lease) = harness.running_push(two.id, &bearer, "main").await;
    let other_hash = harness.stage_path(&bearer, job, lease, other, &[]).await;
    harness.finish_job(&bearer, job, lease, true).await;
    let (job_id, lease_id) = harness.running_push(one.id, &bearer, "main").await;
    let query = crate::proto::QueryMissingPathsRequest {
        lease_id,
        job_id,
        store_paths: vec![root.to_owned()],
        cache: "main".to_owned(),
    };
    let response = harness
        .worker
        .query_missing_paths(bearer_request(query, &bearer))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.missing_store_paths, Vec::<String>::new());
    harness.finish_job(&bearer, job_id, lease_id, true).await;
    let (job, lease) = harness.running_push(one.id, &bearer, "main").await;
    let failed_hash = harness.stage_path(&bearer, job, lease, failed, &[]).await;
    harness.finish_job(&bearer, job, lease, false).await;
    client
        .execute(
            "UPDATE projects SET cache_push_branches = ARRAY['release'] WHERE id = $1",
            &[&one.id],
        )
        .await
        .unwrap();
    let (job, lease) = harness.running_push(one.id, &bearer, "release").await;
    let release_hash = harness.stage_path(&bearer, job, lease, release, &[]).await;
    let removed = garimpo::cache::retention::collect(&pool, &store, retention_policy(30, 1, 0))
        .await
        .unwrap();
    assert_eq!(removed, 2);
    assert!(!store.nar_exists(&old_hash).unwrap());
    assert!(!store.nar_exists(&failed_hash).unwrap());
    assert!(store.nar_exists(&release_hash).unwrap());
    harness.finish_job(&bearer, job, lease, true).await;
    let rows: i64 =
        client.query_one("SELECT count(*) FROM nix_cache_narinfos", &[]).await.unwrap().get(0);
    assert_eq!(rows, 4);
    client
        .execute("UPDATE nix_cache_access SET accessed_at = now() - interval '15 days'", &[])
        .await
        .unwrap();
    let removed =
        garimpo::cache::retention::collect(&pool, &store, retention_policy(14, i64::MAX, 0))
            .await
            .unwrap();
    assert_eq!(removed, 1);
    assert!(!store.nar_exists(&release_hash).unwrap());
    for hash in [leaf_hash, root_hash, other_hash] {
        assert!(store.nar_exists(&hash).unwrap());
    }
    drop(closer);
}

#[tokio::test]
async fn cache_upload_metrics_only_count_successful_transfers() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let mut harness = CacheGrpcHarness::start(
        "cache-metrics",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let (job, lease) = harness.running_push(project.id, &bearer, "main").await;
    let path = "/nix/store/00000000000000000000000000000001-output";
    let raw = path.as_bytes();
    let compressed = zstd::stream::encode_all(raw, 3).unwrap();
    let request = |bytes: &[u8]| {
        let meta = upload_metadata("main", job, lease, path, raw, bytes, Vec::new());
        bearer_request(tokio_stream::iter(upload_stream_messages(meta, bytes, 4)), &bearer)
    };
    let error = harness.worker.upload_nar(request(b"invalid zstd")).await.unwrap_err();
    assert_eq!(error.code(), tonic::Code::InvalidArgument);
    let created = harness.worker.upload_nar(request(&compressed)).await.unwrap().into_inner();
    assert_eq!(created.bytes_received, u64::try_from(compressed.len()).unwrap());
    let duplicate = harness.worker.upload_nar(request(&compressed)).await.unwrap().into_inner();
    assert_eq!(duplicate.bytes_received, 0);

    meters.force_flush().unwrap();
    let snapshot = exporter.get_finished_metrics().unwrap();
    let mut durations = std::collections::BTreeMap::new();
    let mut throughput = None;
    for metric in snapshot
        .last()
        .unwrap()
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
    {
        let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
            opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
        ) = metric.data()
        else {
            continue;
        };
        match metric.name() {
            "garimpo.nar.upload.duration" => {
                assert_eq!(metric.unit(), "s");
                for point in histogram.data_points() {
                    assert_eq!(point.count(), 1);
                    assert_eq!(
                        point.bounds().collect::<Vec<_>>(),
                        [
                            0.0001, 0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0,
                            7.5, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0,
                        ]
                    );
                    assert_eq!(point.attributes().count(), 1);
                    let phase = point.attributes().next().unwrap();
                    assert_eq!(phase.key.as_str(), "upload.phase");
                    assert!(point.sum() >= 0.0 && point.sum().is_finite());
                    assert!(durations.insert(phase.value.to_string(), point.sum()).is_none());
                }
            },
            "garimpo.nar.upload.throughput" => {
                assert_eq!(metric.unit(), "By/s");
                assert_eq!(histogram.data_points().count(), 1);
                let point = histogram.data_points().next().unwrap();
                assert_eq!(point.count(), 1);
                assert_eq!(point.attributes().count(), 0);
                let bounds = std::iter::successors(Some(65_536.0), |value| Some(value * 2.0));
                assert!(point.bounds().eq(bounds.take(17)));
                throughput = Some(point.sum());
            },
            _ => {},
        }
    }
    assert_eq!(durations.len(), 5);
    assert!(durations["storage"] > 0.0);
    assert!(durations["verify"] > 0.0);
    assert!(durations["receive"] > 0.0);
    assert!(durations["transfer"] >= durations["receive"] + durations["backpressure"]);
    let bytes = f64::from(u32::try_from(compressed.len()).unwrap());
    assert!((throughput.unwrap() * durations["transfer"] - bytes).abs() < 1e-9);
}

#[tokio::test]
async fn cache_upload_refuses_a_stale_lease_even_if_it_ends_mid_stream() {
    let mut harness =
        CacheGrpcHarness::start("cache-fence", true, features::nix_cache::RunUploadLimiter::new())
            .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let (job, lease) = harness.running_push(project.id, &bearer, "main").await;
    let path = "/nix/store/00000000000000000000000000000001-output";
    let raw = path.as_bytes();
    let compressed = zstd::stream::encode_all(raw, 3).unwrap();
    let meta = upload_metadata("main", job, lease, path, raw, &compressed, Vec::new());
    let mut stale = meta.clone();
    stale.lease_id += 1;
    let messages = upload_stream_messages(stale, &compressed, 64);
    let error = harness
        .worker
        .upload_nar(bearer_request(tokio_stream::iter(messages), &bearer))
        .await
        .unwrap_err();
    assert_eq!(error.code(), tonic::Code::PermissionDenied);

    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let request = bearer_request(tokio_stream::wrappers::ReceiverStream::new(rx), &bearer);
    let mut worker = harness.worker.clone();
    let task = tokio::spawn(async move { worker.upload_nar(request).await });
    let mut messages = upload_stream_messages(meta, &compressed, 64).into_iter();
    tx.send(messages.next().unwrap()).await.unwrap();
    let dir = harness.cache_dir.as_ref().unwrap().join("nar/.tmp");
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !std::fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_some()) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    harness.finish_job(&bearer, job, lease, true).await;
    for chunk in messages {
        tx.send(chunk).await.unwrap();
    }
    drop(tx);
    let error = task.await.unwrap().unwrap_err();
    assert_eq!(error.code(), tonic::Code::PermissionDenied);
    let rows: i64 = harness
        .client
        .query_one("SELECT count(*) FROM nix_cache_narinfos", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(rows, 0);
    let store = garimpo::cache::store::LocalNarStore::new(harness.cache_dir.clone().unwrap());
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    garimpo::cache::retention::collect(&pool, &store, retention_policy(14, i64::MAX, 0))
        .await
        .unwrap();
    assert!(!store.nar_exists(&sha256(raw)).unwrap());
    drop((closer, client));
}

#[tokio::test]
async fn cache_retention_preserves_the_last_success_across_a_failed_rerun() {
    let mut harness =
        CacheGrpcHarness::start("cache-rerun", true, features::nix_cache::RunUploadLimiter::new())
            .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let store = garimpo::cache::store::LocalNarStore::new(harness.cache_dir.clone().unwrap());
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    let path = "/nix/store/00000000000000000000000000000001-original";
    let (job, lease) = harness.running_push(project.id, &bearer, "main").await;
    let original = harness.stage_path(&bearer, job, lease, path, &[]).await;
    harness.finish_job(&bearer, job, lease, true).await;
    let run_id =
        client.query_one("SELECT run_id FROM jobs WHERE id = $1", &[&job]).await.unwrap().get(0);
    let rerun =
        crate::proto::RerunRunRequest { run_id, mode: i32::from(crate::proto::RerunRunMode::All) };
    let collect = async || {
        garimpo::cache::retention::collect(&pool, &store, retention_policy(14, 1, 0)).await.unwrap()
    };
    harness.control.rerun_run(bearer_request(rerun, &harness.admin_token)).await.unwrap();
    assert_eq!(collect().await, 0);
    let retry = harness.lease_job(&bearer).await;
    assert_eq!(retry.job.unwrap().id, job);
    assert_ne!(retry.lease_id, lease);
    harness.complete_job(&bearer, job, retry.lease_id, false).await;
    assert_eq!(collect().await, 0);
    assert!(store.nar_exists(&original).unwrap());

    let (job, lease) = harness.running_push(project.id, &bearer, "main").await;
    let next = "/nix/store/00000000000000000000000000000002-next";
    let newer = harness.stage_path(&bearer, job, lease, next, &[]).await;
    harness.finish_job(&bearer, job, lease, true).await;
    assert_eq!(collect().await, 1);
    assert!(!store.nar_exists(&original).unwrap());
    assert!(store.nar_exists(&newer).unwrap());

    let changed = client
        .execute("UPDATE projects SET default_branch = 'trunk' WHERE id = $1", &[&project.id])
        .await
        .unwrap();
    assert_eq!(changed, 1);
    assert_eq!(collect().await, 1);
    assert!(!store.nar_exists(&newer).unwrap());
    drop(closer);
}

#[tokio::test]
async fn cache_retention_excludes_failed_uploads_from_the_byte_budget() {
    let mut harness =
        CacheGrpcHarness::start("cache-quota", true, features::nix_cache::RunUploadLimiter::new())
            .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let store = garimpo::cache::store::LocalNarStore::new(harness.cache_dir.clone().unwrap());
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    client
        .execute(
            "UPDATE projects SET cache_push_branches = ARRAY['release'] WHERE id = $1",
            &[&project.id],
        )
        .await
        .unwrap();
    let (job, lease) = harness.running_push(project.id, &bearer, "release").await;
    let first = "/nix/store/00000000000000000000000000000001-release";
    let published = harness.stage_path(&bearer, job, lease, first, &[]).await;
    harness.finish_job(&bearer, job, lease, true).await;
    let size = std::fs::metadata(store.nar_path(&published)).unwrap().len();
    let (job, lease) = harness.running_push(project.id, &bearer, "main").await;
    let second = "/nix/store/00000000000000000000000000000002-failed";
    let failed = harness.stage_path(&bearer, job, lease, second, &[]).await;
    harness.finish_job(&bearer, job, lease, false).await;
    let removed = garimpo::cache::retention::collect(
        &pool,
        &store,
        retention_policy(14, i64::try_from(size).unwrap(), 0),
    )
    .await
    .unwrap();
    assert_eq!(removed, 1);
    assert!(store.nar_exists(&published).unwrap());
    assert!(!store.nar_exists(&failed).unwrap());
    drop(closer);
}

#[tokio::test]
async fn cache_retention_stops_advertising_paths_that_lost_a_dependency() {
    let mut harness = CacheGrpcHarness::start(
        "cache-dependencies",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let store = garimpo::cache::store::LocalNarStore::new(harness.cache_dir.clone().unwrap());
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    client
        .execute(
            "UPDATE projects SET cache_push_branches = ARRAY['release'] WHERE id = $1",
            &[&project.id],
        )
        .await
        .unwrap();
    let (job, lease) = harness.running_push(project.id, &bearer, "release").await;
    let leaf = "/nix/store/00000000000000000000000000000001-leaf";
    let root = "/nix/store/00000000000000000000000000000002-root";
    let outer = "/nix/store/00000000000000000000000000000003-outer";
    let leaf_hash = harness.stage_path(&bearer, job, lease, leaf, &[]).await;
    let root_hash = harness.stage_path(&bearer, job, lease, root, &[root, leaf]).await;
    let outer_hash = harness.stage_path(&bearer, job, lease, outer, &[root]).await;
    harness.finish_job(&bearer, job, lease, true).await;
    assert_eq!(
        client
            .execute(
                "UPDATE nix_cache_access a SET accessed_at = now() - interval '15 days'
         FROM nix_cache_narinfos i WHERE i.nar_id = a.nar_id AND i.store_path::text = $1",
                &[&leaf],
            )
            .await
            .unwrap(),
        1
    );
    let removed =
        garimpo::cache::retention::collect(&pool, &store, retention_policy(14, i64::MAX, 0))
            .await
            .unwrap();
    assert_eq!(removed, 3);
    for hash in [leaf_hash, root_hash, outer_hash] {
        assert!(!store.nar_exists(&hash).unwrap());
    }
    let count: i64 =
        client.query_one("SELECT count(*) FROM nix_cache_narinfos", &[]).await.unwrap().get(0);
    assert_eq!(count, 0);
    drop(closer);
}

fn upstream_key() -> (ed25519_dalek::SigningKey, database::types::nix_cache::NixUpstreamKeys) {
    let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
    let public = features::nix_cache::format_public_key(
        &"upstream-1".parse().unwrap(),
        &database::types::nix_cache::Ed25519PublicKey::from_bytes(key.verifying_key().to_bytes()),
    );
    (key, database::types::nix_cache::NixUpstreamKeys::parse([public]).unwrap())
}

fn upstream_signature(key: &ed25519_dalek::SigningKey, path: &str, references: &[&str]) -> String {
    path_signature("upstream-1", key, path, references)
}

fn path_signature(
    name: &str,
    key: &ed25519_dalek::SigningKey,
    path: &str,
    references: &[&str],
) -> String {
    let references = references
        .iter()
        .map(|reference| reference.strip_prefix("/nix/store/").unwrap().to_owned())
        .collect::<Vec<_>>();
    let fingerprint = features::nix_cache::narinfo_fingerprint(
        &path.parse().unwrap(),
        &sha256(path.as_bytes()),
        database::types::PositiveBigint::try_from(i64::try_from(path.len()).unwrap()).unwrap(),
        &database::types::nix_cache::NixReferences::parse_and_sort(references).unwrap(),
    );
    features::nix_cache::sign_fingerprint(&name.parse().unwrap(), key, &fingerprint)
}

#[tokio::test]
async fn cache_retention_drops_upstream_paths_without_dropping_their_dependents() {
    let mut harness = CacheGrpcHarness::start(
        "cache-upstream",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let store = garimpo::cache::store::LocalNarStore::new(harness.cache_dir.clone().unwrap());
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    let main = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let (key, keys) = upstream_key();

    let glibc = "/nix/store/00000000000000000000000000000001-glibc";
    let forged = "/nix/store/00000000000000000000000000000002-forged";
    let app = "/nix/store/00000000000000000000000000000003-app";
    let tool = "/nix/store/00000000000000000000000000000004-tool";
    let (job, lease) = harness.running_push(project.id, &bearer, "main").await;
    let signature = upstream_signature(&key, glibc, &[]);
    let glibc_hash =
        harness.stage_signed_path(&bearer, job, lease, glibc, &[], vec![signature.clone()]).await;
    let forged_hash =
        harness.stage_signed_path(&bearer, job, lease, forged, &[], vec![signature]).await;
    let app_hash = harness.stage_path(&bearer, job, lease, app, &[glibc]).await;
    let tool_hash = harness.stage_path(&bearer, job, lease, tool, &[forged]).await;
    harness.finish_job(&bearer, job, lease, true).await;

    client
        .execute("ALTER TABLE nix_cache_nars DISABLE TRIGGER nix_cache_nars_immutable", &[])
        .await
        .unwrap();
    client
        .execute("UPDATE nix_cache_nars SET created_at = now() - interval '15 days'", &[])
        .await
        .unwrap();
    let policy = retention_policy(14, i64::MAX, 0);
    assert_eq!(garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap(), 0);

    assert_eq!(
        database::within(
            database::Budget::of(1),
            features::nix_cache::set_upstream_keys(&pool, &main, keys.clone())
        )
        .await
        .unwrap(),
        features::nix_cache::UpstreamKeysOutcome::Found(keys)
    );
    assert_eq!(garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap(), 1);
    assert!(!store.nar_exists(&glibc_hash).unwrap());
    for hash in [forged_hash, app_hash, tool_hash] {
        assert!(store.nar_exists(&hash).unwrap());
    }

    client.execute("DELETE FROM nix_cache_pins", &[]).await.unwrap();
    client
        .execute(
            "UPDATE nix_cache_access a SET accessed_at = now() - interval '15 days'
               FROM nix_cache_narinfos i WHERE i.nar_id = a.nar_id AND i.store_path::text = $1",
            &[&forged],
        )
        .await
        .unwrap();
    assert_eq!(garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap(), 2);
    let left: Vec<String> = client
        .query("SELECT store_path::text FROM nix_cache_narinfos", &[])
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect();
    assert_eq!(left, [app]);
    drop(closer);
}

async fn publish_signed_paths(
    pool: &database::Pool,
    client: &tokio_postgres::Client,
    key: &ed25519_dalek::SigningKey,
    keys: &database::types::nix_cache::NixUpstreamKeys,
    forged: usize,
    signed: usize,
) -> database::types::nix_cache::NixCacheName {
    let main = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    database::within(database::Budget::of(2), async {
        features::nix_cache::ensure_cache(pool, &seal::testing::cipher(), &main).await.unwrap();
        let outcome = features::nix_cache::set_upstream_keys(pool, &main, keys.clone()).await;
        assert_eq!(outcome.unwrap(), features::nix_cache::UpstreamKeysOutcome::Found(keys.clone()));
    })
    .await;
    let nar = sha256(b"nar");
    let no_references = database::types::nix_cache::NixReferences::parse_and_sort(vec![]).unwrap();
    let (mut paths, mut signatures) = (Vec::new(), Vec::new());
    for index in 0..forged + signed {
        let path = format!("/nix/store/{index:032}-path");
        let size = if index < forged { 4 } else { 3 };
        let fingerprint = features::nix_cache::narinfo_fingerprint(
            &path.parse().unwrap(),
            &nar,
            database::types::PositiveBigint::try_from(size).unwrap(),
            &no_references,
        );
        signatures.push(features::nix_cache::sign_fingerprint(
            &"upstream-1".parse().unwrap(),
            key,
            &fingerprint,
        ));
        paths.push(path);
    }
    client
        .execute(
            "WITH nar AS (
               INSERT INTO nix_cache_nars (
                 nar_sha256, nar_size, file_sha256, file_size, compression, created_at
               ) VALUES (
                 pg_catalog.sha256('nar'), 3, pg_catalog.sha256('file'), 4, 'zstd', now()
               ) RETURNING id
             )
             INSERT INTO nix_cache_narinfos (
               cache_id, nar_id, store_hash, store_path, references_basenames, signatures,
               created_at
             )
             SELECT c.id, nar.id, substring(path FROM 12 FOR 32), path, '{}', ARRAY[signature],
                    now()
               FROM nar, nix_caches c, unnest($1::text[], $2::text[]) AS p (path, signature)
              ORDER BY path",
            &[&paths, &signatures],
        )
        .await
        .unwrap();
    main
}

#[tokio::test]
async fn cache_retention_checks_upstream_signatures_beyond_the_first_page() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let dir = temp_cache_dir("upstream-pages");
    let store = garimpo::cache::store::LocalNarStore::new(dir.clone());
    store.ensure_ready().unwrap();
    let (key, keys) = upstream_key();
    let page = usize::from(database::queries::nix_cache::UPSTREAM_PAGE.get());
    publish_signed_paths(&pool, &client, &key, &keys, page, page + 1).await;

    let policy = retention_policy(14, i64::MAX, 0);
    assert_eq!(garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap(), 0);
    let marked: Vec<String> = client
        .query(
            "SELECT i.store_path::text FROM nix_cache_upstream_paths up
               JOIN nix_cache_narinfos i ON i.id = up.narinfo_id ORDER BY 1",
            &[],
        )
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect();
    let expected: Vec<String> =
        (page..=2 * page).map(|index| format!("/nix/store/{index:032}-path")).collect();
    assert_eq!(marked, expected);
    drop(closer);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn cache_marks_skip_paths_whose_keys_changed_or_that_left_after_the_check() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let (key, keys) = upstream_key();
    let main = publish_signed_paths(&pool, &client, &key, &keys, 0, 2).await;
    let checked = database::within(
        database::Budget::of(1),
        pool.read(async |connection| {
            database::queries::nix_cache::unmarked_signed_narinfos(connection, None).await
        }),
    )
    .await
    .unwrap()
    .into_rows();
    assert_eq!(checked.len(), 2);
    let mark = async || {
        database::within(
            database::Budget::of(1),
            pool.write(async |connection| {
                database::queries::nix_cache::mark_upstream(connection, &checked).await
            }),
        )
        .await
        .unwrap()
    };
    let nixos = database::types::nix_cache::NixUpstreamKeys::nixos();
    for (current, marked) in [(nixos, 0), (keys, 1)] {
        let replaced = database::within(
            database::Budget::of(1),
            features::nix_cache::set_upstream_keys(&pool, &main, current.clone()),
        )
        .await
        .unwrap();
        assert_eq!(replaced, features::nix_cache::UpstreamKeysOutcome::Found(current));
        assert_eq!(mark().await, marked);
        client
            .execute("DELETE FROM nix_cache_narinfos WHERE id = $1", &[&*checked[0].narinfo.id])
            .await
            .unwrap();
    }
    assert_eq!(mark().await, 0);
    drop(closer);
}

#[tokio::test]
async fn cache_leases_carry_upstream_keys_and_changing_them_forgets_the_marks() {
    let mut harness = CacheGrpcHarness::start(
        "cache-upstream-keys",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    let main = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let (key, keys) = upstream_key();
    let empty = database::types::nix_cache::NixUpstreamKeys::empty();
    assert_eq!(
        database::within(
            database::Budget::of(1),
            features::nix_cache::set_upstream_keys(&pool, &main, keys.clone())
        )
        .await
        .unwrap(),
        features::nix_cache::UpstreamKeysOutcome::NotFound
    );

    let push = || {
        crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
            base_sha: None,
        })
    };
    harness.trigger_single_job(project.id, push(), "refs/heads/main", "lorenzolfm").await;
    let lease = harness.lease_job(&bearer).await;
    assert_eq!(
        lease.cache_upstream_public_keys,
        ["cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY="]
    );
    let job = lease.job.unwrap().id;
    harness.start_job(&bearer, job, lease.lease_id).await;
    let path = "/nix/store/00000000000000000000000000000001-glibc";
    let signature = upstream_signature(&key, path, &[]);
    harness.stage_signed_path(&bearer, job, lease.lease_id, path, &[], vec![signature]).await;
    harness.finish_job(&bearer, job, lease.lease_id, true).await;

    for (keys, marked) in [(keys, 1), (empty, 0)] {
        let texts: Vec<_> = keys.as_slice().iter().map(ToString::to_string).collect();
        assert_eq!(
            database::within(
                database::Budget::of(1),
                features::nix_cache::set_upstream_keys(&pool, &main, keys.clone())
            )
            .await
            .unwrap(),
            features::nix_cache::UpstreamKeysOutcome::Found(keys)
        );
        let page = database::within(
            database::Budget::of(2),
            features::nix_cache::mark_upstream_page(&pool, None),
        )
        .await
        .unwrap();
        assert_eq!(page, features::nix_cache::UpstreamPage { marked, next: None });
        let rows: i64 = client
            .query_one("SELECT count(*) FROM nix_cache_upstream_paths", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(rows, i64::try_from(marked).unwrap());
        harness.trigger_single_job(project.id, push(), "refs/heads/main", "lorenzolfm").await;
        let lease = harness.lease_job(&bearer).await;
        assert_eq!(lease.cache_upstream_public_keys, texts);
        let job = lease.job.unwrap().id;
        harness.start_job(&bearer, job, lease.lease_id).await;
        harness.finish_job(&bearer, job, lease.lease_id, true).await;
    }
    drop(closer);
}

#[tokio::test]
async fn cache_branch_policy_is_checked_in_storage_and_at_publication() {
    let mut harness =
        CacheGrpcHarness::start("cache-policy", true, features::nix_cache::RunUploadLimiter::new())
            .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let change = "UPDATE projects SET cache_push_branches = $1 WHERE id = $2";
    for invalid in ["", "*", "a/.hidden", "topic+v1", "v.lock", &"x".repeat(245)] {
        let error =
            harness.client.execute(change, &[&vec![invalid], &project.id]).await.unwrap_err();
        assert_eq!(error.code(), Some(&tokio_postgres::error::SqlState::CHECK_VIOLATION));
    }
    let branches = vec!["release/v1".to_owned(), "x".repeat(244)];
    assert_eq!(harness.client.execute(change, &[&branches, &project.id]).await.unwrap(), 1);
    let (job, lease) = harness.running_push(project.id, &bearer, "release/v1").await;
    let path = "/nix/store/00000000000000000000000000000001-output";
    harness.stage_path(&bearer, job, lease, path, &[]).await;
    let empty = Vec::<String>::new();
    assert_eq!(harness.client.execute(change, &[&empty, &project.id]).await.unwrap(), 1);
    harness.finish_job(&bearer, job, lease, true).await;
    let count: i64 = harness
        .client
        .query_one(
            "SELECT (SELECT count(*) FROM nix_cache_narinfos)
              + (SELECT count(*) FROM nix_cache_job_paths)
              + (SELECT count(*) FROM nix_cache_uploads)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 0);
}

#[tokio::test]
async fn cache_retention_keeps_the_target_after_the_first_batch_crosses_the_maximum() {
    let database = database::testing::test_database().await;
    let (pool, _closer, client) = pool_of(&database).await;
    let dir = temp_cache_dir("retention-batches");
    let store = garimpo::cache::store::LocalNarStore::new(dir.clone());
    store.ensure_ready().unwrap();
    let name = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &seal::testing::cipher(), &name),
    )
    .await
    .unwrap();
    let batch = database::queries::nix_cache::PRUNE_BATCH;
    let inserted = client
        .execute(
            "WITH nars AS (
               INSERT INTO nix_cache_nars
                 (nar_sha256, nar_size, file_sha256, file_size, compression, created_at)
               SELECT digest, 1, digest, 1, 'zstd', now()
                 FROM (SELECT decode(lpad(to_hex(n), 64, '0'), 'hex') AS digest
                         FROM generate_series(1, $1::int) n) hashes
               RETURNING id
             )
             INSERT INTO nix_cache_narinfos
               (cache_id, nar_id, store_hash, store_path, references_basenames,
                signatures, created_at)
             SELECT $2, id, lpad(id::text, 32, '0'),
                    '/nix/store/' || lpad(id::text, 32, '0') || '-output', '{}', '{}', now()
               FROM nars",
            &[&(i32::from(batch) + 2), &*cache.id],
        )
        .await
        .unwrap();
    assert_eq!(inserted, u64::from(batch) + 2);
    let policy = retention_policy(14, i64::from(batch) + 1, 1);
    let removed = garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap();
    assert_eq!(removed, usize::from(batch) + 1);
    let bytes = database::within(
        database::Budget::of(1),
        pool.read(async |connection| database::queries::nix_cache::cache_bytes(connection).await),
    )
    .await
    .unwrap();
    assert_eq!(bytes, 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn cache_retention_evicts_to_target_by_last_get_and_defers_unlink_until_body_drops() {
    let mut harness =
        CacheGrpcHarness::start("cache-lru", true, features::nix_cache::RunUploadLimiter::new())
            .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let store = garimpo::cache::store::LocalNarStore::new(harness.cache_dir.clone().unwrap());
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    client
        .execute(
            "UPDATE projects SET cache_push_branches = ARRAY['release'] WHERE id = $1",
            &[&project.id],
        )
        .await
        .unwrap();
    let (job, lease) = harness.running_push(project.id, &bearer, "release").await;
    let mut hashes = Vec::new();
    let mut bytes = 0_i64;
    for index in 1..=3 {
        let path = format!("/nix/store/{index:032}-output");
        let hash = harness.stage_path(&bearer, job, lease, &path, &[]).await;
        bytes += i64::try_from(std::fs::metadata(store.nar_path(&hash)).unwrap().len()).unwrap();
        hashes.push(hash);
    }
    harness.finish_job(&bearer, job, lease, true).await;
    client
        .execute("UPDATE nix_cache_access SET accessed_at = now() - interval '1 day'", &[])
        .await
        .unwrap();
    let encoded = database::types::nix_cache::encode_nixbase32_sha256(&hashes[0]);
    let path = format!("/cache/main/nar/{encoded}.nar.zst");
    let request = axum::http::Request::get(&path).body(axum::body::Body::empty()).unwrap();
    let router = harness.cache_router.as_ref().unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let target = response.headers()[axum::http::header::CONTENT_LENGTH]
        .to_str()
        .unwrap()
        .parse::<i64>()
        .unwrap();
    let collect = async |high, low| {
        garimpo::cache::retention::collect(&pool, &store, retention_policy(14, high, low))
            .await
            .unwrap()
    };
    assert_eq!(collect(bytes, target).await, 0);
    assert_eq!(collect(bytes - 1, target).await, 2);
    assert!(store.nar_exists(&hashes[0]).unwrap());
    assert!(!store.nar_exists(&hashes[1]).unwrap());
    assert!(!store.nar_exists(&hashes[2]).unwrap());

    assert_eq!(collect(1, 0).await, 1);
    assert!(store.nar_exists(&hashes[0]).unwrap());
    let (status, _, _) = get_path(router, axum::http::Method::GET, &path).await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    let mut body = response.into_body();
    let data = http_body_util::BodyExt::collect(&mut body).await.unwrap().to_bytes();
    assert_eq!(sha256(&zstd::decode_all(&data[..]).unwrap()), hashes[0]);
    assert_eq!(collect(1, 0).await, 0);
    assert!(store.nar_exists(&hashes[0]).unwrap());
    drop(body);
    assert_eq!(collect(1, 0).await, 0);
    assert!(!store.nar_exists(&hashes[0]).unwrap());
    drop(closer);
}

#[tokio::test]
async fn cache_cleanup_unlinks_orphan_links_without_opening_their_targets() {
    let database = database::testing::test_database().await;
    let (pool, _closer, _client) = pool_of(&database).await;
    let dir = temp_cache_dir("orphan-links");
    let store = garimpo::cache::store::LocalNarStore::new(dir.clone());
    let path = store.nar_path(&sha256(b"orphan"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(dir.join("missing"), &path).unwrap();
    let policy = retention_policy(1, 1, 0);
    assert_eq!(garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap(), 0);
    assert_eq!(path.symlink_metadata().unwrap_err().kind(), std::io::ErrorKind::NotFound);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn cache_bootstrap_rejects_invalid_or_conflicting_keys_without_replacing_a_cache() {
    let database = database::testing::test_database().await;
    let (pool, _closer, _client) = pool_of(&database).await;
    let cipher = seal::testing::cipher();
    let dir = temp_cache_dir("bootstrap");
    let error = garimpo::cache::bootstrap(&pool, &cipher, &dir).await.unwrap_err();
    assert!(error.to_string().contains("regular key file"));
    let path = dir.join("key");
    let secret = concat!(
        "main:rt3ZzTYR67EyqkBvIwkVJvFWCGOUUHbd+G41uJNFbB+",
        "OxjGuOll0Kax8sVOtsqOub8IFQM+qOfTTthelpEpGGA==",
    );
    for invalid in
        ["main:bogus", &secret[..80], &secret.replace("GGA==", "GGE=="), &"a".repeat(257)]
    {
        std::fs::write(&path, invalid).unwrap();
        let error = garimpo::cache::bootstrap(&pool, &cipher, &path).await.unwrap_err();
        assert!(!error.to_string().contains(invalid));
    }
    std::fs::write(&path, secret).unwrap();
    garimpo::cache::bootstrap(&pool, &cipher, &path).await.unwrap();
    garimpo::cache::bootstrap(&pool, &cipher, &path).await.unwrap();
    let other = database::types::nix_cache::NixCacheName::parse("other").unwrap();
    let original = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &cipher, &other),
    )
    .await
    .unwrap();
    std::fs::write(&path, secret.replace("main:", "other:")).unwrap();
    let error = garimpo::cache::bootstrap(&pool, &cipher, &path).await.unwrap_err();
    assert!(error.to_string().contains("differs from stored public key"));
    let unchanged = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &cipher, &other),
    )
    .await
    .unwrap();
    assert_eq!(original, unchanged);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn a_step_with_secrets_waits_for_a_deploy_worker_that_gets_no_cache() {
    let mut harness =
        CacheGrpcHarness::start("grpc-deploy", true, features::nix_cache::RunUploadLimiter::new())
            .await;
    let ordinary = harness.pair_worker("ordinary").await;
    let project = harness.upsert_project("deployed-app", 5101, Some("main")).await;
    for (name, value) in [("DEPLOY_TOKEN", "fake-token"), ("UNDECLARED_TOKEN", "stays-here")] {
        harness
            .control
            .upsert_project_secret(bearer_request(
                crate::proto::UpsertProjectSecretRequest {
                    project_id: project.id,
                    name: name.to_owned(),
                    branch_pattern: "refs/heads/main".to_owned(),
                    plaintext_value: value.as_bytes().to_vec(),
                },
                &harness.admin_token,
            ))
            .await
            .unwrap();
    }
    let (pool, closer, _client) = pool_of(&harness.test_database).await;
    let machine = register(&pool, "desktop", &machine_key("desktop-1", 11).1).await;
    assert_eq!(machine, features::nix_cache_machines::RegisterOutcome::Registered);
    drop(closer);
    let triggered = harness
        .trigger_step(
            project.id,
            crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
                base_sha: None,
            }),
            "refs/heads/main",
            "lorenzolfm",
            r#"{"ci_toml_step":"check","secrets":["DEPLOY_TOKEN"]}"#,
            2,
        )
        .await;
    let run_id = triggered.run.unwrap().id;
    let job_id = triggered.jobs[0].id;
    let lease = |bearer: &str| {
        bearer_request(crate::proto::LeaseJobRequest { lease_ttl: None, lane: None }, bearer)
    };
    let skipped = harness.worker.lease_job(lease(&ordinary)).await.unwrap().into_inner();
    assert!(skipped.assignment.is_none());
    let request = bearer_request(crate::proto::GetRunRequest { run_id }, &harness.admin_token);
    let waiting = harness.control.get_run(request).await.unwrap().into_inner();
    assert_eq!(waiting.job_ids_waiting_for_deploy_worker, [job_id]);
    let mut watch = harness
        .control
        .watch_run(bearer_request(crate::proto::WatchRunRequest { run_id }, &harness.admin_token))
        .await
        .unwrap()
        .into_inner();
    let watched = watch.message().await.unwrap().unwrap();
    assert_eq!(watched.job_ids_waiting_for_deploy_worker, [job_id]);

    let deployer = harness.pair_labelled_worker("deployer", &["nix", "deploy"]).await;
    let flip_tag = "UPDATE project_secrets SET ciphertext = set_byte(
        ciphertext, length(ciphertext) - 1, get_byte(ciphertext, length(ciphertext) - 1) # 1
    ) WHERE name = 'DEPLOY_TOKEN'";
    assert_eq!(harness.client.execute(flip_tag, &[]).await.unwrap(), 1);
    let Err(corrupt) = harness.worker.lease_job(lease(&deployer)).await else {
        panic!("a corrupt secret must prevent assignment");
    };
    assert_eq!(corrupt.code(), tonic::Code::Internal);
    assert_eq!(harness.client.execute(flip_tag, &[]).await.unwrap(), 1);

    let assignment = harness.lease_job(&deployer).await;
    assert_eq!(assignment.job.unwrap().id, job_id);
    assert_eq!(assignment.secrets.len(), 1);
    assert_eq!(assignment.secrets[0].name, "DEPLOY_TOKEN");
    assert_eq!(assignment.secrets[0].value, b"fake-token");
    assert_eq!(assignment.cache_substituter, None);
    assert_eq!(assignment.cache_push_name, None);
    assert_eq!(assignment.cache_upstream_public_keys, Vec::<String>::new());
    assert_eq!(assignment.cache_machines, Vec::new());
    harness.start_job(&deployer, job_id, assignment.lease_id).await;
    let refused = harness
        .worker
        .query_missing_paths(bearer_request(
            crate::proto::QueryMissingPathsRequest {
                lease_id: assignment.lease_id,
                cache: "main".to_owned(),
                store_paths: vec!["/nix/store/a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-pkg".to_owned()],
                job_id,
            },
            &deployer,
        ))
        .await
        .unwrap_err();
    assert_eq!(refused.code(), tonic::Code::PermissionDenied);
}

#[tokio::test]
async fn a_deploy_worker_learns_what_to_prepare_and_never_its_secrets() {
    let mut harness = CacheGrpcHarness::start(
        "grpc-prepare",
        false,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let ordinary = harness.pair_worker("ordinary").await;
    let deployer = harness.pair_labelled_worker("deployer", &["nix", "deploy"]).await;
    let project = harness.upsert_project("prepared-app", 5104, None).await;
    harness
        .control
        .upsert_project_secret(crate::proto::UpsertProjectSecretRequest {
            project_id: project.id,
            name: "DEPLOY_TOKEN".to_owned(),
            branch_pattern: "refs/heads/main".to_owned(),
            plaintext_value: b"fake-token".to_vec(),
        })
        .await
        .unwrap();
    let lease = |bearer: &str| {
        bearer_request(crate::proto::LeaseJobRequest { lease_ttl: None, lane: None }, bearer)
    };
    let get = |bearer: &str, job_id: i64| {
        bearer_request(crate::proto::GetPrepareRequest { job_id }, bearer)
    };
    let waiting = |answer: crate::proto::LeaseJobResponse| {
        assert!(answer.assignment.is_none());
        answer.prepares.map(|prepares| prepares.job_ids)
    };
    let idle = harness.worker.lease_job(lease(&deployer)).await.unwrap().into_inner();
    assert_eq!(waiting(idle), Some(Vec::new()));
    let idle = harness.worker.lease_job(lease(&ordinary)).await.unwrap().into_inner();
    assert_eq!(waiting(idle), None);

    let step = |name: &str, depends_on: &[&str], spec_json: &str| crate::proto::NewJobInput {
        name: name.to_owned(),
        kind: Some(crate::proto::JobKindInput {
            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
        }),
        depends_on: depends_on.iter().map(|&need| need.to_owned()).collect(),
        required_arch: Some(crate::proto::WorkerArchInput {
            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
        }),
        required_labels: vec!["nix".to_owned()],
        spec_json: spec_json.to_owned(),
        max_attempts: Some(1),
        reuse_key: None,
    };
    let triggered = harness
        .control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Push(
                crate::proto::PushTriggerInput { base_sha: None },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "a".repeat(40),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![
                step("build", &[], r#"{"ci_toml_step":"build"}"#),
                step(
                    "deploy",
                    &["build"],
                    r#"{"ci_toml_step":"deploy","secrets":["DEPLOY_TOKEN"],"prepare":true}"#,
                ),
            ],
        })
        .await
        .unwrap()
        .into_inner();
    let id_of = |name: &str| triggered.jobs.iter().find(|job| job.name == name).unwrap().id;
    let (build, deploy) = (id_of("build"), id_of("deploy"));

    let answer = harness.worker.lease_job(lease(&deployer)).await.unwrap().into_inner();
    assert_eq!(waiting(answer), Some(vec![deploy]));
    let prepare = harness.worker.get_prepare(get(&deployer, deploy)).await.unwrap().into_inner();
    let sent = prost::Message::encode_to_vec(&prepare);
    assert!(!sent.windows(b"fake-token".len()).any(|part| part == b"fake-token"));
    assert_eq!(prepare.clone_token, None);
    assert_eq!(prepare.project.unwrap().id, project.id);
    assert_eq!(prepare.run.unwrap().id, triggered.run.unwrap().id);
    let job = prepare.job.unwrap();
    assert_eq!((job.id, job.state()), (deploy, crate::proto::JobState::Queued));

    for (bearer, job_id, code) in [
        (&deployer, build, tonic::Code::NotFound),
        (&deployer, deploy + 1000, tonic::Code::NotFound),
        (&deployer, 0, tonic::Code::InvalidArgument),
        (&ordinary, deploy, tonic::Code::NotFound),
        (&"not-a-worker".to_owned(), deploy, tonic::Code::Unauthenticated),
    ] {
        let refused = harness.worker.get_prepare(get(bearer, job_id)).await.err().unwrap();
        assert_eq!(refused.code(), code, "job {job_id}: {refused}");
    }

    let workers = harness.control.list_workers(bearer_request(
        crate::proto::ListWorkersRequest::default(),
        &harness.admin_token,
    ));
    let workers = workers.await.unwrap().into_inner().workers;
    let deployer_id = workers.iter().find(|worker| worker.name == "deployer").unwrap().id;
    for (paused, expected) in [(true, vec![]), (false, vec![deploy])] {
        let update = crate::proto::UpdateWorkerRequest {
            worker_id: deployer_id,
            paused: Some(paused),
            ..crate::proto::UpdateWorkerRequest::default()
        };
        harness.control.update_worker(bearer_request(update, &harness.admin_token)).await.unwrap();
        let answer = harness.worker.lease_job(lease(&deployer)).await.unwrap().into_inner();
        assert_eq!(waiting(answer), Some(expected), "paused: {paused}");
    }

    let leased = harness.lease_job(&ordinary).await;
    assert_eq!(leased.job.unwrap().id, build);
    harness.complete_job(&ordinary, build, leased.lease_id, false).await;
    let answer = harness.worker.lease_job(lease(&deployer)).await.unwrap().into_inner();
    assert_eq!(waiting(answer), Some(Vec::new()));
    let refused = harness.worker.get_prepare(get(&deployer, deploy)).await.err().unwrap();
    assert_eq!(refused.code(), tonic::Code::NotFound);
}

async fn flake_input(
    worker: &mut WorkerClient,
    bearer: &str,
    job_id: i64,
    lease_id: i64,
    store_path: &str,
) -> Result<(crate::proto::FlakeInputNar, Vec<u8>), tonic::Code> {
    let request =
        crate::proto::GetFlakeInputRequest { job_id, lease_id, store_path: store_path.to_owned() };
    let mut stream = worker
        .get_flake_input(bearer_request(request, bearer))
        .await
        .map_err(|status| status.code())?
        .into_inner();
    let first = stream.message().await.unwrap().unwrap().payload;
    let Some(crate::proto::get_flake_input_response::Payload::Nar(nar)) = first else {
        panic!("the stream must start with the sizes, got {first:?}");
    };
    let mut bytes = Vec::new();
    while let Some(frame) = stream.message().await.unwrap() {
        let Some(crate::proto::get_flake_input_response::Payload::Chunk(chunk)) = frame.payload
        else {
            panic!("expected a chunk");
        };
        bytes.extend(chunk);
    }
    Ok((nar, bytes))
}

#[tokio::test]
async fn a_deploy_gets_content_addressed_flake_inputs_and_nothing_else_from_the_cache() {
    const INPUT: &str = "/nix/store/a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-source";
    const BUILD: &str = "/nix/store/b0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-build";
    const REFERRER: &str = "/nix/store/c0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-source";
    let limiter = features::nix_cache::RunUploadLimiter::new();
    let mut harness = CacheGrpcHarness::start("grpc-flake-inputs", true, limiter).await;
    let ordinary = harness.pair_worker("ordinary").await;
    let project = harness.upsert_project("deployed-app", 5102, Some("main")).await;
    harness
        .control
        .upsert_project_secret(bearer_request(
            crate::proto::UpsertProjectSecretRequest {
                project_id: project.id,
                name: "DEPLOY_TOKEN".to_owned(),
                branch_pattern: "refs/heads/main".to_owned(),
                plaintext_value: b"fake-token".to_vec(),
            },
            &harness.admin_token,
        ))
        .await
        .unwrap();

    let (ci_job, ci_lease) = harness.running_push(project.id, &ordinary, "main").await;
    let raw = b"the source of a flake input".to_vec();
    let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
    let hash = database::types::nix_cache::encode_nixbase32_sha256(&sha256(&raw));
    let ca = format!("fixed:r:sha256:{hash}");
    let input = INPUT.strip_prefix("/nix/store/").unwrap().to_owned();
    for (path, ca, references) in [
        (INPUT, Some(ca.clone()), Vec::new()),
        (BUILD, None, Vec::new()),
        (REFERRER, Some(ca), vec![input]),
    ] {
        let meta = upload_metadata("main", ci_job, ci_lease, path, &raw, &compressed, references);
        let meta = crate::proto::UploadNarMetadata { ca, ..meta };
        let messages = upload_stream_messages(meta, &compressed, 64);
        let uploads = bearer_request(tokio_stream::iter(messages), &ordinary);
        harness.worker.upload_nar(uploads).await.unwrap();
    }
    assert_eq!(
        flake_input(&mut harness.worker, &ordinary, ci_job, ci_lease, INPUT).await,
        Err(tonic::Code::PermissionDenied)
    );
    harness.finish_job(&ordinary, ci_job, ci_lease, true).await;

    let deployer = harness.pair_labelled_worker("deployer", &["nix", "deploy"]).await;
    let push = crate::proto::PushTriggerInput { base_sha: None };
    harness
        .trigger_step(
            project.id,
            crate::proto::trigger_run_request::Trigger::Push(push),
            "refs/heads/main",
            "lorenzolfm",
            r#"{"ci_toml_step":"check","secrets":["DEPLOY_TOKEN"]}"#,
            1,
        )
        .await;
    let assignment = harness.lease_job(&deployer).await;
    let (job_id, lease_id) = (assignment.job.unwrap().id, assignment.lease_id);
    assert_eq!(
        flake_input(&mut harness.worker, &deployer, job_id, lease_id, INPUT).await,
        Err(tonic::Code::FailedPrecondition)
    );
    harness.start_job(&deployer, job_id, lease_id).await;

    let (nar, bytes) =
        flake_input(&mut harness.worker, &deployer, job_id, lease_id, INPUT).await.unwrap();
    assert_eq!(bytes, compressed);
    assert_eq!(nar.nar_size, u64::try_from(raw.len()).unwrap());
    assert_eq!(nar.file_size, u64::try_from(compressed.len()).unwrap());
    for (bearer, lease_id, path, expected) in [
        (&deployer, lease_id, BUILD, tonic::Code::NotFound),
        (&deployer, lease_id, REFERRER, tonic::Code::NotFound),
        (
            &deployer,
            lease_id,
            "/nix/store/a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-other",
            tonic::Code::NotFound,
        ),
        (&deployer, lease_id + 1, INPUT, tonic::Code::FailedPrecondition),
        (&ordinary, lease_id, INPUT, tonic::Code::FailedPrecondition),
        (&deployer, lease_id, "/etc/passwd", tonic::Code::InvalidArgument),
    ] {
        let got = flake_input(&mut harness.worker, bearer, job_id, lease_id, path).await;
        assert_eq!(got, Err(expected), "{path}");
    }
}

#[tokio::test]
async fn check_runs_learn_when_a_step_waits_for_a_deploy_worker_or_gets_no_secrets() {
    let mut harness =
        CacheGrpcHarness::start("grpc-waits", false, features::nix_cache::RunUploadLimiter::new())
            .await;
    let ordinary = harness.pair_worker("ordinary").await;
    let project = harness.upsert_project("waiting-app", 5102, None).await;
    harness
        .control
        .upsert_project_secret(bearer_request(
            crate::proto::UpsertProjectSecretRequest {
                project_id: project.id,
                name: "DEPLOY_TOKEN".to_owned(),
                branch_pattern: "refs/heads/main".to_owned(),
                plaintext_value: b"fake-token".to_vec(),
            },
            &harness.admin_token,
        ))
        .await
        .unwrap();
    let step = |name: &str, needs: &[&str], spec_json: &str| crate::proto::NewJobInput {
        name: name.to_owned(),
        kind: Some(crate::proto::JobKindInput {
            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
        }),
        depends_on: needs.iter().map(|&need| need.to_owned()).collect(),
        required_arch: Some(crate::proto::WorkerArchInput {
            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
        }),
        required_labels: vec!["nix".to_owned()],
        spec_json: spec_json.to_owned(),
        max_attempts: Some(1),
        reuse_key: None,
    };
    let jobs = || {
        vec![
            step("build", &[], r#"{"ci_toml_step":"build"}"#),
            step("deploy", &["build"], r#"{"ci_toml_step":"deploy","secrets":["DEPLOY_TOKEN"]}"#),
        ]
    };
    let push = || {
        crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
            base_sha: None,
        })
    };
    let mut runs = Vec::new();
    for (trigger, ref_name, sha) in [
        (push(), "refs/heads/main", "a"),
        (
            crate::proto::trigger_run_request::Trigger::PullRequest(
                crate::proto::PullRequestTriggerInput { pr_number: 7, base_sha: "b".repeat(40) },
            ),
            "refs/pull/7/head",
            "a",
        ),
        (push(), "refs/heads/main", "c"),
    ] {
        let request = bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(trigger),
                ref_name: ref_name.to_owned(),
                head_sha: sha.repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: jobs(),
            },
            &harness.admin_token,
        );
        runs.push(harness.control.trigger_run(request).await.unwrap().into_inner());
    }
    let reported = runs[0].run.as_ref().unwrap().id;
    for set_check_runs in [
        "UPDATE runs SET github_check_run_id = id WHERE id = $1",
        "UPDATE jobs SET github_check_run_id = id WHERE run_id = $1",
    ] {
        assert_ne!(harness.client.execute(set_check_runs, &[&reported]).await.unwrap(), 0);
    }
    for _ in 0..3 {
        let lease = harness.lease_job(&ordinary).await;
        let job = lease.job.unwrap();
        assert_eq!(job.name, "build");
        harness.start_job(&ordinary, job.id, lease.lease_id).await;
        harness.client.execute("DELETE FROM outbox", &[]).await.unwrap();
        harness.finish_job(&ordinary, job.id, lease.lease_id, true).await;
        let reports = harness.check_run_reports().await;
        let run = runs.iter().find(|run| run.jobs[0].id == job.id).unwrap();
        let deploy = database::types::JobId::try_from(run.jobs[1].id).unwrap();
        let run_id = database::types::RunId::try_from(job.run_id).unwrap();
        let updates = job.run_id == reported;
        for report in [
            features::github::ReportCheckRun::queued(deploy),
            features::github::ReportCheckRun::run_in_progress(run_id),
        ] {
            assert_eq!(reports.contains(&report), updates, "{reports:?}");
        }
    }

    let (database, _close) = database_runtime::Database::build_with_budgeting(
        harness.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );
    harness.client.execute("DELETE FROM outbox", &[]).await.unwrap();
    let pool = database.pool();
    assert_eq!(features::ci_runs::refuse_steps_without_secrets(&pool).await.unwrap(), 1);
    assert_eq!(features::ci_runs::refuse_steps_without_secrets(&pool).await.unwrap(), 0);
    let reports = harness.check_run_reports().await;
    let refused = database::types::JobId::try_from(runs[1].jobs[1].id).unwrap();
    let run_id = runs[1].run.as_ref().unwrap().id;
    let ended = database::types::RunId::try_from(run_id).unwrap();
    assert!(reports.contains(&features::github::ReportCheckRun::completed(refused)));
    assert!(reports.contains(&features::github::ReportCheckRun::run_completed(ended)));
    let request = bearer_request(crate::proto::GetRunRequest { run_id }, &harness.admin_token);
    let got = harness.control.get_run(request).await.unwrap().into_inner();
    assert_eq!(got.run.unwrap().state, i32::from(crate::proto::RunState::Failed));
    assert_eq!(got.jobs[1].state, i32::from(crate::proto::JobState::Failed));
    assert_eq!(got.jobs[1].worker_id, None);
    assert_eq!(
        got.jobs[1].summary_markdown.as_deref(),
        Some("Step `deploy` needs secrets, which a pull request run never gets.")
    );
    assert_eq!(got.job_ids_waiting_for_deploy_worker, Vec::<i64>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_started_for_deploys_releases_any_other_job_and_stops() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut control = ControlClient::connect(served.admin_url.clone()).await.unwrap();
    let admin_token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let dir = temp_cache_dir("deploy-worker");
    let pairing = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: None,
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let token_file = dir.join("pairing-token");
    std::fs::write(&token_file, pairing.token).unwrap();
    let options = garimpo_worker::options::RunOptions {
        role: garimpo_worker::options::Role::Deploy,
        pause_file: None,
        server: served.grpc_url.clone(),
        name: "deployer".to_owned(),
        state_dir: dir.join("state"),
        token_file: Some(token_file),
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: vec!["deploy".to_owned()],
        command: vec!["true".to_owned()],
        git_base_url: "file:///nonexistent".to_owned(),
        lease_ttl: std::time::Duration::from_secs(10),
        job_timeout: std::time::Duration::from_mins(1),
        nix_binary: "/nonexistent/garimpo-no-nix".to_owned(),
        nix_eval_jobs_binary: "/nonexistent/garimpo-no-nix-eval-jobs".to_owned(),
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
        batch: None,
        gate: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        nix_gc: None,
        budget: None,
    };
    let worker = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal(),
        std::time::Duration::from_millis(50),
        tokio_util::sync::CancellationToken::new(),
    ));
    let paired = loop {
        let request = bearer_request(crate::proto::ListWorkersRequest::default(), &admin_token);
        let listed = control.list_workers(request).await.unwrap().into_inner();
        if let Some(paired) = listed.workers.into_iter().next() {
            break paired;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    assert_eq!(paired.labels, ["deploy"]);
    control
        .update_worker(bearer_request(
            crate::proto::UpdateWorkerRequest {
                worker_id: paired.id,
                paused: None,
                max_concurrency: None,
                labels: Some(crate::proto::LabelList { labels: Vec::new() }),
                drain: None,
                budget_leasing: None,
                budget: None,
                clear_budget: false,
                code_rule: None,
                fallback: None,
            },
            &admin_token,
        ))
        .await
        .unwrap();
    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "ordinary-app".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "ordinary-app".to_owned(),
                github_repo_id: 5103,
                installation_id: 2002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    let triggered = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "a".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "check".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: Vec::new(),
                    spec_json: r#"{"ci_toml_step":"check"}"#.to_owned(),
                    max_attempts: Some(3),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let stopped = tokio::time::timeout(std::time::Duration::from_secs(30), worker).await;
    let error = stopped.expect("the worker stops by itself").unwrap().unwrap_err();
    let job_id = triggered.jobs[0].id;
    assert!(
        matches!(error, garimpo_worker::agent::Error::NotADeploy { job_id: refused, .. }
            if refused == job_id),
        "{error}"
    );
    let request = bearer_request(
        crate::proto::GetRunRequest { run_id: triggered.run.unwrap().id },
        &admin_token,
    );
    let got = control.get_run(request).await.unwrap().into_inner();
    assert_eq!(got.jobs[0].state, i32::from(crate::proto::JobState::Queued));
    assert_eq!(got.jobs[0].worker_id, None);
    drop(std::fs::remove_dir_all(&dir));
}

type Forge = fn(&mut crate::proto::UploadMachineNarMetadata);

fn machine_key(name: &str, seed: u8) -> (ed25519_dalek::SigningKey, String) {
    let key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]);
    let public =
        database::types::nix_cache::Ed25519PublicKey::from_bytes(key.verifying_key().to_bytes());
    let public = features::nix_cache::format_public_key(&name.parse().unwrap(), &public);
    (key, public)
}

async fn register(
    pool: &database::Pool,
    name: &str,
    public_key: &str,
) -> features::nix_cache_machines::RegisterOutcome {
    let public_key = database::types::nix_cache::NixMachineKey::parse(public_key).unwrap();
    database::within(
        database::Budget::of(1),
        features::nix_cache_machines::register(pool, name.parse().unwrap(), public_key),
    )
    .await
    .unwrap()
}

async fn revoke(pool: &database::Pool, name: &str) -> bool {
    let outcome = database::within(
        database::Budget::of(1),
        features::nix_cache_machines::revoke(pool, name.parse().unwrap()),
    )
    .await
    .unwrap();
    outcome == features::nix_cache_machines::RevokeOutcome::Revoked
}

fn machine_metadata(
    machine: &str,
    path: &str,
    references: &[&str],
    signature: String,
) -> crate::proto::UploadMachineNarMetadata {
    let compressed = zstd::stream::encode_all(path.as_bytes(), 3).unwrap();
    let references = references.iter().map(|path| path["/nix/store/".len()..].to_owned());
    let meta =
        upload_metadata("main", 1, 1, path, path.as_bytes(), &compressed, references.collect());
    crate::proto::UploadMachineNarMetadata {
        cache: meta.cache,
        machine: machine.to_owned(),
        store_path: meta.store_path,
        nar_sha256: meta.nar_sha256,
        nar_size: meta.nar_size,
        file_sha256: meta.file_sha256,
        file_size: meta.file_size,
        compression: meta.compression,
        references: meta.references,
        signature,
    }
}

impl CacheGrpcHarness {
    async fn publish(
        &mut self,
        metadata: crate::proto::UploadMachineNarMetadata,
        raw: &str,
    ) -> Result<crate::proto::UploadMachineNarResponse, tonic::Status> {
        let compressed = zstd::stream::encode_all(raw.as_bytes(), 3).unwrap();
        let message = |payload| crate::proto::UploadMachineNarRequest { payload: Some(payload) };
        let messages = vec![
            message(crate::proto::upload_machine_nar_request::Payload::Metadata(metadata)),
            message(crate::proto::upload_machine_nar_request::Payload::Chunk(compressed)),
        ];
        let response = self.machines.upload_machine_nar(tokio_stream::iter(messages)).await?;
        Ok(response.into_inner())
    }

    async fn cache_get(&self, path: &str) -> (axum::http::StatusCode, Vec<u8>) {
        let router = self.cache_router.as_ref().unwrap();
        let (status, _, body) = get_path(router, axum::http::Method::GET, path).await;
        (status, body.unwrap())
    }
}

#[tokio::test]
async fn a_machine_publishes_only_what_its_key_signed_until_it_is_revoked() {
    let mut harness = CacheGrpcHarness::start(
        "machine-publish",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    let (key, public) = machine_key("desktop-1", 11);
    let dep = "/nix/store/00000000000000000000000000000001-dep";
    let app = "/nix/store/00000000000000000000000000000002-app";
    let dep_signature = path_signature("desktop-1", &key, dep, &[]);
    let app_signature = path_signature("desktop-1", &key, app, &[dep]);
    let dep_upload = || machine_metadata("desktop", dep, &[], dep_signature.clone());

    let no_cache = harness.publish(dep_upload(), dep).await.unwrap_err();
    assert_eq!(no_cache.code(), tonic::Code::NotFound);
    let cipher = seal::testing::cipher();
    let main = "main".parse().unwrap();
    database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &cipher, &main),
    )
    .await
    .unwrap();
    let unregistered = harness.publish(dep_upload(), dep).await.unwrap_err();
    assert_eq!(unregistered.code(), tonic::Code::PermissionDenied);

    let registered = features::nix_cache_machines::RegisterOutcome::Registered;
    assert_eq!(register(&pool, "desktop", &public).await, registered);
    assert_eq!(
        register(&pool, "desktop", &public).await,
        features::nix_cache_machines::RegisterOutcome::AlreadyRegistered
    );
    assert_eq!(
        register(&pool, "laptop", &public).await,
        features::nix_cache_machines::RegisterOutcome::KeyAlreadyUsed
    );
    assert_eq!(
        register(&pool, "desktop", &machine_key("desktop-2", 12).1).await,
        features::nix_cache_machines::RegisterOutcome::NameTaken
    );
    assert_eq!(
        register(&pool, "laptop", &machine_key("desktop-1", 12).1).await,
        features::nix_cache_machines::RegisterOutcome::KeyNameTaken
    );

    let other = machine_key("desktop-1", 13).0;
    let forgeries: [(&str, Forge); 5] = [
        ("another path", |meta| meta.store_path.push('2')),
        ("another hash", |meta| meta.nar_sha256[0] ^= 1),
        ("another size", |meta| meta.nar_size += 1),
        ("more references", |meta| {
            meta.references.push("00000000000000000000000000000002-app".to_owned());
        }),
        ("another name", |meta| meta.signature = meta.signature.replace("desktop-1:", "main:")),
    ];
    for (what, forge) in forgeries {
        let mut meta = dep_upload();
        forge(&mut meta);
        let refused = harness.publish(meta, dep).await.unwrap_err();
        assert_eq!(refused.code(), tonic::Code::PermissionDenied, "{what}: {refused}");
    }
    let stranger = path_signature("desktop-1", &other, dep, &[]);
    for signature in [stranger, app_signature.clone()] {
        let refused = harness
            .publish(machine_metadata("desktop", dep, &[], signature), dep)
            .await
            .unwrap_err();
        assert_eq!(refused.code(), tonic::Code::PermissionDenied);
    }
    let mut unsigned = dep_upload();
    unsigned.signature.clear();
    let unsigned = harness.publish(unsigned, dep).await.unwrap_err();
    assert_eq!(unsigned.code(), tonic::Code::InvalidArgument);
    let swapped = harness.publish(dep_upload(), &dep.replace("dep", "dEp")).await.unwrap_err();
    assert_eq!(swapped.code(), tonic::Code::InvalidArgument);
    let rows = "SELECT count(*) FROM nix_cache_machine_paths";
    assert_eq!(client.query_one(rows, &[]).await.unwrap().get::<_, i64>(0), 0);

    let publisher = harness
        .machines
        .get_cache_machine(crate::proto::GetCacheMachineRequest {
            cache: "main".to_owned(),
            machine: "desktop".to_owned(),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(publisher.public_key, public);
    assert_eq!(publisher.upstream_public_keys.len(), 1);
    let created = crate::proto::upload_machine_nar_response::Outcome::Created(());
    let present = crate::proto::upload_machine_nar_response::Outcome::AlreadyPresent(());
    assert_eq!(harness.publish(dep_upload(), dep).await.unwrap().outcome, Some(created));
    assert_eq!(harness.publish(dep_upload(), dep).await.unwrap().outcome, Some(present));
    let query = crate::proto::QueryMachinePathsRequest {
        cache: "main".to_owned(),
        machine: "desktop".to_owned(),
        store_paths: vec![dep.to_owned(), app.to_owned()],
    };
    let missing = harness.machines.query_machine_paths(query.clone()).await.unwrap().into_inner();
    assert_eq!(missing.missing_store_paths, [app]);
    let app_upload = || machine_metadata("desktop", app, &[dep], app_signature.clone());
    assert_eq!(harness.publish(app_upload(), app).await.unwrap().outcome, Some(created));

    let narinfo = "/cache/main/machines/desktop/00000000000000000000000000000002.narinfo";
    let (status, body) = harness.cache_get(narinfo).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let text = String::from_utf8(body).unwrap();
    verify_narinfo_text(&public, &text).unwrap();
    let fields = parse_narinfo_fields(&text);
    assert_eq!(fields["Sig"].as_slice(), std::slice::from_ref(&app_signature));
    let nar = format!("/cache/main/machines/desktop/{}", fields["URL"][0]);
    let (status, body) = harness.cache_get(&nar).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(zstd::stream::decode_all(body.as_slice()).unwrap(), app.as_bytes());
    assert_nar_resumes(harness.cache_router.as_ref().unwrap(), &nar, &body).await;
    let info = "/cache/main/machines/desktop/nix-cache-info";
    let (status, body) = harness.cache_get(info).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("Priority: 50"));
    let absent = [
        "/cache/main/00000000000000000000000000000002.narinfo".to_owned(),
        format!("/cache/main/{}", fields["URL"][0]),
        "/cache/main/machines/laptop/00000000000000000000000000000002.narinfo".to_owned(),
        "/cache/other/machines/desktop/00000000000000000000000000000002.narinfo".to_owned(),
    ];
    for path in &absent {
        assert_eq!(harness.cache_get(path).await.0, axum::http::StatusCode::NOT_FOUND, "{path}");
    }

    assert!(revoke(&pool, "desktop").await);
    assert!(!revoke(&pool, "desktop").await);
    for path in [narinfo, &nar, info] {
        assert_eq!(harness.cache_get(path).await.0, axum::http::StatusCode::NOT_FOUND, "{path}");
    }
    let refused = harness.publish(app_upload(), app).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::PermissionDenied);
    let refused = harness.machines.query_machine_paths(query).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::PermissionDenied);
    assert_eq!(
        register(&pool, "desktop", &public).await,
        features::nix_cache_machines::RegisterOutcome::KeyAlreadyUsed
    );
    assert_eq!(register(&pool, "desktop", &machine_key("desktop-2", 12).1).await, registered);
    assert_eq!(harness.cache_get(narinfo).await.0, axum::http::StatusCode::NOT_FOUND);
    drop(closer);
}

#[tokio::test]
async fn machine_uploads_expire_sooner_and_never_push_out_uploads_from_main() {
    let mut harness = CacheGrpcHarness::start(
        "machine-retention",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let store = garimpo::cache::store::LocalNarStore::new(harness.cache_dir.clone().unwrap());
    let (pool, closer, client) = pool_of(&harness.test_database).await;
    let (key, public) = machine_key("desktop-1", 11);
    let outcome = register(&pool, "desktop", &public).await;
    assert_eq!(outcome, features::nix_cache_machines::RegisterOutcome::Registered);

    let shared = "/nix/store/00000000000000000000000000000001-shared";
    let path = |index: u8| format!("/nix/store/0000000000000000000000000000001{index}-machine");
    let upload = |path: &str| {
        machine_metadata("desktop", path, &[], path_signature("desktop-1", &key, path, &[]))
    };
    harness.upsert_project("two", 5102, Some("main")).await;
    let (job, lease) = harness.running_push(project.id, &bearer, "main").await;
    let shared_hash = harness.stage_path(&bearer, job, lease, shared, &[]).await;
    harness.finish_job(&bearer, job, lease, true).await;
    client.execute("DELETE FROM nix_cache_job_paths", &[]).await.unwrap();
    for index in 0..4 {
        harness.publish(upload(&path(index)), &path(index)).await.unwrap();
        let minutes = i32::from(index) - 60;
        let age = "UPDATE nix_cache_machine_paths
                      SET created_at = now() + make_interval(mins => $1)
                    WHERE store_path::text = $2";
        assert_eq!(client.execute(age, &[&minutes, &path(index)]).await.unwrap(), 1);
    }
    let present = |index: u8| store.nar_exists(&sha256(path(index).as_bytes())).unwrap();
    let file_bytes: i64 = client
        .query_one("SELECT max(file_size)::bigint FROM nix_cache_nars", &[])
        .await
        .unwrap()
        .get(0);

    let machines = |max_bytes: i64| {
        garimpo::cache::retention::MachinePolicy::new(time::Duration::days(3), max_bytes).unwrap()
    };
    let main_only = retention_policy(14, file_bytes, 0);
    assert!(
        main_only
            .with_machines(
                garimpo::cache::retention::MachinePolicy::new(time::Duration::days(15), 1).unwrap()
            )
            .is_none()
    );
    let roomy = main_only.with_machines(machines(1 << 30)).unwrap();
    garimpo::cache::retention::collect(&pool, &store, roomy).await.unwrap();
    assert!(store.nar_exists(&shared_hash).unwrap());
    assert!((0..4).all(present));

    let full = main_only.with_machines(machines(file_bytes * 5 / 2)).unwrap();
    garimpo::cache::retention::collect(&pool, &store, full).await.unwrap();
    assert!(store.nar_exists(&shared_hash).unwrap());
    assert_eq!([0, 1, 2, 3].map(present), [false, false, true, true]);

    let tight = features::nix_cache_machines::Upload {
        cache: "main".parse().unwrap(),
        machine: "desktop".parse().unwrap(),
        store_path: path(5).parse().unwrap(),
        nar: database::queries::nix_cache::NarInput {
            nar_sha256: sha256(path(5).as_bytes()),
            nar_size: i64::try_from(path(5).len()).unwrap().try_into().unwrap(),
            file_sha256: sha256(b"file"),
            file_size: file_bytes.try_into().unwrap(),
            compression: database::types::nix_cache::NixNarCompression::Zstd,
        },
        references: database::types::nix_cache::NixReferences::parse_and_sort(Vec::<String>::new())
            .unwrap(),
        signature: database::types::nix_cache::NixSignature::parse(path_signature(
            "desktop-1",
            &key,
            &path(5),
            &[],
        ))
        .unwrap(),
    };
    let refused = database::within(
        database::Budget::of(1),
        features::nix_cache_machines::authorize_upload(&pool, &tight, file_bytes * 2),
    )
    .await;
    assert!(matches!(
        refused.unwrap(),
        features::nix_cache_machines::AuthorizeOutcome::Refused(
            features::nix_cache_machines::Refusal::OverBudget { .. }
        )
    ));

    client
        .batch_execute(
            "UPDATE nix_cache_machine_paths SET created_at = now() - interval '4 days';
             UPDATE nix_cache_access SET accessed_at = now() - interval '4 days';",
        )
        .await
        .unwrap();
    garimpo::cache::retention::collect(&pool, &store, roomy).await.unwrap();
    assert!(store.nar_exists(&shared_hash).unwrap());
    assert_eq!([2, 3].map(present), [false, false]);

    harness.publish(upload(&path(6)), &path(6)).await.unwrap();
    assert!(revoke(&pool, "desktop").await);
    garimpo::cache::retention::collect(&pool, &store, roomy).await.unwrap();
    assert!(!present(6));
    assert!(store.nar_exists(&shared_hash).unwrap());
    drop(closer);
}

#[tokio::test]
async fn leases_name_the_machines_and_workers_cannot_pass_their_builds_off_as_ci_builds() {
    let mut harness = CacheGrpcHarness::start(
        "machine-lease",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let bearer = harness.pair_worker("worker-a").await;
    let project = harness.upsert_project("one", 5101, Some("main")).await;
    let (pool, closer, _client) = pool_of(&harness.test_database).await;
    let (desktop, desktop_public) = machine_key("desktop-1", 11);
    let (laptop, laptop_public) = machine_key("laptop-1", 12);
    for (name, public) in [("desktop", &desktop_public), ("laptop", &laptop_public)] {
        let outcome = register(&pool, name, public).await;
        assert_eq!(outcome, features::nix_cache_machines::RegisterOutcome::Registered);
    }
    let clashing = register(&pool, "clash", &machine_key("main", 13).1).await;
    assert_eq!(clashing, features::nix_cache_machines::RegisterOutcome::Registered);
    assert!(revoke(&pool, "laptop").await);

    let push = crate::proto::trigger_run_request::Trigger::Push(crate::proto::PushTriggerInput {
        base_sha: None,
    });
    let job = harness.trigger_single_job(project.id, push, "refs/heads/main", "lorenzolfm").await;
    let lease = harness.lease_job(&bearer).await;
    let mut machines = lease.cache_machines.clone();
    machines.sort_by(|left, right| left.name.cmp(&right.name));
    let machine = |name: &str, public_key: &str, access| crate::proto::CacheMachine {
        name: name.to_owned(),
        public_key: public_key.to_owned(),
        access: Some(access),
    };
    let desktop_url = "http://cache.test/cache/main/machines/desktop".to_owned();
    assert_eq!(
        machines,
        [
            machine(
                "clash",
                &machine_key("main", 13).1,
                crate::proto::cache_machine::Access::Unserved(()),
            ),
            machine(
                "desktop",
                &desktop_public,
                crate::proto::cache_machine::Access::ServedUrl(desktop_url),
            ),
            machine("laptop", &laptop_public, crate::proto::cache_machine::Access::Revoked(()),),
        ]
    );

    harness.start_job(&bearer, job, lease.lease_id).await;
    let path = "/nix/store/00000000000000000000000000000001-built";
    let compressed = zstd::stream::encode_all(path.as_bytes(), 3).unwrap();
    for (name, key) in [("desktop-1", &desktop), ("laptop-1", &laptop)] {
        let mut meta = upload_metadata(
            "main",
            job,
            lease.lease_id,
            path,
            path.as_bytes(),
            &compressed,
            Vec::new(),
        );
        meta.signatures = vec![path_signature(name, key, path, &[])];
        let messages = tokio_stream::iter(upload_stream_messages(meta, &compressed, 64));
        let refused =
            harness.worker.upload_nar(bearer_request(messages, &bearer)).await.unwrap_err();
        assert_eq!(refused.code(), tonic::Code::PermissionDenied, "{name}: {refused}");
    }
    harness.stage_path(&bearer, job, lease.lease_id, path, &[]).await;
    drop(closer);
}

#[tokio::test]
async fn control_list_cache_machines_returns_ordered_publishers_and_usage() {
    let mut harness = CacheGrpcHarness::start(
        "list-cache-machines",
        true,
        features::nix_cache::RunUploadLimiter::new(),
    )
    .await;
    let (pool, closer, _client) = pool_of(&harness.test_database).await;
    let (desktop_key, desktop_public) = machine_key("desktop-1", 21);
    let (_laptop_key, laptop_public) = machine_key("laptop-1", 22);

    let cipher = seal::testing::cipher();
    let main = "main".parse().unwrap();
    database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &cipher, &main),
    )
    .await
    .unwrap();

    let empty = harness
        .control
        .list_cache_machines(bearer_request(
            crate::proto::ListCacheMachinesRequest {},
            &harness.admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(empty.machines, []);
    assert_eq!(empty.machine_bytes_used, 0);
    assert_eq!(empty.machine_bytes_max, features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT);
    assert_eq!(empty.machines_max, u32::from(database::queries::nix_cache_machines::MACHINES_MAX));

    assert_eq!(
        register(&pool, "desktop", &desktop_public).await,
        features::nix_cache_machines::RegisterOutcome::Registered
    );
    assert_eq!(
        register(&pool, "laptop", &laptop_public).await,
        features::nix_cache_machines::RegisterOutcome::Registered
    );
    assert!(revoke(&pool, "laptop").await);

    let store_path = "/nix/store/00000000000000000000000000000009-published";
    let signature = path_signature("desktop-1", &desktop_key, store_path, &[]);
    let meta = machine_metadata("desktop", store_path, &[], signature);
    let expected_bytes = i64::try_from(meta.file_size).unwrap();
    harness.publish(meta, store_path).await.unwrap();

    let listed = harness
        .control
        .list_cache_machines(bearer_request(
            crate::proto::ListCacheMachinesRequest {},
            &harness.admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.machines.len(), 2);
    assert!(listed.machines[0].id < listed.machines[1].id);
    assert_eq!(listed.machines[0].name, "desktop");
    assert_eq!(listed.machines[0].public_key, desktop_public);
    assert!(listed.machines[0].registered_at.is_some());
    assert!(listed.machines[0].revoked_at.is_none());
    assert_eq!(listed.machines[1].name, "laptop");
    assert_eq!(listed.machines[1].public_key, laptop_public);
    assert!(listed.machines[1].registered_at.is_some());
    assert!(listed.machines[1].revoked_at.is_some());
    assert_eq!(listed.machine_bytes_used, expected_bytes);
    assert_eq!(listed.machine_bytes_max, features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT);
    assert_eq!(listed.machines_max, u32::from(database::queries::nix_cache_machines::MACHINES_MAX));
    drop(closer);
}

#[tokio::test]
async fn cache_retention_does_not_block_concurrent_uploads_or_reads() {
    use features::nix_cache::NarReader as _;
    use features::nix_cache::NarWriter as _;

    let database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&database).await;
    let dir = temp_cache_dir("retention-no-stall");
    let store = std::sync::Arc::new(garimpo::cache::store::LocalNarStore::new(dir.clone()));
    store.ensure_ready().unwrap();
    let name = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &seal::testing::cipher(), &name),
    )
    .await
    .unwrap();

    let kept_raw = b"kept-nar-for-concurrent-reads".to_vec();
    let kept_hash = sha256(&kept_raw);
    let kept_compressed = zstd::stream::encode_all(kept_raw.as_slice(), 1).unwrap();
    let kept_file_sha = sha256(&kept_compressed);
    store.write_compressed_nar_bytes(&kept_hash, &kept_compressed).unwrap();
    let kept_input = database::queries::nix_cache::RecordNarinfoInput {
        cache_id: cache.id,
        store_path: database::types::nix_cache::NixStorePath::parse(
            "/nix/store/00000000000000000000000000009998-kept",
        )
        .unwrap(),
        nar_sha256: kept_hash,
        nar_size: database::types::PositiveBigint::try_from(i64::try_from(kept_raw.len()).unwrap())
            .unwrap(),
        file_sha256: kept_file_sha,
        file_size: database::types::PositiveBigint::try_from(
            i64::try_from(kept_compressed.len()).unwrap(),
        )
        .unwrap(),
        compression: database::types::nix_cache::NixNarCompression::Zstd,
        deriver: None,
        references_basenames: database::types::nix_cache::NixReferences::empty(),
        signatures: database::types::nix_cache::NixSignatures::empty(),
        ca: None,
    };
    let recorded = database::within(
        database::Budget::of(1),
        features::nix_cache::record_narinfo(&pool, kept_input),
    )
    .await
    .unwrap();
    assert_eq!(recorded, features::nix_cache::RecordNarinfoOutcome::Inserted);

    let shared_guard = store.read_guard().await.unwrap();
    let no_op_policy = retention_policy(14, i64::MAX, 0);
    let removed = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        garimpo::cache::retention::collect(&pool, &store, no_op_policy),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(removed, 0);
    drop(shared_guard);

    let batch = usize::from(database::queries::nix_cache::PRUNE_BATCH);
    let victim_count = batch + 64;
    let victim_compressed = zstd::stream::encode_all(b"victim-payload".as_slice(), 1).unwrap();
    let victim_size = i64::try_from(victim_compressed.len()).unwrap();
    let inserted = client
        .execute(
            "WITH nars AS (
               INSERT INTO nix_cache_nars
                 (nar_sha256, nar_size, file_sha256, file_size, compression, created_at)
               SELECT digest, 14, digest, $2::bigint, 'zstd', now() - interval '30 days'
                 FROM (SELECT decode(lpad(to_hex(n), 64, '0'), 'hex') AS digest
                         FROM generate_series(1, $1::int) n) hashes
               RETURNING id
             )
             INSERT INTO nix_cache_narinfos
               (cache_id, nar_id, store_hash, store_path, references_basenames,
                signatures, created_at)
             SELECT $3, id, lpad(id::text, 32, '0'),
                    '/nix/store/' || lpad(id::text, 32, '0') || '-victim', '{}', '{}',
                    now() - interval '30 days'
               FROM nars",
            &[&i32::try_from(victim_count).unwrap(), &victim_size, &*cache.id],
        )
        .await
        .unwrap();
    assert_eq!(inserted, u64::try_from(victim_count).unwrap());
    for n in 1..=victim_count {
        let hex = format!("{n:064x}");
        let hash = database::types::nix_cache::decode_hex_sha256(&hex).unwrap();
        let path = store.nar_path(&hash);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &victim_compressed).unwrap();
    }

    let kept_bytes = i64::try_from(kept_compressed.len()).unwrap();
    let policy = retention_policy(14, kept_bytes + 1, kept_bytes);
    let collect_pool = pool.clone();
    let collect_store = std::sync::Arc::clone(&store);
    let collect_task = tokio::spawn(async move {
        garimpo::cache::retention::collect(&collect_pool, &collect_store, policy).await.unwrap()
    });

    let upload_store = std::sync::Arc::clone(&store);
    let upload_task = tokio::spawn(async move {
        for index in 0_u32..8 {
            let raw = format!("concurrent-upload-{index}").into_bytes();
            let compressed = zstd::stream::encode_all(raw.as_slice(), 1).unwrap();
            let nar_sha = sha256(&raw);
            let file_sha = sha256(&compressed);
            let nar_size =
                database::types::PositiveBigint::try_from(i64::try_from(raw.len()).unwrap())
                    .unwrap();
            let file_size =
                database::types::PositiveBigint::try_from(i64::try_from(compressed.len()).unwrap())
                    .unwrap();
            let (tx, rx) = tokio::sync::mpsc::channel(4);
            tx.send(features::nix_cache::NarUploadChunk::Data(compressed)).await.unwrap();
            tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
            drop(tx);
            let staged = upload_store
                .receive_and_store_nar(nar_sha, nar_size, file_sha, file_size, rx)
                .await
                .unwrap();
            drop(staged);
        }
    });

    let read_store = std::sync::Arc::clone(&store);
    let read_pool = pool.clone();
    let read_cache = name.clone();
    let read_task = tokio::spawn(async move {
        for _ in 0..8 {
            let outcome = database::within(
                database::Budget::of(1),
                features::nix_cache::open_cached_nar(
                    &read_pool,
                    read_store.as_ref(),
                    &read_cache,
                    &kept_hash,
                    features::nix_cache::NarReadMode::Get { offset: 0 },
                ),
            )
            .await
            .unwrap();
            assert!(matches!(outcome, features::nix_cache::NarDownloadOutcome::Found(_)));
        }
    });

    let (removed, (), ()) = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        let removed = collect_task.await.unwrap();
        upload_task.await.unwrap();
        read_task.await.unwrap();
        (removed, (), ())
    })
    .await
    .unwrap();
    assert_eq!(removed, victim_count);
    assert!(store.nar_exists(&kept_hash).unwrap());
    drop(closer);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn cache_retention_skips_nars_held_by_uploader_or_streaming_reader() {
    use features::nix_cache::NarWriter as _;

    let database = database::testing::test_database().await;
    let (pool, closer, _client) = pool_of(&database).await;
    let dir = temp_cache_dir("retention-guards");
    let store = std::sync::Arc::new(garimpo::cache::store::LocalNarStore::new(dir.clone()));
    store.ensure_ready().unwrap();
    let name = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &seal::testing::cipher(), &name),
    )
    .await
    .unwrap();

    let staged_raw = b"in-flight-uploaded-nar".to_vec();
    let staged_compressed = zstd::stream::encode_all(staged_raw.as_slice(), 1).unwrap();
    let staged_hash = sha256(&staged_raw);
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    tx.send(features::nix_cache::NarUploadChunk::Data(staged_compressed.clone())).await.unwrap();
    tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
    drop(tx);
    let staged = store
        .receive_and_store_nar(
            staged_hash,
            database::types::PositiveBigint::try_from(i64::try_from(staged_raw.len()).unwrap())
                .unwrap(),
            sha256(&staged_compressed),
            database::types::PositiveBigint::try_from(
                i64::try_from(staged_compressed.len()).unwrap(),
            )
            .unwrap(),
            rx,
        )
        .await
        .unwrap();

    let reader_raw = b"streaming-reader-nar".to_vec();
    let reader_compressed = zstd::stream::encode_all(reader_raw.as_slice(), 1).unwrap();
    let reader_hash = sha256(&reader_raw);
    store.write_compressed_nar_bytes(&reader_hash, &reader_compressed).unwrap();
    let recorded = database::within(
        database::Budget::of(1),
        features::nix_cache::record_narinfo(
            &pool,
            database::queries::nix_cache::RecordNarinfoInput {
                cache_id: cache.id,
                store_path: database::types::nix_cache::NixStorePath::parse(
                    "/nix/store/00000000000000000000000000009997-reader",
                )
                .unwrap(),
                nar_sha256: reader_hash,
                nar_size: database::types::PositiveBigint::try_from(
                    i64::try_from(reader_raw.len()).unwrap(),
                )
                .unwrap(),
                file_sha256: sha256(&reader_compressed),
                file_size: database::types::PositiveBigint::try_from(
                    i64::try_from(reader_compressed.len()).unwrap(),
                )
                .unwrap(),
                compression: database::types::nix_cache::NixNarCompression::Zstd,
                deriver: None,
                references_basenames: database::types::nix_cache::NixReferences::empty(),
                signatures: database::types::nix_cache::NixSignatures::empty(),
                ca: None,
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(recorded, features::nix_cache::RecordNarinfoOutcome::Inserted);

    let outcome = database::within(
        database::Budget::of(1),
        features::nix_cache::open_cached_nar(
            &pool,
            store.as_ref(),
            &name,
            &reader_hash,
            features::nix_cache::NarReadMode::Get { offset: 0 },
        ),
    )
    .await
    .unwrap();
    let features::nix_cache::NarDownloadOutcome::Found(opened) = outcome else {
        panic!("expected cached NAR to open");
    };

    let policy = retention_policy(14, 1, 0);
    let removed = garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap();
    assert_eq!(removed, 1);
    assert!(store.nar_exists(&staged_hash).unwrap());
    assert!(store.nar_exists(&reader_hash).unwrap());

    drop(staged);
    drop(opened);
    let removed_after = garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap();
    assert_eq!(removed_after, 0);
    assert!(!store.nar_exists(&staged_hash).unwrap());
    assert!(!store.nar_exists(&reader_hash).unwrap());
    drop(closer);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn cache_retention_preserves_victim_reuploaded_between_prune_and_unlink() {
    use features::nix_cache::NarWriter as _;

    let database = database::testing::test_database().await;
    let (pool, closer, _client) = pool_of(&database).await;
    let dir = temp_cache_dir("retention-reupload");
    let store = std::sync::Arc::new(garimpo::cache::store::LocalNarStore::new(dir.clone()));
    store.ensure_ready().unwrap();
    let name = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &seal::testing::cipher(), &name),
    )
    .await
    .unwrap();

    let stage_and_record = |store_path: &'static str, raw: Vec<u8>| {
        let store = std::sync::Arc::clone(&store);
        let pool = pool.clone();
        async move {
            let compressed = zstd::stream::encode_all(raw.as_slice(), 1).unwrap();
            let nar_sha = sha256(&raw);
            let file_sha = sha256(&compressed);
            let nar_size =
                database::types::PositiveBigint::try_from(i64::try_from(raw.len()).unwrap())
                    .unwrap();
            let file_size =
                database::types::PositiveBigint::try_from(i64::try_from(compressed.len()).unwrap())
                    .unwrap();
            let (tx, rx) = tokio::sync::mpsc::channel(4);
            tx.send(features::nix_cache::NarUploadChunk::Data(compressed.clone())).await.unwrap();
            tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
            drop(tx);
            let staged = store
                .receive_and_store_nar(nar_sha, nar_size, file_sha, file_size, rx)
                .await
                .unwrap();
            let recorded = database::within(
                database::Budget::of(1),
                features::nix_cache::record_narinfo(
                    &pool,
                    database::queries::nix_cache::RecordNarinfoInput {
                        cache_id: cache.id,
                        store_path: database::types::nix_cache::NixStorePath::parse(store_path)
                            .unwrap(),
                        nar_sha256: nar_sha,
                        nar_size,
                        file_sha256: staged.file_sha256,
                        file_size: staged.file_size,
                        compression: database::types::nix_cache::NixNarCompression::Zstd,
                        deriver: None,
                        references_basenames: database::types::nix_cache::NixReferences::empty(),
                        signatures: database::types::nix_cache::NixSignatures::empty(),
                        ca: None,
                    },
                ),
            )
            .await
            .unwrap();
            assert_eq!(recorded, features::nix_cache::RecordNarinfoOutcome::Inserted);
            drop(staged);
            (nar_sha, raw, compressed)
        }
    };

    let path_a = "/nix/store/00000000000000000000000000009995-reupload-staged";
    let path_b = "/nix/store/00000000000000000000000000009996-reupload-committed";
    let (hash_a, raw_a, compressed_a) =
        stage_and_record(path_a, b"victim-a-reuploaded-while-staged".to_vec()).await;
    let (hash_b, raw_b, compressed_b) =
        stage_and_record(path_b, b"victim-b-reuploaded-and-committed".to_vec()).await;

    let victims = database::within(
        database::Budget::of(1),
        pool.write(async |connection| {
            database::queries::nix_cache::prune(connection, time::Duration::days(14), 0).await
        }),
    )
    .await
    .unwrap();
    assert_eq!(victims.len(), 2);

    let (tx_a, rx_a) = tokio::sync::mpsc::channel(4);
    tx_a.send(features::nix_cache::NarUploadChunk::Data(compressed_a.clone())).await.unwrap();
    tx_a.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
    drop(tx_a);
    let staged_a = store
        .receive_and_store_nar(
            hash_a,
            database::types::PositiveBigint::try_from(i64::try_from(raw_a.len()).unwrap()).unwrap(),
            sha256(&compressed_a),
            database::types::PositiveBigint::try_from(i64::try_from(compressed_a.len()).unwrap())
                .unwrap(),
            rx_a,
        )
        .await
        .unwrap();

    stage_and_record(path_b, raw_b).await;

    garimpo::cache::retention::remove_unreferenced_for_test(&pool, &store, victims).await.unwrap();
    assert!(store.nar_exists(&hash_a).unwrap());
    assert!(store.nar_exists(&hash_b).unwrap());
    assert_eq!(std::fs::read(store.nar_path(&hash_b)).unwrap(), compressed_b);

    let outcome = database::within(
        database::Budget::of(1),
        features::nix_cache::open_cached_nar(
            &pool,
            store.as_ref(),
            &name,
            &hash_b,
            features::nix_cache::NarReadMode::Get { offset: 0 },
        ),
    )
    .await
    .unwrap();
    assert!(matches!(outcome, features::nix_cache::NarDownloadOutcome::Found(_)));

    drop(staged_a);
    drop(closer);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn cache_retention_skips_when_another_collection_is_active() {
    let database = database::testing::test_database().await;
    let (pool, closer, _client) = pool_of(&database).await;
    let dir = temp_cache_dir("retention-serialized");
    let store = std::sync::Arc::new(garimpo::cache::store::LocalNarStore::new(dir.clone()));
    store.ensure_ready().unwrap();
    let name = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &seal::testing::cipher(), &name),
    )
    .await
    .unwrap();

    let raw = b"victim-protected-while-other-collector-holds-lock".to_vec();
    let hash = sha256(&raw);
    let compressed = zstd::stream::encode_all(raw.as_slice(), 1).unwrap();
    store.write_compressed_nar_bytes(&hash, &compressed).unwrap();
    let recorded = database::within(
        database::Budget::of(1),
        features::nix_cache::record_narinfo(
            &pool,
            database::queries::nix_cache::RecordNarinfoInput {
                cache_id: cache.id,
                store_path: database::types::nix_cache::NixStorePath::parse(
                    "/nix/store/00000000000000000000000000009994-serialized",
                )
                .unwrap(),
                nar_sha256: hash,
                nar_size: database::types::PositiveBigint::try_from(
                    i64::try_from(raw.len()).unwrap(),
                )
                .unwrap(),
                file_sha256: sha256(&compressed),
                file_size: database::types::PositiveBigint::try_from(
                    i64::try_from(compressed.len()).unwrap(),
                )
                .unwrap(),
                compression: database::types::nix_cache::NixNarCompression::Zstd,
                deriver: None,
                references_basenames: database::types::nix_cache::NixReferences::empty(),
                signatures: database::types::nix_cache::NixSignatures::empty(),
                ca: None,
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(recorded, features::nix_cache::RecordNarinfoOutcome::Inserted);

    let active_lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("nar/.retention.lock"))
        .unwrap();
    active_lock.try_lock().unwrap();

    let policy = retention_policy(14, 1, 0);
    let skipped = garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap();
    assert_eq!(skipped, 0);
    assert!(store.nar_exists(&hash).unwrap());

    drop(active_lock);
    let removed = garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap();
    assert_eq!(removed, 1);
    assert!(!store.nar_exists(&hash).unwrap());

    drop(closer);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
#[ignore = "benchmark"]
async fn bench_collect_concurrent_upload_and_read_latency() {
    use features::nix_cache::NarWriter as _;
    use std::io::Write as _;

    let database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&database).await;
    let dir = temp_cache_dir("bench-retention-concurrency");
    let store = std::sync::Arc::new(garimpo::cache::store::LocalNarStore::new(dir.clone()));
    store.ensure_ready().unwrap();
    let name = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &seal::testing::cipher(), &name),
    )
    .await
    .unwrap();

    let batch = usize::from(database::queries::nix_cache::PRUNE_BATCH);
    let victim_count = batch * 3;
    let victim_raw = b"victim-nar-payload".to_vec();
    let victim_compressed = zstd::stream::encode_all(victim_raw.as_slice(), 1).unwrap();
    let victim_size = i64::try_from(victim_compressed.len()).unwrap();

    let inserted = client
        .execute(
            "WITH nars AS (
               INSERT INTO nix_cache_nars
                 (nar_sha256, nar_size, file_sha256, file_size, compression, created_at)
               SELECT digest, 18, digest, $2::bigint, 'zstd', now() - interval '30 days'
                 FROM (SELECT decode(lpad(to_hex(n), 64, '0'), 'hex') AS digest
                         FROM generate_series(1, $1::int) n) hashes
               RETURNING id
             )
             INSERT INTO nix_cache_narinfos
               (cache_id, nar_id, store_hash, store_path, references_basenames,
                signatures, created_at)
             SELECT $3, id, lpad(id::text, 32, '0'),
                    '/nix/store/' || lpad(id::text, 32, '0') || '-victim', '{}', '{}',
                    now() - interval '30 days'
               FROM nars",
            &[&i32::try_from(victim_count).unwrap(), &victim_size, &*cache.id],
        )
        .await
        .unwrap();
    assert_eq!(inserted, u64::try_from(victim_count).unwrap());

    for n in 1..=victim_count {
        let hex = format!("{n:064x}");
        let hash = database::types::nix_cache::decode_hex_sha256(&hex).unwrap();
        let path = store.nar_path(&hash);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &victim_compressed).unwrap();
    }

    let kept_raw = b"kept-nar-payload-for-concurrent-reads".to_vec();
    let kept_hash = sha256(&kept_raw);
    let kept_compressed = zstd::stream::encode_all(kept_raw.as_slice(), 1).unwrap();
    let kept_file_sha = sha256(&kept_compressed);
    store.write_compressed_nar_bytes(&kept_hash, &kept_compressed).unwrap();
    let kept_input = database::queries::nix_cache::RecordNarinfoInput {
        cache_id: cache.id,
        store_path: database::types::nix_cache::NixStorePath::parse(
            "/nix/store/00000000000000000000000000009999-kept",
        )
        .unwrap(),
        nar_sha256: kept_hash,
        nar_size: database::types::PositiveBigint::try_from(i64::try_from(kept_raw.len()).unwrap())
            .unwrap(),
        file_sha256: kept_file_sha,
        file_size: database::types::PositiveBigint::try_from(
            i64::try_from(kept_compressed.len()).unwrap(),
        )
        .unwrap(),
        compression: database::types::nix_cache::NixNarCompression::Zstd,
        deriver: None,
        references_basenames: database::types::nix_cache::NixReferences::empty(),
        signatures: database::types::nix_cache::NixSignatures::empty(),
        ca: None,
    };
    let recorded = database::within(
        database::Budget::of(1),
        features::nix_cache::record_narinfo(&pool, kept_input),
    )
    .await
    .unwrap();
    assert_eq!(recorded, features::nix_cache::RecordNarinfoOutcome::Inserted);

    let kept_bytes = i64::try_from(kept_compressed.len()).unwrap();
    let policy = retention_policy(14, kept_bytes + 1, kept_bytes);

    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done_upload = std::sync::Arc::clone(&done);
    let done_read = std::sync::Arc::clone(&done);

    let upload_store = std::sync::Arc::clone(&store);
    let upload_task = tokio::spawn(async move {
        let mut latencies = Vec::new();
        let mut index: u64 = 0;
        while !done_upload.load(std::sync::atomic::Ordering::Relaxed) {
            let raw = format!("concurrent-upload-{index}").into_bytes();
            let compressed = zstd::stream::encode_all(raw.as_slice(), 1).unwrap();
            let nar_sha = sha256(&raw);
            let file_sha = sha256(&compressed);
            let nar_size =
                database::types::PositiveBigint::try_from(i64::try_from(raw.len()).unwrap())
                    .unwrap();
            let file_size =
                database::types::PositiveBigint::try_from(i64::try_from(compressed.len()).unwrap())
                    .unwrap();
            let (tx, rx) = tokio::sync::mpsc::channel(4);
            tx.send(features::nix_cache::NarUploadChunk::Data(compressed)).await.unwrap();
            tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
            drop(tx);
            let start = std::time::Instant::now();
            let staged = upload_store
                .receive_and_store_nar(nar_sha, nar_size, file_sha, file_size, rx)
                .await
                .unwrap();
            latencies.push(start.elapsed());
            drop(staged);
            index += 1;
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        latencies
    });

    let read_store = std::sync::Arc::clone(&store);
    let read_pool = pool.clone();
    let read_cache = name.clone();
    let read_task = tokio::spawn(async move {
        let mut latencies = Vec::new();
        while !done_read.load(std::sync::atomic::Ordering::Relaxed) {
            let start = std::time::Instant::now();
            let outcome = database::within(
                database::Budget::of(1),
                features::nix_cache::open_cached_nar(
                    &read_pool,
                    read_store.as_ref(),
                    &read_cache,
                    &kept_hash,
                    features::nix_cache::NarReadMode::Get { offset: 0 },
                ),
            )
            .await
            .unwrap();
            latencies.push(start.elapsed());
            assert!(matches!(outcome, features::nix_cache::NarDownloadOutcome::Found(_)));
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        latencies
    });

    let collect_start = std::time::Instant::now();
    let removed = garimpo::cache::retention::collect(&pool, &store, policy).await.unwrap();
    let collect_elapsed = collect_start.elapsed();
    done.store(true, std::sync::atomic::Ordering::Relaxed);

    let mut upload_latencies = upload_task.await.unwrap();
    let mut read_latencies = read_task.await.unwrap();
    assert_eq!(removed, victim_count);
    upload_latencies.sort();
    read_latencies.sort();

    let summarize = |label: &str, samples: &[std::time::Duration]| -> String {
        let count = samples.len();
        let p50 = samples.get(count / 2).copied().unwrap_or_default();
        let p95 = samples.get((count * 95) / 100).copied().unwrap_or_default();
        let max = samples.last().copied().unwrap_or_default();
        format!(
            "{label}: count={count} p50_ms={:.2} p95_ms={:.2} max_ms={:.2}",
            p50.as_secs_f64() * 1000.0,
            p95.as_secs_f64() * 1000.0,
            max.as_secs_f64() * 1000.0,
        )
    };
    let report = format!(
        "BENCH_RETENTION collect_ms={:.2} removed={removed} | {} | {}\n",
        collect_elapsed.as_secs_f64() * 1000.0,
        summarize("upload", &upload_latencies),
        summarize("read", &read_latencies),
    );
    std::io::stderr().write_all(report.as_bytes()).unwrap();
    drop(closer);
    std::fs::remove_dir_all(dir).unwrap();
}
