use base64::Engine as _;
use http_body_util::BodyExt as _;

type ControlClient =
    crate::proto::control_service_client::ControlServiceClient<tonic::transport::Channel>;
type WorkerClient =
    crate::proto::worker_service_client::WorkerServiceClient<tonic::transport::Channel>;

const WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const WEBHOOK_SECRET: &str = "test-github-webhook-secret-value";
const REPO_ID: i64 = 424_242;
const INSTALLATION_ID: i64 = 777_888;
const APP_ID: i64 = 123_456;
const DETAILS_BASE: &str = "https://garimpo.tail174781.ts.net";

const TEST_PKCS1_BODY: &str = concat!(
    "MIIEowIBAAKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ5",
    "6uYBxto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wdd",
    "kIox2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yF",
    "DAFIIh3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4TH",
    "qDyL9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3",
    "fXUip0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQABAoIBABf0x7niVyqn/spT",
    "q3XbuUZJtL72bOCUaYKXHXVAHsHtXzzUBhrlmxANvOC7DZwcQM4sRhCM4nxBqLDo",
    "00BDZ9GukyHaKsaPY4VitccIZn25TKdKtFBHq4J0qtszQnDqLT3IVOy9u3FTMnFf",
    "ILhX/5oGgvcdhlmHgMIgMZ7cmA4yYwz7oa0ogXjtbFYp/edh5kEqcai7pNt8h/M4",
    "ZmOu0bnwf5ucHxtK5WvkywZzh63bru3M0+XNuJ2tkLb96zvTkqcAqylX3cQu6g3O",
    "ztClFMcZJoxOD5S4qIpzJ72P4ahwMklS3xKnUQngC2LQksP/ubznaEI+dYTBlyLh",
    "2sQ7KsECgYEA6wz35Qo9S4nbezstJT+GR7MVWRccF4MPPQElwbSAnP/dJnx7XuCX",
    "gQ+62ark0ZPnFINkc9MtXxZD1xO+BgFbZBHnFhCPQFPVioAhWOqp64OA/H3ZRsOn",
    "7yIgPLqzUq2bzvarq9ygtQc4LbDxUcajtzbv3BaqAtIpeRY22YLc7w8CgYEAwHmO",
    "L/K37Gqlie1Pa6WkTn0thPWyedPu4TbeZF+1gjkRfVeQlM50eCITH2wwzska9Mqe",
    "1ncSrcGhwN5VGNX5Nve2jLBFRDl0CjdpUl+3V6RzViReJd9RPdiU+IOghyQGXnAr",
    "sERR1/qfPbIXqqLc0v6Z4EEYvbbBKOGS8dEkAokCgYAh7qRWz0yb/BHQT3Gr/+it",
    "rx+01c47YrMvdlvyA9HRWGqfpLbWsouMmS27QJ151+UzI+i7g8/3+yneAb6b9VQx",
    "NRhsKgXUHoYkUWz+/hl7o2dai/xy58n1jrKisb0zgVaN4TRVQit9Fsa4aePcj1WR",
    "HIAyAJ+Yeqh8D4XpjqfAZwKBgQCR55NxpXznKrDyLYLXB2nWVe37rITu9UlQUFel",
    "nyfo33nymj5vj1Ga/7mfSFR3bNuSVUazLPBr5yzHF8NKYGna0U0AuV7IqQTd+cNN",
    "PmGtfmwwEMGN1Aux5kyHVsCJsTViwYVcyW2BW+r6ydZG886R446iALbQmYkzhEvw",
    "I6o4gQKBgH6mGwLYH0ri8WNrOwlGp1yZKR1Yh49nDcWbgB3vWeqHgpnqm0d2Tme9",
    "gHMD4cnG+pdSSXpZHVLyuy2tIzPbtzotLfnB739WS+IH/kJvw/3sMSYtsA40q05t",
    "0XeOVQY63S8dsNCZuRLu5H6f1AquwhM+Ht62I2QyPsaLvSQVFPK4",
);

const TEST_PUB_PKCS1_DER_B64: &str = concat!(
    "MIIBCgKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ56uYB",
    "xto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wddkIox",
    "2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yFDAFI",
    "Ih3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4THqDyL",
    "9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3fXUi",
    "p0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQAB",
);

fn test_private_key() -> garimpo::github::AppPrivateKey {
    let pem = format!(
        "-----BEGIN {}-----\n{}\n-----END {}-----\n",
        "RSA PRIVATE KEY", TEST_PKCS1_BODY, "RSA PRIVATE KEY"
    );
    garimpo::github::AppPrivateKey::from_pem(&pem).unwrap()
}

fn sign_webhook(secret: &str, body: &[u8]) -> String {
    format!("sha256={}", crate::testing::hmac_sha256_hex(secret, body))
}

fn bearer_request<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

async fn send_http(
    addr: std::net::SocketAddr,
    method: http::Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (http::StatusCode, Vec<u8>) {
    let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let io = hyper_util::rt::TokioIo::new(tcp);
    let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await.unwrap();
    let driver = tokio::spawn(async move {
        drop(conn.await);
    });
    let mut builder = http::Request::builder()
        .method(method)
        .uri(path)
        .header(http::header::HOST, addr.to_string())
        .header(http::header::CONTENT_TYPE, "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(http_body_util::Full::new(bytes::Bytes::from(body))).unwrap();
    let response = sender.send_request(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    driver.abort();
    (status, bytes)
}

#[derive(Debug, Clone)]
struct RecordedRequest {
    method: String,
    path: String,
    auth: String,
    body: serde_json::Value,
}

#[derive(Debug, Clone)]
struct MockGithubRepo {
    id: i64,
    owner: String,
    name: String,
    installation_id: i64,
    private: bool,
    default_branch: String,
    archived: bool,
}

struct MockGithubState {
    queued_response: tokio::sync::Mutex<()>,
    in_progress_response: tokio::sync::Mutex<()>,
    requests: tokio::sync::Mutex<Vec<RecordedRequest>>,
    installations: tokio::sync::Mutex<std::collections::BTreeMap<String, i64>>,
    repos: tokio::sync::Mutex<std::collections::BTreeMap<String, MockGithubRepo>>,
    files: tokio::sync::Mutex<std::collections::BTreeMap<(String, String, String), String>>,
    stale_installations:
        tokio::sync::Mutex<std::collections::BTreeMap<i64, axum::http::StatusCode>>,
    fail_installation_lookup: std::sync::atomic::AtomicBool,
    rate_limit_repo_lookup: std::sync::atomic::AtomicBool,
    token_per_installation: std::sync::atomic::AtomicBool,
    fail_first_check_run_create: std::sync::atomic::AtomicBool,
    fail_first_clone_token: std::sync::atomic::AtomicBool,
    fail_first_in_progress: std::sync::atomic::AtomicBool,
    next_check_run_id: std::sync::atomic::AtomicI64,
    verifier: ring::signature::UnparsedPublicKey<Vec<u8>>,
}

impl MockGithubState {
    fn new(fail_first_create: bool) -> std::sync::Arc<Self> {
        let pub_der =
            base64::engine::general_purpose::STANDARD.decode(TEST_PUB_PKCS1_DER_B64).unwrap();
        let verifier = ring::signature::UnparsedPublicKey::new(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            pub_der,
        );
        std::sync::Arc::new(Self {
            queued_response: tokio::sync::Mutex::new(()),
            in_progress_response: tokio::sync::Mutex::new(()),
            requests: tokio::sync::Mutex::new(Vec::new()),
            installations: tokio::sync::Mutex::new(std::collections::BTreeMap::new()),
            repos: tokio::sync::Mutex::new(std::collections::BTreeMap::new()),
            files: tokio::sync::Mutex::new(std::collections::BTreeMap::new()),
            stale_installations: tokio::sync::Mutex::new(std::collections::BTreeMap::new()),
            fail_installation_lookup: std::sync::atomic::AtomicBool::new(false),
            rate_limit_repo_lookup: std::sync::atomic::AtomicBool::new(false),
            token_per_installation: std::sync::atomic::AtomicBool::new(false),
            fail_first_check_run_create: std::sync::atomic::AtomicBool::new(fail_first_create),
            fail_first_clone_token: std::sync::atomic::AtomicBool::new(false),
            fail_first_in_progress: std::sync::atomic::AtomicBool::new(false),
            next_check_run_id: std::sync::atomic::AtomicI64::new(9000),
            verifier,
        })
    }

    fn verify_jwt(&self, auth_header: &str) {
        let token = auth_header.strip_prefix("Bearer ").expect("Bearer JWT");
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3, "JWT must have 3 segments");
        let signing_input = format!("{}.{}", parts[0], parts[1]);
        let signature = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        self.verifier.verify(signing_input.as_bytes(), &signature).expect("valid RS256 JWT");
    }

    async fn recorded(&self) -> Vec<RecordedRequest> {
        self.requests.lock().await.clone()
    }
}

async fn start_mock_github(
    state: std::sync::Arc<MockGithubState>,
) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let app = axum::Router::new().fallback(mock_github_handler).with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        drop(axum::serve(listener, app).await);
    });
    (addr, handle)
}

async fn mock_github_handler(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<MockGithubState>>,
    method: axum::http::Method,
    uri: axum::http::Uri,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> axum::response::Response {
    use axum::response::IntoResponse as _;

    let path = uri.path().to_owned();
    let auth = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap_or(serde_json::json!({}));
    state.requests.lock().await.push(RecordedRequest {
        method: method.as_str().to_owned(),
        path: path.clone(),
        auth: auth.clone(),
        body: parsed.clone(),
    });

    if method == axum::http::Method::GET
        && let Some(rest) = path.strip_prefix("/repos/")
        && let Some((repo_part, file_path)) = rest.split_once("/contents/")
    {
        let git_ref =
            uri.query().and_then(|query| query.strip_prefix("ref=")).unwrap_or("main").to_owned();
        let key = (repo_part.to_ascii_lowercase(), file_path.to_owned(), git_ref);
        return match state.files.lock().await.get(&key).cloned() {
            Some(contents) => (axum::http::StatusCode::OK, contents).into_response(),
            None => (
                axum::http::StatusCode::NOT_FOUND,
                axum::Json(serde_json::json!({ "message": "Not Found" })),
            )
                .into_response(),
        };
    }

    if method == axum::http::Method::GET && path == "/app/installations" {
        state.verify_jwt(&auth);
        let mut ids = std::collections::BTreeSet::new();
        for &id in state.installations.lock().await.values() {
            ids.insert(id);
        }
        for repo in state.repos.lock().await.values() {
            ids.insert(repo.installation_id);
        }
        let body: Vec<serde_json::Value> =
            ids.into_iter().map(|id| serde_json::json!({ "id": id })).collect();
        return (axum::http::StatusCode::OK, axum::Json(serde_json::Value::Array(body)))
            .into_response();
    }

    if method == axum::http::Method::GET && path == "/installation/repositories" {
        let inst_id: Option<i64> =
            auth.strip_prefix("Bearer ghs_metadata_token_inst_").and_then(|raw| raw.parse().ok());
        let Some(inst_id) = inst_id else {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                axum::Json(serde_json::json!({ "message": "expected metadata token" })),
            )
                .into_response();
        };
        let matching: Vec<serde_json::Value> = state
            .repos
            .lock()
            .await
            .values()
            .filter(|repo| repo.installation_id == inst_id)
            .map(|repo| {
                serde_json::json!({
                    "id": repo.id,
                    "name": repo.name,
                    "owner": { "login": repo.owner },
                    "private": repo.private,
                    "default_branch": repo.default_branch,
                    "archived": repo.archived,
                })
            })
            .collect();
        return (
            axum::http::StatusCode::OK,
            axum::Json(serde_json::json!({
                "total_count": matching.len(),
                "repositories": matching,
            })),
        )
            .into_response();
    }

    if method == axum::http::Method::GET
        && let Some(repo_path) =
            path.strip_prefix("/repos/").and_then(|rest| rest.strip_suffix("/installation"))
    {
        state.verify_jwt(&auth);
        if state.fail_installation_lookup.load(std::sync::atomic::Ordering::SeqCst) {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "message": "transient GitHub 502" })),
            )
                .into_response();
        }
        let key = repo_path.to_ascii_lowercase();
        let found = match state.installations.lock().await.get(&key).copied() {
            Some(id) => Some(id),
            None => state.repos.lock().await.get(&key).map(|repo| repo.installation_id),
        };
        return match found {
            Some(id) => (axum::http::StatusCode::OK, axum::Json(serde_json::json!({ "id": id })))
                .into_response(),
            None => (
                axum::http::StatusCode::NOT_FOUND,
                axum::Json(serde_json::json!({ "message": "Not Found" })),
            )
                .into_response(),
        };
    }

    if method == axum::http::Method::GET
        && let Some(repo_path) = path.strip_prefix("/repos/")
        && repo_path.matches('/').count() == 1
    {
        let inst_id: Option<i64> =
            auth.strip_prefix("Bearer ghs_metadata_token_inst_").and_then(|raw| raw.parse().ok());
        let Some(inst_id) = inst_id else {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                axum::Json(serde_json::json!({ "message": "expected metadata token" })),
            )
                .into_response();
        };
        if state.rate_limit_repo_lookup.load(std::sync::atomic::Ordering::SeqCst) {
            return (
                axum::http::StatusCode::FORBIDDEN,
                axum::Json(serde_json::json!({ "message": "API rate limit exceeded" })),
            )
                .into_response();
        }
        let key = repo_path.to_ascii_lowercase();
        let found = state
            .repos
            .lock()
            .await
            .get(&key)
            .filter(|repo| repo.installation_id == inst_id)
            .cloned();
        return match found {
            Some(repo) => (
                axum::http::StatusCode::OK,
                axum::Json(serde_json::json!({
                    "id": repo.id,
                    "name": repo.name,
                    "owner": { "login": repo.owner },
                    "private": repo.private,
                    "default_branch": repo.default_branch,
                    "archived": repo.archived,
                })),
            )
                .into_response(),
            None => (
                axum::http::StatusCode::NOT_FOUND,
                axum::Json(serde_json::json!({ "message": "Not Found" })),
            )
                .into_response(),
        };
    }

    if method == axum::http::Method::POST && path.ends_with("/access_tokens") {
        state.verify_jwt(&auth);
        let installation_id: Option<i64> = path
            .strip_prefix("/app/installations/")
            .and_then(|rest| rest.strip_suffix("/access_tokens"))
            .and_then(|raw| raw.parse().ok());
        if let Some(id) = installation_id
            && let Some(stale_status) = state.stale_installations.lock().await.get(&id).copied()
        {
            return (
                stale_status,
                axum::Json(serde_json::json!({ "message": "stale installation" })),
            )
                .into_response();
        }
        if parsed.get("repositories").is_some()
            && state.fail_first_clone_token.swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "message": "transient clone token 502" })),
            )
                .into_response();
        }
        let is_metadata = parsed
            .get("permissions")
            .and_then(|perms| perms.get("metadata"))
            .and_then(serde_json::Value::as_str)
            == Some("read");
        let token = if is_metadata {
            format!("ghs_metadata_token_inst_{}", installation_id.unwrap_or(0))
        } else if state.token_per_installation.load(std::sync::atomic::Ordering::SeqCst) {
            let id = installation_id.unwrap_or(0);
            if parsed.get("repositories").is_some() {
                format!("ghs_clone_token_inst_{id}")
            } else {
                format!("ghs_checks_token_inst_{id}")
            }
        } else if parsed.get("repositories").is_some() {
            "ghs_short_lived_clone_token_ci_read_only".to_owned()
        } else {
            "ghs_installation_checks_write_token".to_owned()
        };
        return (
            axum::http::StatusCode::CREATED,
            axum::Json(serde_json::json!({ "token": token })),
        )
            .into_response();
    }

    if method == axum::http::Method::POST && path.ends_with("/check-runs") {
        if state.token_per_installation.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(
                auth.starts_with("Bearer ghs_checks_token_inst_"),
                "unexpected check-runs auth header: {auth}"
            );
        } else {
            assert_eq!(auth, "Bearer ghs_installation_checks_write_token");
        }
        if state.fail_first_check_run_create.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "message": "transient upstream 502" })),
            )
                .into_response();
        }
        if parsed["status"] == "queued" {
            drop(tokio::time::timeout(WAIT_MAX, state.queued_response.lock()).await.unwrap());
        }
        let id = state.next_check_run_id.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        return (axum::http::StatusCode::CREATED, axum::Json(serde_json::json!({ "id": id })))
            .into_response();
    }

    if method == axum::http::Method::PATCH && path.contains("/check-runs/") {
        if state.token_per_installation.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(
                auth.starts_with("Bearer ghs_checks_token_inst_"),
                "unexpected check-runs auth header: {auth}"
            );
        } else {
            assert_eq!(auth, "Bearer ghs_installation_checks_write_token");
        }
        if parsed["status"] == "in_progress" && parsed["name"] == "garimpo (push) / nix-eval" {
            drop(tokio::time::timeout(WAIT_MAX, state.in_progress_response.lock()).await.unwrap());
        }
        if parsed.get("status").and_then(serde_json::Value::as_str) == Some("in_progress")
            && state.fail_first_in_progress.swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "message": "transient in_progress 502" })),
            )
                .into_response();
        }
        let id: i64 = path.rsplit('/').next().unwrap().parse().unwrap();
        return (axum::http::StatusCode::OK, axum::Json(serde_json::json!({ "id": id })))
            .into_response();
    }

    (
        axum::http::StatusCode::NOT_FOUND,
        axum::Json(serde_json::json!({ "message": "unexpected mock route" })),
    )
        .into_response()
}

fn mock_client(mock_addr: std::net::SocketAddr) -> std::sync::Arc<garimpo::github::Client> {
    std::sync::Arc::new(
        garimpo::github::Client::new(
            database::types::PositiveBigint::try_from(APP_ID).unwrap(),
            test_private_key(),
            format!("http://{mock_addr}").parse().unwrap(),
            DETAILS_BASE.parse().unwrap(),
            None,
        )
        .unwrap(),
    )
}

struct WalkingHarness {
    _test_database: database::testing::TestDatabase,
    public_db: database_runtime::Database,
    github_client: std::sync::Arc<garimpo::github::Client>,
    mock_addr: std::net::SocketAddr,
    webhook_addr: std::net::SocketAddr,
    grpc_url: String,
    mock_state: std::sync::Arc<MockGithubState>,
    _mock_handle: tokio::task::JoinHandle<()>,
    _drain: stop::Drain,
    _tasks: stop::Tasks,
}

impl WalkingHarness {
    async fn start(fail_first_check_create: bool) -> Self {
        Self::start_with_senders(
            fail_first_check_create,
            features::github::TrustedSenders::default_owner(),
        )
        .await
    }

    async fn start_with_senders(
        fail_first_check_create: bool,
        trusted_senders: features::github::TrustedSenders,
    ) -> Self {
        let test_database = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(WAIT_MAX).unwrap();
        let (public_db, _close_public) = database_runtime::Database::build(
            test_database.database_url(),
            database_runtime::PoolOptions::new(
                "test-public",
                std::num::NonZeroU16::new(4).unwrap(),
                wait,
            ),
        );
        let (outbox_db, _close_outbox) = database_runtime::Database::build(
            test_database.database_url(),
            database_runtime::PoolOptions::new(
                "test-outbox",
                std::num::NonZeroU16::new(4).unwrap(),
                wait,
            ),
        );
        let (sessions, _close_sessions) =
            database_runtime::Sessions::new(test_database.database_url());

        let mock_state = MockGithubState::new(fail_first_check_create);
        let (mock_addr, mock_handle) = start_mock_github(std::sync::Arc::clone(&mock_state)).await;

        let github_client = mock_client(mock_addr);

        let cipher = std::sync::Arc::new(seal::testing::cipher());
        let indexes = std::sync::Arc::new(blind_index::testing::indexes());
        let mut watches =
            garimpo::watch::Builder::bounded(crate::testing::STREAMS_MAX, crate::testing::IDLE_MAX);
        let run_watch = watches.hub::<features::ci_watch::RunWatch>();
        let job_logs_watch = watches.hub::<features::ci_watch::JobLogsWatch>();
        let watches = watches.build();

        let cloned = std::sync::Arc::clone(&github_client);
        let minter: std::sync::Arc<dyn features::github::CloneTokenMinter> = cloned;
        let cloned_lister = std::sync::Arc::clone(&github_client);
        let lister: std::sync::Arc<dyn features::github::AccessibleRepoLister> = cloned_lister;
        let app_state = handlers::state::AppState {
            database: public_db.pool(),
            cipher,
            indexes,
            run_watch,
            job_logs_watch,
            clone_token_minter: Some(minter),
            accessible_repo_lister: Some(lister),
            nar_writer: None,
            cache_upload_limiter: std::sync::Arc::new(features::nix_cache::RunUploadLimiter::new()),
            grafana_webhook_secret: None,
            sentinel_config: None,
            sentinel_sweeper: None,
        };
        let webhook_state = handlers::rest::webhook::WebhookState {
            database: public_db.pool(),
            secret: std::sync::Arc::new(WEBHOOK_SECRET.parse().unwrap()),
            trusted_senders: std::sync::Arc::new(trusted_senders),
        };

        let grpc_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let grpc_addr = grpc_listener.local_addr().unwrap();
        let webhook_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let webhook_addr = webhook_listener.local_addr().unwrap();

        let outbox = garimpo::outbox::Outbox::new(garimpo::messages::HANDLERS)
            .unwrap()
            .polling_every(std::time::Duration::from_millis(50));
        let outbox_context = garimpo::outbox::Context {
            database: outbox_db,
            github: Some(std::sync::Arc::clone(&github_client)),
            sentinel: None,
        };

        let mut tasks = stop::Tasks::new();
        let (draining, drain) = stop::Draining::within(&tasks);
        let watch_sessions = sessions.clone();
        let watch_db = public_db.clone();
        tasks.spawn("watch", |stop| garimpo::watch::run(watches, watch_db, watch_sessions, stop));
        tasks.spawn("outbox", |stop| garimpo::outbox::run(outbox, outbox_context, sessions, stop));
        tasks.spawn("gRPC", |stop| {
            crate::serve::grpc(grpc_listener, app_state, draining, stop.closed())
        });
        tasks.spawn("webhook", |stop| {
            crate::serve::webhook(webhook_listener, webhook_state, stop.closed())
        });

        Self {
            _test_database: test_database,
            public_db,
            github_client,
            mock_addr,
            webhook_addr,
            grpc_url: format!("http://{grpc_addr}"),
            mock_state,
            _mock_handle: mock_handle,
            _drain: drain,
            _tasks: tasks,
        }
    }

    async fn register_garimpo_project(&self, control: &mut ControlClient) -> i64 {
        let response = control
            .upsert_project(crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: REPO_ID,
                installation_id: INSTALLATION_ID,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                        crate::proto::TrustedAuthorsPolicyInput {
                            trusted_authors: vec!["lorenzolfm".to_owned()],
                            allow_forks: false,
                        },
                    ),
                ),
                default_labels: vec!["homelab-2".to_owned()],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                mode: None,
                default_branch: None,
            })
            .await
            .unwrap()
            .into_inner();
        response.project.unwrap().id
    }

    async fn count_runs(&self, control: &mut ControlClient, project_id: i64) -> usize {
        control
            .list_runs(crate::proto::ListRunsRequest {
                project_id: Some(project_id),
                limit: Some(50),
                before_id: None,
            })
            .await
            .unwrap()
            .into_inner()
            .runs
            .len()
    }
}

fn push_payload(repo_id: i64, sender: &str, branch: &str, head_sha: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "ref": format!("refs/heads/{branch}"),
        "after": head_sha,
        "deleted": false,
        "repository": {
            "id": repo_id,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "sender": {
            "login": sender
        }
    }))
    .unwrap()
}

fn pr_payload(
    base_repo_id: i64,
    head_repo: &serde_json::Value,
    sender: &str,
    author: &str,
    number: u64,
    head_sha: &str,
    base_sha: &str,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "action": "opened",
        "number": number,
        "pull_request": {
            "number": number,
            "draft": false,
            "user": { "login": author },
            "head": {
                "sha": head_sha,
                "repo": head_repo
            },
            "base": {
                "ref": "main",
                "sha": base_sha,
                "repo": { "id": base_repo_id, "owner": { "login": "lorenzolfm" } }
            }
        },
        "repository": {
            "id": base_repo_id,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "sender": {
            "login": sender
        }
    }))
    .unwrap()
}

#[tokio::test]
async fn webhook_listener_enforces_route_isolation_hmac_dedup_and_fail_closed_trust() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;

    for hidden_path in ["/healthz", "/readyz", "/", "/runs"] {
        let (status, _) =
            send_http(harness.webhook_addr, http::Method::GET, hidden_path, &[], Vec::new()).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND, "{hidden_path}");
    }
    let (status, _) =
        send_http(harness.webhook_addr, http::Method::GET, "/webhooks/github", &[], Vec::new())
            .await;
    assert_eq!(status, http::StatusCode::METHOD_NOT_ALLOWED);

    let sha_a = "1111111111111111111111111111111111111111";
    let sha_b = "2222222222222222222222222222222222222222";
    let base_sha = "3333333333333333333333333333333333333333";

    let valid_push = push_payload(REPO_ID, "lorenzolfm", "feat/check", sha_a);
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[("x-github-delivery", "del-missing-sig"), ("x-github-event", "push")],
        valid_push.clone(),
    )
    .await;
    assert_eq!(status, http::StatusCode::UNAUTHORIZED);

    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-bad-sig"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook("wrong-secret", &valid_push)),
        ],
        valid_push.clone(),
    )
    .await;
    assert_eq!(status, http::StatusCode::UNAUTHORIZED);
    assert_eq!(harness.count_runs(&mut control, project_id).await, 0);

    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-dup-sig"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &valid_push)),
            ("x-hub-signature-256", &sign_webhook("wrong-secret", &valid_push)),
        ],
        valid_push.clone(),
    )
    .await;
    assert_eq!(status, http::StatusCode::UNAUTHORIZED);

    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-dup-a"),
            ("x-github-delivery", "del-dup-b"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &valid_push)),
        ],
        valid_push.clone(),
    )
    .await;
    assert_eq!(status, http::StatusCode::BAD_REQUEST);
    assert_eq!(harness.count_runs(&mut control, project_id).await, 0);

    let untrusted_push = push_payload(REPO_ID, "throwaway-attacker", "main", sha_a);
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-untrusted-push"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &untrusted_push)),
        ],
        untrusted_push,
    )
    .await;
    assert_eq!(status, http::StatusCode::FORBIDDEN);

    let fork_pr = pr_payload(
        REPO_ID,
        &serde_json::json!({ "id": 999_999, "owner": { "login": "lorenzolfm" } }),
        "lorenzolfm",
        "lorenzolfm",
        10,
        sha_b,
        base_sha,
    );
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-fork-pr"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &fork_pr)),
        ],
        fork_pr,
    )
    .await;
    assert_eq!(status, http::StatusCode::FORBIDDEN);

    let deleted_head_pr = pr_payload(
        REPO_ID,
        &serde_json::Value::Null,
        "lorenzolfm",
        "lorenzolfm",
        11,
        sha_b,
        base_sha,
    );
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-deleted-head-pr"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &deleted_head_pr)),
        ],
        deleted_head_pr,
    )
    .await;
    assert_eq!(status, http::StatusCode::FORBIDDEN);

    let external_author_pr = pr_payload(
        REPO_ID,
        &serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } }),
        "lorenzolfm",
        "throwaway-user",
        12,
        sha_b,
        base_sha,
    );
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-ext-author-pr"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &external_author_pr)),
        ],
        external_author_pr,
    )
    .await;
    assert_eq!(status, http::StatusCode::FORBIDDEN);

    let unknown_repo_push = push_payload(555_555, "lorenzolfm", "main", sha_a);
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-unknown-repo"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &unknown_repo_push)),
        ],
        unknown_repo_push,
    )
    .await;
    assert_eq!(status, http::StatusCode::FORBIDDEN);

    let ping_body = br#"{"zen":"keep it simple"}"#;
    let (status, ping_resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-ping"),
            ("x-github-event", "ping"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, ping_body)),
        ],
        ping_body.to_vec(),
    )
    .await;
    assert_eq!(status, http::StatusCode::OK);
    let ping_json: serde_json::Value = serde_json::from_slice(&ping_resp).unwrap();
    assert_eq!(ping_json["status"], "ignored");
    assert_eq!(harness.count_runs(&mut control, project_id).await, 0);

    let sig = sign_webhook(WEBHOOK_SECRET, &valid_push);
    let (status, first_body) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-accepted-push"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sig),
        ],
        valid_push.clone(),
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let first_json: serde_json::Value = serde_json::from_slice(&first_body).unwrap();
    assert_eq!(first_json["status"], "accepted");
    assert_eq!(harness.count_runs(&mut control, project_id).await, 1);

    let (status, replay_body) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-accepted-push"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sig),
        ],
        valid_push,
    )
    .await;
    assert_eq!(status, http::StatusCode::OK);
    let replay_json: serde_json::Value = serde_json::from_slice(&replay_body).unwrap();
    assert_eq!(replay_json["status"], "duplicate");
    assert_eq!(harness.count_runs(&mut control, project_id).await, 1);

    let trusted_pr = pr_payload(
        REPO_ID,
        &serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } }),
        "lorenzolfm",
        "lorenzolfm",
        42,
        sha_b,
        base_sha,
    );
    let (status, pr_resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-trusted-pr"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &trusted_pr)),
        ],
        trusted_pr,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let pr_json: serde_json::Value = serde_json::from_slice(&pr_resp).unwrap();
    let pr_run_id = pr_json["run_id"].as_i64().unwrap();
    assert_eq!(harness.count_runs(&mut control, project_id).await, 2);

    let run = control
        .get_run(crate::proto::GetRunRequest { run_id: pr_run_id })
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();
    assert_eq!(run.head_sha, sha_b);
    assert_eq!(run.base_sha.as_deref(), Some(base_sha));
    assert_eq!(run.pr_number, Some(42));
    assert_eq!(run.ref_name, "refs/pull/42/head");
}

async fn wait_for_check_event(
    state: &MockGithubState,
    expected_method: &str,
    expected_status: &str,
    expected_head_or_id: &str,
) -> RecordedRequest {
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let found = state.recorded().await.into_iter().find(|req| {
                req.method == expected_method
                    && req.path.contains(expected_head_or_id)
                    && req.body.get("status").and_then(serde_json::Value::as_str)
                        == Some(expected_status)
            });
            if let Some(req) = found {
                return req;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "timed out waiting for {expected_method} status={expected_status} on \
             {expected_head_or_id}"
        )
    })
}

async fn wait_for_job_check_run_id(control: &mut ControlClient, run_id: i64) -> i64 {
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let run =
                control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
            if let Some(id) = run.jobs.first().and_then(|job| job.github_check_run_id) {
                break id;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for run {run_id} to store github_check_run_id"))
}

async fn setup_push_worker(harness: &WalkingHarness) -> (ControlClient, WorkerClient, String) {
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "homelab-2-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["homelab-2".to_owned()],
            max_concurrency: 2,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    (control, worker, paired.bearer_token)
}

async fn lease_push_job(
    worker: &mut WorkerClient,
    bearer: &str,
) -> crate::proto::LeasedJobAssignment {
    worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased job assignment")
}

async fn start_push_job(worker: &mut WorkerClient, bearer: &str, job_id: i64, lease_id: i64) {
    let renewed = worker
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id,
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                mark_running: true,
            },
            bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(!renewed.cancel_requested);
}

async fn succeed_push_job(
    worker: &mut WorkerClient,
    bearer: &str,
    job_id: i64,
    lease_id: i64,
    summary_markdown: Option<String>,
) {
    let completed_rpc = worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown },
                )),
                stats: None,
                summary_json: None,
            },
            bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(completed_rpc.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));
}

async fn deliver_from_another_reporter(
    harness: &WalkingHarness,
    message: features::github::ReportCheckRun,
) -> Result<(), garimpo::outbox::Error> {
    use garimpo::outbox::Outside as _;

    let other = garimpo::outbox::Context {
        database: harness.public_db.clone(),
        github: Some(mock_client(harness.mock_addr)),
        sentinel: None,
    };
    let id = garimpo::outbox::MessageId::try_from(1).unwrap();
    Box::pin(database::within(
        features::github::ReportCheckRun::TRANSACTIONS,
        features::github::ReportCheckRun::handle(other, id, message),
    ))
    .await
}

#[tokio::test]
async fn late_check_ids_reuse_pending_job_and_run_completions() {
    use features::outbox::Message as _;

    let harness = WalkingHarness::start(false).await;
    let (_control, mut worker, bearer) = setup_push_worker(&harness).await;
    let blocked = harness.mock_state.queued_response.lock().await;
    let accepted = push_commit(&harness, "main", &"a".repeat(40)).await;
    let run = database::types::RunId::try_from(accepted_run_id(&accepted)).unwrap();
    let job = database::types::JobId::try_from(accepted["job_id"].as_i64().unwrap()).unwrap();
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let requests = harness.mock_state.recorded().await;
            if requests.iter().filter(|req| req.body["status"] == "queued").count() == 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("both queued check creates started");

    let leased = lease_push_job(&mut worker, &bearer).await;
    start_push_job(&mut worker, &bearer, *job, leased.lease_id).await;
    deliver_from_another_reporter(&harness, features::github::ReportCheckRun::queued(job))
        .await
        .unwrap();
    deliver_from_another_reporter(&harness, features::github::ReportCheckRun::run_queued(run))
        .await
        .unwrap();
    succeed_push_job(&mut worker, &bearer, *job, leased.lease_id, None).await;
    drop(blocked);

    let pool = harness.public_db.pool();
    tokio::time::timeout(WAIT_MAX * 2, async {
        loop {
            let counts = database::within(
                database::Budget::of(1),
                pool.read(async |connection| {
                    database::queries::outbox::count_by_state(
                        connection,
                        &[features::github::ReportCheckRun::ADDRESS],
                    )
                    .await
                }),
            )
            .await
            .unwrap();
            assert_eq!(counts.dead, []);
            if counts.waiting.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("check reports drained");

    let requests = harness.mock_state.recorded().await;
    assert_eq!(requests.iter().filter(|req| req.path.ends_with("/check-runs")).count(), 2);
    let updates: Vec<_> = requests
        .iter()
        .filter(|req| req.path.contains("/check-runs/"))
        .map(|req| (req.body["name"].as_str().unwrap(), req.body["status"].as_str().unwrap()))
        .collect();
    assert_eq!(
        updates,
        [("garimpo (push) / nix-eval", "completed"), ("garimpo (push) / all", "completed"),]
    );
}

#[tokio::test]
async fn fast_job_completion_waits_for_an_in_progress_patch_from_another_reporter() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let accepted = push_commit(&harness, "main", &"a".repeat(40)).await;
    let run_id = accepted_run_id(&accepted);
    let job_id = accepted["job_id"].as_i64().unwrap();
    let check_id = wait_for_job_check_run_id(&mut control, run_id).await;
    let path = format!("/repos/lorenzolfm/garimpo/check-runs/{check_id}");
    let leased = lease_push_job(&mut worker, &bearer).await;
    let blocked = harness.mock_state.in_progress_response.lock().await;
    start_push_job(&mut worker, &bearer, job_id, leased.lease_id).await;

    wait_for_check_event(&harness.mock_state, "PATCH", "in_progress", &path).await;
    succeed_push_job(&mut worker, &bearer, job_id, leased.lease_id, None).await;

    let job = database::types::JobId::try_from(job_id).unwrap();
    let deliver = |message| deliver_from_another_reporter(&harness, message);
    let deferred = deliver(features::github::ReportCheckRun::completed(job)).await.unwrap_err();
    assert_eq!(deferred.to_string(), "waiting for an earlier job check run update");
    drop(blocked);

    let completed = wait_for_check_event(&harness.mock_state, "PATCH", "completed", &path).await;
    assert_eq!(completed.body["conclusion"], "success");
    deliver(features::github::ReportCheckRun::in_progress(job)).await.unwrap();
    let statuses: Vec<_> = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|req| req.path == path)
        .map(|req| req.body["status"].clone())
        .collect();
    assert_eq!(statuses, ["in_progress", "completed"]);
}

#[tokio::test]
async fn push_reports_queued_in_progress_completed_with_retry_clone_token_and_ansi_tail() {
    let harness = WalkingHarness::start(true).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;

    let head_sha = "abcdef0123456789abcdef0123456789abcdef01";
    let body = push_payload(REPO_ID, "lorenzolfm", "main", head_sha);
    let (status, accepted_bytes) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-e2e-push-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body)),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let accepted: serde_json::Value = serde_json::from_slice(&accepted_bytes).unwrap();
    let run_id = accepted["run_id"].as_i64().unwrap();
    let job_id = accepted["job_id"].as_i64().unwrap();
    let expected_details_url = format!("{DETAILS_BASE}/runs/{run_id}");

    let job_check_run_id = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let run =
                control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
            let recorded = harness.mock_state.recorded().await;
            let creates = recorded
                .iter()
                .filter(|req| {
                    req.method == "POST" && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                })
                .count();
            if creates == 3
                && let Some(check_id) = run.jobs.first().and_then(|job| job.github_check_run_id)
            {
                break check_id;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("outbox retries transient 502 and stores job and aggregate check run ids");
    let agg_check_run_id = if job_check_run_id == 9000 { 9001 } else { 9000 };
    let job_check_path = format!("/repos/lorenzolfm/garimpo/check-runs/{job_check_run_id}");
    let agg_check_path = format!("/repos/lorenzolfm/garimpo/check-runs/{agg_check_run_id}");

    let recorded_after_queued = harness.mock_state.recorded().await;
    let create_attempts: Vec<&RecordedRequest> = recorded_after_queued
        .iter()
        .filter(|req| req.method == "POST" && req.path == "/repos/lorenzolfm/garimpo/check-runs")
        .collect();
    assert_eq!(create_attempts.len(), 3, "expected 1 failed 502 + 1 aggregate 201 + 1 job 201");
    let created_names: Vec<&str> =
        create_attempts[1..].iter().filter_map(|req| req.body["name"].as_str()).collect();
    assert!(created_names.contains(&"garimpo (push) / all"), "{created_names:?}");
    assert!(created_names.contains(&"garimpo (push) / nix-eval"), "{created_names:?}");
    for req in &create_attempts[1..] {
        assert_eq!(req.body["head_sha"], head_sha);
        assert_eq!(req.body["status"], "queued");
        assert_eq!(req.body["details_url"], expected_details_url);
    }

    let leased = lease_push_job(&mut worker, &bearer).await;
    assert_eq!(leased.job.as_ref().unwrap().id, job_id);
    assert_eq!(leased.run.as_ref().unwrap().head_sha, head_sha);
    assert_eq!(leased.project.as_ref().unwrap().github_owner, "lorenzolfm");
    assert_eq!(leased.project.as_ref().unwrap().github_repo, "garimpo");
    assert_eq!(leased.clone_token.as_deref(), Some("ghs_short_lived_clone_token_ci_read_only"));

    let clone_token_request = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .find(|req| {
            req.path == format!("/app/installations/{INSTALLATION_ID}/access_tokens")
                && req.body.get("repositories").is_some()
        })
        .expect("clone token mint request");
    assert_eq!(clone_token_request.body["repositories"], serde_json::json!(["garimpo"]));
    assert_eq!(clone_token_request.body["permissions"], serde_json::json!({ "contents": "read" }));

    start_push_job(&mut worker, &bearer, job_id, leased.lease_id).await;

    let in_progress =
        wait_for_check_event(&harness.mock_state, "PATCH", "in_progress", &job_check_path).await;
    assert_eq!(in_progress.body["name"], "garimpo (push) / nix-eval");
    assert_eq!(in_progress.body["details_url"], expected_details_url);
    assert!(in_progress.body["started_at"].as_str().is_some());

    let mut chunks = Vec::new();
    for chunk_idx in 0..3 {
        let mut payload = Vec::new();
        for line_idx in 0..450 {
            let global = chunk_idx * 450 + line_idx;
            payload.extend_from_slice(
                format!(
                    "\x1b[32mstep {global:04}\x1b[0m: 🦀 ```fence``` building derivation \
                     #{global:04}\n"
                )
                .as_bytes(),
            );
        }
        chunks.push(crate::proto::StreamLogsRequest {
            job_id,
            lease_id: leased.lease_id,
            stream: Some(crate::proto::JobLogStreamInput {
                stream: Some(crate::proto::job_log_stream_input::Stream::Stdout(())),
            }),
            data: payload,
        });
    }
    let streamed = worker
        .stream_logs(bearer_request(tokio_stream::iter(chunks), &bearer))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(streamed.chunks_accepted, 3);
    assert!(streamed.total_bytes > 65_535);

    succeed_push_job(
        &mut worker,
        &bearer,
        job_id,
        leased.lease_id,
        Some("`nix flake check -L` passed in 12.3s.".to_owned()),
    )
    .await;

    let completed_check =
        wait_for_check_event(&harness.mock_state, "PATCH", "completed", &job_check_path).await;
    assert_eq!(completed_check.body["name"], "garimpo (push) / nix-eval");
    assert_eq!(completed_check.body["conclusion"], "success");
    assert_eq!(completed_check.body["details_url"], expected_details_url);
    assert!(completed_check.body["completed_at"].as_str().is_some());
    let output_text = completed_check.body["output"]["text"].as_str().unwrap();
    assert!(output_text.len() <= 65_535, "len={}", output_text.len());
    assert!(!output_text.contains('\x1b'));
    assert!(output_text.contains("step 1349"));
    assert!(output_text.contains("````text\n"));
    assert!(output_text.ends_with("\n````"));
    assert_eq!(
        completed_check.body["output"]["summary"].as_str(),
        Some("`nix flake check -L` passed in 12.3s.")
    );
    let completed_aggregate =
        wait_for_check_event(&harness.mock_state, "PATCH", "completed", &agg_check_path).await;
    assert_eq!(completed_aggregate.body["name"], "garimpo (push) / all");
    assert_eq!(completed_aggregate.body["conclusion"], "success");

    let failing_sha = "fedcba9876543210fedcba9876543210fedcba98";
    let fail_body = push_payload(REPO_ID, "lorenzolfm", "feat/fail", failing_sha);
    let (status, fail_accepted) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-e2e-push-fail"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &fail_body)),
        ],
        fail_body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let fail_json: serde_json::Value = serde_json::from_slice(&fail_accepted).unwrap();
    let fail_run_id = fail_json["run_id"].as_i64().unwrap();
    let fail_job_id = fail_json["job_id"].as_i64().unwrap();

    let leased_fail = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased failing job");
    assert_eq!(leased_fail.job.as_ref().unwrap().id, fail_job_id);
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: fail_job_id,
                    lease_id: leased_fail.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: fail_job_id,
                    lease_id: leased_fail.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                        crate::proto::JobFailedInput {
                            exit_code: Some(1),
                            summary_markdown: Some(
                                "`nix flake check -L` exited with 1.".to_owned(),
                            ),
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let run = control
                .get_run(crate::proto::GetRunRequest { run_id: fail_run_id })
                .await
                .unwrap()
                .into_inner();
            if run.jobs.first().and_then(|job| job.github_check_run_id).is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("completed failing job stores github_check_run_id");

    let fail_job_check_id = control
        .get_run(crate::proto::GetRunRequest { run_id: fail_run_id })
        .await
        .unwrap()
        .into_inner()
        .jobs[0]
        .github_check_run_id
        .unwrap();
    let fail_job_path = format!("/repos/lorenzolfm/garimpo/check-runs/{fail_job_check_id}");

    let failed_check = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let found = harness.mock_state.recorded().await.into_iter().find(|req| {
                req.body.get("status").and_then(serde_json::Value::as_str) == Some("completed")
                    && ((req.method == "POST"
                        && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                        && req.body.get("head_sha").and_then(serde_json::Value::as_str)
                            == Some(failing_sha)
                        && req.body.get("name").and_then(serde_json::Value::as_str)
                            == Some("garimpo (push) / nix-eval"))
                        || (req.method == "PATCH" && req.path == fail_job_path))
            });
            if let Some(req) = found {
                return req;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("completed failure check run reported for failing job");
    assert_eq!(failed_check.body["conclusion"], "failure");
}

#[tokio::test]
async fn clone_token_failure_requeues_lease_and_worker_revocation_completes_check_run() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "homelab-2-rollback".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["homelab-2".to_owned()],
            max_concurrency: 1,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    let worker_id = paired.worker.unwrap().id;
    let bearer = paired.bearer_token;

    let sha_a = "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111";
    let body_a = push_payload(REPO_ID, "lorenzolfm", "feat/rollback", sha_a);
    let (status, resp_a) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-rollback-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body_a)),
        ],
        body_a,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let json_a: serde_json::Value = serde_json::from_slice(&resp_a).unwrap();
    let run_a = json_a["run_id"].as_i64().unwrap();
    let job_a = json_a["job_id"].as_i64().unwrap();

    harness.mock_state.fail_first_clone_token.store(true, std::sync::atomic::Ordering::SeqCst);
    let err = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .err()
        .expect("lease_job must fail when clone token minting fails");
    assert_eq!(err.code(), tonic::Code::Unavailable);

    let leased_a = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("requeued job must be immediately leasable after clone token failure");
    assert_eq!(leased_a.job.as_ref().unwrap().id, job_a);
    assert_eq!(leased_a.clone_token.as_deref(), Some("ghs_short_lived_clone_token_ci_read_only"));

    let first_job_check_id = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let run = control
                .get_run(crate::proto::GetRunRequest { run_id: run_a })
                .await
                .unwrap()
                .into_inner();
            let creates = harness
                .mock_state
                .recorded()
                .await
                .into_iter()
                .filter(|req| {
                    req.method == "POST"
                        && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                        && req.body.get("head_sha").and_then(serde_json::Value::as_str)
                            == Some(sha_a)
                })
                .count();
            if creates == 2
                && let Some(check_id) = run.jobs.first().and_then(|job| job.github_check_run_id)
            {
                break check_id;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("both job and aggregate check runs created for run_a");
    let first_agg_check_id = if first_job_check_id == 9000 { 9001 } else { 9000 };
    let first_job_check_path = format!("/repos/lorenzolfm/garimpo/check-runs/{first_job_check_id}");
    let first_agg_check_path = format!("/repos/lorenzolfm/garimpo/check-runs/{first_agg_check_id}");

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let saw_agg_in_progress = harness.mock_state.recorded().await.iter().any(|req| {
                let status_in_progress = req.body.get("status").and_then(serde_json::Value::as_str)
                    == Some("in_progress");
                status_in_progress
                    && ((req.method == "PATCH" && req.path == first_agg_check_path)
                        || (req.method == "POST"
                            && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                            && req.body.get("head_sha").and_then(serde_json::Value::as_str)
                                == Some(sha_a)
                            && req.body.get("name").and_then(serde_json::Value::as_str)
                                == Some("garimpo (push) / all")))
            });
            if saw_agg_in_progress {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("aggregate check run reached in_progress for run_a");

    harness.mock_state.fail_first_in_progress.store(true, std::sync::atomic::Ordering::SeqCst);
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: job_a,
                    lease_id: leased_a.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let saw_failed_in_progress = harness.mock_state.recorded().await.iter().any(|req| {
                req.method == "PATCH"
                    && req.path == first_job_check_path
                    && req.body.get("status").and_then(serde_json::Value::as_str)
                        == Some("in_progress")
            });
            if saw_failed_in_progress {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("first in_progress attempt hit mock 502 and entered retry backoff");

    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: job_a,
                    lease_id: leased_a.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: None },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let completed_a =
        wait_for_check_event(&harness.mock_state, "PATCH", "completed", &first_job_check_path)
            .await;
    assert_eq!(completed_a.body["conclusion"], "success");
    let completed_agg_a =
        wait_for_check_event(&harness.mock_state, "PATCH", "completed", &first_agg_check_path)
            .await;
    assert_eq!(completed_agg_a.body["conclusion"], "success");

    tokio::time::sleep(std::time::Duration::from_millis(1_500)).await;
    let patches_a: Vec<String> = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|req| req.method == "PATCH" && req.path == first_job_check_path)
        .filter_map(|req| {
            req.body.get("status").and_then(serde_json::Value::as_str).map(str::to_owned)
        })
        .collect();
    assert_eq!(patches_a.last().map(String::as_str), Some("completed"), "{patches_a:?}");

    let sha_b = "bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222";
    let body_b = push_payload(REPO_ID, "lorenzolfm", "feat/revoke", sha_b);
    let (status, resp_b) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-revoke-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body_b)),
        ],
        body_b,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let json_b: serde_json::Value = serde_json::from_slice(&resp_b).unwrap();
    let run_b = json_b["run_id"].as_i64().unwrap();
    let job_b = json_b["job_id"].as_i64().unwrap();

    let second_job_check_id = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let run = control
                .get_run(crate::proto::GetRunRequest { run_id: run_b })
                .await
                .unwrap()
                .into_inner();
            let creates = harness
                .mock_state
                .recorded()
                .await
                .into_iter()
                .filter(|req| {
                    req.method == "POST"
                        && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                        && req.body.get("head_sha").and_then(serde_json::Value::as_str)
                            == Some(sha_b)
                })
                .count();
            if creates == 2
                && let Some(check_id) = run.jobs.first().and_then(|job| job.github_check_run_id)
            {
                break check_id;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("both job and aggregate check runs created for run_b");
    let second_agg_check_id = if second_job_check_id == 9002 { 9003 } else { 9002 };
    let second_job_check_path =
        format!("/repos/lorenzolfm/garimpo/check-runs/{second_job_check_id}");
    let second_agg_check_path =
        format!("/repos/lorenzolfm/garimpo/check-runs/{second_agg_check_id}");
    for attempt in 1_u32..=3 {
        let (worker_id, bearer) = if attempt == 1 {
            (worker_id, bearer.clone())
        } else {
            let extra_pairing = control
                .create_pairing_token(crate::proto::CreatePairingTokenRequest {
                    labels: vec!["homelab-2".to_owned()],
                    ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                    machine_name: None,
                })
                .await
                .unwrap()
                .into_inner();
            let extra_paired = worker
                .pair(crate::proto::PairRequest {
                    pairing_token: extra_pairing.token,
                    name: format!("homelab-2-rollback-{attempt}"),
                    target: Some(crate::proto::WorkerTargetInput {
                        target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
                    }),
                    hardware: Some(crate::proto::WorkerHardware {
                        cpu_cores: 8,
                        memory_mib: 16_384,
                        disk_free_mib: 100_000,
                    }),
                    capabilities: Some(crate::proto::WorkerCapabilities {
                        nix: true,
                        nix_eval_jobs: true,
                        podman: false,
                        docker: false,
                        attic: false,
                        fuzz: false,
                    }),
                    labels: vec!["homelab-2".to_owned()],
                    max_concurrency: 1,
                    accepting_work: true,
                })
                .await
                .unwrap()
                .into_inner();
            (extra_paired.worker.unwrap().id, extra_paired.bearer_token)
        };
        let leased_b = worker
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest {
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .expect("leased job before worker revocation");
        assert_eq!(leased_b.job.as_ref().unwrap().id, job_b);
        assert_eq!(leased_b.job.as_ref().unwrap().attempt, attempt);
        drop(
            worker
                .renew_lease(bearer_request(
                    crate::proto::RenewLeaseRequest {
                        job_id: job_b,
                        lease_id: leased_b.lease_id,
                        lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                        mark_running: true,
                    },
                    &bearer,
                ))
                .await
                .unwrap(),
        );
        if attempt == 1 {
            let in_progress_b = wait_for_check_event(
                &harness.mock_state,
                "PATCH",
                "in_progress",
                &second_job_check_path,
            )
            .await;
            assert_eq!(in_progress_b.body["status"], "in_progress");
        }
        drop(control.revoke_worker(crate::proto::RevokeWorkerRequest { worker_id }).await.unwrap());
    }

    let revoked_check =
        wait_for_check_event(&harness.mock_state, "PATCH", "completed", &second_job_check_path)
            .await;
    assert_eq!(revoked_check.body["conclusion"], "failure");
    let revoked_agg =
        wait_for_check_event(&harness.mock_state, "PATCH", "completed", &second_agg_check_path)
            .await;
    assert_eq!(revoked_agg.body["conclusion"], "failure");
}

fn push_payload_for_repo(
    owner: &str,
    repo: &str,
    repo_id: i64,
    sender: &str,
    branch: &str,
    head_sha: &str,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "ref": format!("refs/heads/{branch}"),
        "after": head_sha,
        "deleted": false,
        "repository": {
            "id": repo_id,
            "html_url": format!("https://github.com/{owner}/{repo}"),
            "clone_url": format!("https://github.com/{owner}/{repo}.git")
        },
        "sender": {
            "login": sender
        }
    }))
    .unwrap()
}

fn temp_projects_toml_path(name: &str) -> std::path::PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir()
        .join(format!("garimpo-github-projects-{name}-{}-{seq}.toml", std::process::id()))
}

#[derive(Clone, Default)]
struct CapturedLogs(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

struct CapturedWriter(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for CapturedWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturedLogs {
    type Writer = CapturedWriter;

    fn make_writer(&'a self) -> Self::Writer {
        CapturedWriter(std::sync::Arc::clone(&self.0))
    }
}

impl CapturedLogs {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

#[tokio::test]
async fn projects_toml_resolves_missing_marks_uninstalled_and_honors_explicit_installation_id() {
    use tracing::instrument::WithSubscriber as _;

    let harness = WalkingHarness::start(false).await;
    harness.mock_state.token_per_installation.store(true, std::sync::atomic::Ordering::SeqCst);
    {
        let mut installations = harness.mock_state.installations.lock().await;
        installations.insert("lorenzolfm/garimpo".to_owned(), 555_001);
        installations.insert("lorenzolfm/explicit-repo".to_owned(), 555_999);
    }

    let path = temp_projects_toml_path("resolve-missing-explicit");
    let toml_first = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"homelab-2\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 610001

[[projects]]
repo = \"lorenzolfm/hohoyou\"
github_repo_id = 610002

[[projects]]
repo = \"lorenzolfm/explicit-repo\"
github_repo_id = 610003
installation_id = 777001
";
    std::fs::write(&path, toml_first).unwrap();

    let logs = CapturedLogs::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(logs.clone())
        .finish();
    let initial =
        crate::projects_file::sync_boot(&harness.public_db, &path, Some(&harness.github_client))
            .with_subscriber(subscriber)
            .await
            .expect("boot must succeed even when a declared repo has no App installation");

    let boot_logs = logs.text();
    assert!(
        boot_logs.contains("lorenzolfm/hohoyou") && boot_logs.contains("App not installed"),
        "expected clear error log naming lorenzolfm/hohoyou, got: {boot_logs}"
    );

    let mut lookup_paths: Vec<String> = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|req| req.method == "GET" && req.path.ends_with("/installation"))
        .map(|req| req.path)
        .collect();
    lookup_paths.sort();
    assert_eq!(
        lookup_paths,
        vec!["/repos/lorenzolfm/garimpo/installation", "/repos/lorenzolfm/hohoyou/installation",]
    );

    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);

    let listed = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(50) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    assert_eq!(listed.len(), 3);
    let garimpo = listed.iter().find(|project| project.slug == "garimpo").unwrap();
    assert_eq!(garimpo.installation_id, Some(555_001));
    assert!(garimpo.managed_in_git);
    let hohoyou = listed.iter().find(|project| project.slug == "hohoyou").unwrap();
    assert_eq!(hohoyou.installation_id, None);
    assert!(hohoyou.managed_in_git);
    let explicit = listed.iter().find(|project| project.slug == "explicit-repo").unwrap();
    assert_eq!(explicit.installation_id, Some(777_001));

    let mut watch_state = initial.into_watch_state();
    let toml_second = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"homelab-2\", \"nix\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 610001

[[projects]]
repo = \"lorenzolfm/hohoyou\"
github_repo_id = 610002

[[projects]]
repo = \"lorenzolfm/explicit-repo\"
github_repo_id = 610003
installation_id = 777001
";
    std::fs::write(&path, toml_second).unwrap();
    crate::projects_file::watch_tick(
        &harness.public_db,
        &path,
        Some(&harness.github_client),
        &mut watch_state,
    )
    .await;

    let garimpo_lookups = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|req| req.method == "GET" && req.path == "/repos/lorenzolfm/garimpo/installation")
        .count();
    assert_eq!(garimpo_lookups, 1, "resolved installation ID must be cached per repo");

    let missing_body = push_payload_for_repo(
        "lorenzolfm",
        "hohoyou",
        610_002,
        "lorenzolfm",
        "main",
        &"1".repeat(40),
    );
    let (missing_status, missing_resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-missing-app-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &missing_body)),
        ],
        missing_body,
    )
    .await;
    assert_eq!(missing_status, http::StatusCode::FORBIDDEN);
    let missing_json: serde_json::Value = serde_json::from_slice(&missing_resp).unwrap();
    assert!(
        missing_json["reason"].as_str().unwrap().contains("lorenzolfm/hohoyou"),
        "expected rejection reason naming repo, got {missing_json}"
    );

    let garimpo_body = push_payload_for_repo(
        "lorenzolfm",
        "garimpo",
        610_001,
        "lorenzolfm",
        "main",
        &"2".repeat(40),
    );
    let (garimpo_status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-resolved-app-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &garimpo_body)),
        ],
        garimpo_body,
    )
    .await;
    assert_eq!(garimpo_status, http::StatusCode::ACCEPTED);

    let queued_garimpo = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/garimpo/check-runs",
    )
    .await;
    assert_eq!(queued_garimpo.auth, "Bearer ghs_checks_token_inst_555001");

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned(), "nix".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 300, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "homelab-2".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["homelab-2".to_owned(), "nix".to_owned()],
            max_concurrency: 2,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    let leased = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("worker must lease job for auto-resolved repo");
    assert_eq!(leased.clone_token.as_deref(), Some("ghs_clone_token_inst_555001"));

    let explicit_body = push_payload_for_repo(
        "lorenzolfm",
        "explicit-repo",
        610_003,
        "lorenzolfm",
        "main",
        &"3".repeat(40),
    );
    let (explicit_status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-explicit-app-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &explicit_body)),
        ],
        explicit_body,
    )
    .await;
    assert_eq!(explicit_status, http::StatusCode::ACCEPTED);
    let queued_explicit = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/explicit-repo/check-runs",
    )
    .await;
    assert_eq!(queued_explicit.auth, "Bearer ghs_checks_token_inst_777001");

    harness.mock_state.installations.lock().await.insert("lorenzolfm/hohoyou".to_owned(), 555_004);
    let toml_third = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"homelab-2\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 610001

[[projects]]
repo = \"lorenzolfm/hohoyou\"
github_repo_id = 610002

[[projects]]
repo = \"lorenzolfm/explicit-repo\"
github_repo_id = 610003
installation_id = 777001
";
    std::fs::write(&path, toml_third).unwrap();
    crate::projects_file::watch_tick(
        &harness.public_db,
        &path,
        Some(&harness.github_client),
        &mut watch_state,
    )
    .await;
    let listed_after = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(50) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    let hohoyou_after = listed_after.iter().find(|project| project.slug == "hohoyou").unwrap();
    assert_eq!(hohoyou_after.installation_id, Some(555_004));

    drop(std::fs::remove_file(&path));
}

#[tokio::test]
async fn installation_id_refreshes_on_404_and_401_after_app_reinstall() {
    let harness = WalkingHarness::start(false).await;
    harness.mock_state.token_per_installation.store(true, std::sync::atomic::Ordering::SeqCst);
    harness.mock_state.installations.lock().await.insert("lorenzolfm/garimpo".to_owned(), 555_001);

    let path = temp_projects_toml_path("refresh-on-reinstall");
    let toml = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"homelab-2\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 620001
";
    std::fs::write(&path, toml).unwrap();
    drop(
        crate::projects_file::sync_boot(&harness.public_db, &path, Some(&harness.github_client))
            .await
            .unwrap(),
    );

    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);

    {
        harness
            .mock_state
            .stale_installations
            .lock()
            .await
            .insert(555_001, axum::http::StatusCode::NOT_FOUND);
        harness
            .mock_state
            .installations
            .lock()
            .await
            .insert("lorenzolfm/garimpo".to_owned(), 555_002);
    }

    let body = push_payload_for_repo(
        "lorenzolfm",
        "garimpo",
        620_001,
        "lorenzolfm",
        "main",
        &"4".repeat(40),
    );
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-reinstall-404-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body)),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);

    let queued = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/garimpo/check-runs",
    )
    .await;
    assert_eq!(queued.auth, "Bearer ghs_checks_token_inst_555002");

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let projects = control
                .list_projects(crate::proto::ListProjectsRequest { limit: Some(10) })
                .await
                .unwrap()
                .into_inner()
                .projects;
            if projects.first().and_then(|project| project.installation_id) == Some(555_002) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("refreshed installation_id from 404 must be persisted to DB");

    {
        harness
            .mock_state
            .stale_installations
            .lock()
            .await
            .insert(555_002, axum::http::StatusCode::UNAUTHORIZED);
        harness
            .mock_state
            .installations
            .lock()
            .await
            .insert("lorenzolfm/garimpo".to_owned(), 555_003);
    }

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 300, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "homelab-2".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["homelab-2".to_owned()],
            max_concurrency: 2,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    let leased = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("worker must lease job after 401 installation refresh");
    assert_eq!(leased.clone_token.as_deref(), Some("ghs_clone_token_inst_555003"));
    assert_eq!(leased.project.unwrap().installation_id, Some(555_003));

    let projects_after = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(10) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    assert_eq!(projects_after[0].installation_id, Some(555_003));

    drop(std::fs::remove_file(&path));
}

#[tokio::test]
async fn post_boot_uninstall_recovers_via_watch_tick_and_transient_error_preserves_db_id() {
    let harness = WalkingHarness::start(false).await;
    harness.mock_state.token_per_installation.store(true, std::sync::atomic::Ordering::SeqCst);
    harness.mock_state.installations.lock().await.insert("lorenzolfm/garimpo".to_owned(), 555_001);

    let path = temp_projects_toml_path("post-boot-recover");
    let toml_v1 = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"homelab-2\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 630001
";
    std::fs::write(&path, toml_v1).unwrap();
    let initial =
        crate::projects_file::sync_boot(&harness.public_db, &path, Some(&harness.github_client))
            .await
            .unwrap();
    let mut watch_state = initial.into_watch_state();

    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);

    {
        harness
            .mock_state
            .stale_installations
            .lock()
            .await
            .insert(555_001, axum::http::StatusCode::NOT_FOUND);
        harness.mock_state.installations.lock().await.remove("lorenzolfm/garimpo");
    }

    let push_body = push_payload_for_repo(
        "lorenzolfm",
        "garimpo",
        630_001,
        "lorenzolfm",
        "main",
        &"5".repeat(40),
    );
    let (push_status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-post-boot-uninstall-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &push_body)),
        ],
        push_body,
    )
    .await;
    assert_eq!(push_status, http::StatusCode::ACCEPTED);

    let project_id = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let projects = control
                .list_projects(crate::proto::ListProjectsRequest { limit: Some(10) })
                .await
                .unwrap()
                .into_inner()
                .projects;
            if let Some(project) = projects.first()
                && project.installation_id.is_none()
            {
                break project.id;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("outbox check run report must clear installation_id when App is uninstalled");

    let trigger_err = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput { base_sha: None },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "6".repeat(40),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "flake-check".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                }),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchInput {
                    arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                }),
                required_labels: Vec::new(),
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
            }],
        })
        .await
        .unwrap_err();
    assert_eq!(trigger_err.code(), tonic::Code::FailedPrecondition);

    harness.mock_state.installations.lock().await.insert("lorenzolfm/garimpo".to_owned(), 555_009);
    watch_state.force_unresolved_retry_due();
    crate::projects_file::watch_tick(
        &harness.public_db,
        &path,
        Some(&harness.github_client),
        &mut watch_state,
    )
    .await;

    let recovered = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(10) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    assert_eq!(recovered[0].installation_id, Some(555_009));

    let owner = database::types::ci::GithubLogin::parse("lorenzolfm").unwrap();
    let repo = database::types::ci::GithubRepoName::parse("garimpo").unwrap();
    harness.github_client.evict_cached_installation(&owner, &repo).await;
    harness.mock_state.fail_installation_lookup.store(true, std::sync::atomic::Ordering::SeqCst);
    let toml_v2 = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"homelab-2\", \"nix\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 630001
";
    std::fs::write(&path, toml_v2).unwrap();
    crate::projects_file::watch_tick(
        &harness.public_db,
        &path,
        Some(&harness.github_client),
        &mut watch_state,
    )
    .await;

    let after_transient = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(10) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    assert_eq!(after_transient[0].installation_id, Some(555_009));
    assert_eq!(after_transient[0].default_labels, vec!["homelab-2", "nix"]);

    drop(std::fs::remove_file(&path));
}

#[tokio::test]
async fn explicit_upsert_installation_id_is_not_overridden_by_stale_cache() {
    let harness = WalkingHarness::start(false).await;
    harness.mock_state.token_per_installation.store(true, std::sync::atomic::Ordering::SeqCst);
    harness
        .mock_state
        .installations
        .lock()
        .await
        .insert("lorenzolfm/cached-override".to_owned(), 555_100);

    let owner = database::types::ci::GithubLogin::parse("lorenzolfm").unwrap();
    let repo = database::types::ci::GithubRepoName::parse("cached-override").unwrap();
    let resolved = harness.github_client.resolve_repo_installation(&owner, &repo).await.unwrap();
    assert_eq!(
        resolved,
        garimpo::github::RepoInstallation::Installed(
            database::types::PositiveBigint::try_from(555_100).unwrap()
        )
    );

    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);
    control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "cached-override".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "cached-override".to_owned(),
            github_repo_id: 640_001,
            installation_id: 777_200,
            visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
            trust_policy: Some(
                crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                    crate::proto::TrustedAuthorsPolicyInput {
                        trusted_authors: vec!["lorenzolfm".to_owned()],
                        allow_forks: false,
                    },
                ),
            ),
            default_labels: vec!["homelab-2".to_owned()],
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            mode: None,
            default_branch: None,
        })
        .await
        .unwrap();

    let push_body = push_payload_for_repo(
        "lorenzolfm",
        "cached-override",
        640_001,
        "lorenzolfm",
        "main",
        &"7".repeat(40),
    );
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-explicit-upsert-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &push_body)),
        ],
        push_body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);

    let queued = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/cached-override/check-runs",
    )
    .await;
    assert_eq!(queued.auth, "Bearer ghs_checks_token_inst_777200");

    let projects = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(10) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    assert_eq!(projects[0].installation_id, Some(777_200));
}

#[tokio::test]
async fn one_line_projects_toml_derives_repo_id_lists_undeclared_and_reports_flake_checks() {
    use tracing::instrument::WithSubscriber as _;

    let harness = WalkingHarness::start(false).await;
    harness.mock_state.token_per_installation.store(true, std::sync::atomic::Ordering::SeqCst);
    {
        let mut repos = harness.mock_state.repos.lock().await;
        repos.insert(
            "lorenzolfm/elo".to_owned(),
            MockGithubRepo {
                id: 710_001,
                owner: "lorenzolfm".to_owned(),
                name: "elo".to_owned(),
                installation_id: 888_001,
                private: true,
                default_branch: "main".to_owned(),
                archived: false,
            },
        );
        repos.insert(
            "lorenzolfm/serialmint".to_owned(),
            MockGithubRepo {
                id: 710_002,
                owner: "lorenzolfm".to_owned(),
                name: "serialmint".to_owned(),
                installation_id: 888_001,
                private: false,
                default_branch: "main".to_owned(),
                archived: false,
            },
        );
    }

    let path = temp_projects_toml_path("one-line-onboarding");
    let toml = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"nix\"]

[[projects]]
slug = \"elo\"
repo = \"lorenzolfm/elo\"

[[projects]]
slug = \"unseen\"
repo = \"lorenzolfm/unseen\"
";
    std::fs::write(&path, toml).unwrap();

    let logs = CapturedLogs::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(logs.clone())
        .finish();
    let initial =
        crate::projects_file::sync_boot(&harness.public_db, &path, Some(&harness.github_client))
            .with_subscriber(subscriber)
            .await
            .expect("boot must succeed with omitted github_repo_id and an unseen declared repo");

    let boot_logs = logs.text();
    assert!(
        boot_logs.contains("710001") && boot_logs.contains("lorenzolfm/elo"),
        "expected startup log with resolved github_repo_id for lorenzolfm/elo, got: {boot_logs}"
    );
    assert!(
        boot_logs.contains("lorenzolfm/unseen"),
        "expected error log naming unseen repo lorenzolfm/unseen, got: {boot_logs}"
    );

    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);

    let listed = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(50) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    assert_eq!(listed.len(), 2, "garimpo must never auto-enroll undeclared repos");
    let elo = listed.iter().find(|project| project.slug == "elo").unwrap();
    assert_eq!(elo.github_repo_id, Some(710_001));
    assert_eq!(elo.installation_id, Some(888_001));
    assert_eq!(elo.last_run_has_x86_64_linux_checks, None);
    let unseen = listed.iter().find(|project| project.slug == "unseen").unwrap();
    assert_eq!(unseen.github_repo_id, None);
    assert_eq!(unseen.installation_id, None);

    let undeclared = control
        .list_undeclared_repos(crate::proto::ListUndeclaredReposRequest {})
        .await
        .unwrap()
        .into_inner();
    let Some(crate::proto::list_undeclared_repos_response::Outcome::Listed(undeclared_list)) =
        undeclared.outcome
    else {
        panic!("expected Listed outcome, got {:?}", undeclared.outcome);
    };
    assert_eq!(undeclared_list.repos.len(), 1);
    let serialmint = &undeclared_list.repos[0];
    assert_eq!(serialmint.github_owner, "lorenzolfm");
    assert_eq!(serialmint.github_repo, "serialmint");
    assert_eq!(serialmint.github_repo_id, 710_002);
    assert_eq!(serialmint.suggested_slug, "serialmint");
    assert_eq!(
        serialmint.projects_toml_snippet,
        "[[projects]]\nslug = \"serialmint\"\nrepo = \"lorenzolfm/serialmint\"\nvisibility = \
         \"public\""
    );
    let pasted = format!(
        "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n\n{}\n",
        serialmint.projects_toml_snippet
    );
    let reparsed = features::ci_projects::parse_projects_toml(&pasted).unwrap();
    assert_eq!(reparsed.len(), 1);

    let push_body =
        push_payload_for_repo("lorenzolfm", "elo", 710_001, "lorenzolfm", "main", &"8".repeat(40));
    let (push_status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-one-line-elo-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &push_body)),
        ],
        push_body,
    )
    .await;
    assert_eq!(push_status, http::StatusCode::ACCEPTED);

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["nix".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 300, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "onboarding-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 50_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["nix".to_owned()],
            max_concurrency: 1,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    let leased = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("worker must lease job for one-line declared repo");
    assert_eq!(leased.clone_token.as_deref(), Some("ghs_clone_token_inst_888001"));
    let job_id = leased.job.unwrap().id;
    worker
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id: leased.lease_id,
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                mark_running: true,
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap();
    let completed = worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: leased.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                )),
                stats: Some(crate::proto::JobExecutionStats {
                    root_flake_has_x86_64_linux_checks: Some(true),
                    ..Default::default()
                }),
                summary_json: None,
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(completed.run.unwrap().root_flake_has_x86_64_linux_checks, Some(true));

    let after_run = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(50) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    let elo_after = after_run.iter().find(|project| project.slug == "elo").unwrap();
    assert_eq!(elo_after.last_run_has_x86_64_linux_checks, Some(true));

    harness.mock_state.repos.lock().await.insert(
        "lorenzolfm/unseen".to_owned(),
        MockGithubRepo {
            id: 710_003,
            owner: "lorenzolfm".to_owned(),
            name: "unseen".to_owned(),
            installation_id: 888_001,
            private: true,
            default_branch: "main".to_owned(),
            archived: false,
        },
    );
    let mut watch_state = initial.into_watch_state();
    watch_state.force_unresolved_retry_due();
    crate::projects_file::watch_tick(
        &harness.public_db,
        &path,
        Some(&harness.github_client),
        &mut watch_state,
    )
    .await;

    let after_retry = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(50) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    let unseen_after = after_retry.iter().find(|project| project.slug == "unseen").unwrap();
    assert_eq!(unseen_after.github_repo_id, Some(710_003));
    assert_eq!(unseen_after.installation_id, Some(888_001));

    drop(std::fs::remove_file(&path));
}

#[tokio::test]
async fn repo_id_lookup_preserves_id_on_403_and_refreshes_stale_installation_on_retry() {
    let harness = WalkingHarness::start(false).await;
    harness.mock_state.token_per_installation.store(true, std::sync::atomic::Ordering::SeqCst);
    harness.mock_state.repos.lock().await.insert(
        "lorenzolfm/elo".to_owned(),
        MockGithubRepo {
            id: 720_001,
            owner: "lorenzolfm".to_owned(),
            name: "elo".to_owned(),
            installation_id: 889_001,
            private: true,
            default_branch: "main".to_owned(),
            archived: false,
        },
    );
    harness
        .mock_state
        .installations
        .lock()
        .await
        .insert("lorenzolfm/reinstalled".to_owned(), 889_001);

    let path = temp_projects_toml_path("403-and-stale-inst");
    let toml_v1 = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"elo\"
repo = \"lorenzolfm/elo\"

[[projects]]
slug = \"reinstalled\"
repo = \"lorenzolfm/reinstalled\"
";
    std::fs::write(&path, toml_v1).unwrap();
    let initial =
        crate::projects_file::sync_boot(&harness.public_db, &path, Some(&harness.github_client))
            .await
            .unwrap();

    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);

    harness
        .github_client
        .evict_cached_repo_id(
            &database::types::ci::GithubLogin::parse("lorenzolfm").unwrap(),
            &database::types::ci::GithubRepoName::parse("elo").unwrap(),
        )
        .await;
    harness.mock_state.rate_limit_repo_lookup.store(true, std::sync::atomic::Ordering::SeqCst);
    let toml_v2 = format!("{toml_v1}\n# trigger reload\n");
    std::fs::write(&path, &toml_v2).unwrap();
    let mut watch_state = initial.into_watch_state();
    crate::projects_file::watch_tick(
        &harness.public_db,
        &path,
        Some(&harness.github_client),
        &mut watch_state,
    )
    .await;
    harness.mock_state.rate_limit_repo_lookup.store(false, std::sync::atomic::Ordering::SeqCst);

    let after_403 = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(50) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    let elo = after_403.iter().find(|project| project.slug == "elo").unwrap();
    assert_eq!(elo.github_repo_id, Some(720_001), "HTTP 403 must not wipe existing github_repo_id");
    let reinstalled_before =
        after_403.iter().find(|project| project.slug == "reinstalled").unwrap();
    assert_eq!(reinstalled_before.installation_id, Some(889_001));
    assert_eq!(reinstalled_before.github_repo_id, None);

    harness.mock_state.installations.lock().await.remove("lorenzolfm/reinstalled");
    harness.mock_state.repos.lock().await.insert(
        "lorenzolfm/reinstalled".to_owned(),
        MockGithubRepo {
            id: 720_002,
            owner: "lorenzolfm".to_owned(),
            name: "reinstalled".to_owned(),
            installation_id: 889_002,
            private: true,
            default_branch: "main".to_owned(),
            archived: false,
        },
    );
    watch_state.force_unresolved_retry_due();
    crate::projects_file::watch_tick(
        &harness.public_db,
        &path,
        Some(&harness.github_client),
        &mut watch_state,
    )
    .await;

    let after_retry = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(50) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    let reinstalled_after =
        after_retry.iter().find(|project| project.slug == "reinstalled").unwrap();
    assert_eq!(reinstalled_after.installation_id, Some(889_002));
    assert_eq!(reinstalled_after.github_repo_id, Some(720_002));

    drop(std::fs::remove_file(&path));
}

fn pr_payload_for_repo(
    owner: &str,
    repo: &str,
    base_repo_id: i64,
    sender: &str,
    number: u64,
    head_sha: &str,
    base_sha: &str,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "action": "opened",
        "number": number,
        "pull_request": {
            "number": number,
            "draft": false,
            "user": { "login": sender },
            "head": {
                "sha": head_sha,
                "repo": { "id": base_repo_id, "owner": { "login": owner } }
            },
            "base": {
                "ref": "main",
                "sha": base_sha,
                "repo": { "id": base_repo_id, "owner": { "login": owner } }
            }
        },
        "repository": {
            "id": base_repo_id,
            "html_url": format!("https://github.com/{owner}/{repo}"),
            "clone_url": format!("https://github.com/{owner}/{repo}.git")
        },
        "sender": {
            "login": sender
        }
    }))
    .unwrap()
}

#[tokio::test]
async fn shadow_project_posts_neutral_check_immediately_never_fails_and_yields_to_gating_jobs() {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);

    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("garimpo-shadow-e2e-{}-{seq}.toml", std::process::id()));
    let projects_toml = "\
[defaults]
installation_id = 777888
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"homelab-2\"]

[[projects]]
slug = \"elo\"
repo = \"lorenzolfm/elo\"
github_repo_id = 810001
mode = \"shadow\"

[[projects]]
slug = \"garimpo\"
repo = \"lorenzolfm/garimpo\"
github_repo_id = 810002
";
    std::fs::write(&path, projects_toml).unwrap();
    drop(
        crate::projects_file::sync_boot(&harness.public_db, &path, Some(&harness.github_client))
            .await
            .unwrap(),
    );

    let listed = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(20) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    let elo = listed.iter().find(|p| p.slug == "elo").unwrap();
    let garimpo_proj = listed.iter().find(|p| p.slug == "garimpo").unwrap();
    assert_eq!(elo.mode, i32::from(crate::proto::ProjectMode::Shadow));
    assert_eq!(garimpo_proj.mode, i32::from(crate::proto::ProjectMode::Gate));

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "shadow-e2e-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["homelab-2".to_owned()],
            max_concurrency: 1,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let base_sha = "0000000000000000000000000000000000000001";
    let shadow_fail_sha = "111111111111111111111111111111111111111a";
    let shadow_pass_sha = "222222222222222222222222222222222222222b";
    let gate_sha = "333333333333333333333333333333333333333c";

    let shadow_pr_1 = pr_payload_for_repo(
        "lorenzolfm",
        "elo",
        810_001,
        "lorenzolfm",
        101,
        shadow_fail_sha,
        base_sha,
    );
    let (status, shadow_resp_1) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-shadow-pr-1"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &shadow_pr_1)),
        ],
        shadow_pr_1,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let shadow_json_1: serde_json::Value = serde_json::from_slice(&shadow_resp_1).unwrap();
    let shadow_run_1 = shadow_json_1["run_id"].as_i64().unwrap();
    let shadow_job_1 = shadow_json_1["job_id"].as_i64().unwrap();

    let initial_shadow_check = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "completed",
        "/repos/lorenzolfm/elo/check-runs",
    )
    .await;
    assert_eq!(initial_shadow_check.body["head_sha"], shadow_fail_sha);
    assert_eq!(initial_shadow_check.body["conclusion"], "neutral");
    assert!(initial_shadow_check.body["started_at"].as_str().is_some());
    assert_eq!(initial_shadow_check.body["started_at"], initial_shadow_check.body["completed_at"]);
    assert!(
        initial_shadow_check.body["output"]["summary"].as_str().unwrap().contains("not gating")
    );

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let run = control
                .get_run(crate::proto::GetRunRequest { run_id: shadow_run_1 })
                .await
                .unwrap()
                .into_inner();
            if run.jobs.first().and_then(|job| job.github_check_run_id).is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("shadow check run id persisted while job still queued");
    let shadow_check_id = control
        .get_run(crate::proto::GetRunRequest { run_id: shadow_run_1 })
        .await
        .unwrap()
        .into_inner()
        .jobs[0]
        .github_check_run_id
        .unwrap();

    let shadow_pr_2 = pr_payload_for_repo(
        "lorenzolfm",
        "elo",
        810_001,
        "lorenzolfm",
        102,
        shadow_pass_sha,
        base_sha,
    );
    let (status, shadow_resp_2) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-shadow-pr-2"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &shadow_pr_2)),
        ],
        shadow_pr_2,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let shadow_json_2: serde_json::Value = serde_json::from_slice(&shadow_resp_2).unwrap();
    let shadow_run_2 = shadow_json_2["run_id"].as_i64().unwrap();
    let shadow_job_2 = shadow_json_2["job_id"].as_i64().unwrap();

    let gate_pr = pr_payload_for_repo(
        "lorenzolfm",
        "garimpo",
        810_002,
        "lorenzolfm",
        201,
        gate_sha,
        base_sha,
    );
    let (status, gate_resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-gate-pr-1"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &gate_pr)),
        ],
        gate_pr,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let gate_json: serde_json::Value = serde_json::from_slice(&gate_resp).unwrap();
    let gate_job_id = gate_json["job_id"].as_i64().unwrap();

    let gate_queued = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/garimpo/check-runs",
    )
    .await;
    assert_eq!(gate_queued.body["head_sha"], gate_sha);

    let first_leased = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("gating job must be leased first ahead of older shadow jobs");
    assert_eq!(first_leased.job.as_ref().unwrap().id, gate_job_id);
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: gate_job_id,
                    lease_id: first_leased.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: gate_job_id,
                    lease_id: first_leased.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: None },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let leased_shadow_1 = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("first shadow job leased after gating queue drains");
    assert_eq!(leased_shadow_1.job.as_ref().unwrap().id, shadow_job_1);

    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: shadow_job_1,
                    lease_id: leased_shadow_1.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .stream_logs(bearer_request(
                tokio_stream::iter(vec![crate::proto::StreamLogsRequest {
                    job_id: shadow_job_1,
                    lease_id: leased_shadow_1.lease_id,
                    stream: Some(crate::proto::JobLogStreamInput {
                        stream: Some(crate::proto::job_log_stream_input::Stream::Stderr(())),
                    }),
                    data: b"shadow build failure detail\n".to_vec(),
                }]),
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: shadow_job_1,
                    lease_id: leased_shadow_1.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                        crate::proto::JobFailedInput {
                            exit_code: Some(1),
                            summary_markdown: Some(
                                "`nix flake check -L` exited with 1.".to_owned(),
                            ),
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let shadow_check_path = format!("/repos/lorenzolfm/elo/check-runs/{shadow_check_id}");
    let shadow_final_fail = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let found = harness.mock_state.recorded().await.into_iter().find(|req| {
                req.method == "PATCH"
                    && req.path == shadow_check_path
                    && req.body["output"]["text"]
                        .as_str()
                        .is_some_and(|text| text.contains("shadow build failure detail"))
            });
            if let Some(req) = found {
                return req;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("shadow check run updated with final failure text");
    assert_eq!(shadow_final_fail.body["status"], "completed");
    assert_eq!(shadow_final_fail.body["conclusion"], "neutral");
    assert!(
        shadow_final_fail.body["output"]["title"]
            .as_str()
            .unwrap()
            .contains("shadow failed (exit code 1)")
    );
    assert!(shadow_final_fail.body["output"]["summary"].as_str().unwrap().contains("not gating"));

    let leased_shadow_2 = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("second shadow job leased");
    assert_eq!(leased_shadow_2.job.as_ref().unwrap().id, shadow_job_2);
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: shadow_job_2,
                    lease_id: leased_shadow_2.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: shadow_job_2,
                    lease_id: leased_shadow_2.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput {
                            summary_markdown: Some("passed in 8.4s".to_owned()),
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let shadow_final_pass = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let found = harness.mock_state.recorded().await.into_iter().find(|req| {
                req.path.starts_with("/repos/lorenzolfm/elo/check-runs")
                    && req.body["output"]["title"]
                        .as_str()
                        .is_some_and(|title| title.contains("shadow passed"))
            });
            if let Some(req) = found {
                return req;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("passing shadow check run updated with final summary");
    assert_eq!(shadow_final_pass.body["status"], "completed");
    assert_eq!(shadow_final_pass.body["conclusion"], "neutral");

    let recorded = harness.mock_state.recorded().await;
    let shadow_check_requests: Vec<&RecordedRequest> = recorded
        .iter()
        .filter(|req| req.path.starts_with("/repos/lorenzolfm/elo/check-runs"))
        .collect();
    assert!(!shadow_check_requests.is_empty());
    for req in &shadow_check_requests {
        assert_eq!(
            req.body["status"], "completed",
            "shadow check run must never be pending: {req:?}"
        );
        assert_eq!(
            req.body["conclusion"], "neutral",
            "shadow check run must always be neutral: {req:?}"
        );
    }

    let stored_fail = control
        .get_run(crate::proto::GetRunRequest { run_id: shadow_run_1 })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(stored_fail.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Failed));
    assert!(stored_fail.run.as_ref().unwrap().started_at.is_some());
    assert!(stored_fail.run.as_ref().unwrap().finished_at.is_some());
    assert_eq!(stored_fail.jobs[0].exit_code, Some(1));

    let stored_pass = control
        .get_run(crate::proto::GetRunRequest { run_id: shadow_run_2 })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        stored_pass.run.as_ref().unwrap().state,
        i32::from(crate::proto::RunState::Succeeded)
    );
    assert!(stored_pass.run.as_ref().unwrap().started_at.is_some());
    assert!(stored_pass.run.as_ref().unwrap().finished_at.is_some());

    drop(std::fs::remove_file(&path));
}

#[tokio::test]
async fn matching_webhooks_deduplicate_and_manual_runs_stay_independent() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "homelab-2-dedup".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["homelab-2".to_owned()],
            max_concurrency: 1,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let base_sha = "0000000000000000000000000000000000000001";
    let head_sha = "70f1463000000000000000000000000000000001";
    let head_repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });

    let pr_body =
        pr_payload(REPO_ID, &head_repo, "lorenzolfm", "lorenzolfm", 118, head_sha, base_sha);
    let first = deliver_webhook(&harness, "pull_request", pr_body.clone()).await;
    let first_run_id = accepted_run_id(&first);
    let first_job_id = first["job_id"].as_i64().unwrap();
    wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/garimpo/check-runs",
    )
    .await;

    let pr_sig = sign_webhook(WEBHOOK_SECRET, &pr_body);
    let (status, pr_resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-dedup-pr-1"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &pr_sig),
        ],
        pr_body.clone(),
    )
    .await;
    assert_eq!(status, http::StatusCode::OK);
    let pr_json: serde_json::Value = serde_json::from_slice(&pr_resp).unwrap();
    assert_eq!(pr_json["status"], "deduplicated");
    assert_eq!(pr_json["delivery_id"], "del-dedup-pr-1");
    assert_eq!(pr_json["run_id"], first_run_id);
    assert_eq!(harness.count_runs(&mut control, project_id).await, 1);

    let (status, pr_replay_resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-dedup-pr-1"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &pr_sig),
        ],
        pr_body,
    )
    .await;
    assert_eq!(status, http::StatusCode::OK);
    let pr_replay_json: serde_json::Value = serde_json::from_slice(&pr_replay_resp).unwrap();
    assert_eq!(pr_replay_json["status"], "duplicate");
    assert_eq!(pr_replay_json["delivery_id"], "del-dedup-pr-1");
    assert_eq!(harness.count_runs(&mut control, project_id).await, 1);

    let queued = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/garimpo/check-runs",
    )
    .await;
    assert_eq!(queued.body["head_sha"], head_sha);
    wait_for_job_check_run_id(&mut control, first_run_id).await;

    let leased = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("single queued job must be leased");
    assert_eq!(leased.job.as_ref().unwrap().id, first_job_id);
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: first_job_id,
                    lease_id: leased.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: first_job_id,
                    lease_id: leased.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput {
                            summary_markdown: Some("passed".to_owned()),
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let completed_checks: Vec<RecordedRequest> = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            let completed: Vec<RecordedRequest> = recorded
                .iter()
                .filter(|req| {
                    req.path.starts_with("/repos/lorenzolfm/garimpo/check-runs")
                        && req.body.get("status").and_then(serde_json::Value::as_str)
                            == Some("completed")
                })
                .cloned()
                .collect();
            let created_count = recorded
                .iter()
                .filter(|req| {
                    req.method == "POST"
                        && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                        && req.body.get("head_sha").and_then(serde_json::Value::as_str)
                            == Some(head_sha)
                })
                .count();
            if completed.len() == 2 && created_count == 2 {
                break completed;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("both job and aggregate check runs completed");
    for req in &completed_checks {
        assert_eq!(req.body["conclusion"], "success");
    }
    let mut created_check_names: Vec<String> = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|req| {
            req.method == "POST"
                && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                && req.body.get("head_sha").and_then(serde_json::Value::as_str) == Some(head_sha)
        })
        .filter_map(|req| {
            req.body.get("name").and_then(serde_json::Value::as_str).map(str::to_owned)
        })
        .collect();
    created_check_names.sort();
    assert_eq!(
        created_check_names,
        vec!["garimpo / all".to_owned(), "garimpo / nix-eval".to_owned()],
        "expected exactly one job check run and one aggregate check run for head_sha"
    );

    let untrusted_pr = pr_payload(
        REPO_ID,
        &serde_json::json!({ "id": 999_999, "owner": { "login": "lorenzolfm" } }),
        "lorenzolfm",
        "lorenzolfm",
        119,
        head_sha,
        base_sha,
    );
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-dedup-untrusted-fork"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &untrusted_pr)),
        ],
        untrusted_pr,
    )
    .await;
    assert_eq!(status, http::StatusCode::FORBIDDEN);

    let manual = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput { base_sha: None },
            )),
            ref_name: "refs/heads/feat/pr-118".to_owned(),
            head_sha: head_sha.to_owned(),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "flake-check".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                }),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchInput {
                    arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                }),
                required_labels: vec!["homelab-2".to_owned()],
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
            }],
        })
        .await
        .unwrap()
        .into_inner();
    let manual_run_id = manual.run.unwrap().id;
    assert_ne!(manual_run_id, first_run_id);
    assert_eq!(harness.count_runs(&mut control, project_id).await, 2);

    let sha_manual_before = "70f1463000000000000000000000000000000003";
    let prior_manual = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput { base_sha: None },
            )),
            ref_name: "refs/heads/feat/manual-first".to_owned(),
            head_sha: sha_manual_before.to_owned(),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "flake-check".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                }),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchInput {
                    arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                }),
                required_labels: vec!["homelab-2".to_owned()],
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
            }],
        })
        .await
        .unwrap()
        .into_inner();
    let prior_manual_id = prior_manual.run.unwrap().id;
    let push_after_manual =
        push_payload(REPO_ID, "lorenzolfm", "feat/manual-first", sha_manual_before);
    let (status, push_after_resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-dedup-after-manual"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &push_after_manual)),
        ],
        push_after_manual,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let push_after_id =
        serde_json::from_slice::<serde_json::Value>(&push_after_resp).unwrap()["run_id"]
            .as_i64()
            .unwrap();
    assert_ne!(push_after_id, prior_manual_id);
    assert_eq!(harness.count_runs(&mut control, project_id).await, 4);

    let runs_before_concurrent = harness.count_runs(&mut control, project_id).await;
    for index in 0_u64..5 {
        let sha = format!("70f14630000000000000000000000000000001{index:02}");
        let (first, second) = tokio::join!(
            push_commit(&harness, "feat/concurrent", &sha),
            push_commit(&harness, "feat/concurrent", &sha),
        );
        let (accepted, deduplicated) =
            if first["status"] == "accepted" { (first, second) } else { (second, first) };
        assert_deduplicated(&deduplicated, accepted_run_id(&accepted));
    }
    assert_eq!(harness.count_runs(&mut control, project_id).await, runs_before_concurrent + 5);
}

#[tokio::test]
async fn domain_project_accepts_bot_authors_but_requires_a_login_for_the_owner() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut projects = crate::proto::projects_service_client::ProjectsServiceClient::connect(
        served.grpc_url.clone(),
    )
    .await
    .unwrap();
    let request = |owner: &str, author: &str| crate::proto::UpsertDomainProjectRequest {
        slug: "garimpo".to_owned(),
        github_owner: owner.to_owned(),
        github_repo: "garimpo".to_owned(),
        github_repo_id: REPO_ID,
        installation_id: INSTALLATION_ID,
        default_branch: "main".to_owned(),
        visibility: Some(crate::proto::ProjectVisibilityChoice {
            visibility: Some(crate::proto::project_visibility_choice::Visibility::Public(())),
        }),
        trust_policy: Some(crate::proto::TrustPolicyChoice {
            policy: Some(crate::proto::trust_policy_choice::Policy::TrustedAuthorsOnly(
                crate::proto::TrustedAuthorsPolicy {
                    trusted_authors: vec![author.to_owned()],
                    allow_forks: false,
                },
            )),
        }),
        enabled: true,
        ..Default::default()
    };
    let bot = "github-actions[bot]";
    let owner = "lorenzolfm";
    for invalid in [request(bot, owner), request(owner, "app[bot][bot]")] {
        let error = projects.upsert_domain_project(invalid).await.unwrap_err();
        assert_eq!(error.code(), tonic::Code::InvalidArgument);
    }
    let project = projects
        .upsert_domain_project(request(owner, bot))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    assert_eq!(project.trusted_authors, [bot]);
    assert!(project.trusted_authors_only);
    assert!(!project.allow_forks);
}

#[tokio::test]
async fn trusted_bot_queues_push_and_same_repo_pr_but_cannot_trigger_fork_runs() {
    let bot = "google-labs-stitch[bot]";
    let senders = "google-labs-stitch[bot],github-actions,lorenzolfm".parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let projects = format!(
        r#"
[defaults]
trusted_authors = ["{bot}", "github-actions[bot]", "lorenzolfm"]

[[projects]]
repo = "lorenzolfm/garimpo"
github_repo_id = {REPO_ID}
installation_id = {INSTALLATION_ID}
default_labels = ["homelab-2"]
"#
    );
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&harness.public_db.pool(), &projects),
    )
    .await
    .unwrap();
    assert!(matches!(outcome, features::ci_projects::ReconcileProjectsOutcome::Reconciled(_)));

    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    let pr = |head_id| {
        pr_payload(
            REPO_ID,
            &serde_json::json!({ "id": head_id, "owner": { "login": "lorenzolfm" } }),
            bot,
            bot,
            42,
            &"2".repeat(40),
            &"3".repeat(40),
        )
    };
    let (status, _) = post_webhook(&harness, "pull_request", pr(999_999)).await;
    assert_eq!(status, http::StatusCode::FORBIDDEN);
    for sender in ["google-labs-stitch", "github-actions", "github-actions[bot]"] {
        let push = push_payload(REPO_ID, sender, "main", &"1".repeat(40));
        let (status, _) = post_webhook(&harness, "push", push).await;
        assert_eq!(status, http::StatusCode::FORBIDDEN, "{sender}");
    }

    let push = push_payload(REPO_ID, bot, "main", &"1".repeat(40));
    for (event, body, priority) in [
        ("push", push, crate::proto::RunPriority::High),
        ("pull_request", pr(REPO_ID), crate::proto::RunPriority::Low),
    ] {
        let run_id = accepted_run_id(&deliver_webhook(&harness, event, body).await);
        let run = assert_run_queued(&mut control, run_id).await;
        assert_eq!(run.actor, bot);
        assert_eq!(run.priority(), priority);
    }

    let mut sync: serde_json::Value = serde_json::from_slice(&pr(REPO_ID)).unwrap();
    sync["action"] = serde_json::json!("synchronize");
    sync["sender"]["login"] = serde_json::json!("lorenzolfm");
    sync["pull_request"]["head"]["sha"] = serde_json::json!("4".repeat(40));
    let body = serde_json::to_vec(&sync).unwrap();
    let run_id = accepted_run_id(&deliver_webhook(&harness, "pull_request", body).await);
    let run = assert_run_queued(&mut control, run_id).await;
    assert_eq!(run.actor, "lorenzolfm");
    assert_eq!(run.priority(), crate::proto::RunPriority::High);
}

async fn deliver_webhook(
    harness: &WalkingHarness,
    event: &str,
    body: Vec<u8>,
) -> serde_json::Value {
    let (status, response) = post_webhook(harness, event, body).await;
    assert!(status.is_success(), "{event} returned {status}");
    serde_json::from_slice(&response).unwrap()
}

async fn post_webhook(
    harness: &WalkingHarness,
    event: &str,
    body: Vec<u8>,
) -> (http::StatusCode, Vec<u8>) {
    static DELIVERIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = DELIVERIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let delivery_id = format!("delivery-{sequence}");
    let signature = sign_webhook(WEBHOOK_SECRET, &body);
    send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", delivery_id.as_str()),
            ("x-github-event", event),
            ("x-hub-signature-256", &signature),
        ],
        body,
    )
    .await
}

async fn push_commit(harness: &WalkingHarness, branch: &str, head_sha: &str) -> serde_json::Value {
    let body = push_payload(REPO_ID, "lorenzolfm", branch, head_sha);
    deliver_webhook(harness, "push", body).await
}

async fn synchronize_pull_request(
    harness: &WalkingHarness,
    number: u64,
    head_branch: Option<&str>,
    head_sha: &str,
) -> serde_json::Value {
    let head_repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });
    let body = pr_payload(
        REPO_ID,
        &head_repo,
        "lorenzolfm",
        "lorenzolfm",
        number,
        head_sha,
        "0000000000000000000000000000000000000001",
    );
    let mut payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    payload["action"] = serde_json::json!("synchronize");
    if let Some(branch) = head_branch {
        payload["pull_request"]["head"]["ref"] = serde_json::json!(branch);
    }
    let body = serde_json::to_vec(&payload).unwrap();
    deliver_webhook(harness, "pull_request", body).await
}

async fn pull_request_webhook(
    harness: &WalkingHarness,
    action: &str,
    number: u64,
    head_branch: Option<&str>,
    head_sha: &str,
    draft: bool,
) -> serde_json::Value {
    let head_repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });
    let body = pr_payload(
        REPO_ID,
        &head_repo,
        "lorenzolfm",
        "lorenzolfm",
        number,
        head_sha,
        "0000000000000000000000000000000000000001",
    );
    let mut payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    payload["action"] = serde_json::json!(action);
    payload["pull_request"]["draft"] = serde_json::json!(draft);
    if let Some(branch) = head_branch {
        payload["pull_request"]["head"]["ref"] = serde_json::json!(branch);
    }
    let body = serde_json::to_vec(&payload).unwrap();
    deliver_webhook(harness, "pull_request", body).await
}

async fn close_pull_request(harness: &WalkingHarness, number: u64) -> serde_json::Value {
    pull_request_webhook(harness, "closed", number, None, &"1".repeat(40), false).await
}

#[track_caller]
fn assert_ignored(response: &serde_json::Value) {
    assert_eq!(response["status"], "ignored", "{response}");
}

#[track_caller]
fn accepted_run_id(response: &serde_json::Value) -> i64 {
    assert_eq!(response["status"], "accepted", "{response}");
    response["run_id"].as_i64().unwrap()
}

#[track_caller]
fn assert_deduplicated(response: &serde_json::Value, run_id: i64) {
    assert_eq!(response["status"], "deduplicated", "{response}");
    assert_eq!(response["run_id"], run_id);
}

async fn assert_run_queued(control: &mut ControlClient, run_id: i64) -> crate::proto::Run {
    let response =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    let run = response.run.unwrap();
    assert_eq!(run.state(), crate::proto::RunState::Pending, "run {run_id}");
    assert_eq!(run.cancel_reason, None);
    for job in &response.jobs {
        assert_eq!(job.state(), crate::proto::JobState::Queued, "run {run_id}");
    }
    run
}

async fn assert_run_superseded(control: &mut ControlClient, run_id: i64) {
    let response =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    let run = response.run.unwrap();
    assert_eq!(run.state(), crate::proto::RunState::Cancelled, "run {run_id}");
    assert_eq!(run.cancel_reason(), crate::proto::RunCancelReason::Superseded);
    for job in &response.jobs {
        assert_eq!(job.state(), crate::proto::JobState::Cancelled, "run {run_id}");
    }
}

async fn wait_for_superseded_check(harness: &WalkingHarness, run_id: i64, replacing_run_id: i64) {
    let details_url = format!("{DETAILS_BASE}/runs/{run_id}");
    let completed = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let found = harness.mock_state.recorded().await.into_iter().find(|request| {
                request.body["status"] == "completed" && request.body["details_url"] == details_url
            });
            if let Some(request) = found {
                return request;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("run {run_id} never completed its Check Run"));
    assert_eq!(completed.body["conclusion"], "cancelled");
    let summary = completed.body["output"]["summary"].as_str().unwrap();
    assert!(summary.contains(&format!("Superseded by run #{replacing_run_id}")), "{summary}");
}

#[tokio::test]
async fn newer_commit_supersedes_queued_run_recorded_as_push_or_pull_request() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    let project_id = harness.register_garimpo_project(&mut control).await;
    let commits: Vec<String> = (1_u64..=3).map(|index| format!("185{index:037x}")).collect();

    let other_branch = accepted_run_id(&push_commit(&harness, "feat/other", &"a".repeat(40)).await);
    let other_pull_request = accepted_run_id(
        &synchronize_pull_request(&harness, 6, Some("feat/other-pr"), &"b".repeat(40)).await,
    );

    let push_run = accepted_run_id(&push_commit(&harness, "feat/pr-5", &commits[0]).await);
    let pr_run = accepted_run_id(
        &synchronize_pull_request(&harness, 5, Some("feat/pr-5"), &commits[0]).await,
    );
    assert_ne!(pr_run, push_run);
    assert_run_superseded(&mut control, push_run).await;
    assert_run_queued(&mut control, pr_run).await;

    let next_pr = accepted_run_id(
        &synchronize_pull_request(&harness, 5, Some("feat/pr-5"), &commits[1]).await,
    );
    assert_run_superseded(&mut control, pr_run).await;
    wait_for_superseded_check(&harness, pr_run, next_pr).await;
    assert_ignored(&push_commit(&harness, "feat/pr-5", &commits[1]).await);
    assert_run_queued(&mut control, next_pr).await;

    assert_ignored(&close_pull_request(&harness, 5).await);
    let newest = accepted_run_id(&push_commit(&harness, "feat/pr-5", &commits[2]).await);
    assert_run_superseded(&mut control, next_pr).await;
    wait_for_superseded_check(&harness, next_pr, newest).await;
    for queued in [newest, other_branch, other_pull_request] {
        assert_run_queued(&mut control, queued).await;
    }
    assert_eq!(harness.count_runs(&mut control, project_id).await, 6);
}

#[tokio::test]
async fn branches_sharing_a_commit_supersede_their_own_runs() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    harness.register_garimpo_project(&mut control).await;
    let first = "1".repeat(40);
    let second = "2".repeat(40);

    let topic = accepted_run_id(&push_commit(&harness, "feat/one", &first).await);
    let other = accepted_run_id(&push_commit(&harness, "feat/two", &first).await);
    let main = accepted_run_id(&push_commit(&harness, "main", &first).await);
    let replacement = accepted_run_id(&push_commit(&harness, "feat/one", &second).await);
    assert_run_superseded(&mut control, topic).await;
    assert_run_queued(&mut control, other).await;

    let next = accepted_run_id(&push_commit(&harness, "feat/two", &second).await);
    assert_run_superseded(&mut control, other).await;
    for queued in [replacement, next, main] {
        assert_run_queued(&mut control, queued).await;
    }
}

#[tokio::test]
async fn a_pull_request_remembers_its_source_branch_across_deliveries() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    harness.register_garimpo_project(&mut control).await;
    let first = "1".repeat(40);
    let second = "2".repeat(40);

    let pr = synchronize_pull_request(&harness, 5, Some("feat/pr-5"), &first).await;
    let original = accepted_run_id(&pr);
    assert_ignored(&push_commit(&harness, "feat/pr-5", &first).await);
    let moved = accepted_run_id(&synchronize_pull_request(&harness, 5, None, &second).await);
    assert_run_superseded(&mut control, original).await;
    assert_ignored(&close_pull_request(&harness, 5).await);
    let next = accepted_run_id(&push_commit(&harness, "feat/pr-5", &"3".repeat(40)).await);
    assert_run_superseded(&mut control, moved).await;

    let restored = synchronize_pull_request(&harness, 5, None, &first).await;
    assert_deduplicated(&restored, original);
    assert_run_queued(&mut control, original).await;
    assert_run_queued(&mut control, next).await;
}

#[tokio::test]
async fn default_branch_runs_are_never_superseded() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    harness.register_garimpo_project(&mut control).await;

    let first = accepted_run_id(&push_commit(&harness, "main", &"1".repeat(40)).await);
    let second = accepted_run_id(
        &synchronize_pull_request(&harness, 9, Some("main"), &"2".repeat(40)).await,
    );
    let main = accepted_run_id(&push_commit(&harness, "main", &"2".repeat(40)).await);
    let third =
        accepted_run_id(&synchronize_pull_request(&harness, 9, None, &"3".repeat(40)).await);
    let fourth = accepted_run_id(&push_commit(&harness, "main", &"4".repeat(40)).await);

    for run_id in [first, second, main, third, fourth] {
        assert_run_queued(&mut control, run_id).await;
    }
}

#[tokio::test]
async fn returning_to_a_superseded_commit_requeues_its_run() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    let project_id = harness.register_garimpo_project(&mut control).await;
    let original_sha = "5".repeat(40);

    let original = accepted_run_id(&push_commit(&harness, "feat/reset", &original_sha).await);
    let replacement = accepted_run_id(&push_commit(&harness, "feat/reset", &"6".repeat(40)).await);
    assert_run_superseded(&mut control, original).await;

    let restored = push_commit(&harness, "feat/reset", &original_sha).await;
    assert_deduplicated(&restored, original);
    assert_run_queued(&mut control, original).await;
    assert_run_queued(&mut control, replacement).await;

    let newest = accepted_run_id(&push_commit(&harness, "feat/reset", &"7".repeat(40)).await);
    assert_run_superseded(&mut control, original).await;
    assert_run_superseded(&mut control, replacement).await;
    assert_run_queued(&mut control, newest).await;
    assert_eq!(harness.count_runs(&mut control, project_id).await, 3);
}

#[test]
fn webhook_and_outbox_spans_carry_run_id_job_id_and_project() {
    use opentelemetry::trace::TracerProvider as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    let exporter = opentelemetry_sdk::trace::InMemorySpanExporter::default();
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let layer = tracing_opentelemetry::layer().with_tracer(provider.tracer("test"));
    let subscriber = tracing_subscriber::registry().with(layer);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

    tracing::subscriber::with_default(subscriber, || {
        runtime.block_on(async {
            let harness = WalkingHarness::start(false).await;
            let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
                .unwrap()
                .connect()
                .await
                .unwrap();
            let mut control =
                crate::proto::control_service_client::ControlServiceClient::new(channel);
            assert!(harness.register_garimpo_project(&mut control).await > 0);

            let push_body = push_payload(REPO_ID, "lorenzolfm", "main", &"a".repeat(40));
            let (status, body) = send_http(
                harness.webhook_addr,
                http::Method::POST,
                "/webhooks/github",
                &[
                    ("x-github-delivery", "del-span-fields-1"),
                    ("x-github-event", "push"),
                    ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &push_body)),
                ],
                push_body,
            )
            .await;
            assert_eq!(status, http::StatusCode::ACCEPTED, "{}", String::from_utf8_lossy(&body));
            let accepted: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let run_id = accepted["run_id"].as_i64().unwrap();
            let job_id = accepted["job_id"].as_i64().unwrap();

            drop(
                wait_for_check_event(
                    &harness.mock_state,
                    "POST",
                    "queued",
                    "/repos/lorenzolfm/garimpo/check-runs",
                )
                .await,
            );

            let is_job_report = |span: &opentelemetry_sdk::trace::SpanData| {
                span.name == "outbox message"
                    && span.attributes.iter().any(|kv| kv.key.as_str() == "job_id")
            };
            let deadline = tokio::time::Instant::now() + WAIT_MAX;
            let spans = loop {
                let finished = exporter.get_finished_spans().unwrap();
                let has_webhook = finished.iter().any(|span| span.name == "github_webhook");
                let has_outbox = finished.iter().any(is_job_report);
                if has_webhook && has_outbox {
                    break finished;
                }
                assert!(tokio::time::Instant::now() < deadline, "timed out waiting for spans");
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            };

            let attr = |span: &opentelemetry_sdk::trace::SpanData, key: &str| {
                span.attributes.iter().find(|kv| kv.key.as_str() == key).map(|kv| kv.value.clone())
            };
            for name in ["github_webhook", "outbox message"] {
                let span = spans
                    .iter()
                    .find(|span| {
                        span.name == name && (name != "outbox message" || is_job_report(span))
                    })
                    .unwrap();
                assert_eq!(attr(span, "run_id"), Some(opentelemetry::Value::I64(run_id)), "{name}");
                assert_eq!(attr(span, "job_id"), Some(opentelemetry::Value::I64(job_id)), "{name}");
                assert_eq!(
                    attr(span, "project"),
                    Some(opentelemetry::Value::from("garimpo")),
                    "{name}"
                );
            }
        });
    });
}

async fn wait_for_completed_job_check(mock: &MockGithubState) -> RecordedRequest {
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let found = mock.recorded().await.into_iter().find(|req| {
                req.method == "PATCH"
                    && req.body["status"] == "completed"
                    && req.body["output"]["title"]
                        .as_str()
                        .is_some_and(|title| title.starts_with("garimpo (push) / nix-eval"))
            });
            if let Some(request) = found {
                return request;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("completed nix-eval check run")
}

fn temp_e2e_dir(name: &str) -> std::path::PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("g-e2e-{name}-{}-{seq}", std::process::id()))
}

fn run_git_test_cmd(cwd: &std::path::Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(["-c", "user.name=garimpo", "-c", "user.email=garimpo@example.invalid"])
        .args(args)
        .current_dir(cwd)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", cwd)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn create_local_bare_repo(root: &std::path::Path, owner: &str, repo: &str) -> String {
    let author = root.join("author");
    std::fs::create_dir_all(&author).unwrap();
    run_git_test_cmd(&author, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(author.join("README.md"), "test repo\n").unwrap();
    std::fs::write(author.join("flake.nix"), "{ outputs = _: { }; }\n").unwrap();
    run_git_test_cmd(&author, &["add", "README.md", "flake.nix"]);
    run_git_test_cmd(&author, &["commit", "--quiet", "-m", "initial"]);
    let sha = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    let owner_dir = root.join(owner);
    std::fs::create_dir_all(&owner_dir).unwrap();
    let bare = owner_dir.join(format!("{repo}.git"));
    run_git_test_cmd(
        root,
        &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
    );
    sha
}

fn spawn_fake_nix_daemon(
    sock_path: &std::path::Path,
) -> (tokio_util::sync::CancellationToken, tokio::task::JoinHandle<()>) {
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    let listener = tokio::net::UnixListener::bind(sock_path).unwrap();
    let stop = tokio_util::sync::CancellationToken::new();
    let stop_child = stop.clone();
    let handle = tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                () = stop_child.cancelled() => break,
                res = listener.accept() => res,
            };
            let Ok((mut stream, _)) = accepted else {
                break;
            };
            tokio::spawn(async move {
                let mut magic1 = [0_u8; 8];
                if stream.read_exact(&mut magic1).await.is_err() {
                    return;
                }
                if u64::from_le_bytes(magic1) != 0x6e69_7863 {
                    return;
                }
                let mut reply = [0_u8; 16];
                reply[..8].copy_from_slice(&0x6478_696f_u64.to_le_bytes());
                reply[8..16].copy_from_slice(&0x0126_u64.to_le_bytes());
                if stream.write_all(&reply).await.is_err() || stream.flush().await.is_err() {
                    return;
                }
                let mut client_ver = [0_u8; 8];
                if stream.read_exact(&mut client_ver).await.is_ok() {
                    drop(stream);
                }
            });
        }
    });
    (stop, handle)
}

fn write_nix_eval_jobs_script(path: &std::path::Path, body: &str) {
    use std::os::unix::fs::PermissionsExt as _;

    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  --help) exit 0 ;;\n  --version) exit 1 ;;\nesac\n{body}"
    );
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

async fn spawn_test_worker(
    grpc_url: &str,
    control: &mut ControlClient,
    name: &str,
    state_dir: &std::path::Path,
    git_root: &std::path::Path,
    nix_eval_jobs_script: &std::path::Path,
    sock_path: &std::path::Path,
) -> (
    tokio_util::sync::CancellationToken,
    tokio::task::JoinHandle<Result<(), garimpo_worker::agent::Error>>,
) {
    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    std::fs::create_dir_all(state_dir).unwrap();
    let token_file = state_dir.join("pairing-token");
    std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();

    let options = garimpo_worker::options::RunOptions {
        server: grpc_url.to_owned(),
        name: name.to_owned(),
        state_dir: state_dir.to_path_buf(),
        token_file: Some(token_file),
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: vec!["homelab-2".to_owned()],
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl: std::time::Duration::from_secs(10),
        job_timeout: std::time::Duration::from_mins(1),
        nix_binary: "nix".to_owned(),
        nix_eval_jobs_binary: nix_eval_jobs_script.display().to_string(),
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        batch: None,
    };
    let mut runtime_env = garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal();
    runtime_env.nix_remote = Some(format!("unix://{}", sock_path.display()));
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker_shutdown = shutdown.clone();
    let handle = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        runtime_env,
        std::time::Duration::from_millis(50),
        worker_shutdown,
    ));
    (shutdown, handle)
}

#[tokio::test(flavor = "multi_thread")]
async fn history_step_uses_pr_target_when_push_arrives_first() {
    check_webhook_history(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn history_step_uses_pr_target_when_pr_arrives_first() {
    check_webhook_history(true).await;
}

async fn check_webhook_history(pr_first: bool) {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    harness.register_garimpo_project(&mut control).await;
    let temp = temp_e2e_dir("history");
    let git_root = temp.join("git");
    let author = temp.join("author");
    let owner = git_root.join("lorenzolfm");
    std::fs::create_dir_all(&author).unwrap();
    std::fs::create_dir_all(&owner).unwrap();
    run_git_test_cmd(&author, &["init", "-q", "--initial-branch=main"]);
    std::fs::write(author.join("migration.sql"), "SELECT 1;\n").unwrap();
    std::fs::write(
        author.join("ci.toml"),
        r#"
[[steps]]
name = "history"
command = 'git diff --quiet "${GARIMPO_BASE_SHA:?}"...HEAD -- migration.sql'

[[steps]]
name = "pr-only"
command = "true"
[steps.when]
event = ["pull_request"]
"#,
    )
    .unwrap();
    run_git_test_cmd(&author, &["add", "ci.toml", "migration.sql"]);
    run_git_test_cmd(&author, &["commit", "-qm", "add migration and history check"]);
    let target = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    run_git_test_cmd(&author, &["checkout", "-qb", "topic"]);
    std::fs::write(author.join("migration.sql"), "SELECT 2;\n").unwrap();
    run_git_test_cmd(&author, &["commit", "-qam", "edit existing migration"]);
    let before = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    std::fs::write(author.join("README.md"), "documentation update\n").unwrap();
    run_git_test_cmd(&author, &["add", "README.md"]);
    run_git_test_cmd(&author, &["commit", "-qm", "update docs"]);
    let head = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    run_git_test_cmd(&owner, &["clone", "-q", "--bare", author.to_str().unwrap(), "garimpo.git"]);

    let push = |branch: &str, previous: &str| {
        let mut payload: serde_json::Value =
            serde_json::from_slice(&push_payload(REPO_ID, "lorenzolfm", branch, &head)).unwrap();
        payload["before"] = serde_json::json!(previous);
        deliver_webhook(&harness, "push", serde_json::to_vec(&payload).unwrap())
    };
    let repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });
    let pr = pr_payload(REPO_ID, &repo, "lorenzolfm", "lorenzolfm", 265, &head, &target);
    let mut pr: serde_json::Value = serde_json::from_slice(&pr).unwrap();
    pr["pull_request"]["head"]["ref"] = serde_json::json!("topic");
    let pr = deliver_webhook(&harness, "pull_request", serde_json::to_vec(&pr).unwrap());
    let (pr, cancelled_topic_push) = if pr_first {
        let pr = pr.await;
        assert_ignored(&push("topic", &before).await);
        (pr, None)
    } else {
        let topic_push_id = accepted_run_id(&push("topic", &before).await);
        let pr = pr.await;
        assert_run_superseded(&mut control, topic_push_id).await;
        (pr, Some(topic_push_id))
    };
    let standalone = push("standalone", &before).await;
    let main = push("main", &target).await;
    let socket = temp.join("s");
    let (daemon_stop, daemon_task) = spawn_fake_nix_daemon(&socket);
    let eval = temp.join("eval");
    write_nix_eval_jobs_script(&eval, "exit 0\n");
    let (worker_stop, worker_task) = spawn_test_worker(
        &harness.grpc_url,
        &mut control,
        "history-worker",
        &temp.join("worker"),
        &git_root,
        &eval,
        &socket,
    )
    .await;

    for (response, base, ref_name, history_state) in [
        (pr, &target, "refs/pull/265/head", crate::proto::JobState::Failed),
        (standalone, &before, "refs/heads/standalone", crate::proto::JobState::Succeeded),
        (main, &target, "refs/heads/main", crate::proto::JobState::Failed),
    ] {
        let run_id = accepted_run_id(&response);
        let result = tokio::time::timeout(WAIT_MAX, async {
            let mut updates = control
                .watch_run(crate::proto::WatchRunRequest { run_id })
                .await
                .unwrap()
                .into_inner();
            loop {
                let update = updates.message().await.unwrap().unwrap();
                if update.run.as_ref().unwrap().finished_at.is_some() {
                    return update;
                }
            }
        })
        .await
        .expect("worker finished history run");
        let run = result.run.unwrap();
        assert_eq!(run.ref_name, ref_name);
        assert_eq!(run.base_sha.as_ref(), Some(base));
        let history = result.jobs.iter().find(|job| job.name == "history").unwrap();
        assert_eq!(history.state(), history_state, "{history:?}");
        if history_state == crate::proto::JobState::Failed {
            assert_eq!(history.exit_code, Some(1), "git diff detected the migration edit");
        }
        assert_eq!(
            result.jobs.iter().any(|job| job.name == "pr-only"),
            ref_name == "refs/pull/265/head"
        );
    }
    if let Some(topic_push_id) = cancelled_topic_push {
        assert_run_superseded(&mut control, topic_push_id).await;
    }

    worker_stop.cancel();
    worker_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    std::fs::remove_dir_all(temp).unwrap();
}

#[tokio::test]
async fn push_and_pr_on_open_pr_branch_run_only_pr_in_both_delivery_orders() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    let project_id = harness.register_garimpo_project(&mut control).await;

    let c1 = "2710000000000000000000000000000000000001";
    let c2 = "2710000000000000000000000000000000000002";
    let c3 = "2710000000000000000000000000000000000003";
    let c4 = "2710000000000000000000000000000000000004";
    let c5 = "2710000000000000000000000000000000000005";
    let c6 = "2710000000000000000000000000000000000006";
    let c7 = "2710000000000000000000000000000000000007";

    let open_pr =
        pull_request_webhook(&harness, "opened", 271, Some("feat/open-pr"), c1, false).await;
    let pr_run_1 = accepted_run_id(&open_pr);
    assert_run_queued(&mut control, pr_run_1).await;

    let pr_run_2 = accepted_run_id(
        &pull_request_webhook(&harness, "synchronize", 271, Some("feat/open-pr"), c2, false).await,
    );
    assert_ignored(&push_commit(&harness, "feat/open-pr", c2).await);

    assert_ignored(&push_commit(&harness, "feat/open-pr", c3).await);
    let pr_run_3 = accepted_run_id(
        &pull_request_webhook(&harness, "synchronize", 271, Some("feat/open-pr"), c3, false).await,
    );

    let no_pr_push = accepted_run_id(&push_commit(&harness, "feat/no-pr", c4).await);
    assert_run_queued(&mut control, no_pr_push).await;

    let main_pr = pull_request_webhook(&harness, "opened", 272, Some("main"), c5, false).await;
    let main_pr_run = accepted_run_id(&main_pr);
    let main_push_run = accepted_run_id(&push_commit(&harness, "main", c5).await);
    assert_ne!(main_pr_run, main_push_run);
    assert_run_queued(&mut control, main_push_run).await;

    assert_ignored(
        &pull_request_webhook(&harness, "opened", 273, Some("feat/draft"), c6, true).await,
    );
    let draft_branch_push = accepted_run_id(&push_commit(&harness, "feat/draft", c6).await);
    assert_run_queued(&mut control, draft_branch_push).await;

    assert_ignored(
        &pull_request_webhook(&harness, "ready_for_review", 273, Some("feat/draft"), c6, false)
            .await,
    );
    assert_ignored(&push_commit(&harness, "feat/draft", c7).await);

    assert_ignored(
        &pull_request_webhook(&harness, "converted_to_draft", 273, Some("feat/draft"), c7, true)
            .await,
    );
    let back_to_draft_push = accepted_run_id(&push_commit(&harness, "feat/draft", c7).await);
    assert_run_queued(&mut control, back_to_draft_push).await;

    assert_ignored(&close_pull_request(&harness, 271).await);
    let after_close_push = accepted_run_id(&push_commit(&harness, "feat/open-pr", c4).await);
    assert_run_queued(&mut control, after_close_push).await;

    let reopen_pr =
        pull_request_webhook(&harness, "reopened", 271, Some("feat/open-pr"), c1, false).await;
    assert_deduplicated(&reopen_pr, pr_run_1);
    assert_run_queued(&mut control, pr_run_1).await;
    assert_ignored(&push_commit(&harness, "feat/open-pr", c6).await);
    let deleted_branch = serde_json::to_vec(&serde_json::json!({
        "ref": "refs/heads/feat/open-pr",
        "after": "0000000000000000000000000000000000000000",
        "deleted": true,
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "sender": { "login": "lorenzolfm" }
    }))
    .unwrap();
    assert_ignored(&deliver_webhook(&harness, "push", deleted_branch).await);
    let after_delete_push = accepted_run_id(&push_commit(&harness, "feat/open-pr", c6).await);
    assert_run_queued(&mut control, after_delete_push).await;

    let runs = control
        .list_runs(crate::proto::ListRunsRequest {
            project_id: Some(project_id),
            limit: Some(50),
            before_id: None,
        })
        .await
        .unwrap()
        .into_inner()
        .runs;
    let c2_runs: Vec<_> = runs.iter().filter(|run| run.head_sha == c2).collect();
    let c3_runs: Vec<_> = runs.iter().filter(|run| run.head_sha == c3).collect();
    assert_eq!(c2_runs.len(), 1);
    assert_eq!(c2_runs[0].id, pr_run_2);
    assert_eq!(c2_runs[0].ref_name, "refs/pull/271/head");
    assert_eq!(c3_runs.len(), 1);
    assert_eq!(c3_runs[0].id, pr_run_3);
    assert_eq!(c3_runs[0].ref_name, "refs/pull/271/head");
}

async fn wait_for_push_check_ids(harness: &WalkingHarness, run_id: i64) {
    let pool = harness.public_db.pool();
    let run_id = database::types::RunId::try_from(run_id).unwrap();
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let push = database::within(
                database::Budget::of(1),
                pool.read(async |connection| {
                    database::queries::ci_runs::get_run(connection, run_id).await
                }),
            )
            .await
            .unwrap()
            .expect("accepted push run");
            if push.run.github_check_run_id.is_some()
                && push.jobs.iter().all(|job| job.github_check_run_id.is_some())
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("push job and aggregate checks created before PR opened");
}

#[tokio::test]
async fn opening_pr_while_push_run_is_going_cancels_queued_jobs_without_failing_pr() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);
    assert!(harness.register_garimpo_project(&mut control).await > 0);

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "pr-cancel-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["homelab-2".to_owned()],
            max_concurrency: 4,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner()
        .bearer_token;

    let sha_pending = "271a000000000000000000000000000000000001";
    let push_pending =
        accepted_run_id(&push_commit(&harness, "feat/pending-push", sha_pending).await);
    wait_for_push_check_ids(&harness, push_pending).await;
    let pr_pending = accepted_run_id(
        &pull_request_webhook(
            &harness,
            "opened",
            301,
            Some("feat/pending-push"),
            sha_pending,
            false,
        )
        .await,
    );
    assert_run_superseded(&mut control, push_pending).await;

    let leased_pr_1 = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("PR run job must be leased after pending push was cancelled");
    assert_eq!(leased_pr_1.run.as_ref().unwrap().id, pr_pending);
    let pr_1_job_id = leased_pr_1.job.as_ref().unwrap().id;
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: pr_1_job_id,
                    lease_id: leased_pr_1.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: pr_1_job_id,
                    lease_id: leased_pr_1.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let pending_checks = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let log = harness.mock_state.recorded().await;
            let pr_all_done = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["name"] == "garimpo / all"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{pr_pending}")
            });
            let push_all_done = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["name"] == "garimpo (push) / all"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_pending}")
            });
            let push_eval_done = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["name"] == "garimpo (push) / nix-eval"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_pending}")
            });
            if pr_all_done && push_all_done && push_eval_done {
                return log;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("pending push and PR check runs must all complete");
    for req in &pending_checks {
        if req.body["status"] != "completed" {
            continue;
        }
        if req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_pending}") {
            assert_eq!(req.body["conclusion"], "neutral", "{req:?}");
        }
        if req.body["details_url"] == format!("{DETAILS_BASE}/runs/{pr_pending}") {
            assert_eq!(req.body["conclusion"], "success", "{req:?}");
        }
    }

    let sha_running = "271b000000000000000000000000000000000002";
    let push_running =
        accepted_run_id(&push_commit(&harness, "feat/running-push", sha_running).await);
    let leased_eval = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased push eval job");
    assert_eq!(leased_eval.run.as_ref().unwrap().id, push_running);
    let eval_job_id = leased_eval.job.as_ref().unwrap().id;
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: eval_job_id,
                    lease_id: leased_eval.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .report_eval_jobs(bearer_request(
                crate::proto::ReportEvalJobsRequest {
                    eval_job_id,
                    lease_id: leased_eval.lease_id,
                    jobs: vec![
                        crate::proto::NewJobInput {
                            name: "fast-step".to_owned(),
                            kind: Some(crate::proto::JobKindInput {
                                kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                            }),
                            depends_on: Vec::new(),
                            required_arch: Some(crate::proto::WorkerArchInput {
                                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                            }),
                            required_labels: vec!["homelab-2".to_owned()],
                            spec_json: "{}".to_owned(),
                            max_attempts: Some(1),
                        },
                        crate::proto::NewJobInput {
                            name: "slow-step".to_owned(),
                            kind: Some(crate::proto::JobKindInput {
                                kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                            }),
                            depends_on: Vec::new(),
                            required_arch: Some(crate::proto::WorkerArchInput {
                                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                            }),
                            required_labels: vec!["homelab-2".to_owned()],
                            spec_json: "{}".to_owned(),
                            max_attempts: Some(1),
                        },
                    ],
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: eval_job_id,
                    lease_id: leased_eval.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let leased_fast = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased first fanned-out job");
    let fast_job_id = leased_fast.job.as_ref().unwrap().id;
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: fast_job_id,
                    lease_id: leased_fast.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    wait_for_push_check_ids(&harness, push_running).await;

    let pr_running = accepted_run_id(
        &pull_request_webhook(
            &harness,
            "opened",
            302,
            Some("feat/running-push"),
            sha_running,
            false,
        )
        .await,
    );
    let mid_push = control
        .get_run(crate::proto::GetRunRequest { run_id: push_running })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(mid_push.run.as_ref().unwrap().state(), crate::proto::RunState::Running);
    let slow_job = mid_push.jobs.iter().find(|job| job.name == "slow-step").unwrap();
    assert_eq!(slow_job.state(), crate::proto::JobState::Cancelled);
    let fast_job = mid_push.jobs.iter().find(|job| job.name == "fast-step").unwrap();
    assert_eq!(fast_job.state(), crate::proto::JobState::Running);

    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: fast_job_id,
                    lease_id: leased_fast.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let finished_push = control
        .get_run(crate::proto::GetRunRequest { run_id: push_running })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(finished_push.run.as_ref().unwrap().state(), crate::proto::RunState::Cancelled);
    assert_eq!(
        finished_push.run.as_ref().unwrap().cancel_reason(),
        crate::proto::RunCancelReason::Superseded
    );

    let leased_pr_2 = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("PR run job must be leased");
    assert_eq!(leased_pr_2.run.as_ref().unwrap().id, pr_running);
    let pr_2_job_id = leased_pr_2.job.as_ref().unwrap().id;
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: pr_2_job_id,
                    lease_id: leased_pr_2.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: pr_2_job_id,
                    lease_id: leased_pr_2.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let all_recorded = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let log = harness.mock_state.recorded().await;
            let pr_all_done = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["name"] == "garimpo / all"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{pr_running}")
            });
            let push_all_done = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["name"] == "garimpo (push) / all"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_running}")
            });
            let push_slow_done = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["name"] == "garimpo (push) / slow-step"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_running}")
            });
            if pr_all_done && push_all_done && push_slow_done {
                return log;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("running push and PR check runs must all complete");
    for req in &all_recorded {
        if req.body["status"] != "completed" {
            continue;
        }
        let conclusion = req.body["conclusion"].as_str().unwrap();
        assert!(
            matches!(conclusion, "success" | "neutral"),
            "PR with green garimpo / all must have no failed/cancelled push check: {req:?}"
        );
    }

    let sha_eval = "271c000000000000000000000000000000000003";
    let push_eval = accepted_run_id(&push_commit(&harness, "feat/eval-push", sha_eval).await);
    let leased_eval_3 = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased push eval job 3");
    assert_eq!(leased_eval_3.run.as_ref().unwrap().id, push_eval);
    let eval_3_job_id = leased_eval_3.job.as_ref().unwrap().id;
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: eval_3_job_id,
                    lease_id: leased_eval_3.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let pr_eval = accepted_run_id(
        &pull_request_webhook(&harness, "opened", 303, Some("feat/eval-push"), sha_eval, false)
            .await,
    );
    let fanout = worker
        .report_eval_jobs(bearer_request(
            crate::proto::ReportEvalJobsRequest {
                eval_job_id: eval_3_job_id,
                lease_id: leased_eval_3.lease_id,
                jobs: vec![crate::proto::NewJobInput {
                    name: "skipped-after-pr".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["homelab-2".to_owned()],
                    spec_json: "{}".to_owned(),
                    max_attempts: Some(1),
                }],
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(fanout.jobs.is_empty(), "superseded push eval must not queue new jobs: {fanout:?}");
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: eval_3_job_id,
                    lease_id: leased_eval_3.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let finished_eval_push = control
        .get_run(crate::proto::GetRunRequest { run_id: push_eval })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(finished_eval_push.run.as_ref().unwrap().state(), crate::proto::RunState::Cancelled);
    assert_eq!(finished_eval_push.jobs.len(), 1);
    assert_run_queued(&mut control, pr_eval).await;

    let sha_in_flight_fail = "271d000000000000000000000000000000000004";
    let push_fail =
        accepted_run_id(&push_commit(&harness, "feat/in-flight-fail", sha_in_flight_fail).await);
    wait_for_push_check_ids(&harness, push_fail).await;
    let leased_fail = loop {
        let assignment = worker
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest {
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .expect("leased job");
        if assignment.run.as_ref().unwrap().id == push_fail {
            break assignment;
        }
        let other_job = assignment.job.as_ref().unwrap().id;
        drop(
            worker
                .renew_lease(bearer_request(
                    crate::proto::RenewLeaseRequest {
                        job_id: other_job,
                        lease_id: assignment.lease_id,
                        lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                        mark_running: true,
                    },
                    &bearer,
                ))
                .await
                .unwrap(),
        );
        drop(
            worker
                .complete_job(bearer_request(
                    crate::proto::CompleteJobRequest {
                        job_id: other_job,
                        lease_id: assignment.lease_id,
                        outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                            crate::proto::JobSucceededInput {
                                summary_markdown: Some("ok".to_owned()),
                            },
                        )),
                        stats: None,
                        summary_json: None,
                    },
                    &bearer,
                ))
                .await
                .unwrap(),
        );
    };
    let fail_job_id = leased_fail.job.as_ref().unwrap().id;
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: fail_job_id,
                    lease_id: leased_fail.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let pr_green = accepted_run_id(
        &pull_request_webhook(
            &harness,
            "opened",
            304,
            Some("feat/in-flight-fail"),
            sha_in_flight_fail,
            false,
        )
        .await,
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: fail_job_id,
                    lease_id: leased_fail.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                        crate::proto::JobFailedInput {
                            exit_code: Some(1),
                            summary_markdown: Some("network outage".to_owned()),
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let leased_pr_green = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased green PR job");
    assert_eq!(leased_pr_green.run.as_ref().unwrap().id, pr_green);
    let pr_green_job = leased_pr_green.job.as_ref().unwrap().id;
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: pr_green_job,
                    lease_id: leased_pr_green.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: pr_green_job,
                    lease_id: leased_pr_green.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let final_checks = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let log = harness.mock_state.recorded().await;
            let pr_done = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["name"] == "garimpo / all"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{pr_green}")
            });
            let push_done = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["name"] == "garimpo (push) / all"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_fail}")
            });
            if pr_done && push_done {
                return log;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("green PR and neutralized failed push checks must complete");
    for req in &final_checks {
        if req.body["status"] != "completed" {
            continue;
        }
        if req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_fail}") {
            assert_eq!(req.body["conclusion"], "neutral", "{req:?}");
        }
        if req.body["details_url"] == format!("{DETAILS_BASE}/runs/{pr_green}") {
            assert_eq!(req.body["conclusion"], "success", "{req:?}");
        }
    }

    let sha_pre_failed = "271e000000000000000000000000000000000005";
    let push_pre_failed =
        accepted_run_id(&push_commit(&harness, "feat/pre-failed-job", sha_pre_failed).await);
    let leased_eval_5 = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased push eval job 5");
    assert_eq!(leased_eval_5.run.as_ref().unwrap().id, push_pre_failed);
    let eval_5_job_id = leased_eval_5.job.as_ref().unwrap().id;
    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: eval_5_job_id,
                    lease_id: leased_eval_5.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .report_eval_jobs(bearer_request(
                crate::proto::ReportEvalJobsRequest {
                    eval_job_id: eval_5_job_id,
                    lease_id: leased_eval_5.lease_id,
                    jobs: vec![
                        crate::proto::NewJobInput {
                            name: "failed-early".to_owned(),
                            kind: Some(crate::proto::JobKindInput {
                                kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                            }),
                            depends_on: Vec::new(),
                            required_arch: Some(crate::proto::WorkerArchInput {
                                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                            }),
                            required_labels: vec!["homelab-2".to_owned()],
                            spec_json: "{}".to_owned(),
                            max_attempts: Some(1),
                        },
                        crate::proto::NewJobInput {
                            name: "still-running".to_owned(),
                            kind: Some(crate::proto::JobKindInput {
                                kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                            }),
                            depends_on: Vec::new(),
                            required_arch: Some(crate::proto::WorkerArchInput {
                                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                            }),
                            required_labels: vec!["homelab-2".to_owned()],
                            spec_json: "{}".to_owned(),
                            max_attempts: Some(1),
                        },
                    ],
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: eval_5_job_id,
                    lease_id: leased_eval_5.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    let leased_early = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased failed-early");
    let leased_running_5 = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased still-running");
    let early_job_id = leased_early.job.as_ref().unwrap().id;
    assert_eq!(leased_early.job.as_ref().unwrap().name, "failed-early");
    let running_5_job_id = leased_running_5.job.as_ref().unwrap().id;
    assert_eq!(leased_running_5.job.as_ref().unwrap().name, "still-running");
    for (job_id, lease_id) in
        [(early_job_id, leased_early.lease_id), (running_5_job_id, leased_running_5.lease_id)]
    {
        drop(
            worker
                .renew_lease(bearer_request(
                    crate::proto::RenewLeaseRequest {
                        job_id,
                        lease_id,
                        lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                        mark_running: true,
                    },
                    &bearer,
                ))
                .await
                .unwrap(),
        );
    }
    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: early_job_id,
                    lease_id: leased_early.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                        crate::proto::JobFailedInput {
                            exit_code: Some(1),
                            summary_markdown: Some("failed before PR".to_owned()),
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let log = harness.mock_state.recorded().await;
            let posted_failure = log.iter().any(|req| {
                req.body["status"] == "completed"
                    && req.body["conclusion"] == "failure"
                    && req.body["name"] == "garimpo (push) / failed-early"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_pre_failed}")
            });
            if posted_failure {
                let run = control
                    .get_run(crate::proto::GetRunRequest { run_id: push_pre_failed })
                    .await
                    .unwrap()
                    .into_inner();
                let persisted = run
                    .jobs
                    .iter()
                    .any(|job| job.name == "failed-early" && job.github_check_run_id.is_some());
                if persisted {
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("early failed job must post failure check run before PR opens");

    let pr_pre_failed = accepted_run_id(
        &pull_request_webhook(
            &harness,
            "opened",
            305,
            Some("feat/pre-failed-job"),
            sha_pre_failed,
            false,
        )
        .await,
    );
    assert!(pr_pre_failed > 0);
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let log = harness.mock_state.recorded().await;
            let neutralized = log.iter().any(|req| {
                req.method == "PATCH"
                    && req.body["status"] == "completed"
                    && req.body["conclusion"] == "neutral"
                    && req.body["name"] == "garimpo (push) / failed-early"
                    && req.body["details_url"] == format!("{DETAILS_BASE}/runs/{push_pre_failed}")
            });
            if neutralized {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("opening PR must immediately neutralize already-failed job in active push run");
}

#[tokio::test(flavor = "multi_thread")]
async fn nix_daemon_socket_refuses_then_recovers_without_failing_waiting_job() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);
    assert!(harness.register_garimpo_project(&mut control).await > 0);

    let temp = temp_e2e_dir("refused");
    let git_root = temp.join("git");
    let state_dir = temp.join("worker-state");
    let sock_path = temp.join("s");
    std::fs::create_dir_all(&git_root).unwrap();
    let head_sha = create_local_bare_repo(&git_root, "lorenzolfm", "garimpo");

    {
        let stale = std::os::unix::net::UnixListener::bind(&sock_path).unwrap();
        drop(stale);
    }

    let body = push_payload(REPO_ID, "lorenzolfm", "feat/daemon-refused", &head_sha);
    let (status, resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-daemon-refused-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body)),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let run_id = json["run_id"].as_i64().unwrap();

    let queued_check = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/garimpo/check-runs",
    )
    .await;
    assert_eq!(queued_check.body["head_sha"], head_sha);

    let pass_script = temp.join("pass.sh");
    write_nix_eval_jobs_script(&pass_script, "echo check passed >&2\nexit 0\n");

    let (worker_stop, worker_task) = spawn_test_worker(
        &harness.grpc_url,
        &mut control,
        "homelab-refused",
        &state_dir,
        &git_root,
        &pass_script,
        &sock_path,
    )
    .await;

    tokio::time::sleep(std::time::Duration::from_millis(450)).await;
    let while_down =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(while_down.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Pending));
    assert_eq!(while_down.jobs[0].state, i32::from(crate::proto::JobState::Queued));
    assert_eq!(while_down.jobs[0].attempt, 0);

    std::fs::remove_file(&sock_path).unwrap();
    let (daemon_stop, daemon_task) = spawn_fake_nix_daemon(&sock_path);

    let completed = wait_for_completed_job_check(&harness.mock_state).await;
    assert_eq!(completed.body["conclusion"], "success", "{:?}", completed.body);

    let final_run =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(final_run.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Succeeded));
    assert_eq!(final_run.jobs[0].state, i32::from(crate::proto::JobState::Succeeded));
    assert_eq!(final_run.jobs[0].attempt, 1);

    worker_stop.cancel();
    worker_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    drop(std::fs::remove_dir_all(&temp));
}

#[tokio::test(flavor = "multi_thread")]
async fn nix_daemon_disconnect_mid_job_requeues_and_passes_on_next_attempt() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);
    assert!(harness.register_garimpo_project(&mut control).await > 0);

    let temp = temp_e2e_dir("drop");
    let git_root = temp.join("git");
    let state_dir = temp.join("worker-state");
    let sock_path = temp.join("s");
    let marker = temp.join("dropped-once");
    std::fs::create_dir_all(&git_root).unwrap();
    let head_sha = create_local_bare_repo(&git_root, "lorenzolfm", "garimpo");

    let (daemon_stop, daemon_task) = spawn_fake_nix_daemon(&sock_path);

    let flaky_daemon_script = temp.join("drop-once.sh");
    write_nix_eval_jobs_script(
        &flaky_daemon_script,
        &format!(
            "if [ ! -f '{marker}' ]; then\n  touch '{marker}'\n  \
             exec nix --extra-experimental-features nix-command store info\n\
             fi\necho passed on retry >&2\nexit 0\n",
            marker = marker.display()
        ),
    );

    let body = push_payload(REPO_ID, "lorenzolfm", "feat/daemon-drop", &head_sha);
    let (status, resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-daemon-drop-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body)),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let run_id = json["run_id"].as_i64().unwrap();

    let (worker_stop, worker_task) = spawn_test_worker(
        &harness.grpc_url,
        &mut control,
        "homelab-drop",
        &state_dir,
        &git_root,
        &flaky_daemon_script,
        &sock_path,
    )
    .await;

    let completed = wait_for_completed_job_check(&harness.mock_state).await;
    assert_eq!(completed.body["conclusion"], "success", "{:?}", completed.body);

    let any_failure_check = harness.mock_state.recorded().await.into_iter().any(|req| {
        req.body.get("conclusion").and_then(serde_json::Value::as_str) == Some("failure")
    });
    assert!(!any_failure_check, "requeued job must never post a failure Check Run");

    let final_run =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(final_run.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Succeeded));
    assert_eq!(final_run.jobs[0].state, i32::from(crate::proto::JobState::Succeeded));
    assert_eq!(final_run.jobs[0].attempt, 2);

    worker_stop.cancel();
    worker_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    drop(std::fs::remove_dir_all(&temp));
}

#[tokio::test(flavor = "multi_thread")]
async fn nix_daemon_infra_failure_after_attempts_limit_reports_infrastructure_failure_check_run() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);
    assert!(harness.register_garimpo_project(&mut control).await > 0);

    let temp = temp_e2e_dir("exhaust");
    let git_root = temp.join("git");
    let state_dir = temp.join("worker-state");
    let sock_path = temp.join("s");
    std::fs::create_dir_all(&git_root).unwrap();
    let head_sha = create_local_bare_repo(&git_root, "lorenzolfm", "garimpo");

    let (daemon_stop, daemon_task) = spawn_fake_nix_daemon(&sock_path);

    let always_drop_script = temp.join("always-drop.sh");
    write_nix_eval_jobs_script(
        &always_drop_script,
        "echo 'error: Nix daemon disconnected unexpectedly (maybe it crashed?)' >&2\n\
         exit 1\n",
    );

    let body = push_payload(REPO_ID, "lorenzolfm", "feat/daemon-exhaust", &head_sha);
    let (status, resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-daemon-exhaust-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body)),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let run_id = json["run_id"].as_i64().unwrap();

    let (worker_stop, worker_task) = spawn_test_worker(
        &harness.grpc_url,
        &mut control,
        "homelab-exhaust",
        &state_dir,
        &git_root,
        &always_drop_script,
        &sock_path,
    )
    .await;

    let completed = wait_for_completed_job_check(&harness.mock_state).await;
    let title = completed.body["output"]["title"].as_str().unwrap();
    let summary = completed.body["output"]["summary"].as_str().unwrap();
    assert_eq!(title, "garimpo (push) / nix-eval: infrastructure failure");
    assert!(summary.contains("Infrastructure failure"), "{summary}");
    assert!(summary.contains("Nix daemon disconnected"), "{summary}");

    let final_run =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(final_run.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Failed));
    assert_eq!(final_run.jobs[0].state, i32::from(crate::proto::JobState::WorkerLost));
    assert_eq!(final_run.jobs[0].attempt, 3);

    worker_stop.cancel();
    worker_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    drop(std::fs::remove_dir_all(&temp));
}

#[tokio::test(flavor = "multi_thread")]
async fn failing_derivation_still_reports_failure_on_first_attempt() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);
    assert!(harness.register_garimpo_project(&mut control).await > 0);

    let temp = temp_e2e_dir("drvfail");
    let git_root = temp.join("git");
    let state_dir = temp.join("worker-state");
    let sock_path = temp.join("s");
    std::fs::create_dir_all(&git_root).unwrap();
    let head_sha = create_local_bare_repo(&git_root, "lorenzolfm", "garimpo");

    let (daemon_stop, daemon_task) = spawn_fake_nix_daemon(&sock_path);

    let fail_drv_script = temp.join("fail-drv.sh");
    write_nix_eval_jobs_script(
        &fail_drv_script,
        "echo \"error: Cannot build \
         '/nix/store/00000000000000000000000000000000-check.drv'.\" >&2\n\
         echo '       Reason: builder failed with exit code 1.' >&2\nexit 1\n",
    );

    let body = push_payload(REPO_ID, "lorenzolfm", "feat/drv-fail", &head_sha);
    let (status, resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-drv-fail-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body)),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let run_id = json["run_id"].as_i64().unwrap();

    let (worker_stop, worker_task) = spawn_test_worker(
        &harness.grpc_url,
        &mut control,
        "homelab-drvfail",
        &state_dir,
        &git_root,
        &fail_drv_script,
        &sock_path,
    )
    .await;

    let completed = wait_for_completed_job_check(&harness.mock_state).await;
    assert_eq!(completed.body["conclusion"], "failure");
    assert_eq!(
        completed.body["output"]["title"].as_str().unwrap(),
        "garimpo (push) / nix-eval: failed"
    );

    let final_run =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(final_run.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Failed));
    assert_eq!(final_run.jobs[0].state, i32::from(crate::proto::JobState::Failed));
    assert_eq!(final_run.jobs[0].attempt, 1);
    assert_eq!(final_run.jobs[0].exit_code, None);
    let summary = completed.body["output"]["summary"].as_str().unwrap();
    assert!(summary.contains("builder failed with exit code 1"), "{summary}");

    worker_stop.cancel();
    worker_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    drop(std::fs::remove_dir_all(&temp));
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_worker_mid_job_on_final_attempt_requeues_and_reports_real_check_result() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel);
    assert!(harness.register_garimpo_project(&mut control).await > 0);

    let temp = temp_e2e_dir("restart");
    let git_root = temp.join("git");
    let state_dir = temp.join("worker-state");
    let sock_path = temp.join("s");
    let marker = temp.join("started-once");
    std::fs::create_dir_all(&git_root).unwrap();

    let author = git_root.join("author");
    std::fs::create_dir_all(&author).unwrap();
    run_git_test_cmd(&author, &["init", "--quiet", "--initial-branch=main"]);
    let step_script = format!(
        "if [ ! -f '{marker}' ]; then touch '{marker}'; exec sleep 60; fi; \
         echo passed-after-restart",
        marker = marker.display()
    );
    let ci_toml = format!("[[steps]]\nname = \"check\"\ncommand = {step_script:?}\n");
    std::fs::write(author.join("ci.toml"), ci_toml).unwrap();
    run_git_test_cmd(&author, &["add", "ci.toml"]);
    run_git_test_cmd(&author, &["commit", "--quiet", "-m", "add check step"]);
    let head_sha = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    let owner_dir = git_root.join("lorenzolfm");
    std::fs::create_dir_all(&owner_dir).unwrap();
    let bare = owner_dir.join("garimpo.git");
    run_git_test_cmd(
        &git_root,
        &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
    );

    let (daemon_stop, daemon_task) = spawn_fake_nix_daemon(&sock_path);
    let eval_script = temp.join("eval-empty.sh");
    write_nix_eval_jobs_script(&eval_script, "exit 0\n");

    let body = push_payload(REPO_ID, "lorenzolfm", "feat/worker-restart", &head_sha);
    let (status, resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-worker-restart-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &body)),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let run_id = json["run_id"].as_i64().unwrap();

    let (worker1_stop, worker1_task) = spawn_test_worker(
        &harness.grpc_url,
        &mut control,
        "homelab-restart",
        &state_dir,
        &git_root,
        &eval_script,
        &sock_path,
    )
    .await;

    let running_deadline = tokio::time::Instant::now() + WAIT_MAX;
    loop {
        let current =
            control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
        let check_running = current.jobs.iter().any(|job| {
            job.name == "check"
                && job.state == i32::from(crate::proto::JobState::Running)
                && job.attempt == 1
                && job.max_attempts == 1
        });
        if check_running && marker.exists() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < running_deadline,
            "timed out waiting for final-attempt check job to start: {:?}",
            current.jobs
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    worker1_stop.cancel();
    worker1_task.await.unwrap().unwrap();

    let after_stop =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(
        after_stop.run.as_ref().unwrap().state,
        i32::from(crate::proto::RunState::Running),
        "run must stay running after graceful worker stop"
    );
    let check_after_stop = after_stop.jobs.iter().find(|job| job.name == "check").unwrap();
    assert_eq!(check_after_stop.state, i32::from(crate::proto::JobState::Queued));
    assert_eq!(check_after_stop.attempt, 1);
    assert_eq!(check_after_stop.max_attempts, 2);

    let any_failure_during_stop = harness.mock_state.recorded().await.into_iter().any(|req| {
        req.body.get("conclusion").and_then(serde_json::Value::as_str) == Some("failure")
    });
    assert!(!any_failure_during_stop, "worker stop must never report a failed GitHub check");

    let worker2_options = garimpo_worker::options::RunOptions {
        server: harness.grpc_url.clone(),
        name: "homelab-restart".to_owned(),
        state_dir: state_dir.clone(),
        token_file: None,
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: vec!["homelab-2".to_owned()],
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl: std::time::Duration::from_secs(10),
        job_timeout: std::time::Duration::from_mins(1),
        nix_binary: "nix".to_owned(),
        nix_eval_jobs_binary: eval_script.display().to_string(),
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        batch: None,
    };
    let mut worker2_env = garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal();
    worker2_env.nix_remote = Some(format!("unix://{}", sock_path.display()));
    let worker2_stop = tokio_util::sync::CancellationToken::new();
    let worker2_task = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        worker2_options,
        worker2_env,
        std::time::Duration::from_millis(50),
        worker2_stop.clone(),
    ));

    let finish_deadline = tokio::time::Instant::now() + WAIT_MAX;
    loop {
        let recorded = harness.mock_state.recorded().await;
        let check_completed = recorded.iter().any(|req| {
            req.body.get("status").and_then(serde_json::Value::as_str) == Some("completed")
                && req.body.get("conclusion").and_then(serde_json::Value::as_str) == Some("success")
                && req.body["output"]["title"].as_str() == Some("garimpo (push) / check: passed")
        });
        let run_completed = recorded.iter().any(|req| {
            req.body.get("status").and_then(serde_json::Value::as_str) == Some("completed")
                && req.body.get("conclusion").and_then(serde_json::Value::as_str) == Some("success")
                && req.body["output"]["title"].as_str()
                    == Some("garimpo (push) / all: passed (2/2)")
        });
        if check_completed && run_completed {
            break;
        }
        assert!(
            tokio::time::Instant::now() < finish_deadline,
            "timed out waiting for restarted check to finish with success: {recorded:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let any_failure_ever = harness.mock_state.recorded().await.into_iter().any(|req| {
        req.body.get("conclusion").and_then(serde_json::Value::as_str) == Some("failure")
    });
    assert!(!any_failure_ever, "restarted check must never post a failure Check Run");

    let final_run =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(final_run.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Succeeded));
    let final_check = final_run.jobs.iter().find(|job| job.name == "check").unwrap();
    assert_eq!(final_check.state, i32::from(crate::proto::JobState::Succeeded));
    assert_eq!(final_check.attempt, 2);

    worker2_stop.cancel();
    worker2_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    drop(std::fs::remove_dir_all(&temp));
}

#[tokio::test]
async fn projects_file_sync_boot_resolves_installations_concurrently() {
    let test_database = database::testing::test_database().await;
    let (database, close_pool) =
        database_runtime::Database::build(test_database.database_url(), crate::databases::COMMAND);

    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
    let barrier_route = std::sync::Arc::clone(&barrier);
    let router = axum::Router::new().route(
        "/repos/{owner}/{repo}/installation",
        axum::routing::get(
            move |axum::extract::Path((_owner, repo)): axum::extract::Path<(String, String)>| {
                let barrier = std::sync::Arc::clone(&barrier_route);
                async move {
                    tokio::time::timeout(std::time::Duration::from_secs(5), barrier.wait())
                        .await
                        .expect("projects_file installation lookups must run concurrently");
                    let id = if repo == "alpha" { 901_001_i64 } else { 901_002_i64 };
                    axum::Json(serde_json::json!({ "id": id }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        drop(axum::serve(listener, router).await);
    });

    let github_client = garimpo::github::Client::new(
        database::types::PositiveBigint::try_from(APP_ID).unwrap(),
        test_private_key(),
        format!("http://{address}").parse().unwrap(),
        DETAILS_BASE.parse().unwrap(),
        None,
    )
    .unwrap();

    let path = temp_projects_toml_path("parallel-boot");
    let toml_text = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"alpha\"
repo = \"lorenzolfm/alpha\"
github_repo_id = 810001

[[projects]]
slug = \"beta\"
repo = \"lorenzolfm/beta\"
github_repo_id = 810002
";
    std::fs::write(&path, toml_text).unwrap();

    crate::projects_file::sync_boot(&database, &path, Some(&github_client)).await.unwrap();

    let pool = database.pool();
    let limit = std::num::NonZeroU16::new(20).unwrap();
    let projects = database::within(
        database::Budget::of(1),
        features::ci_projects::list_projects(&pool, limit),
    )
    .await
    .unwrap();
    assert_eq!(projects.len(), 2);
    let alpha =
        &projects.iter().find(|entry| entry.project.slug.as_str() == "alpha").unwrap().project;
    let beta =
        &projects.iter().find(|entry| entry.project.slug.as_str() == "beta").unwrap().project;
    assert_eq!(alpha.installation_id.map(|id| *id), Some(901_001));
    assert_eq!(beta.installation_id.map(|id| *id), Some(901_002));

    drop(std::fs::remove_file(&path));
    server.abort();
    close_pool.close();
}

#[tokio::test]
async fn pr_webhook_fans_out_jobs_with_per_job_check_runs_and_ordered_aggregate_all() {
    let harness = WalkingHarness::start(false).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker = WorkerClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab-2".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "fanout-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                attic: false,
                fuzz: false,
            }),
            labels: vec!["homelab-2".to_owned()],
            max_concurrency: 4,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let head_sha = "111122223333444455556666777788889999aaaa";
    let base_sha = "aaaa999988887777666655554444333322221111";
    let pr_body = pr_payload(
        REPO_ID,
        &serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } }),
        "lorenzolfm",
        "lorenzolfm",
        74,
        head_sha,
        base_sha,
    );
    let (status, accepted_bytes) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-fanout-pr-1"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &pr_body)),
        ],
        pr_body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let accepted: serde_json::Value = serde_json::from_slice(&accepted_bytes).unwrap();
    let eval_job_id = accepted["job_id"].as_i64().unwrap();

    let leased_eval = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased nix-eval job");
    assert_eq!(leased_eval.job.as_ref().unwrap().id, eval_job_id);
    assert_eq!(leased_eval.job.as_ref().unwrap().kind, i32::from(crate::proto::JobKind::NixEval));
    assert_eq!(leased_eval.run.as_ref().unwrap().base_sha.as_deref(), Some(base_sha));

    drop(
        worker
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: eval_job_id,
                    lease_id: leased_eval.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let report_resp = worker
        .report_eval_jobs(bearer_request(
            crate::proto::ReportEvalJobsRequest {
                eval_job_id,
                lease_id: leased_eval.lease_id,
                jobs: vec![
                    crate::proto::NewJobInput {
                        name: "fmtRust".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["homelab-2".to_owned()],
                        spec_json: r#"{"flake_attr":"checks.x86_64-linux.fmtRust"}"#.to_owned(),
                        max_attempts: Some(1),
                    },
                    crate::proto::NewJobInput {
                        name: "clippy".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["homelab-2".to_owned()],
                        spec_json: r#"{"flake_attr":"checks.x86_64-linux.clippy"}"#.to_owned(),
                        max_attempts: Some(1),
                    },
                    crate::proto::NewJobInput {
                        name: "lint".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["homelab-2".to_owned()],
                        spec_json: r#"{"ci_toml_step":"lint"}"#.to_owned(),
                        max_attempts: Some(1),
                    },
                    crate::proto::NewJobInput {
                        name: "mutants".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["homelab-2".to_owned()],
                        spec_json: r#"{"ci_toml_step":"mutants"}"#.to_owned(),
                        max_attempts: Some(1),
                    },
                ],
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(report_resp.jobs.len(), 4);

    drop(
        worker
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: eval_job_id,
                    lease_id: leased_eval.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput {
                            summary_markdown: Some(
                                "Evaluated 2 flake checks and 2 steps.".to_owned(),
                            ),
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let mut children = Vec::new();
    for _ in 0..4 {
        let child = worker
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest {
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .expect("all 4 fanned-out jobs must be leasable in parallel");
        assert_eq!(child.run.as_ref().unwrap().base_sha.as_deref(), Some(base_sha));
        children.push(child);
    }

    for child in &children {
        let job = child.job.as_ref().unwrap();
        drop(
            worker
                .renew_lease(bearer_request(
                    crate::proto::RenewLeaseRequest {
                        job_id: job.id,
                        lease_id: child.lease_id,
                        lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                        mark_running: true,
                    },
                    &bearer,
                ))
                .await
                .unwrap(),
        );
    }

    for child in &children {
        let job = child.job.as_ref().unwrap();
        let outcome = if job.name == "fmtRust" {
            crate::proto::complete_job_request::Outcome::Failed(crate::proto::JobFailedInput {
                exit_code: Some(1),
                summary_markdown: Some("rustfmt diff found".to_owned()),
            })
        } else {
            crate::proto::complete_job_request::Outcome::Succeeded(
                crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
            )
        };
        drop(
            worker
                .complete_job(bearer_request(
                    crate::proto::CompleteJobRequest {
                        job_id: job.id,
                        lease_id: child.lease_id,
                        outcome: Some(outcome),
                        stats: None,
                        summary_json: None,
                    },
                    &bearer,
                ))
                .await
                .unwrap(),
        );
    }

    let expected_names = [
        ("garimpo / all", "failure"),
        ("garimpo / nix-eval", "success"),
        ("garimpo / fmtRust", "failure"),
        ("garimpo / clippy", "success"),
        ("garimpo / lint", "success"),
        ("garimpo / mutants", "success"),
    ];

    let recorded = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let log = harness.mock_state.recorded().await;
            let mut id_to_name = std::collections::BTreeMap::new();
            let mut next_id = 9000_i64;
            for req in &log {
                if req.method == "POST"
                    && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                    && req.body.get("head_sha").and_then(serde_json::Value::as_str)
                        == Some(head_sha)
                {
                    if let Some(name) = req.body.get("name").and_then(serde_json::Value::as_str) {
                        id_to_name.insert(next_id, name.to_owned());
                    }
                    next_id += 1;
                }
            }
            let mut completed_count = 0_usize;
            for req in &log {
                if req.body.get("status").and_then(serde_json::Value::as_str) == Some("completed") {
                    if req.method == "PATCH"
                        && let Some(id_str) =
                            req.path.strip_prefix("/repos/lorenzolfm/garimpo/check-runs/")
                        && let Ok(id) = id_str.parse::<i64>()
                        && id_to_name.contains_key(&id)
                    {
                        completed_count += 1;
                    } else if req.method == "POST"
                        && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                        && req.body.get("head_sha").and_then(serde_json::Value::as_str)
                            == Some(head_sha)
                    {
                        completed_count += 1;
                    }
                }
            }
            if completed_count >= expected_names.len() {
                return log;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("all 5 job check runs and aggregate garimpo / all must complete");

    let mut id_to_name = std::collections::BTreeMap::new();
    let mut next_id = 9000_i64;
    for req in &recorded {
        if req.method == "POST" && req.path == "/repos/lorenzolfm/garimpo/check-runs" {
            if let Some(name) = req.body.get("name").and_then(serde_json::Value::as_str) {
                id_to_name.insert(next_id, name.to_owned());
            }
            next_id += 1;
        }
    }

    let mut completed_order: Vec<(String, String, Option<String>)> = Vec::new();
    for req in &recorded {
        if req.body.get("status").and_then(serde_json::Value::as_str) != Some("completed") {
            continue;
        }
        let conclusion =
            req.body.get("conclusion").and_then(serde_json::Value::as_str).unwrap().to_owned();
        let text = req
            .body
            .get("output")
            .and_then(|out| out.get("text"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let name = if req.method == "POST" {
            req.body.get("name").and_then(serde_json::Value::as_str).unwrap().to_owned()
        } else {
            let id: i64 = req
                .path
                .strip_prefix("/repos/lorenzolfm/garimpo/check-runs/")
                .unwrap()
                .parse()
                .unwrap();
            id_to_name.get(&id).unwrap().clone()
        };
        completed_order.push((name, conclusion, text));
    }

    assert_eq!(completed_order.len(), expected_names.len(), "{completed_order:?}");
    assert_eq!(
        completed_order.last().map(|(name, _, _)| name.as_str()),
        Some("garimpo / all"),
        "garimpo / all must complete strictly after every individual job: {completed_order:?}"
    );
    let agg_text = completed_order.last().unwrap().2.as_deref().unwrap_or("");
    for job_name in ["nix-eval", "fmtRust", "clippy", "lint", "mutants"] {
        assert!(agg_text.contains(job_name), "aggregate table missing {job_name}: {agg_text}");
    }
    for (name, expected_conclusion) in expected_names {
        let found = completed_order.iter().find(|(seen, _, _)| seen == name);
        assert_eq!(
            found.map(|(_, conclusion, _)| conclusion.as_str()),
            Some(expected_conclusion),
            "check run {name} conclusion mismatch in {completed_order:?}"
        );
    }

    let before_sha = "0123456789abcdef0123456789abcdef01234567";
    let push_head = "89abcdef0123456789abcdef0123456789abcdef";
    let push_with_before = serde_json::to_vec(&serde_json::json!({
        "ref": "refs/heads/main",
        "before": before_sha,
        "after": push_head,
        "deleted": false,
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "sender": { "login": "lorenzolfm" }
    }))
    .unwrap();
    let (push_status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-push-before-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &push_with_before)),
        ],
        push_with_before,
    )
    .await;
    assert_eq!(push_status, http::StatusCode::ACCEPTED);
    let leased_push = worker
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("leased push eval job");
    assert_eq!(leased_push.run.as_ref().unwrap().base_sha.as_deref(), Some(before_sha));
}

#[tokio::test]
async fn projects_file_sync_boot_syncs_garimpo_toml_targets_and_skips_missing_or_invalid() {
    let harness = WalkingHarness::start(false).await;
    let elo_toml = r#"
[project]
slug = "elo"
repo_url = "https://github.com/lorenzolfm/elo"
default_branch = "main"

[[fuzz_targets]]
name = "frame"
image = "ghcr.io/lorenzolfm/elo-fuzz:main"
binary = "/targets/frame"
seed_corpus_dir = "/corpus/frame"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024

[[fuzz_targets]]
name = "block"
image = "ghcr.io/lorenzolfm/elo-fuzz:main"
binary = "/targets/block"
seed_corpus_dir = "/corpus/block"
default_duration_seconds = 3600
cpu_millicores = 1000
memory_mib = 1024
"#;
    {
        let mut files = harness.mock_state.files.lock().await;
        files.insert(
            ("lorenzolfm/elo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
            elo_toml.to_owned(),
        );
        files.insert(
            ("lorenzolfm/broken".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
            "not valid toml = [".to_owned(),
        );
    }

    let path = temp_projects_toml_path("sync-garimpo-toml");
    let projects_toml = format!(
        "\
[defaults]
installation_id = {INSTALLATION_ID}
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"elo\"
repo = \"lorenzolfm/elo\"
github_repo_id = 7001

[[projects]]
slug = \"lune\"
repo = \"lorenzolfm/lune\"
github_repo_id = 7002

[[projects]]
slug = \"broken\"
repo = \"lorenzolfm/broken\"
github_repo_id = 7003
"
    );
    std::fs::write(&path, projects_toml).unwrap();

    crate::projects_file::sync_boot(&harness.public_db, &path, Some(&harness.github_client))
        .await
        .unwrap();
    drop(std::fs::remove_file(&path));

    let pool = harness.public_db.pool();
    let elo = database::within(
        database::Budget::of(1),
        features::projects::get_by_slug(&pool, "elo".parse().unwrap()),
    )
    .await
    .unwrap();
    let features::projects::GetProjectOutcome::Found { targets: elo_targets, .. } = elo else {
        panic!("expected elo project");
    };
    let elo_names: std::collections::BTreeSet<&str> =
        elo_targets.iter().filter(|t| t.enabled).map(|t| &*t.name).collect();
    assert_eq!(elo_names, std::collections::BTreeSet::from(["block", "frame"]));

    for slug in ["lune", "broken"] {
        let found = database::within(
            database::Budget::of(1),
            features::projects::get_by_slug(&pool, slug.parse().unwrap()),
        )
        .await
        .unwrap();
        let features::projects::GetProjectOutcome::Found { targets, .. } = found else {
            panic!("expected {slug} project");
        };
        assert!(targets.is_empty(), "{slug} should have no targets, got {targets:?}");
    }
}

#[tokio::test]
async fn default_branch_push_webhook_syncs_garimpo_toml_via_outbox_and_ignores_feature_branch() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    let first_toml = r#"
[project]
slug = "garimpo"
repo_url = "https://github.com/lorenzolfm/garimpo"
default_branch = "main"

[[fuzz_targets]]
name = "cbor_reader"
image = "ghcr.io/lorenzolfm/garimpo-fuzz:main"
binary = "/targets/cbor_reader"
seed_corpus_dir = "/corpus/cbor_reader"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
"#;
    harness.mock_state.files.lock().await.insert(
        ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
        first_toml.to_owned(),
    );

    let feature_push = serde_json::to_vec(&serde_json::json!({
        "ref": "refs/heads/feat/no-sync",
        "before": "0000000000000000000000000000000000000000",
        "after": "1111111111111111111111111111111111111111",
        "deleted": false,
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "sender": { "login": "lorenzolfm" }
    }))
    .unwrap();
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-feature-push-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &feature_push)),
        ],
        feature_push,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);

    let pool = harness.public_db.pool();
    let deadline = tokio::time::Instant::now() + WAIT_MAX;
    loop {
        let recorded = harness.mock_state.recorded().await;
        if recorded.iter().any(|req| req.path.ends_with("/check-runs")) {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for check run");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let after_feature = database::within(
        database::Budget::of(1),
        features::projects::get_by_slug(&pool, "garimpo".parse().unwrap()),
    )
    .await
    .unwrap();
    let features::projects::GetProjectOutcome::Found { targets: feature_targets, .. } =
        after_feature
    else {
        panic!("expected garimpo project");
    };
    assert!(feature_targets.is_empty(), "feature branch push must not sync garimpo.toml");

    let main_push = serde_json::to_vec(&serde_json::json!({
        "ref": "refs/heads/main",
        "before": "1111111111111111111111111111111111111111",
        "after": "2222222222222222222222222222222222222222",
        "deleted": false,
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "sender": { "login": "lorenzolfm" }
    }))
    .unwrap();
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-main-push-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &main_push)),
        ],
        main_push,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);

    let deadline = tokio::time::Instant::now() + WAIT_MAX;
    loop {
        let found = database::within(
            database::Budget::of(1),
            features::projects::get_by_slug(&pool, "garimpo".parse().unwrap()),
        )
        .await
        .unwrap();
        if let features::projects::GetProjectOutcome::Found { targets, .. } = found
            && targets.iter().any(|t| t.enabled && &*t.name == "cbor_reader")
        {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for garimpo.toml sync");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let second_toml = r#"
[project]
slug = "garimpo"
repo_url = "https://github.com/lorenzolfm/garimpo"
default_branch = "main"

[[fuzz_targets]]
name = "seal_open"
image = "ghcr.io/lorenzolfm/garimpo-fuzz:main"
binary = "/targets/seal_open"
seed_corpus_dir = "/corpus/seal_open"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
"#;
    harness.mock_state.files.lock().await.insert(
        ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
        second_toml.to_owned(),
    );

    let second_push = serde_json::to_vec(&serde_json::json!({
        "ref": "refs/heads/main",
        "before": "2222222222222222222222222222222222222222",
        "after": "3333333333333333333333333333333333333333",
        "deleted": false,
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "sender": { "login": "lorenzolfm" }
    }))
    .unwrap();
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-main-push-2"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &second_push)),
        ],
        second_push,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);

    let deadline = tokio::time::Instant::now() + WAIT_MAX;
    loop {
        let found = database::within(
            database::Budget::of(1),
            features::projects::get_by_slug(&pool, "garimpo".parse().unwrap()),
        )
        .await
        .unwrap();
        if let features::projects::GetProjectOutcome::Found { targets, .. } = found {
            let seal_enabled = targets.iter().any(|t| t.enabled && &*t.name == "seal_open");
            let cbor_disabled = targets.iter().any(|t| !t.enabled && &*t.name == "cbor_reader");
            if seal_enabled && cbor_disabled {
                break;
            }
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for second sync");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn apply_repo_config_skips_disabled_project_and_tolerates_same_installation_id() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::connect(harness.grpc_url.clone()).await.unwrap();
    let project_id_raw = harness.register_garimpo_project(&mut control).await;
    let project_id = database::types::ProjectId::try_from(project_id_raw).unwrap();
    let pool = harness.public_db.pool();

    let project = database::within(database::Budget::of(1), async {
        pool.read(async move |connection| {
            database::queries::ci_projects::find_project_by_id(connection, project_id).await
        })
        .await
    })
    .await
    .unwrap()
    .expect("registered garimpo project");

    let toml = r#"
[project]
slug = "garimpo"
repo_url = "https://github.com/lorenzolfm/garimpo"
default_branch = "main"

[[fuzz_targets]]
name = "cbor_reader"
image = "ghcr.io/lorenzolfm/garimpo-fuzz:main"
binary = "/targets/cbor_reader"
seed_corpus_dir = "/corpus/cbor_reader"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
"#;

    let same_install_outcome = database::within(
        database::Budget::of(1),
        garimpo::github::apply_fetched_project_repo_config(
            &pool,
            &project,
            garimpo::github::RepoFileFetch {
                file: garimpo::github::RepoFileLookup::Found(toml.to_owned()),
                refreshed_installation_id: project.installation_id,
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(same_install_outcome, garimpo::github::RepoConfigSyncOutcome::Synced { targets: 1 });

    let found_before_disable = database::within(
        database::Budget::of(1),
        features::projects::get_by_slug(&pool, "garimpo".parse().unwrap()),
    )
    .await
    .unwrap();
    let features::projects::GetProjectOutcome::Found { project: row_before, .. } =
        found_before_disable
    else {
        panic!("expected garimpo project");
    };
    let disabled = database::within(
        database::Budget::of(1),
        features::projects::set_project_enabled(&pool, row_before.public_id, false),
    )
    .await
    .unwrap();
    assert!(matches!(disabled, features::projects::SetProjectEnabledOutcome::Updated(_)));

    let replacement_toml = r#"
[project]
slug = "garimpo"
repo_url = "https://github.com/lorenzolfm/garimpo"
default_branch = "main"

[[fuzz_targets]]
name = "seal_open"
image = "ghcr.io/lorenzolfm/garimpo-fuzz:main"
binary = "/targets/seal_open"
seed_corpus_dir = "/corpus/seal_open"
default_duration_seconds = 1800
cpu_millicores = 1000
memory_mib = 1024
"#;
    let disabled_outcome = database::within(
        database::Budget::of(1),
        garimpo::github::apply_fetched_project_repo_config(
            &pool,
            &project,
            garimpo::github::RepoFileFetch {
                file: garimpo::github::RepoFileLookup::Found(replacement_toml.to_owned()),
                refreshed_installation_id: None,
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(disabled_outcome, garimpo::github::RepoConfigSyncOutcome::ProjectDisabled);

    let after_disabled = database::within(
        database::Budget::of(1),
        features::projects::get_by_slug(&pool, "garimpo".parse().unwrap()),
    )
    .await
    .unwrap();
    let features::projects::GetProjectOutcome::Found { targets: after_targets, .. } =
        after_disabled
    else {
        panic!("expected garimpo project");
    };
    assert!(!after_targets.iter().any(|t| &*t.name == "seal_open"));
}
