use base64::Engine as _;
use http_body_util::BodyExt as _;

mod machine_minutes;
mod webhook_recovery;

type ControlClient =
    crate::proto::control_service_client::ControlServiceClient<crate::test_admin::Channel>;
type ProjectsClient =
    crate::proto::projects_service_client::ProjectsServiceClient<crate::test_admin::Channel>;
type WorkerClient =
    crate::proto::worker_service_client::WorkerServiceClient<tonic::transport::Channel>;

const WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const WEBHOOK_SECRET: &str = "test-github-webhook-secret-value";
const REPO_ID: i64 = 424_242;
const INSTALLATION_ID: i64 = 777_888;
const APP_ID: i64 = 123_456;
const DETAILS_BASE: &str = "https://garimpo.example.ts.net";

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
    let (status, _, bytes) = send_with_headers(addr, method, path, headers, body).await;
    (status, bytes)
}

async fn send_with_headers(
    addr: std::net::SocketAddr,
    method: http::Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (http::StatusCode, http::HeaderMap, Vec<u8>) {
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
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    driver.abort();
    (status, headers, bytes)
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

#[derive(Debug, Clone)]
struct MockCheckRun {
    id: i64,
    name: String,
    head_sha: String,
    external_id: Option<String>,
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
    timeout_first_check_run_create_after_creating: std::sync::atomic::AtomicBool,
    fail_first_clone_token: std::sync::atomic::AtomicBool,
    fail_first_contents_fetch: std::sync::atomic::AtomicBool,
    fail_first_in_progress: std::sync::atomic::AtomicBool,
    reject_annotations: std::sync::atomic::AtomicBool,
    next_check_run_id: std::sync::atomic::AtomicI64,
    created_check_runs: tokio::sync::Mutex<Vec<MockCheckRun>>,
    open_pulls: tokio::sync::Mutex<Vec<serde_json::Value>>,
    pull_request_labels: tokio::sync::Mutex<std::collections::BTreeMap<u64, Vec<String>>>,
    hook: webhook_recovery::MockHook,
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
            timeout_first_check_run_create_after_creating: std::sync::atomic::AtomicBool::new(
                false,
            ),
            fail_first_clone_token: std::sync::atomic::AtomicBool::new(false),
            fail_first_contents_fetch: std::sync::atomic::AtomicBool::new(false),
            fail_first_in_progress: std::sync::atomic::AtomicBool::new(false),
            reject_annotations: std::sync::atomic::AtomicBool::new(false),
            next_check_run_id: std::sync::atomic::AtomicI64::new(9000),
            created_check_runs: tokio::sync::Mutex::new(Vec::new()),
            open_pulls: tokio::sync::Mutex::new(Vec::new()),
            pull_request_labels: tokio::sync::Mutex::new(std::collections::BTreeMap::new()),
            hook: webhook_recovery::MockHook::default(),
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
        if state.fail_first_contents_fetch.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return (
                axum::http::StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "message": "transient contents 502" })),
            )
                .into_response();
        }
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

    if method == axum::http::Method::POST
        && path == "/graphql"
        && parsed["query"].as_str().is_some_and(|query| query.contains("pullRequests("))
    {
        assert_eq!(auth, "Bearer ghs_short_lived_clone_token_ci_read_only");
        let variables = &parsed["variables"];
        assert_eq!(variables["owner"], "lorenzolfm");
        assert_eq!(variables["repo"], "garimpo");
        let size = usize::try_from(variables["size"].as_u64().unwrap()).unwrap();
        let after = variables["after"].as_str().map_or(0, |v| v.parse::<u64>().unwrap());
        let pulls = state.open_pulls.lock().await;
        let mut remaining = pulls.iter().filter(|pull| pull["number"].as_u64().unwrap() > after);
        let nodes: Vec<_> = remaining
            .by_ref()
            .take(size)
            .map(|pull| {
                serde_json::json!({
                    "number": pull["number"],
                    "headRefOid": pull["head"]["sha"],
                    "updatedAt": pull["updated_at"],
                    "body": pull["body"],
                })
            })
            .collect();
        let end = nodes.last().map(|node| node["number"].to_string());
        return axum::Json(serde_json::json!({"data":{"repository":{"pullRequests":{
            "nodes": nodes,
            "pageInfo":{"hasNextPage":remaining.next().is_some(), "endCursor":end}
        }}}}))
        .into_response();
    }

    if method == axum::http::Method::GET
        && let Some(number) = path.strip_prefix("/repos/lorenzolfm/garimpo/pulls/")
    {
        assert_eq!(auth, "Bearer ghs_short_lived_clone_token_ci_read_only");
        let number: u64 = number.parse().unwrap();
        let labels = state.pull_request_labels.lock().await.get(&number).cloned();
        let labels: Vec<_> = labels
            .unwrap_or_default()
            .into_iter()
            .map(|name| serde_json::json!({ "id": 1, "name": name, "color": "ededed" }))
            .collect();
        return axum::Json(serde_json::json!({ "number": number, "labels": labels }))
            .into_response();
    }

    if method == axum::http::Method::GET
        && let Some(relative) = path.strip_prefix("/repos/lorenzolfm/garimpo/git/")
    {
        assert_eq!(auth, "Bearer ghs_short_lived_clone_token_ci_read_only");
        if relative == "ref/heads/topic/ci" {
            return axum::Json(serde_json::json!({
                "ref":"refs/heads/topic/ci", "object":{"sha":"a".repeat(40)}
            }))
            .into_response();
        }
        if let Some(sha) = relative.strip_prefix("commits/") {
            return axum::Json(serde_json::json!({ "sha":sha })).into_response();
        }
        return axum::http::StatusCode::NOT_FOUND.into_response();
    }
    if method == axum::http::Method::GET
        && let Some(rest) = path.strip_prefix("/app/hook/deliveries")
    {
        state.verify_jwt(&auth);
        return state.hook.respond(rest, uri.query().unwrap_or(""));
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

    if method == axum::http::Method::GET
        && let Some(rest) = path.strip_prefix("/repos/")
        && let Some((_, commit_part)) = rest.split_once("/commits/")
        && let Some(head_sha) = commit_part.strip_suffix("/check-runs")
    {
        if state.token_per_installation.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(
                auth.starts_with("Bearer ghs_checks_token_inst_"),
                "unexpected check-runs auth header: {auth}"
            );
        } else {
            assert_eq!(auth, "Bearer ghs_installation_checks_write_token");
        }
        let check_name = uri.query().and_then(|query| {
            query.split('&').find_map(|pair| {
                pair.strip_prefix("check_name=").map(|encoded| {
                    encoded.replace("%20", " ").replace("%2F", "/").replace("%2f", "/")
                })
            })
        });
        let matching: Vec<serde_json::Value> = state
            .created_check_runs
            .lock()
            .await
            .iter()
            .filter(|run| {
                run.head_sha == head_sha
                    && check_name.as_deref().is_none_or(|wanted| run.name == wanted)
            })
            .map(|run| {
                serde_json::json!({
                    "id": run.id,
                    "external_id": run.external_id,
                })
            })
            .collect();
        return (
            axum::http::StatusCode::OK,
            axum::Json(serde_json::json!({
                "total_count": matching.len(),
                "check_runs": matching,
            })),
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
        state.created_check_runs.lock().await.push(MockCheckRun {
            id,
            name: parsed["name"].as_str().unwrap_or_default().to_owned(),
            head_sha: parsed["head_sha"].as_str().unwrap_or_default().to_owned(),
            external_id: parsed["external_id"].as_str().map(ToOwned::to_owned),
        });
        if state
            .timeout_first_check_run_create_after_creating
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            tokio::time::sleep(std::time::Duration::from_secs(9)).await;
        }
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
        if parsed["status"] == "in_progress" && parsed["name"] == "garimpo / nix-eval" {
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
        if parsed["output"].get("annotations").is_some()
            && state.reject_annotations.load(std::sync::atomic::Ordering::SeqCst)
        {
            return (
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                axum::Json(serde_json::json!({ "message": "invalid annotations" })),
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

pub(super) fn mock_client(
    mock_addr: std::net::SocketAddr,
) -> std::sync::Arc<garimpo::github::Client> {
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
    signed_in: tokio::sync::OnceCell<crate::test_admin::Channel>,
    close_badges: database_runtime::Closer,
    test_database: database::testing::TestDatabase,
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
    async fn signed_in(&self) -> crate::test_admin::Channel {
        crate::testing::signed_in(&self.signed_in, &self.test_database, &self.grpc_url).await
    }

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
        let cloned_fetcher = std::sync::Arc::clone(&github_client);
        let fetcher: std::sync::Arc<dyn features::github::RepoFileFetcher> = cloned_fetcher;
        let cloned_opener = std::sync::Arc::clone(&github_client);
        let opener: std::sync::Arc<dyn features::insights::IssueOpener> = cloned_opener;
        let trusted_senders = std::sync::Arc::new(trusted_senders);
        let app_state = handlers::state::AppState {
            database: public_db.pool(),
            cipher,
            indexes,
            commit: features::admin_logs::RunningCommit::NONE,
            run_watch,
            job_logs_watch,
            job_logs: features::job_logs::new().0,
            clone_token_minter: Some(minter),
            accessible_repo_lister: Some(lister),
            repo_file_fetcher: Some(fetcher),
            issue_opener: Some(opener),
            cache_url: None,
            nar_writer: None,
            nar_reader: None,
            cache_upload_limiter: std::sync::Arc::new(features::nix_cache::RunUploadLimiter::new()),
            cache_machine_max_bytes: features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT,
            notification_sender: None,
            webhook_trusted_senders: std::sync::Arc::clone(&trusted_senders),
        };
        let (badges, close_badges) = database_runtime::Database::build(
            test_database.database_url(),
            database_runtime::PoolOptions::new("test-badges", std::num::NonZeroU16::MIN, wait),
        );
        let webhook_state = handlers::rest::webhook::WebhookState {
            badges: badges.pool(),
            database: public_db.pool(),
            secret: std::sync::Arc::new(WEBHOOK_SECRET.parse().unwrap()),
            trusted_senders,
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
            notifications: None,
        };

        let mut tasks = stop::Tasks::new();
        let (draining, drain) = stop::Draining::within(&tasks);
        let watch_sessions = sessions.clone();
        let watch_db = public_db.clone();
        tasks.spawn("watch", |stop| garimpo::watch::run(watches, watch_db, watch_sessions, stop));
        tasks.spawn("outbox", |stop| garimpo::outbox::run(outbox, outbox_context, sessions, stop));
        tasks.spawn("gRPC", |stop| crate::serve::grpc(grpc_listener, app_state, draining, stop));
        tasks.spawn("webhook", |stop| {
            crate::serve::webhook(webhook_listener, webhook_state, stop.closed())
        });

        Self {
            close_badges,
            signed_in: tokio::sync::OnceCell::new(),
            test_database,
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
                default_labels: vec!["ci-server".to_owned()],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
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
                ..Default::default()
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
async fn webhook_badges_only_show_the_latest_public_default_branch_run() {
    let harness = WalkingHarness::start(false).await;
    let addr = harness.webhook_addr;
    let public = super::rest_tests::upsert_badge_project(
        harness.signed_in().await,
        "demo",
        91001,
        false,
        "stable",
    )
    .await;
    let private = super::rest_tests::upsert_badge_project(
        harness.signed_in().await,
        "secret",
        91002,
        true,
        "main",
    )
    .await;
    let token = private.badge_token.unwrap();
    let (db, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    for (id, branch, state) in
        [(1, "stable", "failed"), (2, "stable", "succeeded"), (3, "other", "failed")]
    {
        super::rest_tests::insert_run(
            &db,
            public.id,
            &format!("018f0000-0000-7000-8000-{id:012}"),
            &format!("refs/heads/{branch}"),
            state,
        )
        .await;
    }
    db.execute(
        "INSERT INTO runs \
         (public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number, \
          actor, state, version, created_at, updated_at) \
         VALUES ('018f0000-0000-7000-8000-000000000004', $1, 'pull_request', \
                 'refs/pull/42/head', repeat('a', 40), repeat('b', 40), 42, \
                 'alice', 'pending', 1, now(), now())",
        &[&public.id],
    )
    .await
    .unwrap();
    for (id, trigger_event) in [(5, "idle"), (6, "schedule"), (7, "manual")] {
        db.execute(
            "INSERT INTO runs \
             (public_id, project_id, trigger_event, ref_name, head_sha, actor, state, version, \
              created_at, started_at, finished_at, updated_at) \
             VALUES ($1::text::uuid, $2, $3::text::run_trigger_event, 'refs/heads/stable', \
                     repeat('a', 40), 'alice', 'failed', 1, now(), now(), now(), now())",
            &[&format!("018f0000-0000-7000-8000-{id:012}"), &public.id, &trigger_event],
        )
        .await
        .unwrap();
    }

    for path in [
        "/badges/demo.svg",
        "/badges/demo.svg?branch=other",
        "/badges/demo.svg?branch=other&branch=other&token=%FF",
    ] {
        let (status, headers, body) =
            send_with_headers(addr, http::Method::GET, path, &[], Vec::new()).await;
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(headers["content-type"], "image/svg+xml; charset=utf-8");
        assert_eq!(headers["cache-control"], super::rest_tests::BADGE_CACHE_CONTROL);
        assert_eq!(headers["x-content-type-options"], "nosniff");
        let svg = String::from_utf8(body).unwrap();
        assert!(svg.contains("<title>garimpo: passing</title>"), "{svg}");
    }
    let path = "/badges/demo.svg?label=ci%20%26%20cd";
    let (status, get_headers, body) =
        send_with_headers(addr, http::Method::GET, path, &[], Vec::new()).await;
    assert_eq!(status, http::StatusCode::OK);
    let svg = String::from_utf8(body).unwrap();
    assert!(svg.contains("<title>ci &amp; cd: passing</title>"), "{svg}");
    let (status, head_headers, body) =
        send_with_headers(addr, http::Method::HEAD, path, &[], Vec::new()).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(body, Vec::<u8>::new());
    for name in ["content-type", "content-length", "cache-control", "x-content-type-options"] {
        assert_eq!(head_headers[name], get_headers[name], "{name}");
    }

    let (status, headers, missing_body) =
        send_with_headers(addr, http::Method::GET, "/badges/missing.svg", &[], Vec::new()).await;
    assert_eq!(status, http::StatusCode::NOT_FOUND);
    assert_eq!(headers["cache-control"], super::rest_tests::BADGE_CACHE_CONTROL);
    for path in [
        "/badges/secret.svg",
        &format!("/badges/secret.svg?token={token}"),
        "/badges/demo",
        "/badges/%FF.svg",
        "/badges/!.svg",
        "/badges/demo/extra.svg",
        "/badges/missing/fuzz.svg",
        "/badges/secret/fuzz.svg",
        "/badges/!/fuzz.svg",
    ] {
        let (status, headers, body) =
            send_with_headers(addr, http::Method::GET, path, &[], Vec::new()).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND, "{path}");
        assert_eq!(headers["cache-control"], super::rest_tests::BADGE_CACHE_CONTROL, "{path}");
        assert_eq!(body, missing_body, "{path}");
        let (status, _) = send_http(addr, http::Method::HEAD, path, &[], Vec::new()).await;
        assert_eq!(status, http::StatusCode::NOT_FOUND, "{path}");
    }
    harness.close_badges.close();
    for path in ["/badges/demo.svg", "/badges/demo/fuzz.svg"] {
        let (status, headers, _) =
            send_with_headers(addr, http::Method::GET, path, &[], Vec::new()).await;
        assert_eq!(status, http::StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert_eq!(headers["cache-control"], super::rest_tests::BADGE_CACHE_CONTROL, "{path}");
        let (status, _) = send_http(addr, http::Method::POST, path, &[], Vec::new()).await;
        assert_eq!(status, http::StatusCode::METHOD_NOT_ALLOWED, "{path}");
        for method in [http::Method::GET, http::Method::HEAD] {
            let (status, _) = send_http(addr, method, path, &[], vec![1]).await;
            assert_eq!(status, http::StatusCode::PAYLOAD_TOO_LARGE, "{path}");
        }
    }
    let (status, _) =
        send_http(addr, http::Method::POST, "/webhooks/grafana", &[], Vec::new()).await;
    assert_eq!(status, http::StatusCode::NOT_FOUND);
}

async fn fuzz_badge_title(addr: std::net::SocketAddr) -> String {
    let path = "/badges/demo/fuzz.svg";
    let (status, headers, body) =
        send_with_headers(addr, http::Method::GET, path, &[], Vec::new()).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(headers["content-type"], "image/svg+xml; charset=utf-8");
    assert_eq!(headers["cache-control"], super::rest_tests::BADGE_CACHE_CONTROL);
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let svg = String::from_utf8(body).unwrap();
    let (_, rest) = svg.split_once("<title>").unwrap();
    let (title, _) = rest.split_once("</title>").unwrap();
    title.to_owned()
}

#[tokio::test]
async fn webhook_fuzz_badge_shows_the_worst_latest_result_of_the_enabled_targets() {
    let harness = WalkingHarness::start(false).await;
    let addr = harness.webhook_addr;
    let project = super::rest_tests::upsert_badge_project(
        harness.signed_in().await,
        "demo",
        91001,
        false,
        "stable",
    )
    .await;
    let (db, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let mut targets = Vec::new();
    for (name, enabled) in [("parser", true), ("codec", true), ("retired", false)] {
        let row = db
            .query_one(
                "INSERT INTO targets \
                 (public_id, project_id, name, kind, cpu_millicores, memory_mib, \
                  default_duration_seconds, enabled, created_at, updated_at) \
                 VALUES (uuidv7(), $1, $2::text::target_name, 'fuzz', 1000, 512, 60, $3, \
                         now(), now()) \
                 RETURNING id",
                &[&project.id, &name, &enabled],
            )
            .await
            .unwrap();
        targets.push(row.get::<_, i64>(0));
    }
    let [parser, codec, retired] = targets[..] else {
        unreachable!("three targets were inserted");
    };
    let mut run_number = 0;
    let mut fuzzed = async |target: i64, branch: &str, state: &str| {
        run_number += 1;
        let public_id = format!("018f0000-0000-7000-8000-{run_number:012}");
        let ref_name = format!("refs/heads/{branch}");
        super::rest_tests::insert_run(&db, project.id, &public_id, &ref_name, "pending").await;
        db.execute(
            "INSERT INTO jobs \
             (public_id, run_id, target_id, name, kind, depends_on, required_arch, \
              required_labels, spec_json, state, attempt, max_attempts, lease_id, summary_json, \
              created_at, finished_at, updated_at) \
             SELECT uuidv7(), id, $2, 'fuzz:target', 'fuzz', '{}', 'x86_64', '{}', '{}', \
                    $3::text::job_state, 0, 1, 0, '{}', now(), \
                    CASE WHEN $3::text = 'queued' THEN NULL ELSE now() END, now() \
               FROM runs WHERE public_id = $1::text::uuid",
            &[&public_id, &target, &state],
        )
        .await
        .unwrap();
    };

    assert_eq!(fuzz_badge_title(addr).await, "garimpo fuzz: unknown");
    fuzzed(retired, "stable", "cancelled").await;
    fuzzed(parser, "other", "cancelled").await;
    assert_eq!(fuzz_badge_title(addr).await, "garimpo fuzz: unknown");
    fuzzed(parser, "stable", "queued").await;
    fuzzed(codec, "stable", "cancelled").await;
    assert_eq!(fuzz_badge_title(addr).await, "garimpo fuzz: pending");
    fuzzed(parser, "stable", "cancelled").await;
    assert_eq!(fuzz_badge_title(addr).await, "garimpo fuzz: cancelled");

    let path = "/badges/demo/fuzz.svg?label=fuzzing";
    let (status, body) = send_http(addr, http::Method::GET, path, &[], Vec::new()).await;
    assert_eq!(status, http::StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("<title>fuzzing: cancelled</title>"));
    let (status, body) = send_http(addr, http::Method::HEAD, path, &[], Vec::new()).await;
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(body, Vec::<u8>::new());
}

#[tokio::test]
async fn webhook_listener_enforces_route_isolation_hmac_dedup_and_fail_closed_trust() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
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

    let valid_push = push_payload(REPO_ID, "lorenzolfm", "main", sha_a);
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
    let mut control = ControlClient::new(harness.signed_in().await);
    let mut worker = WorkerClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["ci-server".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "ci-server-worker".to_owned(),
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
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec!["ci-server".to_owned()],
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    (control, worker, paired.bearer_token)
}

async fn wait_for_lease(
    worker: &mut WorkerClient,
    bearer: &str,
) -> Result<crate::proto::LeasedJobAssignment, tonic::Status> {
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let request = crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                lane: None,
            };
            let response = worker.lease_job(bearer_request(request, bearer)).await?;
            if let Some(assignment) = response.into_inner().assignment {
                break Ok(assignment);
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("timed out waiting for a lease")
}

async fn wait_until_handled<M: features::outbox::Message>(
    pool: &database::Pool,
    field: &str,
    value: &str,
) {
    tokio::time::timeout(WAIT_MAX, async {
        while database::within(
            database::Budget::of(1),
            pool.read(async |connection| {
                database::queries::outbox::has_live_with_field(connection, M::ADDRESS, field, value)
                    .await
            }),
        )
        .await
        .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {:?} with {field} {value}", M::ADDRESS));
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
        notifications: None,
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

    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
    let mut created: Vec<_> = requests
        .iter()
        .filter(|req| req.path.ends_with("/check-runs"))
        .map(|req| {
            (
                req.body["name"].as_str().unwrap().to_owned(),
                req.body["external_id"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    created.sort_unstable();
    assert_eq!(
        created,
        [
            ("garimpo / all".to_owned(), format!("run-{}", *run)),
            ("garimpo / nix-eval".to_owned(), (*job).to_string()),
        ]
    );
    let updates: Vec<_> = requests
        .iter()
        .filter(|req| req.path.contains("/check-runs/"))
        .map(|req| (req.body["name"].as_str().unwrap(), req.body["status"].as_str().unwrap()))
        .collect();
    assert_eq!(updates, [("garimpo / nix-eval", "completed"), ("garimpo / all", "completed"),]);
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
    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
    let blocked = harness.mock_state.in_progress_response.lock().await;
    start_push_job(&mut worker, &bearer, job_id, leased.lease_id).await;

    wait_for_check_event(&harness.mock_state, "PATCH", "in_progress", &path).await;
    succeed_push_job(&mut worker, &bearer, job_id, leased.lease_id, None).await;

    let job = database::types::JobId::try_from(job_id).unwrap();
    let deliver = |message| deliver_from_another_reporter(&harness, message);
    let deferred = deliver(features::github::ReportCheckRun::completed(job)).await.unwrap_err();
    assert_eq!(
        deferred.downcast_ref(),
        Some(&garimpo::outbox::Deferred("waiting for an earlier job check run update"))
    );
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
    assert!(created_names.contains(&"garimpo / all"), "{created_names:?}");
    assert!(created_names.contains(&"garimpo / nix-eval"), "{created_names:?}");
    for req in &create_attempts[1..] {
        assert_eq!(req.body["head_sha"], head_sha);
        assert_eq!(req.body["status"], "queued");
        assert_eq!(req.body["details_url"], expected_details_url);
    }

    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
    assert_eq!(in_progress.body["name"], "garimpo / nix-eval");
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
            position: None,
            received_at: None,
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
    assert_eq!(completed_check.body["name"], "garimpo / nix-eval");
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
    assert_eq!(completed_aggregate.body["name"], "garimpo / all");
    assert_eq!(completed_aggregate.body["conclusion"], "success");

    let failing_sha = "fedcba9876543210fedcba9876543210fedcba98";
    let fail_body = push_payload(REPO_ID, "lorenzolfm", "main", failing_sha);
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

    let leased_fail = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
                            == Some("garimpo / nix-eval"))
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
    let mut control = ControlClient::new(harness.signed_in().await);
    let mut worker = WorkerClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["ci-server".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "ci-server-rollback".to_owned(),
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
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec!["ci-server".to_owned()],
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let worker_id = paired.worker.unwrap().id;
    let bearer = paired.bearer_token;

    let sha_a = "aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111";
    let body_a = push_payload(REPO_ID, "lorenzolfm", "main", sha_a);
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

    let config_path = format!("/contents/{}", features::github::REPO_CONFIG_PATH);
    let deadline = tokio::time::Instant::now() + WAIT_MAX;
    while !harness
        .mock_state
        .recorded()
        .await
        .iter()
        .any(|req| req.method == "GET" && req.path.ends_with(&config_path))
    {
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for config sync");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    harness.mock_state.fail_first_clone_token.store(true, std::sync::atomic::Ordering::SeqCst);
    let err = wait_for_lease(&mut worker, &bearer)
        .await
        .err()
        .expect("lease_job must fail when clone token minting fails");
    assert_eq!(err.code(), tonic::Code::Unavailable);

    let leased_a = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
                                == Some("garimpo / all")))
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
    let body_b = push_payload(REPO_ID, "lorenzolfm", "main", sha_b);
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
                    labels: vec!["ci-server".to_owned()],
                    ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                    machine_name: None,
                    code_rule: Some(crate::proto::WorkerCodeRule {
                        rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                    }),
                })
                .await
                .unwrap()
                .into_inner();
            let extra_paired = worker
                .pair(crate::proto::PairRequest {
                    pairing_token: extra_pairing.token,
                    name: format!("ci-server-rollback-{attempt}"),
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
                        fuzz: false,
                        batch_lane: None,
                    }),
                    labels: vec!["ci-server".to_owned()],
                    max_concurrency: 1,
                    accepting_work: true,
                    budget: None,
                    supports_budget_leasing: false,
                })
                .await
                .unwrap()
                .into_inner();
            (extra_paired.worker.unwrap().id, extra_paired.bearer_token)
        };
        let leased_b = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
default_labels = [\"ci-server\"]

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
    let mut control = ControlClient::new(harness.signed_in().await);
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
default_labels = [\"ci-server\", \"nix\"]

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
            labels: vec!["ci-server".to_owned(), "nix".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 300, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "ci-server".to_owned(),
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
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec!["ci-server".to_owned(), "nix".to_owned()],
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let leased = wait_for_lease(&mut worker, &paired.bearer_token).await.unwrap();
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
default_labels = [\"ci-server\"]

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
default_labels = [\"ci-server\"]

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
    let mut control = ControlClient::new(harness.signed_in().await);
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
            labels: vec!["ci-server".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 300, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "ci-server".to_owned(),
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
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec!["ci-server".to_owned()],
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let leased = wait_for_lease(&mut worker, &paired.bearer_token).await.unwrap();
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
default_labels = [\"ci-server\"]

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

    let mut control = ControlClient::new(harness.signed_in().await);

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
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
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
                reuse_key: None,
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

    let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
    let repo = database::types::GithubRepoName::try_from("garimpo").unwrap();
    harness.github_client.evict_cached_installation(&owner, &repo).await;
    harness.mock_state.fail_installation_lookup.store(true, std::sync::atomic::Ordering::SeqCst);
    let toml_v2 = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"ci-server\", \"nix\"]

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
    assert_eq!(after_transient[0].default_labels, vec!["ci-server", "nix"]);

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

    let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
    let repo = database::types::GithubRepoName::try_from("cached-override").unwrap();
    let resolved = harness.github_client.resolve_repo_installation(&owner, &repo).await.unwrap();
    assert_eq!(
        resolved,
        garimpo::github::RepoInstallation::Installed(
            database::types::PositiveBigint::try_from(555_100).unwrap()
        )
    );

    let mut control = ControlClient::new(harness.signed_in().await);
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
            default_labels: vec!["ci-server".to_owned()],
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            create_only: false,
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
    let mut control = ControlClient::new(harness.signed_in().await);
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
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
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
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec!["nix".to_owned()],
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let leased = wait_for_lease(&mut worker, &paired.bearer_token).await.unwrap();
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

    let mut control = ControlClient::new(harness.signed_in().await);

    harness
        .github_client
        .evict_cached_repo_id(
            &database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
            &database::types::GithubRepoName::try_from("elo").unwrap(),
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
    let mut control = ControlClient::new(harness.signed_in().await);
    let mut worker = WorkerClient::new(channel);

    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("garimpo-shadow-e2e-{}-{seq}.toml", std::process::id()));
    let projects_toml = "\
[defaults]
installation_id = 777888
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"ci-server\"]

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
            labels: vec!["ci-server".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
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
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec!["ci-server".to_owned()],
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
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

    wait_for_job_check_run_id(&mut control, gate_json["run_id"].as_i64().unwrap()).await;
    let first_leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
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

    let leased_shadow_1 = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
                    position: None,
                    received_at: None,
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

    let leased_shadow_2 = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
    let mut control = ControlClient::new(harness.signed_in().await);
    let mut worker = WorkerClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["ci-server".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "ci-server-dedup".to_owned(),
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
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec!["ci-server".to_owned()],
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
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
    assert_deduplicated(&push_commit(&harness, "main", head_sha).await, first_run_id);
    let shared = assert_run_queued(&mut control, first_run_id).await;
    assert_eq!(shared.priority(), crate::proto::RunPriority::Low);
    assert_eq!(shared.pr_sender_is_bot, None);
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
    let (client, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let recorded = client
        .query_one(
            "SELECT deduplicated_run_id FROM github_webhook_deliveries
             WHERE delivery_id = 'del-dedup-pr-1'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(recorded.get::<_, i64>(0), first_run_id);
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

    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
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
                required_labels: vec!["ci-server".to_owned()],
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
                reuse_key: None,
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
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
            )),
            ref_name: "refs/heads/main".to_owned(),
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
                required_labels: vec!["ci-server".to_owned()],
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
                reuse_key: None,
            }],
        })
        .await
        .unwrap()
        .into_inner();
    let prior_manual_id = prior_manual.run.unwrap().id;
    let push_after_manual = push_payload(REPO_ID, "lorenzolfm", "main", sha_manual_before);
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
    assert_deduplicated(
        &synchronize_pull_request(&harness, 119, Some("topic"), sha_manual_before).await,
        push_after_id,
    );
    assert_eq!(harness.count_runs(&mut control, project_id).await, 4);

    let runs_before_concurrent = harness.count_runs(&mut control, project_id).await;
    for index in 0_u64..5 {
        let sha = format!("70f14630000000000000000000000000000001{index:02}");
        let (first, second) = tokio::join!(
            push_commit(&harness, "main", &sha),
            synchronize_pull_request(&harness, 120, Some("feature"), &sha),
        );
        let (accepted, deduplicated) =
            if first["status"] == "accepted" { (first, second) } else { (second, first) };
        assert_deduplicated(&deduplicated, accepted_run_id(&accepted));
    }
    assert_eq!(harness.count_runs(&mut control, project_id).await, runs_before_concurrent + 5);
    assert_run_queued(&mut control, prior_manual_id).await;
    assert_run_queued(&mut control, push_after_id).await;
}

#[tokio::test]
async fn domain_project_accepts_bot_authors_but_requires_a_login_for_the_owner() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut projects =
        crate::proto::projects_service_client::ProjectsServiceClient::new(served.signed_in().await);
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
    let bot = "example-bot[bot]";
    let senders = "example-bot[bot],github-actions,lorenzolfm".parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let projects = format!(
        r#"
[defaults]
trusted_authors = ["{bot}", "github-actions[bot]", "lorenzolfm"]

[[projects]]
repo = "lorenzolfm/garimpo"
github_repo_id = {REPO_ID}
installation_id = {INSTALLATION_ID}
default_labels = ["ci-server"]
"#
    );
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&harness.public_db.pool(), &projects),
    )
    .await
    .unwrap();
    assert!(matches!(outcome, features::ci_projects::ReconcileProjectsOutcome::Reconciled(_)));

    let mut control = ControlClient::new(harness.signed_in().await);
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
    for sender in ["example-bot", "github-actions", "github-actions[bot]"] {
        let push = push_payload(REPO_ID, sender, "main", &"1".repeat(40));
        let (status, _) = post_webhook(&harness, "push", push).await;
        assert_eq!(status, http::StatusCode::FORBIDDEN, "{sender}");
    }

    let push = push_payload(REPO_ID, bot, "main", &"1".repeat(40));
    let mut bot_pr: serde_json::Value = serde_json::from_slice(&pr(REPO_ID)).unwrap();
    bot_pr["sender"]["type"] = "Bot".into();
    for (event, body, priority) in [
        ("push", push, crate::proto::RunPriority::High),
        ("pull_request", serde_json::to_vec(&bot_pr).unwrap(), crate::proto::RunPriority::Low),
    ] {
        let run_id = accepted_run_id(&deliver_webhook(&harness, event, body).await);
        let run = assert_run_queued(&mut control, run_id).await;
        assert_eq!(run.actor, bot);
        assert_eq!(run.priority(), priority);
    }

    let mut sync: serde_json::Value = serde_json::from_slice(&pr(REPO_ID)).unwrap();
    sync["action"] = serde_json::json!("synchronize");
    sync["sender"]["type"] = "Bot".into();
    sync["pull_request"]["head"]["sha"] = "4".repeat(40).into();
    sync["pull_request"]["head"]["ref"] = "main".into();
    sync["pull_request"]["title"] = "high priority".into();
    let body = serde_json::to_vec(&sync).unwrap();
    let run_id = accepted_run_id(&deliver_webhook(&harness, "pull_request", body).await);
    let run = assert_run_queued(&mut control, run_id).await;
    assert_eq!(run.priority(), crate::proto::RunPriority::Low);
    assert_eq!(run.pr_sender_is_bot, Some(true));
    assert_eq!(run.pr_prior_human_push, None);

    sync["sender"] = serde_json::json!({"login": "lorenzolfm"});
    sync["pull_request"]["head"]["sha"] = "5".repeat(40).into();
    let body = serde_json::to_vec(&sync).unwrap();
    let run_id = accepted_run_id(&deliver_webhook(&harness, "pull_request", body).await);
    let run = assert_run_queued(&mut control, run_id).await;
    assert_eq!(run.priority(), crate::proto::RunPriority::Low);
    assert_eq!(run.pr_sender_is_bot, None);
    assert_eq!(run.pr_prior_human_push, None);

    sync["sender"] = serde_json::json!({"login": "lorenzolfm", "type": "User"});
    sync["pull_request"]["head"]["sha"] = serde_json::json!("6".repeat(40));
    let body = serde_json::to_vec(&sync).unwrap();
    let run_id = accepted_run_id(&deliver_webhook(&harness, "pull_request", body).await);
    let run = assert_run_queued(&mut control, run_id).await;
    assert_eq!(run.actor, "lorenzolfm");
    assert_eq!(run.priority(), crate::proto::RunPriority::Normal);
    assert_eq!(run.pr_sender_is_bot, Some(false));
    assert_eq!(run.pr_prior_human_push, None);

    sync["sender"] = serde_json::json!({"login": bot, "type": "Bot"});
    sync["pull_request"]["head"]["sha"] = serde_json::json!("7".repeat(40));
    let body = serde_json::to_vec(&sync).unwrap();
    let run_id = accepted_run_id(&deliver_webhook(&harness, "pull_request", body).await);
    let run = assert_run_queued(&mut control, run_id).await;
    assert_eq!(run.actor, bot);
    assert_eq!(run.priority(), crate::proto::RunPriority::Normal);
    assert_eq!(run.pr_sender_is_bot, Some(true));
    assert_eq!(run.pr_prior_human_push, Some(true));
}

#[tokio::test]
async fn the_first_push_of_a_commit_says_whether_a_person_or_a_bot_pushed_it() {
    let bot = "example-bot[bot]";
    let person = "lorenzolfm";
    let senders = "example-bot[bot],lorenzolfm".parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let projects = format!(
        r#"
[[projects]]
repo = "lorenzolfm/garimpo"
github_repo_id = {REPO_ID}
installation_id = {INSTALLATION_ID}
trusted_authors = ["{bot}", "{person}"]
"#
    );
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&harness.public_db.pool(), &projects),
    )
    .await
    .unwrap();
    assert!(matches!(outcome, features::ci_projects::ReconcileProjectsOutcome::Reconciled(_)));
    let (client, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let pusher = async |digit: &str| -> Option<String> {
        client
            .query_opt(
                "SELECT pusher::text FROM commit_pushes WHERE head_sha = $1::text::git_commit",
                &[&digit.repeat(40)],
            )
            .await
            .unwrap()
            .map(|row| row.get(0))
    };
    let push = |branch: &str, login: &str, kind: Option<&str>, digit: &str| {
        let body = push_payload(REPO_ID, login, branch, &digit.repeat(40));
        let mut body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        if let Some(kind) = kind {
            body["sender"]["type"] = kind.into();
        }
        serde_json::to_vec(&body).unwrap()
    };
    let pull_request = |action: &str, login: &str, kind: &str, digit: &str| {
        let head = serde_json::json!({ "id": REPO_ID, "owner": { "login": person } });
        let sha = digit.repeat(40);
        let body = pr_payload(REPO_ID, &head, login, bot, 10, &sha, &"b".repeat(40));
        let mut body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        body["action"] = action.into();
        body["sender"]["type"] = kind.into();
        serde_json::to_vec(&body).unwrap()
    };

    let by_stranger = pull_request("synchronize", "stranger", "User", "7");
    let (status, _) = post_webhook(&harness, "pull_request", by_stranger).await;
    assert_eq!(status, 403, "a stranger's push starts nothing");
    assert_eq!(pusher("7").await, None, "a stranger's push cannot claim a commit");

    for (event, body, digit, expected) in [
        ("push", push("fix", bot, Some("Bot"), "1"), "1", Some("bot")),
        ("pull_request", pull_request("opened", person, "User", "1"), "1", Some("bot")),
        ("pull_request", pull_request("synchronize", person, "User", "2"), "2", Some("person")),
        ("pull_request", pull_request("synchronize", bot, "Bot", "3"), "3", Some("bot")),
        ("pull_request", pull_request("closed", bot, "Bot", "3"), "3", Some("bot")),
        ("pull_request", pull_request("reopened", person, "User", "4"), "4", None),
        ("push", push("main", person, Some("User"), "3"), "3", Some("bot")),
        ("push", push("main", person, Some("User"), "5"), "5", Some("person")),
        ("push", push("fix", bot, Some("Bot"), "5"), "5", Some("person")),
        ("push", push("main", person, None, "6"), "6", Some("unknown")),
        ("pull_request", pull_request("synchronize", bot, "Bot", "7"), "7", Some("bot")),
    ] {
        let (status, _) = post_webhook(&harness, event, body).await;
        assert!(status.is_success(), "{event} of {digit} returned {status}");
        assert_eq!(pusher(digit).await.as_deref(), expected, "{event} of {digit}");
    }
}

#[tokio::test]
async fn bot_push_after_human_push_keeps_pr_normal_priority_until_closed_and_reopened() {
    let bot = "example-bot[bot]";
    let person = "lorenzolfm";
    let senders = "example-bot[bot],lorenzolfm".parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let projects = format!(
        r#"
[defaults]
trusted_authors = ["{bot}", "{person}"]

[[projects]]
repo = "lorenzolfm/garimpo"
github_repo_id = {REPO_ID}
installation_id = {INSTALLATION_ID}
default_labels = ["ci-server"]
"#
    );
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&harness.public_db.pool(), &projects),
    )
    .await
    .unwrap();
    assert!(matches!(outcome, features::ci_projects::ReconcileProjectsOutcome::Reconciled(_)));

    let mut control = ControlClient::new(harness.signed_in().await);
    let (mcp_pool, mcp_closer, _mcp_client) =
        crate::serve::mcp_tests::pool_of(&harness.test_database).await;
    let grant = database::types::mcp::McpTokenGrant::Read { ttl: "1d".parse().unwrap() };
    let mcp_token = crate::serve::mcp_tests::mint_token(&mcp_pool, "priority", grant).await;
    let mcp_router = handlers::mcp::router(handlers::mcp::McpState::new(
        mcp_pool,
        std::sync::Arc::new(seal::testing::cipher()),
    ));

    let pr_event =
        |action: &str, pr_number: u64, sender_login: &str, sender_type: &str, head_sha: &str| {
            let mut payload: serde_json::Value = serde_json::from_slice(&pr_payload(
                REPO_ID,
                &serde_json::json!({ "id": REPO_ID, "owner": { "login": person } }),
                sender_login,
                bot,
                pr_number,
                head_sha,
                &"b".repeat(40),
            ))
            .unwrap();
            payload["action"] = serde_json::json!(action);
            payload["sender"] = serde_json::json!({ "login": sender_login, "type": sender_type });
            serde_json::to_vec(&payload).unwrap()
        };

    let mcp_get_run = |run_id: i64| {
        let router = &mcp_router;
        let token = &mcp_token;
        async move {
            let response = crate::serve::mcp_tests::call_tool(
                router,
                token,
                "get_run",
                serde_json::json!({ "run_id": run_id.to_string() }),
            )
            .await;
            crate::serve::mcp_tests::tool_json(&response)
        }
    };

    let bot_only_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("opened", 10, bot, "Bot", &"1".repeat(40)),
        )
        .await,
    );
    let bot_only = assert_run_queued(&mut control, bot_only_id).await;
    assert_eq!(bot_only.priority(), crate::proto::RunPriority::Low);
    assert_eq!(bot_only.pr_sender_is_bot, Some(true));
    assert_eq!(bot_only.pr_prior_human_push, None);
    let bot_only_mcp = mcp_get_run(bot_only_id).await;
    assert_eq!(bot_only_mcp["run"]["priority"], "low");
    assert_eq!(bot_only_mcp["run"]["priority_reason"], "bot_sender");

    let human_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("synchronize", 10, person, "User", &"2".repeat(40)),
        )
        .await,
    );
    let human = assert_run_queued(&mut control, human_id).await;
    assert_eq!(human.priority(), crate::proto::RunPriority::Normal);
    assert_eq!(human.pr_sender_is_bot, Some(false));
    assert_eq!(human.pr_prior_human_push, None);
    let human_mcp = mcp_get_run(human_id).await;
    assert_eq!(human_mcp["run"]["priority"], "normal");
    assert_eq!(human_mcp["run"]["priority_reason"], "human_sender");

    let bot_after_human_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("synchronize", 10, bot, "Bot", &"3".repeat(40)),
        )
        .await,
    );
    let bot_after_human = assert_run_queued(&mut control, bot_after_human_id).await;
    assert_eq!(bot_after_human.priority(), crate::proto::RunPriority::Normal);
    assert_eq!(bot_after_human.pr_sender_is_bot, Some(true));
    assert_eq!(bot_after_human.pr_prior_human_push, Some(true));
    let bot_after_human_mcp = mcp_get_run(bot_after_human_id).await;
    assert_eq!(bot_after_human_mcp["run"]["priority"], "normal");
    assert_eq!(bot_after_human_mcp["run"]["priority_reason"], "earlier_human_push");

    let other_pr_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("opened", 11, bot, "Bot", &"4".repeat(40)),
        )
        .await,
    );
    let other_pr = assert_run_queued(&mut control, other_pr_id).await;
    assert_eq!(other_pr.priority(), crate::proto::RunPriority::Low);
    assert_eq!(other_pr.pr_sender_is_bot, Some(true));
    assert_eq!(other_pr.pr_prior_human_push, None);
    let other_pr_mcp = mcp_get_run(other_pr_id).await;
    assert_eq!(other_pr_mcp["run"]["priority"], "low");
    assert_eq!(other_pr_mcp["run"]["priority_reason"], "bot_sender");

    let closed = deliver_webhook(
        &harness,
        "pull_request",
        pr_event("closed", 10, person, "User", &"3".repeat(40)),
    )
    .await;
    assert_eq!(closed["status"], "ignored");

    let reopened_bot_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("reopened", 10, bot, "Bot", &"5".repeat(40)),
        )
        .await,
    );
    let reopened_bot = assert_run_queued(&mut control, reopened_bot_id).await;
    assert_eq!(reopened_bot.priority(), crate::proto::RunPriority::Low);
    assert_eq!(reopened_bot.pr_sender_is_bot, Some(true));
    assert_eq!(reopened_bot.pr_prior_human_push, None);
    let reopened_bot_mcp = mcp_get_run(reopened_bot_id).await;
    assert_eq!(reopened_bot_mcp["run"]["priority"], "low");
    assert_eq!(reopened_bot_mcp["run"]["priority_reason"], "bot_sender");

    let bot_after_reopen_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("synchronize", 10, bot, "Bot", &"6".repeat(40)),
        )
        .await,
    );
    let bot_after_reopen = assert_run_queued(&mut control, bot_after_reopen_id).await;
    assert_eq!(bot_after_reopen.priority(), crate::proto::RunPriority::Low);
    assert_eq!(bot_after_reopen.pr_prior_human_push, None);

    let closed_again = deliver_webhook(
        &harness,
        "pull_request",
        pr_event("closed", 10, bot, "Bot", &"6".repeat(40)),
    )
    .await;
    assert_eq!(closed_again["status"], "ignored");

    let reopened_human_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("reopened", 10, person, "User", &"7".repeat(40)),
        )
        .await,
    );
    let reopened_human = assert_run_queued(&mut control, reopened_human_id).await;
    assert_eq!(reopened_human.priority(), crate::proto::RunPriority::Normal);
    assert_eq!(reopened_human.pr_sender_is_bot, Some(false));
    assert_eq!(reopened_human.pr_prior_human_push, None);

    let bot_after_human_reopen_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("synchronize", 10, bot, "Bot", &"8".repeat(40)),
        )
        .await,
    );
    let bot_after_human_reopen = assert_run_queued(&mut control, bot_after_human_reopen_id).await;
    assert_eq!(bot_after_human_reopen.priority(), crate::proto::RunPriority::Normal);
    assert_eq!(bot_after_human_reopen.pr_sender_is_bot, Some(true));
    assert_eq!(bot_after_human_reopen.pr_prior_human_push, Some(true));

    let shared_sha = "9".repeat(40);
    let push_id = accepted_run_id(
        &deliver_webhook(&harness, "push", push_payload(REPO_ID, person, "main", &shared_sha))
            .await,
    );
    let dedup = deliver_webhook(
        &harness,
        "pull_request",
        pr_event("synchronize", 12, person, "User", &shared_sha),
    )
    .await;
    assert_deduplicated(&dedup, push_id);

    let bot_after_dedup_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("synchronize", 12, bot, "Bot", &"a".repeat(40)),
        )
        .await,
    );
    let bot_after_dedup = assert_run_queued(&mut control, bot_after_dedup_id).await;
    assert_eq!(bot_after_dedup.priority(), crate::proto::RunPriority::Normal);
    assert_eq!(bot_after_dedup.pr_sender_is_bot, Some(true));
    assert_eq!(bot_after_dedup.pr_prior_human_push, Some(true));

    let replay_senders: features::github::TrustedSenders =
        "example-bot[bot],lorenzolfm".parse().unwrap();
    let shared_replay_sha = "c".repeat(40);
    let bot_reopen_delivery = deliver_webhook(
        &harness,
        "pull_request",
        pr_event("reopened", 14, bot, "Bot", &shared_replay_sha),
    )
    .await;
    let bot_reopen_id = accepted_run_id(&bot_reopen_delivery);
    let bot_reopen_delivery_id =
        database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
            bot_reopen_delivery["delivery_id"].as_str().unwrap(),
        )
        .unwrap();
    let human_dedup = deliver_webhook(
        &harness,
        "pull_request",
        pr_event("synchronize", 14, person, "User", &shared_replay_sha),
    )
    .await;
    assert_deduplicated(&human_dedup, bot_reopen_id);
    let human_dedup_delivery_id =
        database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
            human_dedup["delivery_id"].as_str().unwrap(),
        )
        .unwrap();

    let replay_bot_reopen = Box::pin(database::within(
        database::Budget::of(1),
        features::github::replay_webhook_delivery(
            &harness.public_db.pool(),
            &replay_senders,
            &bot_reopen_delivery_id,
        ),
    ))
    .await
    .unwrap();
    assert!(matches!(
        replay_bot_reopen,
        features::github::ReplayWebhookDeliveryOutcome::Replayed(_)
    ));

    let bot_after_replayed_reopen_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("synchronize", 14, bot, "Bot", &"d".repeat(40)),
        )
        .await,
    );
    let bot_after_replayed_reopen =
        assert_run_queued(&mut control, bot_after_replayed_reopen_id).await;
    assert_eq!(bot_after_replayed_reopen.priority(), crate::proto::RunPriority::Normal);
    assert_eq!(bot_after_replayed_reopen.pr_prior_human_push, Some(true));

    let closed_pr_14 = deliver_webhook(
        &harness,
        "pull_request",
        pr_event("closed", 14, person, "User", &"d".repeat(40)),
    )
    .await;
    assert_eq!(closed_pr_14["status"], "ignored");

    let reopened_pr_14_bot_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("reopened", 14, bot, "Bot", &shared_replay_sha),
        )
        .await,
    );
    let reopened_pr_14_bot = assert_run_queued(&mut control, reopened_pr_14_bot_id).await;
    assert_eq!(reopened_pr_14_bot.priority(), crate::proto::RunPriority::Low);
    assert_eq!(reopened_pr_14_bot.pr_prior_human_push, None);

    let replay_human_dedup = Box::pin(database::within(
        database::Budget::of(1),
        features::github::replay_webhook_delivery(
            &harness.public_db.pool(),
            &replay_senders,
            &human_dedup_delivery_id,
        ),
    ))
    .await
    .unwrap();
    assert!(matches!(
        replay_human_dedup,
        features::github::ReplayWebhookDeliveryOutcome::Replayed(_)
    ));

    let bot_after_replayed_human_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("synchronize", 14, bot, "Bot", &"e".repeat(40)),
        )
        .await,
    );
    let bot_after_replayed_human =
        assert_run_queued(&mut control, bot_after_replayed_human_id).await;
    assert_eq!(bot_after_replayed_human.priority(), crate::proto::RunPriority::Low);
    assert_eq!(bot_after_replayed_human.pr_prior_human_push, None);

    let draft_reopen_sha = "15".repeat(20);
    let human_opened_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("opened", 15, person, "User", &draft_reopen_sha),
        )
        .await,
    );
    let human_opened = assert_run_queued(&mut control, human_opened_id).await;
    assert_eq!(human_opened.priority(), crate::proto::RunPriority::Normal);

    let mut draft_reopen: serde_json::Value =
        serde_json::from_slice(&pr_event("reopened", 15, person, "User", &draft_reopen_sha))
            .unwrap();
    draft_reopen["pull_request"]["draft"] = serde_json::json!(true);
    let draft_reopened =
        deliver_webhook(&harness, "pull_request", serde_json::to_vec(&draft_reopen).unwrap()).await;
    assert_ignored(&draft_reopened);
    assert_eq!(draft_reopened["reason"], "draft pull request");

    let bot_after_draft_reopen_id = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            pr_event("synchronize", 15, bot, "Bot", &"51".repeat(20)),
        )
        .await,
    );
    let bot_after_draft_reopen = assert_run_queued(&mut control, bot_after_draft_reopen_id).await;
    assert_eq!(bot_after_draft_reopen.priority(), crate::proto::RunPriority::Low);
    assert_eq!(bot_after_draft_reopen.pr_prior_human_push, None);

    mcp_closer.close();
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

async fn wait_for_superseded_checks(harness: &WalkingHarness, run_id: i64, replacing_run_id: i64) {
    let details_url = format!("{DETAILS_BASE}/runs/{run_id}");
    for name in ["garimpo / all", "garimpo / nix-eval"] {
        let completed = tokio::time::timeout(WAIT_MAX, async {
            loop {
                let found = harness.mock_state.recorded().await.into_iter().find(|request| {
                    request.body["status"] == "completed"
                        && request.body["details_url"] == details_url
                        && request.body["name"] == name
                });
                if let Some(request) = found {
                    return request;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("run {run_id} never completed {name}"));
        assert_eq!(completed.body["conclusion"], "cancelled");
        let summary = completed.body["output"]["summary"].as_str().unwrap();
        assert!(summary.contains(&format!("Superseded by run #{replacing_run_id}")), "{summary}");
    }
}

#[tokio::test]
async fn newer_pull_request_commit_supersedes_its_queued_run() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;
    let commits: Vec<String> = (1_u64..=3).map(|index| format!("185{index:037x}")).collect();

    let other_pull_request = accepted_run_id(
        &synchronize_pull_request(&harness, 6, Some("feat/other-pr"), &"b".repeat(40)).await,
    );

    let pr_run = accepted_run_id(
        &synchronize_pull_request(&harness, 5, Some("feat/pr-5"), &commits[0]).await,
    );
    assert_run_queued(&mut control, pr_run).await;

    let next_pr = accepted_run_id(
        &synchronize_pull_request(&harness, 5, Some("feat/pr-5"), &commits[1]).await,
    );
    assert_run_superseded(&mut control, pr_run).await;
    wait_for_superseded_checks(&harness, pr_run, next_pr).await;
    assert_ignored(&push_commit(&harness, "feat/pr-5", &commits[1]).await);
    assert_run_queued(&mut control, next_pr).await;

    let newest = accepted_run_id(
        &synchronize_pull_request(&harness, 5, Some("feat/pr-5"), &commits[2]).await,
    );
    assert_run_superseded(&mut control, next_pr).await;
    wait_for_superseded_checks(&harness, next_pr, newest).await;
    for queued in [newest, other_pull_request] {
        assert_run_queued(&mut control, queued).await;
    }
    assert_eq!(harness.count_runs(&mut control, project_id).await, 4);
}

#[tokio::test]
async fn moving_a_pr_to_an_existing_commit_supersedes_its_previous_head() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    harness.register_garimpo_project(&mut control).await;
    let shared = "1".repeat(40);
    let main = accepted_run_id(&push_commit(&harness, "main", &shared).await);
    let previous = accepted_run_id(
        &synchronize_pull_request(&harness, 1, Some("topic"), &"2".repeat(40)).await,
    );
    assert!(previous > main);
    assert_deduplicated(&synchronize_pull_request(&harness, 1, Some("topic"), &shared).await, main);
    assert_run_superseded(&mut control, previous).await;
    assert_run_queued(&mut control, main).await;
    wait_for_superseded_checks(&harness, previous, main).await;
}

#[tokio::test]
async fn shared_run_is_superseded_only_after_both_pull_requests_move() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    harness.register_garimpo_project(&mut control).await;
    let first = "1".repeat(40);
    let second = "2".repeat(40);

    let topic =
        accepted_run_id(&synchronize_pull_request(&harness, 1, Some("feat/one"), &first).await);
    assert_deduplicated(
        &synchronize_pull_request(&harness, 2, Some("feat/two"), &first).await,
        topic,
    );
    let replacement =
        accepted_run_id(&synchronize_pull_request(&harness, 1, Some("feat/one"), &second).await);
    assert_run_queued(&mut control, topic).await;

    assert_deduplicated(
        &synchronize_pull_request(&harness, 2, Some("feat/two"), &second).await,
        replacement,
    );
    assert_run_superseded(&mut control, topic).await;
    assert_run_queued(&mut control, replacement).await;
}

#[tokio::test]
async fn a_pull_request_remembers_its_source_branch_across_deliveries() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    harness.register_garimpo_project(&mut control).await;
    let first = "1".repeat(40);
    let second = "2".repeat(40);

    let pr = synchronize_pull_request(&harness, 5, Some("feat/pr-5"), &first).await;
    let original = accepted_run_id(&pr);
    assert_ignored(&push_commit(&harness, "feat/pr-5", &first).await);
    let moved = accepted_run_id(&synchronize_pull_request(&harness, 5, None, &second).await);
    assert_run_superseded(&mut control, original).await;
    let next = accepted_run_id(
        &synchronize_pull_request(&harness, 7, Some("feat/pr-5"), &"3".repeat(40)).await,
    );
    assert_run_superseded(&mut control, moved).await;

    let restored = accepted_run_id(&synchronize_pull_request(&harness, 5, None, &first).await);
    assert_ne!(restored, original);
    assert_run_superseded(&mut control, original).await;
    assert_run_queued(&mut control, restored).await;
    assert_run_superseded(&mut control, next).await;
}

#[tokio::test]
async fn default_branch_supersedes_pending_runs_and_finishes_the_running_one() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let first = accepted_run_id(&push_commit(&harness, "main", &"1".repeat(40)).await);
    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
    assert_eq!(leased.run.unwrap().id, first);
    let job_id = leased.job.unwrap().id;
    start_push_job(&mut worker, &bearer, job_id, leased.lease_id).await;

    let second = accepted_run_id(
        &synchronize_pull_request(&harness, 9, Some("main"), &"2".repeat(40)).await,
    );
    assert_deduplicated(&push_commit(&harness, "main", &"2".repeat(40)).await, second);
    let third =
        accepted_run_id(&synchronize_pull_request(&harness, 9, None, &"3".repeat(40)).await);
    let fourth = accepted_run_id(&push_commit(&harness, "main", &"4".repeat(40)).await);

    for (older, replacement) in [(second, third), (third, fourth)] {
        assert_run_superseded(&mut control, older).await;
        wait_for_superseded_checks(&harness, older, replacement).await;
    }
    assert_run_queued(&mut control, fourth).await;
    succeed_push_job(&mut worker, &bearer, job_id, leased.lease_id, None).await;
    let next = wait_for_lease(&mut worker, &bearer).await.unwrap();
    assert_eq!(next.run.unwrap().id, fourth);
}

#[tokio::test]
async fn discovering_the_default_branch_of_a_running_pull_request_preserves_its_lease() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let first =
        accepted_run_id(&synchronize_pull_request(&harness, 9, None, &"1".repeat(40)).await);
    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
    assert_eq!(leased.run.unwrap().id, first);
    let job_id = leased.job.unwrap().id;
    start_push_job(&mut worker, &bearer, job_id, leased.lease_id).await;

    let next = accepted_run_id(
        &synchronize_pull_request(&harness, 9, Some("main"), &"2".repeat(40)).await,
    );
    assert_run_queued(&mut control, next).await;
    succeed_push_job(&mut worker, &bearer, job_id, leased.lease_id, None).await;
}

#[tokio::test]
async fn a_delayed_push_cannot_cancel_its_successor_but_a_reset_can() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let push = |before: &str, after: &str| {
        let mut body: serde_json::Value =
            serde_json::from_slice(&push_payload(REPO_ID, "lorenzolfm", "main", after)).unwrap();
        body["before"] = serde_json::json!(before);
        deliver_webhook(&harness, "push", serde_json::to_vec(&body).unwrap())
    };
    let first = "1".repeat(40);
    let second = "2".repeat(40);
    let third = "3".repeat(40);
    let running = accepted_run_id(&push(&first, &second).await);
    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
    assert_eq!(leased.run.unwrap().id, running);
    let job_id = leased.job.unwrap().id;
    start_push_job(&mut worker, &bearer, job_id, leased.lease_id).await;

    let pending = accepted_run_id(&push(&second, &third).await);
    assert_ignored(&push(&first, &second).await);
    assert_run_queued(&mut control, pending).await;
    assert_deduplicated(&push(&third, &second).await, running);
    assert_run_superseded(&mut control, pending).await;
    wait_for_superseded_checks(&harness, pending, running).await;
    succeed_push_job(&mut worker, &bearer, job_id, leased.lease_id, None).await;
}

#[tokio::test]
async fn a_delayed_synchronize_cannot_cancel_the_newer_pull_request_run() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project = harness.register_garimpo_project(&mut control).await;
    let repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });
    let synchronize = |before: &str, after: &str| {
        let body =
            pr_payload(REPO_ID, &repo, "lorenzolfm", "lorenzolfm", 7, after, &"9".repeat(40));
        let mut payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
        payload["action"] = serde_json::json!("synchronize");
        payload["before"] = serde_json::json!(before);
        payload["pull_request"]["head"]["ref"] = serde_json::json!("topic");
        deliver_webhook(&harness, "pull_request", serde_json::to_vec(&payload).unwrap())
    };
    let first = "1".repeat(40);
    let second = "2".repeat(40);
    let third = "3".repeat(40);
    let latest = accepted_run_id(&synchronize(&second, &third).await);
    assert_deduplicated(&synchronize_pull_request(&harness, 7, None, &third).await, latest);
    assert_ignored(&synchronize(&first, &second).await);
    assert_run_queued(&mut control, latest).await;
    assert_eq!(harness.count_runs(&mut control, project).await, 1);
    let reset = accepted_run_id(&synchronize(&third, &second).await);
    assert_run_superseded(&mut control, latest).await;
    assert_run_queued(&mut control, reset).await;
}

#[tokio::test]
async fn concurrent_pushes_supersede_exactly_one_run_and_leave_other_refs_alone() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;
    let other = accepted_run_id(
        &synchronize_pull_request(&harness, 1, Some("topic"), &"1".repeat(40)).await,
    );

    let left = "2".repeat(40);
    let right = "3".repeat(40);
    let (a, b) =
        tokio::join!(push_commit(&harness, "main", &left), push_commit(&harness, "main", &right));
    let mut ids = [accepted_run_id(&a), accepted_run_id(&b)];
    ids.sort_unstable();
    let [older, newest] = ids;
    assert_eq!(harness.count_runs(&mut control, project_id).await, 3);
    assert_run_superseded(&mut control, older).await;
    assert_run_queued(&mut control, newest).await;
    assert_run_queued(&mut control, other).await;
    wait_for_superseded_checks(&harness, older, newest).await;
}

#[tokio::test]
async fn superseding_a_running_pull_request_stops_the_worker_lease() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let first = accepted_run_id(
        &synchronize_pull_request(&harness, 5, Some("topic"), &"1".repeat(40)).await,
    );
    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
    assert_eq!(leased.run.unwrap().id, first);
    let job_id = leased.job.unwrap().id;
    start_push_job(&mut worker, &bearer, job_id, leased.lease_id).await;

    let next = accepted_run_id(
        &synchronize_pull_request(&harness, 5, Some("topic"), &"2".repeat(40)).await,
    );
    assert_run_superseded(&mut control, first).await;
    assert_run_queued(&mut control, next).await;
    let renewal = worker
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id: leased.lease_id,
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                mark_running: false,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(renewal.cancel_requested);
    assert!(renewal.lease_expires_at.is_none());
    wait_for_superseded_checks(&harness, first, next).await;
}

#[tokio::test]
async fn a_cancelled_push_allows_a_fresh_pr_run_and_an_explicit_rerun() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;
    let sha = "9".repeat(40);
    let original = accepted_run_id(&push_commit(&harness, "main", &sha).await);
    control
        .cancel_run(crate::proto::CancelRunRequest {
            run_id: original,
            reason: Some(crate::proto::cancel_run_request::Reason::UserRequested(())),
        })
        .await
        .unwrap();
    let replacement =
        accepted_run_id(&synchronize_pull_request(&harness, 9, Some("topic"), &sha).await);
    assert_ne!(replacement, original);
    assert_deduplicated(&push_commit(&harness, "main", &sha).await, replacement);
    control
        .rerun_run(crate::proto::RerunRunRequest {
            run_id: original,
            mode: i32::from(crate::proto::RerunRunMode::All),
        })
        .await
        .unwrap();
    assert_run_queued(&mut control, original).await;
    assert_run_queued(&mut control, replacement).await;
    assert_deduplicated(&push_commit(&harness, "main", &sha).await, replacement);
    control
        .cancel_run(crate::proto::CancelRunRequest {
            run_id: replacement,
            reason: Some(crate::proto::cancel_run_request::Reason::UserRequested(())),
        })
        .await
        .unwrap();
    assert_deduplicated(&push_commit(&harness, "main", &sha).await, original);
    assert_eq!(harness.count_runs(&mut control, project_id).await, 2);
}

#[tokio::test]
async fn returning_to_a_superseded_commit_creates_a_fresh_run() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;
    let original_sha = "5".repeat(40);

    let original = accepted_run_id(
        &synchronize_pull_request(&harness, 8, Some("feat/reset"), &original_sha).await,
    );
    let replacement = accepted_run_id(
        &synchronize_pull_request(&harness, 8, Some("feat/reset"), &"6".repeat(40)).await,
    );
    assert_run_superseded(&mut control, original).await;

    let restored = accepted_run_id(
        &synchronize_pull_request(&harness, 8, Some("feat/reset"), &original_sha).await,
    );
    assert_ne!(restored, original);
    assert_run_superseded(&mut control, original).await;
    assert_run_superseded(&mut control, replacement).await;
    assert_run_queued(&mut control, restored).await;
    assert_deduplicated(&push_commit(&harness, "main", &original_sha).await, restored);

    let newest = accepted_run_id(
        &synchronize_pull_request(&harness, 8, Some("feat/reset"), &"7".repeat(40)).await,
    );
    assert_run_queued(&mut control, restored).await;
    assert_run_queued(&mut control, newest).await;
    assert_eq!(harness.count_runs(&mut control, project_id).await, 4);
}

#[tokio::test]
async fn only_default_branch_pushes_and_non_draft_pull_requests_run_in_every_project() {
    let harness = WalkingHarness::start(false).await;
    let path = temp_projects_toml_path("default-branch-only");
    let toml = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"ci-server\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 285001
installation_id = 777285

[[projects]]
repo = \"lorenzolfm/trunk-repo\"
github_repo_id = 285002
installation_id = 777285
default_branch = \"trunk\"
";
    std::fs::write(&path, toml).unwrap();
    crate::projects_file::sync_boot(&harness.public_db, &path, Some(&harness.github_client))
        .await
        .unwrap();
    drop(std::fs::remove_file(&path));
    let mut control = ControlClient::new(harness.signed_in().await);
    let projects = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(10) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    assert_eq!(projects.len(), 2);

    for (index, (repo, repo_id, default_branch, other_branch)) in
        [("garimpo", 285_001, "main", "trunk"), ("trunk-repo", 285_002, "trunk", "main")]
            .into_iter()
            .enumerate()
    {
        let project_id = projects.iter().find(|project| project.slug == repo).unwrap().id;
        let sha = |sequence: u64| format!("285{index:01x}{sequence:036x}");
        let push = |branch: &str, head_sha: &str| {
            let body =
                push_payload_for_repo("lorenzolfm", repo, repo_id, "lorenzolfm", branch, head_sha);
            deliver_webhook(&harness, "push", body)
        };
        let pull_request =
            |action: &str, number: u64, branch: &str, head_sha: &str, draft: bool| {
                let body = pr_payload_for_repo(
                    "lorenzolfm",
                    repo,
                    repo_id,
                    "lorenzolfm",
                    number,
                    head_sha,
                    "0000000000000000000000000000000000000001",
                );
                let mut payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
                payload["action"] = serde_json::json!(action);
                payload["pull_request"]["draft"] = serde_json::json!(draft);
                payload["pull_request"]["head"]["ref"] = serde_json::json!(branch);
                payload["pull_request"]["base"]["ref"] = serde_json::json!(default_branch);
                deliver_webhook(&harness, "pull_request", serde_json::to_vec(&payload).unwrap())
            };

        let default_push = accepted_run_id(&push(default_branch, &sha(1)).await);
        assert_eq!(
            assert_run_queued(&mut control, default_push).await.ref_name,
            format!("refs/heads/{default_branch}"),
        );
        for (branch, head_sha) in [(other_branch, sha(2)), ("feat/no-pr", sha(3))] {
            let ignored = push(branch, &head_sha).await;
            assert_ignored(&ignored);
            assert_eq!(ignored["reason"], "push to a branch other than the default branch");
        }

        assert_ignored(&pull_request("opened", 10, "feat/draft", &sha(4), true).await);
        assert_ignored(&pull_request("synchronize", 10, "feat/draft", &sha(5), true).await);
        assert_ignored(&push("feat/draft", &sha(5)).await);
        let ready = accepted_run_id(
            &pull_request("ready_for_review", 10, "feat/draft", &sha(5), false).await,
        );
        assert_eq!(assert_run_queued(&mut control, ready).await.ref_name, "refs/pull/10/head");
        assert_ignored(&push("feat/draft", &sha(6)).await);
        let synchronized =
            accepted_run_id(&pull_request("synchronize", 10, "feat/draft", &sha(6), false).await);
        assert_ignored(&pull_request("converted_to_draft", 10, "feat/draft", &sha(6), true).await);
        assert_deduplicated(
            &pull_request("reopened", 10, "feat/draft", &sha(6), false).await,
            synchronized,
        );

        let opened =
            accepted_run_id(&pull_request("opened", 11, "feat/open", &sha(7), false).await);
        assert_ignored(&push("feat/open", &sha(7)).await);
        assert_ignored(&push("feat/open", &sha(8)).await);

        let runs = control
            .list_runs(crate::proto::ListRunsRequest {
                project_id: Some(project_id),
                limit: Some(50),
                before_id: None,
                ..Default::default()
            })
            .await
            .unwrap()
            .into_inner()
            .runs;
        let mut run_ids: Vec<i64> = runs.iter().map(|run| run.id).collect();
        run_ids.sort_unstable();
        assert_eq!(run_ids, vec![default_push, ready, synchronized, opened]);
        for run in &runs {
            assert!(
                run.ref_name == format!("refs/heads/{default_branch}")
                    || run.ref_name.starts_with("refs/pull/"),
                "{run:?}"
            );
        }
    }
}

#[tokio::test]
async fn draft_pull_requests_require_opt_in_enforce_trust_and_deduplicate_ready_for_review() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;
    let db_project_id = database::types::ProjectId::try_from(project_id).unwrap();

    let draft_pr_body = |action: &str,
                         number: u64,
                         head_sha: &str,
                         draft: bool,
                         sender: &str,
                         head_repo_id: i64| {
        let head_repo = serde_json::json!({
            "id": head_repo_id,
            "owner": { "login": sender },
        });
        let body = pr_payload(
            REPO_ID,
            &head_repo,
            sender,
            sender,
            number,
            head_sha,
            "0000000000000000000000000000000000000001",
        );
        let mut payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
        payload["action"] = serde_json::json!(action);
        payload["pull_request"]["draft"] = serde_json::json!(draft);
        payload["pull_request"]["head"]["ref"] = serde_json::json!("feat/draft-opt-in");
        payload["pull_request"]["base"]["ref"] = serde_json::json!("main");
        serde_json::to_vec(&payload).unwrap()
    };

    let sha = |sequence: u64| format!("d4af{sequence:036x}");

    let default_ignored = deliver_webhook(
        &harness,
        "pull_request",
        draft_pr_body("opened", 20, &sha(1), true, "lorenzolfm", REPO_ID),
    )
    .await;
    assert_ignored(&default_ignored);
    assert_eq!(default_ignored["reason"], "draft pull request");

    let save_synced = |raw: String| {
        let pool = harness.public_db.clone();
        async move {
            let config = database::types::ConfigToml::try_from(raw.as_str()).unwrap();
            database::within(database::Budget::of(1), async move {
                pool.write(async |connection| {
                    database::queries::projects::save_synced_config(
                        connection,
                        db_project_id,
                        &config,
                    )
                    .await
                })
                .await
            })
            .await
            .unwrap();
        }
    };

    let base_toml = sample_project_garimpo_toml("garimpo", &["frame"]);
    save_synced(base_toml.clone()).await;
    let disabled_ignored = deliver_webhook(
        &harness,
        "pull_request",
        draft_pr_body("opened", 20, &sha(1), true, "lorenzolfm", REPO_ID),
    )
    .await;
    assert_ignored(&disabled_ignored);
    assert_eq!(disabled_ignored["reason"], "draft pull request");

    let opt_in_toml = base_toml.replace(
        "on_pull_request = false",
        "on_pull_request = false\non_draft_pull_request = true",
    );
    save_synced(opt_in_toml.clone()).await;

    let draft_opened = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            draft_pr_body("opened", 20, &sha(2), true, "lorenzolfm", REPO_ID),
        )
        .await,
    );
    assert_eq!(assert_run_queued(&mut control, draft_opened).await.ref_name, "refs/pull/20/head");

    let draft_synced = accepted_run_id(
        &deliver_webhook(
            &harness,
            "pull_request",
            draft_pr_body("synchronize", 20, &sha(3), true, "lorenzolfm", REPO_ID),
        )
        .await,
    );
    assert_eq!(assert_run_queued(&mut control, draft_synced).await.ref_name, "refs/pull/20/head");

    assert_deduplicated(
        &deliver_webhook(
            &harness,
            "pull_request",
            draft_pr_body("ready_for_review", 20, &sha(3), false, "lorenzolfm", REPO_ID),
        )
        .await,
        draft_synced,
    );

    assert_ignored(
        &deliver_webhook(
            &harness,
            "pull_request",
            draft_pr_body("converted_to_draft", 20, &sha(3), true, "lorenzolfm", REPO_ID),
        )
        .await,
    );

    let (untrusted_status, untrusted_body) = post_webhook(
        &harness,
        "pull_request",
        draft_pr_body("opened", 21, &sha(4), true, "outsider", REPO_ID),
    )
    .await;
    assert_eq!(untrusted_status, http::StatusCode::FORBIDDEN);
    let untrusted_json: serde_json::Value = serde_json::from_slice(&untrusted_body).unwrap();
    assert_eq!(untrusted_json["status"], "rejected");

    let (fork_status, fork_body) = post_webhook(
        &harness,
        "pull_request",
        draft_pr_body("opened", 22, &sha(5), true, "lorenzolfm", REPO_ID + 999),
    )
    .await;
    assert_eq!(fork_status, http::StatusCode::FORBIDDEN);
    let fork_json: serde_json::Value = serde_json::from_slice(&fork_body).unwrap();
    assert_eq!(fork_json["status"], "rejected");

    let foreign_toml = opt_in_toml.replace("lorenzolfm/garimpo", "other/garimpo");
    save_synced(foreign_toml).await;
    let foreign_ignored = deliver_webhook(
        &harness,
        "pull_request",
        draft_pr_body("opened", 23, &sha(6), true, "lorenzolfm", REPO_ID),
    )
    .await;
    assert_ignored(&foreign_ignored);
    assert_eq!(foreign_ignored["reason"], "draft pull request");

    assert_eq!(harness.count_runs(&mut control, project_id).await, 2);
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
            let mut control = crate::proto::control_service_client::ControlServiceClient::new(
                harness.signed_in().await,
            );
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
                        .is_some_and(|title| title.starts_with("garimpo / nix-eval"))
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
            labels: vec!["ci-server".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    std::fs::create_dir_all(state_dir).unwrap();
    let token_file = state_dir.join("pairing-token");
    std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();

    let options = garimpo_worker::options::RunOptions {
        role: garimpo_worker::options::Role::Server(garimpo_worker::node::Config::default()),
        pause_file: None,
        server: grpc_url.to_owned(),
        name: name.to_owned(),
        state_dir: state_dir.to_path_buf(),
        token_file: Some(token_file),
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: vec!["ci-server".to_owned()],
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl: std::time::Duration::from_secs(10),
        job_timeout: std::time::Duration::from_mins(1),
        nix_binary: "nix".to_owned(),
        nix_eval_jobs_binary: nix_eval_jobs_script.display().to_string(),
        nix_cores: None,
        nix_max_jobs: None,
        cache_url: None,
        bind_interface: None,
        bind_address: None,
        caffeinate_per_job: None,
        memory_ceiling_mib: garimpo_worker::nix::CI_SERVER_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
        batch: None,
        gate: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        nix_gc: None,
        budget: None,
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
    let mut control = ControlClient::new(harness.signed_in().await);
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
    run_git_test_cmd(&author, &["commit", "--allow-empty", "-qm", "distinct main commit"]);
    let main_head = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    run_git_test_cmd(&owner, &["clone", "-q", "--bare", author.to_str().unwrap(), "garimpo.git"]);

    let push = |branch: &str, previous: &str, sha: &str| {
        let mut payload: serde_json::Value =
            serde_json::from_slice(&push_payload(REPO_ID, "lorenzolfm", branch, sha)).unwrap();
        payload["before"] = serde_json::json!(previous);
        deliver_webhook(&harness, "push", serde_json::to_vec(&payload).unwrap())
    };
    let repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });
    let pr = pr_payload(REPO_ID, &repo, "lorenzolfm", "lorenzolfm", 265, &head, &target);
    let mut pr: serde_json::Value = serde_json::from_slice(&pr).unwrap();
    pr["pull_request"]["head"]["ref"] = serde_json::json!("topic");
    let pr = deliver_webhook(&harness, "pull_request", serde_json::to_vec(&pr).unwrap());
    let pr = if pr_first {
        let pr = pr.await;
        assert_ignored(&push("topic", &before, &head).await);
        pr
    } else {
        assert_ignored(&push("topic", &before, &head).await);
        pr.await
    };
    let main = push("main", &before, &main_head).await;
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
        (main, &before, "refs/heads/main", crate::proto::JobState::Succeeded),
    ] {
        let run_id = accepted_run_id(&response);
        let result = tokio::time::timeout(WAIT_MAX, async {
            loop {
                let mut updates = control
                    .watch_run(crate::proto::WatchRunRequest { run_id })
                    .await
                    .unwrap()
                    .into_inner();
                while let Some(update) = updates.message().await.unwrap() {
                    if update.run.as_ref().unwrap().finished_at.is_some() {
                        return update;
                    }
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
            assert_eq!(run.state(), crate::proto::RunState::Failed);
            assert_deduplicated(&push("main", &before, &head).await, run_id);
            let unchanged =
                control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
            assert_eq!(unchanged.run.unwrap().state(), crate::proto::RunState::Failed);
        }
        assert_eq!(
            result.jobs.iter().any(|job| job.name == "pr-only"),
            ref_name == "refs/pull/265/head"
        );
    }

    worker_stop.cancel();
    worker_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    std::fs::remove_dir_all(temp).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn when_paths_queues_a_step_only_for_pull_requests_that_change_matching_files() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    harness.register_garimpo_project(&mut control).await;
    let temp = temp_e2e_dir("paths");
    let git_root = temp.join("git");
    let author = temp.join("author");
    let owner = git_root.join("lorenzolfm");
    std::fs::create_dir_all(author.join("ios")).unwrap();
    std::fs::create_dir_all(&owner).unwrap();
    run_git_test_cmd(&author, &["init", "-q", "--initial-branch=main"]);
    std::fs::write(author.join("ios/App.swift"), "let app = 1\n").unwrap();
    std::fs::write(
        author.join("ci.toml"),
        r#"
[[steps]]
name = "lint"
command = "true"

[[steps]]
name = "ios"
labels = ["macbook"]
command = "true"
when.paths = ["ios/**", "!**/*.md"]

[[steps]]
name = "ios-upload"
needs = ["ios"]
command = "true"
when.status = "always"
"#,
    )
    .unwrap();
    run_git_test_cmd(&author, &["add", "."]);
    run_git_test_cmd(&author, &["commit", "-qm", "base"]);

    run_git_test_cmd(&author, &["checkout", "-qb", "docs"]);
    std::fs::write(author.join("ios/README.md"), "docs\n").unwrap();
    run_git_test_cmd(&author, &["add", "."]);
    run_git_test_cmd(&author, &["commit", "-qm", "docs"]);
    let docs = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    run_git_test_cmd(&author, &["commit", "--allow-empty", "-qm", "unknown base"]);
    let unknown_base = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    run_git_test_cmd(&author, &["checkout", "-q", "-b", "move", "main"]);
    run_git_test_cmd(&author, &["mv", "ios/App.swift", "App.swift"]);
    run_git_test_cmd(&author, &["commit", "-qm", "move out of ios"]);
    let moved = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    run_git_test_cmd(&author, &["checkout", "-q", "main"]);
    std::fs::write(author.join("ios/App.swift"), "let app = 2\n").unwrap();
    run_git_test_cmd(&author, &["commit", "-qam", "ios change on main"]);
    let target = run_git_test_cmd(&author, &["rev-parse", "HEAD"]);
    run_git_test_cmd(&owner, &["clone", "-q", "--bare", author.to_str().unwrap(), "garimpo.git"]);

    let socket = temp.join("s");
    let (daemon_stop, daemon_task) = spawn_fake_nix_daemon(&socket);
    let eval = temp.join("eval");
    write_nix_eval_jobs_script(&eval, "exit 0\n");
    let (worker_stop, worker_task) = spawn_test_worker(
        &harness.grpc_url,
        &mut control,
        "paths-worker",
        &temp.join("worker"),
        &git_root,
        &eval,
        &socket,
    )
    .await;

    let missing = "1".repeat(40);
    for (number, branch, head, base, selected) in [
        (1, "docs", &docs, &target, false),
        (2, "move", &moved, &target, true),
        (3, "unknown-base", &unknown_base, &missing, true),
    ] {
        let repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });
        let body = pr_payload(REPO_ID, &repo, "lorenzolfm", "lorenzolfm", number, head, base);
        let mut body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        body["pull_request"]["head"]["ref"] = serde_json::json!(branch);
        let response =
            deliver_webhook(&harness, "pull_request", serde_json::to_vec(&body).unwrap()).await;
        let run_id = accepted_run_id(&response);
        let result = tokio::time::timeout(WAIT_MAX, async {
            loop {
                let run = control
                    .get_run(crate::proto::GetRunRequest { run_id })
                    .await
                    .unwrap()
                    .into_inner();
                let finished = |name: &str| {
                    run.jobs.iter().any(|job| job.name == name && job.finished_at.is_some())
                };
                if finished("nix-eval") && finished("lint") {
                    return run;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{branch}: nix-eval and the lint step did not finish"));
        let run = result.run.unwrap();
        let ios = result.jobs.iter().find(|job| job.name == "ios").unwrap();
        assert_eq!(result.jobs.iter().any(|job| job.name == "ios-upload"), selected, "{branch}");
        if selected {
            assert_eq!(ios.state(), crate::proto::JobState::Queued, "{branch}");
            assert_eq!(run.state(), crate::proto::RunState::Waiting, "{branch}");
            continue;
        }
        assert_eq!(ios.state(), crate::proto::JobState::Skipped);
        assert_eq!(ios.summary_markdown.as_deref(), Some("No changed file matches when.paths."));
        assert_eq!(run.state(), crate::proto::RunState::Succeeded);
        let (pool, closer, _client) =
            crate::serve::mcp_tests::pool_of(&harness.test_database).await;
        let grant = database::types::mcp::McpTokenGrant::Read { ttl: "1d".parse().unwrap() };
        let token = crate::serve::mcp_tests::mint_token(&pool, "paths", grant).await;
        let router = handlers::mcp::router(handlers::mcp::McpState::new(
            pool,
            std::sync::Arc::new(seal::testing::cipher()),
        ));
        let arguments = serde_json::json!({ "run_id": run_id.to_string() });
        let response =
            crate::serve::mcp_tests::call_tool(&router, &token, "get_run", arguments).await;
        let shown = crate::serve::mcp_tests::tool_json(&response);
        let shown = shown["jobs"].as_array().unwrap().iter().find(|job| job["name"] == "ios");
        assert_eq!(shown.unwrap()["state"], "skipped");
        assert_eq!(shown.unwrap()["summary_markdown"], "No changed file matches when.paths.");
        closer.close();
        for (name, conclusion) in [("garimpo / ios", "neutral"), ("garimpo / all", "success")] {
            tokio::time::timeout(WAIT_MAX, async {
                loop {
                    let recorded = harness.mock_state.recorded().await;
                    if recorded.iter().any(|request| {
                        request.body["name"] == name && request.body["conclusion"] == conclusion
                    }) {
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{name} never finished as {conclusion}"));
        }
    }

    worker_stop.cancel();
    worker_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    std::fs::remove_dir_all(temp).unwrap();
}

async fn start_leased_job(
    worker: &mut WorkerClient,
    bearer: &str,
) -> crate::proto::LeasedJobAssignment {
    let leased = wait_for_lease(worker, bearer).await.unwrap();
    start_push_job(worker, bearer, leased.job.as_ref().unwrap().id, leased.lease_id).await;
    leased
}

async fn succeed_leased_job(
    worker: &mut WorkerClient,
    bearer: &str,
    leased: &crate::proto::LeasedJobAssignment,
) -> crate::proto::RunState {
    let request = crate::proto::CompleteJobRequest {
        job_id: leased.job.as_ref().unwrap().id,
        lease_id: leased.lease_id,
        outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
            crate::proto::JobSucceededInput { summary_markdown: None },
        )),
        stats: None,
        summary_json: None,
    };
    let completed = worker.complete_job(bearer_request(request, bearer)).await.unwrap();
    completed.into_inner().run.unwrap().state()
}

fn check_input(name: &str, spec: &serde_json::Value) -> crate::proto::NewJobInput {
    crate::proto::NewJobInput {
        name: name.to_owned(),
        kind: Some(crate::proto::JobKindInput {
            kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
        }),
        depends_on: Vec::new(),
        required_arch: Some(crate::proto::WorkerArchInput {
            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
        }),
        required_labels: vec!["ci-server".to_owned()],
        spec_json: spec.to_string(),
        max_attempts: Some(1),
        reuse_key: None,
    }
}

fn step_inputs(steps: &[(&str, &[&str], u8)]) -> Vec<crate::proto::NewJobInput> {
    steps
        .iter()
        .map(|&(name, needs, key)| crate::proto::NewJobInput {
            name: name.to_owned(),
            kind: Some(crate::proto::JobKindInput {
                kind: Some(crate::proto::job_kind_input::Kind::Step(())),
            }),
            depends_on: needs.iter().map(|need| (*need).to_owned()).collect(),
            required_arch: Some(crate::proto::WorkerArchInput {
                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
            }),
            required_labels: vec!["ci-server".to_owned()],
            spec_json: serde_json::json!({ "ci_toml_step": name }).to_string(),
            max_attempts: Some(1),
            reuse_key: Some(vec![key; 32]),
        })
        .collect()
}

async fn report_steps(
    worker: &mut WorkerClient,
    bearer: &str,
    head_tree: &str,
    steps: &[(&str, &[&str], u8)],
) -> Vec<crate::proto::Job> {
    let eval = start_leased_job(worker, bearer).await;
    let request = crate::proto::ReportEvalJobsRequest {
        eval_job_id: eval.job.as_ref().unwrap().id,
        lease_id: eval.lease_id,
        jobs: step_inputs(steps),
        head_tree: Some(head_tree.to_owned()),
    };
    let reported = worker.report_eval_jobs(bearer_request(request, bearer)).await.unwrap();
    succeed_leased_job(worker, bearer, &eval).await;
    reported.into_inner().jobs
}

#[tokio::test]
async fn a_repeated_evaluation_that_drops_a_dependency_is_refused_by_name() {
    let harness = WalkingHarness::start(false).await;
    let (_control, mut worker, bearer) = setup_push_worker(&harness).await;
    accepted_run_id(&push_commit(&harness, "main", &"c".repeat(40)).await);
    let eval = start_leased_job(&mut worker, &bearer).await;
    let mut report = crate::proto::ReportEvalJobsRequest {
        eval_job_id: eval.job.as_ref().unwrap().id,
        lease_id: eval.lease_id,
        jobs: step_inputs(&[("test", &[], 1), ("release", &["test"], 2)]),
        head_tree: None,
    };
    for _ in 0..2 {
        let reported = worker.report_eval_jobs(bearer_request(report.clone(), &bearer)).await;
        assert_eq!(reported.unwrap().into_inner().jobs.len(), 2);
    }
    report.jobs[1].depends_on.clear();
    let refused = worker.report_eval_jobs(bearer_request(report, &bearer)).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::InvalidArgument);
    assert_eq!(
        refused.message(),
        "reported jobs differ from those that the run already has: `release` no longer depends on \
         `test`"
    );
}

#[tokio::test]
async fn a_push_to_main_reuses_what_its_pull_request_passed_and_says_so() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let tree = "7".repeat(40);
    let head = "a".repeat(40);

    let repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });
    let base = "b".repeat(40);
    let body = pr_payload(REPO_ID, &repo, "lorenzolfm", "lorenzolfm", 7, &head, &base);
    let source = accepted_run_id(&deliver_webhook(&harness, "pull_request", body).await);
    let reported = report_steps(&mut worker, &bearer, &tree, &[("lint", &[], 1)]).await;
    assert_eq!(reported[0].reused_from_run_id, None);
    let lint = start_leased_job(&mut worker, &bearer).await;
    let state = succeed_leased_job(&mut worker, &bearer, &lint).await;
    assert_eq!(state, crate::proto::RunState::Succeeded);

    let pushed = accepted_run_id(&push_commit(&harness, "main", &"c".repeat(40)).await);
    let steps: &[(&str, &[&str], u8)] = &[("lint", &[], 1), ("release", &["lint"], 2)];
    let reported = report_steps(&mut worker, &bearer, &tree, steps).await;
    let sources: Vec<Option<i64>> = reported.iter().map(|job| job.reused_from_run_id).collect();
    assert_eq!(sources, [Some(source), None]);
    let release = start_leased_job(&mut worker, &bearer).await;
    assert_eq!(release.job.as_ref().unwrap().name, "release", "only the new job runs");
    let state = succeed_leased_job(&mut worker, &bearer, &release).await;
    assert_eq!(state, crate::proto::RunState::Succeeded);

    let found =
        control.get_run(crate::proto::GetRunRequest { run_id: pushed }).await.unwrap().into_inner();
    let lint = found.jobs.iter().find(|job| job.name == "lint").unwrap();
    assert_eq!(lint.state(), crate::proto::JobState::Succeeded);
    assert_eq!((lint.worker_id, lint.attempt), (None, 0));
    let text = format!("Reused from run #{source}, which passed on the same tree.");
    assert_eq!(lint.summary_markdown.as_ref(), Some(&text));

    let (pool, closer, _client) = crate::serve::mcp_tests::pool_of(&harness.test_database).await;
    let grant = database::types::mcp::McpTokenGrant::Read { ttl: "1d".parse().unwrap() };
    let token = crate::serve::mcp_tests::mint_token(&pool, "reuse", grant).await;
    let router = handlers::mcp::router(handlers::mcp::McpState::new(
        pool,
        std::sync::Arc::new(seal::testing::cipher()),
    ));
    let arguments = serde_json::json!({ "run_id": pushed.to_string() });
    let response = crate::serve::mcp_tests::call_tool(&router, &token, "get_run", arguments).await;
    let shown = crate::serve::mcp_tests::tool_json(&response);
    let shown = shown["jobs"].as_array().unwrap().iter().find(|job| job["name"] == "lint");
    assert_eq!(shown.unwrap()["reused_from_run_id"], source);
    assert_eq!(shown.unwrap()["summary_markdown"], text);
    closer.close();

    let run_link = format!("Reused from [run #{source}](");
    for (name, field) in [("garimpo / lint", "summary"), ("garimpo / all", "text")] {
        tokio::time::timeout(WAIT_MAX, async {
            loop {
                let recorded = harness.mock_state.recorded().await;
                let says_so = recorded.iter().any(|request| {
                    request.body["name"] == name
                        && request.body["conclusion"] == "success"
                        && request.body["output"][field]
                            .as_str()
                            .is_some_and(|said| said.contains(&run_link))
                });
                if says_so {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{name} never linked to the reused run"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flake_check_limited_to_main_shows_as_skipped_and_passes_a_pull_request() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let body = pr_payload(
        REPO_ID,
        &serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } }),
        "lorenzolfm",
        "lorenzolfm",
        732,
        &"a".repeat(40),
        &"b".repeat(40),
    );
    let run_id = accepted_run_id(&deliver_webhook(&harness, "pull_request", body).await);
    let eval = wait_for_lease(&mut worker, &bearer).await.unwrap();
    let eval_id = eval.job.unwrap().id;
    start_push_job(&mut worker, &bearer, eval_id, eval.lease_id).await;
    let boot = "checks.x86_64-linux.boot";
    let mut report = crate::proto::ReportEvalJobsRequest {
        eval_job_id: eval_id,
        lease_id: eval.lease_id,
        jobs: vec![
            check_input("lint", &serde_json::json!({ "flake_attr": "checks.x86_64-linux.lint" })),
            check_input("boot", &serde_json::json!({ "flake_attr": boot, "skip_reason": "other" })),
        ],
        head_tree: None,
    };
    let refused = worker.report_eval_jobs(bearer_request(report.clone(), &bearer)).await;
    assert_eq!(refused.unwrap_err().code(), tonic::Code::InvalidArgument);
    report.jobs[1].spec_json =
        serde_json::json!({ "flake_attr": boot, "skip_reason": "branch" }).to_string();
    drop(worker.report_eval_jobs(bearer_request(report, &bearer)).await.unwrap());
    let evaluated = crate::proto::CompleteJobRequest {
        job_id: eval_id,
        lease_id: eval.lease_id,
        outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
            crate::proto::JobSucceededInput { summary_markdown: None },
        )),
        stats: None,
        summary_json: None,
    };
    drop(worker.complete_job(bearer_request(evaluated, &bearer)).await.unwrap());

    let lint = wait_for_lease(&mut worker, &bearer).await.unwrap();
    let lint_job = lint.job.unwrap();
    assert_eq!(lint_job.name, "lint");
    start_push_job(&mut worker, &bearer, lint_job.id, lint.lease_id).await;
    succeed_push_job(&mut worker, &bearer, lint_job.id, lint.lease_id, None).await;

    let shown = control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    let skipped = shown.jobs.iter().find(|job| job.name == "boot").unwrap();
    let reason = "The run's branch does not match when.branch.";
    assert_eq!(skipped.state(), crate::proto::JobState::Skipped);
    assert_eq!(skipped.summary_markdown.as_deref(), Some(reason));
    for (name, conclusion, text) in
        [("garimpo / boot", "neutral", reason), ("garimpo / all", "success", "1 skipped")]
    {
        tokio::time::timeout(WAIT_MAX, async {
            loop {
                let recorded = harness.mock_state.recorded().await;
                if recorded.iter().any(|request| {
                    request.body["name"] == name
                        && request.body["conclusion"] == conclusion
                        && request.body["output"]["summary"]
                            .as_str()
                            .is_some_and(|summary| summary.contains(text))
                }) {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{name} never finished as {conclusion}"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nix_daemon_socket_refuses_then_recovers_without_failing_waiting_job() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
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

    let body = push_payload(REPO_ID, "lorenzolfm", "main", &head_sha);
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
        "builder-refused",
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

#[tokio::test]
async fn nix_daemon_loss_requeues_a_single_attempt_check_and_step_without_failing_the_push() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let run_id = accepted_run_id(&push_commit(&harness, "main", &"a".repeat(40)).await);
    let eval = start_leased_job(&mut worker, &bearer).await;
    let mut jobs = vec![check_input(
        "lints",
        &serde_json::json!({ "flake_attr": "checks.x86_64-linux.lints" }),
    )];
    jobs.extend(step_inputs(&[("package-linux", &["lints"], 1)]));
    let report = crate::proto::ReportEvalJobsRequest {
        eval_job_id: eval.job.as_ref().unwrap().id,
        lease_id: eval.lease_id,
        jobs,
        head_tree: Some("7".repeat(40)),
    };
    drop(worker.report_eval_jobs(bearer_request(report, &bearer)).await.unwrap());
    succeed_leased_job(&mut worker, &bearer, &eval).await;

    let cases = [
        ("lints", crate::proto::JobKind::NixBuild, "nix-store --serve: unexpected end of file"),
        (
            "package-linux",
            crate::proto::JobKind::Step,
            "Nix daemon disconnected unexpectedly (maybe it crashed?)",
        ),
    ];
    for (name, kind, summary) in cases {
        let first = start_leased_job(&mut worker, &bearer).await;
        let job = first.job.unwrap();
        assert_eq!(job.name, name);
        assert_eq!(job.kind(), kind);
        assert_eq!((job.attempt, job.max_attempts), (1, 1));
        let request = crate::proto::CompleteJobRequest {
            job_id: job.id,
            lease_id: first.lease_id,
            outcome: Some(crate::proto::complete_job_request::Outcome::InfraFailed(
                crate::proto::JobInfraFailedInput {
                    summary_markdown: Some(summary.to_owned()),
                    network_failure: false,
                    out_of_memory: false,
                },
            )),
            stats: None,
            summary_json: None,
        };
        let response = worker.complete_job(bearer_request(request, &bearer)).await.unwrap();
        let queued = response.into_inner().job.unwrap();
        assert_eq!(queued.state(), crate::proto::JobState::Queued);
        assert_eq!(queued.id, job.id);
        assert_eq!((queued.attempt, queued.max_attempts), (1, 2));

        let retry = start_leased_job(&mut worker, &bearer).await;
        let next = retry.job.as_ref().unwrap();
        assert_eq!(next.id, job.id);
        assert_eq!((next.attempt, next.max_attempts), (2, 2));
        succeed_leased_job(&mut worker, &bearer, &retry).await;
    }

    let run = control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(run.run.unwrap().state(), crate::proto::RunState::Succeeded);
    for (name, _, summary) in cases {
        let job = run.jobs.iter().find(|job| job.name == name).unwrap();
        assert_eq!(job.state(), crate::proto::JobState::Succeeded);
        assert_eq!(job.earlier_attempts.len(), 1);
        let earlier = &job.earlier_attempts[0];
        assert_eq!(earlier.attempt, 1);
        assert_eq!(earlier.line.as_deref(), Some(summary));
        assert_eq!(earlier.retry(), crate::proto::JobRetryKind::Automatic);
        assert_eq!(earlier.cause(), crate::proto::FailureCause::Infrastructure);
    }
    let expected = ["garimpo / lints", "garimpo / package-linux", "garimpo / all"];
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let checks = harness.mock_state.recorded().await;
            for check in &checks {
                assert_ne!(check.body["conclusion"], "failure", "{}", check.body["name"]);
            }
            if expected.iter().all(|&name| {
                checks.iter().any(|check| {
                    check.body["name"] == name && check.body["conclusion"] == "success"
                })
            }) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("both retried jobs and the aggregate check should report success");
}

#[tokio::test(flavor = "multi_thread")]
async fn nix_daemon_disconnect_mid_job_requeues_and_passes_on_next_attempt() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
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

    let body = push_payload(REPO_ID, "lorenzolfm", "main", &head_sha);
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
        "builder-drop",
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
    let mut control = ControlClient::new(harness.signed_in().await);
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

    let body = push_payload(REPO_ID, "lorenzolfm", "main", &head_sha);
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
        "builder-exhaust",
        &state_dir,
        &git_root,
        &always_drop_script,
        &sock_path,
    )
    .await;

    let completed = wait_for_completed_job_check(&harness.mock_state).await;
    let title = completed.body["output"]["title"].as_str().unwrap();
    let summary = completed.body["output"]["summary"].as_str().unwrap();
    assert_eq!(title, "garimpo / nix-eval: infrastructure failure (attempt 3/3)");
    assert!(summary.contains("Infrastructure failure"), "{summary}");
    assert!(summary.contains("Nix daemon disconnected"), "{summary}");

    let final_run =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(final_run.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Failed));
    assert_eq!(final_run.jobs[0].state, i32::from(crate::proto::JobState::WorkerLost));
    assert_eq!(final_run.jobs[0].attempt, 3);
    let automatic = i32::from(crate::proto::JobRetryKind::Automatic);
    let infrastructure = i32::from(crate::proto::FailureCause::Infrastructure);
    let earlier: Vec<_> = final_run.jobs[0]
        .earlier_attempts
        .iter()
        .map(|earlier| (earlier.attempt, earlier.retry, earlier.cause))
        .collect();
    assert_eq!(earlier, [(1, automatic, infrastructure), (2, automatic, infrastructure)]);
    for earlier in &final_run.jobs[0].earlier_attempts {
        assert_eq!(earlier.worker_name, "builder-exhaust");
        let line = earlier.line.as_deref().unwrap();
        assert!(line.contains("Nix daemon disconnected"), "{line}");
        assert!(earlier.retried_at.is_some());
    }

    worker_stop.cancel();
    worker_task.await.unwrap().unwrap();
    daemon_stop.cancel();
    daemon_task.await.unwrap();
    drop(std::fs::remove_dir_all(&temp));
}

#[tokio::test(flavor = "multi_thread")]
async fn failing_derivation_still_reports_failure_on_first_attempt() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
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

    let body = push_payload(REPO_ID, "lorenzolfm", "main", &head_sha);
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
        "builder-drvfail",
        &state_dir,
        &git_root,
        &fail_drv_script,
        &sock_path,
    )
    .await;

    let completed = wait_for_completed_job_check(&harness.mock_state).await;
    assert_eq!(completed.body["conclusion"], "failure");
    assert_eq!(completed.body["output"]["title"].as_str().unwrap(), "garimpo / nix-eval: failed");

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
    let mut control = ControlClient::new(harness.signed_in().await);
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

    let body = push_payload(REPO_ID, "lorenzolfm", "main", &head_sha);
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
        "builder-restart",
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
        i32::from(crate::proto::RunState::Waiting),
        "run must wait after graceful worker stop"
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
        role: garimpo_worker::options::Role::Server(garimpo_worker::node::Config::default()),
        pause_file: None,
        server: harness.grpc_url.clone(),
        name: "builder-restart".to_owned(),
        state_dir: state_dir.clone(),
        token_file: None,
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: vec!["ci-server".to_owned()],
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl: std::time::Duration::from_secs(10),
        job_timeout: std::time::Duration::from_mins(1),
        nix_binary: "nix".to_owned(),
        nix_eval_jobs_binary: eval_script.display().to_string(),
        nix_cores: None,
        nix_max_jobs: None,
        cache_url: None,
        bind_interface: None,
        bind_address: None,
        caffeinate_per_job: None,
        memory_ceiling_mib: garimpo_worker::nix::CI_SERVER_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
        batch: None,
        gate: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        nix_gc: None,
        budget: None,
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
                && req.body["output"]["title"].as_str()
                    == Some("garimpo / check: passed (attempt 2/2)")
                && req.body["output"]["summary"].as_str().is_some_and(|summary| {
                    summary.contains(
                        "- Attempt 1 on `builder-restart` (infrastructure, given back by the \
                         worker): `The worker stopped this step before it ended.`",
                    )
                })
        });
        let run_completed = recorded.iter().any(|req| {
            req.body.get("status").and_then(serde_json::Value::as_str) == Some("completed")
                && req.body.get("conclusion").and_then(serde_json::Value::as_str) == Some("success")
                && req.body["output"]["title"].as_str() == Some("garimpo / all: passed (2/2)")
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
    let mut control = ControlClient::new(harness.signed_in().await);
    let mut worker = WorkerClient::new(channel);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["ci-server".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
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
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec!["ci-server".to_owned()],
            max_concurrency: 4,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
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

    let leased_eval = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
                    check_input(
                        "fmtRust",
                        &serde_json::json!({ "flake_attr": "checks.x86_64-linux.fmtRust" }),
                    ),
                    check_input(
                        "clippy",
                        &serde_json::json!({ "flake_attr": "checks.x86_64-linux.clippy" }),
                    ),
                    crate::proto::NewJobInput {
                        name: "lint".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["ci-server".to_owned()],
                        spec_json: r#"{"ci_toml_step":"lint"}"#.to_owned(),
                        max_attempts: Some(1),
                        reuse_key: None,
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
                        required_labels: vec!["ci-server".to_owned()],
                        spec_json: r#"{"ci_toml_step":"mutants"}"#.to_owned(),
                        max_attempts: Some(1),
                        reuse_key: None,
                    },
                ],
                head_tree: None,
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
        let child = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
        let request = crate::proto::CompleteJobRequest {
            job_id: job.id,
            lease_id: child.lease_id,
            outcome: Some(outcome),
            stats: None,
            summary_json: None,
        };
        let completed = worker.complete_job(bearer_request(request, &bearer)).await.unwrap();
        if job.name == "fmtRust" {
            let failed = completed.into_inner().job.unwrap();
            assert_eq!(failed.state(), crate::proto::JobState::Failed);
            assert_eq!((failed.attempt, failed.max_attempts), (1, 1));
        }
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
    let leased_push = wait_for_lease(&mut worker, &bearer).await.unwrap();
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
    let features::projects::GetProjectOutcome::Found {
        project: elo_proj,
        targets: elo_targets,
        admissibility,
    } = elo
    else {
        panic!("expected elo project");
    };
    assert_eq!(admissibility.len(), elo_targets.len());
    for target in &elo_targets {
        assert_eq!(admissibility[&target.id], features::batch::BatchTargetAdmissibility::Unknown);
    }
    assert_eq!(elo_proj.config_sync_error, None);
    assert_eq!(elo_proj.config_sync_error_at, None);
    let elo_names: std::collections::BTreeSet<&str> =
        elo_targets.iter().filter(|t| t.enabled).map(|t| &*t.name).collect();
    assert_eq!(elo_names, std::collections::BTreeSet::from(["block", "frame"]));

    let mut control = ControlClient::new(harness.signed_in().await);
    let listed = control
        .list_projects(crate::proto::ListProjectsRequest { limit: Some(10) })
        .await
        .unwrap()
        .into_inner()
        .projects;
    for slug in ["lune", "broken"] {
        let found = database::within(
            database::Budget::of(1),
            features::projects::get_by_slug(&pool, slug.parse().unwrap()),
        )
        .await
        .unwrap();
        let features::projects::GetProjectOutcome::Found { project, targets, .. } = found else {
            panic!("expected {slug} project");
        };
        assert!(targets.is_empty(), "{slug} should have no targets, got {targets:?}");
        let summary = listed.iter().find(|item| item.slug == slug).unwrap();
        assert_eq!(summary.config_sync_error, project.config_sync_error);
        assert_eq!(
            summary.config_sync_error_at.as_ref().map(|at| at.seconds),
            project.config_sync_error_at.map(time::OffsetDateTime::unix_timestamp),
        );
        if slug == "broken" {
            assert!(
                project.config_sync_error.is_some(),
                "broken project should persist garimpo.toml parse error",
            );
            assert!(
                project.config_sync_error_at.is_some(),
                "broken project should persist garimpo.toml error timestamp",
            );
        } else {
            assert_eq!(project.config_sync_error, None);
            assert_eq!(project.config_sync_error_at, None);
        }
    }
}

#[tokio::test]
async fn default_branch_push_webhook_syncs_garimpo_toml_via_outbox_and_ignores_feature_branch() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            if recorded
                .iter()
                .any(|req| req.path == "/repos/lorenzolfm/garimpo/contents/garimpo.toml")
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("initial registration config sync completed");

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
    let (status, response) = send_http(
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
    assert!(status.is_success(), "feature push returned {status}");
    assert_ignored(&serde_json::from_slice(&response).unwrap());

    let pool = harness.public_db.pool();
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
    let mut control = ControlClient::new(harness.signed_in().await);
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

fn sample_project_garimpo_toml(slug: &str, targets: &[&str]) -> String {
    use std::fmt::Write as _;

    let mut toml = format!(
        "[project]\n\
         slug = \"{slug}\"\n\
         repo_url = \"https://github.com/lorenzolfm/{slug}\"\n\
         default_branch = \"main\"\n\n\
         [triggers]\n\
         on_push = false\n\
         on_pull_request = false\n\n"
    );
    for name in targets {
        write!(
            toml,
            "[[fuzz_targets]]\n\
             name = \"{name}\"\n\
             image = \"ghcr.io/lorenzolfm/{slug}-fuzz:main\"\n\
             binary = \"/targets/{name}\"\n\
             default_duration_seconds = 1800\n\
             cpu_millicores = 1000\n\
             memory_mib = 1024\n\
             idle_eligible = true\n\n"
        )
        .unwrap();
    }
    toml
}

#[tokio::test]
async fn default_branch_push_syncs_garimpo_toml_retries_and_keeps_valid_config() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let mut projects = ProjectsClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            if recorded
                .iter()
                .any(|req| req.path == "/repos/lorenzolfm/garimpo/contents/garimpo.toml")
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("initial sync attempts garimpo.toml fetch on registration");
    let before_push = projects
        .get_project(crate::proto::GetProjectRequest {
            lookup: Some(crate::proto::get_project_request::Lookup::Slug("garimpo".to_owned())),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(before_push.project.as_ref().unwrap().synced_config_toml.is_none());
    assert_eq!(before_push.targets.len(), 0);

    let config_v1 = sample_project_garimpo_toml("garimpo", &["frame", "compact_size"]);
    harness.mock_state.files.lock().await.insert(
        ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
        config_v1.clone(),
    );

    let feature_push = push_payload(REPO_ID, "lorenzolfm", "feat/no-config-sync", &"1".repeat(40));
    let (feat_status, feat_response) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-config-feat-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &feature_push)),
        ],
        feature_push,
    )
    .await;
    assert_eq!(feat_status, http::StatusCode::OK);
    let feat_response: serde_json::Value = serde_json::from_slice(&feat_response).unwrap();
    assert_ignored(&feat_response);
    assert_eq!(feat_response["reason"], "push to a branch other than the default branch");
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let after_feature = projects
        .get_project(crate::proto::GetProjectRequest {
            lookup: Some(crate::proto::get_project_request::Lookup::Slug("garimpo".to_owned())),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(after_feature.project.as_ref().unwrap().synced_config_toml.is_none());

    harness.mock_state.fail_first_contents_fetch.store(true, std::sync::atomic::Ordering::SeqCst);
    let main_push_1 = push_payload(REPO_ID, "lorenzolfm", "main", &"2".repeat(40));
    let (status_1, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-config-main-1"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &main_push_1)),
        ],
        main_push_1,
    )
    .await;
    assert_eq!(status_1, http::StatusCode::ACCEPTED);

    let synced_v1 = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let resp = projects
                .get_project(crate::proto::GetProjectRequest {
                    lookup: Some(crate::proto::get_project_request::Lookup::Slug(
                        "garimpo".to_owned(),
                    )),
                })
                .await
                .unwrap()
                .into_inner();
            if resp.project.as_ref().and_then(|p| p.synced_config_toml.as_deref())
                == Some(config_v1.as_str())
            {
                break resp;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("outbox retries 502 and syncs garimpo.toml on default-branch push");
    let enabled_v1: Vec<&str> = synced_v1
        .targets
        .iter()
        .filter(|target| target.enabled)
        .map(|target| target.name.as_str())
        .collect();
    assert_eq!(enabled_v1, ["compact_size", "frame"]);

    let config_v2 = sample_project_garimpo_toml("garimpo", &["frame", "headers"]);
    harness.mock_state.files.lock().await.insert(
        ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
        config_v2.clone(),
    );
    let main_push_2 = push_payload(REPO_ID, "lorenzolfm", "main", &"3".repeat(40));
    let (status_2, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-config-main-2"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &main_push_2)),
        ],
        main_push_2,
    )
    .await;
    assert_eq!(status_2, http::StatusCode::ACCEPTED);

    let synced_v2 = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let resp = projects
                .get_project(crate::proto::GetProjectRequest {
                    lookup: Some(crate::proto::get_project_request::Lookup::Slug(
                        "garimpo".to_owned(),
                    )),
                })
                .await
                .unwrap()
                .into_inner();
            if resp.project.as_ref().and_then(|p| p.synced_config_toml.as_deref())
                == Some(config_v2.as_str())
            {
                break resp;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("second default-branch push updates targets and disables removed target");
    let states_v2: Vec<(&str, bool)> =
        synced_v2.targets.iter().map(|target| (target.name.as_str(), target.enabled)).collect();
    assert_eq!(states_v2, [("compact_size", false), ("frame", true), ("headers", true)]);

    let wrong_slug_config = sample_project_garimpo_toml("other-project", &["frame"]);
    harness.mock_state.files.lock().await.insert(
        ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
        wrong_slug_config,
    );
    let fetches_before_invalid = harness
        .mock_state
        .recorded()
        .await
        .iter()
        .filter(|req| req.path == "/repos/lorenzolfm/garimpo/contents/garimpo.toml")
        .count();
    let main_push_3 = push_payload(REPO_ID, "lorenzolfm", "main", &"4".repeat(40));
    let (status_3, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-config-main-3"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &main_push_3)),
        ],
        main_push_3,
    )
    .await;
    assert_eq!(status_3, http::StatusCode::ACCEPTED);

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let count = harness
                .mock_state
                .recorded()
                .await
                .iter()
                .filter(|req| req.path == "/repos/lorenzolfm/garimpo/contents/garimpo.toml")
                .count();
            if count > fetches_before_invalid {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("invalid garimpo.toml fetch ran");
    let after_invalid = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let resp = projects
                .get_project(crate::proto::GetProjectRequest {
                    lookup: Some(crate::proto::get_project_request::Lookup::Slug(
                        "garimpo".to_owned(),
                    )),
                })
                .await
                .unwrap()
                .into_inner();
            if resp.project.as_ref().and_then(|p| p.config_sync_error.as_deref()).is_some() {
                break resp;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("invalid garimpo.toml error persisted on project");
    assert_eq!(
        after_invalid.project.as_ref().and_then(|p| p.synced_config_toml.as_deref()),
        Some(config_v2.as_str())
    );
    let persisted_error = after_invalid
        .project
        .as_ref()
        .and_then(|p| p.config_sync_error.as_deref())
        .expect("config_sync_error should be set");
    assert!(
        persisted_error.contains("does not match target project slug"),
        "unexpected config_sync_error: {persisted_error}",
    );
    assert!(
        after_invalid.project.as_ref().and_then(|p| p.config_sync_error_at.as_ref()).is_some(),
        "config_sync_error_at should be set",
    );

    harness.mock_state.files.lock().await.insert(
        ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
        config_v2.clone(),
    );
    let main_push_4 = push_payload(REPO_ID, "lorenzolfm", "main", &"5".repeat(40));
    let (status_4, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-config-main-4"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &main_push_4)),
        ],
        main_push_4,
    )
    .await;
    assert_eq!(status_4, http::StatusCode::ACCEPTED);

    let after_recovery = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let resp = projects
                .get_project(crate::proto::GetProjectRequest {
                    lookup: Some(crate::proto::get_project_request::Lookup::Slug(
                        "garimpo".to_owned(),
                    )),
                })
                .await
                .unwrap()
                .into_inner();
            if resp.project.as_ref().and_then(|p| p.config_sync_error.as_deref()).is_none() {
                break resp;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("restoring valid garimpo.toml clears config_sync_error");
    assert_eq!(
        after_recovery.project.as_ref().and_then(|p| p.synced_config_toml.as_deref()),
        Some(config_v2.as_str())
    );
    assert_eq!(after_recovery.project.as_ref().and_then(|p| p.config_sync_error_at.as_ref()), None);
}

async fn prepare_config_sync(
    harness: &WalkingHarness,
    project_id: database::types::ProjectId,
) -> garimpo::github::SyncProjectConfigPlan {
    use garimpo::outbox::Prepared as _;

    let context = garimpo::outbox::Context {
        database: harness.public_db.clone(),
        github: Some(std::sync::Arc::clone(&harness.github_client)),
        notifications: None,
    };
    Box::pin(database::within(
        features::github::SyncProjectConfig::TRANSACTIONS,
        features::github::SyncProjectConfig::prepare(
            context,
            features::github::SyncProjectConfig::new(project_id),
        ),
    ))
    .await
    .unwrap()
}

async fn commit_config_sync(
    harness: &WalkingHarness,
    project_id: database::types::ProjectId,
    plan: &garimpo::github::SyncProjectConfigPlan,
) -> Option<String> {
    use garimpo::outbox::Prepared as _;

    database::within(
        database::Budget::of(1),
        harness.public_db.pool().write(async |connection| {
            features::github::SyncProjectConfig::commit(connection, plan).await?;
            database::queries::projects::get_by_id(connection, project_id).await
        }),
    )
    .await
    .unwrap()
    .unwrap()
    .config_sync_error
}

#[tokio::test]
async fn stale_config_sync_plans_keep_newer_state_and_upsert_retries_a_failed_sync() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project_id =
        database::types::ProjectId::try_from(harness.register_garimpo_project(&mut control).await)
            .unwrap();
    let pool = harness.public_db.pool();
    let file_key = ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned());
    let valid = sample_project_garimpo_toml("garimpo", &["frame"]);

    wait_until_handled::<features::github::SyncProjectConfig>(
        &pool,
        "project_id",
        &project_id.to_string(),
    )
    .await;

    harness
        .mock_state
        .files
        .lock()
        .await
        .insert(file_key.clone(), "[project]\nslug = \0\n".to_owned());
    let stale_record = prepare_config_sync(&harness, project_id).await;
    let synced = database::within(
        database::Budget::of(1),
        features::projects::sync_config(&pool, "garimpo".parse().unwrap(), &valid),
    )
    .await
    .unwrap();
    assert!(matches!(synced, features::projects::SyncProjectConfigOutcome::Synced { .. }));
    assert_eq!(commit_config_sync(&harness, project_id, &stale_record).await, None);

    let fresh_record = prepare_config_sync(&harness, project_id).await;
    let recorded = commit_config_sync(&harness, project_id, &fresh_record).await.unwrap();
    assert!(recorded.contains("invalid garimpo.toml"), "{recorded}");
    assert!(recorded.contains('\u{FFFD}'), "{recorded}");

    harness.mock_state.files.lock().await.insert(file_key, valid);
    let stale_clear = prepare_config_sync(&harness, project_id).await;
    database::within(
        database::Budget::of(1),
        pool.write(async |connection| {
            database::queries::projects::record_config_sync_error(
                connection,
                project_id,
                "newer error",
            )
            .await
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        commit_config_sync(&harness, project_id, &stale_clear).await.as_deref(),
        Some("newer error"),
    );

    assert_eq!(harness.register_garimpo_project(&mut control).await, *project_id);
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let project = database::within(
                database::Budget::of(1),
                pool.read(async |connection| {
                    database::queries::projects::get_by_id(connection, project_id).await
                }),
            )
            .await
            .unwrap()
            .unwrap();
            if project.config_sync_error.is_none() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("upserting a project with a sync error retries the sync");
}

#[tokio::test]
async fn out_of_order_default_branch_push_webhooks_keep_current_branch_config() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let mut projects = ProjectsClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;
    assert!(project_id > 0);

    let older_sha = "1111111111111111111111111111111111111111";
    let newer_sha = "2222222222222222222222222222222222222222";
    let config_v1 = sample_project_garimpo_toml("garimpo", &["old_target"]);
    let config_v2 = sample_project_garimpo_toml("garimpo", &["new_target"]);
    {
        let mut files = harness.mock_state.files.lock().await;
        files.insert(
            ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), older_sha.to_owned()),
            config_v1,
        );
        files.insert(
            ("lorenzolfm/garimpo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
            config_v2.clone(),
        );
    }

    let newer_push = push_payload(REPO_ID, "lorenzolfm", "main", newer_sha);
    let (status_newer, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-ooo-newer"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &newer_push)),
        ],
        newer_push,
    )
    .await;
    assert_eq!(status_newer, http::StatusCode::ACCEPTED);

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let resp = projects
                .get_project(crate::proto::GetProjectRequest {
                    lookup: Some(crate::proto::get_project_request::Lookup::Slug(
                        "garimpo".to_owned(),
                    )),
                })
                .await
                .unwrap()
                .into_inner();
            if resp.project.as_ref().and_then(|p| p.synced_config_toml.as_deref())
                == Some(config_v2.as_str())
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("newer push synced v2");

    let fetches_before_older = harness
        .mock_state
        .recorded()
        .await
        .iter()
        .filter(|req| req.path == "/repos/lorenzolfm/garimpo/contents/garimpo.toml")
        .count();
    let older_push = push_payload(REPO_ID, "lorenzolfm", "main", older_sha);
    let (status_older, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-ooo-older"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &older_push)),
        ],
        older_push,
    )
    .await;
    assert_eq!(status_older, http::StatusCode::ACCEPTED);

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let count = harness
                .mock_state
                .recorded()
                .await
                .iter()
                .filter(|req| req.path == "/repos/lorenzolfm/garimpo/contents/garimpo.toml")
                .count();
            if count > fetches_before_older {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("delayed older push processed");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let final_project = projects
        .get_project(crate::proto::GetProjectRequest {
            lookup: Some(crate::proto::get_project_request::Lookup::Slug("garimpo".to_owned())),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        final_project.project.as_ref().and_then(|p| p.synced_config_toml.as_deref()),
        Some(config_v2.as_str())
    );
    let enabled_names: Vec<&str> = final_project
        .targets
        .iter()
        .filter(|target| target.enabled)
        .map(|target| target.name.as_str())
        .collect();
    assert_eq!(enabled_names, ["new_target"]);
}

#[tokio::test]
async fn initial_config_sync_imports_existing_unsynced_projects_once() {
    let harness = WalkingHarness::start(false).await;
    let mut projects = ProjectsClient::new(harness.signed_in().await);

    let elo_toml = sample_project_garimpo_toml("elo", &["frame", "utxo"]);
    harness.mock_state.files.lock().await.insert(
        ("lorenzolfm/elo".to_owned(), "garimpo.toml".to_owned(), "main".to_owned()),
        elo_toml.clone(),
    );

    let raw_projects = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"elo\"
repo = \"lorenzolfm/elo\"
github_repo_id = 515151
installation_id = 777888
visibility = \"private\"

[[projects]]
slug = \"uninstalled-repo\"
repo = \"lorenzolfm/uninstalled-repo\"
github_repo_id = 515152
visibility = \"private\"
";
    let pool = harness.public_db.pool();
    let mut declared = features::ci_projects::parse_projects_toml(raw_projects).unwrap();
    declared
        .set_installation(1, database::queries::ci_projects::DeclaredInstallation::NotInstalled);
    let reconciled = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_declared_projects(&pool, declared),
    )
    .await
    .unwrap();
    assert!(matches!(reconciled, features::ci_projects::ReconcileDeclaredOutcome::Reconciled(_)));

    let enqueued = database::within(
        database::Budget::of(1),
        features::projects::enqueue_unsynced_config_syncs(&pool),
    )
    .await
    .unwrap();
    assert_eq!(enqueued, 1);

    let synced = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let resp = projects
                .get_project(crate::proto::GetProjectRequest {
                    lookup: Some(crate::proto::get_project_request::Lookup::Slug("elo".to_owned())),
                })
                .await
                .unwrap()
                .into_inner();
            if resp.project.as_ref().and_then(|p| p.synced_config_toml.as_deref())
                == Some(elo_toml.as_str())
            {
                break resp;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("initial sync imports existing unsynced project");
    let names: Vec<&str> = synced.targets.iter().map(|target| target.name.as_str()).collect();
    assert_eq!(names, ["frame", "utxo"]);

    let enqueued_again = database::within(
        database::Budget::of(1),
        features::projects::enqueue_unsynced_config_syncs(&pool),
    )
    .await
    .unwrap();
    assert_eq!(enqueued_again, 0);
}

#[tokio::test]
async fn boot_syncs_schedule_only_configs_that_an_older_server_refused() {
    const SLUGS: [&str; 2] = ["never-synced", "once-synced"];
    let harness = WalkingHarness::start(false).await;
    let pool = harness.public_db.pool();
    let raw_projects = format!(
        "\
[defaults]
installation_id = {INSTALLATION_ID}
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"never-synced\"
repo = \"lorenzolfm/never-synced\"
github_repo_id = 515161

[[projects]]
slug = \"once-synced\"
repo = \"lorenzolfm/once-synced\"
github_repo_id = 515162
"
    );
    let declared = features::ci_projects::parse_projects_toml(&raw_projects).unwrap();
    let reconciled = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_declared_projects(&pool, declared),
    )
    .await
    .unwrap();
    assert!(matches!(reconciled, features::ci_projects::ReconcileDeclaredOutcome::Reconciled(_)));
    let with_target = sample_project_garimpo_toml("once-synced", &["frame"]);
    let synced = database::within(
        database::Budget::of(1),
        features::projects::sync_config(&pool, "once-synced".parse().unwrap(), &with_target),
    )
    .await
    .unwrap();
    assert!(matches!(synced, features::projects::SyncProjectConfigOutcome::Synced { .. }));

    let mut ids = Vec::new();
    for slug in SLUGS {
        let scheduled = format!(
            "{}[[triggers.schedules]]\nname = \"nightly\"\ncron = \"0 1 * * *\"\n",
            sample_project_garimpo_toml(slug, &[]),
        );
        harness.mock_state.files.lock().await.insert(
            (format!("lorenzolfm/{slug}"), "garimpo.toml".to_owned(), "main".to_owned()),
            scheduled,
        );
        let refused = database::within(
            database::Budget::of(1),
            pool.write(async |connection| {
                let slug = slug.parse().unwrap();
                let project =
                    database::queries::projects::get_by_slug(connection, &slug).await?.unwrap();
                database::queries::projects::record_config_sync_error(
                    connection,
                    project.id,
                    "config must declare at least one fuzz_targets or mutation_targets entry",
                )
                .await
            }),
        )
        .await
        .unwrap();
        ids.push(refused.id);
    }

    let enqueue = || {
        database::within(
            database::Budget::of(1),
            features::projects::enqueue_unsynced_config_syncs(&pool),
        )
    };
    assert_eq!(enqueue().await.unwrap(), 2);

    let mut target_counts = Vec::new();
    for id in ids {
        wait_until_handled::<features::github::SyncProjectConfig>(
            &pool,
            "project_id",
            &id.to_string(),
        )
        .await;
        let (project, targets, schedules) = database::within(
            database::Budget::of(1),
            pool.read(async |connection| {
                let project =
                    database::queries::projects::get_by_id(connection, id).await?.unwrap();
                let targets =
                    database::queries::projects::list_targets_for_project(connection, id).await?;
                let schedules =
                    database::queries::ci_schedules::list_for_project(connection, id).await?;
                Ok((project, targets, schedules))
            }),
        )
        .await
        .unwrap();
        assert_eq!(project.config_sync_error, None, "{}", &*project.slug);
        assert_eq!(schedules.len(), 1, "{}", &*project.slug);
        assert_eq!(schedules[0].name.as_deref(), Some("nightly"));
        assert!(targets.iter().all(|target| !target.enabled), "{targets:?}");
        target_counts.push(targets.len());
    }
    assert_eq!(target_counts, [0, 1]);
    assert_eq!(enqueue().await.unwrap(), 0);
}

async fn mcp_router(harness: &WalkingHarness) -> axum::Router {
    drop(harness.mock_state.repos.lock().await.insert(
        "lorenzolfm/garimpo".to_owned(),
        MockGithubRepo {
            id: REPO_ID,
            owner: "lorenzolfm".to_owned(),
            name: "garimpo".to_owned(),
            installation_id: INSTALLATION_ID,
            private: true,
            default_branch: "main".to_owned(),
            archived: false,
        },
    ));
    mcp_router_with_pool(harness, harness.public_db.pool())
}

fn mcp_router_with_pool(harness: &WalkingHarness, pool: database::Pool) -> axum::Router {
    let state = handlers::mcp::McpState::new(pool, std::sync::Arc::new(seal::testing::cipher()))
        .with_writes(features::mcp::WriteSettings {
            trigger: Some(features::mcp::TriggerSettings {
                github: harness.github_client.clone(),
                repo_file_fetcher: Some(harness.github_client.clone()),
                trusted_senders: features::github::TrustedSenders::default_owner(),
            }),
            runs_per_hour: features::mcp::RUNS_PER_HOUR_DEFAULT,
            commit: features::admin_logs::RunningCommit::NONE,
        });
    handlers::mcp::router(state)
}

#[tokio::test]
async fn mcp_checks_all_push_senders_but_only_for_the_requested_branch() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project = harness.register_garimpo_project(&mut control).await;
    let router = mcp_router(&harness).await;
    let writer = crate::serve::mcp_tests::mint_writer(&harness.public_db.pool(), "builder").await;
    let trigger = async |reference: &str| {
        crate::serve::mcp_tests::call_tool(
            &router,
            &writer,
            "trigger_run",
            serde_json::json!({"project":"garimpo","ref":reference}),
        )
        .await
    };
    let sha = "a".repeat(40);
    let (client, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .execute(
            "INSERT INTO github_trusted_pushes (github_repo_id, head_sha, ref_name, sender)
         VALUES ($1::bigint, $2::text, 'refs/heads/topic/ci', 'former')",
            &[&REPO_ID, &sha],
        )
        .await
        .unwrap();
    assert_eq!(trigger(&sha).await["result"]["isError"], true);
    let body = push_payload(REPO_ID, "LorenzoLfm", "z-topic", &sha);
    assert_eq!(deliver_webhook(&harness, "push", body).await["status"], "ignored");
    assert_eq!(trigger("topic/ci").await["result"]["isError"], true);
    assert_eq!(trigger(&sha).await["result"]["isError"], false);
    assert_eq!(push_commit(&harness, "topic/ci", &sha).await["status"], "ignored");
    assert_eq!(trigger("topic/ci").await["result"]["isError"], false);
    assert_eq!(harness.count_runs(&mut control, project).await, 2);
}

#[tokio::test]
async fn mcp_requires_trusted_push_and_limits_concurrent_triggers_across_routers() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project = harness.register_garimpo_project(&mut control).await;
    let router = mcp_router(&harness).await;
    let writer = crate::serve::mcp_tests::mint_writer(&harness.public_db.pool(), "builder").await;
    let trigger = async |arguments| {
        crate::serve::mcp_tests::call_tool(&router, &writer, "trigger_run", arguments).await
    };
    let branch = serde_json::json!({"project":"garimpo","ref":"topic/ci"});
    let sha = "a".repeat(40);
    let by_sha = serde_json::json!({"project":"garimpo","ref":sha});
    let untrusted = push_payload(REPO_ID, "outsider", "topic/ci", &sha);
    drop(post_webhook(&harness, "push", untrusted).await);
    for args in [
        branch.clone(),
        by_sha.clone(),
        serde_json::json!({"project":"garimpo","ref":"refs/pull/3/head"}),
        serde_json::json!({"project":"garimpo","ref":"fork:main"}),
        serde_json::json!({"project":"garimpo","ref":"missing"}),
    ] {
        let rejected = trigger(args).await;
        assert_eq!(rejected["result"]["isError"], true, "{rejected}");
    }
    let ignored = push_commit(&harness, "topic/ci", &sha).await;
    assert_eq!(ignored["status"], "ignored");
    for extra in ["command", "env", "jobs", "actor"] {
        let mut args = branch.clone();
        args[extra] = serde_json::json!("unexpected");
        assert_eq!(trigger(args).await["result"]["isError"], true);
    }
    assert_eq!(harness.count_runs(&mut control, project).await, 0);
    for i in 0..9 {
        let response = trigger(if i == 0 { by_sha.clone() } else { branch.clone() }).await;
        let run_id = crate::serve::mcp_tests::tool_json(&response)["run_id"].as_i64().unwrap();
        let detail =
            control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
        assert_eq!(detail.jobs.len(), 1);
        let run = detail.run.unwrap();
        assert_eq!(run.head_sha, sha);
        assert_eq!(run.actor, "garimpo-mcp");
        if i == 0 {
            assert_eq!(run.ref_name, format!("refs/commits/{sha}"));
        } else {
            assert_eq!(run.ref_name, "refs/heads/topic/ci");
        }
        assert_eq!(detail.mcp_actions[0].token_name, "builder");
    }
    let other = mcp_router(&harness).await;
    let (a, b) = tokio::join!(
        trigger(branch.clone()),
        crate::serve::mcp_tests::call_tool(&other, &writer, "trigger_run", branch.clone())
    );
    let outcomes = [a, b];
    assert_eq!(outcomes.iter().filter(|r| r["result"]["isError"] == false).count(), 1);
    assert!(outcomes.iter().any(|r| r.to_string().contains("hourly budget exhausted")));
    let exhausted = trigger(branch.clone()).await;
    assert!(exhausted.to_string().contains("hourly budget exhausted"), "{exhausted}");
    assert_eq!(harness.count_runs(&mut control, project).await, 10);
    let (client, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let refused = client
        .query_one("SELECT count(*) FROM admin_log_answers WHERE code = 8", &[])
        .await
        .unwrap();
    assert_eq!(refused.get::<_, i64>(0), 2);
    let independent =
        crate::serve::mcp_tests::mint_writer(&harness.public_db.pool(), "second").await;
    let extra =
        crate::serve::mcp_tests::call_tool(&other, &independent, "trigger_run", branch).await;
    assert_eq!(extra["result"]["isError"], false, "{extra}");
    for statement in [
        "UPDATE mcp_run_actions SET at = at - interval '1 hour'",
        "DELETE FROM mcp_run_actions",
        "TRUNCATE mcp_run_actions",
        "INSERT INTO mcp_run_actions
         SELECT a.admin_log_id, m.token_id, m.run_id, m.tool, l.at
         FROM admin_log_answers a JOIN admin_logs l ON l.id = a.admin_log_id
         CROSS JOIN mcp_run_actions m WHERE a.code = 8 LIMIT 1",
    ] {
        let error = client.batch_execute(statement).await.unwrap_err();
        assert_eq!(error.code(), Some(&tokio_postgres::error::SqlState::CHECK_VIOLATION));
    }
    let first_us: i64 = client
        .query_one(
            "SELECT (extract(epoch FROM min(at)) * 1000000)::bigint FROM mcp_run_actions",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let first =
        time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(first_us) * 1000).unwrap();
    let later = database::testing::pool_with_clock(
        harness.test_database.url(),
        std::num::NonZeroU16::MIN,
        database::WaitTimeout::new(WAIT_MAX).unwrap(),
        std::sync::Arc::new(move || first + time::Duration::HOUR),
    )
    .unwrap();
    let later_router = mcp_router_with_pool(&harness, later);
    let next =
        crate::serve::mcp_tests::call_tool(&later_router, &writer, "trigger_run", by_sha).await;
    assert_eq!(next["result"]["isError"], false, "{next}");
}

#[tokio::test]
async fn mcp_reruns_a_failed_job_and_run_detail_names_the_writer() {
    use seal::Open as _;

    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let router = mcp_router(&harness).await;
    let writer = crate::serve::mcp_tests::mint_writer(&harness.public_db.pool(), "repair").await;
    drop(push_commit(&harness, "main", &"b".repeat(40)).await);
    let lease = wait_for_lease(&mut worker, &bearer).await.unwrap();
    let job_id = lease.job.unwrap().id;
    let run_id = lease.run.unwrap().id;
    start_push_job(&mut worker, &bearer, job_id, lease.lease_id).await;
    let failed = worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: lease.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                    crate::proto::JobFailedInput { exit_code: Some(1), summary_markdown: None },
                )),
                stats: None,
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(failed.run.unwrap().state, i32::from(crate::proto::RunState::Failed));
    let arguments = serde_json::json!({"job_id":job_id.to_string()});
    let rerun =
        crate::serve::mcp_tests::call_tool(&router, &writer, "rerun_job", arguments.clone()).await;
    assert_eq!(crate::serve::mcp_tests::tool_json(&rerun)["run_id"], run_id);
    let detail =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(detail.jobs[0].state, i32::from(crate::proto::JobState::Queued));
    assert_eq!(detail.mcp_actions[0].tool, "rerun_job");
    assert_eq!(detail.mcp_actions[0].token_name, "repair");

    let (client, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let row = client
        .query_one(
            "SELECT body, code FROM admin_logs JOIN admin_log_answers ON admin_log_id = id
         WHERE method LIKE '%/McpRerunJob'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, i16>(1), 0);
    let sealed: Vec<u8> = row.get(0);
    let bytes =
        seal::testing::cipher().open::<seal::AdminLog, Vec<u8>, _>(sealed.as_slice()).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["token_name"], "repair");
    assert_eq!(body["tool"], "rerun_job");
    assert_eq!(body["arguments"], arguments);
    assert!(!body.to_string().contains(&writer));
    let cancel = crate::serve::mcp_tests::call_tool(
        &router,
        &writer,
        "cancel_run",
        serde_json::json!({"run_id":run_id.to_string()}),
    )
    .await;
    assert_eq!(crate::serve::mcp_tests::tool_json(&cancel)["run_id"], run_id);
    let detail =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(detail.run.unwrap().state, i32::from(crate::proto::RunState::Cancelled));
    assert_eq!(detail.mcp_actions[0].tool, "cancel_run");

    assert_eq!(client.execute("UPDATE projects SET enabled = false", &[]).await.unwrap(), 1);
    let refused =
        crate::serve::mcp_tests::call_tool(&router, &writer, "rerun_job", arguments).await;
    assert!(refused.to_string().contains("disabled"), "{refused}");
    let detail =
        control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(detail.run.unwrap().state, i32::from(crate::proto::RunState::Cancelled));
    assert_eq!(detail.jobs[0].state, i32::from(crate::proto::JobState::Cancelled));
    assert_eq!(detail.mcp_actions.len(), 2);
}

#[tokio::test]
async fn check_run_rerequested_patches_existing_job_and_aggregate_github_check_runs() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    let head_sha = "c".repeat(40);
    let accepted = push_commit(&harness, "main", &head_sha).await;
    let run_id = accepted_run_id(&accepted);
    let job_id = accepted["job_id"].as_i64().unwrap();
    let job_check_id = wait_for_job_check_run_id(&mut control, run_id).await;

    let run_id_typed = database::types::RunId::try_from(run_id).unwrap();
    let agg_check_id = tokio::time::timeout(WAIT_MAX, async {
        loop {
            let found = database::within(
                database::Budget::of(1),
                harness.public_db.pool().read(async move |connection| {
                    database::queries::ci_runs::get_run(connection, run_id_typed).await
                }),
            )
            .await
            .unwrap();
            if let Some(id) = found.and_then(|item| item.run.github_check_run_id) {
                break *id;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("aggregate check run id stored");

    let lease = wait_for_lease(&mut worker, &bearer).await.unwrap();
    start_push_job(&mut worker, &bearer, job_id, lease.lease_id).await;
    let failed = worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: lease.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                    crate::proto::JobFailedInput { exit_code: Some(1), summary_markdown: None },
                )),
                stats: None,
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(failed.run.unwrap().state, i32::from(crate::proto::RunState::Failed));

    let job_check_path = format!("/repos/lorenzolfm/garimpo/check-runs/{job_check_id}");
    let agg_check_path = format!("/repos/lorenzolfm/garimpo/check-runs/{agg_check_id}");
    wait_for_check_event(&harness.mock_state, "PATCH", "completed", &job_check_path).await;
    wait_for_check_event(&harness.mock_state, "PATCH", "completed", &agg_check_path).await;

    let job_rerun_body = serde_json::to_vec(&serde_json::json!({
        "action": "rerequested",
        "check_run": { "id": job_check_id, "head_sha": head_sha },
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
        },
        "sender": { "login": "lorenzolfm" },
    }))
    .unwrap();
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-check-run-rerequested-job"),
            ("x-github-event", "check_run"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &job_rerun_body)),
        ],
        job_rerun_body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);

    wait_for_check_event(&harness.mock_state, "PATCH", "queued", &job_check_path).await;
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            let agg_statuses: Vec<&str> = recorded
                .iter()
                .filter(|req| req.method == "PATCH" && req.path == agg_check_path)
                .filter_map(|req| req.body["status"].as_str())
                .collect();
            if agg_statuses.last() == Some(&"in_progress") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("aggregate check run patched back to in_progress on job rerun");

    let lease2 = wait_for_lease(&mut worker, &bearer).await.unwrap();
    start_push_job(&mut worker, &bearer, job_id, lease2.lease_id).await;
    let failed2 = worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: lease2.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                    crate::proto::JobFailedInput { exit_code: Some(1), summary_markdown: None },
                )),
                stats: None,
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(failed2.run.unwrap().state, i32::from(crate::proto::RunState::Failed));

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            let job_completed = recorded
                .iter()
                .filter(|req| {
                    req.method == "PATCH"
                        && req.path == job_check_path
                        && req.body["status"] == "completed"
                })
                .count();
            let agg_completed = recorded
                .iter()
                .filter(|req| {
                    req.method == "PATCH"
                        && req.path == agg_check_path
                        && req.body["status"] == "completed"
                })
                .count();
            if job_completed >= 2 && agg_completed >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("second failure completed both check runs");

    let agg_rerun_body = serde_json::to_vec(&serde_json::json!({
        "action": "rerequested",
        "check_run": { "id": agg_check_id, "head_sha": head_sha },
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
        },
        "sender": { "login": "lorenzolfm" },
    }))
    .unwrap();
    let (agg_status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-check-run-rerequested-agg"),
            ("x-github-event", "check_run"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &agg_rerun_body)),
        ],
        agg_rerun_body,
    )
    .await;
    assert_eq!(agg_status, http::StatusCode::ACCEPTED);

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            let job_queued_count = recorded
                .iter()
                .filter(|req| {
                    req.method == "PATCH"
                        && req.path == job_check_path
                        && req.body["status"] == "queued"
                })
                .count();
            let agg_statuses: Vec<&str> = recorded
                .iter()
                .filter(|req| req.method == "PATCH" && req.path == agg_check_path)
                .filter_map(|req| req.body["status"].as_str())
                .collect();
            if job_queued_count >= 2 && agg_statuses.last() == Some(&"in_progress") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("aggregate check run rerun patched job to queued and aggregate to in_progress");
}

#[tokio::test]
async fn completed_job_check_run_batches_annotations_in_50s_and_omits_when_empty() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;

    let head_sha = "d".repeat(40);
    let accepted = push_commit(&harness, "main", &head_sha).await;
    let run_id = accepted_run_id(&accepted);
    let job_id = accepted["job_id"].as_i64().unwrap();
    let job_check_id = wait_for_job_check_run_id(&mut control, run_id).await;
    let job_check_path = format!("/repos/lorenzolfm/garimpo/check-runs/{job_check_id}");

    let lease = wait_for_lease(&mut worker, &bearer).await.unwrap();
    start_push_job(&mut worker, &bearer, job_id, lease.lease_id).await;

    let annotations: Vec<serde_json::Value> = (1..=65_u32)
        .map(|line| {
            serde_json::json!({
                "path": "src/lib.rs",
                "start_line": line,
                "end_line": line,
                "annotation_level": "failure",
                "message": format!("diagnostic {line}"),
            })
        })
        .collect();
    let summary_json = serde_json::json!({ "annotations": annotations }).to_string();

    let completed = worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: lease.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                    crate::proto::JobFailedInput { exit_code: Some(1), summary_markdown: None },
                )),
                stats: None,
                summary_json: Some(summary_json),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(completed.run.unwrap().state, i32::from(crate::proto::RunState::Failed));

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            let completed_patches: Vec<&RecordedRequest> = recorded
                .iter()
                .filter(|req| {
                    req.method == "PATCH"
                        && req.path == job_check_path
                        && req.body["status"] == "completed"
                })
                .collect();
            if completed_patches.len() >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("completed check run dispatched both annotation batches");

    let recorded = harness.mock_state.recorded().await;
    let completed_patches: Vec<&RecordedRequest> = recorded
        .iter()
        .filter(|req| {
            req.method == "PATCH" && req.path == job_check_path && req.body["status"] == "completed"
        })
        .collect();
    assert_eq!(completed_patches.len(), 2);
    assert_eq!(completed_patches[0].body["output"]["annotations"].as_array().unwrap().len(), 50);
    assert_eq!(completed_patches[1].body["output"]["annotations"].as_array().unwrap().len(), 15);

    for req in recorded.iter().filter(|req| {
        (req.method == "POST" || req.method == "PATCH")
            && req.path.contains("/check-runs")
            && (req.path != job_check_path || req.body["status"] != "completed")
    }) {
        assert!(
            req.body["output"].get("annotations").is_none(),
            "non-completed or aggregate check run must omit annotations: {:?}",
            req.body
        );
    }

    let head_sha_empty = "e".repeat(40);
    let accepted_empty = push_commit(&harness, "main", &head_sha_empty).await;
    let run_id_empty = accepted_run_id(&accepted_empty);
    let job_id_empty = accepted_empty["job_id"].as_i64().unwrap();
    let job_check_id_empty = wait_for_job_check_run_id(&mut control, run_id_empty).await;
    let job_check_path_empty = format!("/repos/lorenzolfm/garimpo/check-runs/{job_check_id_empty}");

    let lease_empty = wait_for_lease(&mut worker, &bearer).await.unwrap();
    start_push_job(&mut worker, &bearer, job_id_empty, lease_empty.lease_id).await;
    worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: job_id_empty,
                lease_id: lease_empty.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: None,
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap();

    wait_for_check_event(&harness.mock_state, "PATCH", "completed", &job_check_path_empty).await;
    let recorded_empty = harness.mock_state.recorded().await;
    let empty_completed: Vec<&RecordedRequest> = recorded_empty
        .iter()
        .filter(|req| {
            req.method == "PATCH"
                && req.path == job_check_path_empty
                && req.body["status"] == "completed"
        })
        .collect();
    assert_eq!(empty_completed.len(), 1);
    assert!(empty_completed[0].body["output"].get("annotations").is_none());
}

#[tokio::test]
async fn completed_job_check_run_is_reported_without_annotations_github_rejects() {
    let harness = WalkingHarness::start(false).await;
    harness.mock_state.reject_annotations.store(true, std::sync::atomic::Ordering::SeqCst);
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;

    let accepted = push_commit(&harness, "main", &"f".repeat(40)).await;
    let job_id = accepted["job_id"].as_i64().unwrap();
    let job_check_id = wait_for_job_check_run_id(&mut control, accepted_run_id(&accepted)).await;
    let job_check_path = format!("/repos/lorenzolfm/garimpo/check-runs/{job_check_id}");
    let lease = wait_for_lease(&mut worker, &bearer).await.unwrap();
    start_push_job(&mut worker, &bearer, job_id, lease.lease_id).await;

    let summary_json = serde_json::json!({
        "annotations": [{
            "path": "src/lib.rs",
            "start_line": 1,
            "end_line": 1,
            "annotation_level": "failure",
            "message": "rejected",
        }],
    })
    .to_string();
    worker
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: lease.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                    crate::proto::JobFailedInput { exit_code: Some(1), summary_markdown: None },
                )),
                stats: None,
                summary_json: Some(summary_json),
            },
            &bearer,
        ))
        .await
        .unwrap();

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let delivered = harness.mock_state.recorded().await.iter().any(|req| {
                req.method == "PATCH"
                    && req.path == job_check_path
                    && req.body["status"] == "completed"
                    && req.body["conclusion"] == "failure"
                    && req.body["output"].get("annotations").is_none()
            });
            if delivered {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the completed check run was reported without annotations");
}

const HELD_BOT: &str = "example-bot[bot]";
const HELD_PERSON: &str = "lorenzolfm";

async fn declare_held_project(harness: &WalkingHarness, mode: &str, hold: bool) {
    let projects = format!(
        r#"
[defaults]
trusted_authors = ["{HELD_BOT}", "{HELD_PERSON}"]

[[projects]]
repo = "lorenzolfm/garimpo"
github_repo_id = {REPO_ID}
installation_id = {INSTALLATION_ID}
default_labels = ["ci-server"]
mode = "{mode}"
hold_bot_pull_requests = {hold}
"#
    );
    let outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&harness.public_db.pool(), &projects),
    )
    .await
    .unwrap();
    assert!(matches!(outcome, features::ci_projects::ReconcileProjectsOutcome::Reconciled(_)));
}

async fn push_to_pull_request(
    harness: &WalkingHarness,
    number: u64,
    sender: &str,
    head_sha: &str,
) -> serde_json::Value {
    let head_repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": HELD_PERSON } });
    let base = "b".repeat(40);
    let body = pr_payload(REPO_ID, &head_repo, sender, HELD_BOT, number, head_sha, &base);
    let mut payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let kind = if sender == HELD_BOT { "Bot" } else { "User" };
    payload["action"] = serde_json::json!("synchronize");
    payload["sender"] = serde_json::json!({ "login": sender, "type": kind });
    deliver_webhook(harness, "pull_request", serde_json::to_vec(&payload).unwrap()).await
}

#[tokio::test]
async fn a_run_says_when_its_projects_setting_raised_it() {
    let senders = format!("{HELD_BOT},{HELD_PERSON}").parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let pool = harness.public_db.pool();
    let router = mcp_router(&harness).await;
    let reader = crate::serve::mcp_tests::mint_writer(&pool, "person").await;
    let normal = (crate::proto::RunPriority::Normal, crate::proto::RunPriorityReason::HumanSender);
    let raised = (crate::proto::RunPriority::High, crate::proto::RunPriorityReason::ProjectSetting);

    for (number, key, expected, expected_mcp) in [
        (30, "", normal, ("normal", "human_sender")),
        (31, r#"pull_request_priority = "high""#, raised, ("high", "project_setting")),
        (32, r#"pull_request_priority = "normal""#, normal, ("normal", "human_sender")),
    ] {
        let projects = format!(
            r#"
[defaults]
trusted_authors = ["{HELD_BOT}", "{HELD_PERSON}"]

[[projects]]
repo = "lorenzolfm/garimpo"
github_repo_id = {REPO_ID}
installation_id = {INSTALLATION_ID}
default_labels = ["ci-server"]
{key}
"#
        );
        let outcome = database::within(
            database::Budget::of(1),
            features::ci_projects::reconcile_projects_toml(&pool, &projects),
        )
        .await
        .unwrap();
        assert!(matches!(outcome, features::ci_projects::ReconcileProjectsOutcome::Reconciled(_)));

        let head_sha = format!("{number:040x}");
        let pushed = push_to_pull_request(&harness, number, HELD_PERSON, &head_sha).await;
        let run_id = accepted_run_id(&pushed);
        let run = assert_run_queued(&mut control, run_id).await;
        assert_eq!((run.priority(), run.priority_reason()), expected, "{key}");
        let response = crate::serve::mcp_tests::call_tool(
            &router,
            &reader,
            "get_run",
            serde_json::json!({ "run_id": run_id.to_string() }),
        )
        .await;
        let run = &crate::serve::mcp_tests::tool_json(&response)["run"];
        assert_eq!(run["priority"], expected_mcp.0, "{run}");
        assert_eq!(run["priority_reason"], expected_mcp.1, "{run}");
    }
}

fn run_comment(
    number: u64,
    sender: &str,
    kind: &str,
    body: &str,
    seconds: i64,
) -> serde_json::Value {
    let created_at = time::OffsetDateTime::from_unix_timestamp(seconds)
        .unwrap()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    serde_json::json!({
        "action": "created",
        "issue": { "number": number, "state": "open", "pull_request": {} },
        "comment": {
            "body": body,
            "created_at": created_at,
            "author_association": "OWNER",
            "user": { "login": sender, "type": kind }
        },
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "sender": { "login": sender, "type": kind }
    })
}

async fn deliver_comment(
    harness: &WalkingHarness,
    comment: &serde_json::Value,
) -> serde_json::Value {
    deliver_webhook(harness, "issue_comment", serde_json::to_vec(comment).unwrap()).await
}

async fn vouched_by_person(harness: &WalkingHarness, run_id: i64) -> bool {
    let (client, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .query_one("SELECT vouched_by_person IS NOT NULL FROM runs WHERE id = $1", &[&run_id])
        .await
        .unwrap()
        .get(0)
}

async fn read_run(control: &mut ControlClient, run_id: i64) -> crate::proto::Run {
    let request = crate::proto::GetRunRequest { run_id };
    control.get_run(request).await.unwrap().into_inner().run.unwrap()
}

async fn assert_run_held(control: &mut ControlClient, run_id: i64) {
    let run = read_run(control, run_id).await;
    assert_eq!(run.state(), crate::proto::RunState::Held, "run {run_id}");
    assert_eq!(run.started_at, None);
    assert_eq!(run.activity.unwrap().released_at, None);
}

async fn checks_of_run(harness: &WalkingHarness, run_id: i64) -> Vec<RecordedRequest> {
    let details_url = format!("{DETAILS_BASE}/runs/{run_id}");
    let mut requests = harness.mock_state.recorded().await;
    requests.retain(|request| {
        request.body["details_url"].as_str().is_some_and(|url| url.starts_with(&details_url))
    });
    requests
}

async fn wait_for_held_check(harness: &WalkingHarness, run_id: i64) {
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let checks = checks_of_run(harness, run_id).await;
            let held = checks.iter().find(|request| {
                request.body["output"]["title"] == "garimpo / all: held, waits for a person"
            });
            if let Some(request) = held {
                assert_eq!(request.body["status"], "queued");
                assert_eq!(request.body["conclusion"], serde_json::Value::Null);
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("run {run_id} never reported its held check"));
}

#[tokio::test]
async fn a_bot_push_is_held_until_a_person_comments_and_a_newer_push_supersedes_it() {
    let senders = format!("{HELD_BOT},{HELD_PERSON}").parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    declare_held_project(&harness, "gate", true).await;
    let push = async |sender: &str, digit: &str| {
        let response = push_to_pull_request(&harness, 10, sender, &digit.repeat(40)).await;
        accepted_run_id(&response)
    };

    let first = push(HELD_BOT, "1").await;
    assert_run_held(&mut control, first).await;
    wait_for_held_check(&harness, first).await;
    let names: Vec<_> = checks_of_run(&harness, first).await;
    assert!(names.iter().all(|request| request.body["name"] == "garimpo / all"), "{names:?}");

    let second = push(HELD_BOT, "2").await;
    assert_run_superseded(&mut control, first).await;
    assert_eq!(read_run(&mut control, first).await.started_at, None);
    assert_run_held(&mut control, second).await;
    wait_for_held_check(&harness, second).await;

    let created = read_run(&mut control, second).await.created_at.unwrap().seconds;
    let after = created + 1;
    let command = "/garimpo run";
    let mut reader = run_comment(10, HELD_PERSON, "User", command, after);
    reader["comment"]["author_association"] = serde_json::json!("CONTRIBUTOR");
    let mut edited = run_comment(10, HELD_PERSON, "User", command, after);
    edited["action"] = serde_json::json!("edited");
    for refused in [
        run_comment(10, HELD_PERSON, "User", command, created - 1),
        run_comment(10, HELD_BOT, "Bot", command, after),
        run_comment(10, "outsider", "User", command, after),
        run_comment(10, HELD_PERSON, "User", "please /garimpo run", after),
        run_comment(11, HELD_PERSON, "User", command, after),
        reader,
        edited,
    ] {
        assert_ignored(&deliver_comment(&harness, &refused).await);
        assert_run_held(&mut control, second).await;
    }

    let comment = run_comment(10, HELD_PERSON, "User", command, after);
    assert_eq!(accepted_run_id(&deliver_comment(&harness, &comment).await), second);
    let released = assert_run_queued(&mut control, second).await;
    assert_eq!(released.priority(), crate::proto::RunPriority::Normal);
    assert!(released.activity.unwrap().released_at.is_some());
    assert!(vouched_by_person(&harness, second).await);
    assert_ignored(&deliver_comment(&harness, &comment).await);

    let third = push(HELD_BOT, "3").await;
    assert_run_held(&mut control, third).await;
    assert_run_superseded(&mut control, second).await;
    let person = push(HELD_PERSON, "4").await;
    assert_run_superseded(&mut control, third).await;
    let person_run = assert_run_queued(&mut control, person).await;
    assert_eq!(person_run.priority(), crate::proto::RunPriority::Normal);

    for run_id in [first, second, third] {
        for request in checks_of_run(&harness, run_id).await {
            assert_ne!(request.body["conclusion"], "success", "{request:?}");
            assert_ne!(request.body["conclusion"], "neutral", "{request:?}");
        }
    }
}

#[tokio::test]
async fn a_run_comment_whose_transaction_conflicts_then_deadlocks_still_starts_the_run() {
    let senders = format!("{HELD_BOT},{HELD_PERSON}").parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    declare_held_project(&harness, "gate", true).await;
    let pushed = push_to_pull_request(&harness, 10, HELD_BOT, &"1".repeat(40)).await;
    let run_id = accepted_run_id(&pushed);
    assert_run_held(&mut control, run_id).await;
    let (client, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(
            "CREATE SEQUENCE deliveries_tried;
             CREATE FUNCTION fail_twice() RETURNS trigger LANGUAGE plpgsql AS $body$
             BEGIN
               CASE nextval('deliveries_tried')
                 WHEN 1 THEN
                   RAISE EXCEPTION 'conflicted on purpose' USING ERRCODE = '40001';
                 WHEN 2 THEN
                   RAISE EXCEPTION 'deadlock detected' USING ERRCODE = '40P01';
                 ELSE
                   RETURN NEW;
               END CASE;
             END $body$;
             CREATE TRIGGER fail_twice BEFORE INSERT ON github_webhook_deliveries
               FOR EACH ROW EXECUTE FUNCTION fail_twice();",
        )
        .await
        .unwrap();

    let created = read_run(&mut control, run_id).await.created_at.unwrap().seconds;
    let comment = run_comment(10, HELD_PERSON, "User", "/garimpo run", created + 1);
    assert_eq!(accepted_run_id(&deliver_comment(&harness, &comment).await), run_id);

    let tried = client.query_one("SELECT last_value FROM deliveries_tried", &[]).await.unwrap();
    let tried: i64 = tried.get(0);
    assert!(tried >= 3, "{tried}");
    let released = assert_run_queued(&mut control, run_id).await;
    assert!(released.activity.unwrap().released_at.is_some());
}

#[tokio::test]
async fn turning_the_setting_on_holds_pending_bot_runs_and_trigger_run_starts_them() {
    let senders = format!("{HELD_BOT},{HELD_PERSON}").parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    declare_held_project(&harness, "gate", false).await;
    let shas = ["1", "2", "3"].map(|digit| digit.repeat(40));
    let mut runs = Vec::new();
    for (number, sender, sha) in
        [(20, HELD_BOT, &shas[0]), (21, HELD_BOT, &shas[1]), (22, HELD_PERSON, &shas[2])]
    {
        let response = push_to_pull_request(&harness, number, sender, sha).await;
        runs.push(accepted_run_id(&response));
    }
    for run_id in &runs {
        assert_run_queued(&mut control, *run_id).await;
    }

    declare_held_project(&harness, "gate", true).await;
    for run_id in &runs[..2] {
        assert_run_held(&mut control, *run_id).await;
        wait_for_held_check(&harness, *run_id).await;
    }
    assert_run_queued(&mut control, runs[2]).await;
    declare_held_project(&harness, "gate", true).await;
    assert_run_held(&mut control, runs[0]).await;

    let router = mcp_router(&harness).await;
    let writer = crate::serve::mcp_tests::mint_writer(&harness.public_db.pool(), "person").await;
    let response = crate::serve::mcp_tests::call_tool(
        &router,
        &writer,
        "trigger_run",
        serde_json::json!({ "project": "garimpo", "ref": shas[0] }),
    )
    .await;
    assert_eq!(response["result"]["isError"], false, "{response}");
    let released = assert_run_queued(&mut control, runs[0]).await;
    assert_eq!(released.priority(), crate::proto::RunPriority::Normal);
    assert!(vouched_by_person(&harness, runs[0]).await);
    for run_id in &runs {
        let response = crate::serve::mcp_tests::call_tool(
            &router,
            &writer,
            "get_run",
            serde_json::json!({ "run_id": run_id.to_string() }),
        )
        .await;
        let run = &crate::serve::mcp_tests::tool_json(&response)["run"];
        let expected = if *run_id == runs[0] {
            ("pending", "normal", "started_by_person")
        } else if *run_id == runs[1] {
            ("held", "low", "bot_sender")
        } else {
            ("pending", "normal", "human_sender")
        };
        assert_eq!(run["state"], expected.0, "{run}");
        assert_eq!(run["priority"], expected.1, "{run}");
        assert_eq!(run["priority_reason"], expected.2, "{run}");
    }

    let project_id = released.project_id;
    let request = crate::proto::TriggerRunRequest {
        project_id,
        trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
            crate::proto::ManualTriggerInput {
                base_sha: None,
                inputs: std::collections::HashMap::new(),
            },
        )),
        ref_name: "refs/heads/topic".to_owned(),
        head_sha: shas[1].clone(),
        actor: HELD_PERSON.to_owned(),
        jobs: vec![crate::proto::NewJobInput {
            name: "nix-eval".to_owned(),
            kind: Some(crate::proto::JobKindInput {
                kind: Some(crate::proto::job_kind_input::Kind::NixEval(())),
            }),
            depends_on: Vec::new(),
            required_arch: Some(crate::proto::WorkerArchInput {
                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
            }),
            required_labels: vec!["ci-server".to_owned()],
            spec_json: "{}".to_owned(),
            max_attempts: Some(1),
            reuse_key: None,
        }],
    };
    let started = control.trigger_run(request).await.unwrap().into_inner().run.unwrap();
    assert_eq!(started.id, runs[1]);
    let released = assert_run_queued(&mut control, runs[1]).await;
    assert_eq!(released.priority(), crate::proto::RunPriority::Normal);
    assert!(vouched_by_person(&harness, runs[1]).await);
    assert_eq!(harness.count_runs(&mut control, project_id).await, runs.len());

    declare_held_project(&harness, "gate", true).await;
    for run_id in &runs {
        assert_run_queued(&mut control, *run_id).await;
    }
}

#[tokio::test]
async fn a_person_who_reopens_a_bots_pull_request_starts_its_held_run_without_vouching() {
    let senders = format!("{HELD_BOT},{HELD_PERSON}").parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    declare_held_project(&harness, "gate", true).await;
    let head_sha = "1".repeat(40);
    let pushed = push_to_pull_request(&harness, 10, HELD_BOT, &head_sha).await;
    let run_id = accepted_run_id(&pushed);
    assert_run_held(&mut control, run_id).await;

    let head_repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": HELD_PERSON } });
    let base = "b".repeat(40);
    let body = pr_payload(REPO_ID, &head_repo, HELD_PERSON, HELD_BOT, 10, &head_sha, &base);
    let mut reopened: serde_json::Value = serde_json::from_slice(&body).unwrap();
    reopened["action"] = serde_json::json!("reopened");
    reopened["sender"] = serde_json::json!({ "login": HELD_PERSON, "type": "User" });
    let response =
        deliver_webhook(&harness, "pull_request", serde_json::to_vec(&reopened).unwrap()).await;
    assert_deduplicated(&response, run_id);

    assert_run_queued(&mut control, run_id).await;
    assert!(!vouched_by_person(&harness, run_id).await);
}

#[tokio::test]
async fn a_held_run_of_a_shadow_project_reports_no_conclusion() {
    let senders = format!("{HELD_BOT},{HELD_PERSON}").parse().unwrap();
    let harness = WalkingHarness::start_with_senders(false, senders).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    declare_held_project(&harness, "shadow", true).await;
    let response = push_to_pull_request(&harness, 30, HELD_BOT, &"1".repeat(40)).await;
    let run_id = accepted_run_id(&response);
    assert_run_held(&mut control, run_id).await;
    wait_for_held_check(&harness, run_id).await;
    for request in checks_of_run(&harness, run_id).await {
        assert_eq!(request.body["conclusion"], serde_json::Value::Null, "{request:?}");
    }
}

#[tokio::test]
async fn push_webhook_with_skip_ci_directive_is_ignored_and_logged() {
    let harness = WalkingHarness::start(false).await;
    let mut control = ControlClient::new(harness.signed_in().await);
    let project_id = harness.register_garimpo_project(&mut control).await;

    let body = serde_json::to_vec(&serde_json::json!({
        "ref": "refs/heads/main",
        "after": "a".repeat(40),
        "deleted": false,
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git",
        },
        "sender": {
            "login": "lorenzolfm",
            "type": "User",
        },
        "head_commit": {
            "message": "docs: update readme [skip ci]",
        },
    }))
    .unwrap();
    let delivery_id = "del-push-skip-ci";
    let signature = sign_webhook(WEBHOOK_SECRET, &body);
    let (status, resp) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", delivery_id),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &signature),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::OK);
    let resp_json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(resp_json["status"], "ignored");
    assert_eq!(resp_json["delivery_id"], delivery_id);
    assert_eq!(resp_json["reason"], "commit message skip-ci directive");
    assert_eq!(harness.count_runs(&mut control, project_id).await, 0);

    let (client, connection) =
        tokio_postgres::connect(harness.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let recorded = client
        .query_one(
            "SELECT status::text, http_status, project_id, reason, run_id \
             FROM github_webhook_deliveries \
             WHERE delivery_id = $1",
            &[&delivery_id],
        )
        .await
        .unwrap();
    assert_eq!(recorded.get::<_, String>(0), "ignored");
    assert_eq!(recorded.get::<_, i16>(1), 200);
    assert_eq!(recorded.get::<_, Option<i64>>(2), Some(project_id));
    assert_eq!(
        recorded.get::<_, Option<String>>(3).as_deref(),
        Some("commit message skip-ci directive"),
    );
    assert_eq!(recorded.get::<_, Option<i64>>(4), None);
}

#[tokio::test]
async fn check_run_retry_after_timeout_reconciles_existing_check_run_by_external_id() {
    let harness = WalkingHarness::start(false).await;
    harness
        .mock_state
        .timeout_first_check_run_create_after_creating
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let mut control = ControlClient::new(harness.signed_in().await);
    harness.register_garimpo_project(&mut control).await;

    let head_sha = "c".repeat(40);
    let body = push_payload(REPO_ID, "lorenzolfm", "main", &head_sha);
    let signature = sign_webhook(WEBHOOK_SECRET, &body);
    let (status, _) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-reconcile-timeout"),
            ("x-github-event", "push"),
            ("x-hub-signature-256", &signature),
        ],
        body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            if recorded
                .iter()
                .any(|req| req.method == "PATCH" && req.path.ends_with("/check-runs/9000"))
            {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();

    let recorded = harness.mock_state.recorded().await;
    let eval_posts: Vec<_> = recorded
        .iter()
        .filter(|req| {
            req.method == "POST"
                && req.path.ends_with("/check-runs")
                && req.body["name"] == "garimpo / nix-eval"
        })
        .collect();
    let list_path = format!("/repos/lorenzolfm/garimpo/commits/{head_sha}/check-runs");
    let lists: Vec<_> =
        recorded.iter().filter(|req| req.method == "GET" && req.path == list_path).collect();
    let patches: Vec<_> = recorded
        .iter()
        .filter(|req| req.method == "PATCH" && req.path.ends_with("/check-runs/9000"))
        .collect();
    assert_eq!(eval_posts.len(), 1, "expected only one POST for nix-eval: {eval_posts:?}");
    assert!(!lists.is_empty(), "expected GET commits/{{sha}}/check-runs on retry");
    assert_eq!(patches.len(), 1, "expected PATCH on recovered check run 9000: {patches:?}");
    let created_eval_count = harness
        .mock_state
        .created_check_runs
        .lock()
        .await
        .iter()
        .filter(|run| run.name == "garimpo / nix-eval")
        .count();
    assert_eq!(created_eval_count, 1);
}

#[tokio::test]
async fn in_progress_reconciles_existing_check_run_after_queued_timeout_and_skip() {
    let harness = WalkingHarness::start(false).await;
    harness
        .mock_state
        .timeout_first_check_run_create_after_creating
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (_control, mut worker, bearer) = setup_push_worker(&harness).await;

    let head_sha = "d".repeat(40);
    let accepted = push_commit(&harness, "main", &head_sha).await;
    let job_id = accepted["job_id"].as_i64().unwrap();

    tokio::time::timeout(WAIT_MAX, async {
        loop {
            if !harness.mock_state.created_check_runs.lock().await.is_empty() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();

    let leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
    start_push_job(&mut worker, &bearer, job_id, leased.lease_id).await;

    tokio::time::timeout(WAIT_MAX * 2, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            if recorded.iter().any(|req| {
                req.method == "PATCH"
                    && req.path.ends_with("/check-runs/9000")
                    && req.body["status"] == "in_progress"
            }) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();

    let created_eval_count = harness
        .mock_state
        .created_check_runs
        .lock()
        .await
        .iter()
        .filter(|run| run.name == "garimpo / nix-eval")
        .count();
    assert_eq!(created_eval_count, 1);
}

#[tokio::test]
async fn public_project_check_runs_link_to_github_and_omit_private_console_urls() {
    let harness = WalkingHarness::start(false).await;
    let (mut control, mut worker, bearer) = setup_push_worker(&harness).await;
    control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "garimpo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "garimpo".to_owned(),
            github_repo_id: REPO_ID,
            installation_id: INSTALLATION_ID,
            visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
            trust_policy: Some(
                crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                    crate::proto::TrustedAuthorsPolicyInput {
                        trusted_authors: vec!["lorenzolfm".to_owned()],
                        allow_forks: false,
                    },
                ),
            ),
            default_labels: vec!["ci-server".to_owned()],
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            create_only: false,
            mode: None,
            default_branch: None,
        })
        .await
        .unwrap();

    let push_sha = "1".repeat(40);
    let push_accepted = push_commit(&harness, "main", &push_sha).await;
    let push_job_id = push_accepted["job_id"].as_i64().unwrap();
    let push_leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
    assert_eq!(push_leased.job.as_ref().unwrap().id, push_job_id);
    start_push_job(&mut worker, &bearer, push_job_id, push_leased.lease_id).await;
    succeed_push_job(&mut worker, &bearer, push_job_id, push_leased.lease_id, None).await;

    let expected_commit_url = format!("https://github.com/lorenzolfm/garimpo/commit/{push_sha}");
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            let completed_count = recorded
                .iter()
                .filter(|req| {
                    req.path.contains("/check-runs")
                        && req.body["status"] == "completed"
                        && req.body["details_url"] == expected_commit_url
                })
                .count();
            if completed_count >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("public push check runs completed with GitHub commit URL");

    let push_requests: Vec<RecordedRequest> = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|req| {
            req.path.contains("/check-runs") && matches!(req.method.as_str(), "POST" | "PATCH")
        })
        .collect();
    assert!(!push_requests.is_empty());
    for req in &push_requests {
        let serialized = serde_json::to_string(&req.body).unwrap();
        assert!(!serialized.contains(DETAILS_BASE), "private console URL leaked: {serialized}");
        assert_eq!(req.body["details_url"], expected_commit_url, "{serialized}");
    }

    let pr_sha = "2".repeat(40);
    let base_sha = "3".repeat(40);
    let repo = serde_json::json!({ "id": REPO_ID, "owner": { "login": "lorenzolfm" } });
    let pr_body = pr_payload(REPO_ID, &repo, "lorenzolfm", "lorenzolfm", 77, &pr_sha, &base_sha);
    let (status, pr_bytes) = send_http(
        harness.webhook_addr,
        http::Method::POST,
        "/webhooks/github",
        &[
            ("x-github-delivery", "del-public-pr-77"),
            ("x-github-event", "pull_request"),
            ("x-hub-signature-256", &sign_webhook(WEBHOOK_SECRET, &pr_body)),
        ],
        pr_body,
    )
    .await;
    assert_eq!(status, http::StatusCode::ACCEPTED);
    let pr_accepted: serde_json::Value = serde_json::from_slice(&pr_bytes).unwrap();
    let pr_job_id = pr_accepted["job_id"].as_i64().unwrap();
    let pr_leased = wait_for_lease(&mut worker, &bearer).await.unwrap();
    assert_eq!(pr_leased.job.as_ref().unwrap().id, pr_job_id);
    start_push_job(&mut worker, &bearer, pr_job_id, pr_leased.lease_id).await;
    succeed_push_job(&mut worker, &bearer, pr_job_id, pr_leased.lease_id, None).await;

    let expected_pr_url = "https://github.com/lorenzolfm/garimpo/pull/77";
    tokio::time::timeout(WAIT_MAX, async {
        loop {
            let recorded = harness.mock_state.recorded().await;
            let completed_count = recorded
                .iter()
                .filter(|req| {
                    req.path.contains("/check-runs")
                        && req.body["status"] == "completed"
                        && req.body["details_url"] == expected_pr_url
                })
                .count();
            if completed_count >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("public pull request check runs completed with GitHub PR URL");

    let all_requests: Vec<RecordedRequest> = harness
        .mock_state
        .recorded()
        .await
        .into_iter()
        .filter(|req| {
            req.path.contains("/check-runs") && matches!(req.method.as_str(), "POST" | "PATCH")
        })
        .collect();
    let pr_requests = &all_requests[push_requests.len()..];
    assert!(pr_requests.len() >= 2, "expected job and aggregate PR check runs: {pr_requests:?}");
    for req in pr_requests {
        let serialized = serde_json::to_string(&req.body).unwrap();
        assert_eq!(req.body["details_url"], expected_pr_url, "{serialized}");
    }
    for req in &all_requests {
        let serialized = serde_json::to_string(&req.body).unwrap();
        assert!(!serialized.contains(DETAILS_BASE), "private console URL leaked: {serialized}");
    }
}
