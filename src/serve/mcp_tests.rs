use sha2::Digest as _;
use tower::ServiceExt as _;

async fn pool_of(
    test_database: &database::testing::TestDatabase,
) -> (database::Pool, database_runtime::Closer, tokio_postgres::Client) {
    let options = database_runtime::PoolOptions::new(
        "mcp-test",
        std::num::NonZeroU16::new(4).unwrap(),
        database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
    );
    let (database, closer) =
        database_runtime::Database::build(test_database.database_url(), options);
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    (database.pool(), closer, client)
}

async fn mint_read_token(pool: &database::Pool, name: &str, ttl: &str) -> String {
    mint_token(pool, name, ttl, database::types::mcp::McpTokenScope::Read).await
}

pub(super) async fn mint_writer(pool: &database::Pool, name: &str) -> String {
    mint_token(pool, name, "1d", database::types::mcp::McpTokenScope::Write).await
}

async fn mint_token(
    pool: &database::Pool,
    name: &str,
    ttl: &str,
    scope: database::types::mcp::McpTokenScope,
) -> String {
    let prepared = database::within(
        database::Budget::of(1),
        features::mcp_tokens::prepare(pool, name.parse().unwrap(), scope, ttl.parse().unwrap()),
    )
    .await
    .unwrap();
    let features::mcp_tokens::PrepareOutcome::Prepared(prepared) = prepared else {
        panic!("expected prepared token for {name}");
    };
    let token = prepared.token().to_owned();
    let created =
        database::within(database::Budget::of(1), features::mcp_tokens::create(pool, prepared))
            .await
            .unwrap();
    assert!(
        matches!(created, features::mcp_tokens::CreateOutcome::Created(_)),
        "expected created token for {name}"
    );
    token
}

async fn post_mcp(
    router: &axum::Router,
    token: Option<&str>,
    body: &serde_json::Value,
) -> (axum::http::StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = axum::http::Request::post("/mcp")
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .header(axum::http::header::ACCEPT, "application/json, text/event-stream");
    if let Some(bearer) = token {
        builder = builder.header(axum::http::header::AUTHORIZATION, format!("Bearer {bearer}"));
    }
    let request = builder.body(axum::body::Body::from(serde_json::to_vec(body).unwrap())).unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec();
    (status, headers, bytes)
}

pub(super) async fn call_tool(
    router: &axum::Router,
    token: &str,
    tool: &str,
    arguments: serde_json::Value,
) -> serde_json::Value {
    let (status, _, bytes) = post_mcp(
        router,
        Some(token),
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": tool,
                "arguments": arguments,
            }
        }),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    serde_json::from_slice(&bytes).unwrap()
}

pub(super) fn tool_json(rpc_response: &serde_json::Value) -> serde_json::Value {
    assert_eq!(rpc_response["result"]["isError"], serde_json::json!(false), "{rpc_response}");
    let text = rpc_response["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap()
}

#[tokio::test]
async fn missing_wrong_expired_and_revoked_tokens_get_401_and_read_token_cannot_call_anything_else()
{
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let router = handlers::mcp::router(handlers::mcp::McpState::new(
        pool.clone(),
        std::sync::Arc::new(seal::testing::cipher()),
    ));

    let active_token = mint_read_token(&pool, "claude-desktop", "7d").await;
    let expiring_token = mint_read_token(&pool, "expired-agent", "1s").await;
    let expired_digest = sha2::Sha256::digest(b"gmcp_expired_token_value");
    let expired_bytes = expired_digest.as_slice();
    client
        .execute(
            "INSERT INTO mcp_tokens (public_id, name, scope, token_sha256, created_at, expires_at)
             VALUES (
               '01900000-0000-7000-8000-0000000000aa'::uuidv7,
               'already-expired',
               'read',
               ($1::bytea)::sha256,
               now() - INTERVAL '2 days',
               now() - INTERVAL '1 day'
             )",
            &[&expired_bytes],
        )
        .await
        .unwrap();
    let ping = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });

    let (status, headers, _) = post_mcp(&router, None, &ping).await;
    assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);
    assert!(headers.contains_key(axum::http::header::WWW_AUTHENTICATE));

    let (status, _, _) = post_mcp(&router, Some("gmcp_wrong_token"), &ping).await;
    assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);

    let (status, _, _) = post_mcp(&router, Some("gmcp_expired_token_value"), &ping).await;
    assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);

    let unauth_get = axum::http::Request::get("/mcp").body(axum::body::Body::empty()).unwrap();
    let response = router.clone().oneshot(unauth_get).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::UNAUTHORIZED);

    let auth_get = axum::http::Request::get("/mcp")
        .header(axum::http::header::AUTHORIZATION, format!("Bearer {active_token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = router.clone().oneshot(auth_get).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::METHOD_NOT_ALLOWED);

    let (status, _, bytes) = post_mcp(&router, Some(&expiring_token), &ping).await;
    assert_eq!(status, axum::http::StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));

    let revoked = database::within(
        database::Budget::of(1),
        features::mcp_tokens::revoke_by_name(&pool, "expired-agent".parse().unwrap()),
    )
    .await
    .unwrap();
    assert!(matches!(revoked, features::mcp_tokens::RevokeOutcome::Revoked(_)));

    let (status, _, _) = post_mcp(&router, Some(&expiring_token), &ping).await;
    assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED);

    for write_tool in ["trigger_run", "rerun_job", "cancel_run", "acknowledge_crash"] {
        let response = call_tool(&router, &active_token, write_tool, serde_json::json!({})).await;
        assert_eq!(
            response["error"]["code"],
            serde_json::json!(-32_003),
            "{write_tool}: {response}"
        );
    }

    let oversized = call_tool(
        &router,
        &active_token,
        "cancel_run",
        serde_json::json!({"run_id":"1".repeat(65_400)}),
    )
    .await;
    assert_eq!(oversized["error"]["code"], -32_003);
    let refused = client
        .query_one("SELECT count(*) FROM admin_log_answers WHERE code = 7", &[])
        .await
        .unwrap();
    assert_eq!(refused.get::<_, i64>(0), 5);

    let (status, _, bytes) = post_mcp(
        &router,
        Some(&active_token),
        &serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/list" }),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"]["code"], serde_json::json!(-32_601));

    let worker_auth = database::within(
        database::Budget::of(1),
        features::ci_workers::authenticate_worker(&pool, &active_token),
    )
    .await
    .unwrap();
    assert!(matches!(
        worker_auth,
        features::ci_workers::AuthenticateWorkerOutcome::Unauthenticated
    ));

    closer.close();
}

#[tokio::test]
async fn all_read_tools_work_with_filters_caps_paging_and_never_leak_secrets() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let router = handlers::mcp::router(handlers::mcp::McpState::new(
        pool.clone(),
        std::sync::Arc::new(seal::testing::cipher()),
    ));
    let token = mint_read_token(&pool, "lune-agent", "7d").await;

    let (status, headers, bytes) = post_mcp(
        &router,
        Some(&token),
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "claude-code", "version": "1.0.0" }
            }
        }),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(
        headers.get("mcp-protocol-version").and_then(|value| value.to_str().ok()),
        Some("2025-06-18")
    );
    let init_json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(init_json["result"]["serverInfo"]["name"], serde_json::json!("garimpo"));

    let (status, _, bytes) = post_mcp(
        &router,
        Some(&token),
        &serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::ACCEPTED);
    assert_eq!(bytes, Vec::<u8>::new());

    let (status, _, bytes) = post_mcp(
        &router,
        Some(&token),
        &serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let listed_tools: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(listed_tools["result"]["tools"].as_array().unwrap().len(), 6);

    let cipher = seal::testing::cipher();
    let features::projects::UpsertProjectOutcome::Upserted(project_enabled) = database::within(
        database::Budget::of(1),
        features::projects::upsert(
            &pool,
            database::queries::projects::UpsertProject {
                slug: "garimpo".parse().unwrap(),
                github_owner: "lorenzolfm".parse().unwrap(),
                github_repo: "ci".parse().unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(101).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(202).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ProjectVisibility::Private,
                trust_policy: database::types::ci::TrustPolicy::trusted_only(
                    database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()])
                        .unwrap(),
                ),
                default_labels: vec!["homelab".to_owned()],
                config_override_toml: None,
                enabled: true,
            },
        ),
    )
    .await
    .unwrap() else {
        panic!("expected project to upsert");
    };

    let features::projects::UpsertProjectOutcome::Upserted(disabled_project) = database::within(
        database::Budget::of(1),
        features::projects::upsert(
            &pool,
            database::queries::projects::UpsertProject {
                slug: "archived".parse().unwrap(),
                github_owner: "lorenzolfm".parse().unwrap(),
                github_repo: "archived".parse().unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(102).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(202).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ProjectVisibility::Public,
                trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: false,
            },
        ),
    )
    .await
    .unwrap() else {
        panic!("expected disabled project to upsert");
    };
    assert!(!disabled_project.enabled);

    let secret_plaintext = "SUPER_SECRET_DEPLOY_TOKEN_DO_NOT_LEAK";
    let secret_outcome = database::within(
        database::Budget::of(1),
        features::ci_projects::upsert_project_secret(
            &pool,
            &cipher,
            project_enabled.id,
            &database::types::ci::SecretName::parse("DEPLOY_KEY").unwrap(),
            &database::types::ci::BranchPattern::parse("refs/heads/main").unwrap(),
            secret_plaintext.as_bytes(),
        ),
    )
    .await
    .unwrap();
    assert!(matches!(
        secret_outcome,
        database::queries::ci_projects::UpsertProjectSecretOutcome::Upserted(_)
    ));

    let pairing = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            &pool,
            &database::types::ci::Labels::parse(vec!["homelab".to_owned()]).unwrap(),
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_mins(10),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    let paired = database::within(
        database::Budget::of(1),
        features::ci_workers::pair_worker(
            &pool,
            pairing.token.as_str(),
            database::types::WorkerName::try_from("homelab-2").unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(16).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(65_536).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(500_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                true,
                false,
                true,
            ),
            database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
            database::types::ci::MaxConcurrency::try_new(4).unwrap(),
            true,
        ),
    )
    .await
    .unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, bearer_token: worker_bearer } = paired
    else {
        panic!("expected paired worker");
    };

    let target = "01900000-0000-7000-8000-000000000001";
    client
        .execute(
            "INSERT INTO targets
         (public_id, project_id, name, kind, cpu_millicores, memory_mib,
          default_duration_seconds, enabled, created_at, updated_at)
         VALUES ($1::text::uuid, $2, 'parser', 'fuzz', 1000, 512, 60, true, now(), now())",
            &[&target, &*project_enabled.id],
        )
        .await
        .unwrap();
    let run_main_failed = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project_enabled.public_id,
                trigger_event: database::types::RunTriggerEvent::Push,
                ref_name: "refs/heads/main".parse().unwrap(),
                head_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "lorenzolfm".parse().unwrap(),
                jobs: vec![
                    features::runs::TriggerJobSpec {
                        name: "check".parse().unwrap(),
                        kind: database::types::JobKind::NixBuild,
                        target_public_id: None,
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: vec!["homelab".to_owned()],
                        spec_json: serde_json::json!({}),
                        max_attempts: database::types::PositiveSmallint::try_from(2).unwrap(),
                    },
                    features::runs::TriggerJobSpec {
                        name: "fuzz-parser".parse().unwrap(),
                        kind: database::types::JobKind::Fuzz,
                        target_public_id: Some(target.parse().unwrap()),
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: vec!["homelab".to_owned()],
                        spec_json: serde_json::json!({}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    },
                ],
            },
        ),
    )
    .await
    .unwrap();
    let features::runs::TriggerRunOutcome::Created { run: run_main, jobs: run_jobs, .. } =
        run_main_failed
    else {
        panic!("expected created run");
    };

    let run_feature_branch = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project_enabled.public_id,
                trigger_event: database::types::RunTriggerEvent::Push,
                ref_name: "refs/heads/feature".parse().unwrap(),
                head_sha: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "lorenzolfm".parse().unwrap(),
                jobs: vec![features::runs::TriggerJobSpec {
                    name: "lint".parse().unwrap(),
                    kind: database::types::JobKind::Step,
                    target_public_id: None,
                    depends_on: Vec::new(),
                    required_arch: database::types::WorkerArch::X86_64,
                    required_labels: Vec::new(),
                    spec_json: serde_json::json!({}),
                    max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                }],
            },
        ),
    )
    .await
    .unwrap();
    assert!(matches!(run_feature_branch, features::runs::TriggerRunOutcome::Created { .. }));

    let check_job = &run_jobs[0];
    let fuzz_job = &run_jobs[1];

    client
        .execute(
            "UPDATE runs SET state = 'running', started_at = now(), version = version + 1,
               updated_at = now()
             WHERE id = $1",
            &[&*run_main.id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE jobs SET state = 'leased', worker_id = $2, lease_id = 1, attempt = 1,
               lease_expires_at = now() + INTERVAL '5 minutes', updated_at = now()
             WHERE id = $1",
            &[&*check_job.id, &*worker.id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE jobs SET state = 'running', started_at = now(), updated_at = now()
             WHERE id = $1",
            &[&*check_job.id],
        )
        .await
        .unwrap();

    let chunk_a = vec![b'A'; 65_536];
    let chunk_b = vec![b'B'; 65_536];
    let chunk_c = b"TAIL-MARKER-END\n".to_vec();
    let chunks: Vec<database::queries::ci_runs::LogChunkInput> = [&chunk_a, &chunk_b, &chunk_c]
        .into_iter()
        .map(|data| database::queries::ci_runs::LogChunkInput {
            stream: database::types::JobLogStream::Stdout,
            data: database::types::ci::JobLogChunkData::try_new(data.clone()).unwrap(),
        })
        .collect();
    let appended = database::within(
        database::Budget::of(1),
        features::ci_runs::append_log_chunks(
            &pool,
            worker.id,
            check_job.id,
            database::types::LeaseId::try_from(1).unwrap(),
            &chunks,
        ),
    )
    .await
    .unwrap();
    assert!(matches!(appended, database::queries::ci_runs::AppendLogChunksOutcome::Appended(_)));

    let unacked_crash = database::within(
        database::Budget::of(1),
        features::runs::record_artifact(
            &pool,
            database::queries::runs::NewJobArtifact {
                job_id: fuzz_job.id,
                kind: database::types::ArtifactKind::Crash,
                relative_path: "crashes/crash-unacked".parse().unwrap(),
                size_bytes: database::types::NonNegativeBigint::try_from(256).unwrap(),
                sha256: database::types::Sha256Digest::from([0x11; 32]),
                metadata_json: serde_json::json!({ "signal": "SIGABRT" }),
            },
        ),
    )
    .await
    .unwrap();
    let acked_crash = database::within(
        database::Budget::of(1),
        features::runs::record_artifact(
            &pool,
            database::queries::runs::NewJobArtifact {
                job_id: fuzz_job.id,
                kind: database::types::ArtifactKind::Crash,
                relative_path: "crashes/crash-acked".parse().unwrap(),
                size_bytes: database::types::NonNegativeBigint::try_from(128).unwrap(),
                sha256: database::types::Sha256Digest::from([0x22; 32]),
                metadata_json: serde_json::json!({ "signal": "SIGSEGV" }),
            },
        ),
    )
    .await
    .unwrap();
    let acked = database::within(
        database::Budget::of(1),
        features::runs::acknowledge_crash(&pool, acked_crash.public_id),
    )
    .await
    .unwrap();
    assert!(matches!(acked, features::runs::AcknowledgeCrashOutcome::Acknowledged { .. }));
    let corpus_summary = database::within(
        database::Budget::of(1),
        features::runs::record_artifact(
            &pool,
            database::queries::runs::NewJobArtifact {
                job_id: fuzz_job.id,
                kind: database::types::ArtifactKind::CorpusSummary,
                relative_path: "corpus/summary.json".parse().unwrap(),
                size_bytes: database::types::NonNegativeBigint::try_from(64).unwrap(),
                sha256: database::types::Sha256Digest::from([0x33; 32]),
                metadata_json: serde_json::json!({}),
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(corpus_summary.kind, database::types::ArtifactKind::CorpusSummary);

    let projects_default =
        tool_json(&call_tool(&router, &token, "list_projects", serde_json::json!({})).await);
    assert_eq!(projects_default["projects"].as_array().unwrap().len(), 1);
    assert_eq!(projects_default["projects"][0]["slug"], serde_json::json!("garimpo"));

    let projects_all = tool_json(
        &call_tool(
            &router,
            &token,
            "list_projects",
            serde_json::json!({ "include_disabled": true }),
        )
        .await,
    );
    assert_eq!(projects_all["projects"].as_array().unwrap().len(), 2);

    let runs_filtered = tool_json(
        &call_tool(
            &router,
            &token,
            "list_runs",
            serde_json::json!({ "project": "garimpo", "branch": "main", "state": "running" }),
        )
        .await,
    );
    assert_eq!(runs_filtered["runs"].as_array().unwrap().len(), 1);
    assert_eq!(
        runs_filtered["runs"][0]["public_id"],
        serde_json::json!(run_main.public_id.to_string())
    );

    let run_detail = tool_json(
        &call_tool(
            &router,
            &token,
            "get_run",
            serde_json::json!({ "run_id": run_main.public_id.to_string() }),
        )
        .await,
    );
    assert_eq!(run_detail["jobs"].as_array().unwrap().len(), 2);
    assert_eq!(run_detail["jobs"][0]["worker_name"], serde_json::json!("homelab-2"));
    assert_eq!(run_detail["jobs"][0]["state"], serde_json::json!("running"));

    let log_tail = tool_json(
        &call_tool(
            &router,
            &token,
            "job_log",
            serde_json::json!({ "job_id": check_job.public_id.to_string() }),
        )
        .await,
    );
    let expected_total = u64::try_from(chunk_a.len() + chunk_b.len() + chunk_c.len()).unwrap();
    assert_eq!(log_tail["total_bytes"], serde_json::json!(expected_total));
    assert_eq!(log_tail["returned_bytes"], serde_json::json!(65_536));
    assert_eq!(log_tail["truncated"], serde_json::json!(true));
    assert!(log_tail["content"].as_str().unwrap().ends_with("TAIL-MARKER-END\n"));
    assert!(log_tail["paging_hint"].as_str().unwrap().contains("start_byte="));

    let mut reconstructed = String::new();
    let mut offset = Some(0_u64);
    while let Some(start) = offset {
        let page = tool_json(
            &call_tool(
                &router,
                &token,
                "job_log",
                serde_json::json!({
                    "job_id": check_job.public_id.to_string(),
                    "start_byte": start,
                    "max_bytes": 52_428_800,
                }),
            )
            .await,
        );
        assert!(page["returned_bytes"].as_u64().unwrap() <= 65_536);
        reconstructed.push_str(page["content"].as_str().unwrap());
        offset = page["next_offset"].as_u64();
    }
    let mut expected_log = String::new();
    expected_log.push_str(&"A".repeat(65_536));
    expected_log.push_str(&"B".repeat(65_536));
    expected_log.push_str("TAIL-MARKER-END\n");
    assert_eq!(reconstructed, expected_log);

    let workers = tool_json(
        &call_tool(&router, &token, "list_workers", serde_json::json!({ "online_only": true }))
            .await,
    );
    assert_eq!(workers["workers"].as_array().unwrap().len(), 1);
    assert_eq!(workers["workers"][0]["name"], serde_json::json!("homelab-2"));
    assert_eq!(workers["workers"][0]["online"], serde_json::json!(true));
    assert_eq!(
        workers["workers"][0]["current_jobs"][0]["job_public_id"],
        serde_json::json!(check_job.public_id.to_string())
    );

    let crashes = tool_json(
        &call_tool(&router, &token, "list_crashes", serde_json::json!({ "project": "garimpo" }))
            .await,
    );
    assert_eq!(crashes["crashes"].as_array().unwrap().len(), 1);
    assert_eq!(
        crashes["crashes"][0]["public_id"],
        serde_json::json!(unacked_crash.public_id.to_string())
    );

    let writer = mint_writer(&pool, "triage").await;
    let disabled = call_tool(
        &router,
        &writer,
        "trigger_run",
        serde_json::json!({"project":"archived","ref":"main"}),
    )
    .await;
    assert!(disabled.to_string().contains("project disabled"), "{disabled}");
    let ack = call_tool(
        &router,
        &writer,
        "acknowledge_crash",
        serde_json::json!({
            "artifact_id":unacked_crash.public_id.to_string(),
        }),
    )
    .await;
    assert_eq!(tool_json(&ack)["run_id"], *fuzz_job.run_id);
    for id in [unacked_crash.public_id, acked_crash.public_id, corpus_summary.public_id] {
        let repeated = call_tool(
            &router,
            &writer,
            "acknowledge_crash",
            serde_json::json!({"artifact_id":id.to_string()}),
        )
        .await;
        assert_eq!(repeated["result"]["isError"], true);
    }
    let actions = client.query_one("SELECT count(*) FROM mcp_run_actions", &[]).await.unwrap();
    assert_eq!(actions.get::<_, i64>(0), 1);
    let remaining = call_tool(&router, &token, "list_crashes", serde_json::json!({})).await;
    assert_eq!(tool_json(&remaining)["crashes"], serde_json::json!([]));

    let cancel = call_tool(
        &router,
        &writer,
        "cancel_run",
        serde_json::json!({"run_id":run_main.public_id.to_string()}),
    )
    .await;
    assert_eq!(tool_json(&cancel)["run_id"], *run_main.id);
    let rerun = async || {
        call_tool(
            &router,
            &writer,
            "rerun_job",
            serde_json::json!({"job_id":fuzz_job.public_id.to_string()}),
        )
        .await
    };
    assert_eq!(client.execute("UPDATE targets SET enabled = false", &[]).await.unwrap(), 1);
    let refused = rerun().await;
    assert!(refused.to_string().contains("disabled"), "{refused}");
    assert_eq!(client.execute("UPDATE targets SET enabled = true", &[]).await.unwrap(), 1);
    assert_eq!(tool_json(&rerun().await)["run_id"], *run_main.id);

    let all_outputs =
        format!("{projects_all} {runs_filtered} {run_detail} {log_tail} {workers} {crashes}");
    for forbidden in [
        secret_plaintext,
        "DEPLOY_KEY",
        pairing.token.as_str(),
        worker_bearer.as_str(),
        token.as_str(),
    ] {
        assert!(!all_outputs.contains(forbidden), "leaked sensitive value {forbidden:?}");
    }

    for tool in ["list_projects", "list_runs", "list_workers", "list_crashes"] {
        let over_limit = call_tool(&router, &token, tool, serde_json::json!({ "limit": 51 })).await;
        assert_eq!(
            over_limit["result"]["isError"],
            serde_json::json!(true),
            "{tool}: {over_limit}"
        );
        let zero_limit = call_tool(&router, &token, tool, serde_json::json!({ "limit": 0 })).await;
        assert_eq!(
            zero_limit["result"]["isError"],
            serde_json::json!(true),
            "{tool}: {zero_limit}"
        );
    }

    closer.close();
}

#[tokio::test]
async fn per_token_rate_limit_caps_calls_per_minute_independently() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    drop(client);
    let state = handlers::mcp::McpState::with_rate_limit(
        pool.clone(),
        std::sync::Arc::new(seal::testing::cipher()),
        std::num::NonZeroU32::new(3).unwrap(),
    );
    let router = handlers::mcp::router(state);

    let token_a = mint_read_token(&pool, "agent-a", "1d").await;
    let token_b = mint_read_token(&pool, "agent-b", "1d").await;
    let ping = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });

    for _ in 0..3 {
        let (status, _, _) = post_mcp(&router, Some(&token_a), &ping).await;
        assert_eq!(status, axum::http::StatusCode::OK);
    }
    let (status, headers, _) = post_mcp(&router, Some(&token_a), &ping).await;
    assert_eq!(status, axum::http::StatusCode::TOO_MANY_REQUESTS);
    assert!(headers.contains_key(axum::http::header::RETRY_AFTER));

    let (status, _, _) = post_mcp(&router, Some(&token_b), &ping).await;
    assert_eq!(status, axum::http::StatusCode::OK);

    let duplicate_auth = axum::http::Request::post("/mcp")
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .header(axum::http::header::AUTHORIZATION, format!("Bearer {token_b}"))
        .header(axum::http::header::AUTHORIZATION, format!("Bearer {token_b}"))
        .body(axum::body::Body::from(serde_json::to_vec(&ping).unwrap()))
        .unwrap();
    let response = router.clone().oneshot(duplicate_auth).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::UNAUTHORIZED);

    for expected_status in [
        axum::http::StatusCode::METHOD_NOT_ALLOWED,
        axum::http::StatusCode::METHOD_NOT_ALLOWED,
        axum::http::StatusCode::TOO_MANY_REQUESTS,
    ] {
        let get = axum::http::Request::get("/mcp")
            .header(axum::http::header::AUTHORIZATION, format!("bearer {token_b}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let response = router.clone().oneshot(get).await.unwrap();
        assert_eq!(response.status(), expected_status);
    }

    closer.close();
}

#[tokio::test]
async fn job_log_tail_handles_more_than_1024_small_chunks_and_rejects_contradictory_args() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let router = handlers::mcp::router(handlers::mcp::McpState::new(
        pool.clone(),
        std::sync::Arc::new(seal::testing::cipher()),
    ));
    let token = mint_read_token(&pool, "tail-agent", "1d").await;

    let contradictory_workers = call_tool(
        &router,
        &token,
        "list_workers",
        serde_json::json!({ "online_only": true, "include_revoked": true }),
    )
    .await;
    assert_eq!(contradictory_workers["result"]["isError"], serde_json::json!(true));

    let features::projects::UpsertProjectOutcome::Upserted(project) = database::within(
        database::Budget::of(1),
        features::projects::upsert(
            &pool,
            database::queries::projects::UpsertProject {
                slug: "small-chunks".parse().unwrap(),
                github_owner: "lorenzolfm".parse().unwrap(),
                github_repo: "small-chunks".parse().unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(901).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(902).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ProjectVisibility::Private,
                trust_policy: database::types::ci::TrustPolicy::trusted_only(
                    database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()])
                        .unwrap(),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
            },
        ),
    )
    .await
    .unwrap() else {
        panic!("expected project to upsert");
    };
    let created = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project.public_id,
                trigger_event: database::types::RunTriggerEvent::Push,
                ref_name: "refs/heads/main".parse().unwrap(),
                head_sha: "cccccccccccccccccccccccccccccccccccccccc".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "lorenzolfm".parse().unwrap(),
                jobs: vec![features::runs::TriggerJobSpec {
                    name: "stream".parse().unwrap(),
                    kind: database::types::JobKind::Step,
                    target_public_id: None,
                    depends_on: Vec::new(),
                    required_arch: database::types::WorkerArch::X86_64,
                    required_labels: Vec::new(),
                    spec_json: serde_json::json!({}),
                    max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                }],
            },
        ),
    )
    .await
    .unwrap();
    let features::runs::TriggerRunOutcome::Created { jobs, .. } = created else {
        panic!("expected created run");
    };
    let job = &jobs[0];

    let combined = call_tool(
        &router,
        &token,
        "job_log",
        serde_json::json!({
            "job_id": job.public_id.to_string(),
            "tail_bytes": 100,
            "max_bytes": 200,
        }),
    )
    .await;
    assert_eq!(combined["result"]["isError"], serde_json::json!(true));

    let zero_max = call_tool(
        &router,
        &token,
        "job_log",
        serde_json::json!({
            "job_id": job.public_id.to_string(),
            "max_bytes": 0,
        }),
    )
    .await;
    assert_eq!(zero_max["result"]["isError"], serde_json::json!(true));
    assert!(
        zero_max["result"]["content"][0]["text"].as_str().unwrap().contains("max_bytes"),
        "{zero_max}"
    );

    client
        .execute(
            "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at)
             SELECT $1,
                    g::bigint,
                    'stdout'::job_log_stream,
                    (CASE WHEN g = 1199 THEN convert_to('FINAL-LINE', 'UTF8')
                          ELSE convert_to('0123456789', 'UTF8') END)::job_log_chunk_data,
                    (g * 10)::non_negative_integer,
                    now()
             FROM generate_series(0, 1199) AS g",
            &[&*job.id],
        )
        .await
        .unwrap();

    let tail = tool_json(
        &call_tool(
            &router,
            &token,
            "job_log",
            serde_json::json!({ "job_id": job.public_id.to_string() }),
        )
        .await,
    );
    assert_eq!(tail["total_bytes"], serde_json::json!(12_000));
    assert_eq!(tail["end_byte"], serde_json::json!(12_000));
    assert_eq!(tail["has_more_after"], serde_json::json!(false));
    assert_eq!(tail["has_more_before"], serde_json::json!(true));
    assert_eq!(tail["start_byte"], serde_json::json!((1200 - 1024) * 10));
    assert!(tail["content"].as_str().unwrap().ends_with("FINAL-LINE"), "{tail}");

    closer.close();
}
