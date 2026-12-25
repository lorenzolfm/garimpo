fn shown<'text>(stdout: &'text str, label: &str) -> &'text str {
    let prefix = format!("{label}: ");
    let mut lines = stdout.lines().filter_map(|line| line.strip_prefix(&prefix));
    let value = lines.next().unwrap_or_else(|| panic!("no {label} in {stdout:?}"));
    assert_eq!(lines.next(), None, "{label} twice in {stdout:?}");
    value
}

async fn run_mcp_cli(name: &str, database_url: &str, args: &[&str]) -> std::process::Output {
    let directory = crate::directory(name);
    let mut command = crate::binary(
        &directory,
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
    command.args(args);
    command.output().await.unwrap()
}

fn http_body(raw_response: &str) -> &str {
    raw_response
        .split_once("\r\n\r\n")
        .map_or_else(|| panic!("malformed HTTP response: {raw_response:?}"), |(_, body)| body)
}

#[tokio::test]
async fn cli_mints_read_token_server_answers_mcp_logs_token_name_and_revoke_cuts_it_off() {
    let test_database = database::testing::test_database().await;
    let minted = run_mcp_cli(
        "mcp_cli_mint",
        test_database.url(),
        &[
            "admin",
            "mcp-token",
            "create",
            "--name",
            "claude-desktop",
            "--scope",
            "read",
            "--ttl",
            "7d",
        ],
    )
    .await;
    assert!(
        minted.status.success(),
        "{}: {}{}",
        minted.status,
        String::from_utf8_lossy(&minted.stdout),
        String::from_utf8_lossy(&minted.stderr),
    );
    let stdout = String::from_utf8(minted.stdout).unwrap();
    let token = shown(&stdout, "token");
    assert!(token.starts_with("gmcp_"), "{stdout}");
    assert_eq!(shown(&stdout, "name"), "claude-desktop");
    assert_eq!(shown(&stdout, "scope"), "read");

    let (pg, conn) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    let stored_hash: Vec<u8> = pg
        .query_one("SELECT token_sha256::bytea FROM mcp_tokens WHERE name = 'claude-desktop'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(stored_hash.len(), 32);
    assert_ne!(stored_hash, token.as_bytes());

    let booted = crate::booted::Booted::start("mcp_e2e_server", test_database.url(), &[]).await;
    let auth_header = format!("Bearer {token}");
    let headers = [
        ("Authorization", auth_header.as_str()),
        ("Accept", "application/json, text/event-stream"),
    ];

    let init_body = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":"#,
        r#"{"protocolVersion":"2025-06-18","capabilities":{},"#,
        r#""clientInfo":{"name":"claude-code","version":"1.0"}}}"#,
    );
    let init = crate::booted::rest(booted.mcp_address, "POST", "/mcp", &headers, init_body).await;
    assert!(init.starts_with("HTTP/1.1 200 OK\r\n"), "{init}");
    let init_json: serde_json::Value = serde_json::from_str(http_body(&init)).unwrap();
    assert_eq!(init_json["result"]["protocolVersion"], serde_json::json!("2025-06-18"));

    let notify = crate::booted::rest(
        booted.mcp_address,
        "POST",
        "/mcp",
        &headers,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    )
    .await;
    assert!(notify.starts_with("HTTP/1.1 202 Accepted\r\n"), "{notify}");

    let list_tools = crate::booted::rest(
        booted.mcp_address,
        "POST",
        "/mcp",
        &headers,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    )
    .await;
    assert!(list_tools.starts_with("HTTP/1.1 200 OK\r\n"), "{list_tools}");
    let tools_json: serde_json::Value = serde_json::from_str(http_body(&list_tools)).unwrap();
    let names: Vec<&str> = tools_json["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "list_projects",
            "list_runs",
            "get_run",
            "job_log",
            "list_workers",
            "list_crashes",
            "list_schedules",
            "list_fuzz_targets_and_runs",
            "list_mutation_runs",
            "list_insights",
            "list_inbox",
            "get_inbox_item",
            "get_project_observability",
        ]
    );

    let list_runs_body = concat!(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","#,
        r#""params":{"name":"list_runs","arguments":{}}}"#,
    );
    let list_runs =
        crate::booted::rest(booted.mcp_address, "POST", "/mcp", &headers, list_runs_body).await;
    assert!(list_runs.starts_with("HTTP/1.1 200 OK\r\n"), "{list_runs}");
    let runs_rpc: serde_json::Value = serde_json::from_str(http_body(&list_runs)).unwrap();
    assert_eq!(runs_rpc["result"]["isError"], serde_json::json!(false));
    let runs_payload: serde_json::Value =
        serde_json::from_str(runs_rpc["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(runs_payload["runs"], serde_json::json!([]));

    let revoked = run_mcp_cli(
        "mcp_cli_revoke",
        test_database.url(),
        &["admin", "mcp-token", "revoke", "--name", "claude-desktop"],
    )
    .await;
    assert!(revoked.status.success(), "{revoked:?}");

    let after_revoke = crate::booted::rest(
        booted.mcp_address,
        "POST",
        "/mcp",
        &headers,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#,
    )
    .await;
    assert!(after_revoke.starts_with("HTTP/1.1 401 Unauthorized\r\n"), "{after_revoke}");

    let ended = booted.terminate().await;
    ended.well();
    assert!(
        ended.stdout.contains("token_name=claude-desktop"),
        "expected every MCP call to log token_name: {}",
        ended.stdout
    );
    assert!(
        ended.stdout.contains("tool=list_runs"),
        "expected tool name in MCP call log: {}",
        ended.stdout
    );
}
