mod learning;
mod restarts;
mod stopped;

use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const GRAFANA_DATASOURCES: &str = r#"[
    {"uid":"mimir","name":"Mimir","type":"prometheus"},
    {"uid":"loki","name":"Loki","type":"loki"},
    {"uid":"tempo","name":"Tempo","type":"tempo"},
    {"uid":"db","name":"Postgres","type":"grafana-postgresql-datasource"}
]"#;

const NO_LOG_LINES: &str = r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#;

#[derive(Debug, Clone)]
pub(super) struct RecordedRequest {
    pub(super) method: String,
    pub(super) target: String,
    pub(super) body: String,
}

#[derive(Debug, Clone)]
struct MockGithubIssue {
    number: u64,
    html_url: String,
    body: String,
    state: String,
    state_reason: Option<String>,
    created_at: String,
    updated_at: String,
}

struct MockState {
    alerts_json: String,
    mimir_json: String,
    mimir_answers: Vec<(&'static str, String)>,
    loki_json: String,
    tempo_json: String,
    issues: Vec<MockGithubIssue>,
    next_issue_number: u64,
    github_requests: Vec<RecordedRequest>,
    reject_open_status: Option<u16>,
    ops_is_public: bool,
    github_refuses: bool,
}

pub(super) struct MockServers {
    grafana_url: String,
    github_url: String,
    state: std::sync::Arc<std::sync::Mutex<MockState>>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for MockServers {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl MockServers {
    async fn start(initial_alerts: String) -> Self {
        let state = std::sync::Arc::new(std::sync::Mutex::new(MockState {
            alerts_json: initial_alerts,
            mimir_json: r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#
                .to_owned(),
            mimir_answers: Vec::new(),
            loki_json: NO_LOG_LINES.to_owned(),
            tempo_json: r#"{"traces":[]}"#.to_owned(),
            issues: Vec::new(),
            next_issue_number: 1,
            github_requests: Vec::new(),
            reject_open_status: None,
            ops_is_public: false,
            github_refuses: false,
        }));

        let grafana_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let grafana_addr = grafana_listener.local_addr().unwrap();
        let grafana_state = std::sync::Arc::clone(&state);
        let grafana_task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = grafana_listener.accept().await else {
                    return;
                };
                let state = std::sync::Arc::clone(&grafana_state);
                tokio::spawn(async move {
                    let req = read_http(&mut stream).await;
                    let (status, body) = if req
                        .target
                        .contains("/api/alertmanager/grafana/api/v2/alerts")
                    {
                        (200_u16, state.lock().unwrap().alerts_json.clone())
                    } else if req.target.contains("/api/datasources/proxy/uid/mimir/api/v1/query") {
                        let state = state.lock().unwrap();
                        let asked = |(part, _): &&(&str, String)| req.target.contains(part);
                        let answer = state.mimir_answers.iter().find(asked);
                        (200_u16, answer.map_or(&state.mimir_json, |(_, json)| json).clone())
                    } else if req.target.contains("/uid/loki/loki/api/v1/query?") {
                        if req.target.contains("offset") {
                            (200_u16, NO_LOG_LINES.to_owned())
                        } else {
                            (200_u16, state.lock().unwrap().loki_json.clone())
                        }
                    } else if req.target.contains("/uid/loki/loki/api/v1/query_range?") {
                        (200_u16, NO_LOG_LINES.replace("vector", "streams"))
                    } else if req.target.contains("/api/datasources/proxy/uid/tempo/api/search") {
                        (200_u16, state.lock().unwrap().tempo_json.clone())
                    } else if req.target == "/api/health" {
                        (200_u16, r#"{"database":"ok"}"#.to_owned())
                    } else if req.target == "/api/datasources" {
                        (200_u16, GRAFANA_DATASOURCES.to_owned())
                    } else if req.target == "/api/access-control/user/permissions" {
                        (200_u16, r#"{"datasources:query":["datasources:*"]}"#.to_owned())
                    } else {
                        (404_u16, "{}".to_owned())
                    };
                    write_http(&mut stream, status, &body).await;
                });
            }
        });

        let github_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let github_addr = github_listener.local_addr().unwrap();
        let github_state = std::sync::Arc::clone(&state);
        let github_task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = github_listener.accept().await else {
                    return;
                };
                let state = std::sync::Arc::clone(&github_state);
                tokio::spawn(async move {
                    let req = read_http(&mut stream).await;
                    let (status, body) = handle_github(&state, &req);
                    write_http(&mut stream, status, &body).await;
                });
            }
        });

        Self {
            grafana_url: format!("http://{grafana_addr}"),
            github_url: format!("http://{github_addr}"),
            state,
            tasks: vec![grafana_task, github_task],
        }
    }

    pub(super) fn set_alerts(&self, alerts_json: String) {
        self.state.lock().unwrap().alerts_json = alerts_json;
    }

    fn set_mimir(&self, mimir_json: String) {
        self.state.lock().unwrap().mimir_json = mimir_json;
    }

    fn set_mimir_answers(&self, answers: Vec<(&'static str, String)>) {
        self.state.lock().unwrap().mimir_answers = answers;
    }

    fn set_loki(&self, loki_json: String) {
        self.state.lock().unwrap().loki_json = loki_json;
    }

    fn set_tempo(&self, tempo_json: String) {
        self.state.lock().unwrap().tempo_json = tempo_json;
    }

    fn set_issue_state(&self, number: u64, state: &str, state_reason: Option<&str>) {
        let mut guard = self.state.lock().unwrap();
        let issue = guard.issues.iter_mut().find(|item| item.number == number).unwrap();
        issue.state = state.to_owned();
        issue.state_reason = state_reason.map(str::to_owned);
    }

    pub(super) fn github_requests(&self) -> Vec<RecordedRequest> {
        self.state.lock().unwrap().github_requests.clone()
    }

    pub(super) fn github_writes(&self) -> Vec<(String, String)> {
        self.github_requests()
            .into_iter()
            .filter(|request| request.method != "GET")
            .map(|request| (request.method, request.target))
            .collect()
    }

    pub(super) fn set_github_refuses(&self, refuses: bool) {
        self.state.lock().unwrap().github_refuses = refuses;
    }

    fn set_reject_open_status(&self, status: Option<u16>) {
        self.state.lock().unwrap().reject_open_status = status;
    }
}

fn handle_github(state: &std::sync::Mutex<MockState>, req: &RecordedRequest) -> (u16, String) {
    let mut guard = state.lock().unwrap();
    guard.github_requests.push(req.clone());
    if guard.github_refuses {
        return (403, r#"{"message":"no"}"#.to_owned());
    }
    if req.method == "GET" && req.target == "/user" {
        return (200, r#"{"login":"sentinel-bot"}"#.to_owned());
    }
    if req.method == "GET" && req.target == "/repos/acme/ops" {
        return (200, serde_json::json!({ "private": !guard.ops_is_public }).to_string());
    }
    if req.method == "POST" && req.target == "/repos/acme/default/issues" {
        return (
            201,
            r#"{"number":1,"html_url":"https://github.com/acme/default/issues/1"}"#.to_owned(),
        );
    }
    if req.method == "GET" && req.target.starts_with("/repos/acme/default/issues?") {
        return (200, "[]".to_owned());
    }
    if req.method == "GET" && req.target.starts_with("/repos/acme/ops/issues?") {
        let items: Vec<serde_json::Value> = guard
            .issues
            .iter()
            .map(|issue| {
                serde_json::json!({
                    "number": issue.number,
                    "html_url": issue.html_url,
                    "body": issue.body,
                    "user": { "login": "sentinel-bot" },
                    "labels": [{ "name": "sentinel" }],
                    "state": issue.state,
                    "state_reason": issue.state_reason,
                    "created_at": issue.created_at,
                    "updated_at": issue.updated_at,
                })
            })
            .collect();
        return (200, serde_json::Value::Array(items).to_string());
    }
    if req.method == "POST" && req.target == "/repos/acme/ops/issues" {
        if let Some(status) = guard.reject_open_status {
            return (status, r#"{"message":"validation failed"}"#.to_owned());
        }
        let parsed: serde_json::Value = serde_json::from_str(&req.body).unwrap();
        let number = guard.next_issue_number;
        guard.next_issue_number += 1;
        let url = format!("https://github.com/acme/ops/issues/{number}");
        let now = "2026-12-15T12:00:00Z".to_owned();
        guard.issues.push(MockGithubIssue {
            number,
            html_url: url.clone(),
            body: parsed["body"].as_str().unwrap_or_default().to_owned(),
            state: "open".to_owned(),
            state_reason: None,
            created_at: now.clone(),
            updated_at: now,
        });
        return (201, serde_json::json!({ "number": number, "html_url": url }).to_string());
    }
    if req.method == "POST"
        && let Some(rest) = req.target.strip_prefix("/repos/acme/ops/issues/")
        && let Some(number_str) = rest.strip_suffix("/comments")
        && let Ok(number) = number_str.parse::<u64>()
    {
        let url = format!("https://github.com/acme/ops/issues/{number}#issuecomment-1");
        return (201, serde_json::json!({ "html_url": url }).to_string());
    }
    if req.method == "PATCH"
        && let Some(number_str) = req.target.strip_prefix("/repos/acme/ops/issues/")
        && let Ok(number) = number_str.parse::<u64>()
    {
        let parsed: serde_json::Value = serde_json::from_str(&req.body).unwrap();
        if let Some(issue) = guard.issues.iter_mut().find(|item| item.number == number) {
            if let Some(next_state) = parsed["state"].as_str() {
                issue.state = next_state.to_owned();
            }
            if let Some(reason) = parsed["state_reason"].as_str() {
                issue.state_reason = Some(reason.to_owned());
            }
        }
        return (200, "{}".to_owned());
    }
    (404, "{}".to_owned())
}

async fn read_http(stream: &mut tokio::net::TcpStream) -> RecordedRequest {
    let mut bytes = Vec::new();
    let mut byte = [0_u8; 1];
    while !bytes.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        bytes.push(byte[0]);
    }
    let head = String::from_utf8(bytes).unwrap();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap().split(' ');
    let method = first.next().unwrap().to_owned();
    let target = first.next().unwrap().to_owned();
    let mut length = 0_usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0_u8; length];
    stream.read_exact(&mut body).await.unwrap();
    RecordedRequest { method, target, body: String::from_utf8(body).unwrap() }
}

async fn write_http(stream: &mut tokio::net::TcpStream, status: u16, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: \
         {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await.unwrap();
    stream.shutdown().await.unwrap();
}

pub(super) fn mid_week() -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp(1_797_422_400).unwrap()
}

pub(super) struct SentinelHarness {
    router: axum::Router,
    pub(super) client:
        crate::proto::sentinel_service_client::SentinelServiceClient<tonic::transport::Channel>,
    observability_client: crate::proto::observability_service_client::ObservabilityServiceClient<
        tonic::transport::Channel,
    >,
    data_sources_client: crate::proto::data_sources_service_client::DataSourcesServiceClient<
        tonic::transport::Channel,
    >,
    pub(super) loops_client:
        crate::proto::loops_service_client::LoopsServiceClient<tonic::transport::Channel>,
    pub(super) mocks: MockServers,
    runtime: std::sync::Arc<garimpo::sentinel::service::SentinelRuntime>,
    test_db: database::testing::TestDatabase,
    pub(super) pool: database::Pool,
    clock: Option<std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>>,
    tasks: stop::Tasks,
    drain: Option<stop::Drain>,
    closers: Vec<database_runtime::Closer>,
}

impl SentinelHarness {
    pub(super) async fn start(config_toml: &str, initial_alerts: String) -> Self {
        Self::start_with_clock(config_toml, initial_alerts, None).await
    }

    pub(super) async fn start_at(
        config_toml: &str,
        initial_alerts: String,
        now: time::OffsetDateTime,
    ) -> Self {
        Self::start_with_clock(config_toml, initial_alerts, Some(now)).await
    }

    async fn start_with_clock(
        config_toml: &str,
        initial_alerts: String,
        start_at: Option<time::OffsetDateTime>,
    ) -> Self {
        let mocks = MockServers::start(initial_alerts).await;
        let test_db = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
        let began = std::time::Instant::now();
        let clock = start_at.map(|at| std::sync::Arc::new(std::sync::Mutex::new(at)));
        let build_db = |name: &'static str| {
            let options = database_runtime::PoolOptions::new(
                name,
                std::num::NonZeroU16::new(4).unwrap(),
                wait,
            );
            match &clock {
                Some(clock) => {
                    let shared = std::sync::Arc::clone(clock);
                    database_runtime::Database::build_with_clock(
                        test_db.database_url(),
                        options,
                        std::sync::Arc::new(move || {
                            let base =
                                *shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            base + time::Duration::try_from(began.elapsed()).unwrap()
                        }),
                        database::Budgeting::Required,
                    )
                },
                None => database_runtime::Database::build(test_db.database_url(), options),
            }
        };
        let (public_db, close_public) = build_db("public");
        let (outbox_db, close_outbox) = build_db("outbox");
        let (sessions, close_sessions) = database_runtime::Sessions::new(test_db.database_url());

        let config = std::sync::Arc::new(sentinel::config::parse(config_toml).unwrap());
        let grafana_http = garimpo::sentinel::http::Client::new(
            garimpo::sentinel::http::parse_endpoint(&mocks.grafana_url).unwrap(),
            None,
            garimpo::sentinel::http::Token::new("grafana-secret").unwrap(),
            garimpo::sentinel::grafana::ACCEPT,
        )
        .unwrap();
        let github_http = garimpo::sentinel::http::Client::new(
            garimpo::sentinel::http::parse_endpoint(&mocks.github_url).unwrap(),
            None,
            garimpo::sentinel::http::Token::new("github-secret").unwrap(),
            garimpo::sentinel::github::ACCEPT,
        )
        .unwrap();
        let cipher = std::sync::Arc::new(seal::testing::cipher());
        let connector = std::sync::Arc::new(garimpo::data_sources::GrafanaConnector::new(
            garimpo::github::client::SharedTls::default(),
        ));
        let runtime = std::sync::Arc::new(garimpo::sentinel::service::SentinelRuntime::new(
            Some(garimpo::sentinel::service::Configured::new(
                std::sync::Arc::clone(&config),
                garimpo::sentinel::grafana::Grafana::new(grafana_http),
                garimpo::sentinel::github::GitHub::new(github_http),
                Some("sentinel-bot".to_owned()),
                None,
                None,
            )),
            std::sync::Arc::clone(&connector),
            std::sync::Arc::clone(&cipher),
        ));

        let cloned_runtime = std::sync::Arc::clone(&runtime);
        let sweeper: std::sync::Arc<dyn features::sentinel::SweepRunner> = cloned_runtime;
        let app_state = handlers::state::AppState {
            database: public_db.pool(),
            cipher,
            indexes: std::sync::Arc::new(blind_index::testing::indexes()),
            commit: features::admin_logs::RunningCommit::NONE,
            run_watch: features::watch::Hub::stopped(),
            job_logs_watch: features::watch::Hub::stopped(),
            test_timings: features::nextest::Reports::new(public_db.pool()),
            job_logs: features::job_logs::new().0,
            clone_token_minter: None,
            accessible_repo_lister: None,
            repo_file_fetcher: None,
            issue_opener: None,
            data_source_connector: connector,
            signal_reader: None,
            integrations: None,
            cache_url: None,
            nar_writer: None,
            nar_reader: None,
            cache_upload_limiter: std::sync::Arc::new(features::nix_cache::RunUploadLimiter::new()),
            cache_machine_max_bytes: features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT,
            grafana_webhook_secret: Some(std::sync::Arc::new("grafana-key".parse().unwrap())),
            sentinel_config: Some(config),
            sentinel_sweeper: Some(sweeper),
            notification_sender: None,
            webhook_trusted_senders: std::sync::Arc::new(
                features::github::TrustedSenders::default_owner(),
            ),
        };

        let grpc_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let grpc_addr = grpc_listener.local_addr().unwrap();

        let outbox = garimpo::outbox::Outbox::new(garimpo::messages::HANDLERS)
            .unwrap()
            .polling_every(std::time::Duration::from_millis(50));
        let outbox_context = garimpo::outbox::Context {
            database: outbox_db,
            github: None,
            notifications: None,
            sentinel: Some(std::sync::Arc::clone(&runtime)),
        };

        let mut tasks = stop::Tasks::new();
        let (draining, drain) = stop::Draining::within(&tasks);
        let router = handlers::rest::router(app_state.clone(), draining.clone());
        tasks.spawn("outbox", |stop| garimpo::outbox::run(outbox, outbox_context, sessions, stop));
        tasks.spawn("gRPC", |stop| {
            crate::serve::grpc(grpc_listener, app_state, draining, stop.closed())
        });

        let channel = tonic::transport::Endpoint::from_shared(format!("http://{grpc_addr}"))
            .unwrap()
            .connect()
            .await
            .unwrap();
        let client =
            crate::proto::sentinel_service_client::SentinelServiceClient::new(channel.clone());
        let observability_client =
            crate::proto::observability_service_client::ObservabilityServiceClient::new(
                channel.clone(),
            );
        let data_sources_client =
            crate::proto::data_sources_service_client::DataSourcesServiceClient::new(
                channel.clone(),
            );
        let loops_client = crate::proto::loops_service_client::LoopsServiceClient::new(channel);
        let pool = public_db.pool();

        Self {
            router,
            client,
            observability_client,
            data_sources_client,
            loops_client,
            mocks,
            runtime,
            test_db,
            pool,
            clock,
            tasks,
            drain: Some(drain),
            closers: vec![close_public, close_outbox, close_sessions],
        }
    }

    pub(super) fn advance(&self, by: time::Duration) {
        let clock = self.clock.as_ref().expect("SentinelHarness started without a test clock");
        let mut guard = clock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard += by;
    }

    pub(super) fn now(&self) -> time::OffsetDateTime {
        self.pool.now().get()
    }

    async fn connect_grafana(
        &mut self,
        admin_token: &str,
    ) -> std::collections::BTreeMap<String, String> {
        self.data_sources_client
            .connect(with_admin_bearer(
                crate::proto::ConnectRequest {
                    name: "homelab".to_owned(),
                    base_url: self.mocks.grafana_url.clone(),
                    token: "connected-grafana-secret".to_owned(),
                    allow_plain_http: true,
                },
                admin_token,
            ))
            .await
            .unwrap()
            .into_inner()
            .data_source
            .unwrap()
            .feeds
            .into_iter()
            .map(|feed| (feed.uid, feed.public_id))
            .collect()
    }

    async fn filing(
        &mut self,
        fingerprint: &str,
        action_id: Option<i64>,
    ) -> crate::proto::get_filing_status_response::Filing {
        self.client
            .get_filing_status(crate::proto::GetFilingStatusRequest {
                fingerprint: fingerprint.to_owned(),
                action_id,
            })
            .await
            .unwrap()
            .into_inner()
            .filing
            .unwrap()
    }

    pub(super) async fn suggestion(
        &mut self,
        fingerprint: &str,
        kind: crate::proto::SentinelActionKind,
    ) -> crate::proto::SentinelSuggestion {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let waiting = self.detail(fingerprint).await.suggestion;
            if let Some(found) = waiting.clone().filter(|found| found.kind == i32::from(kind)) {
                return found;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {kind:?} of {fingerprint}, got {waiting:?}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    async fn press(&mut self, fingerprint: &str, kind: crate::proto::SentinelActionKind) -> i64 {
        let suggestion = self.suggestion(fingerprint, kind).await;
        let queued = self.file(fingerprint, Some(suggestion.digest)).await.unwrap().action.unwrap();
        assert_eq!(queued.id, suggestion.id);
        assert_eq!(queued.status, i32::from(crate::proto::SentinelActionStatus::Enqueued));
        queued.id
    }

    pub(super) async fn file(
        &mut self,
        fingerprint: &str,
        suggestion_digest: Option<String>,
    ) -> Result<crate::proto::FileIssueResponse, tonic::Status> {
        let fingerprint = fingerprint.to_owned();
        self.client
            .file_issue(crate::proto::FileIssueRequest { fingerprint, suggestion_digest })
            .await
            .map(tonic::Response::into_inner)
    }

    pub(super) async fn detail(&mut self, fingerprint: &str) -> crate::proto::GetFindingResponse {
        self.client
            .get_finding(crate::proto::GetFindingRequest { fingerprint: fingerprint.to_owned() })
            .await
            .unwrap()
            .into_inner()
    }

    pub(super) async fn sweep(&mut self) -> crate::proto::SweepNowResponse {
        self.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner()
    }

    pub(super) async fn status(&mut self) -> crate::proto::GetSentinelStatusResponse {
        self.client
            .get_sentinel_status(crate::proto::GetSentinelStatusRequest {})
            .await
            .unwrap()
            .into_inner()
    }

    async fn sweep_on_schedule(
        &self,
    ) -> Result<features::sentinel::SweepSummary, features::sentinel::SweepError> {
        let trigger = features::sentinel::Trigger::Schedule;
        let sweep = self.runtime.run_sweep(&self.pool, trigger);
        Box::pin(database::within(database::Budget::of(8), sweep)).await
    }

    pub(super) async fn sql(&self) -> tokio_postgres::Client {
        let (client, connection) =
            tokio_postgres::connect(self.test_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        client
    }

    pub(super) async fn wait_for_state(
        &mut self,
        fingerprint: &str,
        expected: crate::proto::SentinelFindingState,
    ) -> crate::proto::GetFindingResponse {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let response = self
                .client
                .get_finding(crate::proto::GetFindingRequest {
                    fingerprint: fingerprint.to_owned(),
                })
                .await
                .unwrap()
                .into_inner();
            if response.finding.as_ref().is_some_and(|finding| finding.state == i32::from(expected))
            {
                return response;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for finding {fingerprint} to reach {expected:?}, got {:?}",
                response.finding.map(|item| item.state)
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    pub(super) async fn stop(mut self) {
        drop(self.drain.take());
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        self.tasks.stop().wait(deadline).await.unwrap();
        for closer in self.closers {
            closer.close();
        }
        drop(self.test_db);
    }
}

pub(super) fn alerts_json(items: &[(&str, &str, &str)]) -> String {
    let array: Vec<serde_json::Value> = items
        .iter()
        .map(|(alertname, service, severity)| {
            serde_json::json!({
                "labels": {
                    "alertname": alertname,
                    "service_name": service,
                    "severity": severity,
                },
                "annotations": {
                    "summary": format!("{alertname} on {service}"),
                },
                "startsAt": "2026-12-14T00:00:00Z",
                "generatorURL": "https://grafana.test/alerting/rule/1",
                "status": { "state": "active" },
            })
        })
        .collect();
    serde_json::Value::Array(array).to_string()
}

async fn assert_pages_for_tied_findings(harness: &mut SentinelHarness, mut expected: [&str; 2]) {
    let first_page = harness
        .client
        .list_findings(crate::proto::ListFindingsRequest { limit: Some(1), ..Default::default() })
        .await
        .unwrap()
        .into_inner();
    let second_page = harness
        .client
        .list_findings(crate::proto::ListFindingsRequest {
            limit: Some(1),
            page_token: Some(first_page.next_page_token.unwrap()),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(first_page.findings.len(), 1);
    assert_eq!(second_page.findings.len(), 1);
    assert_eq!(second_page.next_page_token, None);
    expected.sort_unstable();
    assert_eq!(first_page.findings[0].fingerprint, expected[0]);
    assert_eq!(second_page.findings[0].fingerprint, expected[1]);
    let invalid_page = harness
        .client
        .list_findings(crate::proto::ListFindingsRequest {
            page_token: Some("invalid".to_owned()),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(invalid_page.code(), tonic::Code::InvalidArgument);
}

async fn insert_abandoned_filing_before_history(harness: &SentinelHarness, fingerprint: &str) {
    let (sql, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    sql.execute(
        "INSERT INTO sentinel_actions (fingerprint, kind, status, payload_json, created_at) \
         VALUES ($1::text, 'open', 'enqueued', '{}', NOW())",
        &[&fingerprint],
    )
    .await
    .unwrap();
    let history_limit = i32::from(database::queries::sentinel::ACTIONS_PER_FINDING_MAX);
    sql.execute(
        "INSERT INTO sentinel_actions (fingerprint, kind, status, created_at, completed_at) \
         SELECT $1::text, 'keep', 'recorded', NOW(), NOW() FROM generate_series(1, $2::integer)",
        &[&fingerprint, &history_limit],
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn a_sweep_only_suggests_and_a_person_files() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"
grafana_url = "https://grafana.test"
default_visibility = "private"
max_suggestions_per_hour = 1

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let initial = alerts_json(&[("DiskFull", "db", "critical"), ("HighLatency", "api", "warning")]);
    let mut harness = SentinelHarness::start(config, initial).await;

    let sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(sweep.findings_observed, 2);
    assert_eq!(sweep.probe_failures, 0);
    let tally = sweep.tally.unwrap();
    assert_eq!(tally.opened, 1);
    assert_eq!(tally.held, 1);
    assert_eq!(sweep.actions.len(), 2);

    let open_fp = sweep
        .actions
        .iter()
        .find(|action| action.kind == i32::from(crate::proto::SentinelActionKind::Open))
        .unwrap()
        .fingerprint
        .clone();
    let held_fp = sweep
        .actions
        .iter()
        .find(|action| action.kind == i32::from(crate::proto::SentinelActionKind::Hold))
        .unwrap()
        .fingerprint
        .clone();

    let suggestion = harness.suggestion(&open_fp, crate::proto::SentinelActionKind::Open).await;
    assert_eq!(suggestion.repo, "acme/ops");
    assert_eq!(suggestion.issue_number, None);
    assert!(suggestion.title.unwrap().contains("db"), "{}", suggestion.body);
    assert!(suggestion.labels.contains(&"sentinel".to_owned()));
    for section in ["What happened", "Why it matters", "Likely cause", "What to do", "Evidence"] {
        assert!(suggestion.body.contains(section), "{}", suggestion.body);
    }
    let suggested = harness
        .client
        .list_findings(crate::proto::ListFindingsRequest {
            suggested_only: true,
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner()
        .findings;
    assert_eq!(suggested.len(), 1);
    assert_eq!(suggested[0].fingerprint, open_fp);
    assert_eq!(suggested[0].suggested, Some(suggestion.kind));
    let again = harness.sweep().await;
    assert_eq!(again.tally.unwrap().waiting, 1);
    assert_eq!(harness.mocks.github_writes(), []);
    for unread in [Some("0".repeat(64)), None] {
        let stale = harness.file(&open_fp, unread).await.unwrap_err();
        assert_eq!(stale.code(), tonic::Code::Aborted);
    }

    harness.press(&open_fp, crate::proto::SentinelActionKind::Open).await;
    let opened_detail =
        harness.wait_for_state(&open_fp, crate::proto::SentinelFindingState::Open).await;
    let opened_finding = opened_detail.finding.unwrap();
    assert_eq!(opened_finding.issue_repo.as_deref(), Some("acme/ops"));
    assert_eq!(opened_finding.issue_number, Some(1));
    assert_eq!(opened_finding.issue_url.as_deref(), Some("https://github.com/acme/ops/issues/1"));
    assert_eq!(opened_detail.sightings.len(), 2);
    assert!(
        opened_finding.links.iter().any(|link| link.url == "https://grafana.test/alerting/rule/1")
    );

    assert_pages_for_tied_findings(&mut harness, [&held_fp, &open_fp]).await;

    let held_list = harness
        .client
        .list_findings(crate::proto::ListFindingsRequest {
            state: Some(crate::proto::SentinelFindingStateChoice {
                state: Some(crate::proto::sentinel_finding_state_choice::State::Held(())),
            }),
            min_severity: None,
            limit: None,
            page_token: None,
            suggested_only: false,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(held_list.findings.len(), 1);
    assert_eq!(held_list.findings[0].fingerprint, held_fp);
    assert!(
        held_list.findings[0].hold_reason.as_deref().unwrap().contains("this hour's suggestions")
    );

    let critical_list = harness
        .client
        .list_findings(crate::proto::ListFindingsRequest {
            state: None,
            min_severity: Some(crate::proto::SentinelSeverityChoice {
                severity: Some(crate::proto::sentinel_severity_choice::Severity::Critical(())),
            }),
            limit: None,
            page_token: None,
            suggested_only: false,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(critical_list.findings.len(), 1);
    assert_eq!(critical_list.findings[0].fingerprint, open_fp);

    insert_abandoned_filing_before_history(&harness, &held_fp).await;
    assert_eq!(
        harness.filing(&held_fp, None).await,
        crate::proto::get_filing_status_response::Filing::Failed(())
    );

    let filed = harness
        .client
        .file_issue(crate::proto::FileIssueRequest {
            fingerprint: held_fp.clone(),
            suggestion_digest: None,
        })
        .await
        .unwrap()
        .into_inner();
    let file_action = filed.action.unwrap();
    assert_eq!(file_action.kind, i32::from(crate::proto::SentinelActionKind::FileIssue));
    assert_eq!(file_action.status, i32::from(crate::proto::SentinelActionStatus::Enqueued));

    let filed_detail =
        harness.wait_for_state(&held_fp, crate::proto::SentinelFindingState::Open).await;
    assert_eq!(filed_detail.finding.unwrap().issue_number, Some(2));

    let crate::proto::get_filing_status_response::Filing::FiledIssue(link) =
        harness.filing(&held_fp, Some(file_action.id)).await
    else {
        panic!("expected the delivered filing");
    };
    assert_eq!(link.label, "acme/ops#2");
    assert_eq!(link.url, "https://github.com/acme/ops/issues/2");
    let idle = crate::proto::get_filing_status_response::Filing::Idle(());
    assert_eq!(harness.filing(&open_fp, Some(file_action.id)).await, idle);
    let held_action = sweep.actions.iter().find(|action| action.fingerprint == held_fp).unwrap();
    assert_eq!(harness.filing(&held_fp, Some(held_action.id)).await, idle);

    let duplicate = harness
        .client
        .file_issue(crate::proto::FileIssueRequest {
            fingerprint: held_fp,
            suggestion_digest: None,
        })
        .await
        .unwrap_err();
    assert_eq!(duplicate.code(), tonic::Code::AlreadyExists);

    harness.stop().await;
}

#[tokio::test]
async fn mute_and_github_ledger_states_drive_triage_and_quiet_closes_issues() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"
max_suggestions_per_repo_per_hour = 5
quiet_after_hours = 1
close_on_quiet = true

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let initial =
        alerts_json(&[("NoiseAlert", "noisy", "info"), ("RealAlert", "core", "critical")]);
    let mut harness = SentinelHarness::start(config, initial).await;

    let first_sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    let real_fp = first_sweep
        .actions
        .iter()
        .find(|action| action.kind == i32::from(crate::proto::SentinelActionKind::Open))
        .unwrap()
        .fingerprint
        .clone();
    let noise_fp = first_sweep
        .actions
        .iter()
        .find(|action| action.kind == i32::from(crate::proto::SentinelActionKind::Hold))
        .unwrap()
        .fingerprint
        .clone();

    harness.press(&real_fp, crate::proto::SentinelActionKind::Open).await;
    harness.wait_for_state(&real_fp, crate::proto::SentinelFindingState::Open).await;

    let muted = harness
        .client
        .mute(crate::proto::MuteRequest {
            fingerprint: noise_fp.clone(),
            reason: "expected noise".to_owned(),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(muted.finding.unwrap().state, i32::from(crate::proto::SentinelFindingState::Muted));
    let file_muted = harness
        .client
        .file_issue(crate::proto::FileIssueRequest {
            fingerprint: noise_fp.clone(),
            suggestion_digest: None,
        })
        .await
        .unwrap_err();
    assert_eq!(file_muted.code(), tonic::Code::FailedPrecondition);

    harness.mocks.set_issue_state(1, "closed", Some("not_planned"));
    let second_sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(second_sweep.tally.unwrap().held, 2);
    let after_not_planned = harness
        .client
        .get_finding(crate::proto::GetFindingRequest { fingerprint: real_fp.clone() })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        after_not_planned.finding.unwrap().state,
        i32::from(crate::proto::SentinelFindingState::ClosedNotPlanned)
    );

    harness.mocks.set_issue_state(1, "closed", Some("completed"));
    let third_sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(third_sweep.tally.unwrap().reopened, 1);
    harness.press(&real_fp, crate::proto::SentinelActionKind::Reopen).await;
    harness.wait_for_state(&real_fp, crate::proto::SentinelFindingState::Open).await;

    let (client, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .execute(
            "UPDATE sentinel_findings \
             SET first_seen = NOW() - INTERVAL '2 hours', last_seen = NOW() - INTERVAL '2 hours' \
             WHERE fingerprint = $1",
            &[&real_fp],
        )
        .await
        .unwrap();

    harness.mocks.set_alerts("[]".to_owned());
    let quiet_sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(quiet_sweep.tally.unwrap().quieted, 1);
    let quiet = harness.suggestion(&real_fp, crate::proto::SentinelActionKind::Quiet).await;
    assert!(quiet.closes_issue);
    harness.press(&real_fp, crate::proto::SentinelActionKind::Quiet).await;

    let closed_detail =
        harness.wait_for_state(&real_fp, crate::proto::SentinelFindingState::ClosedCompleted).await;
    let closed_finding = closed_detail.finding.unwrap();
    assert!(closed_finding.quiet_notified_at.is_some());
    assert!(closed_finding.absent_sweeps >= 1);

    let github_requests = harness.mocks.github_requests();
    assert!(
        github_requests.iter().any(|req| req.method == "POST"
            && req.target == "/repos/acme/ops/issues/1/comments"
            && req.body.contains("Quiet.")),
        "expected quiet comment on GitHub: {github_requests:?}"
    );
    assert!(
        github_requests.iter().any(|req| req.method == "PATCH"
            && req.target == "/repos/acme/ops/issues/1"
            && req.body.contains("completed")),
        "expected close-as-completed PATCH on GitHub: {github_requests:?}"
    );

    let repeat_sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(repeat_sweep.tally.unwrap().quieted, 0);

    drop(harness.pool.clone());
    harness.stop().await;
}

#[tokio::test]
async fn muted_closed_finding_stays_muted_and_permanent_github_errors_do_not_wedge() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let initial = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness = SentinelHarness::start(config, initial).await;
    harness.mocks.set_reject_open_status(Some(422));

    let first =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    let fp = first.actions[0].fingerprint.clone();
    harness.press(&fp, crate::proto::SentinelActionKind::Open).await;

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let detail = harness
            .client
            .get_finding(crate::proto::GetFindingRequest { fingerprint: fp.clone() })
            .await
            .unwrap()
            .into_inner();
        if detail
            .actions
            .iter()
            .any(|action| action.status == i32::from(crate::proto::SentinelActionStatus::Failed))
        {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for permanent failure");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    harness.mocks.set_reject_open_status(None);
    let filed = harness
        .client
        .file_issue(crate::proto::FileIssueRequest {
            fingerprint: fp.clone(),
            suggestion_digest: None,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        filed.action.unwrap().status,
        i32::from(crate::proto::SentinelActionStatus::Enqueued)
    );
    harness.wait_for_state(&fp, crate::proto::SentinelFindingState::Open).await;

    harness.mocks.set_issue_state(1, "closed", Some("completed"));
    drop(
        harness
            .client
            .mute(crate::proto::MuteRequest {
                fingerprint: fp.clone(),
                reason: "operator silenced".to_owned(),
            })
            .await
            .unwrap(),
    );

    let after_mute_sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(after_mute_sweep.tally.unwrap().reopened, 0);
    let detail_after_first = harness
        .client
        .get_finding(crate::proto::GetFindingRequest { fingerprint: fp.clone() })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        detail_after_first.finding.unwrap().state,
        i32::from(crate::proto::SentinelFindingState::Muted)
    );

    let second_sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(second_sweep.tally.unwrap().reopened, 0);
    let detail_after_second = harness
        .client
        .get_finding(crate::proto::GetFindingRequest { fingerprint: fp })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        detail_after_second.finding.unwrap().state,
        i32::from(crate::proto::SentinelFindingState::Muted)
    );
    let requests = harness.mocks.github_requests();
    assert!(
        !requests
            .iter()
            .any(|req| req.method == "PATCH" && req.target == "/repos/acme/ops/issues/1"),
        "muted finding must never reopen GitHub issue: {requests:?}"
    );

    drop(harness.pool.clone());
    harness.stop().await;
}

async fn post_notification(
    router: &axum::Router,
    body: &[u8],
    signatures: &[&str],
) -> axum::http::StatusCode {
    use tower::ServiceExt as _;

    let mut request = axum::http::Request::post("/webhooks/grafana");
    for signature in signatures {
        request = request.header("x-grafana-alerting-signature", *signature);
    }
    let request = request.body(axum::body::Body::from(body.to_vec())).unwrap();
    router.clone().oneshot(request).await.unwrap().status()
}

fn signature(body: &[u8]) -> String {
    crate::testing::hmac_sha256_hex("grafana-key", body)
}

#[tokio::test]
async fn grafana_webhook_suggests_for_only_the_signed_alerts() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"
quiet_after_hours = 1

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let mut harness = SentinelHarness::start(config, "[]".to_owned()).await;
    let mut alerts: Vec<serde_json::Value> = serde_json::from_str(&alerts_json(&[
        ("DiskFull", "db", "critical"),
        ("Noise", "worker", "info"),
    ]))
    .unwrap();
    for alert in &mut alerts {
        alert["status"] = "firing".into();
    }
    let body = serde_json::to_vec(&serde_json::json!({"alerts": alerts})).unwrap();
    let sig = signature(&body);
    for signatures in [vec![], vec!["bad"], vec![sig.as_str(), sig.as_str()]] {
        assert_eq!(
            post_notification(&harness.router, &body, &signatures).await,
            axum::http::StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        post_notification(&harness.router, b"invalid", &[&sig]).await,
        axum::http::StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        post_notification(&harness.router, b"invalid", &[&signature(b"invalid")]).await,
        axum::http::StatusCode::BAD_REQUEST
    );
    let oversized = vec![b' '; sentinel::webhook::PAYLOAD_BYTES_MAX + 1];
    assert_eq!(
        post_notification(&harness.router, &oversized, &[&signature(&oversized)]).await,
        axum::http::StatusCode::PAYLOAD_TOO_LARGE
    );
    let list = crate::proto::ListFindingsRequest::default();
    let initial = harness.client.list_findings(list.clone()).await.unwrap().into_inner();
    assert_eq!(initial.findings, []);

    let (db, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    db.batch_execute(
        "ALTER TABLE outbox ADD CONSTRAINT fail_triage_enqueue
         CHECK (address <> 'sentinel-webhook-triage')",
    )
    .await
    .unwrap();
    assert!(post_notification(&harness.router, &body, &[&sig]).await.is_server_error());
    let rolled_back = harness.client.list_findings(list.clone()).await.unwrap().into_inner();
    assert_eq!(rolled_back.findings, []);
    db.batch_execute("ALTER TABLE outbox DROP CONSTRAINT fail_triage_enqueue").await.unwrap();

    assert_eq!(
        post_notification(&harness.router, &body, &[&sig]).await,
        axum::http::StatusCode::ACCEPTED
    );
    let findings = harness.client.list_findings(list.clone()).await.unwrap().into_inner().findings;
    assert_eq!(findings.len(), 2);
    let fp = &findings.iter().find(|row| row.title.contains("disk")).unwrap().fingerprint;
    harness.press(fp, crate::proto::SentinelActionKind::Open).await;
    let opened = harness.wait_for_state(fp, crate::proto::SentinelFindingState::Open).await;
    assert_eq!(opened.sightings.len(), 1);
    assert_eq!(opened.finding.unwrap().issue_repo.as_deref(), Some("acme/ops"));

    db.execute(
        "UPDATE sentinel_findings SET first_seen = NOW() - INTERVAL '4 hours', \
         last_seen = NOW() - INTERVAL '3 hours' WHERE fingerprint = $1",
        &[fp],
    )
    .await
    .unwrap();
    let ended = (harness.pool.now().get() - time::Duration::hours(2))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    alerts[0]["status"] = "resolved".into();
    alerts[0]["endsAt"] = ended.clone().into();
    let resolved = serde_json::to_vec(&serde_json::json!({"alerts": [alerts[0]]})).unwrap();
    assert_eq!(
        post_notification(&harness.router, &resolved, &[&signature(&resolved)]).await,
        axum::http::StatusCode::ACCEPTED
    );
    harness.press(fp, crate::proto::SentinelActionKind::Quiet).await;
    let quiet = harness.wait_for_state(fp, crate::proto::SentinelFindingState::Quiet).await;
    assert_eq!(quiet.sightings.len(), 2);
    assert_eq!(quiet.finding.unwrap().absent_sweeps, 1);
    assert_eq!(
        post_notification(&harness.router, &resolved, &[&signature(&resolved)]).await,
        axum::http::StatusCode::ACCEPTED
    );
    assert_eq!(
        post_notification(&harness.router, &body, &[&sig]).await,
        axum::http::StatusCode::ACCEPTED
    );
    let quiet = harness
        .client
        .get_finding(crate::proto::GetFindingRequest { fingerprint: fp.clone() })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(quiet.sightings.len(), 2);
    let last_seen = quiet.finding.unwrap().last_seen.unwrap();
    let ended = time::OffsetDateTime::parse(&ended, &time::format_description::well_known::Rfc3339)
        .unwrap();
    assert_eq!(last_seen.seconds, ended.unix_timestamp());
    let noise = harness
        .client
        .list_findings(list)
        .await
        .unwrap()
        .into_inner()
        .findings
        .into_iter()
        .find(|row| row.title.contains("oise"))
        .unwrap();
    assert_eq!(noise.absent_sweeps, 0);
    assert_eq!(noise.state, i32::from(crate::proto::SentinelFindingState::Held));
    assert_eq!(harness.mocks.github_requests().iter().filter(|request|
        request.method == "POST" && request.target == "/repos/acme/ops/issues").count(), 1);
    harness.stop().await;
}

#[tokio::test]
async fn grafana_webhook_bursts_share_the_suggestion_budget() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"
max_suggestions_per_day = 1

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let mut harness = SentinelHarness::start(config, "[]".to_owned()).await;
    for name in ["First", "Second"] {
        let mut alerts: Vec<serde_json::Value> =
            serde_json::from_str(&alerts_json(&[(name, "db", "critical")])).unwrap();
        alerts[0]["status"] = "firing".into();
        let body = serde_json::to_vec(&serde_json::json!({ "alerts": alerts })).unwrap();
        let status = post_notification(&harness.router, &body, &[&signature(&body)]).await;
        assert_eq!(status, axum::http::StatusCode::ACCEPTED);
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let response = harness
            .client
            .list_findings(crate::proto::ListFindingsRequest::default())
            .await
            .unwrap()
            .into_inner();
        if response
            .findings
            .iter()
            .any(|row| row.hold_reason.as_deref() == Some("today's suggestions are used up"))
        {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "no finding held: {response:?}");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let (db, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let count: i64 = db
        .query_one("SELECT count(*) FROM sentinel_actions WHERE kind = 'open'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 1);
    assert_eq!(harness.mocks.github_writes(), []);
    harness.stop().await;
}

async fn send_alert(router: &axum::Router, alert: &serde_json::Value) {
    let body = serde_json::to_vec(&serde_json::json!({ "alerts": [alert] })).unwrap();
    assert_eq!(
        post_notification(router, &body, &[&signature(&body)]).await,
        axum::http::StatusCode::ACCEPTED
    );
}

async fn wait_for_webhook_sql(db: &tokio_postgres::Client, condition: &str) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if db.query_one(condition, &[]).await.unwrap().get::<_, bool>(0) {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for {condition}");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn grafana_webhook_resolving_one_instance_preserves_its_firing_sibling() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"
quiet_after_hours = 1
close_on_quiet = true

[[alert_probe]]
name = "alerts"
identity_labels = ["alertname"]
min_active_minutes = 0
"#;
    let alerts = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut polled: Vec<serde_json::Value> = serde_json::from_str(&alerts).unwrap();
    polled[0]["labels"]["instance"] = "first".into();
    let mut harness = SentinelHarness::start(config, serde_json::to_string(&polled).unwrap()).await;
    let (db, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let mut first = polled[0].clone();
    first["status"] = "firing".into();
    send_alert(&harness.router, &first).await;
    let fp = harness
        .client
        .list_findings(crate::proto::ListFindingsRequest::default())
        .await
        .unwrap()
        .into_inner()
        .findings[0]
        .fingerprint
        .clone();
    harness.press(&fp, crate::proto::SentinelActionKind::Open).await;
    harness.wait_for_state(&fp, crate::proto::SentinelFindingState::Open).await;
    let mut sibling = first.clone();
    sibling["labels"]["instance"] = "second".into();
    let past = harness.pool.now().get() - time::Duration::hours(3);
    sibling["startsAt"] = (past - time::Duration::minutes(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
        .into();
    sibling["endsAt"] = past.format(&time::format_description::well_known::Rfc3339).unwrap().into();
    sibling["status"] = "resolved".into();
    db.execute(
        "UPDATE sentinel_findings SET first_seen = NOW() - INTERVAL '5 hours',
         last_seen = NOW() - INTERVAL '4 hours' WHERE fingerprint = $1",
        &[&fp],
    )
    .await
    .unwrap();
    send_alert(&harness.router, &sibling).await;
    wait_for_webhook_sql(
        &db,
        "SELECT NOT EXISTS (
            SELECT FROM outbox WHERE address IN ('sentinel-webhook-triage', 'sentinel-github-write')
         )",
    )
    .await;
    let detail = harness
        .client
        .get_finding(crate::proto::GetFindingRequest { fingerprint: fp.clone() })
        .await
        .unwrap()
        .into_inner();
    let row = detail.finding.unwrap();
    assert_eq!(row.absent_sweeps, 0);
    assert_eq!(row.state, i32::from(crate::proto::SentinelFindingState::Open));
    assert_eq!(detail.sightings.len(), 2);
    assert!(harness.mocks.github_requests().iter().all(|req| req.method != "PATCH"));

    harness.mocks.set_alerts("[]".to_owned());
    db.execute(
        "UPDATE sentinel_findings SET last_seen = NOW() - INTERVAL '4 hours'
         WHERE fingerprint = $1",
        &[&fp],
    )
    .await
    .unwrap();
    first["endsAt"] = sibling["endsAt"].clone();
    first["status"] = "resolved".into();
    send_alert(&harness.router, &first).await;
    harness.press(&fp, crate::proto::SentinelActionKind::Quiet).await;
    harness.wait_for_state(&fp, crate::proto::SentinelFindingState::ClosedCompleted).await;
    sibling["status"] = "firing".into();
    send_alert(&harness.router, &sibling).await;
    wait_for_webhook_sql(
        &db,
        "SELECT NOT EXISTS (SELECT FROM outbox WHERE address = 'sentinel-webhook-triage')",
    )
    .await;
    let reopened: i64 = db
        .query_one("SELECT count(*) FROM sentinel_actions WHERE kind = 'reopen'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(reopened, 0);
    harness.stop().await;
}

#[tokio::test]
async fn grafana_webhook_counts_a_delivered_reopen_against_the_next_notification() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"
max_suggestions_per_day = 1

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let mut harness = SentinelHarness::start(config, "[]".to_owned()).await;
    let (db, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let mut alerts: Vec<serde_json::Value> = serde_json::from_str(&alerts_json(&[
        ("First", "db", "critical"),
        ("Second", "db", "critical"),
    ]))
    .unwrap();
    for alert in &mut alerts {
        alert["status"] = "firing".into();
    }
    let body = serde_json::to_vec(&serde_json::json!({"alerts": [alerts[0]]})).unwrap();
    let parsed = sentinel::webhook::parse(
        &body,
        &sentinel::config::parse(config).unwrap(),
        harness.pool.now().get(),
    )
    .unwrap();
    let finding = &parsed.findings()[0];
    let ago = (harness.pool.now().get() - time::Duration::days(3))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    harness.mocks.state.lock().unwrap().issues.push(MockGithubIssue {
        number: 17,
        html_url: "https://github.com/acme/ops/issues/17".to_owned(),
        body: sentinel::ledger::marker(finding.fingerprint(), finding.probe()),
        state: "closed".to_owned(),
        state_reason: Some("completed".to_owned()),
        created_at: ago.clone(),
        updated_at: ago,
    });
    send_alert(&harness.router, &alerts[0]).await;
    let fingerprint = finding.fingerprint().to_string();
    harness.press(&fingerprint, crate::proto::SentinelActionKind::Reopen).await;
    harness
        .wait_for_state(
            &finding.fingerprint().to_string(),
            crate::proto::SentinelFindingState::Open,
        )
        .await;
    send_alert(&harness.router, &alerts[1]).await;
    wait_for_webhook_sql(
        &db,
        "SELECT EXISTS (SELECT FROM sentinel_findings WHERE title = 'db: Second'
         AND hold_reason = 'today''s suggestions are used up')",
    )
    .await;
    assert!(
        harness
            .mocks
            .github_requests()
            .iter()
            .all(|req| req.method != "POST" || req.target != "/repos/acme/ops/issues")
    );
    harness.stop().await;
}

#[tokio::test]
async fn grafana_webhook_retries_its_plan_atomically_with_acknowledgement() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let harness = SentinelHarness::start(config, "[]".to_owned()).await;
    let (db, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    db.batch_execute(
        "CREATE FUNCTION refuse_ack() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'refusing triage acknowledgement'; END $$;
         CREATE TRIGGER refuse_ack BEFORE DELETE ON outbox FOR EACH ROW
         WHEN (OLD.address = 'sentinel-webhook-triage') EXECUTE FUNCTION refuse_ack()",
    )
    .await
    .unwrap();
    let mut alerts: Vec<serde_json::Value> =
        serde_json::from_str(&alerts_json(&[("Noise", "db", "info")])).unwrap();
    alerts[0]["status"] = "firing".into();
    send_alert(&harness.router, &alerts[0]).await;
    wait_for_webhook_sql(
        &db,
        "SELECT EXISTS (SELECT FROM outbox WHERE address = 'sentinel-webhook-triage'
         AND last_error IS NOT NULL)",
    )
    .await;
    let actions: i64 =
        db.query_one("SELECT count(*) FROM sentinel_actions", &[]).await.unwrap().get(0);
    assert_eq!(actions, 0);
    db.batch_execute(
        "DROP TRIGGER refuse_ack ON outbox;
         UPDATE outbox SET available_at = NOW() WHERE address = 'sentinel-webhook-triage'",
    )
    .await
    .unwrap();
    wait_for_webhook_sql(
        &db,
        "SELECT NOT EXISTS (SELECT FROM outbox WHERE address = 'sentinel-webhook-triage')",
    )
    .await;
    let actions: i64 = db
        .query_one("SELECT count(*) FROM sentinel_actions WHERE kind = 'hold'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(actions, 1);
    harness.stop().await;
}

#[tokio::test]
async fn grafana_webhook_retriages_an_alert_that_fired_during_a_quiet_write() {
    let config = r#"
[sentinel]
default_repo = "acme/ops"

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let mut harness = SentinelHarness::start(config, "[]".to_owned()).await;
    let mut alerts: Vec<serde_json::Value> =
        serde_json::from_str(&alerts_json(&[("DiskFull", "db", "critical")])).unwrap();
    alerts[0]["status"] = "firing".into();
    send_alert(&harness.router, &alerts[0]).await;
    let fp = harness
        .client
        .list_findings(crate::proto::ListFindingsRequest::default())
        .await
        .unwrap()
        .into_inner()
        .findings[0]
        .fingerprint
        .clone();
    harness.press(&fp, crate::proto::SentinelActionKind::Open).await;
    harness.wait_for_state(&fp, crate::proto::SentinelFindingState::Open).await;

    let (db, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let key = database::types::sentinel::SentinelFingerprint::parse(fp.clone()).unwrap();
    let issue = database::within(
        database::Budget::of(1),
        harness.pool.read(async move |conn| {
            Ok(database::queries::sentinel::get_finding(conn, &key)
                .await?
                .unwrap()
                .issue_ref()
                .unwrap())
        }),
    )
    .await
    .unwrap();
    for closed in [false, true] {
        let id: i64 = db
            .query_one(
                "INSERT INTO sentinel_actions (fingerprint, kind, status, payload_json, created_at)
                 VALUES ($1::text, 'quiet', 'enqueued', '{}', NOW()) RETURNING id",
                &[&fp],
            )
            .await
            .unwrap()
            .get(0);
        if closed {
            harness.mocks.set_issue_state(1, "closed", Some("completed"));
        }
        let id = database::types::SentinelActionId::try_from(id).unwrap();
        for attempt in 0..2 {
            database::within(
                database::Budget::of(1),
                features::sentinel::complete_github_quiet(&harness.pool, id, issue.clone(), closed),
            )
            .await
            .unwrap();
            if closed && attempt == 0 {
                harness.press(&fp, crate::proto::SentinelActionKind::Reopen).await;
            }
            let response =
                harness.wait_for_state(&fp, crate::proto::SentinelFindingState::Open).await;
            let finding = response.finding.unwrap();
            assert_eq!(finding.absent_sweeps, 0);
            assert!(finding.quiet_notified_at.is_none());
            assert_eq!(response.sightings.len(), 1);
        }
    }
    let reopened = harness
        .mocks
        .github_requests()
        .into_iter()
        .filter(|req| req.method == "PATCH" && req.body.contains("open"))
        .count();
    assert_eq!(reopened, 1);
    harness.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn target_streaks_use_the_project_ledger_and_share_the_sweep_budget() {
    let config = r#"
[sentinel]
default_repo = "acme/default"
max_suggestions_per_hour = 1

[[test_probe]]
name = "tests"
project = "sample"
consecutive_failures = 2

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let mut harness = SentinelHarness::start_at(config, "[]".to_owned(), mid_week()).await;
    let (db, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let now = harness.now().unix_timestamp();
    let at = format!("to_timestamp({now})");
    db.batch_execute(&format!(
        "INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
            installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
            allow_forks, default_labels, enabled, created_at, updated_at)
         VALUES (uuidv7(), 'sample', 'acme', 'ops', 1001, 42, 'main', 'private', false,
            '{{}}', false, '{{}}', true, {at}, {at});
         INSERT INTO targets (public_id, project_id, name, kind, cpu_millicores, memory_mib,
            default_duration_seconds, enabled, created_at, updated_at)
         SELECT uuidv7(), id, 'reader', 'fuzz', 1000, 512, 300, true, {at}, {at} FROM projects;
         INSERT INTO pairing_tokens (code_rule, token_sha256, labels, created_at, expires_at,
         consumed_at)
         VALUES ('any_run', decode(repeat('aa', 32), 'hex'), '{{ci}}', {at},
         {at} + interval '1 hour', {at});
         INSERT INTO workers (code_rule, name, paired_from_token_id, token_sha256, status, os, arch,
            cpu_cores, memory_mib, disk_free_mib, cap_nix, cap_nix_eval_jobs, cap_podman,
            cap_docker, labels, max_concurrency, paused, accepting_work,
            created_at, last_heartbeat_at)
         SELECT 'any_run', 'builder', id, decode(repeat('bb', 32), 'hex'), 'online', 'linux',
         'x86_64',
            4, 8192, 16384, true, true, true, false, '{{ci}}', 1, false, true,
            {at}, {at} FROM pairing_tokens;"
    ))
    .await
    .unwrap();
    for (index, state) in ["failed", "crashed", "failed", "failed", "failed"].iter().enumerate() {
        db.execute(
            "WITH run AS (
                INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha,
                    actor, state, version, created_at, started_at, finished_at, updated_at)
                SELECT uuidv7(), id, 'schedule', 'refs/heads/main', repeat('a', 40), 'acme',
                    'failed', 1, to_timestamp($2::bigint), to_timestamp($2::bigint),
                    to_timestamp($2::bigint), to_timestamp($2::bigint) FROM projects RETURNING id
             )
             INSERT INTO jobs (public_id, run_id, target_id, name, kind, depends_on,
                required_arch, required_labels, spec_json, state, attempt, max_attempts,
                worker_id, lease_id, summary_json, created_at, started_at, finished_at, updated_at)
             SELECT uuidv7(), run.id, targets.id, 'fuzz:reader', 'fuzz', '{}', 'x86_64',
                '{}', '{}', $1::text::job_state, 1, 1, workers.id, 1, '{}',
                to_timestamp($2::bigint), to_timestamp($2::bigint), to_timestamp($2::bigint),
                to_timestamp($2::bigint) FROM run, targets, workers",
            &[state, &now],
        )
        .await
        .unwrap();
        if index == 1 || index == 2 {
            db.execute(
                "INSERT INTO jobs (public_id, run_id, target_id, name, kind, depends_on,
                    required_arch, required_labels, spec_json, state, attempt, max_attempts,
                    worker_id, lease_id, summary_json, created_at, started_at, finished_at,
                    updated_at)
                 SELECT uuidv7(), run_id, target_id, 'retry', kind, depends_on, required_arch,
                    required_labels, spec_json, 'failed', 1, 1, worker_id, 1, '{}',
                    to_timestamp($1::bigint), to_timestamp($1::bigint), to_timestamp($1::bigint),
                    to_timestamp($1::bigint) FROM jobs ORDER BY id DESC LIMIT 1",
                &[&now],
            )
            .await
            .unwrap();
        }
        if index == 2 {
            db.execute(
                "INSERT INTO job_artifacts (public_id, job_id, kind, relative_path, size_bytes,
                    sha256, metadata_json, created_at, acknowledged_at)
                 SELECT uuidv7(), id, 'crash', 'crash-input', 1, decode(repeat('aa', 32), 'hex'),
                    '{}', to_timestamp($1::bigint), to_timestamp($1::bigint)
                 FROM jobs WHERE name = 'fuzz:reader'
                 ORDER BY id DESC LIMIT 1",
                &[&now],
            )
            .await
            .unwrap();
        }
        if index == 4 {
            harness.mocks.set_alerts(alerts_json(&[("DiskFull", "db", "critical")]));
        }
        let sweep =
            harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
        assert_eq!(sweep.probe_failures, 0);
        if index < 4 {
            assert_eq!(sweep.findings_observed, 0);
            continue;
        }
        assert_eq!(sweep.findings_observed, 2);
        let tally = sweep.tally.unwrap();
        assert_eq!((tally.opened, tally.held), (1, 1));
        let held = sweep
            .actions
            .iter()
            .find(|action| action.kind == i32::from(crate::proto::SentinelActionKind::Hold))
            .unwrap();
        let detail = harness
            .wait_for_state(&held.fingerprint, crate::proto::SentinelFindingState::Held)
            .await;
        let finding = detail.finding.unwrap();
        assert_eq!(finding.kind, i32::from(crate::proto::SentinelProbeKind::Failures));
        assert!(finding.title.contains("fuzz:reader"));
        harness.mocks.set_alerts("[]".to_owned());
        harness.advance(time::Duration::hours(2));
        let next =
            harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
        assert_eq!(next.findings_observed, 1);
        assert_eq!(next.tally.unwrap().opened, 1);
        harness.press(&held.fingerprint, crate::proto::SentinelActionKind::Open).await;
        let detail = harness
            .wait_for_state(&held.fingerprint, crate::proto::SentinelFindingState::Open)
            .await;
        assert_eq!(detail.finding.unwrap().issue_repo.as_deref(), Some("acme/ops"));
    }
    assert!(
        harness
            .mocks
            .github_requests()
            .iter()
            .any(|request| request.target.starts_with("/repos/acme/ops/issues?"))
    );
    for update in [
        "UPDATE sentinel_findings SET issue_repo = 'acme/default' WHERE kind = 'failures'",
        "UPDATE sentinel_findings SET kind = 'mutants' WHERE kind = 'failures'",
    ] {
        let error = db.execute(update, &[]).await.unwrap_err();
        assert_eq!(error.as_db_error().unwrap().constraint(), Some("sentinel_test_evidence"));
    }
    let later = harness.now().unix_timestamp();
    db.execute(
        "INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch,
            required_labels, spec_json, state, attempt, max_attempts, worker_id, lease_id,
            summary_json, created_at, started_at, finished_at, updated_at)
         SELECT uuidv7(), run_id, 'mutation:lost', 'mutation', '{}', required_arch, '{}', '{}',
            'succeeded', 1, 1, worker_id, 1, '{}', to_timestamp($1::bigint),
            to_timestamp($1::bigint), to_timestamp($1::bigint), to_timestamp($1::bigint)
         FROM jobs ORDER BY id DESC LIMIT 1",
        &[&later],
    )
    .await
    .unwrap();
    let partial =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(partial.probe_failures, 1);
    assert_eq!(partial.findings_observed, 1);
    db.execute("UPDATE targets SET enabled = false", &[]).await.unwrap();
    let absent =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(absent.probe_failures, 1);
    assert_eq!(absent.findings_observed, 0);
    let row = db
        .query_one("SELECT absent_sweeps FROM sentinel_findings WHERE kind = 'failures'", &[])
        .await
        .unwrap();
    assert_eq!(row.get::<_, i32>(0), 0);
    harness.stop().await;
}

pub(super) fn with_admin_bearer<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    let header = format!("{}{token}", handlers::grpc::admin::BEARER).parse().unwrap();
    request.metadata_mut().insert("authorization", header);
    request
}

pub(super) async fn mint_full_admin_token(pool: &database::Pool) -> String {
    let hasher = password::Hasher::new(std::num::NonZeroU8::MIN);
    let cipher = seal::testing::cipher();
    let indexes = blind_index::testing::indexes();
    let email = features::admins::Email::try_from("obs-admin@example.com".to_owned()).unwrap();
    let features::admins::PrepareOutcome::Prepared(prepared) = database::within(
        database::Budget::of(1),
        features::admins::prepare(pool, &hasher, &cipher, &indexes, &email),
    )
    .await
    .unwrap() else {
        panic!("expected prepared admin");
    };
    let issued_text = prepared.password().expose().to_owned();
    let host = database::queries::admin_users::Host::try_from("sentinel-test".to_owned()).unwrap();
    let created =
        database::within(database::Budget::of(1), features::admins::create(pool, prepared, &host))
            .await
            .unwrap();
    assert!(matches!(created, features::admins::CreateOutcome::Created(_)));

    let client_address = database::queries::admin_user_auth_attempts::ClientAddress::from(
        std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
    );
    let issued_pw = password::Password::try_from(issued_text.clone()).unwrap();
    let features::admin_sessions::SignInOutcome::SignedIn(signed_in) = database::within(
        database::Budget::of(2),
        features::admin_sessions::sign_in(
            pool,
            &hasher,
            &cipher,
            &indexes,
            &email,
            issued_pw,
            features::admin_totp::Offered::Nothing,
            client_address,
        ),
    )
    .await
    .unwrap() else {
        panic!("expected sign-in");
    };
    let chosen =
        password::Password::chosen("correct horse battery staple observability".to_owned())
            .unwrap();
    let current = password::Password::try_from(issued_text).unwrap();
    let changed = database::within(
        database::Budget::of(2),
        features::admin_sessions::change_password(
            pool,
            &hasher,
            &cipher,
            &indexes,
            &signed_in.token,
            current,
            features::admin_totp::Offered::Nothing,
            chosen,
            client_address,
        ),
    )
    .await
    .unwrap();
    assert!(matches!(changed, features::admin_sessions::ChangePasswordOutcome::Changed));
    signed_in.token.to_text().to_string()
}

#[tokio::test]
async fn db_project_observability_probes_sweep_and_audit_grpc_writes() {
    let config = r#"
[sentinel]
default_repo = "acme/default"
grafana_url = "https://grafana.example"

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;
    let mut harness = SentinelHarness::start(config, "[]".to_owned()).await;
    let (db, connection) =
        tokio_postgres::connect(harness.test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);

    database::within(
        database::Budget::of(1),
        harness.pool.write(async |conn| {
            let outcome = database::queries::projects::upsert_project(
                conn,
                &database::queries::projects::UpsertProject {
                    slug: "ops".parse().unwrap(),
                    github_owner: "acme".parse().unwrap(),
                    github_repo: "ops".parse().unwrap(),
                    github_repo_id: database::types::PositiveBigint::try_from(4201).unwrap(),
                    installation_id: database::types::PositiveBigint::try_from(9001).unwrap(),
                    default_branch: database::types::NonEmptyText::try_from("main".to_owned())
                        .unwrap(),
                    visibility: database::types::ProjectVisibility::Public,
                    trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                    default_labels: Vec::new(),
                    config_override_toml: None,
                    enabled: true,
                },
            )
            .await?;
            assert!(matches!(
                outcome,
                database::queries::projects::UpsertProjectOutcome::Upserted(_)
            ));
            Ok(())
        }),
    )
    .await
    .unwrap();

    let unauth = harness
        .observability_client
        .set_observability(crate::proto::SetObservabilityRequest {
            lookup: Some(crate::proto::set_observability_request::Lookup::ProjectSlug(
                "ops".to_owned(),
            )),
            namespace: "ops-prod".to_owned(),
            service_names: vec!["ops-api".to_owned()],
            loki_selector: None,
            tempo_service: Some("ops-api".to_owned()),
            enabled: true,
        })
        .await
        .unwrap_err();
    assert_eq!(unauth.code(), tonic::Code::Unauthenticated);

    let admin_token = mint_full_admin_token(&harness.pool).await;

    let scope_reply = harness
        .observability_client
        .set_observability(with_admin_bearer(
            crate::proto::SetObservabilityRequest {
                lookup: Some(crate::proto::set_observability_request::Lookup::ProjectSlug(
                    "ops".to_owned(),
                )),
                namespace: "ops-prod".to_owned(),
                service_names: vec!["ops-api".to_owned()],
                loki_selector: None,
                tempo_service: Some("ops-api".to_owned()),
                enabled: true,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .observability
        .unwrap();
    assert_eq!(
        scope_reply.effective_loki_selector,
        r#"{namespace="ops-prod", service_name="ops-api"}"#
    );

    let feeds = harness.connect_grafana(&admin_token).await;
    assert_eq!(feeds.keys().collect::<Vec<_>>(), ["loki", "mimir", "tempo"]);

    let metric_probe = harness
        .observability_client
        .upsert_probe(with_admin_bearer(
            crate::proto::UpsertProbeRequest {
                lookup: Some(crate::proto::upsert_probe_request::Lookup::ProjectSlug(
                    "ops".to_owned(),
                )),
                probe_public_id: None,
                name: "ops-5xx".to_owned(),
                kind: i32::from(crate::proto::ProjectProbeKind::Metrics),
                feed_public_id: feeds["mimir"].clone(),
                query: "sum(rate(http_5xx[5m]))".to_owned(),
                threshold: Some(crate::proto::ProbeThreshold {
                    comparator: i32::from(crate::proto::ProbeThresholdComparator::Gt),
                    value: 0.05,
                }),
                window_seconds: 900,
                severity: i32::from(crate::proto::ProjectProbeSeverity::High),
                enabled: true,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .probe
        .unwrap();

    let trace_probe = harness
        .observability_client
        .upsert_probe(with_admin_bearer(
            crate::proto::UpsertProbeRequest {
                lookup: Some(crate::proto::upsert_probe_request::Lookup::ProjectSlug(
                    "ops".to_owned(),
                )),
                probe_public_id: None,
                name: "ops-trace-errors".to_owned(),
                kind: i32::from(crate::proto::ProjectProbeKind::Traces),
                feed_public_id: feeds["tempo"].clone(),
                query: "{ status = error }".to_owned(),
                threshold: Some(crate::proto::ProbeThreshold {
                    comparator: i32::from(crate::proto::ProbeThresholdComparator::Gte),
                    value: 1.0,
                }),
                window_seconds: 900,
                severity: i32::from(crate::proto::ProjectProbeSeverity::Critical),
                enabled: true,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .probe
        .unwrap();

    let fetched = harness
        .observability_client
        .get_observability(crate::proto::GetObservabilityRequest {
            lookup: Some(crate::proto::get_observability_request::Lookup::ProjectSlug(
                "ops".to_owned(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(fetched.observability.is_some());
    assert_eq!(fetched.probes.len(), 2);
    let mut read_from: Vec<(String, String)> = fetched
        .probes
        .iter()
        .map(|probe| probe.feed.as_ref().unwrap())
        .map(|feed| (feed.data_source_name.clone(), feed.uid.clone()))
        .collect();
    read_from.sort();
    let homelab = |uid: &str| ("homelab".to_owned(), uid.to_owned());
    assert_eq!(read_from, [homelab("mimir"), homelab("tempo")]);

    let audit_count: i64 = db
        .query_one(
            "SELECT count(*) FROM admin_logs \
             WHERE method LIKE '/garimpo.v1.ObservabilityService/%'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(audit_count, 4);

    harness.mocks.set_mimir(
        serde_json::json!({
            "status": "success",
            "data": {
                "resultType": "vector",
                "result": [
                    {
                        "metric": { "service_name": "ops-api" },
                        "value": [1_765_000_000, "0.42"]
                    }
                ]
            }
        })
        .to_string(),
    );
    harness.mocks.set_tempo(
        serde_json::json!({
            "traces": [
                {
                    "traceID": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "rootServiceName": "ops-api",
                    "rootTraceName": "POST /orders",
                    "durationMs": 420
                },
                {
                    "traceID": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                    "rootServiceName": "ops-api",
                    "rootTraceName": "POST /orders",
                    "durationMs": 610
                }
            ]
        })
        .to_string(),
    );

    let sweep =
        harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap().into_inner();
    assert_eq!(sweep.probe_failures, 0);
    assert_eq!(sweep.findings_observed, 2);
    assert_eq!(sweep.tally.unwrap().opened, 2);

    let mut seen_kinds = std::collections::BTreeSet::new();
    for action in &sweep.actions {
        harness.press(&action.fingerprint, crate::proto::SentinelActionKind::Open).await;
        let detail = harness
            .wait_for_state(&action.fingerprint, crate::proto::SentinelFindingState::Open)
            .await;
        let finding = detail.finding.unwrap();
        assert_eq!(finding.issue_repo.as_deref(), Some("acme/ops"));
        seen_kinds.insert(finding.kind);
    }
    assert!(seen_kinds.contains(&i32::from(crate::proto::SentinelProbeKind::Metric)));
    assert!(seen_kinds.contains(&i32::from(crate::proto::SentinelProbeKind::Traces)));
    assert!(
        !harness
            .mocks
            .github_requests()
            .iter()
            .any(|req| req.method == "POST" && req.target == "/repos/acme/default/issues")
    );

    let toggled = harness
        .observability_client
        .set_probe_enabled(with_admin_bearer(
            crate::proto::SetProbeEnabledRequest {
                probe_public_id: metric_probe.public_id.clone(),
                switch: Some(crate::proto::set_probe_enabled_request::Switch::Off(())),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .probe
        .unwrap();
    assert!(!toggled.enabled);

    let deleted = harness
        .observability_client
        .delete_probe(with_admin_bearer(
            crate::proto::DeleteProbeRequest { probe_public_id: trace_probe.public_id.clone() },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .probe
        .unwrap();
    assert_eq!(deleted.public_id, trace_probe.public_id);

    let after = harness
        .observability_client
        .get_observability(crate::proto::GetObservabilityRequest {
            lookup: Some(crate::proto::get_observability_request::Lookup::ProjectSlug(
                "ops".to_owned(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(after.probes.len(), 1);
    assert!(!after.probes[0].enabled);

    harness.stop().await;
}

const ONE_ALERT_CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"
default_visibility = "private"
quiet_after_hours = 1

[[alert_probe]]
name = "alerts"
min_active_minutes = 0
"#;

#[tokio::test]
async fn pausing_stops_sweeps_filings_and_queued_writes_until_someone_resumes() {
    let alerts = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness = SentinelHarness::start(ONE_ALERT_CONFIG, alerts).await;
    let fp = harness.sweep().await.actions[0].fingerprint.clone();
    let before = harness.status().await;
    assert_eq!(before.pause, None);
    assert_eq!(before.waiting, 1);
    assert!(before.swept_at.is_some());
    let budget = before.budget.unwrap();
    assert_eq!((budget.suggested_last_hour, budget.max_per_hour), (1, 5));
    assert_eq!((budget.suggested_last_day, budget.max_per_day), (1, 20));

    let reason = database::types::NonEmptyText::try_from("too noisy".to_owned()).unwrap();
    let paused = features::sentinel::suggestions::pause(&harness.pool, reason);
    assert!(database::within(database::Budget::of(1), paused).await.unwrap().paused());
    let refused = harness.file(&fp, None).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    let pause = harness.status().await.pause.unwrap();
    assert_eq!(pause.reason, "too noisy");
    let refused = harness.client.sweep_now(crate::proto::SweepNowRequest {}).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::FailedPrecondition);
    assert!(matches!(
        Box::pin(harness.sweep_on_schedule()).await,
        Err(features::sentinel::SweepError::Paused)
    ));
    let mut alert: serde_json::Value =
        serde_json::from_str::<Vec<_>>(&alerts_json(&[("Second", "db", "critical")]))
            .unwrap()
            .remove(0);
    alert["status"] = "firing".into();
    send_alert(&harness.router, &alert).await;
    let db = harness.sql().await;
    wait_for_webhook_sql(
        &db,
        "SELECT NOT EXISTS (SELECT FROM outbox WHERE address = 'sentinel-webhook-triage')",
    )
    .await;
    assert_eq!(harness.status().await.waiting, 1);

    let resumed = features::sentinel::suggestions::resume(&harness.pool);
    let control = database::within(database::Budget::of(1), resumed).await.unwrap();
    assert!(!control.paused());
    harness.press(&fp, crate::proto::SentinelActionKind::Open).await;
    harness.wait_for_state(&fp, crate::proto::SentinelFindingState::Open).await;
    harness.stop().await;
}

#[tokio::test]
async fn a_write_that_was_queued_before_a_pause_is_not_delivered() {
    let alerts = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness = SentinelHarness::start(ONE_ALERT_CONFIG, alerts).await;
    let fp = harness.sweep().await.actions[0].fingerprint.clone();
    let db = harness.sql().await;
    db.batch_execute(
        "CREATE FUNCTION pause_sentinel() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            UPDATE sentinel_control SET paused_at = NOW(), pause_reason = 'pressed too soon';
            RETURN NEW;
         END $$;
         CREATE TRIGGER pause_sentinel AFTER INSERT ON outbox FOR EACH ROW
         WHEN (NEW.address = 'sentinel-github-write') EXECUTE FUNCTION pause_sentinel()",
    )
    .await
    .unwrap();
    let id = harness.press(&fp, crate::proto::SentinelActionKind::Open).await;
    wait_for_webhook_sql(
        &db,
        "SELECT EXISTS (SELECT FROM sentinel_actions WHERE status = 'failed'
         AND error_message = 'Sentinel was paused before delivery')",
    )
    .await;
    assert_eq!(
        harness.filing(&fp, Some(id)).await,
        crate::proto::get_filing_status_response::Filing::Failed(())
    );
    assert_eq!(harness.mocks.github_writes(), []);
    harness.stop().await;
}

#[tokio::test]
async fn text_for_a_private_repository_is_not_sent_once_the_repository_is_public() {
    let alerts = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness = SentinelHarness::start(ONE_ALERT_CONFIG, alerts).await;
    let fp = harness.sweep().await.actions[0].fingerprint.clone();
    harness.mocks.state.lock().unwrap().ops_is_public = true;
    harness.press(&fp, crate::proto::SentinelActionKind::Open).await;
    let db = harness.sql().await;
    wait_for_webhook_sql(
        &db,
        "SELECT EXISTS (SELECT FROM sentinel_actions WHERE status = 'failed'
         AND error_message LIKE 'acme/ops is public%')",
    )
    .await;
    assert_eq!(harness.mocks.github_writes(), []);
    harness.stop().await;
}

#[tokio::test]
async fn a_snooze_withdraws_the_suggestion_and_holds_the_finding_until_it_ends() {
    let alerts = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness = SentinelHarness::start(ONE_ALERT_CONFIG, alerts).await;
    let fp = harness.sweep().await.actions[0].fingerprint.clone();
    let suggestion = harness.suggestion(&fp, crate::proto::SentinelActionKind::Open).await;
    let snooze = |hours: u32| crate::proto::SnoozeRequest { fingerprint: fp.clone(), hours };
    for hours in [0, 90 * 24 + 1, u32::MAX] {
        let error = harness.client.snooze(snooze(hours)).await.unwrap_err();
        assert_eq!(error.code(), tonic::Code::InvalidArgument);
    }
    let snoozed = harness.client.snooze(snooze(24)).await.unwrap().into_inner();
    assert!(snoozed.finding.unwrap().snoozed_until.is_some());
    let action = snoozed.action.unwrap();
    assert_eq!(action.kind, i32::from(crate::proto::SentinelActionKind::Snooze));
    let detail = harness.detail(&fp).await;
    assert_eq!(detail.suggestion, None);
    let withdrawn = detail.actions.iter().find(|action| action.id == suggestion.id).unwrap();
    assert_eq!(withdrawn.status, i32::from(crate::proto::SentinelActionStatus::Withdrawn));
    let late = harness.file(&fp, Some(suggestion.digest)).await.unwrap_err();
    assert_eq!(late.code(), tonic::Code::Aborted);

    let held = harness.sweep().await.tally.unwrap();
    assert_eq!((held.held, held.opened, held.waiting), (1, 0, 0));
    let reason = harness.detail(&fp).await.finding.unwrap().hold_reason.unwrap();
    assert!(reason.starts_with("snoozed until"), "{reason}");

    let db = harness.sql().await;
    db.execute("UPDATE sentinel_findings SET snoozed_until = NOW() - INTERVAL '1 minute'", &[])
        .await
        .unwrap();
    assert_eq!(harness.sweep().await.tally.unwrap().opened, 1);
    assert_eq!(harness.mocks.github_writes(), []);
    harness.stop().await;
}

#[tokio::test]
async fn a_suggestion_is_withdrawn_when_its_finding_stops_before_anyone_acts() {
    let alerts = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness = SentinelHarness::start(ONE_ALERT_CONFIG, alerts).await;
    let fp = harness.sweep().await.actions[0].fingerprint.clone();
    harness.suggestion(&fp, crate::proto::SentinelActionKind::Open).await;
    harness.mocks.set_alerts("[]".to_owned());
    harness.sweep().await;
    assert!(harness.detail(&fp).await.suggestion.is_some());
    let db = harness.sql().await;
    db.execute(
        "UPDATE sentinel_findings SET first_seen = NOW() - INTERVAL '3 hours',
         last_seen = NOW() - INTERVAL '2 hours'",
        &[],
    )
    .await
    .unwrap();
    harness.sweep().await;
    assert_eq!(harness.detail(&fp).await.suggestion, None);
    assert_eq!(harness.status().await.waiting, 0);
    assert_eq!(harness.mocks.github_writes(), []);
    harness.stop().await;
}

#[tokio::test]
async fn scheduled_sweeps_read_the_slow_signals_once_an_hour() {
    let mut harness = SentinelHarness::start(ONE_ALERT_CONFIG, "[]".to_owned()).await;
    assert!(Box::pin(harness.sweep_on_schedule()).await.unwrap().slow);
    assert!(!Box::pin(harness.sweep_on_schedule()).await.unwrap().slow);
    harness.sweep().await;
    let db = harness.sql().await;
    db.execute("UPDATE sentinel_control SET slow_swept_at = NOW() - INTERVAL '1 hour'", &[])
        .await
        .unwrap();
    assert!(Box::pin(harness.sweep_on_schedule()).await.unwrap().slow);
    harness.stop().await;
}

#[tokio::test]
async fn a_suggestion_that_was_rewritten_is_not_filed_by_someone_who_read_the_old_text() {
    let alerts = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness = SentinelHarness::start(ONE_ALERT_CONFIG, alerts).await;
    let fp = harness.sweep().await.actions[0].fingerprint.clone();
    let read = harness.suggestion(&fp, crate::proto::SentinelActionKind::Open).await;
    assert!(read.labels.contains(&"sentinel:critical".to_owned()), "{:?}", read.labels);

    harness.mocks.set_alerts(alerts_json(&[("DiskFull", "db", "warning")]));
    assert_eq!(harness.sweep().await.tally.unwrap().waiting, 1);
    let rewritten = harness.suggestion(&fp, crate::proto::SentinelActionKind::Open).await;
    assert_eq!(rewritten.id, read.id);
    assert!(rewritten.labels.contains(&"sentinel:warning".to_owned()), "{:?}", rewritten.labels);
    let stale = harness.file(&fp, Some(read.digest)).await.unwrap_err();
    assert_eq!(stale.code(), tonic::Code::Aborted);
    assert_eq!(harness.mocks.github_writes(), []);

    harness.press(&fp, crate::proto::SentinelActionKind::Open).await;
    harness.wait_for_state(&fp, crate::proto::SentinelFindingState::Open).await;
    harness.stop().await;
}

#[tokio::test]
async fn a_quiet_suggestion_is_refused_once_the_finding_was_active_again() {
    let alerts = alerts_json(&[("DiskFull", "db", "critical")]);
    let mut harness = SentinelHarness::start(ONE_ALERT_CONFIG, alerts).await;
    let fp = harness.sweep().await.actions[0].fingerprint.clone();
    harness.press(&fp, crate::proto::SentinelActionKind::Open).await;
    harness.wait_for_state(&fp, crate::proto::SentinelFindingState::Open).await;
    harness.mocks.set_alerts("[]".to_owned());
    let db = harness.sql().await;
    db.execute(
        "UPDATE sentinel_findings SET first_seen = NOW() - INTERVAL '3 hours',
         last_seen = NOW() - INTERVAL '2 hours'",
        &[],
    )
    .await
    .unwrap();
    harness.sweep().await;
    let quiet = harness.suggestion(&fp, crate::proto::SentinelActionKind::Quiet).await;
    let writes = harness.mocks.github_writes();
    db.execute("UPDATE sentinel_findings SET last_seen = NOW() - INTERVAL '5 minutes'", &[])
        .await
        .unwrap();
    let refused = harness.file(&fp, Some(quiet.digest)).await.unwrap_err();
    assert_eq!(refused.code(), tonic::Code::Aborted);
    assert_eq!(harness.detail(&fp).await.suggestion, None);
    assert_eq!(harness.mocks.github_writes(), writes);
    harness.stop().await;
}
