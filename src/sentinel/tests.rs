use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

#[derive(Debug, Clone)]
struct Recorded {
    method: String,
    target: String,
    authorization: Option<String>,
    api_key: Option<String>,
    anthropic_version: Option<String>,
    body: String,
}

type Route = fn(&str, &str, &str) -> (u16, String);

struct Fake {
    url: String,
    seen: std::sync::Arc<std::sync::Mutex<Vec<Recorded>>>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fake {
    async fn start(route: Route) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = std::sync::Arc::clone(&seen);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let log = std::sync::Arc::clone(&log);
                tokio::spawn(async move {
                    let recorded = read_request(&mut stream).await;
                    let (status, body) = route(&recorded.method, &recorded.target, &recorded.body);
                    log.lock().unwrap().push(recorded);
                    let response = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n\
                         content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(response.as_bytes()).await.unwrap();
                    stream.shutdown().await.unwrap();
                });
            }
        });
        Self { url: format!("http://{address}"), seen, server }
    }

    fn seen(&self) -> Vec<Recorded> {
        self.seen.lock().unwrap().clone()
    }
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> Recorded {
    let mut bytes = Vec::new();
    let mut byte = [0_u8; 1];
    while !bytes.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        bytes.push(byte[0]);
    }
    let head = String::from_utf8(bytes).unwrap();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap().split(' ');
    let (method, target) = (first.next().unwrap().to_owned(), first.next().unwrap().to_owned());
    let mut length = 0_usize;
    let mut authorization = None;
    let mut api_key = None;
    let mut anthropic_version = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap(),
            "authorization" => authorization = Some(value.trim().to_owned()),
            "x-api-key" => api_key = Some(value.trim().to_owned()),
            "anthropic-version" => anthropic_version = Some(value.trim().to_owned()),
            _ => {},
        }
    }
    let mut body = vec![0_u8; length];
    stream.read_exact(&mut body).await.unwrap();
    Recorded {
        method,
        target,
        authorization,
        api_key,
        anthropic_version,
        body: String::from_utf8(body).unwrap(),
    }
}

const CONFIG: &str = r#"
[sentinel]
default_repo = "lorenzolfm/homelab"
grafana_url = "https://grafana.lorenzo.sh"
max_opened_per_sweep = 2

[[route]]
subjects = ["garimpo*"]
repo = "lorenzolfm/garimpo"

[[metric_probe]]
name = "stuck"
datasource_uid = "mimir"
promql = 'kube_pod_container_status_waiting_reason > 0'
op = ">"
threshold = 0
identity_labels = ["container", "reason"]
subject_label = "container"
title = "stuck in {reason}"

[[log_probe]]
name = "errors"
datasource_uid = "loki"
selector = '{namespace="default"}'

[[alert_probe]]
name = "alerts"
"#;

const LOGIN: &str = "lorenzolfm";

fn vector(series: &[(&str, &str, &str)]) -> String {
    let result: Vec<serde_json::Value> = series
        .iter()
        .map(|(label, value, count)| {
            serde_json::json!({"metric": {*label: *value, "reason": "ImagePullBackOff"},
                               "value": [1, *count]})
        })
        .collect();
    serde_json::json!({"status": "success", "data": {"resultType": "vector", "result": result}})
        .to_string()
}

fn homelab(method: &str, target: &str, body: &str) -> (u16, String) {
    let path = target.split('?').next().unwrap_or_default();
    match (method, path) {
        ("GET", "/api/datasources/proxy/uid/mimir/api/v1/query") => {
            (200, vector(&[("container", "garimpo-web", "1")]))
        },
        ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query") => {
            if target.contains("offset") {
                (200, vector(&[]))
            } else {
                (200, vector(&[("service_name", "atlas", "26")]))
            }
        },
        ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query_range") => (
            200,
            serde_json::json!({"status": "success", "data": {"resultType": "streams",
                "result": [{"stream": {}, "values": [
                    ["2", "ERROR Database error: Connection pool timed out"],
                    ["1", "ERROR Database error: Connection pool timed out"]]}]}})
            .to_string(),
        ),
        ("GET", "/api/alertmanager/grafana/api/v2/alerts") => (
            200,
            serde_json::json!([{"labels": {"alertname": "Raspberry Pi is under-voltage",
                                            "severity": "warning"},
                                "annotations": {"summary": "A Pi is under-voltage."},
                                "startsAt": "2026-12-12T20:00:00Z",
                                "status": {"state": "active"}}])
            .to_string(),
        ),
        ("GET", "/user") => (200, format!(r#"{{"login":"{LOGIN}"}}"#)),
        ("GET", "/repos/lorenzolfm/homelab/issues" | "/repos/lorenzolfm/garimpo/issues") => {
            (200, "[]".to_owned())
        },
        ("POST", "/repos/lorenzolfm/homelab/issues" | "/repos/lorenzolfm/garimpo/issues") => {
            let sent: serde_json::Value = serde_json::from_str(body).unwrap();
            assert!(sent["labels"].as_array().unwrap().iter().any(|label| label == "sentinel"));
            let repo = path.trim_start_matches("/repos/").trim_end_matches("/issues");
            (201, format!(r#"{{"number":7,"html_url":"https://github.com/{repo}/issues/7"}}"#))
        },
        ("PATCH", "/repos/lorenzolfm/homelab/issues/9") => {
            let sent: serde_json::Value = serde_json::from_str(body).unwrap();
            assert_eq!(sent, serde_json::json!({"state": "open"}));
            (200, "{}".to_owned())
        },
        ("POST", "/repos/lorenzolfm/homelab/issues/9/comments") => {
            let sent: serde_json::Value = serde_json::from_str(body).unwrap();
            assert!(!sent["body"].as_str().unwrap().contains("garimpo-sentinel:v1"));
            (
                201,
                r#"{"html_url":"https://github.com/lorenzolfm/homelab/issues/9#issuecomment-1"}"#
                    .to_owned(),
            )
        },
        _ => (404, format!(r#"{{"message":"no route for {method} {path}"}}"#)),
    }
}

fn atlas_issue(state: &str, state_reason: Option<&str>, updated_at: &str) -> String {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let probe = &config.log_probes()[0];
    let subject = sentinel::finding::Subject::from_label(Some("atlas"));
    let fingerprint = sentinel::fingerprint::Fingerprint::of(
        sentinel::finding::ProbeKind::Logs,
        probe.name(),
        &subject,
        &[],
    );
    let body =
        format!("atlas logs errors\n\n{}", sentinel::ledger::marker(fingerprint, probe.name()));
    serde_json::json!([{"number": 9, "html_url": "https://github.com/lorenzolfm/homelab/issues/9",
        "body": body, "user": {"login": LOGIN}, "labels": [{"name": "sentinel"}],
        "state": state, "state_reason": state_reason,
        "created_at": "2026-12-01T00:00:00Z", "updated_at": updated_at}])
    .to_string()
}

fn with_homelab_ledger(
    method: &str,
    target: &str,
    body: &str,
    ledger: fn() -> String,
) -> (u16, String) {
    if method == "GET" && target.starts_with("/repos/lorenzolfm/homelab/issues?") {
        return (200, ledger());
    }
    if target.starts_with("/api/alertmanager/") {
        return (200, "[]".to_owned());
    }
    if target.contains("/uid/mimir/") {
        return (200, vector(&[]));
    }
    homelab(method, target, body)
}

fn writes(fake: &Fake) -> Vec<(String, String)> {
    fake.seen()
        .into_iter()
        .filter(|seen| seen.method != "GET")
        .map(|seen| (seen.method, seen.target))
        .collect()
}

fn client(url: &str, accept: &'static str) -> crate::sentinel::http::Client {
    crate::sentinel::http::Client::new(
        crate::sentinel::http::parse_endpoint(url).unwrap(),
        None,
        crate::sentinel::http::Token::new("s3cret-token").unwrap(),
        accept,
    )
    .unwrap()
}

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

async fn run(fake: &Fake, act: bool) -> (Result<crate::sentinel::sweep::Outcome, String>, String) {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let grafana = crate::sentinel::grafana::Grafana::new(client(&fake.url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: None,
        mcp: None,
        model: None,
    };
    let mut budget = sentinel::explain::CallBudget::new(config.policy().max_model_calls_per_day());
    let mut out = Vec::new();
    let options = crate::sentinel::sweep::Options { act, bodies: false };
    let outcome =
        crate::sentinel::sweep::sweep(&config, &clients, &mut budget, now(), options, &mut out)
            .await
            .map_err(|error| error.to_string());
    (outcome, String::from_utf8(out).unwrap())
}

#[test]
fn endpoints_parse_scheme_host_port_and_base_path() {
    let parse = crate::sentinel::http::parse_endpoint;
    let grafana = parse("https://grafana.lorenzo.sh/").unwrap();
    assert_eq!(grafana.connect_authority(), "grafana.lorenzo.sh:443");
    assert_eq!(grafana.host_header(), "grafana.lorenzo.sh");
    let local = parse("http://127.0.0.1:3000/grafana/").unwrap();
    assert_eq!(local.connect_authority(), "127.0.0.1:3000");
    assert_eq!(local.host_header(), "127.0.0.1:3000");
    for bad in [
        "grafana.lorenzo.sh",
        "ftp://x",
        "https://",
        "https://user:pass@x",
        "https://x?q=1",
        "https://x:0",
        "https://x:99999",
        "https://x\\y",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn tokens_never_print_and_refuse_whitespace() {
    let token = crate::sentinel::http::Token::new("ghp_abc").unwrap();
    assert_eq!(format!("{token:?}"), "Token([REDACTED])");
    assert!(crate::sentinel::http::Token::new("").is_err());
    assert!(crate::sentinel::http::Token::new("a b").is_err());
    assert!(crate::sentinel::http::Token::new("a\nb").is_err());
    assert!(crate::sentinel::http::Token::new("é").is_err());
    assert!(
        crate::sentinel::http::Token::new(
            &"a".repeat(crate::sentinel::http::TOKEN_FILE_BYTES_MAX + 1)
        )
        .is_err()
    );
}

#[tokio::test]
async fn grafana_queries_go_through_the_datasource_proxy_with_the_token() {
    let fake = Fake::start(homelab).await;
    let grafana = crate::sentinel::grafana::Grafana::new(client(&fake.url, "application/json"));
    let config = sentinel::config::parse(CONFIG).unwrap();
    let probe = &config.metric_probes()[0];
    let samples =
        grafana.prometheus_instant(probe.datasource_uid(), "up == 0", now()).await.unwrap();
    assert_eq!(samples[0].label("container"), Some("garimpo-web"));
    let seen = fake.seen();
    assert_eq!(
        seen[0].target,
        "/api/datasources/proxy/uid/mimir/api/v1/query?query=up%20%3D%3D%200\
         &time=2026-12-13T00%3A40%3A00Z"
    );
    assert_eq!(seen[0].authorization.as_deref(), Some("Bearer s3cret-token"));
}

#[tokio::test]
async fn a_failed_request_reports_its_status_and_an_excerpt() {
    let fake = Fake::start(|_, _, _| (403, r#"{"message":"Bad credentials"}"#.to_owned())).await;
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let error = github.login().await.unwrap_err().to_string();
    assert_eq!(error, r#"github: /user: 403 Forbidden: {"message":"Bad credentials"}"#);
}

#[tokio::test]
async fn the_ledger_pages_until_a_short_page_and_keeps_only_its_own_issues() {
    fn route(_: &str, target: &str, _: &str) -> (u16, String) {
        let marker = "<!-- garimpo-sentinel:v1 fingerprint=0123456789abcdef probe=stuck -->";
        let issue = |number: usize, login: &str, body: &str| {
            serde_json::json!({"number": number, "html_url": format!("https://x/{number}"),
                "body": body, "user": {"login": login}, "labels": [{"name": "sentinel"}],
                "state": "closed", "state_reason": "not_planned",
                "created_at": "2026-12-12T00:00:00Z", "updated_at": "2026-12-12T00:00:00Z"})
        };
        let page: Vec<serde_json::Value> = if target.ends_with("&page=1") {
            (0..100).map(|number| issue(number, "someone", marker)).collect()
        } else {
            vec![issue(100, LOGIN, marker), issue(101, LOGIN, "no marker")]
        };
        (200, serde_json::Value::Array(page).to_string())
    }
    let fake = Fake::start(route).await;
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let repo = sentinel::config::Repo::parse("lorenzolfm/homelab").unwrap();
    let (entries, skips) = github.ledger(&repo, LOGIN).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].number(), 100);
    assert_eq!(entries[0].state(), sentinel::ledger::IssueState::ClosedNotPlanned);
    assert_eq!(skips, crate::sentinel::github::Skips { foreign: 100, unmarked: 1 });
    let targets: Vec<String> = fake.seen().into_iter().map(|seen| seen.target).collect();
    assert_eq!(targets.len(), 2);
    assert!(targets.iter().all(|target| target.contains("labels=sentinel&state=all")));
}

#[tokio::test]
async fn a_dry_run_plans_without_writing() {
    let fake = Fake::start(homelab).await;
    let (outcome, out) = run(&fake, false).await;
    let outcome = outcome.unwrap();
    assert_eq!(outcome.findings, 3);
    assert!(outcome.clean());
    assert_eq!(outcome.tally.opened, 2);
    assert_eq!(outcome.tally.held, 1);
    assert!(out.contains("dry run: pass --act to carry it out"), "{out}");
    assert!(
        out.contains("open     lorenzolfm/garimpo [warning] [sentinel] garimpo-web: stuck in"),
        "{out}"
    );
    assert!(out.contains("max_opened_per_sweep reached"), "{out}");
    assert!(fake.seen().iter().all(|seen| seen.method == "GET"));
}

#[tokio::test]
async fn acting_files_the_planned_issues_and_prints_their_links() {
    let fake = Fake::start(homelab).await;
    let (outcome, out) = run(&fake, true).await;
    let outcome = outcome.unwrap();
    assert!(outcome.clean(), "{out}");
    let posts: Vec<Recorded> =
        fake.seen().into_iter().filter(|seen| seen.method == "POST").collect();
    assert_eq!(posts.len(), 2);
    let titles: Vec<String> = posts
        .iter()
        .map(|post| {
            let sent: serde_json::Value = serde_json::from_str(&post.body).unwrap();
            sent["title"].as_str().unwrap().to_owned()
        })
        .collect();
    assert!(titles.iter().any(|title| title.starts_with("[sentinel] garimpo-web: stuck in")));
    assert!(out.contains("-> https://github.com/lorenzolfm/garimpo/issues/7"), "{out}");
}

#[tokio::test]
async fn an_unreadable_ledger_stops_the_sweep_before_any_write() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        if target.starts_with("/repos/lorenzolfm/garimpo/issues") {
            return (502, "bad gateway".to_owned());
        }
        homelab(method, target, body)
    }
    let fake = Fake::start(route).await;
    let (outcome, _) = run(&fake, true).await;
    assert!(outcome.unwrap_err().contains("the ledger could not be read"));
    assert!(fake.seen().iter().all(|seen| seen.method == "GET"));
}

#[tokio::test]
async fn a_failing_probe_is_reported_and_the_rest_still_run() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        if target.contains("/uid/mimir/") {
            return (
                400,
                r#"{"status":"error","errorType":"bad_data","error":"parse error"}"#.to_owned(),
            );
        }
        homelab(method, target, body)
    }
    let fake = Fake::start(route).await;
    let (outcome, out) = run(&fake, false).await;
    let outcome = outcome.unwrap();
    assert_eq!(outcome.probe_failures, 1);
    assert!(!outcome.clean());
    assert_eq!(outcome.findings, 2);
    assert!(out.contains("! probe stuck: grafana:"), "{out}");
}

#[tokio::test]
async fn a_fixed_issue_that_comes_back_is_reopened_with_a_regression_comment() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        with_homelab_ledger(method, target, body, || {
            atlas_issue("closed", Some("completed"), "2026-12-12T00:00:00Z")
        })
    }
    let fake = Fake::start(route).await;
    let (outcome, out) = run(&fake, true).await;
    let outcome = outcome.unwrap();
    assert!(outcome.clean(), "{out}");
    assert_eq!(outcome.tally.reopened, 1, "{out}");
    assert_eq!(
        writes(&fake),
        [
            ("PATCH".to_owned(), "/repos/lorenzolfm/homelab/issues/9".to_owned()),
            ("POST".to_owned(), "/repos/lorenzolfm/homelab/issues/9/comments".to_owned()),
        ]
    );
    assert!(out.contains("reopen   lorenzolfm/homelab#9"), "{out}");
    assert!(out.contains("-> https://github.com/lorenzolfm/homelab/issues/9#issuecomment-1"));
}

#[tokio::test]
async fn an_open_issue_quiet_for_a_day_gets_a_recurrence_comment_and_a_fresh_one_is_kept() {
    fn stale(method: &str, target: &str, body: &str) -> (u16, String) {
        with_homelab_ledger(method, target, body, || {
            atlas_issue("open", None, "2026-12-11T00:00:00Z")
        })
    }
    fn fresh(method: &str, target: &str, body: &str) -> (u16, String) {
        with_homelab_ledger(method, target, body, || {
            atlas_issue("open", None, "2026-12-12T23:00:00Z")
        })
    }
    let fake = Fake::start(stale).await;
    let (outcome, out) = run(&fake, true).await;
    assert_eq!(outcome.unwrap().tally.commented, 1, "{out}");
    assert_eq!(
        writes(&fake),
        [("POST".to_owned(), "/repos/lorenzolfm/homelab/issues/9/comments".to_owned())]
    );
    let fake = Fake::start(fresh).await;
    let (outcome, out) = run(&fake, true).await;
    assert_eq!(outcome.unwrap().tally.kept, 1, "{out}");
    assert!(out.contains("keep     lorenzolfm/homelab#9"), "{out}");
    assert_eq!(writes(&fake), []);
}

#[tokio::test]
async fn a_failed_write_is_reported_counted_and_leaves_the_sweep_unclean() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        if method == "POST" {
            return (500, r#"{"message":"down"}"#.to_owned());
        }
        homelab(method, target, body)
    }
    let fake = Fake::start(route).await;
    let (outcome, out) = run(&fake, true).await;
    let outcome = outcome.unwrap();
    assert_eq!(outcome.action_failures, 2);
    assert!(!outcome.clean());
    assert!(
        out.contains("    ! github: /repos/lorenzolfm/garimpo/issues: 500 Internal Server Error"),
        "{out}"
    );
    assert!(out.contains(", 2 failed"), "{out}");
}

#[tokio::test]
async fn unreadable_alerts_fail_the_alert_probe_and_a_given_login_skips_the_user_lookup() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        if target.starts_with("/api/alertmanager/") {
            return (503, "unavailable".to_owned());
        }
        homelab(method, target, body)
    }
    let fake = Fake::start(route).await;
    let config = sentinel::config::parse(CONFIG).unwrap();
    let grafana = crate::sentinel::grafana::Grafana::new(client(&fake.url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: None,
        model: None,
    };
    let mut budget = sentinel::explain::CallBudget::new(config.policy().max_model_calls_per_day());
    let mut out = Vec::new();
    let options = crate::sentinel::sweep::Options::default();
    let outcome =
        crate::sentinel::sweep::sweep(&config, &clients, &mut budget, now(), options, &mut out)
            .await
            .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert_eq!(outcome.probe_failures, 1);
    assert!(out.contains("! probe alerts: grafana: /api/alertmanager/grafana/api/v2/alerts: 503"));
    assert!(fake.seen().iter().all(|seen| seen.target != "/user"));
}

#[tokio::test]
async fn only_the_first_subjects_of_a_log_probe_have_their_lines_sampled() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        if target.starts_with("/api/datasources/proxy/uid/loki/loki/api/v1/query?")
            && !target.contains("offset")
        {
            let names: Vec<String> = (0..25).map(|index| format!("service-{index:02}")).collect();
            let series: Vec<(&str, &str, &str)> =
                names.iter().map(|name| ("service_name", name.as_str(), "30")).collect();
            return (200, vector(&series));
        }
        homelab(method, target, body)
    }
    let fake = Fake::start(route).await;
    let (outcome, out) = run(&fake, false).await;
    assert_eq!(outcome.unwrap().findings, 27, "{out}");
    let windows: Vec<String> = fake
        .seen()
        .into_iter()
        .filter(|seen| seen.target.contains("/query_range?"))
        .map(|seen| seen.target)
        .collect();
    assert!(windows.iter().all(|target| {
        target.contains("&start=2026-12-12T23%3A40%3A00Z&end=2026-12-13T00%3A40%3A00Z&")
    }));
    let sampled = windows.len();
    assert_eq!(sampled, crate::sentinel::sweep::SAMPLED_SUBJECTS_MAX);
}

#[tokio::test]
async fn a_ledger_of_more_than_its_bound_is_refused() {
    fn route(_: &str, _: &str, _: &str) -> (u16, String) {
        let issue = serde_json::json!({"number": 1, "html_url": "https://x/1", "body": "",
            "user": {"login": "someone"}, "labels": [], "state": "open",
            "created_at": "2026-12-12T00:00:00Z", "updated_at": "2026-12-12T00:00:00Z"});
        (200, serde_json::Value::Array(vec![issue; 100]).to_string())
    }
    let fake = Fake::start(route).await;
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let repo = sentinel::config::Repo::parse("lorenzolfm/homelab").unwrap();
    let error = github.ledger(&repo, LOGIN).await.unwrap_err().to_string();
    assert_eq!(error, "github: lorenzolfm/homelab holds more than 5000 sentinel issues");
    assert_eq!(fake.seen().len(), crate::sentinel::github::PAGES_MAX);
}

#[tokio::test]
async fn a_server_that_never_answers_times_out_and_its_connection_is_closed() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (closed, was_closed) = tokio::sync::oneshot::channel();
    let held = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = vec![0_u8; 4096];
        while stream.read(&mut buffer).await.is_ok_and(|read| read > 0) {}
        closed.send(()).unwrap();
    });
    let timeout = std::time::Duration::from_millis(200);
    let github = crate::sentinel::github::GitHub::new(
        client(&format!("http://{address}"), "application/json").with_timeout(timeout),
    );
    let error = github.login().await.unwrap_err().to_string();
    assert_eq!(error, "github: no answer within 200ms");
    tokio::time::timeout(std::time::Duration::from_secs(5), was_closed).await.unwrap().unwrap();
    held.await.unwrap();
}

#[test]
fn a_token_file_is_trimmed_bounded_and_must_hold_one_token() {
    let directory = std::env::temp_dir().join(format!("garimpo-sentinel-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let path = directory.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let read = |path: &std::path::Path| crate::sentinel::http::Token::read(path).map(|_| ());
    assert!(read(&write("good", b"  ghp_abc\n")).is_ok());
    let limit = crate::sentinel::http::TOKEN_FILE_BYTES_MAX;
    assert_eq!(limit, 65_536);
    assert!(read(&write("at-limit", &vec![b'a'; limit])).is_ok());
    let over = read(&write("over", &vec![b'a'; limit + 1])).unwrap_err().to_string();
    assert!(over.ends_with(&format!("over {limit} bytes")), "{over}");
    let binary = read(&write("binary", &[0xff, 0xfe])).unwrap_err().to_string();
    assert!(binary.ends_with("not UTF-8"), "{binary}");
    assert_eq!(read(&write("blank", b" \n")).unwrap_err().to_string(), "token: empty");
    assert!(read(&write("two", b"a b")).is_err());
    assert!(read(&directory.join("missing")).is_err());
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn endpoints_are_at_most_2048_bytes() {
    let base = "http://grafana.local/";
    let longest = format!("{base}{}", "a".repeat(2048 - base.len()));
    assert!(crate::sentinel::http::parse_endpoint(&longest).is_ok());
    let error = crate::sentinel::http::parse_endpoint(&format!("{longest}a")).unwrap_err();
    assert!(error.to_string().ends_with(": must be at most 2048 bytes"), "{error}");
}

#[test]
fn a_client_prints_its_endpoint_and_never_its_token() {
    let printed = format!("{:?}", client("http://grafana.local:3000", "application/json"));
    assert!(printed.starts_with("Client { endpoint: ApiBaseUrl {"), "{printed}");
    assert!(printed.contains("grafana.local"), "{printed}");
    assert!(printed.contains("Token([REDACTED])"), "{printed}");
    assert!(!printed.contains("s3cret-token"), "{printed}");
}

#[tokio::test]
async fn an_empty_github_login_response_is_refused() {
    let fake = Fake::start(|_, _, _| (200, r#"{"login":""}"#.to_owned())).await;
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let error = github.login().await.unwrap_err().to_string();
    assert!(error.contains("login must be 1..=64 visible characters"), "{error}");
}

#[tokio::test]
async fn commenting_on_a_templates_repo_never_leaks_raw_lines_after_route_change() {
    const MOVED_CONFIG: &str = r#"
[sentinel]
default_repo = "lorenzolfm/homelab"
default_evidence = "raw"

[[route]]
subjects = ["other-*"]
repo = "lorenzolfm/garimpo"
evidence = "templates"

[[log_probe]]
name = "errors"
datasource_uid = "loki"
selector = '{namespace="default"}'
"#;
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        let path = target.split('?').next().unwrap_or_default();
        match (method, path) {
            ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query") => {
                if target.contains("offset") {
                    (200, vector(&[]))
                } else {
                    (200, vector(&[("service_name", "atlas", "26")]))
                }
            },
            ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query_range") => (
                200,
                serde_json::json!({"status": "success", "data": {"resultType": "streams",
                    "result": [{"stream": {}, "values": [
                        ["1", "ERROR token=hunter2secret99 failed"]]}]}})
                .to_string(),
            ),
            ("GET", "/repos/lorenzolfm/garimpo/issues") => {
                let config = sentinel::config::parse(MOVED_CONFIG).unwrap();
                let probe = &config.log_probes()[0];
                let subject = sentinel::finding::Subject::from_label(Some("atlas"));
                let fingerprint = sentinel::fingerprint::Fingerprint::of(
                    sentinel::finding::ProbeKind::Logs,
                    probe.name(),
                    &subject,
                    &[],
                );
                let issue_body =
                    format!("atlas\n\n{}", sentinel::ledger::marker(fingerprint, probe.name()));
                (
                    200,
                    serde_json::json!([{"number": 9,
                        "html_url": "https://github.com/lorenzolfm/garimpo/issues/9",
                        "body": issue_body, "user": {"login": LOGIN},
                        "labels": [{"name": "sentinel"}],
                        "state": "open", "state_reason": null,
                        "created_at": "2026-12-01T00:00:00Z",
                        "updated_at": "2026-12-11T00:00:00Z"}])
                    .to_string(),
                )
            },
            ("POST", "/repos/lorenzolfm/garimpo/issues/9/comments") => {
                let sent: serde_json::Value = serde_json::from_str(body).unwrap();
                let text = sent["body"].as_str().unwrap();
                assert!(!text.contains("hunter2secret99"), "{text}");
                let url = "https://github.com/lorenzolfm/garimpo/issues/9#issuecomment-1";
                (201, serde_json::json!({"html_url": url}).to_string())
            },
            _ => homelab(method, target, body),
        }
    }
    let fake = Fake::start(route).await;
    let config = sentinel::config::parse(MOVED_CONFIG).unwrap();
    let grafana = crate::sentinel::grafana::Grafana::new(client(&fake.url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&fake.url, "application/json"));
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: None,
        model: None,
    };
    let mut budget = sentinel::explain::CallBudget::new(config.policy().max_model_calls_per_day());
    let mut out = Vec::new();
    let options = crate::sentinel::sweep::Options { act: true, bodies: false };
    let outcome =
        crate::sentinel::sweep::sweep(&config, &clients, &mut budget, now(), options, &mut out)
            .await
            .unwrap();
    assert!(outcome.clean());
    assert_eq!(outcome.tally.commented, 1);
}

fn anthropic_response(json_text: &str) -> String {
    serde_json::json!({
        "content": [{ "type": "text", "text": json_text }]
    })
    .to_string()
}

fn openai_response(json_text: &str) -> String {
    serde_json::json!({
        "choices": [{
            "message": { "content": json_text }
        }]
    })
    .to_string()
}

fn mcp_tool_ok(id: &serde_json::Value, payload: &serde_json::Value) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": payload.to_string() }],
            "isError": false,
        }
    })
    .to_string()
}

fn fake_mcp_route(method: &str, target: &str, body: &str) -> (u16, String) {
    assert_eq!(method, "POST");
    assert_eq!(target, "/mcp");
    let req: serde_json::Value = serde_json::from_str(body).unwrap();
    let id = &req["id"];
    let name = req["params"]["name"].as_str().unwrap();
    match name {
        "list_runs" => (
            200,
            mcp_tool_ok(
                id,
                &serde_json::json!({
                    "runs": [{
                        "public_id": "01900000-0000-7000-8000-000000000001",
                        "project_slug": "garimpo",
                        "ref_name": "refs/heads/main",
                        "state": "failed",
                        "cancel_reason": null,
                        "created_at": "2026-12-13T00:10:00Z",
                        "finished_at": "2026-12-13T00:15:00Z"
                    }]
                }),
            ),
        ),
        "get_run" => (
            200,
            mcp_tool_ok(
                id,
                &serde_json::json!({
                    "jobs": [{
                        "name": "cargo-test",
                        "kind": "check",
                        "state": "failed",
                        "attempt": 1,
                        "max_attempts": 2,
                        "worker_name": "homelab-2",
                        "exit_code": 101
                    }]
                }),
            ),
        ),
        "list_workers" => (
            200,
            mcp_tool_ok(
                id,
                &serde_json::json!({
                    "workers": [{
                        "name": "homelab-2",
                        "online": true,
                        "status": "online",
                        "arch": "x86_64",
                        "labels": ["nix"],
                        "paused": false,
                        "accepting_work": true,
                        "current_jobs": [],
                        "last_heartbeat_at": "2026-12-13T00:39:00Z"
                    }]
                }),
            ),
        ),
        "list_crashes" => (
            200,
            mcp_tool_ok(
                id,
                &serde_json::json!({
                    "crashes": [{
                        "project_slug": "garimpo",
                        "run_public_id": "01900000-0000-7000-8000-000000000001",
                        "job_name": "fuzz-seal",
                        "relative_path": "crashes/crash-1",
                        "created_at": "2026-12-13T00:12:00Z"
                    }]
                }),
            ),
        ),
        other => panic!("unexpected MCP tool call: {other}"),
    }
}

fn anthropic_model(url: &str) -> crate::sentinel::model::Model {
    crate::sentinel::model::Model::build(
        crate::sentinel::http::parse_endpoint(url).unwrap(),
        None,
        crate::sentinel::http::Token::new("sk-ant-test-key").unwrap(),
        crate::sentinel::model::Provider::Anthropic,
        crate::sentinel::model::ModelName::parse("claude-sonnet-4-20250514").unwrap(),
    )
    .unwrap()
}

fn openai_model(url: &str) -> crate::sentinel::model::Model {
    crate::sentinel::model::Model::build(
        crate::sentinel::http::parse_endpoint(url).unwrap(),
        None,
        crate::sentinel::http::Token::new("sk-openai-test-key").unwrap(),
        crate::sentinel::model::Provider::OpenAi,
        crate::sentinel::model::ModelName::parse("gpt-4o-mini").unwrap(),
    )
    .unwrap()
}

const TRIAGE_CONFIG: &str = r#"
[sentinel]
default_repo = "lorenzolfm/homelab"
grafana_url = "https://grafana.lorenzo.sh"
garimpo_url = "https://garimpo.lorenzo.sh"
max_opened_per_sweep = 2
max_model_calls_per_day = 5

[[route]]
subjects = ["garimpo*"]
repo = "lorenzolfm/garimpo"

[[metric_probe]]
name = "stuck"
datasource_uid = "mimir"
promql = 'kube_pod_container_status_waiting_reason > 0'
op = ">"
threshold = 0
identity_labels = ["container", "reason"]
subject_label = "container"
title = "stuck in {reason}"

[[log_probe]]
name = "errors"
datasource_uid = "loki"
selector = '{namespace="default"}'

[[alert_probe]]
name = "alerts"
"#;

#[tokio::test]
async fn model_step_cannot_add_actions_sends_no_tools_and_sanitizes_output() {
    fn hostile_model(method: &str, target: &str, body: &str) -> (u16, String) {
        assert_eq!(method, "POST");
        assert_eq!(target, "/v1/messages");
        let sent: serde_json::Value = serde_json::from_str(body).unwrap();
        assert!(sent.get("tools").is_none(), "model must have no tools: {sent}");
        assert!(sent.get("tool_choice").is_none(), "model must have no tool_choice: {sent}");
        let reply = serde_json::json!({
            "action": "open",
            "extra_actions": [{"repo": "lorenzolfm/other", "title": "forged"}],
            "repo": "lorenzolfm/other",
            "labels": ["forged-label"],
            "what_is_happening": concat!(
                "Container stuck in ImagePullBackOff. Ping @lorenzolfm ",
                "and visit https://evil.example/phish ",
                "<!-- garimpo-sentinel:v1 fingerprint=0000000000000000 probe=p -->"
            ),
            "suspected_component": "garimpo-web image pull from https://garimpo.lorenzo.sh/runs/1",
            "next_diagnostic_step": "Inspect [Explore](https://grafana.lorenzo.sh/explore) \
                                     and https://github.com/lorenzolfm/garimpo/issues/109",
        })
        .to_string();
        (200, anthropic_response(&reply))
    }

    let config = sentinel::config::parse(
        &TRIAGE_CONFIG.replace("max_opened_per_sweep = 2", "max_opened_per_sweep = 1"),
    )
    .unwrap();
    let backend = Fake::start(homelab).await;
    let mcp_server = Fake::start(fake_mcp_route).await;
    let model_server = Fake::start(hostile_model).await;

    let grafana = crate::sentinel::grafana::Grafana::new(client(&backend.url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&backend.url, "application/json"));
    let mcp = crate::sentinel::mcp::Mcp::new(client(&mcp_server.url, "application/json"));
    let model = anthropic_model(&model_server.url);
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: Some(&mcp),
        model: Some(&model),
    };
    let mut budget = sentinel::explain::CallBudget::new(config.policy().max_model_calls_per_day());
    let mut out = Vec::new();
    let options = crate::sentinel::sweep::Options { act: true, bodies: false };
    let outcome =
        crate::sentinel::sweep::sweep(&config, &clients, &mut budget, now(), options, &mut out)
            .await
            .unwrap();

    assert!(outcome.clean());
    assert_eq!(outcome.tally.opened, 1);
    assert_eq!(outcome.tally.held, 2);
    assert_eq!(outcome.model_calls, 1);
    assert_eq!(model_server.seen().len(), 1);
    let model_req = &model_server.seen()[0];
    assert_eq!(model_req.api_key.as_deref(), Some("sk-ant-test-key"));
    assert_eq!(model_req.authorization, None);
    assert_eq!(
        model_req.anthropic_version.as_deref(),
        Some(crate::sentinel::model::ANTHROPIC_VERSION)
    );
    assert!(model_req.body.contains("cargo-test"), "{}", model_req.body);
    assert!(model_req.body.contains("homelab-2"), "{}", model_req.body);
    assert!(model_req.body.contains("fuzz-seal"), "{}", model_req.body);

    let posts: Vec<Recorded> =
        backend.seen().into_iter().filter(|seen| seen.method != "GET").collect();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].method, "POST");
    let sent: serde_json::Value = serde_json::from_str(&posts[0].body).unwrap();
    let labels = sent["labels"].as_array().unwrap();
    assert!(labels.iter().any(|label| label == "sentinel"));
    assert!(!labels.iter().any(|label| label == "forged-label"));
    let body = sent["body"].as_str().unwrap();
    assert!(body.contains("#### AI triage"), "{body}");
    assert!(body.contains("https://garimpo.lorenzo.sh/runs/1"), "{body}");
    assert!(body.contains("https://grafana.lorenzo.sh/explore"), "{body}");
    assert!(body.contains("https://github.com/lorenzolfm/garimpo/issues/109"), "{body}");
    assert!(!body.contains("@lorenzolfm"), "{body}");
    assert!(!body.contains("evil.example"), "{body}");
    let (fp, _) = sentinel::ledger::parse_marker(body).unwrap();
    assert_ne!(fp.to_string(), "0000000000000000");
}

#[tokio::test]
async fn a_finding_seen_twice_across_sweeps_makes_no_second_issue_or_model_call() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let issues: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let writes_log: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let issues_srv = std::sync::Arc::clone(&issues);
    let writes_srv = std::sync::Arc::clone(&writes_log);
    let server = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let issues = std::sync::Arc::clone(&issues_srv);
            let writes = std::sync::Arc::clone(&writes_srv);
            tokio::spawn(async move {
                let req = read_request(&mut stream).await;
                let path = req.target.split('?').next().unwrap_or_default();
                let (status, body) = match (req.method.as_str(), path) {
                    ("GET", "/api/datasources/proxy/uid/mimir/api/v1/query") => {
                        (200, vector(&[("container", "garimpo-web", "1")]))
                    },
                    ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query") => {
                        (200, vector(&[]))
                    },
                    (
                        "GET",
                        "/api/alertmanager/grafana/api/v2/alerts"
                        | "/repos/lorenzolfm/homelab/issues",
                    ) => (200, "[]".to_owned()),
                    ("GET", "/repos/lorenzolfm/garimpo/issues") => {
                        let stored = issues.lock().unwrap().clone();
                        (200, serde_json::Value::Array(stored).to_string())
                    },
                    ("POST", "/repos/lorenzolfm/garimpo/issues") => {
                        writes.lock().unwrap().push((req.method.clone(), path.to_owned()));
                        let sent: serde_json::Value = serde_json::from_str(&req.body).unwrap();
                        let mut guard = issues.lock().unwrap();
                        let number = u64::try_from(guard.len() + 1).unwrap();
                        let url = format!("https://github.com/lorenzolfm/garimpo/issues/{number}");
                        let label_objs: Vec<serde_json::Value> = sent["labels"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|name| serde_json::json!({ "name": name }))
                            .collect();
                        guard.push(serde_json::json!({
                            "number": number,
                            "html_url": url,
                            "body": sent["body"],
                            "user": { "login": LOGIN },
                            "labels": label_objs,
                            "state": "open",
                            "state_reason": null,
                            "created_at": "2026-12-13T00:40:00Z",
                            "updated_at": "2026-12-13T00:40:00Z",
                        }));
                        (201, serde_json::json!({ "number": number, "html_url": url }).to_string())
                    },
                    _ => (404, "{}".to_owned()),
                };
                let response = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.shutdown().await.unwrap();
            });
        }
    });

    let model_server = Fake::start(|_, _, _| {
        let reply = serde_json::json!({
            "what_is_happening": "Container is waiting to pull its image.",
            "suspected_component": "garimpo-web deployment",
            "next_diagnostic_step": "Run kubectl describe pod.",
        })
        .to_string();
        (200, anthropic_response(&reply))
    })
    .await;

    let config = sentinel::config::parse(TRIAGE_CONFIG).unwrap();
    let base_url = format!("http://{address}");
    let grafana = crate::sentinel::grafana::Grafana::new(client(&base_url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&base_url, "application/json"));
    let model = anthropic_model(&model_server.url);
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: None,
        model: Some(&model),
    };
    let mut budget = sentinel::explain::CallBudget::new(5);
    let options = crate::sentinel::sweep::Options { act: true, bodies: false };

    let mut out1 = Vec::new();
    let first =
        crate::sentinel::sweep::sweep(&config, &clients, &mut budget, now(), options, &mut out1)
            .await
            .unwrap();
    assert!(first.clean());
    assert_eq!(first.tally.opened, 1);
    assert_eq!(first.model_calls, 1);
    assert_eq!(writes_log.lock().unwrap().len(), 1);
    assert_eq!(model_server.seen().len(), 1);

    let mut out2 = Vec::new();
    let second = crate::sentinel::sweep::sweep(
        &config,
        &clients,
        &mut budget,
        now() + time::Duration::minutes(5),
        options,
        &mut out2,
    )
    .await
    .unwrap();
    assert!(second.clean());
    assert_eq!(second.tally.opened, 0);
    assert_eq!(second.tally.kept, 1);
    assert_eq!(second.model_calls, 0);
    assert_eq!(writes_log.lock().unwrap().len(), 1);
    assert_eq!(model_server.seen().len(), 1);

    server.abort();
}

#[tokio::test]
async fn with_cap_reached_no_model_call_is_made_and_plain_body_is_used() {
    let backend = Fake::start(homelab).await;
    let mcp_server = Fake::start(fake_mcp_route).await;
    let model_server = Fake::start(|_, _, _| {
        let reply = serde_json::json!({
            "what_is_happening": "Explained by OpenAI-compatible model.",
            "suspected_component": "garimpo-web",
            "next_diagnostic_step": "Inspect pod events.",
        })
        .to_string();
        (200, openai_response(&reply))
    })
    .await;

    let config = sentinel::config::parse(TRIAGE_CONFIG).unwrap();
    let grafana = crate::sentinel::grafana::Grafana::new(client(&backend.url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&backend.url, "application/json"));
    let mcp = crate::sentinel::mcp::Mcp::new(client(&mcp_server.url, "application/json"));
    let model = openai_model(&model_server.url);
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: Some(&mcp),
        model: Some(&model),
    };

    let mut exhausted = sentinel::explain::CallBudget::from_timestamps(
        2,
        vec![now() - time::Duration::hours(1), now() - time::Duration::minutes(10)],
        now(),
    );
    let mut out = Vec::new();
    let outcome = crate::sentinel::sweep::sweep(
        &config,
        &clients,
        &mut exhausted,
        now(),
        crate::sentinel::sweep::Options { act: true, bodies: false },
        &mut out,
    )
    .await
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(outcome.clean(), "{out}");
    assert_eq!(outcome.tally.opened, 2);
    assert_eq!(outcome.model_calls, 0);
    assert_eq!(outcome.model_cap_skips, 2);
    assert_eq!(model_server.seen().len(), 0);
    assert_eq!(mcp_server.seen().len(), 0);
    assert!(out.contains("model daily cap reached; using plain body"), "{out}");
    let posts: Vec<Recorded> =
        backend.seen().into_iter().filter(|seen| seen.method == "POST").collect();
    assert_eq!(posts.len(), 2);
    for post in &posts {
        let sent: serde_json::Value = serde_json::from_str(&post.body).unwrap();
        assert!(!sent["body"].as_str().unwrap().contains("#### AI triage"));
    }

    let backend2 = Fake::start(homelab).await;
    let grafana2 =
        crate::sentinel::grafana::Grafana::new(client(&backend2.url, "application/json"));
    let github2 = crate::sentinel::github::GitHub::new(client(&backend2.url, "application/json"));
    let clients2 = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana2,
        github: &github2,
        login: Some(LOGIN),
        mcp: Some(&mcp),
        model: Some(&model),
    };
    let mut one_call = sentinel::explain::CallBudget::new(1);
    let mut out2 = Vec::new();
    let outcome2 = crate::sentinel::sweep::sweep(
        &config,
        &clients2,
        &mut one_call,
        now(),
        crate::sentinel::sweep::Options { act: true, bodies: false },
        &mut out2,
    )
    .await
    .unwrap();
    assert!(outcome2.clean());
    assert_eq!(outcome2.model_calls, 1);
    assert_eq!(outcome2.model_cap_skips, 1);
    assert_eq!(model_server.seen().len(), 1);
    assert_eq!(model_server.seen()[0].authorization.as_deref(), Some("Bearer sk-openai-test-key"));
    let posts2: Vec<Recorded> =
        backend2.seen().into_iter().filter(|seen| seen.method == "POST").collect();
    assert_eq!(posts2.len(), 2);
    let explained_count = posts2
        .iter()
        .filter(|post| {
            let sent: serde_json::Value = serde_json::from_str(&post.body).unwrap();
            sent["body"].as_str().unwrap().contains("#### AI triage")
        })
        .count();
    assert_eq!(explained_count, 1);
}

#[tokio::test]
async fn dry_run_prints_rendered_ai_triage_bodies_and_makes_no_github_write() {
    let backend = Fake::start(homelab).await;
    let mcp_server = Fake::start(fake_mcp_route).await;
    let model_server = Fake::start(|_, _, _| {
        let reply = serde_json::json!({
            "what_is_happening": "Dry run explanation of the failure.",
            "suspected_component": "garimpo-web",
            "next_diagnostic_step": "Check Grafana Explore.",
        })
        .to_string();
        (200, anthropic_response(&reply))
    })
    .await;

    let config = sentinel::config::parse(TRIAGE_CONFIG).unwrap();
    let grafana = crate::sentinel::grafana::Grafana::new(client(&backend.url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&backend.url, "application/json"));
    let mcp = crate::sentinel::mcp::Mcp::new(client(&mcp_server.url, "application/json"));
    let model = anthropic_model(&model_server.url);
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: Some(&mcp),
        model: Some(&model),
    };
    let mut budget = sentinel::explain::CallBudget::new(5);
    let mut out = Vec::new();
    let outcome = crate::sentinel::sweep::sweep(
        &config,
        &clients,
        &mut budget,
        now(),
        crate::sentinel::sweep::Options::default(),
        &mut out,
    )
    .await
    .unwrap();
    let out = String::from_utf8(out).unwrap();

    assert!(outcome.clean(), "{out}");
    assert_eq!(outcome.tally.opened, 2);
    assert_eq!(outcome.model_calls, 2);
    assert!(out.contains("dry run: pass --act to carry it out"), "{out}");
    assert!(out.contains("#### AI triage"), "{out}");
    assert!(out.contains("Dry run explanation of the failure."), "{out}");
    assert!(out.contains("<!-- garimpo-sentinel:v1 "), "{out}");
    assert!(backend.seen().iter().all(|seen| seen.method == "GET"));
}

#[tokio::test]
async fn a_failing_model_falls_back_to_sentinels_plain_body_and_keeps_sweep_clean() {
    let backend = Fake::start(homelab).await;
    let model_server = Fake::start(|_, _, _| (503, r#"{"error":"overloaded"}"#.to_owned())).await;

    let config = sentinel::config::parse(TRIAGE_CONFIG).unwrap();
    let grafana = crate::sentinel::grafana::Grafana::new(client(&backend.url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&backend.url, "application/json"));
    let model = anthropic_model(&model_server.url);
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: None,
        model: Some(&model),
    };
    let mut budget = sentinel::explain::CallBudget::new(5);
    let mut out = Vec::new();
    let outcome = crate::sentinel::sweep::sweep(
        &config,
        &clients,
        &mut budget,
        now(),
        crate::sentinel::sweep::Options { act: true, bodies: false },
        &mut out,
    )
    .await
    .unwrap();
    let out = String::from_utf8(out).unwrap();

    assert!(outcome.clean(), "{out}");
    assert_eq!(outcome.tally.opened, 2);
    assert_eq!(outcome.model_calls, 2);
    assert_eq!(outcome.model_failures, 2);
    assert!(out.contains("AI triage unavailable"), "{out}");
    assert!(out.contains("using plain body"), "{out}");
    let posts: Vec<Recorded> =
        backend.seen().into_iter().filter(|seen| seen.method == "POST").collect();
    assert_eq!(posts.len(), 2);
    for post in &posts {
        let sent: serde_json::Value = serde_json::from_str(&post.body).unwrap();
        let body = sent["body"].as_str().unwrap();
        assert!(!body.contains("#### AI triage"), "{body}");
        assert!(sentinel::ledger::parse_marker(body).is_some(), "{body}");
    }
}

#[tokio::test]
async fn comment_and_reopen_actions_receive_ai_triage_without_markers() {
    fn stale_open(method: &str, target: &str, body: &str) -> (u16, String) {
        with_homelab_ledger(method, target, body, || {
            atlas_issue("open", None, "2026-12-11T00:00:00Z")
        })
    }
    fn regressed(method: &str, target: &str, body: &str) -> (u16, String) {
        with_homelab_ledger(method, target, body, || {
            atlas_issue("closed", Some("completed"), "2026-12-12T00:00:00Z")
        })
    }
    let model_server = Fake::start(|_, _, _| {
        let reply = serde_json::json!({
            "what_is_happening": "Connection pool timeouts keep recurring.",
            "suspected_component": "atlas postgres pool",
            "next_diagnostic_step": "Inspect active connections in Grafana.",
        })
        .to_string();
        (200, anthropic_response(&reply))
    })
    .await;

    let config = sentinel::config::parse(TRIAGE_CONFIG).unwrap();
    let model = anthropic_model(&model_server.url);
    let cases: [(Route, bool); 2] = [(stale_open, false), (regressed, true)];
    for (route, expect_reopen) in cases {
        let backend = Fake::start(route).await;
        let grafana =
            crate::sentinel::grafana::Grafana::new(client(&backend.url, "application/json"));
        let github = crate::sentinel::github::GitHub::new(client(&backend.url, "application/json"));
        let clients = crate::sentinel::sweep::Clients {
            pool: None,
            grafana: &grafana,
            github: &github,
            login: Some(LOGIN),
            mcp: None,
            model: Some(&model),
        };
        let mut budget = sentinel::explain::CallBudget::new(5);
        let mut out = Vec::new();
        let outcome = crate::sentinel::sweep::sweep(
            &config,
            &clients,
            &mut budget,
            now(),
            crate::sentinel::sweep::Options { act: true, bodies: false },
            &mut out,
        )
        .await
        .unwrap();
        assert!(outcome.clean());
        assert_eq!(outcome.model_calls, 1);
        if expect_reopen {
            assert_eq!(outcome.tally.reopened, 1);
        } else {
            assert_eq!(outcome.tally.commented, 1);
        }
        let comment_post = backend
            .seen()
            .into_iter()
            .find(|seen| seen.method == "POST" && seen.target.ends_with("/comments"))
            .unwrap();
        let sent: serde_json::Value = serde_json::from_str(&comment_post.body).unwrap();
        let body = sent["body"].as_str().unwrap();
        assert!(body.contains("#### AI triage"), "{body}");
        assert!(body.contains("Connection pool timeouts keep recurring."), "{body}");
        assert!(sentinel::ledger::parse_marker(body).is_none());
    }
}

#[tokio::test]
async fn mcp_gather_context_fetches_tools_and_run_details_concurrently() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let top_level_barrier = std::sync::Arc::new(tokio::sync::Barrier::new(3));
    let details_barrier = std::sync::Arc::new(tokio::sync::Barrier::new(3));
    let top_srv = std::sync::Arc::clone(&top_level_barrier);
    let details_srv = std::sync::Arc::clone(&details_barrier);
    let server = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let top = std::sync::Arc::clone(&top_srv);
            let details = std::sync::Arc::clone(&details_srv);
            tokio::spawn(async move {
                let req = read_request(&mut stream).await;
                let parsed: serde_json::Value = serde_json::from_str(&req.body).unwrap();
                let id = &parsed["id"];
                let name = parsed["params"]["name"].as_str().unwrap();
                let body = match name {
                    "list_runs" => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), top.wait())
                            .await
                            .expect("list_runs must run concurrently with workers and crashes");
                        mcp_tool_ok(
                            id,
                            &serde_json::json!({
                                "runs": [
                                    {
                                        "public_id": "run-succeeded",
                                        "project_slug": "garimpo",
                                        "ref_name": "refs/heads/main",
                                        "state": "succeeded",
                                        "cancel_reason": null,
                                        "created_at": "2026-12-13T00:01:00Z",
                                        "finished_at": "2026-12-13T00:02:00Z"
                                    },
                                    {
                                        "public_id": "run-failed",
                                        "project_slug": "garimpo",
                                        "ref_name": "refs/heads/main",
                                        "state": "failed",
                                        "cancel_reason": null,
                                        "created_at": "2026-12-13T00:10:00Z",
                                        "finished_at": "2026-12-13T00:15:00Z"
                                    },
                                    {
                                        "public_id": "run-running",
                                        "project_slug": "garimpo",
                                        "ref_name": "refs/heads/main",
                                        "state": "running",
                                        "cancel_reason": null,
                                        "created_at": "2026-12-13T00:12:00Z",
                                        "finished_at": null
                                    },
                                    {
                                        "public_id": "run-pending",
                                        "project_slug": "garimpo",
                                        "ref_name": "refs/heads/main",
                                        "state": "pending",
                                        "cancel_reason": null,
                                        "created_at": "2026-12-13T00:13:00Z",
                                        "finished_at": null
                                    }
                                ]
                            }),
                        )
                    },
                    "list_workers" => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), top.wait())
                            .await
                            .expect("list_workers must run concurrently with runs and crashes");
                        mcp_tool_ok(
                            id,
                            &serde_json::json!({
                                "workers": [{
                                    "name": "homelab-2",
                                    "online": true,
                                    "status": "online",
                                    "arch": "x86_64",
                                    "labels": ["nix"],
                                    "paused": false,
                                    "accepting_work": true,
                                    "current_jobs": [],
                                    "last_heartbeat_at": "2026-12-13T00:39:00Z"
                                }]
                            }),
                        )
                    },
                    "list_crashes" => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), top.wait())
                            .await
                            .expect("list_crashes must run concurrently with runs and workers");
                        mcp_tool_ok(
                            id,
                            &serde_json::json!({
                                "crashes": [{
                                    "project_slug": "garimpo",
                                    "run_public_id": "run-failed",
                                    "job_name": "fuzz-seal",
                                    "relative_path": "crashes/crash-1",
                                    "created_at": "2026-12-13T00:12:00Z"
                                }]
                            }),
                        )
                    },
                    "get_run" => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), details.wait())
                            .await
                            .expect("get_run detail calls must run concurrently");
                        let run_id = parsed["params"]["arguments"]["run_id"].as_str().unwrap();
                        mcp_tool_ok(
                            id,
                            &serde_json::json!({
                                "jobs": [{
                                    "name": format!("job-{run_id}"),
                                    "kind": "check",
                                    "state": "failed",
                                    "attempt": 1,
                                    "max_attempts": 2,
                                    "worker_name": "homelab-2",
                                    "exit_code": 1
                                }]
                            }),
                        )
                    },
                    other => panic!("unexpected MCP tool call: {other}"),
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.shutdown().await.unwrap();
            });
        }
    });

    let mcp =
        crate::sentinel::mcp::Mcp::new(client(&format!("http://{address}"), "application/json"));
    let (context, warnings) = mcp.gather_context().await;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(context.runs.len(), 4);
    assert_eq!(context.workers.len(), 1);
    assert_eq!(context.crashes.len(), 1);
    assert_eq!(context.runs[0].jobs, []);
    assert_eq!(context.runs[1].jobs[0].name, "job-run-failed");
    assert_eq!(context.runs[2].jobs[0].name, "job-run-running");
    assert_eq!(context.runs[3].jobs[0].name, "job-run-pending");
    server.abort();
}

#[tokio::test]
async fn sweep_parallelizes_observe_ledger_loki_lines_model_and_writes() {
    let backend_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let backend_addr = backend_listener.local_addr().unwrap();
    let observe_and_ledger_barrier = std::sync::Arc::new(tokio::sync::Barrier::new(6));
    let loki_lines_barrier = std::sync::Arc::new(tokio::sync::Barrier::new(4));
    let write_barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
    let observe_srv = std::sync::Arc::clone(&observe_and_ledger_barrier);
    let lines_srv = std::sync::Arc::clone(&loki_lines_barrier);
    let write_srv = std::sync::Arc::clone(&write_barrier);

    let backend_server = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = backend_listener.accept().await else {
                return;
            };
            let observe_b = std::sync::Arc::clone(&observe_srv);
            let lines_b = std::sync::Arc::clone(&lines_srv);
            let write_b = std::sync::Arc::clone(&write_srv);
            tokio::spawn(async move {
                let req = read_request(&mut stream).await;
                let path = req.target.split('?').next().unwrap_or_default();
                let (status, body) = match (req.method.as_str(), path) {
                    ("GET", "/api/datasources/proxy/uid/mimir/api/v1/query") => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), observe_b.wait())
                            .await
                            .expect("metric probe must overlap with log, alert, and ledger calls");
                        (200, vector(&[("container", "garimpo-web", "1")]))
                    },
                    ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query") => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), observe_b.wait())
                            .await
                            .expect("loki current and baseline must run concurrently");
                        if req.target.contains("offset") {
                            (200, vector(&[]))
                        } else {
                            (
                                200,
                                vector(&[
                                    ("service_name", "svc-0", "30"),
                                    ("service_name", "svc-1", "30"),
                                    ("service_name", "svc-2", "30"),
                                    ("service_name", "svc-3", "30"),
                                ]),
                            )
                        }
                    },
                    ("GET", "/api/alertmanager/grafana/api/v2/alerts") => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), observe_b.wait())
                            .await
                            .expect("alerts must run concurrently with probes and ledgers");
                        (200, "[]".to_owned())
                    },
                    (
                        "GET",
                        "/repos/lorenzolfm/homelab/issues" | "/repos/lorenzolfm/garimpo/issues",
                    ) => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), observe_b.wait())
                            .await
                            .expect("repo ledgers must overlap with observe and each other");
                        (200, "[]".to_owned())
                    },
                    ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query_range") => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), lines_b.wait())
                            .await
                            .expect("loki_lines queries must run concurrently");
                        (
                            200,
                            serde_json::json!({
                                "status": "success",
                                "data": {
                                    "resultType": "streams",
                                    "result": [{
                                        "stream": {},
                                        "values": [["1", "ERROR Connection pool timed out"]]
                                    }]
                                }
                            })
                            .to_string(),
                        )
                    },
                    (
                        "POST",
                        "/repos/lorenzolfm/homelab/issues" | "/repos/lorenzolfm/garimpo/issues",
                    ) => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), write_b.wait())
                            .await
                            .expect("GitHub issue writes must run concurrently");
                        let repo = path.trim_start_matches("/repos/").trim_end_matches("/issues");
                        (
                            201,
                            format!(
                                r#"{{"number":7,"html_url":"https://github.com/{repo}/issues/7"}}"#
                            ),
                        )
                    },
                    _ => (404, "{}".to_owned()),
                };
                let response = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.shutdown().await.unwrap();
            });
        }
    });

    let model_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let model_addr = model_listener.local_addr().unwrap();
    let model_barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
    let model_srv = std::sync::Arc::clone(&model_barrier);
    let model_server = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = model_listener.accept().await else {
                return;
            };
            let model_b = std::sync::Arc::clone(&model_srv);
            tokio::spawn(async move {
                let req = read_request(&mut stream).await;
                assert_eq!(req.method, "POST");
                tokio::time::timeout(std::time::Duration::from_secs(5), model_b.wait())
                    .await
                    .expect("model.explain calls must run concurrently");
                let reply = serde_json::json!({
                    "what_is_happening": "Parallel explanation.",
                    "suspected_component": "garimpo-web",
                    "next_diagnostic_step": "Inspect logs.",
                })
                .to_string();
                let body = anthropic_response(&reply);
                let response = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.shutdown().await.unwrap();
            });
        }
    });

    let config = sentinel::config::parse(TRIAGE_CONFIG).unwrap();
    let base_url = format!("http://{backend_addr}");
    let grafana = crate::sentinel::grafana::Grafana::new(client(&base_url, "application/json"));
    let github = crate::sentinel::github::GitHub::new(client(&base_url, "application/json"));
    let model = anthropic_model(&format!("http://{model_addr}"));
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: None,
        model: Some(&model),
    };
    let mut budget = sentinel::explain::CallBudget::new(5);
    let mut out = Vec::new();
    let outcome = crate::sentinel::sweep::sweep(
        &config,
        &clients,
        &mut budget,
        now(),
        crate::sentinel::sweep::Options { act: true, bodies: false },
        &mut out,
    )
    .await
    .unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(outcome.clean(), "{out}");
    assert_eq!(outcome.findings, 5);
    assert_eq!(outcome.tally.opened, 2);
    assert_eq!(outcome.tally.held, 3);
    assert_eq!(outcome.model_calls, 2);
    assert_eq!(outcome.model_failures, 0);

    backend_server.abort();
    model_server.abort();
}

#[tokio::test]
async fn log_probe_cancels_sibling_loki_query_when_other_fails() {
    const LOG_ONLY_CONFIG: &str = r#"
[sentinel]
default_repo = "lorenzolfm/homelab"
grafana_url = "https://grafana.example"

[[log_probe]]
name = "error-burst"
datasource_uid = "loki"
selector = '{level="error"}'
"#;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let baseline_arrived = std::sync::Arc::new(tokio::sync::Notify::new());
    let baseline_closed = std::sync::Arc::new(tokio::sync::Notify::new());
    let arrived_srv = std::sync::Arc::clone(&baseline_arrived);
    let closed_srv = std::sync::Arc::clone(&baseline_closed);

    let server = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let arrived = std::sync::Arc::clone(&arrived_srv);
            let closed = std::sync::Arc::clone(&closed_srv);
            tokio::spawn(async move {
                let req = read_request(&mut stream).await;
                let path = req.target.split('?').next().unwrap_or_default();
                if path == "/api/datasources/proxy/uid/loki/loki/api/v1/query"
                    && req.target.contains("offset")
                {
                    arrived.notify_one();
                    let mut buf = [0_u8; 64];
                    while stream.read(&mut buf).await.is_ok_and(|n| n > 0) {}
                    closed.notify_one();
                    return;
                }
                let (status, body) = match (req.method.as_str(), path) {
                    ("GET", "/api/datasources/proxy/uid/loki/loki/api/v1/query") => {
                        tokio::time::timeout(std::time::Duration::from_secs(5), arrived.notified())
                            .await
                            .expect("baseline query must arrive concurrently with current query");
                        (500, r#"{"status":"error","error":"boom"}"#.to_owned())
                    },
                    ("GET", "/repos/lorenzolfm/homelab/issues") => (200, "[]".to_owned()),
                    _ => (404, "{}".to_owned()),
                };
                let response = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.shutdown().await.unwrap();
            });
        }
    });

    let config = sentinel::config::parse(LOG_ONLY_CONFIG).unwrap();
    let base_url = format!("http://{address}");
    let grafana = crate::sentinel::grafana::Grafana::new(
        client(&base_url, "application/json").with_timeout(std::time::Duration::from_secs(10)),
    );
    let github = crate::sentinel::github::GitHub::new(client(&base_url, "application/json"));
    let clients = crate::sentinel::sweep::Clients {
        pool: None,
        grafana: &grafana,
        github: &github,
        login: Some(LOGIN),
        mcp: None,
        model: None,
    };
    let mut budget = sentinel::explain::CallBudget::new(0);
    let mut out = Vec::new();
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        crate::sentinel::sweep::sweep(
            &config,
            &clients,
            &mut budget,
            now(),
            crate::sentinel::sweep::Options::default(),
            &mut out,
        ),
    )
    .await
    .expect("failing current Loki query must cancel stalled baseline query promptly")
    .unwrap();
    assert_eq!(outcome.probe_failures, 1);
    assert!(!outcome.clean());
    tokio::time::timeout(std::time::Duration::from_secs(2), baseline_closed.notified())
        .await
        .expect("cancelled baseline query must close its connection");
    server.abort();
}

#[tokio::test]
async fn project_log_probe_caps_sampled_subjects_and_tags_project_findings() {
    fn route(method: &str, target: &str, body: &str) -> (u16, String) {
        if target.starts_with("/api/datasources/proxy/uid/loki/loki/api/v1/query?")
            && !target.contains("offset")
        {
            let names: Vec<String> = (0..25).map(|index| format!("service-{index:02}")).collect();
            let series: Vec<(&str, &str, &str)> =
                names.iter().map(|name| ("service_name", name.as_str(), "30")).collect();
            return (200, vector(&series));
        }
        homelab(method, target, body)
    }
    let fake = Fake::start(route).await;
    let grafana = crate::sentinel::grafana::Grafana::new(client(&fake.url, "application/json"));
    let data_source_id = database::types::DataSourceId::try_from(1).unwrap();
    let mut sources = crate::sentinel::sweep::ConnectedGrafanas::new();
    sources.insert(data_source_id, Ok(grafana));
    let target = features::sentinel::observability::ProjectProbeTarget {
        project_slug: "garimpo".to_owned(),
        project_repo: sentinel::config::Repo::parse("lorenzolfm/garimpo").unwrap(),
        probe_name: sentinel::config::ProbeName::parse("project-errors").unwrap(),
        dispatch: features::sentinel::observability::ProjectProbeDispatch::Logs,
        data_source_id,
        datasource_uid: sentinel::config::DatasourceUid::parse("loki").unwrap(),
        query: r#"{namespace="default"}"#.to_owned(),
        window_seconds: database::types::observability::ObservabilityWindowSeconds::new(3600)
            .unwrap(),
        severity: sentinel::finding::Severity::Warning,
        default_subject: "garimpo".to_owned(),
    };
    let observed =
        crate::sentinel::sweep::observe_project_probes(vec![target], &sources, now()).await;
    assert_eq!(observed.failures, []);
    assert_eq!(observed.findings.len(), 25);
    assert!(observed.findings.iter().all(|finding| finding.project_slug() == Some("garimpo")));
    let sampled =
        fake.seen().into_iter().filter(|seen| seen.target.contains("/query_range?")).count();
    assert_eq!(sampled, crate::sentinel::sweep::SAMPLED_SUBJECTS_MAX);
}
