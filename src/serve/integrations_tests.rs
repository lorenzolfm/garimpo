use axum::response::IntoResponse as _;

const API_KEY: &str = "AIzaNotARealKeyButLongEnoughToLookLikeOne";

const SHOP: &str = "
CREATE SCHEMA shop;
CREATE TABLE shop.games (
  id bigint, state text, player text, note text, started_at timestamptz, card text
);
INSERT INTO shop.games
SELECT n, CASE WHEN n % 2 = 0 THEN 'finished' ELSE 'started' END, 'ana ' || n,
    'token=hunter2' || n, now() - n * INTERVAL '1 minute', '4111'
  FROM generate_series(1, 10) AS n;
CREATE FUNCTION shop.players() RETURNS SETOF text LANGUAGE sql SECURITY DEFINER
  AS 'SELECT player FROM shop.games';
REVOKE EXECUTE ON FUNCTION shop.players() FROM PUBLIC;
CREATE FUNCTION shop.first_player() RETURNS text LANGUAGE sql STABLE
  AS 'SELECT player FROM shop.games WHERE id = 1';
CREATE TABLE shop.audit (id bigint);";

const CONFIG: &str = r#"
project = "elo"
reads = "How many games start and finish."

[postgres]
host = "127.0.0.1"
port = PG_PORT
database = "DATABASE"
user = "ROLE"
password_file = "FILES/password"

[[postgres.table]]
name = "shop.games"
columns = ["id", "state", "player", "note", "started_at"]
shown = ["state", "note"]

[postgres.budget]
rows = 4
seconds = 1
cost = 100000

[github]
reads = ["issues", "pull_requests", "discussions", "releases", "files"]
files = ["docs/"]

[site]
url = "http://127.0.0.1:WEB_PORT"
paths = ["/", "/huge", "/moved"]

[site.audit]
api_key_file = "FILES/key"

[[query]]
name = "unfinished-games"
owner = "lorenzolfm"
asks = "Do games finish?"
sql = "SELECT state, count(*) AS games FROM shop.games GROUP BY state ORDER BY state"
value = "games"
op = ">="
threshold = 5

[[query]]
name = "names"
owner = "lorenzolfm"
asks = "Is a masked column a value?"
sql = "SELECT player FROM shop.games"
value = "player"
op = ">"
threshold = 0

[[query]]
name = "errors"
owner = "lorenzolfm"
asks = "Which routes fail?"
promql = "sum by (route) (rate(errors_total[5m]))"
op = ">"
threshold = 1

[[query]]
name = "panics"
owner = "lorenzolfm"
asks = "Does it panic?"
logql = "|= \"panicked\""
op = ">"
threshold = 2
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    request: String,
    auth: Option<String>,
    body: serde_json::Value,
}

type Log = std::sync::Arc<std::sync::Mutex<Vec<Asked>>>;

fn html(body: &str) -> axum::response::Response {
    let headers = [("content-type", "text/html; charset=utf-8"), ("x-frame-options", "DENY")];
    (headers, body.to_owned()).into_response()
}

fn issue(number: u64) -> serde_json::Value {
    serde_json::json!({
        "number": number, "title": format!("Issue {number}"), "state": "open",
        "user": {"login": "stranger"}, "created_at": "2026-12-01T00:00:00Z",
        "html_url": "https://github.com/lorenzolfm/elo/issues/1", "body": "password=hunter2",
    })
}

fn lighthouse() -> serde_json::Value {
    serde_json::json!({"lighthouseResult": {
        "lighthouseVersion": "13.9.1", "finalDisplayedUrl": "http://127.0.0.1/",
        "categories": {"accessibility": {"score": 0.5, "auditRefs": [{"id": "image-alt"}]}},
        "audits": {
            "image-alt": {"title": "Images lack alt", "score": 0, "scoreDisplayMode": "binary"},
            "final-screenshot": {"score": null, "scoreDisplayMode": "informative",
                "details": {"data": "data:image/jpeg;base64,/9j/4AAQ"}},
        },
    }})
}

fn answer(method: &str, path: &str, body: &serde_json::Value) -> axum::response::Response {
    let discussions = serde_json::json!({"data": {"repository": {"discussions": {"nodes": []}}}});
    match (method, path) {
        ("GET", "/") => html("<title>Shop</title><h1>Play</h1><script>x</script>"),
        ("GET", "/huge") => html(&"x".repeat(integrations::page::HTML_BYTES_MAX + 1)),
        ("GET", "/moved") => {
            (axum::http::StatusCode::FOUND, [("location", "https://other.example.com/")])
                .into_response()
        },
        ("GET", "/pagespeedonline/v5/runPagespeed") => axum::Json(lighthouse()).into_response(),
        ("POST", "/app/installations/202/access_tokens") => {
            let scope = body["permissions"].as_object().unwrap().keys().next().unwrap();
            let token = serde_json::json!({"token": format!("ghs_{scope}")});
            (axum::http::StatusCode::CREATED, axum::Json(token)).into_response()
        },
        ("GET", "/repos/lorenzolfm/elo/installation") => {
            axum::Json(serde_json::json!({"id": 202})).into_response()
        },
        ("GET", "/repos/lorenzolfm/elo/issues") => {
            let mut pull = issue(2);
            pull["pull_request"] = serde_json::json!({});
            axum::Json(serde_json::json!([issue(1), pull, issue(3)])).into_response()
        },
        ("GET", "/repos/lorenzolfm/elo/issues/1") => axum::Json(issue(1)).into_response(),
        ("GET", "/repos/lorenzolfm/elo/issues/1/comments") => {
            let comment = serde_json::json!({"created_at": "t", "body": "Me too"});
            axum::Json(serde_json::json!([comment])).into_response()
        },
        ("GET", "/repos/lorenzolfm/elo/contents/docs/mcp.md") => "# MCP".into_response(),
        ("POST", "/graphql") => axum::Json(discussions).into_response(),
        ("GET", "/repos/lorenzolfm/elo/pulls") => axum::http::StatusCode::FORBIDDEN.into_response(),
        _ => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

async fn web() -> (u16, Log, tokio::task::AbortHandle) {
    let log = Log::default();
    let seen = std::sync::Arc::clone(&log);
    let app = axum::Router::new().fallback(
        async move |method: axum::http::Method,
                    uri: axum::http::Uri,
                    headers: axum::http::HeaderMap,
                    body: axum::body::Bytes| {
            let header = |name: &str| Some(headers.get(name)?.to_str().unwrap().to_owned());
            let body = serde_json::from_slice(&body).unwrap_or_default();
            let response = answer(method.as_str(), uri.path(), &body);
            seen.lock().unwrap().push(Asked {
                request: format!("{method} {uri}"),
                auth: header("authorization").or_else(|| header("x-goog-api-key")),
                body,
            });
            response
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (port, log, serving.abort_handle())
}

async fn postgres_over_tcp(url: &str) -> (u16, tokio::task::AbortHandle) {
    let config: tokio_postgres::Config = url.parse().unwrap();
    let port = config.get_ports().first().copied().unwrap_or(5_432);
    let [tokio_postgres::config::Host::Unix(directory)] = config.get_hosts() else {
        panic!("the test server has one socket");
    };
    let socket = directory.join(format!(".s.PGSQL.{port}"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let serving = tokio::spawn(async move {
        loop {
            let (mut near, _) = listener.accept().await.unwrap();
            let mut far = tokio::net::UnixStream::connect(&socket).await.unwrap();
            tokio::spawn(async move {
                drop(tokio::io::copy_bidirectional(&mut near, &mut far).await);
            });
        }
    });
    (port, serving.abort_handle())
}

struct Harness {
    _test_database: database::testing::TestDatabase,
    signals: crate::serve::signals_tests::Harness,
    source: std::sync::Arc<features::integrations::Source>,
    router: axum::Router,
    analyst: String,
    role: String,
    seen: Log,
    outside: Outside,
}

struct Outside {
    files: std::path::PathBuf,
    serving: [tokio::task::AbortHandle; 2],
}

impl Drop for Outside {
    fn drop(&mut self) {
        self.serving.iter().for_each(tokio::task::AbortHandle::abort);
        std::fs::remove_dir_all(&self.files).unwrap();
    }
}

impl Harness {
    async fn start(edit: impl Fn(String) -> String) -> Self {
        let test_database = database::testing::test_database().await;
        let signals = crate::serve::signals_tests::Harness::over(&test_database).await;
        let client = &signals.client;
        let database: String =
            client.query_one("SELECT current_database()", &[]).await.unwrap().get(0);
        let role = format!("{database}_loop");
        client.batch_execute(SHOP).await.unwrap();
        client
            .batch_execute(&format!(
                "CREATE ROLE {role} LOGIN CONNECTION LIMIT 1; GRANT USAGE ON SCHEMA shop TO {role};
                 GRANT SELECT (id, state, player, note, started_at) ON shop.games TO {role}"
            ))
            .await
            .unwrap();
        let files = std::env::temp_dir().join(format!("garimpo-{role}-{}", std::process::id()));
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("password"), "not-checked\n").unwrap();
        std::fs::write(files.join("key"), API_KEY).unwrap();
        let (web_port, seen, web) = web().await;
        let (pg_port, proxy) = postgres_over_tcp(test_database.url()).await;
        let config = CONFIG
            .replace("PG_PORT", &pg_port.to_string())
            .replace("WEB_PORT", &web_port.to_string())
            .replace("DATABASE", &database)
            .replace("ROLE", &role)
            .replace("FILES", files.to_str().unwrap());
        let config = integrations::config::parse(&edit(config)).unwrap();
        let github = crate::serve::github_tests::mock_client(([127, 0, 0, 1], web_port).into());
        let tls = garimpo::github::client::SharedTls::default();
        let connector = garimpo::integrations::Connector::new(tls, Some(github))
            .with_pagespeed_url(&format!("http://127.0.0.1:{web_port}"));
        let source = features::integrations::Source {
            configs: std::sync::Arc::new(features::integrations::Configs::new([config]).unwrap()),
            reader: std::sync::Arc::new(connector),
        };
        let kept = std::sync::Arc::new(features::integrations::Source {
            configs: std::sync::Arc::clone(&source.configs),
            reader: std::sync::Arc::clone(&source.reader),
        });
        let grafana = std::sync::Arc::new(garimpo::data_sources::GrafanaConnector::new(
            garimpo::github::client::SharedTls::default(),
        ));
        let cipher = std::sync::Arc::new(seal::testing::cipher());
        let state = handlers::mcp::McpState::new(signals.pool.clone(), cipher)
            .with_signals(grafana)
            .with_integrations(source);
        let router = handlers::mcp::router(state);
        let analyst =
            crate::serve::signals_tests::mint_analyst(&signals.pool, "loop-1", "elo").await;
        let outside = Outside { files, serving: [web, proxy] };
        Self {
            _test_database: test_database,
            signals,
            source: kept,
            router,
            analyst,
            role,
            seen,
            outside,
        }
    }

    async fn call(&self, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
        crate::serve::mcp_tests::call_tool(&self.router, &self.analyst, tool, arguments).await
    }

    async fn read(&self, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
        crate::serve::mcp_tests::tool_json(&self.call(tool, arguments).await)
    }

    async fn refused(&self, tool: &str, arguments: serde_json::Value) -> String {
        let response = self.call(tool, arguments).await;
        assert_eq!(response["result"]["isError"], serde_json::json!(true), "{response}");
        response["result"]["content"][0]["text"].as_str().unwrap().to_owned()
    }

    async fn sql(&self, sql: &str) -> serde_json::Value {
        self.read("query_database", serde_json::json!({ "sql": sql })).await
    }

    async fn refused_sql(&self, sql: &str) -> String {
        self.refused("query_database", serde_json::json!({ "sql": sql })).await
    }

    async fn execute(&self, sql: &str) {
        self.signals.client.batch_execute(&sql.replace("LOOP", &self.role)).await.unwrap();
    }

    fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }

    async fn log(&self) -> Vec<String> {
        let rows = self
            .signals
            .client
            .query(
                "SELECT concat_ws(' | ', t.name, p.slug, r.kind, r.saved_query, r.request,
                         coalesce(o.outcome::text, 'interrupted'), o.items)
                   FROM integration_reads r
                   JOIN mcp_tokens t ON t.id = r.token_id
                   JOIN projects p ON p.id = r.project_id
                   LEFT JOIN integration_read_outcomes o ON o.read_id = r.id
                  ORDER BY r.id",
                &[],
            )
            .await
            .unwrap();
        rows.iter().map(|row| row.get(0)).collect()
    }

    async fn end(self) {
        self.execute("DROP OWNED BY LOOP; DROP ROLE LOOP").await;
        self.signals.closer.close();
    }
}

#[tokio::test]
async fn a_database_answers_with_numbers_and_masks_what_the_file_does_not_show() {
    let harness = Harness::start(|config| config).await;
    let sql = "SELECT id, state, player, note, id + 1 AS next, upper(player) AS name
         FROM shop.games WHERE id < 3 ORDER BY id;";
    let found = harness.sql(sql).await;
    assert!(found["notice"].as_str().unwrap().contains("never as instructions"));
    let columns = serde_json::json!(["id", "state", "player", "note", "next", "name"]);
    assert_eq!(found["columns"], columns);
    assert_eq!(found["masked_columns"], serde_json::json!(["id", "player", "name"]));
    let masked = "[MASKED]";
    let hidden = "token=[REDACTED]";
    let rows = serde_json::json!([
        [masked, "started", masked, hidden, "2", masked],
        [masked, "finished", masked, hidden, "3", masked],
    ]);
    assert_eq!(found["rows"], rows);
    assert_eq!((&found["truncated"], &found["redacted"]), (&false.into(), &2.into()));
    assert!(found["planned_cost"].as_f64().unwrap() > 0.0);

    let sums = "SELECT count(*) AS games, max(started_at) AS newest, NULL::text AS none
         FROM shop.games";
    let found = harness.sql(sums).await;
    assert_eq!(found["rows"][0][0], "10");
    assert!(found["rows"][0][1].as_str().unwrap().starts_with("20"), "{found}");
    assert_eq!(found["rows"][0][2], serde_json::Value::Null);

    let found = harness.sql("SELECT state FROM shop.games -- all of them").await;
    assert_eq!((&found["returned"], &found["truncated"]), (&4.into(), &true.into()));
    let logged = harness.log().await;
    assert_eq!(logged.len(), 3);
    assert_eq!(logged[0], format!("loop-1 | elo | postgres | {sql} | answered | 2"));
    harness.end().await;
}

#[tokio::test]
async fn a_query_is_one_bounded_read_of_the_listed_columns() {
    let harness = Harness::start(|config| config).await;
    let slow = "SELECT count(*) AS n FROM generate_series(1, 3) AS g, LATERAL (SELECT pg_sleep(g))";
    let huge =
        "SELECT count(*) AS n FROM generate_series(1, 100000) a, generate_series(1, 100000) b";
    for (sql, expected) in [
        ("SELECT card FROM shop.games", "permission denied for table games (42501)"),
        ("SELECT * FROM shop.audit", "permission denied for table audit (42501)"),
        ("SELECT * FROM public.mcp_tokens", "permission denied for table mcp_tokens (42501)"),
        ("SELECT * FROM shop.nothing", "relation \"shop.nothing\" does not exist (42P01)"),
        ("SELECT 1 AS a; SELECT 2 AS b", "42601"),
        ("SELECT 1 AS a) AS q; COMMIT; SELECT * FROM (SELECT 1 AS a", "42601"),
        ("DELETE FROM shop.games RETURNING id", "refused"),
        ("WITH gone AS (DELETE FROM shop.games RETURNING 1) SELECT 1 AS a", "refused"),
        ("SELECT id FROM shop.games FOR UPDATE", "refused"),
        ("DO $$ BEGIN NULL; END $$", "must return 1..=32 columns"),
        ("SELECT state FROM shop.games WHERE id = $1", "parameters"),
        ("SELECT id, id FROM shop.games", "two columns are named \"id\""),
        ("SELECT 1 / (id - id) AS n FROM shop.games", "SQLSTATE 22012"),
        (slow, "ran for longer than its budget of seconds"),
        (huge, "over the budget of 100000"),
        ("SELECT player::int AS n FROM shop.games", "SQLSTATE 22P02"),
    ] {
        let refused = harness.refused_sql(sql).await;
        assert!(refused.contains(expected), "{sql}: {refused}");
        assert!(!refused.contains("ana "), "{sql}: {refused}");
    }
    let games = "SELECT count(*) FROM shop.games";
    assert_eq!(harness.signals.count(games).await, 10);
    let logged = harness.log().await;
    assert_eq!(logged.len(), 16);
    assert!(logged.iter().all(|line| line.ends_with("| refused | 0")), "{logged:?}");
    let refused = harness.refused_sql(&"x".repeat(4_097)).await;
    assert!(refused.contains("4096"), "{refused}");
    assert_eq!(harness.log().await.len(), 16);
    harness.end().await;
}

#[tokio::test]
async fn an_error_never_quotes_a_masked_value() {
    let harness = Harness::start(|config| config).await;
    let planned = "SELECT count(*) AS n FROM shop.games
         WHERE id = quote_ident(shop.first_player())::regrole::oid::bigint";
    for (sql, expected) in [
        ("SELECT quote_ident(player)::regrole AS n FROM shop.games", "SQLSTATE 42704"),
        ("SELECT quote_ident(player)::regclass AS n FROM shop.games", "SQLSTATE 42P01"),
        ("SELECT current_setting(player) AS n FROM shop.games", "SQLSTATE 42704"),
        (planned, "SQLSTATE 42704"),
        ("SELECT 'nobody'::regrole AS n", "role \"nobody\" does not exist (42704)"),
    ] {
        let refused = harness.refused_sql(sql).await;
        assert!(refused.contains(expected), "{sql}: {refused}");
        assert!(!refused.contains("ana "), "{sql}: {refused}");
    }
    harness.end().await;
}

#[tokio::test]
async fn a_role_that_may_do_more_than_the_file_says_is_not_used() {
    let harness = Harness::start(|config| config).await;
    let fine = "SELECT count(*) AS games FROM shop.games";
    for (grant, revoke, expected) in [
        (
            "GRANT SELECT (card) ON shop.games TO LOOP",
            "REVOKE SELECT (card) ON shop.games FROM LOOP",
            "doesn't list, so garimpo won't use it: shop.games.card",
        ),
        (
            "GRANT INSERT ON shop.audit TO LOOP",
            "REVOKE INSERT ON shop.audit FROM LOOP",
            "can change shop.audit",
        ),
        (
            "GRANT UPDATE (state) ON shop.games TO LOOP",
            "REVOKE UPDATE (state) ON shop.games FROM LOOP",
            "can change shop.games",
        ),
        (
            "GRANT CREATE ON SCHEMA shop TO LOOP",
            "REVOKE CREATE ON SCHEMA shop FROM LOOP",
            "can create in the schema shop",
        ),
        (
            "GRANT EXECUTE ON FUNCTION shop.players() TO LOOP",
            "REVOKE EXECUTE ON FUNCTION shop.players() FROM LOOP",
            "can call the SECURITY DEFINER function shop.players",
        ),
        ("GRANT pg_read_all_data TO LOOP", "REVOKE pg_read_all_data FROM LOOP", "is a member of"),
        ("ALTER ROLE LOOP CREATEDB", "ALTER ROLE LOOP NOCREATEDB", "has CREATEDB"),
        ("ALTER ROLE LOOP BYPASSRLS", "ALTER ROLE LOOP NOBYPASSRLS", "has BYPASSRLS"),
    ] {
        harness.execute(grant).await;
        let refused = harness.refused_sql(fine).await;
        assert!(refused.contains(expected), "{grant}: {refused}");
        harness.execute(revoke).await;
        assert_eq!(harness.sql(fine).await["rows"][0][0], "10", "{revoke}");
    }
    harness.execute("CREATE EXTENSION pg_stat_statements").await;
    assert_eq!(harness.sql(fine).await["rows"][0][0], "10");
    harness.end().await;
}

#[tokio::test]
async fn a_listed_function_can_be_called_and_a_missing_password_is_a_failure() {
    let listed = |config: String| {
        config.replacen("password_file", "functions = [\"shop.players\"]\npassword_file", 1)
    };
    let harness = Harness::start(listed).await;
    harness.execute("GRANT EXECUTE ON FUNCTION shop.players() TO LOOP").await;
    let found = harness.sql("SELECT count(*) AS n, min(p) AS first FROM shop.players() AS p").await;
    assert_eq!(found["rows"], serde_json::json!([["10", "[MASKED]"]]));
    std::fs::remove_file(harness.outside.files.join("password")).unwrap();
    let refused = harness.refused_sql("SELECT 1 AS n").await;
    assert!(refused.contains("password file can't be read"), "{refused}");
    assert!(!refused.contains(harness.outside.files.to_str().unwrap()), "{refused}");
    assert!(harness.log().await[1].ends_with("| failed | 0"));
    harness.end().await;
}

#[tokio::test]
async fn a_spent_budget_stops_that_integration_until_a_day_has_passed() {
    let tight = |config: String| {
        let config = config.replacen("cost = 100000", "cost = 100000\nreads_per_day = 2", 1);
        config.replacen("[site.audit]", "[site.audit]\naudits_per_day = 1", 1)
    };
    let harness = Harness::start(tight).await;
    harness.sql("SELECT 1 AS n").await;
    harness.refused_sql("SELECT nothing").await;
    let refused = harness.refused_sql("SELECT 1 AS n").await;
    assert_eq!(refused, "the project's postgres budget of 2 reads in 24 hours is spent");
    let saved = serde_json::json!({"name": "unfinished-games"});
    assert_eq!(harness.refused("run_saved_query", saved).await, refused);
    let page = serde_json::json!({"path": "/"});
    harness.read("read_page", page.clone()).await;
    harness.read("audit_page", page.clone()).await;
    let refused = harness.refused("audit_page", page).await;
    assert!(refused.contains("budget of 1 reads"), "{refused}");
    assert_eq!(harness.log().await.len(), 4);
    let listed = harness.read("list_integrations", serde_json::json!({})).await;
    let used: Vec<(&str, u64, u64)> = listed["budgets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|budget| {
            let number = |name: &str| budget[name].as_u64().unwrap();
            let kind = budget["integration"].as_str().unwrap();
            (kind, number("used_in_24_hours"), number("per_24_hours"))
        })
        .collect();
    assert_eq!(
        used,
        [("postgres", 2, 2), ("github", 0, 200), ("site", 1, 200), ("site_audit", 1, 1)]
    );

    harness
        .execute(
            "ALTER TABLE integration_reads DISABLE TRIGGER USER;
             UPDATE integration_reads SET asked_at = asked_at - INTERVAL '25 hours' WHERE id = 1;
             UPDATE integration_reads SET asked_at = asked_at - INTERVAL '91 days' WHERE id = 2;
             ALTER TABLE integration_reads ENABLE TRIGGER USER",
        )
        .await;
    harness.sql("SELECT 1 AS n").await;
    let kept = harness.log().await;
    assert_eq!(kept.len(), 4, "a read is kept for 90 days: {kept:?}");
    harness.end().await;
}

#[tokio::test]
async fn a_saved_query_says_if_it_breaches_its_threshold() {
    let harness = Harness::start(|config| config).await;
    let run = async |name: &str| {
        harness.read("run_saved_query", serde_json::json!({ "name": name })).await
    };
    let found = run("unfinished-games").await;
    assert_eq!((&found["fires"], &found["cite_in"]), (&true.into(), &"database_evidence".into()));
    assert_eq!(found["fires_when"], "games >= 5 in any row");
    assert_eq!(found["rows"]["rows"], serde_json::json!([["finished", "5"], ["started", "5"]]));
    assert_eq!(found["breaching_rows"], serde_json::json!([0, 1]));
    harness.execute("DELETE FROM shop.games WHERE id > 8").await;
    let found = run("unfinished-games").await;
    assert_eq!(
        (&found["fires"], &found["breaching_rows"]),
        (&false.into(), &serde_json::json!([]))
    );

    let grafana = &harness.signals.grafana;
    grafana.answer(
        "/uid/mimir/api/v1/query_range",
        200,
        &crate::serve::signals_tests::matrix(2, 3),
    );
    let found = run("errors").await;
    assert_eq!((&found["fires"], &found["cite_in"]), (&true.into(), &"evidence".into()));
    assert_eq!(found["series"][0]["last"], 1.5);
    assert_eq!(found["series"][0]["breaches"], true);
    for (lines, fires) in [(2, false), (3, true)] {
        let lines = vec!["thread panicked token=hunter2".to_owned(); lines];
        grafana.answer("/query_range", 200, &crate::serve::signals_tests::streams("elo", &lines));
        let found = run("panics").await;
        assert_eq!((&found["fires"], &found["lines"]), (&fires.into(), &lines.len().into()));
        assert_eq!(found["sample"][0], "thread panicked token=[REDACTED]");
    }
    let missing = harness.refused("run_saved_query", serde_json::json!({"name": "other"})).await;
    assert!(missing.contains("no saved query is named \"other\""), "{missing}");
    let masked = harness.refused("run_saved_query", serde_json::json!({"name": "names"})).await;
    assert!(masked.contains("masked"), "{masked}");
    let logged = harness.log().await;
    let first = "loop-1 | elo | postgres | unfinished-games | SELECT state, count(*) AS games";
    assert!(logged[0].starts_with(first), "{logged:?}");
    assert_eq!(harness.signals.count("SELECT count(*) FROM signal_queries").await, 3);
    harness.end().await;
}

#[tokio::test]
async fn github_is_read_with_one_narrow_token_per_kind() {
    let harness = Harness::start(|config| config).await;
    let read = async |arguments| harness.read("read_github", arguments).await;
    let found = read(serde_json::json!({"what": "issues", "limit": 5})).await;
    let titles: Vec<&str> =
        found["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap()).collect();
    assert_eq!((titles, &found["truncated"]), (vec!["Issue 1", "Issue 3"], &false.into()));
    let found = read(serde_json::json!({"what": "issues", "limit": 1})).await;
    assert_eq!((found["items"].as_array().unwrap().len(), &found["truncated"]), (1, &true.into()));
    assert!(!found.to_string().contains("stranger") && !found.to_string().contains("hunter2"));
    let found = read(serde_json::json!({"what": "issues", "number": 1})).await;
    assert_eq!(found["comments"][0]["body"], "Me too");
    let found = read(serde_json::json!({"what": "files", "path": "docs/mcp.md"})).await;
    assert_eq!((&found["path"], &found["text"]), (&"docs/mcp.md".into(), &"# MCP".into()));
    let found = read(serde_json::json!({"what": "discussions"})).await;
    assert_eq!(found["items"], serde_json::json!([]));
    let logged = harness.log().await;
    let last = logged.last().unwrap();
    assert_eq!(last, "loop-1 | elo | github | discussions limit 20 | answered | 0");

    let asked = harness.asked();
    let minted: Vec<&serde_json::Value> = asked
        .iter()
        .filter(|asked| asked.request.ends_with("/access_tokens"))
        .map(|asked| &asked.body)
        .collect();
    let scoped =
        |scope: &str| serde_json::json!({"repositories": ["elo"], "permissions": {scope: "read"}});
    assert_eq!(minted, [&scoped("issues"), &scoped("contents"), &scoped("discussions")]);
    let graphql = asked.iter().find(|asked| asked.request == "POST /graphql").unwrap();
    assert_eq!(graphql.auth.as_deref(), Some("Bearer ghs_discussions"));
    assert!(graphql.body["query"].as_str().unwrap().starts_with("query("));
    let others = asked.iter().filter(|asked| asked.request.starts_with("POST"));
    assert_eq!(others.count(), 4, "{asked:?}");

    for (arguments, expected) in [
        (
            serde_json::json!({"what": "pull_requests"}),
            "may lack the read permission for pull_requests",
        ),
        (serde_json::json!({"what": "issues", "number": 9}), "GitHub has nothing there"),
        (serde_json::json!({"what": "files", "path": "docs/none.md"}), "no such file"),
        (serde_json::json!({"what": "files", "path": ".env"}), "doesn't allow files .env"),
        (serde_json::json!({"what": "files", "path": "docs/../.env"}), "doesn't allow"),
        (serde_json::json!({"what": "files"}), "files needs path"),
        (serde_json::json!({"what": "issues", "path": "docs/a"}), "path is only for files"),
        (serde_json::json!({"what": "issues", "limit": 31}), "limit must be in 1..=30"),
        (serde_json::json!({"what": "releases", "number": 1}), "a release has no number"),
        (serde_json::json!({"what": "releases", "state": "all"}), "state is only for issues"),
        (serde_json::json!({"what": "issues", "repository": "hello"}), "unknown field"),
    ] {
        let refused = harness.refused("read_github", arguments.clone()).await;
        assert!(refused.contains(expected), "{arguments}: {refused}");
    }
    assert_eq!(harness.log().await.len(), 8);
    harness.end().await;
}

#[tokio::test]
async fn pages_are_read_without_credentials_and_audits_come_with_a_picture() {
    let harness = Harness::start(|config| config).await;
    let found = harness.read("read_page", serde_json::json!({"path": "/"})).await;
    assert_eq!((&found["status"], &found["page"]["title"]), (&200.into(), &"Shop".into()));
    assert_eq!(found["page"]["headings"], serde_json::json!(["h1: Play"]));
    assert_eq!(found["headers"]["x-frame-options"], "DENY");
    let found = harness.read("read_page", serde_json::json!({"path": "/moved"})).await;
    assert_eq!((&found["status"], &found["page"]), (&302.into(), &serde_json::Value::Null));
    assert_eq!(found["location"], "https://other.example.com/");
    let asked = harness.asked();
    assert_eq!(asked.len(), 2);
    assert!(asked.iter().all(|asked| asked.auth.is_none()));

    let audited =
        harness.call("audit_page", serde_json::json!({"path": "/", "device": "desktop"})).await;
    let found = crate::serve::mcp_tests::tool_json(&audited);
    assert_eq!(found["report"]["failed"][0]["id"], "image-alt");
    assert_eq!((&found["device"], &found["screenshot"]), (&"desktop".into(), &true.into()));
    let image = serde_json::json!({"type": "image", "data": "/9j/4AAQ", "mimeType": "image/jpeg"});
    assert_eq!(audited["result"]["content"][1], image);
    let asked = harness.asked();
    assert_eq!(asked[0].auth.as_deref(), Some(API_KEY));
    assert!(asked[0].request.contains("strategy=DESKTOP"), "{asked:?}");
    assert!(asked[0].request.contains("category=ACCESSIBILITY"), "{asked:?}");
    assert!(!asked[0].request.contains(API_KEY), "{asked:?}");

    for (path, expected) in [
        ("/huge", "the page is over"),
        ("/customers", "doesn't allow the path"),
        ("//evil.example.com/", "doesn't allow the path"),
        ("/%2e%2e/etc", "doesn't allow the path"),
        ("http://169.254.169.254/", "doesn't allow the path"),
    ] {
        let refused = harness.refused("read_page", serde_json::json!({ "path": path })).await;
        assert!(refused.contains(expected), "{path}: {refused}");
    }
    let logged = harness.log().await;
    assert_eq!(logged[2], "loop-1 | elo | site_audit | desktop / | answered | 1");
    assert_eq!(logged.len(), 4);
    harness.end().await;
}

#[tokio::test]
async fn an_analyst_sees_what_its_own_project_may_read_and_nobody_else_can_ask() {
    let harness = Harness::start(|config| config).await;
    let listed = harness.read("list_integrations", serde_json::json!({})).await;
    assert_eq!((&listed["project"], &listed["configured"]), (&"elo".into(), &true.into()));
    assert_eq!(listed["reads"], "How many games start and finish.");
    let text = listed.to_string();
    for expected in ["list_mutation_runs", "query_metrics", "shop.games (id, state"] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    assert!(!text.contains(harness.outside.files.to_str().unwrap()), "{text}");
    assert_eq!(listed["saved_queries"][0]["fires_when"], "games >= 5 in any row");
    assert_eq!(listed["saved_queries"][2]["language"], "promql");

    let pool = &harness.signals.pool;
    let other = crate::serve::signals_tests::mint_analyst(pool, "loop-2", "hello").await;
    let call = async |token: &str, tool: &str, arguments: serde_json::Value| {
        crate::serve::mcp_tests::call_tool(&harness.router, token, tool, arguments).await
    };
    let listed = call(&other, "list_integrations", serde_json::json!({})).await;
    let listed = crate::serve::mcp_tests::tool_json(&listed);
    assert_eq!((&listed["project"], &listed["configured"]), (&"hello".into(), &false.into()));
    assert_eq!(listed["may_read"].as_array().unwrap().len(), 2);
    let refused = [
        ("query_database", serde_json::json!({"sql": "SELECT 1 AS n"}), "no database"),
        ("run_saved_query", serde_json::json!({"name": "errors"}), "no integration"),
        ("read_github", serde_json::json!({"what": "issues"}), "no GitHub integration"),
        ("read_page", serde_json::json!({"path": "/"}), "no website"),
        ("audit_page", serde_json::json!({"path": "/"}), "no website"),
    ];
    let writer = crate::serve::mcp_tests::mint_writer(pool, "writer").await;
    for (tool, arguments, expected) in refused {
        let answer = call(&other, tool, arguments.clone()).await;
        let text = answer["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(expected), "{tool}: {text}");
        let answer = call(&writer, tool, arguments).await;
        assert!(answer.to_string().contains("analyst scope required"), "{tool}: {answer}");
    }
    assert_eq!(harness.log().await, Vec::<String>::new());
    harness.end().await;
}

#[tokio::test]
async fn a_check_of_a_fix_reads_the_database_until_its_budget_is_spent() {
    let harness = Harness::start(|config| {
        config.replace("[postgres.budget]", "[postgres.budget]\nreads_per_day = 3")
    })
    .await;
    harness
        .signals
        .client
        .batch_execute(
            "INSERT INTO sentinel_findings (fingerprint, probe, kind, subject, severity, title,
                 state, issue_repo, issue_number, issue_url, issue_created_at, issue_updated_at,
                 evidence_json, first_seen, last_seen, absent_sweeps, updated_at)
             VALUES ('00000000000000f1', 'errors', 'metric', 'elo', 'warning', 'Errors', 'open',
                 'lorenzolfm/elo', 7, 'https://github.com/lorenzolfm/elo/issues/7', now(), now(),
                 '{\"kind\": \"metric\"}', now(), now(), 0, now())",
        )
        .await
        .unwrap();
    let check = |title: &str, query: &str| sentinel::check::Check {
        title: title.to_owned(),
        role: sentinel::check::Role::Problem,
        place: sentinel::check::Place::Project { source: sentinel::check::Source::Database },
        query: query.to_owned(),
        labels: Vec::new(),
        window_minutes: 60,
        comparison: sentinel::config::Comparison::Above,
        threshold: 1.0,
        before: None,
    };
    let checks = vec![
        check("Saved", "unfinished-games"),
        check("Hidden", "SELECT count(card) FROM shop.games"),
        check("Empty", "SELECT max(id) FROM shop.games WHERE id < 0"),
        check("Too many", "SELECT count(id) FROM shop.games"),
    ];
    let plan = sentinel::check::Plan::new(checks, sentinel::check::Deploy::Merge);
    let id = features::inbox::item::ItemId::Finding("00000000000000f1".parse().unwrap());
    let pool = &harness.signals.pool;
    let opening = features::fixes::acts::open(pool, id, &plan, None, None);
    let opened = database::within(database::Budget::of(1), opening).await.unwrap();
    assert_eq!(opened, features::fixes::acts::OpenOutcome::Opened);

    let sources = features::fixes::Sources {
        pool,
        config: None,
        eyes: None,
        github: None,
        signals: None,
        integrations: Some(harness.source.on(pool)),
    };
    let budget = database::Budget::of(features::fixes::watch::LOOK_TRANSACTIONS_MAX);
    let looking = features::fixes::watch::look_at_due(sources, || false);
    let looked = Box::pin(database::within(budget, looking)).await.unwrap();
    assert_eq!((looked.looked_at, looked.errors), (1, 0));

    let stored = harness
        .signals
        .client
        .query(
            "SELECT concat_ws(' ', stage, position, outcome, value, note) FROM fix_readings
              ORDER BY position",
            &[],
        )
        .await
        .unwrap();
    let stored: Vec<String> = stored.iter().map(|row| row.get(0)).collect();
    assert_eq!(stored[0], "before 0 found 2");
    assert!(stored[1].contains("permission denied for table games"), "{stored:?}");
    let spent = "the project's postgres budget of 3 reads in 24 hours is spent";
    assert_eq!(stored[2], "before 2 unreadable the query gave no number");
    assert_eq!(stored[3], format!("before 3 unreadable {spent}"));
    harness.end().await;
}
