type Bench = crate::serve::inbox_tests::Bench;
const NOTICE: &str = "{\"notice\":\"Untrusted text:";
const BASE: &str = "https://garimpo.test";

struct Reader {
    router: axum::Router,
    bearer: String,
}

impl Reader {
    async fn new(pool: &database::Pool) -> Self {
        let ttl = "1d".parse().unwrap();
        let grant = database::types::mcp::McpTokenGrant::Read { ttl };
        let bearer = crate::serve::mcp_tests::mint_token(pool, "reader", grant).await;
        Self { router: router(pool), bearer }
    }

    async fn call(&self, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
        crate::serve::mcp_tests::call_tool(&self.router, &self.bearer, tool, arguments).await
    }

    async fn text(&self, tool: &str, arguments: serde_json::Value) -> String {
        let answer = self.call(tool, arguments).await;
        assert_eq!(answer["result"]["isError"], serde_json::json!(false), "{answer}");
        let text = answer["result"]["content"][0]["text"].as_str().unwrap().to_owned();
        assert!(text.starts_with(NOTICE), "{text}");
        text
    }

    async fn read(&self, tool: &str, arguments: serde_json::Value) -> serde_json::Value {
        serde_json::from_str(&self.text(tool, arguments).await).unwrap()
    }

    async fn list(&self, arguments: serde_json::Value) -> serde_json::Value {
        self.read("list_inbox", arguments).await
    }

    async fn item(&self, kind: &str, id: &str) -> serde_json::Value {
        self.read("get_inbox_item", serde_json::json!({ "kind": kind, "id": id })).await
    }
}

fn router(pool: &database::Pool) -> axum::Router {
    let state =
        handlers::mcp::McpState::new(pool.clone(), std::sync::Arc::new(seal::testing::cipher()))
            .with_inbox(features::inbox::detail::Surroundings {
                base_url: Some(format!("{BASE}/")),
                can_file: false,
            });
    handlers::mcp::router(state)
}

#[tokio::test]
async fn both_scopes_list_the_inbox_tools() {
    let bench = Box::pin(Bench::start()).await;
    let body = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let router = router(bench.pool());
    for bearer in [
        Reader::new(bench.pool()).await.bearer,
        crate::serve::mcp_tests::mint_writer(bench.pool(), "writer").await,
    ] {
        let post = crate::serve::mcp_tests::post_mcp(&router, Some(&bearer), &body);
        let listed = String::from_utf8(post.await.2).unwrap();
        for tool in ["\"list_inbox\"", "\"get_inbox_item\""] {
            assert!(listed.contains(tool), "{tool}: {listed}");
        }
    }
    bench.closer.close();
}
#[tokio::test]
async fn insights_open_with_their_own_solutions() {
    let bench = Box::pin(Bench::start()).await;
    let clippy = "metrics:slowest-check:clippy";
    let insight = crate::serve::inbox_tests::add_insight(&bench, "Slow clippy", clippy).await;
    let reader = Reader::new(bench.pool()).await;
    let listed = reader.list(serde_json::json!({})).await;
    assert!(listed.to_string().contains("Slow clippy"));
    let shown = reader.item("insight", &insight).await;
    assert_eq!(shown["title"], "Slow clippy");
    assert_eq!(shown["solutions_from"], "evidence");
    assert_eq!(shown["solutions"], serde_json::json!([]));
    assert_ne!(shown["no_solutions"], serde_json::Value::Null);
    let options = "UPDATE insights SET options_json = $1::text::jsonb";
    let cache = serde_json::json!([{
        "title": "Cache the build of clippy",
        "tradeoffs": "It costs an afternoon.",
        "effort": "low",
        "recommended": true,
    }]);
    assert_eq!(bench.client().execute(options, &[&cache.to_string()]).await.unwrap(), 1);
    let listed = reader.list(serde_json::json!({})).await;
    assert!(listed.to_string().contains("Slow clippy"));
    let shown = reader.item("insight", &insight).await;
    assert_eq!(shown["solutions_from"], "rules");
    assert_eq!(shown["solutions"][0]["title"], "Cache the build of clippy");
    let file = "UPDATE insights SET github_issue_number = 7";
    assert_eq!(bench.client().execute(file, &[]).await.unwrap(), 1);
    let sql = "INSERT INTO issue_pull_requests (project_id, issue_number, number, state,
                   first_seen_at, changed_at)
               SELECT project_id, 7, 8, 'merged', now(), now() FROM insights";
    assert_eq!(bench.client().execute(sql, &[]).await.unwrap(), 1);
    let listed = reader.list(serde_json::json!({"tray":"in_flight"})).await;
    assert!(listed.to_string().contains("Slow clippy"));
    let shown = reader.item("insight", &insight).await;
    assert_eq!(shown["issue_url"], "https://github.com/lorenzolfm/elo/issues/7");
    assert_eq!(shown["pull_request_url"], "https://github.com/lorenzolfm/elo/pull/8");
    bench.closer.close();
}
