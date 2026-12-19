const TOKEN: &str = "glsa_theTokenOfAConnectedGrafana_0a1b2c3d";
const REFUSED_TOKEN: &str = "glsa_aTokenThatGrafanaRefuses_4e5f6a7b";
const ADMIN_EMAIL: &str = "connector@example.com";

const PROJECT: &str = "INSERT INTO projects (public_id, slug, github_owner, github_repo,
     github_repo_id, installation_id, default_branch, visibility, trusted_authors_only,
     trusted_authors, allow_forks, default_labels, enabled, created_at, updated_at)
 VALUES (uuidv7(), 'elo', 'acme', 'elo', 1, 1, 'main', 'private', false, '{}', false, '{}', true,
     now(), now())";

const DATASOURCES: &str = r#"[
    {"uid":"mimir","name":"Mimir","type":"prometheus"},
    {"uid":"loki","name":"Loki","type":"loki"}
]"#;

struct FakeGrafana {
    address: std::net::SocketAddr,
    proxied: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeGrafana {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn answer(target: &str, authorization: Option<&str>) -> (u16, String) {
    if target.starts_with("/moved") {
        return (302, String::new());
    }
    if target == "/api/health" {
        return (200, r#"{"database":"ok"}"#.to_owned());
    }
    if authorization != Some(&format!("Bearer {TOKEN}")) {
        return (401, serde_json::json!({ "message": authorization }).to_string());
    }
    let body = if target == "/api/datasources" {
        DATASOURCES.to_owned()
    } else if target == "/api/access-control/user/permissions" {
        r#"{"datasources:query":["datasources:*"],"dashboards:write":["*"]}"#.to_owned()
    } else if target.contains("/label/service_name/values") {
        r#"{"status":"success","data":["elo","elo-signet","garimpo"]}"#.to_owned()
    } else if target.contains("/label/namespace/values") {
        r#"{"status":"success","data":["default"]}"#.to_owned()
    } else if target.starts_with("/api/datasources/proxy/uid/mimir/api/v1/query?") {
        serde_json::json!({
            "status": "success",
            "data": {
                "resultType": "vector",
                "result": [{ "metric": { "service_name": "elo" }, "value": [1, "0.42"] }]
            }
        })
        .to_string()
    } else {
        return (500, format!("the proxy failed for {authorization:?}"));
    };
    (200, body)
}

impl FakeGrafana {
    async fn start() -> Self {
        let proxied: std::sync::Arc<std::sync::Mutex<Vec<String>>> = std::sync::Arc::default();
        let log = std::sync::Arc::clone(&proxied);
        let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
            let target = request.uri().to_string();
            let authorization =
                request.headers().get("authorization").map(|value| value.to_str().unwrap());
            let (status, body) = answer(&target, authorization);
            if target.contains("/proxy/") {
                log.lock().unwrap().push(target);
            }
            async move {
                axum::http::Response::builder()
                    .status(status)
                    .header("location", "/login")
                    .body(axum::body::Body::from(body))
                    .unwrap()
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { address, proxied, task }
    }
}

#[tokio::test]
async fn a_grafana_connected_with_no_settings_is_probed_and_its_token_never_shows() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()), ("RUST_LOG", "trace")];
    let test_database = database::testing::test_database().await;
    let name = "a_connected_grafana";
    let email = format!("{ADMIN_EMAIL}\n");
    let made = crate::admin::run(name, test_database.url(), crate::admin::KEYS, &email).await;
    assert!(made.status.success(), "{made:?}");
    let made = String::from_utf8(made.stdout).unwrap();
    let booted = crate::booted::Booted::start(name, test_database.url(), &environment).await;
    let mut admin = crate::admin::AdminClient::connect(format!("http://{}", booted.admin_address))
        .await
        .unwrap();
    let session = crate::admin::token_after_password_change(&mut admin, ADMIN_EMAIL, &made).await;
    let (look, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    look.batch_execute(PROJECT).await.unwrap();
    let saved = async || -> i64 {
        look.query_one("SELECT count(*) FROM data_sources", &[]).await.unwrap().get(0)
    };
    let channel =
        tonic::transport::Endpoint::from_shared(format!("http://{}", booted.grpc_address))
            .unwrap()
            .connect()
            .await
            .unwrap();
    let mut sources =
        crate::proto::data_sources_service_client::DataSourcesServiceClient::new(channel.clone());
    let mut observability =
        crate::proto::observability_service_client::ObservabilityServiceClient::new(
            channel.clone(),
        );
    let mut sentinel = crate::proto::sentinel_service_client::SentinelServiceClient::new(channel);
    let grafana = FakeGrafana::start().await;
    let url = format!("http://{}", grafana.address);
    let mut answers: Vec<String> = Vec::new();

    let connect =
        |base_url: &str, token: &str, allow_plain_http: bool| crate::proto::ConnectRequest {
            name: "homelab".to_owned(),
            base_url: base_url.to_owned(),
            token: token.to_owned(),
            allow_plain_http,
        };
    let anonymous = sources.connect(connect(&url, TOKEN, true)).await.unwrap_err();
    assert_eq!(anonymous.code(), tonic::Code::Unauthenticated);
    let unlisted = sources.list(crate::proto::DataSourcesServiceListRequest {}).await.unwrap_err();
    assert_eq!(unlisted.code(), tonic::Code::Unauthenticated);

    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_url = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    for (base_url, token, opt_in, code, says) in [
        (&url, REFUSED_TOKEN, true, tonic::Code::FailedPrecondition, "refused the token"),
        (&closed_url, TOKEN, true, tonic::Code::FailedPrecondition, "unreachable"),
        (&format!("{url}/moved"), TOKEN, true, tonic::Code::FailedPrecondition, "redirects"),
        (&url, TOKEN, false, tonic::Code::InvalidArgument, "use https"),
    ] {
        let request = crate::admin::with_token(connect(base_url, token, opt_in), &session);
        let refused = sources.connect(request).await.unwrap_err();
        assert_eq!(refused.code(), code, "{refused}");
        assert!(refused.message().contains(says), "{refused}");
        assert_eq!(saved().await, 0);
        answers.push(format!("{refused} {refused:?}"));
    }

    let request = crate::admin::with_token(connect(&url, TOKEN, true), &session);
    let connected = sources.connect(request).await.unwrap().into_inner();
    answers.push(format!("{connected:?}"));
    let connected = connected.data_source.unwrap();
    assert_eq!(connected.token_access, i32::from(crate::proto::DataSourceTokenAccess::Elevated));
    assert_eq!(connected.feeds.len(), 2);
    let feed =
        |uid: &str| connected.feeds.iter().find(|feed| feed.uid == uid).unwrap().public_id.clone();

    let suggest = crate::proto::SuggestMappingRequest {
        project_public_id: look
            .query_one("SELECT public_id::text FROM projects", &[])
            .await
            .unwrap()
            .get(0),
        feed_public_ids: vec![feed("loki")],
    };
    let suggested = sources
        .suggest_mapping(crate::admin::with_token(suggest, &session))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(suggested.service_names, ["elo", "elo-signet"]);
    assert_eq!(suggested.namespaces, ["default"]);

    let probe = |name: &str, kind: crate::proto::ProjectProbeKind, uid: &str, query: &str| {
        crate::proto::UpsertProbeRequest {
            lookup: Some(crate::proto::upsert_probe_request::Lookup::ProjectSlug("elo".to_owned())),
            probe_public_id: None,
            name: name.to_owned(),
            kind: kind.into(),
            feed_public_id: feed(uid),
            query: query.to_owned(),
            threshold: None,
            window_seconds: 900,
            severity: crate::proto::ProjectProbeSeverity::High.into(),
            enabled: true,
        }
    };
    let metrics = probe("errors", crate::proto::ProjectProbeKind::Metrics, "mimir", "up");
    let logs = probe("lines", crate::proto::ProjectProbeKind::Logs, "loki", r#"{app="elo"}"#);
    for request in [metrics, logs] {
        observability.upsert_probe(crate::admin::with_token(request, &session)).await.unwrap();
    }

    let swept = sentinel.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!((swept.findings_observed, swept.probe_failures), (1, 1), "{swept:?}");
    let found = sentinel
        .get_finding(crate::proto::GetFindingRequest {
            fingerprint: swept.actions[0].fingerprint.clone(),
        })
        .await
        .unwrap()
        .into_inner();
    let finding = found.finding.as_ref().unwrap();
    assert_eq!((finding.probe.as_str(), finding.subject.as_str()), ("errors", "elo"));
    assert_eq!(finding.state, i32::from(crate::proto::SentinelFindingState::Held));
    assert!(grafana.proxied.lock().unwrap().iter().any(|target| target.contains("uid/mimir/")));
    answers.push(format!("{swept:?} {found:?}"));

    let checked = sources
        .check(crate::admin::with_token(
            crate::proto::DataSourcesServiceCheckRequest { public_id: connected.public_id.clone() },
            &session,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(checked.failure, None);
    answers.push(format!("{checked:?}"));
    let update = crate::proto::DataSourcesServiceUpdateRequest {
        public_id: connected.public_id.clone(),
        name: "homelab".to_owned(),
        enabled: true,
        token: Some(REFUSED_TOKEN.to_owned()),
    };
    let refused = sources.update(crate::admin::with_token(update, &session)).await.unwrap_err();
    assert!(refused.message().contains("refused the token"), "{refused}");
    answers.push(format!("{refused} {refused:?}"));
    let disconnect = crate::proto::DisconnectRequest { public_id: connected.public_id.clone() };
    let refused =
        sources.disconnect(crate::admin::with_token(disconnect, &session)).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    assert!(refused.message().contains("elo/errors, elo/lines"), "{refused}");
    answers.push(format!("{refused} {refused:?}"));
    let listed = sources
        .list(crate::admin::with_token(crate::proto::DataSourcesServiceListRequest {}, &session))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.data_sources.len(), 1);
    answers.push(format!("{listed:?}"));
    let ended = booted.terminate().await;
    ended.well();

    let mut outputs = vec![("stdout", ended.stdout), ("stderr", ended.stderr)];
    outputs.push(("answers", answers.join("\n")));
    let spans = collector.spans();
    assert!(
        spans.iter().any(|(_, span)| span.name == "garimpo.v1.DataSourcesService/Connect"),
        "the collector saw no span of Connect"
    );
    for export in collector.exports() {
        outputs.push(("an export", String::from_utf8_lossy(&export.bytes).into_owned()));
        outputs.push(("an export's fields", export.decoded_fields()));
    }
    assert!(outputs[0].1.contains("a project probe failed"));
    for (output, text) in &outputs {
        for secret in [TOKEN, REFUSED_TOKEN] {
            assert!(!text.contains(secret), "a Grafana token in {output}");
        }
    }
    let dumped: i64 = look
        .query_one(
            "SELECT count(*) FROM data_sources WHERE position($1::bytea IN token::bytea) > 0",
            &[&TOKEN.as_bytes()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(dumped, 0);
}
