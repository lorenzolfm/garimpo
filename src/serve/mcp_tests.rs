use sha2::Digest as _;
use tower::ServiceExt as _;

pub(super) async fn pool_of(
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
    let ttl = ttl.parse().unwrap();
    mint_token(pool, name, database::types::mcp::McpTokenGrant::Read { ttl }).await
}

pub(super) async fn mint_writer(pool: &database::Pool, name: &str) -> String {
    let ttl = "1d".parse().unwrap();
    mint_token(pool, name, database::types::mcp::McpTokenGrant::Write { ttl }).await
}

pub(super) async fn mint_token(
    pool: &database::Pool,
    name: &str,
    grant: database::types::mcp::McpTokenGrant,
) -> String {
    let prepared = database::within(
        database::Budget::of(1),
        features::mcp_tokens::prepare(pool, name.parse().unwrap(), grant),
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

pub(super) async fn post_mcp(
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

    for write_tool in [
        "trigger_run",
        "rerun_job",
        "cancel_run",
        "acknowledge_crash",
        "create_schedule",
        "book_slot",
        "cancel_slot",
        "set_schedule_enabled",
        "set_project_observability",
        "upsert_project_probe",
        "delete_project_probe",
    ] {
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
    assert_eq!(refused.get::<_, i64>(0), 12);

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
    assert_eq!(listed_tools["result"]["tools"].as_array().unwrap().len(), 13);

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
            database::queries::ci_projects::ProjectSecretWrite::Upsert,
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
            &database::types::ci::CodeRule::AnyRun,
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
        .zip([Some(0), Some(2), None])
        .map(|(data, seconds)| database::queries::ci_runs::LogChunkInput {
            received_at: seconds.map(|s| time::OffsetDateTime::from_unix_timestamp(s).unwrap()),
            stream: database::types::JobLogStream::Stdout,
            data: database::types::ci::JobLogChunkData::try_new(data.clone()).unwrap(),
            position: None,
        })
        .collect();
    let lease_id = database::types::LeaseId::try_from(1).unwrap();
    let (job_logs, _) = features::job_logs::new();
    let appended =
        job_logs.append(&pool, worker.id, check_job.id, lease_id, &chunks).await.unwrap();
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
            serde_json::json!({ "project": "garimpo", "branch": "main", "state": "waiting" }),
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
    assert_eq!(run_detail["run"]["priority"], serde_json::json!("high"));
    assert_eq!(run_detail["run"]["priority_reason"], serde_json::json!("push"));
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

    assert!(log_tail.get("timestamps").is_none());
    let timed = tool_json(
        &call_tool(
            &router,
            &token,
            "job_log",
            serde_json::json!({
                "job_id": check_job.public_id.to_string(),
                "start_byte": 65534, "max_bytes": 4, "timestamps": true
            }),
        )
        .await,
    );
    assert_eq!(timed["content"], "AABB");
    assert_eq!(timed["next_offset"], 65538);
    assert_eq!(
        timed["timestamps"],
        serde_json::json!([
            {"start_byte":65534, "end_byte":65536, "received_at":"1970-01-01T00:00:00Z"},
            {"start_byte":65536, "end_byte":65538, "received_at":"1970-01-01T00:00:02Z"}
        ])
    );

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
                    "timestamps": true,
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

    for tool in [
        "list_projects",
        "list_runs",
        "list_workers",
        "list_crashes",
        "list_schedules",
        "list_fuzz_targets_and_runs",
        "list_mutation_runs",
        "list_insights",
        "list_inbox",
    ] {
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
async fn job_log_pages_small_chunks() {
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

pub(super) async fn upsert_test_project(
    pool: &database::Pool,
    slug: &str,
    repo_id: i64,
    enabled: bool,
) -> database::queries::projects::ProjectRow {
    let features::projects::UpsertProjectOutcome::Upserted(project) = database::within(
        database::Budget::of(1),
        features::projects::upsert(
            pool,
            database::queries::projects::UpsertProject {
                slug: slug.parse().unwrap(),
                github_owner: "lorenzolfm".parse().unwrap(),
                github_repo: slug.parse().unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(202).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ProjectVisibility::Private,
                trust_policy: database::types::ci::TrustPolicy::trusted_only(
                    database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()])
                        .unwrap(),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled,
            },
        ),
    )
    .await
    .unwrap() else {
        panic!("expected project {slug} to upsert");
    };
    *project
}

async fn db_now(client: &tokio_postgres::Client) -> time::OffsetDateTime {
    let us: i64 = client
        .query_one("SELECT (extract(epoch FROM now()) * 1000000)::bigint", &[])
        .await
        .unwrap()
        .get(0);
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(us) * 1000).unwrap()
}

fn rfc3339(at: time::OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339).unwrap()
}

#[tokio::test]
async fn schedule_create_slot_booking_conflict_cancellation_and_audit_attribution() {
    use seal::Open as _;

    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let cipher = std::sync::Arc::new(seal::testing::cipher());
    let router = handlers::mcp::router(handlers::mcp::McpState::new(pool.clone(), cipher.clone()));

    let reader = mint_read_token(&pool, "observer", "1d").await;
    let writer = mint_writer(&pool, "planner").await;

    let (status, _, bytes) = post_mcp(
        &router,
        Some(&writer),
        &serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let writer_tools: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(writer_tools["result"]["tools"].as_array().unwrap().len(), 24);

    let project = upsert_test_project(&pool, "garimpo", 301, true).await;
    let disabled = upsert_test_project(&pool, "archived", 302, false).await;
    assert!(!disabled.enabled);

    let denied_create = call_tool(
        &router,
        &reader,
        "create_schedule",
        serde_json::json!({
            "project": "garimpo",
            "kind": "fuzz",
            "capacity_unit": "desktop-0",
            "days_of_week": 127,
            "start_minute_of_day": 120,
            "time_zone": "UTC",
            "duration_seconds": 3600,
        }),
    )
    .await;
    assert_eq!(denied_create["error"]["code"], serde_json::json!(-32_003));

    let bad_tz = call_tool(
        &router,
        &writer,
        "create_schedule",
        serde_json::json!({
            "project": "garimpo",
            "kind": "fuzz",
            "capacity_unit": "desktop-0",
            "days_of_week": 127,
            "start_minute_of_day": 120,
            "time_zone": "Mars/Olympus",
            "duration_seconds": 3600,
        }),
    )
    .await;
    assert_eq!(bad_tz["result"]["isError"], serde_json::json!(true));
    assert!(bad_tz.to_string().contains("unknown IANA time zone"), "{bad_tz}");

    let disabled_sched = call_tool(
        &router,
        &writer,
        "create_schedule",
        serde_json::json!({
            "project": "archived",
            "kind": "fuzz",
            "capacity_unit": "desktop-0",
            "days_of_week": 127,
            "start_minute_of_day": 120,
            "time_zone": "UTC",
            "duration_seconds": 3600,
        }),
    )
    .await;
    assert_eq!(disabled_sched["result"]["isError"], serde_json::json!(true));
    assert!(disabled_sched.to_string().contains("project disabled"), "{disabled_sched}");

    let created = tool_json(
        &call_tool(
            &router,
            &writer,
            "create_schedule",
            serde_json::json!({
                "project": "garimpo",
                "kind": "fuzz",
                "capacity_unit": "desktop-0",
                "days_of_week": 127,
                "start_minute_of_day": 120,
                "time_zone": "UTC",
                "duration_seconds": 3600,
            }),
        )
        .await,
    );
    assert_eq!(created["actor"], serde_json::json!("mcp:planner"));
    assert_eq!(created["schedule"]["project_slug"], serde_json::json!("garimpo"));
    assert_eq!(created["schedule"]["kind"], serde_json::json!("fuzz"));
    assert_eq!(created["schedule"]["start_time"], serde_json::json!("02:00"));
    assert!(created["materialized_slots_count"].as_u64().unwrap() >= 30);

    let listed = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_schedules",
            serde_json::json!({
                "project": "garimpo",
                "capacity_unit": "desktop-0",
                "horizon_days": 7,
            }),
        )
        .await,
    );
    assert_eq!(listed["schedules"].as_array().unwrap().len(), 1);
    assert_ne!(listed["upcoming_slots"], serde_json::json!([]));

    let now = db_now(&client).await;
    let slot_start = now + time::Duration::hours(24);
    let slot_end = slot_start + time::Duration::hours(2);

    let booked = tool_json(
        &call_tool(
            &router,
            &writer,
            "book_slot",
            serde_json::json!({
                "project": project.public_id.to_string(),
                "kind": "mutation",
                "capacity_unit": "desktop-1",
                "starts_at": rfc3339(slot_start),
                "ends_at": rfc3339(slot_end),
            }),
        )
        .await,
    );
    assert_eq!(booked["actor"], serde_json::json!("mcp:planner"));
    assert_eq!(booked["slot"]["status"], serde_json::json!("scheduled"));
    assert_eq!(booked["slot"]["kind"], serde_json::json!("mutation"));
    let booked_slot_id = booked["slot"]["public_id"].as_str().unwrap().to_owned();

    let overlap_start = slot_start + time::Duration::hours(1);
    let overlap_end = slot_end + time::Duration::hours(1);
    let conflict_rpc = call_tool(
        &router,
        &writer,
        "book_slot",
        serde_json::json!({
            "project": "garimpo",
            "kind": "fuzz",
            "capacity_unit": "desktop-1",
            "starts_at": rfc3339(overlap_start),
            "ends_at": rfc3339(overlap_end),
        }),
    )
    .await;
    assert_eq!(conflict_rpc["result"]["isError"], serde_json::json!(true), "{conflict_rpc}");
    let conflict_payload: serde_json::Value =
        serde_json::from_str(conflict_rpc["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert_eq!(conflict_payload["error"], serde_json::json!("slot_conflict"));
    assert_eq!(conflict_payload["conflict"]["capacity_unit"], serde_json::json!("desktop-1"));
    assert_eq!(
        conflict_payload["conflict"]["conflicting_slot_public_id"],
        serde_json::json!(booked_slot_id)
    );
    assert!(conflict_payload["conflict"]["conflicting_starts_at"].is_string());
    assert!(conflict_payload["conflict"]["conflicting_ends_at"].is_string());

    let cancelled = tool_json(
        &call_tool(
            &router,
            &writer,
            "cancel_slot",
            serde_json::json!({ "slot_id": booked_slot_id }),
        )
        .await,
    );
    assert_eq!(cancelled["actor"], serde_json::json!("mcp:planner"));
    assert_eq!(cancelled["slot"]["status"], serde_json::json!("cancelled"));

    let rebooked = tool_json(
        &call_tool(
            &router,
            &writer,
            "book_slot",
            serde_json::json!({
                "project": "garimpo",
                "kind": "fuzz",
                "capacity_unit": "desktop-1",
                "starts_at": rfc3339(overlap_start),
                "ends_at": rfc3339(overlap_end),
            }),
        )
        .await,
    );
    let active_slot_id = rebooked["slot"]["public_id"].as_str().unwrap().to_owned();

    let run_outcome = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project.public_id,
                trigger_event: database::types::RunTriggerEvent::Schedule,
                ref_name: "refs/heads/main".parse().unwrap(),
                head_sha: "dddddddddddddddddddddddddddddddddddddddd".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "garimpo[bot]".parse().unwrap(),
                jobs: vec![features::runs::TriggerJobSpec {
                    name: "fuzz:parser".parse().unwrap(),
                    kind: database::types::JobKind::Fuzz,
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
    let features::runs::TriggerRunOutcome::Created { run: active_run, .. } = run_outcome else {
        panic!("expected run");
    };
    client
        .execute(
            "UPDATE slots SET status = 'active', run_id = $1 WHERE public_id = $2::text::uuid",
            &[&*active_run.id, &active_slot_id],
        )
        .await
        .unwrap();

    let cancelled_active = tool_json(
        &call_tool(
            &router,
            &writer,
            "cancel_slot",
            serde_json::json!({ "slot_id": active_slot_id }),
        )
        .await,
    );
    assert_eq!(cancelled_active["slot"]["status"], serde_json::json!("cancelled"));
    assert_eq!(cancelled_active["slot"]["run_id"], serde_json::json!(*active_run.id));
    let run_state: String = client
        .query_one("SELECT state::text FROM runs WHERE id = $1", &[&*active_run.id])
        .await
        .unwrap()
        .get(0);
    assert_eq!(run_state, "cancelled");

    let audit_rows = client
        .query(
            "SELECT l.method::text, a.code, l.body
             FROM admin_logs l
             JOIN admin_log_answers a ON a.admin_log_id = l.id
             WHERE l.method IN (
               '/garimpo.admin.v1.AdminService/McpCreateSchedule',
               '/garimpo.admin.v1.AdminService/McpBookSlot',
               '/garimpo.admin.v1.AdminService/McpCancelSlot'
             )
             ORDER BY l.id ASC",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(audit_rows.len(), 9);
    let mut saw_cancel_audit = false;
    for row in audit_rows {
        let method: String = row.get(0);
        let code: i16 = row.get(1);
        let sealed: Vec<u8> = row.get(2);
        let bytes = cipher.open::<seal::AdminLog, Vec<u8>, _>(sealed.as_slice()).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        if method.ends_with("/McpCancelSlot") && code == 0 {
            assert_eq!(body["actor"], serde_json::json!("mcp:planner"));
            assert_eq!(body["token_name"], serde_json::json!("planner"));
            assert_eq!(body["tool"], serde_json::json!("cancel_slot"));
            saw_cancel_audit = true;
        }
    }
    assert!(saw_cancel_audit);

    let recorded_schedule_actions: i64 =
        client.query_one("SELECT count(*) FROM mcp_schedule_actions", &[]).await.unwrap().get(0);
    assert_eq!(recorded_schedule_actions, 5);

    closer.close();
}

#[tokio::test]
async fn set_schedule_enabled_toggles_slots_audits_and_shares_hourly_budget() {
    use seal::Open as _;

    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let cipher = std::sync::Arc::new(seal::testing::cipher());
    let state = handlers::mcp::McpState::new(pool.clone(), cipher.clone()).with_writes(
        features::mcp::WriteSettings {
            runs_per_hour: std::num::NonZeroU16::new(3).unwrap(),
            trigger: None,
            commit: features::admin_logs::RunningCommit::NONE,
        },
    );
    let router = handlers::mcp::router(state);

    let project = upsert_test_project(&pool, "garimpo", 304, true).await;
    let writer = mint_writer(&pool, "toggler").await;

    let created = tool_json(
        &call_tool(
            &router,
            &writer,
            "create_schedule",
            serde_json::json!({
                "project": "garimpo",
                "kind": "mutation",
                "capacity_unit": "desktop-0",
                "days_of_week": 127,
                "start_minute_of_day": 120,
                "time_zone": "UTC",
                "duration_seconds": 3600,
                "enabled": true,
            }),
        )
        .await,
    );
    let schedule_id = created["schedule"]["public_id"].as_str().unwrap().to_owned();
    let materialized = created["materialized_slots"].as_array().unwrap();
    assert!(materialized.len() >= 2, "{created}");
    let kept_slot_id = materialized[0]["public_id"].as_str().unwrap().to_owned();
    let conflict_starts_at = materialized[1]["starts_at"].as_str().unwrap().to_owned();
    let conflict_ends_at = materialized[1]["ends_at"].as_str().unwrap().to_owned();

    let run_outcome = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project.public_id,
                trigger_event: database::types::RunTriggerEvent::Schedule,
                ref_name: "refs/heads/main".parse().unwrap(),
                head_sha: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "garimpo[bot]".parse().unwrap(),
                jobs: vec![features::runs::TriggerJobSpec {
                    name: "mutation:core".parse().unwrap(),
                    kind: database::types::JobKind::Mutation,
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
    let features::runs::TriggerRunOutcome::Created { run: active_run, .. } = run_outcome else {
        panic!("expected run");
    };
    client
        .execute(
            "UPDATE slots SET status = 'active', run_id = $1 WHERE public_id = $2::text::uuid",
            &[&*active_run.id, &kept_slot_id],
        )
        .await
        .unwrap();

    let disabled = tool_json(
        &call_tool(
            &router,
            &writer,
            "set_schedule_enabled",
            serde_json::json!({
                "public_id": schedule_id,
                "enabled": false,
            }),
        )
        .await,
    );
    assert_eq!(disabled["schedule"]["enabled"], serde_json::json!(false));
    assert_eq!(disabled["removed_future_slots_count"], serde_json::json!(materialized.len() - 1));
    assert_eq!(disabled["materialized_slots_count"], serde_json::json!(0));
    assert_eq!(disabled["actor"], serde_json::json!("mcp:toggler"));

    let active_status: String = client
        .query_one(
            "SELECT status::text FROM slots WHERE public_id = $1::text::uuid",
            &[&kept_slot_id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(active_status, "active");

    let active_only = tool_json(
        &call_tool(&router, &writer, "list_schedules", serde_json::json!({ "project": "garimpo" }))
            .await,
    );
    assert_eq!(active_only["schedules"].as_array().unwrap().len(), 0);

    let with_disabled = tool_json(
        &call_tool(
            &router,
            &writer,
            "list_schedules",
            serde_json::json!({ "project": "garimpo", "include_disabled": true }),
        )
        .await,
    );
    assert_eq!(with_disabled["schedules"].as_array().unwrap().len(), 1);
    assert_eq!(with_disabled["schedules"][0]["public_id"], serde_json::json!(schedule_id));
    assert_eq!(with_disabled["schedules"][0]["enabled"], serde_json::json!(false));

    let missing = call_tool(
        &router,
        &writer,
        "set_schedule_enabled",
        serde_json::json!({
            "public_id": "01900000-0000-7000-8000-000000000099",
            "enabled": true,
        }),
    )
    .await;
    assert_eq!(missing["result"]["isError"], serde_json::json!(true), "{missing}");

    let blocking_slot = database::within(
        database::Budget::of(1),
        features::schedules::book_slot(
            &pool,
            features::schedules::BookSlotRequest {
                project_public_id: project.public_id,
                kind: database::types::BatchKind::Fuzz,
                capacity_unit: "desktop-0".parse().unwrap(),
                starts_at: time::OffsetDateTime::parse(
                    &conflict_starts_at,
                    &time::format_description::well_known::Rfc3339,
                )
                .unwrap(),
                ends_at: time::OffsetDateTime::parse(
                    &conflict_ends_at,
                    &time::format_description::well_known::Rfc3339,
                )
                .unwrap(),
            },
        ),
    )
    .await
    .unwrap();
    let features::schedules::BookSlotOutcome::Booked(blocking) = blocking_slot else {
        panic!("expected blocking slot");
    };

    let conflicted = call_tool(
        &router,
        &writer,
        "set_schedule_enabled",
        serde_json::json!({
            "public_id": schedule_id,
            "enabled": true,
        }),
    )
    .await;
    assert_eq!(conflicted["result"]["isError"], serde_json::json!(true), "{conflicted}");
    let conflict_payload: serde_json::Value =
        serde_json::from_str(conflicted["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(conflict_payload["error"], serde_json::json!("slot_conflict"));
    assert_eq!(
        conflict_payload["conflict"]["conflicting_slot_public_id"],
        serde_json::json!(blocking.slot.public_id.to_string())
    );

    let cancelled_blocking = database::within(
        database::Budget::of(1),
        features::schedules::cancel_slot(&pool, blocking.slot.public_id),
    )
    .await
    .unwrap();
    assert!(matches!(cancelled_blocking, features::schedules::CancelSlotOutcome::Cancelled(_)));

    client
        .execute("UPDATE projects SET enabled = false WHERE id = $1", &[&*project.id])
        .await
        .unwrap();
    let disabled_project = call_tool(
        &router,
        &writer,
        "set_schedule_enabled",
        serde_json::json!({
            "public_id": schedule_id,
            "enabled": true,
        }),
    )
    .await;
    assert_eq!(
        disabled_project["result"]["isError"],
        serde_json::json!(true),
        "{disabled_project}"
    );
    assert!(disabled_project.to_string().contains("project disabled"), "{disabled_project}");

    client
        .execute("UPDATE projects SET enabled = true WHERE id = $1", &[&*project.id])
        .await
        .unwrap();

    let reenabled = tool_json(
        &call_tool(
            &router,
            &writer,
            "set_schedule_enabled",
            serde_json::json!({
                "public_id": schedule_id,
                "enabled": true,
            }),
        )
        .await,
    );
    assert_eq!(reenabled["schedule"]["enabled"], serde_json::json!(true));
    assert_eq!(reenabled["removed_future_slots_count"], serde_json::json!(0));
    assert_eq!(reenabled["materialized_slots_count"], serde_json::json!(materialized.len() - 1));
    assert_eq!(reenabled["actor"], serde_json::json!("mcp:toggler"));

    let exhausted = call_tool(
        &router,
        &writer,
        "set_schedule_enabled",
        serde_json::json!({
            "public_id": schedule_id,
            "enabled": false,
        }),
    )
    .await;
    assert_eq!(exhausted["result"]["isError"], serde_json::json!(true), "{exhausted}");
    assert!(exhausted.to_string().contains("hourly budget exhausted"), "{exhausted}");

    let toggle_actions: i64 = client
        .query_one(
            "SELECT count(*) FROM mcp_schedule_actions WHERE tool = 'set_schedule_enabled'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(toggle_actions, 2);

    let audit_rows = client
        .query(
            "SELECT a.code, l.body
             FROM admin_logs l
             JOIN admin_log_answers a ON a.admin_log_id = l.id
             WHERE l.method = '/garimpo.admin.v1.AdminService/McpSetScheduleEnabled'
             ORDER BY l.id ASC",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(audit_rows.len(), 6);
    let mut ok_count = 0usize;
    for row in audit_rows {
        let code: i16 = row.get(0);
        let sealed: Vec<u8> = row.get(1);
        let bytes = cipher.open::<seal::AdminLog, Vec<u8>, _>(sealed.as_slice()).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["actor"], serde_json::json!("mcp:toggler"));
        assert_eq!(body["token_name"], serde_json::json!("toggler"));
        assert_eq!(body["tool"], serde_json::json!("set_schedule_enabled"));
        if code == 0 {
            ok_count += 1;
        }
    }
    assert_eq!(ok_count, 2);

    closer.close();
}

#[tokio::test]
async fn shared_hourly_budget_enforced_across_schedule_writes_and_recovers_after_hour() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let cipher = std::sync::Arc::new(seal::testing::cipher());
    let limit = std::num::NonZeroU16::new(3).unwrap();
    let state = handlers::mcp::McpState::new(pool.clone(), cipher.clone()).with_writes(
        features::mcp::WriteSettings {
            runs_per_hour: limit,
            trigger: None,
            commit: features::admin_logs::RunningCommit::NONE,
        },
    );
    let router = handlers::mcp::router(state);

    let project = upsert_test_project(&pool, "garimpo", 303, true).await;
    assert!(project.enabled);
    let writer = mint_writer(&pool, "budget-agent").await;
    let second = mint_writer(&pool, "second-agent").await;

    let now = db_now(&client).await;
    let s1 = now + time::Duration::hours(24);
    let e1 = s1 + time::Duration::hours(2);

    let sched = tool_json(
        &call_tool(
            &router,
            &writer,
            "create_schedule",
            serde_json::json!({
                "project": "garimpo",
                "kind": "fuzz",
                "capacity_unit": "desktop-0",
                "days_of_week": 1,
                "start_minute_of_day": 60,
                "time_zone": "UTC",
                "duration_seconds": 1800,
                "enabled": false,
            }),
        )
        .await,
    );
    assert_eq!(sched["schedule"]["enabled"], serde_json::json!(false));

    let booked = tool_json(
        &call_tool(
            &router,
            &writer,
            "book_slot",
            serde_json::json!({
                "project": "garimpo",
                "kind": "mutation",
                "capacity_unit": "desktop-2",
                "starts_at": rfc3339(s1),
                "ends_at": rfc3339(e1),
            }),
        )
        .await,
    );
    let slot_id = booked["slot"]["public_id"].as_str().unwrap().to_owned();

    let conflicted = call_tool(
        &router,
        &writer,
        "book_slot",
        serde_json::json!({
            "project": "garimpo",
            "kind": "mutation",
            "capacity_unit": "desktop-2",
            "starts_at": rfc3339(s1),
            "ends_at": rfc3339(e1),
        }),
    )
    .await;
    assert_eq!(conflicted["result"]["isError"], serde_json::json!(true));

    let cancelled = tool_json(
        &call_tool(&router, &writer, "cancel_slot", serde_json::json!({ "slot_id": slot_id }))
            .await,
    );
    assert_eq!(cancelled["slot"]["status"], serde_json::json!("cancelled"));

    let exhausted = call_tool(
        &router,
        &writer,
        "book_slot",
        serde_json::json!({
            "project": "garimpo",
            "kind": "fuzz",
            "capacity_unit": "desktop-2",
            "starts_at": rfc3339(s1 + time::Duration::hours(4)),
            "ends_at": rfc3339(s1 + time::Duration::hours(6)),
        }),
    )
    .await;
    assert_eq!(exhausted["result"]["isError"], serde_json::json!(true), "{exhausted}");
    assert!(exhausted.to_string().contains("hourly budget exhausted"), "{exhausted}");

    let exhausted_logs: i64 = client
        .query_one("SELECT count(*) FROM admin_log_answers WHERE code = 8", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(exhausted_logs, 1);

    let invalid_window = call_tool(
        &router,
        &writer,
        "book_slot",
        serde_json::json!({
            "project": "garimpo",
            "kind": "fuzz",
            "capacity_unit": "desktop-2",
            "starts_at": rfc3339(e1),
            "ends_at": rfc3339(s1),
        }),
    )
    .await;
    assert_eq!(invalid_window["result"]["isError"], serde_json::json!(true), "{invalid_window}");
    assert!(
        !invalid_window.to_string().contains("hourly budget exhausted"),
        "invalid TimeWindow must fail at boundary before budget check: {invalid_window}"
    );
    let invalid_logs: i64 = client
        .query_one("SELECT count(*) FROM admin_log_answers WHERE code = 3", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(invalid_logs, 1);

    let other_router = handlers::mcp::router(
        handlers::mcp::McpState::new(pool.clone(), cipher.clone()).with_writes(
            features::mcp::WriteSettings {
                runs_per_hour: limit,
                trigger: None,
                commit: features::admin_logs::RunningCommit::NONE,
            },
        ),
    );
    let independent = tool_json(
        &call_tool(
            &other_router,
            &second,
            "book_slot",
            serde_json::json!({
                "project": "garimpo",
                "kind": "fuzz",
                "capacity_unit": "desktop-3",
                "starts_at": rfc3339(s1),
                "ends_at": rfc3339(e1),
            }),
        )
        .await,
    );
    assert_eq!(independent["actor"], serde_json::json!("mcp:second-agent"));

    let second_used_2 = tool_json(
        &call_tool(
            &router,
            &second,
            "book_slot",
            serde_json::json!({
                "project": "garimpo",
                "kind": "fuzz",
                "capacity_unit": "desktop-5",
                "starts_at": rfc3339(s1),
                "ends_at": rfc3339(e1),
            }),
        )
        .await,
    );
    assert_eq!(second_used_2["slot"]["capacity_unit"], serde_json::json!("desktop-5"));

    let (race_a, race_b) = tokio::join!(
        call_tool(
            &router,
            &second,
            "book_slot",
            serde_json::json!({
                "project": "garimpo",
                "kind": "fuzz",
                "capacity_unit": "desktop-6",
                "starts_at": rfc3339(s1),
                "ends_at": rfc3339(e1),
            }),
        ),
        call_tool(
            &other_router,
            &second,
            "book_slot",
            serde_json::json!({
                "project": "garimpo",
                "kind": "fuzz",
                "capacity_unit": "desktop-7",
                "starts_at": rfc3339(s1),
                "ends_at": rfc3339(e1),
            }),
        ),
    );
    let race = [race_a, race_b];
    assert_eq!(
        race.iter().filter(|response| response["result"]["isError"] == false).count(),
        1,
        "{race:?}"
    );
    assert!(
        race.iter().any(|response| response.to_string().contains("hourly budget exhausted")),
        "{race:?}"
    );

    let first_us: i64 = client
        .query_one(
            "SELECT (extract(epoch FROM min(at)) * 1000000)::bigint
             FROM admin_logs
             WHERE method = '/garimpo.admin.v1.AdminService/McpCreateSchedule'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    let first =
        time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(first_us) * 1000).unwrap();
    let later_pool = database::testing::pool_with_clock(
        test_database.url(),
        std::num::NonZeroU16::new(4).unwrap(),
        database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        std::sync::Arc::new(move || first + time::Duration::HOUR),
    )
    .unwrap();
    let later_router =
        handlers::mcp::router(handlers::mcp::McpState::new(later_pool, cipher).with_writes(
            features::mcp::WriteSettings {
                runs_per_hour: limit,
                trigger: None,
                commit: features::admin_logs::RunningCommit::NONE,
            },
        ));
    let recovered = tool_json(
        &call_tool(
            &later_router,
            &writer,
            "book_slot",
            serde_json::json!({
                "project": "garimpo",
                "kind": "fuzz",
                "capacity_unit": "desktop-4",
                "starts_at": rfc3339(s1 + time::Duration::hours(24)),
                "ends_at": rfc3339(s1 + time::Duration::hours(26)),
            }),
        )
        .await,
    );
    assert_eq!(recovered["slot"]["capacity_unit"], serde_json::json!("desktop-4"));

    closer.close();
}

#[tokio::test]
async fn fuzz_mutation_and_insights_read_tools_return_bounded_structured_summaries() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let router = handlers::mcp::router(handlers::mcp::McpState::new(
        pool.clone(),
        std::sync::Arc::new(seal::testing::cipher()),
    ));
    let reader = mint_read_token(&pool, "reader", "1d").await;

    let project = upsert_test_project(&pool, "garimpo", 304, true).await;

    let fuzz_target_enabled = "01900000-0000-7000-8000-000000000101";
    let fuzz_target_disabled = "01900000-0000-7000-8000-000000000102";
    let mutation_target = "01900000-0000-7000-8000-000000000103";
    for (id, name, kind, enabled) in [
        (fuzz_target_enabled, "parser", "fuzz", true),
        (fuzz_target_disabled, "legacy", "fuzz", false),
        (mutation_target, "workspace", "mutation", true),
    ] {
        client
            .execute(
                "INSERT INTO targets
                 (public_id, project_id, name, kind, cpu_millicores, memory_mib,
                  default_duration_seconds, enabled, created_at, updated_at)
                 VALUES ($1::text::uuid, $2, $3::text::target_name, $4::text::job_kind, 2000, \
                  1024, 300, $5, now(), now())",
                &[&id, &*project.id, &name, &kind, &enabled],
            )
            .await
            .unwrap();
    }

    let created = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project.public_id,
                trigger_event: database::types::RunTriggerEvent::Schedule,
                ref_name: "refs/heads/main".parse().unwrap(),
                head_sha: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "garimpo[bot]".parse().unwrap(),
                jobs: vec![
                    features::runs::TriggerJobSpec {
                        name: "fuzz:parser".parse().unwrap(),
                        kind: database::types::JobKind::Fuzz,
                        target_public_id: Some(fuzz_target_enabled.parse().unwrap()),
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({"target": "parser"}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    },
                    features::runs::TriggerJobSpec {
                        name: "mutation:workspace".parse().unwrap(),
                        kind: database::types::JobKind::Mutation,
                        target_public_id: Some(mutation_target.parse().unwrap()),
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({"target": "workspace"}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    },
                ],
            },
        ),
    )
    .await
    .unwrap();
    let features::runs::TriggerRunOutcome::Created { run, jobs, .. } = created else {
        panic!("expected created run");
    };
    let fuzz_job = &jobs[0];
    let mutation_job = &jobs[1];

    let pairing = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            &pool,
            &database::types::ci::Labels::parse(Vec::new()).unwrap(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_mins(10),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, .. } = database::within(
        database::Budget::of(1),
        features::ci_workers::pair_worker(
            &pool,
            pairing.token.as_str(),
            database::types::WorkerName::try_from("batch-worker").unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(8).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(16_384).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(100_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                true,
                false,
            )
            .with_batch_lane(database::types::ci::BatchLaneCapacity {
                max_cpu_millicores: database::types::PositiveInteger::try_from(1_000).unwrap(),
                max_memory_mib: database::types::PositiveInteger::try_from(4_096).unwrap(),
            }),
            database::types::ci::Labels::parse(Vec::new()).unwrap(),
            database::types::ci::MaxConcurrency::try_new(2).unwrap(),
            true,
        ),
    )
    .await
    .unwrap() else {
        panic!("expected paired worker");
    };

    client
        .execute(
            "UPDATE runs SET state = 'running', started_at = now(), version = version + 1,
               updated_at = now()
             WHERE id = $1",
            &[&*run.id],
        )
        .await
        .unwrap();
    for job_id in [*fuzz_job.id, *mutation_job.id] {
        client
            .execute(
                "UPDATE jobs SET state = 'leased', worker_id = $2, lease_id = 1, attempt = 1,
                   lease_expires_at = now() + INTERVAL '5 minutes', updated_at = now()
                 WHERE id = $1",
                &[&job_id, &*worker.id],
            )
            .await
            .unwrap();
        client
            .execute(
                "UPDATE jobs SET state = 'running', started_at = now(), updated_at = now()
                 WHERE id = $1",
                &[&job_id],
            )
            .await
            .unwrap();
    }

    let fuzz_summary = serde_json::json!({
        "target": "parser",
        "executions": 1_500_000,
        "execs_per_sec": 5_000,
        "coverage_edges": 420,
        "features": 910,
        "corpus_files": 85,
        "corpus_total_bytes": 16_384,
        "peak_rss_mb": 128,
        "crash_count": 1,
    });
    client
        .execute(
            "UPDATE jobs
             SET state = 'crashed',
                 lease_expires_at = NULL,
                 exit_code = 77,
                 summary_json = $2::text::jsonb,
                 finished_at = now(),
                 updated_at = now()
             WHERE id = $1",
            &[&*fuzz_job.id, &fuzz_summary.to_string()],
        )
        .await
        .unwrap();

    let crash = database::within(
        database::Budget::of(1),
        features::runs::record_artifact(
            &pool,
            database::queries::runs::NewJobArtifact {
                job_id: fuzz_job.id,
                kind: database::types::ArtifactKind::Crash,
                relative_path: "crashes/crash-parser-1".parse().unwrap(),
                size_bytes: database::types::NonNegativeBigint::try_from(64).unwrap(),
                sha256: database::types::Sha256Digest::from([0x44; 32]),
                metadata_json: serde_json::json!({ "target": "parser", "signal": "SIGABRT" }),
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(crash.kind, database::types::ArtifactKind::Crash);

    let make_mutant = |line: u32, replacement: &str| artifacts::mutants::SurvivingMutant {
        package: Some("garimpo".to_owned()),
        file: artifacts::layout::RelativePath::parse("src/parser.rs").unwrap(),
        span: artifacts::mutants::Span::new(
            artifacts::mutants::Location { line, column: 4 },
            artifacts::mutants::Location { line, column: 20 },
        )
        .unwrap(),
        function_name: Some("parse_header".to_owned()),
        replacement: replacement.to_owned(),
        genre: Some("FnValue".to_owned()),
        diff_path: None,
        diff: Some("--- a/src/parser.rs\n+++ b/src/parser.rs\n".to_owned()),
    };
    let report = artifacts::mutants::MutationReport {
        caught: 40,
        unviable: 2,
        timeout: 1,
        baseline_failed: false,
        missed_mutants: vec![
            make_mutant(10, "Ok(true)"),
            make_mutant(20, "Ok(false)"),
            make_mutant(30, "Default::default()"),
        ],
    };
    let report_bytes = serde_json::to_vec(&report).unwrap();
    let report_sha = sha2::Sha256::digest(&report_bytes);
    let mut sha_array = [0_u8; 32];
    sha_array.copy_from_slice(&report_sha);
    let report_path = "mutants/workspace/report.json";
    let report_artifact = database::within(
        database::Budget::of(1),
        features::runs::record_artifact(
            &pool,
            database::queries::runs::NewJobArtifact {
                job_id: mutation_job.id,
                kind: database::types::ArtifactKind::MutationReport,
                relative_path: report_path.parse().unwrap(),
                size_bytes: database::types::NonNegativeBigint::try_from(
                    i64::try_from(report_bytes.len()).unwrap(),
                )
                .unwrap(),
                sha256: database::types::Sha256Digest::from(sha_array),
                metadata_json: serde_json::json!({}),
            },
        ),
    )
    .await
    .unwrap();
    client
        .execute(
            "INSERT INTO job_artifact_payloads (artifact_id, content) VALUES ($1, $2)",
            &[&*report_artifact.id, &report_bytes],
        )
        .await
        .unwrap();
    let mutation_summary = serde_json::json!({
        "target": "workspace",
        "report_path": report_path,
        "tested": report.total(),
        "total": report.total(),
        "caught": report.caught,
        "missed": report.missed(),
        "timeout": report.timeout,
        "unviable": report.unviable,
    });
    client
        .execute(
            "UPDATE jobs
             SET state = 'succeeded',
                 lease_expires_at = NULL,
                 exit_code = 0,
                 summary_json = $2::text::jsonb,
                 finished_at = now(),
                 updated_at = now()
             WHERE id = $1",
            &[&*mutation_job.id, &mutation_summary.to_string()],
        )
        .await
        .unwrap();

    client
        .execute(
            "INSERT INTO insights (
               public_id, project_id, signal_kind, metric, scope_kind, scope_value, title, action,
               evidence_json, options_json, confidence, rank_score,
               baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count,
               threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number,
               state, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000201'::uuidv7, $1,
               'ci'::insight_signal_kind, 'run_duration_p95'::insight_metric,
               'project'::insight_scope_kind, NULL,
               'Cut PR check duration', 'Warm Garimpo binary cache',
               '{}'::jsonb, '[]'::jsonb, 0.5, 0.0,
               240.0, now() - interval '30 days', now() - interval '1 day', 60,
               0.1, 7, 50, 42, 'open'::insight_state, now(), now()
             )",
            &[&*project.id],
        )
        .await
        .unwrap();
    client
        .execute(
            "INSERT INTO insights (
               public_id, project_id, signal_kind, metric, scope_kind, scope_value, title, action,
               evidence_json, options_json, confidence, rank_score,
               baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count,
               threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number,
               state, tracking_started_at, result_value, result_window_start, result_window_end,
               result_sample_count, evaluated_at, created_at, updated_at
             ) VALUES (
               '01900000-0000-7000-8000-000000000202'::uuidv7, $1,
               'ci'::insight_signal_kind, 'failure_rate'::insight_metric,
               'check'::insight_scope_kind, 'clippy',
               'Stabilize clippy check', 'Pin nightly toolchain',
               '{}'::jsonb, '[]'::jsonb, 0.5, 0.0,
               0.25, now() - interval '30 days', now() - interval '10 days', 80,
               0.1, 7, 50, 99, 'improved'::insight_state,
               now() - interval '9 days', 0.05, now() - interval '8 days', now() - interval '1 day',
               70, now() - interval '1 hour', now() - interval '10 days', now()
             )",
            &[&*project.id],
        )
        .await
        .unwrap();

    let fuzz_default = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_fuzz_targets_and_runs",
            serde_json::json!({ "project": "garimpo" }),
        )
        .await,
    );
    assert_eq!(fuzz_default["targets"].as_array().unwrap().len(), 1);
    assert_eq!(fuzz_default["targets"][0]["name"], serde_json::json!("parser"));
    let parser = &fuzz_default["targets"][0];
    assert_eq!(parser["admissibility_status"], "inadmissible");
    let reason = parser["admissibility_reason"].as_str().unwrap();
    assert!(reason.contains("batch-worker"), "{reason}");
    assert!(reason.contains("1000m CPU"), "{reason}");
    let listed =
        tool_json(&call_tool(&router, &reader, "list_projects", serde_json::json!({})).await);
    let targets = listed["projects"][0]["targets"].as_array().unwrap();
    let listed_parser = targets.iter().find(|item| item["name"] == "parser").unwrap();
    assert_eq!(listed_parser["admissibility_status"], "inadmissible");
    assert_eq!(listed_parser["admissibility_reason"], reason);
    assert_eq!(fuzz_default["recent_runs"].as_array().unwrap().len(), 1);
    assert_eq!(fuzz_default["recent_runs"][0]["executions"], serde_json::json!(1_500_000));
    assert_eq!(fuzz_default["recent_runs"][0]["execs_per_sec"], serde_json::json!(5_000));
    assert_eq!(fuzz_default["recent_runs"][0]["crashes_found"], serde_json::json!(1));
    assert_eq!(fuzz_default["recent_runs"][0]["unacknowledged_crashes"], serde_json::json!(1));
    assert_eq!(fuzz_default["crashes"].as_array().unwrap().len(), 1);

    let fuzz_with_disabled = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_fuzz_targets_and_runs",
            serde_json::json!({ "project": "garimpo", "include_disabled_targets": true }),
        )
        .await,
    );
    assert_eq!(fuzz_with_disabled["targets"].as_array().unwrap().len(), 2);

    let mutations = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_mutation_runs",
            serde_json::json!({ "project": "garimpo", "survivors_per_run": 2 }),
        )
        .await,
    );
    assert_eq!(mutations["runs"].as_array().unwrap().len(), 1);
    let mrun = &mutations["runs"][0];
    assert_eq!(mrun["target_name"], serde_json::json!("workspace"));
    assert_eq!(mrun["killed"], serde_json::json!(40));
    assert_eq!(mrun["surviving"], serde_json::json!(3));
    assert_eq!(mrun["timeout"], serde_json::json!(1));
    assert_eq!(mrun["unviable"], serde_json::json!(2));
    assert_eq!(mrun["tested"], serde_json::json!(46));
    assert_eq!(mrun["total"], serde_json::json!(46));
    assert_eq!(mrun["baseline_failed"], serde_json::json!(false));
    assert_eq!(mrun["top_surviving_mutants"].as_array().unwrap().len(), 2);
    assert_eq!(mrun["surviving_mutants_truncated"], serde_json::json!(true));
    assert_eq!(mrun["top_surviving_mutants"][0]["file"], serde_json::json!("src/parser.rs"));
    assert_eq!(mrun["top_surviving_mutants"][0]["line"], serde_json::json!(10));

    let all_insights = tool_json(
        &call_tool(&router, &reader, "list_insights", serde_json::json!({ "project": "garimpo" }))
            .await,
    );
    assert_eq!(all_insights["insights"].as_array().unwrap().len(), 2);

    let improved = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_insights",
            serde_json::json!({ "project": "garimpo", "state": "improved" }),
        )
        .await,
    );
    assert_eq!(improved["insights"].as_array().unwrap().len(), 1);
    assert_eq!(improved["insights"][0]["status"], serde_json::json!("improved"));
    assert_eq!(improved["insights"][0]["baseline_value"], serde_json::json!(0.25));
    assert_eq!(improved["insights"][0]["current_value"], serde_json::json!(0.05));
    assert_eq!(improved["insights"][0]["github_issue_number"], serde_json::json!(99));
    assert_eq!(
        improved["insights"][0]["github_issue_url"],
        serde_json::json!("https://github.com/lorenzolfm/garimpo/issues/99")
    );

    let missing_proj = call_tool(
        &router,
        &reader,
        "list_insights",
        serde_json::json!({ "project": "nonexistent" }),
    )
    .await;
    assert_eq!(missing_proj["result"]["isError"], serde_json::json!(true));

    client
        .execute(
            "DELETE FROM job_artifact_payloads WHERE artifact_id = $1",
            &[&*report_artifact.id],
        )
        .await
        .unwrap();
    let mutations_without_payload = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_mutation_runs",
            serde_json::json!({ "project": "garimpo" }),
        )
        .await,
    );
    let mrun_fallback = &mutations_without_payload["runs"][0];
    assert_eq!(mrun_fallback["surviving"], serde_json::json!(3));
    assert_eq!(mrun_fallback["top_surviving_mutants"], serde_json::json!([]));
    assert_eq!(mrun_fallback["surviving_mutants_truncated"], serde_json::json!(true));

    closer.close();
}

async fn seed_feeds(client: &tokio_postgres::Client) {
    client
        .batch_execute(
            "INSERT INTO data_sources (public_id, name, kind, base_url, token, token_access,
                 enabled, last_checked_at, last_check_outcome, created_at, updated_at)
             VALUES ('01900000-0000-7000-8000-000000000001'::uuidv7, 'homelab', 'grafana',
                 'https://grafana.example.com', decode('0001' || repeat('00', 40), 'hex'), 'viewer',
                 true, now(), 'healthy', now(), now());
             INSERT INTO data_source_feeds (public_id, data_source_id, uid, name, feed_type,
                 created_at, updated_at)
             SELECT feed.public_id::uuidv7, source.id, feed.uid, feed.uid,
                 feed.feed_type::data_source_feed_type, now(), now()
               FROM data_sources source, (VALUES
                 ('01900000-0000-7000-8000-000000000002', 'mimir', 'prometheus'),
                 ('01900000-0000-7000-8000-000000000003', 'loki', 'loki')
               ) AS feed (public_id, uid, feed_type);",
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn observability_mcp_tools_enforce_scope_budget_and_admin_log_auditing() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let cipher = std::sync::Arc::new(seal::testing::cipher());
    let router = handlers::mcp::router(
        handlers::mcp::McpState::new(pool.clone(), std::sync::Arc::clone(&cipher)).with_writes(
            features::mcp::WriteSettings {
                runs_per_hour: std::num::NonZeroU16::new(4).unwrap(),
                trigger: None,
                commit: crate::testing::COMMIT.parse().unwrap(),
            },
        ),
    );
    let reader = mint_read_token(&pool, "obs-reader", "7d").await;
    let writer = mint_writer(&pool, "obs-writer").await;
    let project = upsert_test_project(&pool, "garimpo", 401, true).await;
    assert_eq!(project.slug.as_str(), "garimpo");

    let nothing_connected = call_tool(
        &router,
        &writer,
        "upsert_project_probe",
        serde_json::json!({
            "project": "garimpo",
            "name": "http-5xx",
            "kind": "metrics",
            "query": "up"
        }),
    )
    .await;
    assert_eq!(nothing_connected["result"]["isError"], serde_json::json!(true));
    assert!(
        nothing_connected["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("connect a Grafana first"),
        "{nothing_connected}"
    );
    seed_feeds(&client).await;

    let initial = tool_json(
        &call_tool(
            &router,
            &reader,
            "get_project_observability",
            serde_json::json!({ "project": "garimpo" }),
        )
        .await,
    );
    assert_eq!(initial["project_slug"], serde_json::json!("garimpo"));
    assert_eq!(initial["observability"], serde_json::Value::Null);
    assert_eq!(initial["probes"], serde_json::json!([]));
    let feeds = initial["feeds"].as_array().unwrap();
    let feed_of = |uid: &str| {
        let found = feeds.iter().find(|feed| feed["datasource_uid"] == uid).unwrap();
        assert_eq!(found["data_source"], serde_json::json!("homelab"));
        found["feed_public_id"].clone()
    };
    let (mimir, loki) = (feed_of("mimir"), feed_of("loki"));

    let denied = call_tool(
        &router,
        &reader,
        "set_project_observability",
        serde_json::json!({ "project": "garimpo", "namespace": "default" }),
    )
    .await;
    assert_eq!(denied["error"]["code"], serde_json::json!(-32_003));

    let saved_scope = tool_json(
        &call_tool(
            &router,
            &writer,
            "set_project_observability",
            serde_json::json!({
                "project": "garimpo",
                "namespace": "prod-ci",
                "service_names": ["garimpo", "garimpo-web"],
                "tempo_service": "garimpo",
                "enabled": true
            }),
        )
        .await,
    );
    assert_eq!(saved_scope["actor"], serde_json::json!("mcp:obs-writer"));
    assert_eq!(saved_scope["observability"]["namespace"], serde_json::json!("prod-ci"));
    assert_eq!(
        saved_scope["observability"]["effective_loki_selector"],
        serde_json::json!(r#"{namespace="prod-ci", service_name=~"garimpo|garimpo-web"}"#)
    );

    let created_probe = tool_json(
        &call_tool(
            &router,
            &writer,
            "upsert_project_probe",
            serde_json::json!({
                "project": "garimpo",
                "name": "http-5xx",
                "kind": "metrics",
                "query": "sum(rate(http_5xx[5m]))",
                "threshold": { "comparator": ">", "value": 0.05 },
                "window_seconds": 900,
                "severity": "high",
                "enabled": true
            }),
        )
        .await,
    );
    assert_eq!(created_probe["created"], serde_json::json!(true));
    let probe_id = created_probe["probe"]["public_id"].as_str().unwrap().to_owned();
    assert_eq!(created_probe["probe"]["threshold"]["comparator"], serde_json::json!(">"));

    let updated_probe = tool_json(
        &call_tool(
            &router,
            &writer,
            "upsert_project_probe",
            serde_json::json!({
                "project": "garimpo",
                "probe_id": probe_id,
                "name": "http-5xx",
                "kind": "metrics",
                "feed_public_id": mimir,
                "query": "sum(rate(http_5xx[15m]))",
                "threshold": { "comparator": ">=", "value": 1.0 },
                "window_seconds": 1800,
                "severity": "critical",
                "enabled": true
            }),
        )
        .await,
    );
    assert_eq!(updated_probe["created"], serde_json::json!(false));
    assert_eq!(updated_probe["probe"]["severity"], serde_json::json!("critical"));

    let invalid_probe = call_tool(
        &router,
        &writer,
        "upsert_project_probe",
        serde_json::json!({
            "project": "garimpo",
            "name": "bad-log-probe",
            "kind": "logs",
            "feed_public_id": loki,
            "query": r#"{namespace="prod-ci"}"#,
            "threshold": { "comparator": ">", "value": 1.0 }
        }),
    )
    .await;
    assert_eq!(invalid_probe["result"]["isError"], serde_json::json!(true));

    let empty_probe_id = call_tool(
        &router,
        &writer,
        "upsert_project_probe",
        serde_json::json!({
            "project": "garimpo",
            "probe_id": "",
            "name": "empty-id-probe",
            "kind": "metrics",
            "query": "up"
        }),
    )
    .await;
    assert_eq!(empty_probe_id["result"]["isError"], serde_json::json!(true));

    let read_back = tool_json(
        &call_tool(
            &router,
            &reader,
            "get_project_observability",
            serde_json::json!({ "project": "garimpo" }),
        )
        .await,
    );
    assert_eq!(read_back["observability"]["namespace"], serde_json::json!("prod-ci"));
    assert_eq!(read_back["probes"].as_array().unwrap().len(), 1);
    assert_eq!(read_back["probes"][0]["name"], serde_json::json!("http-5xx"));

    let deleted = tool_json(
        &call_tool(
            &router,
            &writer,
            "delete_project_probe",
            serde_json::json!({ "project": "garimpo", "name": "http-5xx" }),
        )
        .await,
    );
    assert_eq!(deleted["deleted_probe"]["public_id"], serde_json::json!(probe_id));

    let exhausted = call_tool(
        &router,
        &writer,
        "set_project_observability",
        serde_json::json!({ "project": "garimpo", "namespace": "prod-ci" }),
    )
    .await;
    assert_eq!(exhausted["result"]["isError"], serde_json::json!(true));
    assert!(
        exhausted["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("hourly budget exhausted")
    );

    let audit_rows = client
        .query(
            "SELECT l.method, a.code, l.commit::text FROM admin_logs l
             JOIN admin_log_answers a ON a.admin_log_id = l.id
             WHERE l.method IN (
               '/garimpo.admin.v1.AdminService/McpSetProjectObservability',
               '/garimpo.admin.v1.AdminService/McpUpsertProjectProbe',
               '/garimpo.admin.v1.AdminService/McpDeleteProjectProbe'
             )
             ORDER BY l.id ASC",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(audit_rows.len(), 9);
    for row in &audit_rows {
        assert_eq!(row.get::<_, Option<&str>>(2), Some(crate::testing::COMMIT));
    }
    let action_count: i64 = client
        .query_one("SELECT count(*) FROM mcp_observability_actions", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(action_count, 4);

    closer.close();
}

#[tokio::test]
async fn mcp_surfaces_refused_mutation_run_schedule_last_run_and_batch_lane_refusal() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let cipher = std::sync::Arc::new(seal::testing::cipher());
    let state = handlers::mcp::McpState::new(pool.clone(), cipher).with_writes(
        features::mcp::WriteSettings {
            runs_per_hour: std::num::NonZeroU16::new(2).unwrap(),
            trigger: None,
            commit: features::admin_logs::RunningCommit::NONE,
        },
    );
    let router = handlers::mcp::router(state);

    let project = upsert_test_project(&pool, "elo", 411, true).await;
    let reader = mint_read_token(&pool, "reader", "7d").await;
    let writer = mint_writer(&pool, "writer").await;

    let config_toml = r#"
[project]
slug = "elo"
repo_url = "https://github.com/lorenzolfm/elo"
default_branch = "main"

[[triggers.schedules]]
name = "batch-images"
cron = "0 3 * * *"
time_zone = "America/Sao_Paulo"

[[mutation_targets]]
name = "elo-mutants"
image = "ghcr.io/lorenzolfm/elo-mutants:latest"
tool = "cargo_mutants"
default_duration_seconds = 3600
default_overrun_policy = "kill_at_end"
cpu_millicores = 6000
memory_mib = 8192
"#;
    let sync_outcome = database::within(
        database::Budget::of(1),
        features::projects::sync_config(&pool, project.slug, config_toml),
    )
    .await
    .unwrap();
    assert!(matches!(sync_outcome, features::projects::SyncProjectConfigOutcome::Synced { .. }));

    let created = tool_json(
        &call_tool(
            &router,
            &writer,
            "create_schedule",
            serde_json::json!({
                "project": "elo",
                "kind": "mutation",
                "capacity_unit": "homelab-1",
                "days_of_week": 127,
                "start_minute_of_day": 120,
                "time_zone": "UTC",
                "duration_seconds": 3600,
                "enabled": true,
            }),
        )
        .await,
    );
    let schedule_id = created["schedule"]["public_id"].as_str().unwrap().to_owned();

    let run_outcome = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project.public_id,
                trigger_event: database::types::RunTriggerEvent::Schedule,
                ref_name: "refs/heads/main".parse().unwrap(),
                head_sha: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "garimpo[bot]".parse().unwrap(),
                jobs: vec![features::runs::TriggerJobSpec {
                    name: "mutation:elo-mutants".parse().unwrap(),
                    kind: database::types::JobKind::Mutation,
                    target_public_id: None,
                    depends_on: Vec::new(),
                    required_arch: database::types::WorkerArch::X86_64,
                    required_labels: Vec::new(),
                    spec_json: serde_json::json!({ "target": "elo-mutants" }),
                    max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                }],
            },
        ),
    )
    .await
    .unwrap();
    let features::runs::TriggerRunOutcome::Created { run, jobs, .. } = run_outcome else {
        panic!("expected run");
    };
    let pair_token = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            &pool,
            &database::types::ci::Labels::parse(Vec::new()).unwrap(),
            &database::types::ci::CodeRule::AnyRun,
            Some(database::types::WorkerName::try_from("homelab-small").unwrap()),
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
            pair_token.token.as_str(),
            database::types::WorkerName::try_from("homelab-small").unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(8).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(16_384).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(50_000_i64).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                false,
                false,
            )
            .with_batch_lane(database::types::ci::BatchLaneCapacity {
                max_cpu_millicores: database::types::PositiveInteger::try_from(2_000).unwrap(),
                max_memory_mib: database::types::PositiveInteger::try_from(4_096).unwrap(),
            }),
            database::types::ci::Labels::parse(Vec::new()).unwrap(),
            database::types::ci::MaxConcurrency::try_new(1).unwrap(),
            true,
        ),
    )
    .await
    .unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, .. } = paired else {
        panic!("expected paired worker");
    };

    let refusal = "mutation target `elo-mutants` batch Job was refused by the cluster \
        (HTTP 422 Invalid): memory limit 8Gi exceeds batch-jobs limit 4Gi";
    client
        .execute(
            "UPDATE runs
             SET state = 'running',
                 version = version + 1,
                 started_at = now(),
                 updated_at = now()
             WHERE id = $1",
            &[&*run.id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE jobs
             SET state = 'leased',
                 worker_id = $2,
                 lease_id = 1,
                 attempt = 1,
                 lease_expires_at = now() + INTERVAL '5 minutes',
                 updated_at = now()
             WHERE id = $1",
            &[&*jobs[0].id, &*worker.id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE jobs
             SET state = 'running',
                 started_at = now(),
                 updated_at = now()
             WHERE id = $1",
            &[&*jobs[0].id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE jobs
             SET state = 'failed',
                 lease_expires_at = NULL,
                 summary_markdown = $1::text::ci_summary_markdown,
                 finished_at = now(),
                 updated_at = now()
             WHERE id = $2",
            &[&refusal, &*jobs[0].id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE runs
             SET state = 'failed',
                 version = version + 1,
                 finished_at = now(),
                 updated_at = now()
             WHERE id = $1",
            &[&*run.id],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE slots
             SET status = 'active',
                 run_id = $1
             WHERE id = (
                 SELECT id FROM slots
                 WHERE schedule_id = (
                     SELECT id FROM schedules WHERE public_id = $2::text::uuid
                 )
                 ORDER BY starts_at ASC
                 LIMIT 1
             )",
            &[&*run.id, &schedule_id],
        )
        .await
        .unwrap();

    client
        .execute(
            "INSERT INTO ci_schedule_firings (
               project_id, cron_expression, ref_name, time_zone, scheduled_at, run_id
             )
             SELECT project_id, cron_expression, ref_name, time_zone, '2026-12-24 06:00:00+00', $1
             FROM ci_schedules",
            &[&*run.id],
        )
        .await
        .unwrap();

    let mutation_runs = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_mutation_runs",
            serde_json::json!({ "project": "elo", "limit": 5 }),
        )
        .await,
    );
    let runs_arr = mutation_runs["runs"].as_array().unwrap();
    assert_eq!(runs_arr.len(), 1);
    assert_eq!(runs_arr[0]["state"], serde_json::json!("failed"));
    assert_eq!(runs_arr[0]["summary_markdown"], serde_json::json!(refusal));

    let schedules_json = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_schedules",
            serde_json::json!({ "project": "elo", "horizon_days": 7 }),
        )
        .await,
    );
    let listed = schedules_json["schedules"].as_array().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["last_run"]["run_id"], serde_json::json!(*run.id));
    assert_eq!(listed[0]["last_run"]["state"], serde_json::json!("failed"));
    assert_eq!(listed[0]["last_run"]["failure_reason"], serde_json::json!(refusal));
    let ci_schedules = schedules_json["ci_schedules"].as_array().unwrap();
    assert_eq!(ci_schedules.len(), 1);
    let nightly = &ci_schedules[0];
    assert_eq!(nightly["project_slug"], serde_json::json!("elo"));
    assert_eq!(nightly["name"], serde_json::json!("batch-images"));
    assert_eq!(nightly["cron"], serde_json::json!("0 3 * * *"));
    assert_eq!(nightly["time_zone"], serde_json::json!("America/Sao_Paulo"));
    assert_eq!(nightly["ref_name"], serde_json::json!("refs/heads/main"));
    assert_eq!(nightly["readiness"], serde_json::json!("missing_branch_head"));
    assert!(nightly["next_run_at"].as_str().unwrap().ends_with("T06:00:00Z"), "{nightly}");
    assert_eq!(nightly["last_run"]["run_id"], serde_json::json!(*run.id));
    assert_eq!(nightly["last_run"]["state"], serde_json::json!("failed"));
    assert_eq!(nightly["last_run"]["scheduled_at"], serde_json::json!("2026-12-24T06:00:00Z"));
    assert_eq!(schedules_json["ci_schedules_truncated"], serde_json::json!(false));

    let on_one_machine = tool_json(
        &call_tool(
            &router,
            &reader,
            "list_schedules",
            serde_json::json!({ "project": "elo", "capacity_unit": "homelab-1" }),
        )
        .await,
    );
    assert_eq!(on_one_machine["schedules"].as_array().unwrap().len(), 1);
    assert_eq!(on_one_machine["ci_schedules"], serde_json::json!([]));

    let oversized_schedule = call_tool(
        &router,
        &writer,
        "create_schedule",
        serde_json::json!({
            "project": "elo",
            "kind": "mutation",
            "capacity_unit": "homelab-small",
            "days_of_week": 127,
            "start_minute_of_day": 180,
            "time_zone": "UTC",
            "duration_seconds": 3600,
            "enabled": true,
        }),
    )
    .await;
    assert_eq!(oversized_schedule["result"]["isError"], serde_json::json!(true));
    let err_text = oversized_schedule["result"]["content"][0]["text"].as_str().unwrap();
    assert!(err_text.contains("elo-mutants"), "{err_text}");
    assert!(err_text.contains("6000m"), "{err_text}");
    assert!(err_text.contains("8192 MiB"), "{err_text}");
    assert!(err_text.contains("2000m"), "{err_text}");
    assert!(err_text.contains("4096 MiB"), "{err_text}");

    let now = db_now(&client).await;
    let oversized_slot = call_tool(
        &router,
        &writer,
        "book_slot",
        serde_json::json!({
            "project": "elo",
            "kind": "mutation",
            "capacity_unit": "homelab-small",
            "starts_at": rfc3339(now + time::Duration::hours(24)),
            "ends_at": rfc3339(now + time::Duration::hours(25)),
        }),
    )
    .await;
    assert_eq!(oversized_slot["result"]["isError"], serde_json::json!(true));
    let slot_err_text = oversized_slot["result"]["content"][0]["text"].as_str().unwrap();
    assert!(slot_err_text.contains("elo-mutants"), "{slot_err_text}");
    assert!(slot_err_text.contains("8192 MiB"), "{slot_err_text}");
    assert!(slot_err_text.contains("4096 MiB"), "{slot_err_text}");

    let recorded: i64 =
        client.query_one("SELECT count(*) FROM mcp_schedule_actions", &[]).await.unwrap().get(0);
    assert_eq!(recorded, 1);

    closer.close();
}

#[tokio::test]
async fn mcp_surfaces_gated_worker_and_job_wait_reason() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, _client) = pool_of(&test_database).await;
    let router = handlers::mcp::router(handlers::mcp::McpState::new(
        pool.clone(),
        std::sync::Arc::new(seal::testing::cipher()),
    ));
    let reader = mint_read_token(&pool, "inspect", "7d").await;

    let features::projects::UpsertProjectOutcome::Upserted(project) = database::within(
        database::Budget::of(1),
        features::projects::upsert(
            &pool,
            database::queries::projects::UpsertProject {
                slug: "mobile".parse().unwrap(),
                github_owner: "lorenzolfm".parse().unwrap(),
                github_repo: "mobile".parse().unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(777).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(888).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ProjectVisibility::Private,
                trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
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

    let pairing = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            &pool,
            &database::types::ci::Labels::parse(vec!["macbook".to_owned()]).unwrap(),
            &database::types::ci::CodeRule::AnyRun,
            Some(database::types::WorkerName::try_from("macbook").unwrap()),
            database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_mins(10),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, .. } = database::within(
        database::Budget::of(1),
        features::ci_workers::pair_worker(
            &pool,
            pairing.token.as_str(),
            database::types::WorkerName::try_from("macbook").unwrap(),
            database::types::ci::WorkerTarget::Aarch64Darwin,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(12).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(32_768).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(68_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                false,
                false,
            ),
            database::types::ci::Labels::parse(Vec::new()).unwrap(),
            database::types::ci::MaxConcurrency::try_new(1).unwrap(),
            true,
        ),
    )
    .await
    .unwrap() else {
        panic!("expected paired worker");
    };

    let (hb, _) = database::within(
        database::Budget::of(1),
        features::ci_workers::heartbeat(
            &pool,
            worker.id,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(12).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(32_768).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(68_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                false,
                false,
            ),
            false,
            None,
            Vec::new(),
            Some(database::queries::ci_workers::WorkerGateReport {
                kind: database::types::WorkerGateKind::Disk,
                reason: database::types::ci::GateReason::parse("root disk at 85%, limit 85%")
                    .unwrap(),
            }),
            None,
        ),
    )
    .await
    .unwrap();
    assert!(matches!(hb, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));

    let features::runs::TriggerRunOutcome::Created { run, .. } = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project.public_id,
                trigger_event: database::types::RunTriggerEvent::Manual,
                ref_name: "refs/heads/main".parse().unwrap(),
                head_sha: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "lorenzolfm".parse().unwrap(),
                jobs: vec![features::runs::TriggerJobSpec {
                    name: "ios-check".parse().unwrap(),
                    kind: database::types::JobKind::Step,
                    target_public_id: None,
                    depends_on: Vec::new(),
                    required_arch: database::types::WorkerArch::Aarch64,
                    required_labels: Vec::new(),
                    spec_json: serde_json::json!({}),
                    max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                }],
            },
        ),
    )
    .await
    .unwrap() else {
        panic!("expected created run");
    };

    let all_workers =
        tool_json(&call_tool(&router, &reader, "list_workers", serde_json::json!({})).await);
    assert_eq!(all_workers["workers"].as_array().unwrap().len(), 1);
    assert_eq!(all_workers["workers"][0]["name"], serde_json::json!("macbook"));
    assert_eq!(all_workers["workers"][0]["status"], serde_json::json!("gated"));
    assert_eq!(all_workers["workers"][0]["online"], serde_json::json!(false));
    assert_eq!(all_workers["workers"][0]["gate"]["kind"], serde_json::json!("disk"));
    assert_eq!(
        all_workers["workers"][0]["gate"]["reason"],
        serde_json::json!("root disk at 85%, limit 85%")
    );
    assert!(all_workers["workers"][0]["gate"]["since"].is_string());

    let online_only = tool_json(
        &call_tool(&router, &reader, "list_workers", serde_json::json!({ "online_only": true }))
            .await,
    );
    assert_eq!(online_only["workers"].as_array().unwrap().len(), 0);

    let run_detail = tool_json(
        &call_tool(
            &router,
            &reader,
            "get_run",
            serde_json::json!({ "run_id": run.public_id.to_string() }),
        )
        .await,
    );
    assert_eq!(
        run_detail["jobs"][0]["wait_reason"],
        serde_json::json!("waiting for macbook: root disk at 85%, limit 85%")
    );

    closer.close();
}

#[tokio::test]
async fn mcp_list_workers_and_get_run_expose_headroom_and_job_sizes() {
    let test_db = database::testing::test_database().await;
    let (pool, closer, pg) = pool_of(&test_db).await;
    let cipher = std::sync::Arc::new(seal::testing::cipher());
    let router = handlers::mcp::router(handlers::mcp::McpState::new(
        pool.clone(),
        std::sync::Arc::clone(&cipher),
    ));
    let reader = mint_read_token(&pool, "headroom-inspect", "7d").await;

    let features::projects::UpsertProjectOutcome::Upserted(project) = database::within(
        database::Budget::of(1),
        features::projects::upsert(
            &pool,
            database::queries::projects::UpsertProject {
                slug: "headroom-proj".parse().unwrap(),
                github_owner: "lorenzolfm".parse().unwrap(),
                github_repo: "headroom-proj".parse().unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(91_001).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(91_002).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ProjectVisibility::Private,
                trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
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
    let pairing = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            &pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            Some("desktop".parse().unwrap()),
            database::queries::ci_workers::PairingTokenTtl::try_new(
                std::time::Duration::from_mins(5),
            )
            .unwrap(),
        ),
    )
    .await
    .unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, .. } = database::within(
        database::Budget::of(1),
        features::ci_workers::pair_worker(
            &pool,
            pairing.token.as_str(),
            "desktop".parse().unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(32).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(61_440).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(200_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                false,
                false,
            ),
            database::types::ci::Labels::parse(vec!["desktop".to_owned()]).unwrap(),
            database::types::ci::MaxConcurrency::try_new(4).unwrap(),
            true,
        ),
    )
    .await
    .unwrap() else {
        panic!("expected paired worker");
    };

    let headroom = database::queries::ci_workers::WorkerHeadroom::try_from_raw(
        Some(24_000),
        Some(48_000),
        Some(200_000),
        Some(180_000),
        Some(true),
    )
    .unwrap();
    let (hb, _) = database::within(
        database::Budget::of(1),
        features::ci_workers::heartbeat(
            &pool,
            worker.id,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(32).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(61_440).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(200_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                false,
                false,
            ),
            true,
            None,
            Vec::new(),
            None,
            headroom,
        ),
    )
    .await
    .unwrap();
    assert!(matches!(hb, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));

    let workers_fresh =
        tool_json(&call_tool(&router, &reader, "list_workers", serde_json::json!({})).await);
    assert_eq!(workers_fresh["workers"][0]["headroom"]["stale"], serde_json::json!(false));
    assert_eq!(
        workers_fresh["workers"][0]["headroom"]["cores_free_millicores"],
        serde_json::json!(24_000)
    );
    assert_eq!(
        workers_fresh["workers"][0]["headroom"]["memory_available_mib"],
        serde_json::json!(48_000)
    );
    assert_eq!(
        workers_fresh["workers"][0]["headroom"]["nix_store_disk_free_mib"],
        serde_json::json!(180_000)
    );
    assert_eq!(workers_fresh["workers"][0]["headroom"]["owner_active"], serde_json::json!(true));
    assert!(workers_fresh["workers"][0]["headroom"]["age_seconds"].is_u64());

    pg.execute("ALTER TABLE workers DISABLE TRIGGER workers_revoked_is_terminal", &[])
        .await
        .unwrap();
    pg.execute(
        "UPDATE workers \
         SET created_at = created_at - INTERVAL '2 minutes', \
             headroom_reported_at = headroom_reported_at - INTERVAL '45 seconds' \
         WHERE id = $1",
        &[&*worker.id],
    )
    .await
    .unwrap();
    pg.execute("ALTER TABLE workers ENABLE TRIGGER workers_revoked_is_terminal", &[])
        .await
        .unwrap();

    let workers_stale =
        tool_json(&call_tool(&router, &reader, "list_workers", serde_json::json!({})).await);
    assert_eq!(workers_stale["workers"][0]["headroom"]["stale"], serde_json::json!(true));
    assert_eq!(
        workers_stale["workers"][0]["headroom"]["cores_free_millicores"],
        serde_json::Value::Null
    );
    assert_eq!(
        workers_stale["workers"][0]["headroom"]["memory_available_mib"],
        serde_json::Value::Null
    );
    assert!(workers_stale["workers"][0]["headroom"]["age_seconds"].as_u64().unwrap() >= 31);

    let features::runs::TriggerRunOutcome::Created { run, jobs, .. } = database::within(
        database::Budget::of(1),
        features::runs::trigger_run(
            &pool,
            features::runs::TriggerRunRequest {
                project_public_id: project.public_id,
                trigger_event: database::types::RunTriggerEvent::Manual,
                ref_name: "refs/heads/main".parse().unwrap(),
                head_sha: "ffffffffffffffffffffffffffffffffffffffff".parse().unwrap(),
                base_sha: None,
                pr_number: None,
                actor: "lorenzolfm".parse().unwrap(),
                jobs: vec![features::runs::TriggerJobSpec {
                    name: "clippy".parse().unwrap(),
                    kind: database::types::JobKind::NixBuild,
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
    .unwrap() else {
        panic!("expected created run");
    };
    let job_id = jobs[0].id;
    let leased = Box::pin(database::within(
        database::Budget::of(1),
        features::ci_runs::lease_job(
            &pool,
            std::sync::Arc::clone(&cipher),
            worker.id,
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(2))
                .unwrap(),
        ),
    ))
    .await
    .unwrap();
    let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased, .. } = leased else {
        panic!("expected leased job");
    };
    let renewed = database::within(
        database::Budget::of(1),
        features::ci_runs::renew_lease(
            &pool,
            worker.id,
            job_id,
            leased.lease_id,
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(2))
                .unwrap(),
            true,
        ),
    )
    .await
    .unwrap();
    assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let stats = features::metrics::WorkerJobStats {
        nix_builds: Some(features::metrics::NixBuildCounts::try_new(1, 0).unwrap()),
        resources: Some(
            database::queries::job_resources::JobResourceUsage::try_from_raw(
                Some(3_072),
                Some(12_000),
                Some(3_000),
                Some(4_000),
            )
            .unwrap(),
        ),
        ..Default::default()
    };
    let completed = Box::pin(database::within(
        database::Budget::of(1),
        features::ci_runs::complete_job(
            &pool,
            worker.id,
            job_id,
            leased.lease_id,
            &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
            Some(&stats),
            None,
        ),
    ))
    .await
    .unwrap();
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let run_detail = tool_json(
        &call_tool(
            &router,
            &reader,
            "get_run",
            serde_json::json!({ "run_id": run.public_id.to_string() }),
        )
        .await,
    );
    assert_eq!(run_detail["jobs"][0]["measured_size"]["peak_memory_mib"], serde_json::json!(3_072));
    assert_eq!(run_detail["jobs"][0]["measured_size"]["cpu_time_ms"], serde_json::json!(12_000));
    assert_eq!(
        run_detail["jobs"][0]["measured_size"]["cpu_cores_millicores"],
        serde_json::json!(3_000)
    );
    assert_eq!(run_detail["jobs"][0]["measured_size"]["wall_time_ms"], serde_json::json!(4_000));
    assert_eq!(run_detail["jobs"][0]["expected_size"]["memory_mib"], serde_json::json!(3_072));
    assert_eq!(
        run_detail["jobs"][0]["expected_size"]["cores_millicores"],
        serde_json::json!(3_000)
    );
    assert_eq!(
        run_detail["jobs"][0]["expected_size"]["memory_source"],
        serde_json::json!("measured")
    );

    closer.close();
}

#[tokio::test]
async fn a_stored_analyst_token_cannot_list_or_call_any_tool() {
    let test_database = database::testing::test_database().await;
    let (pool, closer, client) = pool_of(&test_database).await;
    let cipher = std::sync::Arc::new(seal::testing::cipher());
    let router = handlers::mcp::router(handlers::mcp::McpState::new(pool.clone(), cipher));
    let writer = mint_writer(&pool, "writer").await;
    let retired = format!("gmcp_{}", "a".repeat(43));
    let digest = sha2::Sha256::digest(retired.as_bytes());
    upsert_test_project(&pool, "elo", 1, true).await;
    let inserted = client
        .execute(
            "INSERT INTO mcp_tokens
                (public_id, name, scope, token_sha256, created_at, expires_at, project_id)
             SELECT uuidv7(), 'retired', 'analyst', ($1::bytea)::sha256, now(),
                    now() + interval '1 hour', id FROM projects WHERE slug = 'elo'",
            &[&digest.as_slice()],
        )
        .await
        .unwrap();
    assert_eq!(inserted, 1);

    let list = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    let denied = async |body: &serde_json::Value| {
        let (status, _, _) = post_mcp(&router, Some(&retired), body).await;
        assert_eq!(status, axum::http::StatusCode::UNAUTHORIZED, "{body}");
    };
    denied(&list).await;
    let (_, _, bytes) = post_mcp(&router, Some(&writer), &list).await;
    let listed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 24);
    for tool in tools {
        denied(&serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":tool["name"],"arguments":{}}}))
        .await;
    }
    let revoked = database::within(
        database::Budget::of(1),
        features::mcp_tokens::revoke_by_name(&pool, "retired".parse().unwrap()),
    )
    .await
    .unwrap();
    assert!(matches!(revoked, features::mcp_tokens::RevokeOutcome::Revoked(_)));
    let replacement = mint_read_token(&pool, "retired", "1d").await;
    denied(&list).await;
    let (status, _, _) = post_mcp(&router, Some(&replacement), &list).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    closer.close();
}
