use sha2::Digest as _;
use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const LEAF_PATH: &str = "/nix/store/11111111111111111111111111111111-garimpo-leaf";
const ROOT_PATH: &str = "/nix/store/22222222222222222222222222222222-garimpo-root";
const DEDUP_PATH: &str = "/nix/store/33333333333333333333333333333333-garimpo-dedup";
const UNKNOWN_PATH: &str = "/nix/store/00000000000000000000000000000000-garimpo-unknown";
const NIX_CONFIG_WITHOUT_SUBSTITUTERS: &str = "substituters =";
const WRONG_PUBLIC_KEY: &str = "main:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

const CACHE_SECRET_KEY: &str = concat!(
    "main:rt3ZzTYR67EyqkBvIwkVJvFWCGOUUHbd+G41uJNFbB+",
    "OxjGuOll0Kax8sVOtsqOub8IFQM+qOfTTthelpEpGGA==\n",
);
const CACHE_PUBLIC_KEY: &str = "main:jsYxrjpZdCmsfLFTrbKjrm/CBUDPqjn007YXpaRKRhg=";

struct WritableCleanupDir(std::path::PathBuf);

impl WritableCleanupDir {
    fn new(path: std::path::PathBuf) -> Self {
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for WritableCleanupDir {
    fn drop(&mut self) {
        make_writable_recursive(&self.0);
        drop(std::fs::remove_dir_all(&self.0));
    }
}

fn make_writable_recursive(path: &std::path::Path) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        return;
    }
    let mut perms = metadata.permissions();
    let mode = perms.mode();
    let wanted = if metadata.is_dir() { mode | 0o700 } else { mode | 0o200 };
    if wanted != mode {
        perms.set_mode(wanted);
        drop(std::fs::set_permissions(path, perms));
    }
    if metadata.is_dir()
        && let Ok(entries) = std::fs::read_dir(path)
    {
        for entry in entries.flatten() {
            make_writable_recursive(&entry.path());
        }
    }
}

fn host_path_env() -> String {
    #[expect(clippy::disallowed_methods, reason = "e2e test forwards PATH to invoke nix")]
    std::env::var("PATH").unwrap_or_default()
}

async fn http_get_raw(address: std::net::SocketAddr, path: &str) -> (String, Vec<u8>) {
    let request = format!("GET {path} HTTP/1.1\r\nHost: garimpo\r\nConnection: close\r\n\r\n");
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    tokio::time::timeout(crate::WAIT_MAX, stream.read_to_end(&mut raw)).await.unwrap().unwrap();
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("malformed HTTP response: {:?}", String::from_utf8_lossy(&raw)));
    let head = String::from_utf8(raw[..split].to_vec()).unwrap();
    let body = raw[split + 4..].to_vec();
    (head, body)
}

fn cache_address_from_line(line: &str) -> std::net::SocketAddr {
    let (_, after) = line.split_once(" listening address=").unwrap();
    after.split_whitespace().next().unwrap().parse().unwrap()
}

fn sha256(bytes: &[u8]) -> database::types::Sha256Digest {
    let digest: [u8; 32] = sha2::Sha256::digest(bytes).into();
    database::types::Sha256Digest::from(digest)
}

#[tokio::test]
async fn cache_socket_serves_signed_narinfo_and_nar_and_public_key_cli_matches() {
    let test_database = database::testing::test_database().await;
    let cache_dir = crate::directory("cache_socket_dir");
    let cache_dir_str = cache_dir.to_str().unwrap().to_owned();

    let (database, close_pool) = database_runtime::Database::build(
        test_database.database_url(),
        database_runtime::PoolOptions::new(
            "cache-process-seed",
            std::num::NonZeroU16::new(2).unwrap(),
            database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        ),
    );
    let cipher = seal::Cipher::new(seal::Keys {
        sensitive: crate::SENSITIVE.1.parse().unwrap(),
        regular: crate::REGULAR.1.parse().unwrap(),
        totp: crate::TOTP.1.parse().unwrap(),
        admin_log: crate::ADMIN_LOG.1.parse().unwrap(),
    })
    .unwrap();
    let store = garimpo::cache::store::LocalNarStore::new(cache_dir.clone());
    store.ensure_ready().unwrap();

    let pool = database.pool();
    let cache_name = database::types::nix_cache::NixCacheName::parse("main").unwrap();
    let cache = database::within(
        database::Budget::of(1),
        features::nix_cache::ensure_cache(&pool, &cipher, &cache_name),
    )
    .await
    .unwrap();

    let raw_nar = b"nix-archive-1-process-test-payload".to_vec();
    let nar_sha256 = sha256(&raw_nar);
    let compressed = zstd::stream::encode_all(raw_nar.as_slice(), 3).unwrap();
    let file_sha256 = sha256(&compressed);
    store.write_compressed_nar_bytes(&nar_sha256, &compressed).unwrap();

    let store_path = database::types::nix_cache::NixStorePath::parse(
        "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-process-pkg",
    )
    .unwrap();
    let input = database::queries::nix_cache::RecordNarinfoInput {
        cache_id: cache.id,
        store_path: store_path.clone(),
        nar_sha256,
        nar_size: database::types::PositiveBigint::try_from(i64::try_from(raw_nar.len()).unwrap())
            .unwrap(),
        file_sha256,
        file_size: database::types::PositiveBigint::try_from(
            i64::try_from(compressed.len()).unwrap(),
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
        features::nix_cache::record_narinfo(&pool, input),
    )
    .await
    .unwrap();
    assert_eq!(recorded, features::nix_cache::RecordNarinfoOutcome::Inserted);
    close_pool.close();

    let cli_dir = crate::directory("cache_public_key_cli");
    let mut pub_cmd = crate::binary(
        &cli_dir,
        &[
            ("GRPC_SOCKET", "127.0.0.1:0"),
            ("REST_SOCKET", "127.0.0.1:0"),
            crate::MCP_SOCKET,
            crate::ADMIN_SOCKET,
            crate::ADMIN_SLOTS,
            crate::ERROR_FLOOR,
            crate::TRUSTED,
            crate::RELYING_PARTY_ID,
            crate::ORIGIN,
            ("DATABASE_URL", test_database.url()),
            crate::SENSITIVE,
            crate::REGULAR,
            crate::TOTP,
            crate::ADMIN_LOG,
            crate::BLIND_INDEX,
            crate::LOG,
            crate::VERSION,
            crate::COMMIT,
            crate::DRAIN,
            crate::MIGRATE_WAIT,
        ],
    );
    pub_cmd.args(["admin", "cache", "public-key", "main"]);
    let pub_out = pub_cmd.output().await.unwrap();
    assert!(
        pub_out.status.success(),
        "{}: {}{}",
        pub_out.status,
        String::from_utf8_lossy(&pub_out.stdout),
        String::from_utf8_lossy(&pub_out.stderr)
    );
    let public_key = String::from_utf8(pub_out.stdout).unwrap().trim().to_owned();
    assert!(public_key.starts_with("main:"), "{public_key}");

    let booted = crate::booted::Booted::start(
        "cache_e2e_server",
        test_database.url(),
        &[("CACHE_SOCKET", "127.0.0.1:0"), ("CACHE_DIR", &cache_dir_str)],
    )
    .await;
    let listening = booted.line("cache listening address=").await;
    let cache_addr = cache_address_from_line(&listening);

    let (info_head, info_body) = http_get_raw(cache_addr, "/cache/main/nix-cache-info").await;
    assert!(info_head.starts_with("HTTP/1.1 200 OK\r\n"), "{info_head}");
    assert_eq!(
        String::from_utf8(info_body).unwrap(),
        "StoreDir: /nix/store\nWantMassQuery: 1\nPriority: 40\n"
    );

    let (narinfo_head, narinfo_body) =
        http_get_raw(cache_addr, "/cache/main/2al3w435kf5zd3b46yspkwg0vbkabcyb.narinfo").await;
    assert!(narinfo_head.starts_with("HTTP/1.1 200 OK\r\n"), "{narinfo_head}");
    let narinfo_text = String::from_utf8(narinfo_body).unwrap();
    let sig_line = narinfo_text.lines().find_map(|line| line.strip_prefix("Sig: ")).unwrap();
    let expected_fingerprint = features::nix_cache::narinfo_fingerprint(
        &store_path,
        &nar_sha256,
        database::types::PositiveBigint::try_from(i64::try_from(raw_nar.len()).unwrap()).unwrap(),
        &database::types::nix_cache::NixReferences::empty(),
    );
    assert_eq!(
        features::nix_cache::verify_nix_signature(&public_key, &expected_fingerprint, sig_line),
        Ok(())
    );

    let url_line = narinfo_text.lines().find_map(|line| line.strip_prefix("URL: ")).unwrap();
    let (nar_head, nar_body) = http_get_raw(cache_addr, &format!("/cache/main/{url_line}")).await;
    assert!(nar_head.starts_with("HTTP/1.1 200 OK\r\n"), "{nar_head}");
    assert_eq!(sha256(&nar_body), file_sha256);
    assert_eq!(zstd::stream::decode_all(nar_body.as_slice()).unwrap(), raw_nar);

    let (missing_head, _) =
        http_get_raw(cache_addr, "/cache/main/00000000000000000000000000000000.narinfo").await;
    assert!(missing_head.starts_with("HTTP/1.1 404 Not Found\r\n"), "{missing_head}");

    booted.terminate().await.well();
}

struct NixEnv {
    path_env: String,
    home: String,
    conf_dir: String,
    state_dir: String,
    log_dir: String,
    xdg_cache: String,
    xdg_config: String,
}

impl NixEnv {
    fn new(root: &std::path::Path) -> Self {
        let home = root.join("home");
        let conf_dir = root.join("nix-conf");
        let state_dir = root.join("nix-state");
        let log_dir = root.join("nix-log");
        let xdg_cache = root.join("xdg-cache");
        let xdg_config = root.join("xdg-config");
        for dir in [&home, &conf_dir, &state_dir, &log_dir, &xdg_cache, &xdg_config] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(
            conf_dir.join("nix.conf"),
            concat!(
                "substituters =\n",
                "extra-substituters =\n",
                "trusted-public-keys =\n",
                "extra-trusted-public-keys =\n",
            ),
        )
        .unwrap();
        Self {
            path_env: host_path_env(),
            home: home.to_str().unwrap().to_owned(),
            conf_dir: conf_dir.to_str().unwrap().to_owned(),
            state_dir: state_dir.to_str().unwrap().to_owned(),
            log_dir: log_dir.to_str().unwrap().to_owned(),
            xdg_cache: xdg_cache.to_str().unwrap().to_owned(),
            xdg_config: xdg_config.to_str().unwrap().to_owned(),
        }
    }

    fn apply(&self, cmd: &mut tokio::process::Command) {
        cmd.env("PATH", &self.path_env)
            .env("HOME", &self.home)
            .env("NIX_CONF_DIR", &self.conf_dir)
            .env("NIX_STATE_DIR", &self.state_dir)
            .env("NIX_LOG_DIR", &self.log_dir)
            .env("XDG_CACHE_HOME", &self.xdg_cache)
            .env("XDG_CONFIG_HOME", &self.xdg_config)
            .env("NIX_USER_CONF_FILES", "")
            .env("NIX_CONFIG", NIX_CONFIG_WITHOUT_SUBSTITUTERS);
    }
}

async fn dump_nar_for_dir(
    dir: &std::path::Path,
    env: &NixEnv,
) -> (database::types::Sha256Digest, usize) {
    let mut cmd = tokio::process::Command::new("nix-store");
    env.apply(&mut cmd);
    cmd.args(["--dump", dir.to_str().unwrap()]);
    let output = tokio::time::timeout(crate::WAIT_MAX, cmd.output()).await.unwrap().unwrap();
    assert!(
        output.status.success(),
        "nix-store --dump failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    (sha256(&output.stdout), output.stdout.len())
}

async fn seed_local_nix_store(
    src_store: &std::path::Path,
    env: &NixEnv,
) -> database::types::Sha256Digest {
    let store_dir = src_store.join("nix").join("store");
    let leaf_dir = store_dir.join(LEAF_PATH.strip_prefix("/nix/store/").unwrap());
    let dedup_dir = store_dir.join(DEDUP_PATH.strip_prefix("/nix/store/").unwrap());
    let root_dir = store_dir.join(ROOT_PATH.strip_prefix("/nix/store/").unwrap());
    for dir in [&leaf_dir, &dedup_dir, &root_dir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(leaf_dir.join("data.txt"), b"leaf payload\n").unwrap();
    std::fs::write(dedup_dir.join("data.txt"), b"leaf payload\n").unwrap();
    std::fs::write(root_dir.join("ref.txt"), format!("refs {LEAF_PATH}\n")).unwrap();

    let (leaf_hash, leaf_size) = dump_nar_for_dir(&leaf_dir, env).await;
    let (dedup_hash, dedup_size) = dump_nar_for_dir(&dedup_dir, env).await;
    let (root_hash, root_size) = dump_nar_for_dir(&root_dir, env).await;
    assert_eq!(leaf_hash, dedup_hash);
    assert_eq!(leaf_size, dedup_size);

    let leaf_hex = database::types::nix_cache::encode_hex_sha256(&leaf_hash);
    let dedup_hex = database::types::nix_cache::encode_hex_sha256(&dedup_hash);
    let root_hex = database::types::nix_cache::encode_hex_sha256(&root_hash);
    let registration = format!(
        "{LEAF_PATH}\n{leaf_hex}\n{leaf_size}\n\n0\n\
         {DEDUP_PATH}\n{dedup_hex}\n{dedup_size}\n\n0\n\
         {ROOT_PATH}\n{root_hex}\n{root_size}\n\n1\n{LEAF_PATH}\n"
    );

    let store_uri = format!("local?root={}", src_store.to_str().unwrap());
    let mut cmd = tokio::process::Command::new("nix-store");
    env.apply(&mut cmd);
    cmd.args(["--store", &store_uri, "--register-validity", "--reregister", "--hash-given"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(registration.as_bytes()).await.unwrap();
    drop(stdin);
    let output =
        tokio::time::timeout(crate::WAIT_MAX, child.wait_with_output()).await.unwrap().unwrap();
    assert!(
        output.status.success(),
        "register-validity failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    root_hash
}

async fn run_admin_cache(
    cli_dir: &std::path::Path,
    database_url: &str,
    cache_dir: &str,
    store_uri: &str,
    env: &NixEnv,
    args: &[&str],
) -> String {
    let mut cmd = crate::binary(
        cli_dir,
        &[
            ("GRPC_SOCKET", "127.0.0.1:0"),
            ("REST_SOCKET", "127.0.0.1:0"),
            crate::MCP_SOCKET,
            crate::ADMIN_SOCKET,
            crate::ADMIN_SLOTS,
            crate::ERROR_FLOOR,
            crate::TRUSTED,
            crate::RELYING_PARTY_ID,
            crate::ORIGIN,
            ("DATABASE_URL", database_url),
            ("CACHE_DIR", cache_dir),
            ("NIX_REMOTE", store_uri),
            crate::SENSITIVE,
            crate::REGULAR,
            crate::TOTP,
            crate::ADMIN_LOG,
            crate::BLIND_INDEX,
            crate::LOG,
            crate::VERSION,
            crate::COMMIT,
            crate::DRAIN,
            crate::MIGRATE_WAIT,
        ],
    );
    env.apply(&mut cmd);
    cmd.args(["admin", "cache"]).args(args);
    let output = tokio::time::timeout(crate::WAIT_MAX, cmd.output()).await.unwrap().unwrap();
    assert!(
        output.status.success(),
        "admin cache {args:?} failed ({}): {}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

async fn run_nix_build(
    dst_store: &std::path::Path,
    substituter: &str,
    public_key: &str,
    store_path: &str,
    env: &NixEnv,
) -> std::process::Output {
    std::fs::create_dir_all(dst_store).unwrap();
    let store_uri = format!("local?root={}", dst_store.to_str().unwrap());
    let mut cmd = tokio::process::Command::new("nix");
    env.apply(&mut cmd);
    cmd.args([
        "--extra-experimental-features",
        "nix-command",
        "build",
        "--store",
        &store_uri,
        "--substituters",
        substituter,
        "--trusted-public-keys",
        public_key,
        "--option",
        "substitute",
        "true",
        "--option",
        "require-sigs",
        "true",
        "--option",
        "download-attempts",
        "5",
        "--option",
        "narinfo-cache-negative-ttl",
        "0",
        "--option",
        "narinfo-cache-positive-ttl",
        "0",
        "--no-link",
        store_path,
    ]);
    tokio::time::timeout(crate::WAIT_MAX, cmd.output()).await.unwrap().unwrap()
}

async fn spawn_narinfo_tamper_proxy(
    upstream: std::net::SocketAddr,
) -> (
    std::net::SocketAddr,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let tampered_count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = std::sync::Arc::clone(&tampered_count);
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let counter = std::sync::Arc::clone(&counter);
            tokio::spawn(async move {
                let mut req_buf = Vec::new();
                let mut chunk = [0_u8; 1024];
                loop {
                    let Ok(read) = client.read(&mut chunk).await else {
                        return;
                    };
                    if read == 0 {
                        return;
                    }
                    req_buf.extend_from_slice(&chunk[..read]);
                    if req_buf.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                let head_text = String::from_utf8_lossy(&req_buf);
                let Some(request_line) = head_text.lines().next() else {
                    return;
                };
                let parts: Vec<&str> = request_line.split_whitespace().collect();
                if parts.len() < 2 {
                    return;
                }
                let method = parts[0];
                let target = parts[1];
                let forward = format!(
                    "{method} {target} HTTP/1.1\r\nHost: garimpo\r\nConnection: close\r\n\r\n"
                );
                let Ok(mut backend) = tokio::net::TcpStream::connect(upstream).await else {
                    return;
                };
                if backend.write_all(forward.as_bytes()).await.is_err() {
                    return;
                }
                let mut raw_resp = Vec::new();
                if backend.read_to_end(&mut raw_resp).await.is_err() {
                    return;
                }
                let Some(split) = raw_resp.windows(4).position(|window| window == b"\r\n\r\n")
                else {
                    return;
                };
                let resp_head = String::from_utf8_lossy(&raw_resp[..split]);
                let resp_body = &raw_resp[split + 4..];
                if target.ends_with(".narinfo") && resp_head.starts_with("HTTP/1.1 200") {
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let body_text = String::from_utf8_lossy(resp_body);
                    let mut tampered = String::with_capacity(body_text.len() + 4);
                    for line in body_text.lines() {
                        if let Some(size_str) = line.strip_prefix("NarSize: ")
                            && let Ok(size) = size_str.parse::<u64>()
                        {
                            writeln!(tampered, "NarSize: {}", size + 1).unwrap();
                        } else {
                            tampered.push_str(line);
                            tampered.push('\n');
                        }
                    }
                    let mut new_head = String::new();
                    for line in resp_head.lines() {
                        if line.to_ascii_lowercase().starts_with("content-length:") {
                            write!(new_head, "content-length: {}\r\n", tampered.len()).unwrap();
                        } else if !line.to_ascii_lowercase().starts_with("connection:") {
                            new_head.push_str(line);
                            new_head.push_str("\r\n");
                        }
                    }
                    new_head.push_str("connection: close\r\n\r\n");
                    drop(client.write_all(new_head.as_bytes()).await);
                    if method != "HEAD" {
                        drop(client.write_all(tampered.as_bytes()).await);
                    }
                } else {
                    drop(client.write_all(&raw_resp).await);
                }
            });
        }
    });
    (addr, tampered_count, task)
}

async fn spawn_nar_cutting_proxy(
    upstream: std::net::SocketAddr,
) -> (
    std::net::SocketAddr,
    std::sync::Arc<std::sync::Mutex<Vec<(String, Option<String>)>>>,
    tokio::task::JoinHandle<()>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let nar_requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&nar_requests);
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let seen = std::sync::Arc::clone(&seen);
            tokio::spawn(async move {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    if !matches!(client.read_buf(&mut request).await, Ok(read) if read > 0) {
                        return;
                    }
                }
                let request = String::from_utf8(request).unwrap();
                let mut lines = request.lines();
                let request_line = lines.next().unwrap();
                let range = lines
                    .filter_map(|line| line.split_once(": "))
                    .find(|(name, _)| name.eq_ignore_ascii_case("range"))
                    .map(|(_, value)| value.to_owned());
                let mut forward =
                    format!("{request_line}\r\nHost: garimpo\r\nConnection: close\r\n");
                if let Some(range) = &range {
                    write!(forward, "Range: {range}\r\n").unwrap();
                }
                forward.push_str("\r\n");
                let mut backend = tokio::net::TcpStream::connect(upstream).await.unwrap();
                backend.write_all(forward.as_bytes()).await.unwrap();
                let mut response = Vec::new();
                backend.read_to_end(&mut response).await.unwrap();

                let target = request_line.split(' ').nth(1).unwrap();
                if target.contains("/nar/") {
                    if range.is_none() {
                        let head =
                            response.windows(4).position(|end| end == b"\r\n\r\n").unwrap() + 4;
                        response.truncate(head + (response.len() - head) / 2);
                    }
                    seen.lock().unwrap().push((target.to_owned(), range));
                }
                drop(client.write_all(&response).await);
            });
        }
    });
    (addr, nar_requests, task)
}

#[tokio::test]
async fn nix_build_fetches_imported_closure_handles_404_and_rejects_tampering() {
    let test_database = database::testing::test_database().await;
    let work = WritableCleanupDir::new(crate::directory("cache_nix_e2e"));
    let src_store = work.path().join("src-store");
    let cache_dir = work.path().join("cache-dir");
    let cli_dir = work.path().join("cli-dir");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::create_dir_all(&cli_dir).unwrap();
    let cache_dir_str = cache_dir.to_str().unwrap().to_owned();
    let store_uri = format!("local?root={}", src_store.to_str().unwrap());
    let env = NixEnv::new(work.path());

    let root_nar_sha256 = seed_local_nix_store(&src_store, &env).await;

    std::fs::write(cli_dir.join("cache-key"), CACHE_SECRET_KEY).unwrap();
    std::fs::write(cli_dir.join(".env"), "CACHE_SIGNING_KEY_FILE=cache-key\n").unwrap();
    let import_out = run_admin_cache(
        &cli_dir,
        test_database.url(),
        &cache_dir_str,
        &store_uri,
        &env,
        &["import", "main", ROOT_PATH, DEDUP_PATH],
    )
    .await;
    assert!(import_out.contains("cache: main\n"), "{import_out}");
    assert!(import_out.contains("imported: 3\n"), "{import_out}");
    assert!(import_out.contains("skipped: 0\n"), "{import_out}");
    let public_key =
        import_out.lines().find_map(|line| line.strip_prefix("public_key: ")).unwrap().to_owned();
    assert_eq!(public_key, CACHE_PUBLIC_KEY);
    std::fs::remove_file(cli_dir.join(".env")).unwrap();

    let repeat_out = run_admin_cache(
        &cli_dir,
        test_database.url(),
        &cache_dir_str,
        &store_uri,
        &env,
        &["import", "main", ROOT_PATH],
    )
    .await;
    assert!(repeat_out.contains("imported: 0\n"), "{repeat_out}");
    assert!(repeat_out.contains("skipped: 2\n"), "{repeat_out}");

    let pub_cli = run_admin_cache(
        &cli_dir,
        test_database.url(),
        &cache_dir_str,
        &store_uri,
        &env,
        &["public-key", "main"],
    )
    .await;
    assert_eq!(pub_cli.trim(), public_key);

    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let narinfo_count: i64 =
        client.query_one("SELECT count(*) FROM nix_cache_narinfos", &[]).await.unwrap().get(0);
    let nar_count: i64 =
        client.query_one("SELECT count(*) FROM nix_cache_nars", &[]).await.unwrap().get(0);
    assert_eq!(narinfo_count, 3);
    assert_eq!(nar_count, 2);

    let booted = crate::booted::Booted::start(
        "cache_nix_e2e_server",
        test_database.url(),
        &[("CACHE_SOCKET", "127.0.0.1:0"), ("CACHE_DIR", &cache_dir_str)],
    )
    .await;
    let listening = booted.line("cache listening address=").await;
    let cache_addr = cache_address_from_line(&listening);
    let substituter = format!("http://{cache_addr}/cache/main");

    let dst_good = work.path().join("dst-good");
    let good_out = run_nix_build(&dst_good, &substituter, &public_key, ROOT_PATH, &env).await;
    assert!(
        good_out.status.success(),
        "nix build failed: {}{}",
        String::from_utf8_lossy(&good_out.stdout),
        String::from_utf8_lossy(&good_out.stderr)
    );
    let fetched_leaf = dst_good
        .join("nix")
        .join("store")
        .join(LEAF_PATH.strip_prefix("/nix/store/").unwrap())
        .join("data.txt");
    let fetched_root = dst_good
        .join("nix")
        .join("store")
        .join(ROOT_PATH.strip_prefix("/nix/store/").unwrap())
        .join("ref.txt");
    assert_eq!(std::fs::read_to_string(&fetched_leaf).unwrap(), "leaf payload\n");
    assert_eq!(std::fs::read_to_string(&fetched_root).unwrap(), format!("refs {LEAF_PATH}\n"));

    let (cutting_addr, nar_requests, cutting_task) = spawn_nar_cutting_proxy(cache_addr).await;
    let cutting_sub = format!("http://{cutting_addr}/cache/main");
    let dst_cut = work.path().join("dst-cut");
    let cut_out = run_nix_build(&dst_cut, &cutting_sub, &public_key, ROOT_PATH, &env).await;
    let cut_stderr = String::from_utf8_lossy(&cut_out.stderr);
    assert!(cut_out.status.success(), "nix didn't resume a NAR that was cut: {cut_stderr}");
    let cut_root = dst_cut.join(ROOT_PATH.strip_prefix('/').unwrap()).join("ref.txt");
    assert_eq!(std::fs::read_to_string(&cut_root).unwrap(), format!("refs {LEAF_PATH}\n"));
    let mut nar_requests = std::mem::take(&mut *nar_requests.lock().unwrap());
    nar_requests.sort();
    assert_eq!(nar_requests.len(), 4, "{nar_requests:?}");
    for pair in nar_requests.as_chunks::<2>().0 {
        assert_eq!(pair[0].0, pair[1].0, "{nar_requests:?}");
        assert_eq!(pair[0].1, None, "{nar_requests:?}");
        let resumed = pair[1].1.as_deref().unwrap();
        assert!(resumed.starts_with("bytes=") && resumed.ends_with('-'), "{nar_requests:?}");
        assert_ne!(resumed, "bytes=0-", "{nar_requests:?}");
    }
    cutting_task.abort();

    let dst_wrong_key = work.path().join("dst-wrong-key");
    let wrong_out =
        run_nix_build(&dst_wrong_key, &substituter, WRONG_PUBLIC_KEY, ROOT_PATH, &env).await;
    assert!(!wrong_out.status.success(), "expected nix build to reject untrusted signature");
    let wrong_stderr = String::from_utf8_lossy(&wrong_out.stderr);
    assert!(
        wrong_stderr.contains("signature") || wrong_stderr.contains("trusted"),
        "unexpected stderr for untrusted key: {wrong_stderr}"
    );
    assert!(!dst_wrong_key.join(ROOT_PATH.strip_prefix('/').unwrap()).exists());

    let (missing_head, _) =
        http_get_raw(cache_addr, "/cache/main/00000000000000000000000000000000.narinfo").await;
    assert!(missing_head.starts_with("HTTP/1.1 404 Not Found\r\n"), "{missing_head}");
    let mut missing_cmd = tokio::process::Command::new("nix");
    env.apply(&mut missing_cmd);
    missing_cmd.args([
        "--extra-experimental-features",
        "nix-command",
        "path-info",
        "--store",
        &substituter,
        "--option",
        "substituters",
        "",
        "--option",
        "substitute",
        "false",
        UNKNOWN_PATH,
    ]);
    let missing_out =
        tokio::time::timeout(crate::WAIT_MAX, missing_cmd.output()).await.unwrap().unwrap();
    assert!(!missing_out.status.success());
    let missing_stderr = String::from_utf8_lossy(&missing_out.stderr);
    assert!(
        missing_stderr.contains("is not valid") || missing_stderr.contains("does not exist"),
        "unexpected stderr for 404 path-info: {missing_stderr}"
    );
    assert!(
        !missing_stderr.contains("500") && !missing_stderr.contains("unable to download"),
        "404 must not look like server error: {missing_stderr}"
    );

    let (proxy_addr, tampered_count, proxy_task) = spawn_narinfo_tamper_proxy(cache_addr).await;
    let proxy_sub = format!("http://{proxy_addr}/cache/main");
    let dst_tampered_narinfo = work.path().join("dst-tampered-narinfo");
    let bad_narinfo_out =
        run_nix_build(&dst_tampered_narinfo, &proxy_sub, &public_key, ROOT_PATH, &env).await;
    assert!(!bad_narinfo_out.status.success(), "expected nix build to reject tampered narinfo");
    assert!(
        tampered_count.load(std::sync::atomic::Ordering::SeqCst) > 0,
        "proxy never saw a .narinfo response"
    );
    let bad_narinfo_stderr = String::from_utf8_lossy(&bad_narinfo_out.stderr);
    assert!(
        bad_narinfo_stderr.contains("not signed") || bad_narinfo_stderr.contains("signature"),
        "unexpected stderr for tampered narinfo: {bad_narinfo_stderr}"
    );
    assert!(!dst_tampered_narinfo.join(ROOT_PATH.strip_prefix('/').unwrap()).exists());
    proxy_task.abort();

    let nar_disk_path =
        garimpo::cache::store::LocalNarStore::new(cache_dir).nar_path(&root_nar_sha256);
    let mut nar_bytes = std::fs::read(&nar_disk_path).unwrap();
    let flip_index = nar_bytes.len() / 2;
    nar_bytes[flip_index] ^= 0xff;
    std::fs::write(&nar_disk_path, &nar_bytes).unwrap();
    let dst_tampered_nar = work.path().join("dst-tampered-nar");
    let bad_nar_out =
        run_nix_build(&dst_tampered_nar, &substituter, &public_key, ROOT_PATH, &env).await;
    assert!(!bad_nar_out.status.success(), "expected nix build to reject tampered NAR");
    let bad_nar_stderr = String::from_utf8_lossy(&bad_nar_out.stderr);
    assert!(
        bad_nar_stderr.contains("hash")
            || bad_nar_stderr.contains("zstd")
            || bad_nar_stderr.contains("corrupt")
            || bad_nar_stderr.contains("decompress"),
        "unexpected stderr for tampered NAR: {bad_nar_stderr}"
    );
    assert!(!dst_tampered_nar.join(ROOT_PATH.strip_prefix('/').unwrap()).exists());

    booted.terminate().await.well();
}

fn bearer_request<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

async fn job_log(client: &tokio_postgres::Client, job_id: i64) -> String {
    let chunks = client
        .query("SELECT data::bytea FROM job_log_chunks WHERE job_id = $1 ORDER BY seq", &[&job_id])
        .await
        .unwrap();
    let bytes: Vec<_> = chunks.iter().flat_map(|row| row.get::<_, Vec<u8>>(0)).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

struct PushServer {
    test_database: database::testing::TestDatabase,
    work: WritableCleanupDir,
    env: NixEnv,
    src_store_uri: String,
    booted: crate::booted::Booted,
    substituter: String,
    git_root: std::path::PathBuf,
    control: crate::proto::control_service_client::ControlServiceClient<tonic::transport::Channel>,
    admin_token: String,
    client: tokio_postgres::Client,
    request: crate::proto::TriggerRunRequest,
}

impl PushServer {
    async fn start(name: &str) -> Self {
        let test_database = database::testing::test_database().await;
        let work = WritableCleanupDir::new(crate::directory(&format!("{name}_e2e")));
        let src_store = work.path().join("src-store");
        let cache_dir = work.path().join("cache-dir");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::create_dir_all(work.path().join("cli-dir")).unwrap();
        let src_store_uri = format!("local?root={}", src_store.to_str().unwrap());
        let env = NixEnv::new(work.path());
        seed_local_nix_store(&src_store, &env).await;

        let server_name = format!("{name}_server");
        let granter = crate::admin::run(
            &server_name,
            test_database.url(),
            crate::admin::KEYS,
            "granter@example.com\n",
        )
        .await;
        let operator = crate::admin::run(
            &server_name,
            test_database.url(),
            crate::admin::KEYS,
            "operator@example.com\n",
        )
        .await;
        assert!(granter.status.success(), "{granter:?}");
        assert!(operator.status.success(), "{operator:?}");
        let granter = String::from_utf8(granter.stdout).unwrap();
        let operator = String::from_utf8(operator.stdout).unwrap();

        let flake = work.path().join("flake");
        std::fs::create_dir(&flake).unwrap();
        std::fs::write(
            flake.join("flake.nix"),
            format!(
                r#"{{
                outputs = {{ self }}: {{
                    manifest = builtins.toFile "garimpo-built" (builtins.storePath "{ROOT_PATH}");
                }};
            }}"#
            ),
        )
        .unwrap();

        let key_path = work.path().join("cache-key");
        std::fs::write(&key_path, CACHE_SECRET_KEY).unwrap();
        let booted = crate::booted::Booted::start(
            &server_name,
            test_database.url(),
            &[
                ("CACHE_SOCKET", "127.0.0.1:0"),
                ("CACHE_DIR", cache_dir.to_str().unwrap()),
                ("CACHE_SIGNING_KEY_FILE", key_path.to_str().unwrap()),
            ],
        )
        .await;
        let listening = booted.line("cache listening address=").await;
        let substituter = format!("http://{}/cache/main", cache_address_from_line(&listening));
        let git_root = work.path().join("git");
        let head_sha = crate::worker::create_bare_repo(&git_root, "lorenzolfm", "demo");

        let admin_channel =
            tonic::transport::Endpoint::from_shared(format!("http://{}", booted.admin_address))
                .unwrap()
                .connect()
                .await
                .unwrap();
        let mut admin = crate::admin_proto::admin_service_client::AdminServiceClient::new(
            admin_channel.clone(),
        );
        let granter_token =
            crate::admin::token_after_password_change(&mut admin, "granter@example.com", &granter)
                .await;
        let admin_token = crate::admin::token_after_password_change(
            &mut admin,
            "operator@example.com",
            &operator,
        )
        .await;
        let operator_public_id = crate::admin::shown(&operator, "public id").to_owned();
        for method in [
            "/garimpo.v1.ControlService/CreatePairingToken",
            "/garimpo.v1.ControlService/UpsertProject",
            "/garimpo.v1.ControlService/TriggerRun",
        ] {
            let proof = crate::admin_proto::PasswordProof {
                password: crate::admin::CHANGED_PASSWORD.to_owned(),
                second_factor: Some(crate::admin_proto::password_proof::SecondFactor::None(())),
            };
            let grant = crate::admin_proto::GrantPermissionRequest {
                public_id: operator_public_id.clone(),
                method: method.to_owned(),
                expiry: Some(crate::admin_proto::grant_permission_request::Expiry::Never(())),
                proof: Some(crate::admin_proto::StepUpProof {
                    by: Some(crate::admin_proto::step_up_proof::By::Password(proof)),
                }),
            };
            admin.grant_permission(bearer_request(grant, &granter_token)).await.unwrap();
        }

        let mut control =
            crate::proto::control_service_client::ControlServiceClient::new(admin_channel);
        let project = control
            .upsert_project(bearer_request(
                crate::proto::UpsertProjectRequest {
                    slug: "demo".to_owned(),
                    github_owner: "lorenzolfm".to_owned(),
                    github_repo: "demo".to_owned(),
                    github_repo_id: 7701,
                    installation_id: 7702,
                    visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                    trust_policy: Some(
                        crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                            crate::proto::TrustedAuthorsPolicyInput {
                                trusted_authors: vec!["lorenzolfm".to_owned()],
                                allow_forks: false,
                            },
                        ),
                    ),
                    default_labels: Vec::new(),
                    config_override_toml: None,
                    enabled: true,
                    cache_name: Some("main".to_owned()),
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

        let request = crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Push(
                crate::proto::PushTriggerInput { base_sha: None },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha,
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "build".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                }),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchInput {
                    arch: Some(crate::worker::host_arch()),
                }),
                required_labels: Vec::new(),
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
                reuse_key: None,
            }],
        };

        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        Self {
            test_database,
            work,
            env,
            src_store_uri,
            booted,
            substituter,
            git_root,
            control,
            admin_token,
            client,
            request,
        }
    }

    async fn admin_cache(&self, args: &[&str]) -> String {
        let output = run_admin_cache(
            &self.work.path().join("cli-dir"),
            self.test_database.url(),
            self.work.path().join("cache-dir").to_str().unwrap(),
            &self.src_store_uri,
            &self.env,
            args,
        )
        .await;
        output.trim().to_owned()
    }

    async fn pair(&mut self, state_dir: &std::path::Path) -> std::path::PathBuf {
        std::fs::create_dir_all(state_dir).unwrap();
        let issued = self
            .control
            .create_pairing_token(bearer_request(
                crate::proto::CreatePairingTokenRequest {
                    labels: Vec::new(),
                    ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                    machine_name: None,
                    code_rule: Some(crate::proto::WorkerCodeRule {
                        rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                    }),
                },
                &self.admin_token,
            ))
            .await
            .unwrap()
            .into_inner();
        let token_file = state_dir.join("pairing-token");
        std::fs::write(&token_file, issued.token).unwrap();
        token_file
    }

    async fn push(&mut self, narinfos: i64) -> i64 {
        let state_dir = self.work.path().join("worker-state");
        let token_file = self.pair(&state_dir).await;
        let triggered = self
            .control
            .trigger_run(bearer_request(self.request.clone(), &self.admin_token))
            .await
            .unwrap()
            .into_inner();
        let job_id = triggered.jobs[0].id;
        let (shutdown, mut worker) = crate::worker::spawn_worker(
            &format!("http://{}", self.booted.grpc_address),
            &state_dir,
            Some(token_file),
            &self.git_root,
            vec![
                "nix".to_owned(),
                "--extra-experimental-features".to_owned(),
                "nix-command flakes".to_owned(),
                "build".to_owned(),
                "--offline".to_owned(),
                "--impure".to_owned(),
                "--no-link".to_owned(),
                "--store".to_owned(),
                self.src_store_uri.clone(),
                format!("path:{}#manifest", self.work.path().join("flake").display()),
                DEDUP_PATH.to_owned(),
            ],
        );
        let client = &self.client;
        let uploaded = async {
            loop {
                let row = client
                    .query_one(
                        "SELECT state::text, summary_markdown::text,
                    (SELECT count(*) FROM nix_cache_narinfos)
                 FROM jobs WHERE id = $1",
                        &[&job_id],
                    )
                    .await
                    .unwrap();
                let state: &str = row.get(0);
                assert!(
                    matches!(state, "queued" | "leased" | "running" | "succeeded"),
                    "job {state}: {:?}\n{}",
                    row.get::<_, Option<String>>(1),
                    job_log(client, job_id).await
                );
                let narinfo_count: i64 = row.get(2);
                assert!(narinfo_count <= narinfos);
                if narinfo_count == narinfos {
                    assert_eq!(state, "succeeded");
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        };
        tokio::select! {
            result = &mut worker => panic!("worker exited before upload: {result:?}"),
            result = tokio::time::timeout(crate::WAIT_MAX, uploaded) => {
                result.expect("worker did not upload the build closure");
            },
        }
        shutdown.cancel();
        tokio::time::timeout(crate::WAIT_MAX, worker)
            .await
            .expect("worker did not stop after upload")
            .unwrap()
            .unwrap();
        self.revoke("test-worker").await;

        job_id
    }

    async fn revoke(&mut self, stopped_worker: &str) {
        let request = crate::proto::ListWorkersRequest { limit: None };
        let listed = self.control.list_workers(request).await.unwrap().into_inner();
        let worker = listed.workers.iter().find(|worker| worker.name == stopped_worker).unwrap();
        let request = crate::proto::RevokeWorkerRequest { worker_id: worker.id };
        self.control.revoke_worker(request).await.unwrap();
    }

    async fn built(&self) -> String {
        self.client
            .query_one(
                "SELECT store_path::text FROM nix_cache_narinfos
                 WHERE store_path::text LIKE '%-garimpo-built'",
                &[],
            )
            .await
            .unwrap()
            .get(0)
    }
}

#[tokio::test]
async fn worker_pushes_closure_via_grpc_and_second_store_substitutes_with_zero_builds() {
    let mut server = PushServer::start("cache_worker_push").await;
    server.push(4).await;
    let nar_count: i64 =
        server.client.query_one("SELECT count(*) FROM nix_cache_nars", &[]).await.unwrap().get(0);
    assert_eq!(nar_count, 3);
    let built = server.built().await;
    let public_key = server.admin_cache(&["public-key", "main"]).await;
    assert_eq!(public_key, CACHE_PUBLIC_KEY);

    let dst_store = server.work.path().join("dst-machine");
    std::fs::create_dir_all(&dst_store).unwrap();
    let dst_store_uri = format!("local?root={}", dst_store.to_str().unwrap());
    let mut copy = tokio::process::Command::new("nix");
    server.env.apply(&mut copy);
    copy.args([
        "--extra-experimental-features",
        "nix-command",
        "copy",
        "--from",
        &server.substituter,
        "--to",
        &dst_store_uri,
        "--trusted-public-keys",
        &public_key,
        "--option",
        "require-sigs",
        "true",
        &built,
    ]);
    let copied = tokio::time::timeout(crate::WAIT_MAX, copy.output()).await.unwrap().unwrap();
    assert!(copied.status.success(), "nix copy: {}", String::from_utf8_lossy(&copied.stderr));
    let manifest = built.strip_prefix('/').unwrap();
    assert_eq!(std::fs::read_to_string(dst_store.join(manifest)).unwrap(), ROOT_PATH);
    let fetched_leaf = dst_store
        .join("nix")
        .join("store")
        .join(LEAF_PATH.strip_prefix("/nix/store/").unwrap())
        .join("data.txt");
    let fetched_root = dst_store
        .join("nix")
        .join("store")
        .join(ROOT_PATH.strip_prefix("/nix/store/").unwrap())
        .join("ref.txt");
    assert_eq!(std::fs::read_to_string(&fetched_leaf).unwrap(), "leaf payload\n");
    assert_eq!(std::fs::read_to_string(&fetched_root).unwrap(), format!("refs {LEAF_PATH}\n"));

    let second_store = server.work.path().join("second-worker-store");
    std::fs::create_dir_all(&second_store).unwrap();
    let second_state = server.work.path().join("new-worker");
    let file = server.pair(&second_state).await;
    let mut read_only = server.request.clone();
    read_only.ref_name = "refs/heads/review".to_owned();
    let second_job = server
        .control
        .trigger_run(bearer_request(read_only, &server.admin_token))
        .await
        .unwrap()
        .into_inner()
        .jobs[0]
        .id;
    let (shutdown, mut worker) = crate::worker::spawn_named_worker(
        "second-worker",
        &format!("http://{}", server.booted.grpc_address),
        &second_state,
        Some(file),
        &server.git_root,
        vec![
            "env".to_owned(),
            format!("NIX_CONF_DIR={}", server.env.conf_dir),
            "NIX_USER_CONF_FILES=".to_owned(),
            "nix".to_owned(),
            "--extra-experimental-features".to_owned(),
            "nix-command".to_owned(),
            "build".to_owned(),
            "--no-link".to_owned(),
            "--max-jobs".to_owned(),
            "0".to_owned(),
            "--option".to_owned(),
            "substitute".to_owned(),
            "true".to_owned(),
            "--store".to_owned(),
            format!("local?root={}", second_store.display()),
            built.clone(),
        ],
    );
    let fetched = async {
        loop {
            let row = server
                .client
                .query_one(
                    "SELECT state::text, summary_markdown::text FROM jobs WHERE id = $1",
                    &[&second_job],
                )
                .await
                .unwrap();
            match row.get::<_, &str>(0) {
                "succeeded" => break,
                "queued" | "leased" | "running" => {},
                state => panic!(
                    "second worker {state}: {:?}\n{}",
                    row.get::<_, Option<String>>(1),
                    job_log(&server.client, second_job).await
                ),
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        result = &mut worker => panic!("second worker exited: {result:?}"),
        result = tokio::time::timeout(crate::WAIT_MAX, fetched) => result.unwrap(),
    }
    shutdown.cancel();
    tokio::time::timeout(crate::WAIT_MAX, worker).await.unwrap().unwrap().unwrap();
    assert_eq!(
        std::fs::read_to_string(second_store.join(&LEAF_PATH[1..]).join("data.txt")).unwrap(),
        "leaf payload\n"
    );
    assert_eq!(
        std::fs::read_to_string(second_store.join(&ROOT_PATH[1..]).join("ref.txt")).unwrap(),
        format!("refs {LEAF_PATH}\n")
    );

    assert_eq!(std::fs::read_to_string(second_store.join(manifest)).unwrap(), ROOT_PATH);
    server.booted.terminate().await.well();
}

async fn nix(env: &NixEnv, args: &[&str]) -> std::process::Output {
    let mut command = tokio::process::Command::new("nix");
    env.apply(&mut command);
    command.args(["--extra-experimental-features", "nix-command"]).args(args);
    tokio::time::timeout(crate::WAIT_MAX, command.output()).await.unwrap().unwrap()
}

async fn nix_ok(env: &NixEnv, args: &[&str]) -> String {
    let output = nix(env, args).await;
    assert!(output.status.success(), "nix {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[tokio::test]
async fn worker_leaves_signed_paths_upstream_and_a_second_store_reads_both_caches() {
    let mut server = PushServer::start("cache_upstream").await;
    let upstream_key = server.work.path().join("upstream-key");
    let forged_key = server.work.path().join("forged-key");
    let upstream_public = generate_key(&server.env, &upstream_key, "upstream-1").await;
    generate_key(&server.env, &forged_key, "upstream-1").await;
    for (key, path) in [(&upstream_key, LEAF_PATH), (&forged_key, DEDUP_PATH)] {
        let key = key.to_str().unwrap();
        let store = &server.src_store_uri;
        nix_ok(&server.env, &["store", "sign", "--store", store, "--key-file", key, path]).await;
    }
    let upstream = format!("file://{}", server.work.path().join("upstream").display());
    let copy =
        ["copy", "--no-check-sigs", "--from", &server.src_store_uri, "--to", &upstream, LEAF_PATH];
    nix_ok(&server.env, &copy).await;
    assert_eq!(
        server.admin_cache(&["upstream", "main"]).await,
        "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY="
    );
    assert_eq!(server.admin_cache(&["upstream", "main", &upstream_public]).await, upstream_public);

    let job_id = server.push(3).await;
    let stored: Vec<String> = server
        .client
        .query("SELECT store_path::text FROM nix_cache_narinfos ORDER BY 1", &[])
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect();
    let built = server.built().await;
    let mut expected = vec![ROOT_PATH.to_owned(), DEDUP_PATH.to_owned(), built.clone()];
    expected.sort();
    assert_eq!(stored, expected);
    let (_, leaf_bytes) =
        dump_nar_for_dir(&server.work.path().join("src-store").join(&LEAF_PATH[1..]), &server.env)
            .await;
    let log = job_log(&server.client, job_id).await;
    let left = format!(
        "[garimpo-worker] left 1 of 4 closure paths ({leaf_bytes} bytes unpacked) to the \
         upstream caches that sign them\n"
    );
    assert!(log.contains(&left), "{log}");

    let alone = run_nix_build(
        &server.work.path().join("garimpo-only"),
        &server.substituter,
        CACHE_PUBLIC_KEY,
        &built,
        &server.env,
    )
    .await;
    assert!(!alone.status.success());
    let second = server.work.path().join("both-caches");
    let fetched = run_nix_build(
        &second,
        &format!("{} {upstream}", server.substituter),
        &format!("{CACHE_PUBLIC_KEY} {upstream_public}"),
        &built,
        &server.env,
    )
    .await;
    assert!(fetched.status.success(), "{}", String::from_utf8_lossy(&fetched.stderr));
    assert_eq!(
        std::fs::read_to_string(second.join(&LEAF_PATH[1..]).join("data.txt")).unwrap(),
        "leaf payload\n"
    );
    assert_eq!(
        std::fs::read_to_string(second.join(&ROOT_PATH[1..]).join("ref.txt")).unwrap(),
        format!("refs {LEAF_PATH}\n")
    );
    server.booted.terminate().await.well();
}

async fn generate_key(env: &NixEnv, file: &std::path::Path, name: &str) -> String {
    std::fs::write(file, nix_ok(env, &["key", "generate-secret", "--key-name", name]).await)
        .unwrap();
    let mut to_public = tokio::process::Command::new("nix");
    env.apply(&mut to_public);
    to_public
        .args(["--extra-experimental-features", "nix-command", "key", "convert-secret-to-public"])
        .stdin(std::fs::File::open(file).unwrap());
    let public = String::from_utf8(to_public.output().await.unwrap().stdout).unwrap();
    public.trim().to_owned()
}

impl PushServer {
    async fn publish(&self, installables: &[&str]) -> (Result<(), String>, String) {
        let mut words = vec!["--server".to_owned(), format!("http://{}", self.booted.grpc_address)];
        words.extend(installables.iter().map(|&path| path.to_owned()));
        let args = garimpo_worker::publish::PublishArgs::parse(&words).unwrap();
        let env = [
            ("PATH", &self.env.path_env),
            ("HOME", &self.env.home),
            ("NIX_CONF_DIR", &self.env.conf_dir),
            ("NIX_STATE_DIR", &self.env.state_dir),
            ("XDG_CACHE_HOME", &self.env.xdg_cache),
            ("NIX_REMOTE", &self.src_store_uri),
        ];
        let host = garimpo_worker::publish::Host {
            machine: "desktop".to_owned(),
            cwd: self.work.path().to_path_buf(),
            state: self.work.path().to_path_buf(),
            env: env.map(|(key, value)| (key.to_owned(), value.clone())).to_vec(),
        };
        let shutdown = tokio_util::sync::CancellationToken::new();
        let mut out = Vec::new();
        let published = garimpo_worker::publish::publish(&args, &host, &shutdown, &mut out).await;
        (published.map_err(|error| error.to_string()), String::from_utf8(out).unwrap())
    }

    async fn fetch(&mut self, worker: &str, branch: &str, store: &str) -> (String, String) {
        let state_dir = self.work.path().join(worker);
        let token_file = self.pair(&state_dir).await;
        let mut request = self.request.clone();
        request.ref_name = format!("refs/heads/{branch}");
        let job = self
            .control
            .trigger_run(bearer_request(request, &self.admin_token))
            .await
            .unwrap()
            .into_inner()
            .jobs[0]
            .id;
        let store = self.work.path().join(store);
        std::fs::create_dir_all(&store).unwrap();
        let command = [
            "nix",
            "--extra-experimental-features",
            "nix-command",
            "build",
            "--no-link",
            "--max-jobs",
            "0",
            "--option",
            "substitute",
            "true",
            "--store",
            &format!("local?root={}", store.display()),
            ROOT_PATH,
        ];
        let (shutdown, handle) = crate::worker::spawn_named_worker(
            worker,
            &format!("http://{}", self.booted.grpc_address),
            &state_dir,
            Some(token_file),
            &self.git_root,
            command.map(str::to_owned).to_vec(),
        );
        let ended = async {
            loop {
                let query = "SELECT state::text FROM jobs WHERE id = $1";
                let state: String = self.client.query_one(query, &[&job]).await.unwrap().get(0);
                if !matches!(state.as_str(), "queued" | "leased" | "running") {
                    return state;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        };
        let state = tokio::time::timeout(crate::WAIT_MAX, ended).await.unwrap();
        shutdown.cancel();
        tokio::time::timeout(crate::WAIT_MAX, handle).await.unwrap().unwrap().unwrap();
        self.revoke(worker).await;
        (state, job_log(&self.client, job).await)
    }
}

#[tokio::test]
async fn ci_downloads_what_a_machine_built_and_says_so_until_the_machine_is_revoked() {
    let mut server = PushServer::start("cache_machine").await;
    let secret = server.work.path().join("desktop-key");
    let public = generate_key(&server.env, &secret, "desktop-1").await;
    for path in [LEAF_PATH, ROOT_PATH] {
        let key = secret.to_str().unwrap();
        let store = &server.src_store_uri;
        nix_ok(&server.env, &["store", "sign", "--store", store, "--key-file", key, path]).await;
    }
    let (refused, _) = server.publish(&[ROOT_PATH]).await;
    assert!(refused.unwrap_err().contains("not registered"));

    let added = server.admin_cache(&["machine", "add", "desktop", &public]).await;
    assert_eq!(added, format!("desktop may publish builds signed by {public}"));
    let listed = server.admin_cache(&["machine", "list"]).await;
    assert_eq!(listed, format!("desktop state=active key={public}"));
    let (published, out) = server.publish(&[ROOT_PATH, DEDUP_PATH]).await;
    published.unwrap();
    assert!(out.contains("left out 1 store paths that `desktop-1` did not sign"), "{out}");
    assert!(out.contains(DEDUP_PATH), "{out}");
    assert!(out.contains("published 2 new store paths"), "{out}");
    let (published, out) = server.publish(&[ROOT_PATH]).await;
    published.unwrap();
    assert!(out.contains("published 0 new store paths"), "{out}");
    assert!(out.contains("garimpo already had 2"), "{out}");

    let (state, log) = server.fetch("reviewer", "review", "ci-store").await;
    assert_eq!(state, "succeeded", "{log}");
    assert!(log.contains("may download Nix builds that these machines made"), "{log}");
    let origin = format!(
        "machine `desktop` built 2 of this job's Nix store paths, not CI:\n  {LEAF_PATH}\n  \
         {ROOT_PATH}\n"
    );
    assert!(log.contains(&origin), "{log}");
    assert_eq!(
        std::fs::read_to_string(
            server.work.path().join("ci-store").join(&ROOT_PATH[1..]).join("ref.txt")
        )
        .unwrap(),
        format!("refs {LEAF_PATH}\n")
    );
    let (state, log) = server.fetch("main-runner", "main", "ci-store").await;
    assert_eq!(state, "succeeded", "{log}");
    assert!(log.contains("kept 2 of 2 closure paths out of cache `main`"), "{log}");
    let narinfos = "SELECT count(*) FROM nix_cache_narinfos";
    let stored: i64 = server.client.query_one(narinfos, &[]).await.unwrap().get(0);
    assert_eq!(stored, 0);

    assert_eq!(server.admin_cache(&["machine", "revoke", "desktop"]).await, "revoked desktop");
    let (refused, _) = server.publish(&[ROOT_PATH]).await;
    assert!(refused.unwrap_err().contains("revoked"));
    let (state, log) = server.fetch("stale", "review", "ci-store").await;
    assert_eq!(state, "failed", "{log}");
    assert!(log.contains("contain Nix builds of a machine that was revoked (`desktop`)"), "{log}");
    let (state, log) = server.fetch("fresh", "review", "empty-store").await;
    assert_eq!(state, "failed", "{log}");
    assert!(!log.contains("desktop"), "{log}");
    server.booted.terminate().await.well();
}
