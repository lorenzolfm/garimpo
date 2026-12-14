use base64::Engine as _;
use hmac::Mac as _;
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
    let mut mac =
        <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    let digest = mac.finalize().into_bytes();
    let mut hex = String::with_capacity("sha256=".len() + digest.len() * 2);
    hex.push_str("sha256=");
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut hex, "{byte:02x}").unwrap();
    }
    hex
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
    body: serde_json::Value,
}

struct MockGithubState {
    requests: tokio::sync::Mutex<Vec<RecordedRequest>>,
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
            requests: tokio::sync::Mutex::new(Vec::new()),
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
) -> (axum::http::StatusCode, axum::Json<serde_json::Value>) {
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
        body: parsed.clone(),
    });

    if method == axum::http::Method::POST && path.ends_with("/access_tokens") {
        state.verify_jwt(&auth);
        if parsed.get("repositories").is_some()
            && state.fail_first_clone_token.swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "message": "transient clone token 502" })),
            );
        }
        let token = if parsed.get("repositories").is_some() {
            "ghs_short_lived_clone_token_ci_read_only"
        } else {
            "ghs_installation_checks_write_token"
        };
        return (
            axum::http::StatusCode::CREATED,
            axum::Json(serde_json::json!({ "token": token })),
        );
    }

    if method == axum::http::Method::POST && path.ends_with("/check-runs") {
        assert_eq!(auth, "Bearer ghs_installation_checks_write_token");
        if state.fail_first_check_run_create.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "message": "transient upstream 502" })),
            );
        }
        let id = state.next_check_run_id.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        return (axum::http::StatusCode::CREATED, axum::Json(serde_json::json!({ "id": id })));
    }

    if method == axum::http::Method::PATCH && path.contains("/check-runs/") {
        assert_eq!(auth, "Bearer ghs_installation_checks_write_token");
        if parsed.get("status").and_then(serde_json::Value::as_str) == Some("in_progress")
            && state.fail_first_in_progress.swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "message": "transient in_progress 502" })),
            );
        }
        let id: i64 = path.rsplit('/').next().unwrap().parse().unwrap();
        return (axum::http::StatusCode::OK, axum::Json(serde_json::json!({ "id": id })));
    }

    (
        axum::http::StatusCode::NOT_FOUND,
        axum::Json(serde_json::json!({ "message": "unexpected mock route" })),
    )
}

struct WalkingHarness {
    _test_database: database::testing::TestDatabase,
    webhook_addr: std::net::SocketAddr,
    grpc_url: String,
    mock_state: std::sync::Arc<MockGithubState>,
    _mock_handle: tokio::task::JoinHandle<()>,
    _drain: stop::Drain,
    _tasks: stop::Tasks,
}

impl WalkingHarness {
    async fn start(fail_first_check_create: bool) -> Self {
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

        let github_client = std::sync::Arc::new(
            garimpo::github::Client::new(
                database::types::PositiveBigint::try_from(APP_ID).unwrap(),
                test_private_key(),
                format!("http://{mock_addr}").parse().unwrap(),
                DETAILS_BASE.parse().unwrap(),
                None,
            )
            .unwrap(),
        );

        let cipher = std::sync::Arc::new(seal::testing::cipher());
        let indexes = std::sync::Arc::new(blind_index::testing::indexes());
        let mut watches =
            garimpo::watch::Builder::bounded(crate::testing::STREAMS_MAX, crate::testing::IDLE_MAX);
        let run_watch = watches.hub::<features::ci_watch::RunWatch>();
        let job_logs_watch = watches.hub::<features::ci_watch::JobLogsWatch>();
        let watches = watches.build();

        let cloned = std::sync::Arc::clone(&github_client);
        let minter: std::sync::Arc<dyn features::github::CloneTokenMinter> = cloned;
        let app_state = handlers::state::AppState {
            database: public_db.pool(),
            cipher,
            indexes,
            run_watch,
            job_logs_watch,
            clone_token_minter: Some(minter),
        };
        let webhook_state = handlers::rest::webhook::WebhookState {
            database: public_db.pool(),
            secret: std::sync::Arc::new(WEBHOOK_SECRET.parse().unwrap()),
            trusted_senders: std::sync::Arc::new(features::github::TrustedSenders::default_owner()),
        };

        let grpc_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let grpc_addr = grpc_listener.local_addr().unwrap();
        let webhook_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let webhook_addr = webhook_listener.local_addr().unwrap();

        let outbox = garimpo::outbox::Outbox::new(garimpo::messages::HANDLERS)
            .unwrap()
            .polling_every(std::time::Duration::from_millis(50));
        let outbox_context =
            garimpo::outbox::Context { database: outbox_db, github: Some(github_client) };

        let mut tasks = stop::Tasks::new();
        let (draining, drain) = stop::Draining::within(&tasks);
        let watch_sessions = sessions.clone();
        tasks.spawn("watch", |stop| garimpo::watch::run(watches, public_db, watch_sessions, stop));
        tasks.spawn("outbox", |stop| garimpo::outbox::run(outbox, outbox_context, sessions, stop));
        tasks.spawn("gRPC", |stop| {
            crate::serve::grpc(grpc_listener, app_state, draining, stop.closed())
        });
        tasks.spawn("webhook", |stop| {
            crate::serve::webhook(webhook_listener, webhook_state, stop.closed())
        });

        Self {
            _test_database: test_database,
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

#[tokio::test]
async fn push_reports_queued_in_progress_completed_with_retry_clone_token_and_ansi_tail() {
    let harness = WalkingHarness::start(true).await;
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
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                attic: false,
            }),
            labels: vec!["homelab-2".to_owned()],
            max_concurrency: 2,
            accepting_work: true,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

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

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let run =
                control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
            if run.jobs.first().and_then(|job| job.github_check_run_id) == Some(9000) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("outbox retries transient 502 and stores github_check_run_id=9000");

    let recorded_after_queued = harness.mock_state.recorded().await;
    let create_attempts: Vec<&RecordedRequest> = recorded_after_queued
        .iter()
        .filter(|req| req.method == "POST" && req.path == "/repos/lorenzolfm/garimpo/check-runs")
        .collect();
    assert_eq!(create_attempts.len(), 2, "expected 1 failed 502 + 1 retried 201");
    assert_eq!(create_attempts[1].body["name"], "garimpo / nix flake check");
    assert_eq!(create_attempts[1].body["head_sha"], head_sha);
    assert_eq!(create_attempts[1].body["status"], "queued");
    assert_eq!(create_attempts[1].body["details_url"], expected_details_url);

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
        .expect("leased job assignment");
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

    let renewed = worker
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id: leased.lease_id,
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(!renewed.cancel_requested);

    let in_progress = wait_for_check_event(
        &harness.mock_state,
        "PATCH",
        "in_progress",
        "/repos/lorenzolfm/garimpo/check-runs/9000",
    )
    .await;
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

    let completed_rpc = worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: leased.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput {
                        summary_markdown: Some("`nix flake check -L` passed in 12.3s.".to_owned()),
                    },
                )),
                stats: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(completed_rpc.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));

    let completed_check = wait_for_check_event(
        &harness.mock_state,
        "PATCH",
        "completed",
        "/repos/lorenzolfm/garimpo/check-runs/9000",
    )
    .await;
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
            if run.jobs.first().and_then(|job| job.github_check_run_id) == Some(9001) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("completed failing job stores github_check_run_id=9001");

    let failed_check = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let found = harness.mock_state.recorded().await.into_iter().find(|req| {
                req.body.get("status").and_then(serde_json::Value::as_str) == Some("completed")
                    && ((req.method == "POST"
                        && req.path == "/repos/lorenzolfm/garimpo/check-runs"
                        && req.body.get("head_sha").and_then(serde_json::Value::as_str)
                            == Some(failing_sha))
                        || (req.method == "PATCH"
                            && req.path == "/repos/lorenzolfm/garimpo/check-runs/9001"))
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
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                attic: false,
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

    let queued_a = wait_for_check_event(
        &harness.mock_state,
        "POST",
        "queued",
        "/repos/lorenzolfm/garimpo/check-runs",
    )
    .await;
    assert_eq!(queued_a.body["head_sha"], sha_a);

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
                    && req.path == "/repos/lorenzolfm/garimpo/check-runs/9000"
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
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    let completed_a = wait_for_check_event(
        &harness.mock_state,
        "PATCH",
        "completed",
        "/repos/lorenzolfm/garimpo/check-runs/9000",
    )
    .await;
    assert_eq!(completed_a.body["conclusion"], "success");

    tokio::time::sleep(std::time::Duration::from_millis(1_500)).await;
    let patches_a: Vec<String> = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|req| {
            req.method == "PATCH" && req.path == "/repos/lorenzolfm/garimpo/check-runs/9000"
        })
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
    let job_b = json_b["job_id"].as_i64().unwrap();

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
    let in_progress_b = wait_for_check_event(
        &harness.mock_state,
        "PATCH",
        "in_progress",
        "/repos/lorenzolfm/garimpo/check-runs/9001",
    )
    .await;
    assert_eq!(in_progress_b.body["status"], "in_progress");

    drop(control.revoke_worker(crate::proto::RevokeWorkerRequest { worker_id }).await.unwrap());

    let revoked_check = wait_for_check_event(
        &harness.mock_state,
        "PATCH",
        "completed",
        "/repos/lorenzolfm/garimpo/check-runs/9001",
    )
    .await;
    assert_eq!(revoked_check.body["conclusion"], "failure");
}
