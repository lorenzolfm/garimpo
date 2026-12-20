use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

pub(super) const BADGE_CACHE_CONTROL: &str = "no-store, no-cache, max-age=0, must-revalidate";
const WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(10);

#[tokio::test]
async fn answers_a_real_client_over_loopback() {
    let served = crate::testing::Served::start().await.unwrap();

    let mut client = crate::proto::garimpo_service_client::GarimpoServiceClient::connect(
        served.grpc_url.clone(),
    )
    .await
    .unwrap();
    let response = client.ping(crate::proto::PingRequest {}).await.unwrap().into_inner();

    assert_eq!(response.message, "pong");
}

#[tokio::test]
async fn answers_healthz_with_no_content() {
    let served = crate::testing::Served::start().await.unwrap();

    let request = axum::http::Request::get("/healthz").body(axum::body::Body::empty()).unwrap();
    let response = served.rest(request).await;

    assert_eq!(response.status(), axum::http::StatusCode::NO_CONTENT);
    assert!(axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_path_or_a_method_that_no_route_takes_is_a_refusal() {
    let served = crate::testing::Served::start().await.unwrap();
    let no_route = (axum::http::StatusCode::NOT_FOUND, "no route has that path");
    let no_method =
        (axum::http::StatusCode::METHOD_NOT_ALLOWED, "the route doesn't take that method");
    let cases = [
        (axum::http::Method::GET, "/nope".to_owned(), no_route, None),
        (axum::http::Method::POST, "/webhooks/grafana".to_owned(), no_route, None),
        (axum::http::Method::POST, "/healthz/".to_owned(), no_route, None),
        (axum::http::Method::POST, "/healthz".to_owned(), no_method, Some(vec!["GET", "HEAD"])),
        (axum::http::Method::POST, "/readyz".to_owned(), no_method, Some(vec!["GET", "HEAD"])),
    ];

    for (method, uri, (status, message), allowed) in cases {
        let request = axum::http::Request::builder()
            .method(&method)
            .uri(&uri)
            .body(axum::body::Body::empty());
        let response = served.rest(request.unwrap()).await;

        assert_eq!(response.status(), status, "{method} {uri}");
        let allow = response.headers().get(axum::http::header::ALLOW).map(|allow| {
            let mut allowed: Vec<_> =
                allow.to_str().unwrap().split(',').map(str::to_owned).collect();
            allowed.sort_unstable();
            allowed
        });
        let allowed = allowed.map(|allowed| allowed.into_iter().map(str::to_owned).collect());
        assert_eq!(allow, allowed, "{method} {uri}");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body, serde_json::json!({ "message": message }), "{method} {uri}");
    }
}

#[tokio::test]
async fn a_connection_waits_on_its_client_and_not_on_the_service() {
    const CLIENT_WAIT: std::time::Duration = std::time::Duration::from_millis(500);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let slow = async || {
        tokio::time::sleep(CLIENT_WAIT * 3).await;
        axum::http::StatusCode::NO_CONTENT
    };
    let router = handlers::rest::served::<_, crate::serve::limit::Serving>(
        handlers::rest::budgeted::BudgetedRouter::new(
            database::Budget::of(0),
            axum::Router::new().route("/slow", axum::routing::any(slow)),
        ),
    );
    let listener = crate::serve::limit::Limited::new(listener, 2, CLIENT_WAIT);
    tokio::spawn(crate::serve::serve_on(listener, router, std::future::pending()));

    let started = tokio::time::Instant::now();
    let mut slow = tokio::net::TcpStream::connect(address).await.unwrap();
    slow.write_all(b"GET /slow HTTP/1.1\r\nHost: garimpo\r\n\r\n").await.unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(WAIT_MAX, slow.read_to_end(&mut response)).await.unwrap().unwrap();
    let response = String::from_utf8(response).unwrap();
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    assert!(response.ends_with("\r\n\r\n"), "{response}");
    assert!(started.elapsed() >= CLIENT_WAIT * 4, "{:?}", started.elapsed());

    let mut stalled = tokio::net::TcpStream::connect(address).await.unwrap();
    let head = b"POST /slow HTTP/1.1\r\nHost: garimpo\r\nContent-Length: 1\r\n\r\n";
    stalled.write_all(head).await.unwrap();
    let mut response = Vec::new();
    drop(tokio::time::timeout(WAIT_MAX, stalled.read_to_end(&mut response)).await.unwrap());
    assert_eq!(String::from_utf8_lossy(&response), "");
}

pub(super) async fn upsert_badge_project(
    admin_url: &str,
    token: &str,
    slug: &str,
    repo_id: i64,
    private: bool,
    default_branch: &str,
) -> crate::proto::DomainProject {
    let mut projects =
        crate::proto::projects_service_client::ProjectsServiceClient::connect(admin_url.to_owned())
            .await
            .unwrap();
    let visibility = if private {
        crate::proto::project_visibility_choice::Visibility::Private(())
    } else {
        crate::proto::project_visibility_choice::Visibility::Public(())
    };
    let mut request = tonic::Request::new(crate::proto::UpsertDomainProjectRequest {
        slug: slug.to_owned(),
        github_owner: "lorenzolfm".to_owned(),
        github_repo: slug.to_owned(),
        github_repo_id: repo_id,
        installation_id: 42,
        default_branch: default_branch.to_owned(),
        visibility: Some(crate::proto::ProjectVisibilityChoice { visibility: Some(visibility) }),
        trust_policy: Some(crate::proto::TrustPolicyChoice {
            policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
        }),
        default_labels: vec!["homelab".to_owned()],
        config_override_toml: None,
        enabled: true,
    });
    let auth = format!("{}{token}", handlers::grpc::admin::BEARER).parse().unwrap();
    request.metadata_mut().insert("authorization", auth);
    projects.upsert_domain_project(request).await.unwrap().into_inner().project.unwrap()
}

pub(super) async fn insert_run(
    client: &tokio_postgres::Client,
    project_id: i64,
    public_id: &str,
    ref_name: &str,
    state: &str,
) {
    let started_at = matches!(state, "running" | "succeeded" | "failed");
    let finished_at = matches!(state, "succeeded" | "failed" | "cancelled");
    let cancel_reason: Option<&str> = (state == "cancelled").then_some("manual");
    client
        .execute(
            "INSERT INTO runs \
             (public_id, project_id, trigger_event, ref_name, head_sha, actor, state, \
              cancel_reason, version, created_at, started_at, finished_at, updated_at) \
             VALUES ($1::text::uuid, $2, 'push', $3::text::git_ref_name, \
                     $4::text::git_commit, 'alice', $5::text::run_state, \
                     $6::text::run_cancel_reason, 1, now(), \
                     CASE WHEN $7 THEN now() ELSE NULL END, \
                     CASE WHEN $8 THEN now() ELSE NULL END, now())",
            &[
                &public_id,
                &project_id,
                &ref_name,
                &"0123456789abcdef0123456789abcdef01234567",
                &state,
                &cancel_reason,
                &started_at,
                &finished_at,
            ],
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn public_badge_returns_svg_for_default_branch_overrides_and_missing_runs() {
    let served = crate::testing::Served::start().await.unwrap();
    let token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &[features::admin_permissions::Permission::PROJECTS_UPSERT_DOMAIN_PROJECT],
    )
    .await;
    let project = upsert_badge_project(
        &served.admin_url,
        &token,
        "public-demo",
        91_001,
        false,
        "refs/heads/main",
    )
    .await;
    assert_eq!(project.badge_token, None);

    let missing_suffix =
        axum::http::Request::get("/badges/public-demo").body(axum::body::Body::empty()).unwrap();
    assert_eq!(served.rest(missing_suffix).await.status(), axum::http::StatusCode::NOT_FOUND);

    let unknown_slug = axum::http::Request::get("/badges/does-not-exist.svg")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = served.rest(unknown_slug).await;
    assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
    assert_eq!(response.headers()["cache-control"], BADGE_CACHE_CONTROL);

    let no_runs = axum::http::Request::get("/badges/public-demo.svg")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = served.rest(no_runs).await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert_eq!(
        response.headers().get(axum::http::header::CONTENT_TYPE).unwrap(),
        "image/svg+xml; charset=utf-8",
    );
    assert_eq!(response.headers()["cache-control"], BADGE_CACHE_CONTROL);
    assert_eq!(
        response.headers().get(axum::http::header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff",
    );
    let body = String::from_utf8(
        axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec(),
    )
    .unwrap();
    assert!(body.contains("<title>build: unknown</title>"), "{body}");

    let db = served.look().await.unwrap();
    insert_run(
        &db,
        project.id,
        "018f0000-0000-7000-8000-000000000010",
        "refs/heads/refs/heads/main",
        "succeeded",
    )
    .await;
    insert_run(
        &db,
        project.id,
        "018f0000-0000-7000-8000-000000000011",
        "refs/heads/release",
        "failed",
    )
    .await;

    let default_branch = axum::http::Request::get("/badges/public-demo.svg")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = served.rest(default_branch).await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = String::from_utf8(
        axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec(),
    )
    .unwrap();
    assert!(body.contains("<title>build: passing</title>"), "{body}");

    for branch in ["release", "refs/heads/release"] {
        let request = axum::http::Request::get(format!("/badges/public-demo.svg?branch={branch}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let response = served.rest(request).await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 4096).await.unwrap();
        let svg = std::str::from_utf8(&body).unwrap();
        assert!(svg.contains("<title>build: failing</title>"), "{svg}");
    }

    let other_branch = axum::http::Request::get("/badges/public-demo.svg?branch=missing")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = served.rest(other_branch).await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = String::from_utf8(
        axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec(),
    )
    .unwrap();
    assert!(body.contains("<title>build: unknown</title>"), "{body}");
}

#[tokio::test]
async fn private_badge_requires_valid_scoped_token_and_hides_unauthorized_projects() {
    let served = crate::testing::Served::start().await.unwrap();
    let admin_token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &[features::admin_permissions::Permission::PROJECTS_UPSERT_DOMAIN_PROJECT],
    )
    .await;
    let project =
        upsert_badge_project(&served.admin_url, &admin_token, "private-demo", 91_002, true, "main")
            .await;
    let token = project.badge_token.expect("private project exposes scoped badge token");
    let db = served.look().await.unwrap();
    insert_run(
        &db,
        project.id,
        "018f0000-0000-7000-8000-000000000020",
        "refs/heads/main",
        "running",
    )
    .await;

    for uri in [
        "/badges/private-demo.svg",
        "/badges/private-demo.svg?token=",
        "/badges/private-demo.svg?token=not-hex",
        "/badges/private-demo.svg?token=deadbeefdeadbeefdeadbeefdeadbeef",
    ] {
        let request = axum::http::Request::get(uri).body(axum::body::Body::empty()).unwrap();
        let response = served.rest(request).await;
        assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND, "{uri}");
    }

    let authorized = axum::http::Request::get(format!("/badges/private-demo.svg?token={token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = served.rest(authorized).await;
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert_eq!(
        response.headers().get(axum::http::header::CONTENT_TYPE).unwrap(),
        "image/svg+xml; charset=utf-8",
    );
    assert_eq!(response.headers()["cache-control"], BADGE_CACHE_CONTROL);
    assert_eq!(
        response.headers().get(axum::http::header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff",
    );
    let body = String::from_utf8(
        axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec(),
    )
    .unwrap();
    assert!(body.contains("<title>build: running</title>"), "{body}");
}
