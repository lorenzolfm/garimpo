type ControlClient =
    crate::proto::control_service_client::ControlServiceClient<tonic::transport::Channel>;
type ProjectsClient =
    crate::proto::projects_service_client::ProjectsServiceClient<tonic::transport::Channel>;
type RunsClient = crate::proto::runs_service_client::RunsServiceClient<tonic::transport::Channel>;
type GarimpoClient =
    crate::proto::garimpo_service_client::GarimpoServiceClient<tonic::transport::Channel>;
type WorkerClient =
    crate::proto::worker_service_client::WorkerServiceClient<tonic::transport::Channel>;

fn bearer_request<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

async fn connect_control(served: &crate::testing::Served) -> (ControlClient, String) {
    let admin_channel = tonic::transport::Endpoint::from_shared(served.admin_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    (ControlClient::new(admin_channel), token)
}

#[tokio::test]
async fn control_and_worker_grpc_services_run_full_ci_lifecycle() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec!["homelab-2".to_owned()],
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_ne!(issued.token, "");

    let pair_request = || crate::proto::PairRequest {
        pairing_token: issued.token.clone(),
        name: "homelab-2".to_owned(),
        target: Some(crate::proto::WorkerTargetInput {
            target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
        }),
        hardware: Some(crate::proto::WorkerHardware {
            cpu_cores: 8,
            memory_mib: 16_384,
            disk_free_mib: 50_000,
        }),
        capabilities: Some(crate::proto::WorkerCapabilities {
            nix: true,
            nix_eval_jobs: true,
            podman: true,
            docker: false,
            fuzz: false,
            batch_lane: None,
        }),
        labels: vec!["nix".to_owned()],
        max_concurrency: 2,
        accepting_work: true,
        budget: None,
        supports_budget_leasing: false,
    };

    let paired = worker_client.pair(pair_request()).await.unwrap().into_inner();
    let worker = paired.worker.unwrap();
    let bearer = paired.bearer_token;
    assert_eq!(worker.labels, ["homelab-2", "nix"]);

    let Err(replay) = worker_client.pair(pair_request()).await else {
        panic!("expected replayed pairing token to fail");
    };
    assert_eq!(replay.code(), tonic::Code::Unauthenticated);

    let unauth_hb = worker_client
        .heartbeat(crate::proto::HeartbeatRequest {
            budget_limit: None,
            nix_daemon_memory: None,
            build: None,
            owner_budget: None,
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 16_384,
                disk_free_mib: 49_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: true,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            accepting_work: true,
            active_jobs: 0,
            blocked_ci_slots: 0,
            blocked_ci_slots_by: None,
            rooted_run_ids: Vec::new(),
            gate: None,
            headroom: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap_err();
    assert_eq!(unauth_hb.code(), tonic::Code::Unauthenticated);

    let beat = |build: &str| {
        bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: Some(build.to_owned()),
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 8,
                    memory_mib: 16_384,
                    disk_free_mib: 49_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: true,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: None,
                supports_budget_leasing: false,
            },
            &bearer,
        )
    };
    let hb = worker_client.heartbeat(beat("siqjsnab0mxz")).await.unwrap().into_inner();
    assert!(!hb.drain_requested);
    let malformed = worker_client.heartbeat(beat("not a build")).await.unwrap_err();
    assert_eq!(malformed.code(), tonic::Code::InvalidArgument);
    let (client, connection) =
        tokio_postgres::connect(served.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    drop(tokio::spawn(connection));
    let stored = client.query_one("SELECT build::text FROM workers", &[]).await.unwrap();
    assert_eq!(stored.get::<_, Option<String>>(0).as_deref(), Some("siqjsnab0mxz"));

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: 1001,
                installation_id: 2002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                        crate::proto::TrustedAuthorsPolicyInput {
                            trusted_authors: vec!["lorenzolfm".to_owned()],
                            allow_forks: false,
                        },
                    ),
                ),
                default_labels: vec!["nix".to_owned()],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    control
        .upsert_project_secret(bearer_request(
            crate::proto::UpsertProjectSecretRequest {
                project_id: project.id,
                name: "DEPLOY_TOKEN".to_owned(),
                branch_pattern: "refs/heads/main".to_owned(),
                plaintext_value: b"secret-deploy-value".to_vec(),
            },
            &admin_token,
        ))
        .await
        .unwrap();

    let Err(pr_secret_err) = control
        .upsert_project_secret(bearer_request(
            crate::proto::UpsertProjectSecretRequest {
                project_id: project.id,
                name: "BAD_PR_SECRET".to_owned(),
                branch_pattern: "refs/pull/1/head".to_owned(),
                plaintext_value: b"nope".to_vec(),
            },
            &admin_token,
        ))
        .await
    else {
        panic!("expected PR-scoped secret to be rejected");
    };
    assert_eq!(pr_secret_err.code(), tonic::Code::InvalidArgument);

    let nul_spec_err = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "a".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "bad-spec".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: Vec::new(),
                    spec_json: r#"{"cmd":"echo \u0000"}"#.to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(nul_spec_err.code(), tonic::Code::InvalidArgument);

    let main_run = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Push(
                    crate::proto::PushTriggerInput { base_sha: None },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "a".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "nix-eval".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["nix".to_owned()],
                    spec_json: r#"{"ci_toml_step":"nix-eval"}"#.to_owned(),
                    max_attempts: Some(2),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let eval_job = &main_run.jobs[0];

    let assignment = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    assert_eq!(assignment.job.as_ref().unwrap().id, eval_job.id);
    assert_eq!(assignment.lease_id, 1);
    assert!(assignment.secrets.is_empty());

    let mut baseline = String::from("PASS [0.005s] (1/12) lib slow_on_pr\n");
    for index in 2..12 {
        use std::fmt::Write as _;
        writeln!(baseline, "PASS [2.000s] ({index}/12) lib case_{index}").unwrap();
    }
    baseline.push_str("PASS [1.000s] (12/12) lib other\n");
    let log_chunks = tokio_stream::iter(vec![
        crate::proto::StreamLogsRequest {
            job_id: eval_job.id,
            lease_id: assignment.lease_id,
            stream: Some(crate::proto::JobLogStreamInput {
                stream: Some(crate::proto::job_log_stream_input::Stream::Stdout(())),
            }),
            data: b"evaluating flake\n".to_vec(),
            position: None,
            received_at: None,
        },
        crate::proto::StreamLogsRequest {
            job_id: eval_job.id,
            lease_id: assignment.lease_id,
            stream: Some(crate::proto::JobLogStreamInput {
                stream: Some(crate::proto::job_log_stream_input::Stream::Stderr(())),
            }),
            data: baseline.as_bytes().to_vec(),
            position: None,
            received_at: None,
        },
        crate::proto::StreamLogsRequest {
            job_id: eval_job.id,
            lease_id: assignment.lease_id,
            stream: Some(crate::proto::JobLogStreamInput {
                stream: Some(crate::proto::job_log_stream_input::Stream::System(())),
            }),
            data: b"done\n".to_vec(),
            position: None,
            received_at: None,
        },
    ]);
    let streamed =
        worker_client.stream_logs(bearer_request(log_chunks, &bearer)).await.unwrap().into_inner();
    assert_eq!(streamed.chunks_accepted, 3);
    assert_eq!(streamed.last_seq, Some(2));
    assert!(!streamed.truncated);

    let renewed = worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: eval_job.id,
                lease_id: assignment.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(!renewed.cancel_requested);

    let eval_completed = worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: eval_job.id,
                lease_id: assignment.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput {
                        summary_markdown: Some("eval passed".to_owned()),
                    },
                )),
                stats: None,
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(eval_completed.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));

    let mut read_logs = control
        .stream_job_logs(bearer_request(
            crate::proto::StreamJobLogsRequest {
                job_id: eval_job.id,
                after_seq: None,
                follow: false,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let mut received = Vec::new();
    while let Some(item) = read_logs.message().await.unwrap() {
        received.push(item.chunk.unwrap().data);
    }
    assert_eq!(
        received,
        [b"evaluating flake\n".to_vec(), baseline.into_bytes(), b"done\n".to_vec()]
    );

    control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::PullRequest(
                    crate::proto::PullRequestTriggerInput {
                        pr_number: 7,
                        base_sha: "b".repeat(40),
                    },
                )),
                ref_name: "refs/pull/7/head".to_owned(),
                head_sha: "c".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "nix-eval".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["nix".to_owned()],
                    spec_json: r#"{"ci_toml_step":"nix-eval"}"#.to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap();

    let pr_assignment = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    assert!(pr_assignment.secrets.is_empty(), "PR runs must never receive project secrets");

    let job_id = pr_assignment.job.unwrap().id;
    let lease_id = pr_assignment.lease_id;
    let timings = crate::proto::GetJobTestTimingsRequest { job_id, attempt: 1 };
    let running = worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(!running.cancel_requested);
    assert!(
        control
            .get_job_test_timings(bearer_request(timings, &admin_token))
            .await
            .unwrap()
            .into_inner()
            .report
            .is_none()
    );
    let output = concat!(
        "PASS [4.321s] (1/2) lib slow_on_pr\n",
        "PASS [0.010s] (2/2) lib other\n",
        "Summary [4.325s] 2 tests run: 2 passed, 0 skipped\n",
    );
    let logged = worker_client
        .stream_logs(bearer_request(
            tokio_stream::iter([crate::proto::StreamLogsRequest {
                job_id,
                lease_id,
                stream: Some(crate::proto::JobLogStreamInput {
                    stream: Some(crate::proto::job_log_stream_input::Stream::Stderr(())),
                }),
                data: output.as_bytes().to_vec(),
                position: None,
                received_at: None,
            }]),
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(logged.chunks_accepted, 1);
    let junit_xml = b"<testsuite name=\"lib\"><testcase name=\"slow_on_pr\"/></testsuite>".to_vec();
    let junit_metadata = crate::proto::UploadJobArtifactMetadata {
        job_id,
        lease_id,
        kind: Some(crate::proto::ArtifactKindInput {
            kind: Some(crate::proto::artifact_kind_input::Kind::JunitReport(())),
        }),
        relative_path: "junit/attempt-1/junit.xml".to_owned(),
        size_bytes: u64::try_from(junit_xml.len()).unwrap(),
        sha256: <sha2::Sha256 as sha2::Digest>::digest(&junit_xml).to_vec(),
        metadata_json: "{}".to_owned(),
        has_payload: true,
    };
    worker_client
        .upload_job_artifact(bearer_request(
            tokio_stream::iter(
                [
                    crate::proto::upload_job_artifact_request::Payload::Metadata(junit_metadata),
                    crate::proto::upload_job_artifact_request::Payload::Chunk(junit_xml),
                ]
                .map(|payload| crate::proto::UploadJobArtifactRequest { payload: Some(payload) }),
            ),
            &bearer,
        ))
        .await
        .unwrap();
    let finished = worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id,
                stats: None,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(finished.job.unwrap().state, i32::from(crate::proto::JobState::Succeeded));
    let report = control
        .get_job_test_timings(bearer_request(timings, &admin_token))
        .await
        .unwrap()
        .into_inner()
        .report
        .unwrap();
    assert_eq!(report.attempt, 1);
    assert_eq!(report.suites.len(), 1);
    let suite = &report.suites[0];
    assert_eq!(suite.total_ms, Some(4325));
    assert_eq!(suite.slowest[0].name, "lib slow_on_pr");
    assert_eq!(suite.slowest[0].ms, 4321);
    assert_eq!(suite.slowest[0].main_ms, Some(5));
    assert_eq!(suite.slowest[1].main_ms, Some(1000));
    assert_eq!(suite.last.as_ref().unwrap().name, "lib other");
    assert_eq!(suite.last.as_ref().unwrap().alone_ms, None);
    assert_eq!(report.junit.unwrap().passed, 1);

    control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Push(
                    crate::proto::PushTriggerInput { base_sha: None },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "d".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "lint".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: Vec::new(),
                    spec_json: r#"{"ci_toml_step":"lint"}"#.to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap();
    let lint_assignment = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    assert_eq!(lint_assignment.job.unwrap().name, "lint");
    assert!(lint_assignment.secrets.is_empty(), "a step that lists no secrets gets none");

    control
        .revoke_worker(bearer_request(
            crate::proto::RevokeWorkerRequest { worker_id: worker.id },
            &admin_token,
        ))
        .await
        .unwrap();
    let revoked_hb = worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 8,
                    memory_mib: 16_384,
                    disk_free_mib: 49_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: true,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: None,
                supports_budget_leasing: false,
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(revoked_hb.code(), tonic::Code::Unauthenticated);
}

#[tokio::test]
async fn watch_run_releases_permits_on_client_drop_and_non_follow_logs_skip_watch_cap() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "watch-ci".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "watch-ci".to_owned(),
                github_repo_id: 7777,
                installation_id: 8888,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                        crate::proto::TrustedAuthorsPolicyInput {
                            trusted_authors: vec!["lorenzolfm".to_owned()],
                            allow_forks: false,
                        },
                    ),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let triggered = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "e".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "step-a".to_owned(),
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
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let run_id = triggered.run.unwrap().id;
    let job_id = triggered.jobs[0].id;

    let mut held = Vec::with_capacity(crate::testing::STREAMS_MAX.get());
    for _ in 0..crate::testing::STREAMS_MAX.get() {
        let mut stream = control
            .watch_run(bearer_request(crate::proto::WatchRunRequest { run_id }, &admin_token))
            .await
            .unwrap()
            .into_inner();
        assert!(stream.message().await.unwrap().is_some());
        held.push(stream);
    }

    let saturated = control
        .watch_run(bearer_request(crate::proto::WatchRunRequest { run_id }, &admin_token))
        .await
        .unwrap_err();
    assert_eq!(saturated.code(), tonic::Code::ResourceExhausted);

    let mut non_follow = control
        .stream_job_logs(bearer_request(
            crate::proto::StreamJobLogsRequest { job_id, after_seq: None, follow: false },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(non_follow.message().await.unwrap().is_none());

    let before_drop = tokio::time::Instant::now();
    drop(held);
    let mut reopened = None;
    for _ in 0..40 {
        match control
            .watch_run(bearer_request(crate::proto::WatchRunRequest { run_id }, &admin_token))
            .await
        {
            Ok(response) => {
                reopened = Some(response.into_inner());
                break;
            },
            Err(status) if status.code() == tonic::Code::ResourceExhausted => {
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            },
            Err(status) => panic!("unexpected watch_run status after drop: {status}"),
        }
    }
    assert!(reopened.is_some(), "watch permit was not released promptly after client drop");
    assert!(
        before_drop.elapsed() < crate::testing::IDLE_MAX,
        "watch permit took {:?}, should release well before IDLE_MAX",
        before_drop.elapsed(),
    );
}

#[tokio::test]
async fn a_lease_carries_its_project_and_the_reaper_ends_it_as_worker_lost_past_its_ttl() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: None,
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "homelab-2".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 1_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "tiny".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "tiny".to_owned(),
                github_repo_id: 3003,
                installation_id: 4004,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    let triggered = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "b".repeat(40),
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
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let run_id = triggered.run.unwrap().id;

    let assignment = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 1, nanos: 0 }),
                lane: None,
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let leased_project = assignment.project.unwrap();
    assert_eq!(leased_project.id, project.id);
    assert_eq!(leased_project.github_owner, "lorenzolfm");
    assert_eq!(leased_project.github_repo, "tiny");

    let (database, _close) = database_runtime::Database::build_with_budgeting(
        served.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );
    let pool = database.pool();
    let early = features::ci_runs::reap_stale(&pool).await.unwrap();
    assert_eq!(early.expired_leases, 0);

    let mut active_lease_id = assignment.lease_id;
    for retry in 1..=2 {
        tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
        let reaped = features::ci_runs::reap_stale(&pool).await.unwrap();
        assert_eq!(reaped.expired_leases, 1);
        let got = control
            .get_run(bearer_request(crate::proto::GetRunRequest { run_id }, &admin_token))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(got.run.unwrap().state, i32::from(crate::proto::RunState::Waiting));
        assert_eq!(got.jobs[0].state, i32::from(crate::proto::JobState::Queued));

        let next = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest {
                    lease_ttl: Some(prost_types::Duration { seconds: 1, nanos: 0 }),
                    lane: None,
                },
                &paired.bearer_token,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .unwrap();
        assert_eq!(next.lease_id, retry + 1);
        active_lease_id = next.lease_id;
    }

    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
    let reaped = features::ci_runs::reap_stale(&pool).await.unwrap();
    assert_eq!(reaped.expired_leases, 1);
    let again = features::ci_runs::reap_stale(&pool).await.unwrap();
    assert_eq!(again.expired_leases, 0);

    let got = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(got.run.unwrap().state, i32::from(crate::proto::RunState::Failed));
    assert_eq!(got.jobs[0].state, i32::from(crate::proto::JobState::WorkerLost));
    assert!(
        got.jobs[0]
            .summary_markdown
            .as_deref()
            .is_some_and(|summary| summary.contains("homelab-2")),
        "{:?}",
        got.jobs[0].summary_markdown,
    );

    let late = worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: got.jobs[0].id,
                lease_id: active_lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: None,
                summary_json: None,
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(late.code(), tonic::Code::FailedPrecondition);
}

#[tokio::test]
async fn git_managed_projects_are_read_only_over_grpc_and_machine_bound_tokens_enforce_name() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let (database, close_pool) = database_runtime::Database::build(
        served.test_database.database_url(),
        crate::databases::COMMAND,
    );
    let raw_projects = "\
[defaults]
installation_id = 9001
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"garimpo\"
repo = \"lorenzolfm/garimpo\"
github_repo_id = 4242
visibility = \"public\"
default_labels = [\"nix\"]
";
    let pool = database.pool();
    let reconciled = database::within(
        database::Budget::of(1),
        features::ci_projects::reconcile_projects_toml(&pool, raw_projects),
    )
    .await
    .unwrap();
    assert!(matches!(
        reconciled,
        features::ci_projects::ReconcileProjectsOutcome::Reconciled(
            features::ci_projects::ReconcileSummary { upserted: 1, disabled: 0 }
        )
    ));

    let listed = control
        .list_projects(bearer_request(
            crate::proto::ListProjectsRequest { limit: None },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.projects.len(), 1);
    assert!(listed.projects[0].managed_in_git);

    let denied = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: 4242,
                installation_id: 9001,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                        crate::proto::TrustedAuthorsPolicyInput {
                            trusted_authors: vec!["lorenzolfm".to_owned()],
                            allow_forks: false,
                        },
                    ),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(denied.code(), tonic::Code::FailedPrecondition);

    let bound = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec!["nix".to_owned()],
                ttl: Some(prost_types::Duration { seconds: 300, nanos: 0 }),
                machine_name: Some("homelab-2".to_owned()),
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let Err(mismatch) = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: bound.token.clone(),
            name: "wrong-host".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 1_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
    else {
        panic!("expected pairing token bound to homelab-2 to reject wrong-host");
    };
    assert_eq!(mismatch.code(), tonic::Code::PermissionDenied);

    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: bound.token,
            name: "homelab-2".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 1_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(paired.worker.unwrap().name, "homelab-2");
    close_pool.close();
}

#[tokio::test]
async fn complete_job_validates_worker_stats_and_accepts_old_worker_without_stats() {
    use prost::Message as _;

    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "legacy-and-new-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 10_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "stats-check".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "stats-check".to_owned(),
                github_repo_id: 99_107,
                installation_id: 42_107,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                        crate::proto::TrustedAuthorsPolicyInput {
                            trusted_authors: vec!["lorenzolfm".to_owned()],
                            allow_forks: false,
                        },
                    ),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let triggered = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "legacy-job".to_owned(),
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
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(triggered.jobs.len(), 1);

    let leased = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                lane: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let job_id = leased.job.unwrap().id;
    let lease_id = leased.lease_id;
    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();

    let invalid_cases = [
        crate::proto::JobExecutionStats {
            checkout_duration: Some(prost_types::Duration { seconds: -1, nanos: 0 }),
            ..Default::default()
        },
        crate::proto::JobExecutionStats {
            build_duration: Some(prost_types::Duration {
                seconds: i64::try_from(features::metrics::WORKER_PHASE_DURATION_MAX.as_secs())
                    .unwrap()
                    + 1,
                nanos: 0,
            }),
            ..Default::default()
        },
        crate::proto::JobExecutionStats {
            nix_builds: Some(crate::proto::NixBuildCounts {
                built: features::metrics::WORKER_NIX_BUILDS_MAX,
                cached: 1,
            }),
            ..Default::default()
        },
        crate::proto::JobExecutionStats {
            eval_cache_status: Some(crate::proto::EvalCacheStatusCounts {
                local: features::metrics::WORKER_EVAL_DERIVATIONS_MAX,
                cached: 1,
                not_built: 0,
                unknown: 0,
            }),
            ..Default::default()
        },
        crate::proto::JobExecutionStats {
            log_bytes_lost: Some(features::metrics::WORKER_LOG_BYTES_LOST_MAX + 1),
            ..Default::default()
        },
    ];
    for bad_stats in invalid_cases {
        let status = worker_client
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id,
                    lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: None },
                    )),
                    stats: Some(bad_stats),
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap_err();
        assert_eq!(status.code(), tonic::Code::InvalidArgument, "{status:?}");
    }

    let wire_without_stats = crate::proto::CompleteJobRequest {
        job_id,
        lease_id,
        outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
            crate::proto::JobSucceededInput { summary_markdown: Some("old worker ok".to_owned()) },
        )),
        stats: None,
        summary_json: None,
    }
    .encode_to_vec();
    let decoded_old =
        crate::proto::CompleteJobRequest::decode(wire_without_stats.as_slice()).unwrap();
    assert_eq!(decoded_old.stats, None);

    let completed = worker_client
        .complete_job(bearer_request(decoded_old, &bearer))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(completed.job.unwrap().state, i32::from(crate::proto::JobState::Succeeded));
    assert_eq!(completed.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));
}

#[tokio::test]
async fn control_plane_services_require_admin_listener_session_and_rbac_grants() {
    let served = crate::testing::Served::start().await.unwrap();
    let public_channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let admin_channel = tonic::transport::Endpoint::from_shared(served.admin_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();

    let mut public_garimpo = GarimpoClient::new(public_channel.clone());
    let ping = public_garimpo.ping(crate::proto::PingRequest {}).await.unwrap().into_inner();
    assert_ne!(ping.message, "");

    let mut public_worker = WorkerClient::new(public_channel.clone());
    let unauth_hb = public_worker
        .heartbeat(crate::proto::HeartbeatRequest {
            budget_limit: None,
            nix_daemon_memory: None,
            build: None,
            owner_budget: None,
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 10_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            accepting_work: true,
            active_jobs: 0,
            blocked_ci_slots: 0,
            blocked_ci_slots_by: None,
            rooted_run_ids: Vec::new(),
            gate: None,
            headroom: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap_err();
    assert_eq!(unauth_hb.code(), tonic::Code::Unauthenticated);

    let mut public_control = ControlClient::new(public_channel.clone());
    let mut public_projects = ProjectsClient::new(public_channel.clone());
    let mut public_runs = RunsClient::new(public_channel);
    assert_eq!(
        public_control
            .create_pairing_token(crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: None,
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            })
            .await
            .err()
            .unwrap()
            .code(),
        tonic::Code::Unimplemented,
    );
    assert_eq!(
        public_control
            .revoke_worker(crate::proto::RevokeWorkerRequest { worker_id: 1 })
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Unimplemented,
    );
    assert_eq!(
        public_projects
            .list_domain_projects(crate::proto::ListDomainProjectsRequest {
                limit: None,
                after: None,
                include_disabled: false,
            })
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Unimplemented,
    );
    assert_eq!(
        public_runs
            .cancel_run(crate::proto::RunsServiceCancelRunRequest {
                public_id: "not-a-uuid".to_owned(),
                reason: None,
            })
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Unimplemented,
    );

    let mut admin_control = ControlClient::new(admin_channel.clone());
    let mut admin_projects = ProjectsClient::new(admin_channel.clone());
    let mut admin_runs = RunsClient::new(admin_channel.clone());

    assert_eq!(
        admin_control
            .create_pairing_token(crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: None,
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            })
            .await
            .err()
            .unwrap()
            .code(),
        tonic::Code::Unauthenticated,
    );
    assert_eq!(
        admin_control
            .revoke_worker(crate::proto::RevokeWorkerRequest { worker_id: 1 })
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Unauthenticated,
    );
    assert_eq!(
        admin_control
            .upsert_project_secret(crate::proto::UpsertProjectSecretRequest {
                project_id: 0,
                name: String::new(),
                branch_pattern: String::new(),
                plaintext_value: Vec::new(),
            })
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Unauthenticated,
    );
    assert_eq!(
        admin_projects
            .list_domain_projects(crate::proto::ListDomainProjectsRequest {
                limit: None,
                after: None,
                include_disabled: false,
            })
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Unauthenticated,
    );
    assert_eq!(
        admin_runs
            .cancel_run(crate::proto::RunsServiceCancelRunRequest {
                public_id: "not-a-uuid".to_owned(),
                reason: None,
            })
            .await
            .unwrap_err()
            .code(),
        tonic::Code::Unauthenticated,
    );

    let (_, granter_initial) =
        crate::testing::create_admin_account(served.test_database.database_url(), "a@example.com")
            .await;
    let (operator_public_id, operator_initial) =
        crate::testing::create_admin_account(served.test_database.database_url(), "b@example.com")
            .await;

    let mut admin_svc =
        crate::proto::admin::admin_service_client::AdminServiceClient::new(admin_channel);
    let granter_token = admin_svc
        .sign_in(crate::proto::admin::SignInRequest {
            email: "a@example.com".to_owned(),
            password: granter_initial.clone(),
            second_factor: Some(crate::proto::admin::sign_in_request::SecondFactor::None(())),
        })
        .await
        .unwrap()
        .into_inner()
        .session_token;
    let granter_password = "correct horse battery staple";
    admin_svc
        .change_password(bearer_request(
            crate::proto::admin::ChangePasswordRequest {
                current_password: granter_initial,
                new_password: granter_password.to_owned(),
                second_factor: Some(
                    crate::proto::admin::change_password_request::SecondFactor::None(()),
                ),
            },
            &granter_token,
        ))
        .await
        .unwrap();

    let operator_token = admin_svc
        .sign_in(crate::proto::admin::SignInRequest {
            email: "b@example.com".to_owned(),
            password: operator_initial.clone(),
            second_factor: Some(crate::proto::admin::sign_in_request::SecondFactor::None(())),
        })
        .await
        .unwrap()
        .into_inner()
        .session_token;

    let must_change_err = admin_projects
        .list_domain_projects(bearer_request(
            crate::proto::ListDomainProjectsRequest {
                limit: None,
                after: None,
                include_disabled: false,
            },
            &operator_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(must_change_err.code(), tonic::Code::PermissionDenied);
    assert_eq!(must_change_err.message(), handlers::grpc::admin::MUST_CHANGE);

    admin_svc
        .change_password(bearer_request(
            crate::proto::admin::ChangePasswordRequest {
                current_password: operator_initial,
                new_password: "another correct horse battery".to_owned(),
                second_factor: Some(
                    crate::proto::admin::change_password_request::SecondFactor::None(()),
                ),
            },
            &operator_token,
        ))
        .await
        .unwrap();

    assert_eq!(
        admin_control
            .create_pairing_token(bearer_request(
                crate::proto::CreatePairingTokenRequest {
                    labels: Vec::new(),
                    ttl: None,
                    machine_name: None,
                    code_rule: Some(crate::proto::WorkerCodeRule {
                        rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                    }),
                },
                &operator_token,
            ))
            .await
            .err()
            .unwrap()
            .code(),
        tonic::Code::PermissionDenied,
    );
    assert_eq!(
        admin_control
            .revoke_worker(bearer_request(
                crate::proto::RevokeWorkerRequest { worker_id: 1 },
                &operator_token,
            ))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::PermissionDenied,
    );
    assert_eq!(
        admin_control
            .upsert_project_secret(bearer_request(
                crate::proto::UpsertProjectSecretRequest {
                    project_id: 1,
                    name: "SECRET".to_owned(),
                    branch_pattern: "refs/heads/main".to_owned(),
                    plaintext_value: b"val".to_vec(),
                },
                &operator_token,
            ))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::PermissionDenied,
    );
    assert_eq!(
        admin_projects
            .list_domain_projects(bearer_request(
                crate::proto::ListDomainProjectsRequest {
                    limit: None,
                    after: None,
                    include_disabled: false,
                },
                &operator_token,
            ))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::PermissionDenied,
    );
    assert_eq!(
        admin_runs
            .cancel_run(bearer_request(
                crate::proto::RunsServiceCancelRunRequest {
                    public_id: "not-a-uuid".to_owned(),
                    reason: None,
                },
                &operator_token,
            ))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::PermissionDenied,
    );

    for permission in [
        features::admin_permissions::Permission::CONTROL_CREATE_PAIRING_TOKEN,
        features::admin_permissions::Permission::PROJECTS_LIST_DOMAIN_PROJECTS,
    ] {
        admin_svc
            .grant_permission(bearer_request(
                crate::proto::admin::GrantPermissionRequest {
                    public_id: operator_public_id.to_string(),
                    method: permission.path(),
                    expiry: Some(crate::proto::admin::grant_permission_request::Expiry::Never(())),
                    proof: Some(crate::proto::admin::StepUpProof {
                        by: Some(crate::proto::admin::step_up_proof::By::Password(
                            crate::proto::admin::PasswordProof {
                                password: granter_password.to_owned(),
                                second_factor: Some(
                                    crate::proto::admin::password_proof::SecondFactor::None(()),
                                ),
                            },
                        )),
                    }),
                },
                &granter_token,
            ))
            .await
            .unwrap();
    }

    let issued = admin_control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_ne!(issued.token, "");

    let projects = admin_projects
        .list_domain_projects(bearer_request(
            crate::proto::ListDomainProjectsRequest {
                limit: None,
                after: None,
                include_disabled: false,
            },
            &operator_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(projects.projects.len(), 0);

    assert_eq!(
        admin_control
            .revoke_worker(bearer_request(
                crate::proto::RevokeWorkerRequest { worker_id: 1 },
                &operator_token,
            ))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::PermissionDenied,
    );
    assert_eq!(
        admin_control
            .upsert_project_secret(bearer_request(
                crate::proto::UpsertProjectSecretRequest {
                    project_id: 1,
                    name: "SECRET".to_owned(),
                    branch_pattern: "refs/heads/main".to_owned(),
                    plaintext_value: b"val".to_vec(),
                },
                &operator_token,
            ))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::PermissionDenied,
    );
}

#[tokio::test]
async fn control_grpc_says_why_a_run_failed_and_counts_it_in_the_trend() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec![],
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: Some("homelab-2".to_owned()),
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "homelab-2".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 16,
                memory_mib: 32_768,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: true,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec![],
            max_concurrency: 4,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: 9001,
                installation_id: 8001,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: vec![],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let triggered = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "nix-flake-check".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: vec![],
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec![],
                    spec_json: "{}".to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let run_id = triggered.run.unwrap().id;

    let leased = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let job_id = leased.job.unwrap().id;
    let lease_id = leased.lease_id;
    let line = "error: could not compile `elo` (lib) due to 1 error";
    let completed = worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                    crate::proto::JobFailedInput {
                        exit_code: Some(1),
                        summary_markdown: Some(line.to_owned()),
                    },
                )),
                stats: None,
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    let cause = i32::from(crate::proto::FailureCause::Code);
    assert_eq!(completed.job.unwrap().failure_cause, cause);

    let got = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(got.run.unwrap().failure_cause, cause);
    assert_eq!(got.jobs[0].failure_cause, cause);
    assert_eq!(got.jobs[0].failure_line.as_deref(), Some(line));
    let listed = control
        .list_runs(bearer_request(crate::proto::ListRunsRequest::default(), &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        listed.runs.iter().map(|run| (run.id, run.failure_cause)).collect::<Vec<_>>(),
        [(run_id, cause)]
    );

    let request = |project_id, runs: crate::proto::FailureTrendRuns, window_days| {
        crate::proto::GetFailureTrendRequest { project_id, runs: runs.into(), window_days }
    };
    let default_branch = crate::proto::FailureTrendRuns::DefaultBranch;
    let mut trend = async |request| {
        control
            .get_failure_trend(bearer_request(request, &admin_token))
            .await
            .map(|response| response.into_inner().days)
    };
    let days = trend(request(Some(project.id), default_branch, Some(14))).await.unwrap();
    assert_eq!(days.len(), 14);
    let finished: Vec<_> = days.iter().filter(|day| day.finished_runs > 0).collect();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].finished_runs, 1);
    assert_eq!(finished[0].failed_runs, [crate::proto::FailureCauseRuns { cause, runs: 1 }]);
    let pull_requests = crate::proto::FailureTrendRuns::PullRequests;
    let days = trend(request(None, pull_requests, Some(7))).await.unwrap();
    assert_eq!(days.len(), 7);
    assert!(days.iter().all(|day| day.finished_runs == 0 && day.failed_runs.is_empty()));

    let unspecified = crate::proto::FailureTrendRuns::Unspecified;
    for (request, code) in [
        (request(None, unspecified, None), tonic::Code::InvalidArgument),
        (request(None, default_branch, Some(365)), tonic::Code::InvalidArgument),
        (request(Some(0), default_branch, None), tonic::Code::InvalidArgument),
        (request(Some(999_999), default_branch, None), tonic::Code::NotFound),
    ] {
        assert_eq!(trend(request).await.unwrap_err().code(), code);
    }
}

#[tokio::test]
async fn control_grpc_returns_project_performance_and_insights() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec![],
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: Some("homelab-2".to_owned()),
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "homelab-2".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 16,
                memory_mib: 32_768,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: true,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            labels: vec![],
            max_concurrency: 4,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: 9001,
                installation_id: 8001,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: vec![],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let triggered = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "nix-flake-check".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: vec![],
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec![],
                    spec_json: "{}".to_owned(),
                    max_attempts: None,
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(triggered.jobs.len(), 1);

    let leased = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let job_id = leased.job.unwrap().id;
    let lease_id = leased.lease_id;
    let renewed = worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(!renewed.cancel_requested);
    let completed = worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: None,
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(completed.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));

    let perf = control
        .get_project_performance(bearer_request(
            crate::proto::GetProjectPerformanceRequest {
                project_id: project.id,
                window_days: Some(7),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(perf.project.unwrap().slug, "garimpo");
    assert_eq!(perf.summary.unwrap().total_runs, 1);
    assert_eq!(perf.check_duration_series.len(), 1);
    assert_eq!(perf.check_duration_series[0].check_name, "nix-flake-check");
    assert_eq!(perf.worker_utilisation.len(), 1);
    assert_eq!(perf.worker_utilisation[0].worker_name, "homelab-2");

    let listed = control
        .list_insights(bearer_request(
            crate::proto::ListInsightsRequest {
                focus_id: None,
                project_id: Some(project.id),
                limit: Some(50),
                signal_kind: None,
                include_dismissed: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.insights.len(), 0);

    let created = control
        .create_insight(bearer_request(
            crate::proto::CreateInsightRequest {
                project_slug: "garimpo".to_owned(),
                metric: Some(crate::proto::InsightMetricInput {
                    metric: Some(crate::proto::insight_metric_input::Metric::JobDurationP95(())),
                }),
                scope: Some(crate::proto::InsightScope {
                    scope: Some(crate::proto::insight_scope::Scope::CheckName(
                        "nix-flake-check".to_owned(),
                    )),
                }),
                title: "Reduce nix-flake-check duration".to_owned(),
                action: "Split flake checks into parallel jobs".to_owned(),
                github_issue_number: Some(142),
                baseline_days: Some(30),
                threshold_ratio: Some(0.15),
                reflect_window_days: Some(7),
                reflect_min_runs: Some(25),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .insight
        .unwrap();
    assert_eq!(created.project_id, project.id);
    assert_eq!(created.metric, i32::from(crate::proto::InsightMetric::JobDurationP95));
    assert_eq!(created.title, "Reduce nix-flake-check duration");
    assert_eq!(created.baseline_sample_count, 1);
    assert_eq!(created.reflect_window_days, 7);
    assert_eq!(created.reflect_min_runs, 25);

    let listed_after = control
        .list_insights(bearer_request(
            crate::proto::ListInsightsRequest {
                focus_id: None,
                project_id: Some(project.id),
                limit: Some(50),
                signal_kind: None,
                include_dismissed: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed_after.insights.len(), 1);
    assert_eq!(listed_after.insights[0].id, created.id);

    let incompatible = control
        .create_insight(bearer_request(
            crate::proto::CreateInsightRequest {
                project_slug: "garimpo".to_owned(),
                metric: Some(crate::proto::InsightMetricInput {
                    metric: Some(crate::proto::insight_metric_input::Metric::WorkerUtilisation(())),
                }),
                scope: Some(crate::proto::InsightScope {
                    scope: Some(crate::proto::insight_scope::Scope::CheckName(
                        "nix-flake-check".to_owned(),
                    )),
                }),
                title: "Invalid metric scope pair".to_owned(),
                action: "Should fail validation".to_owned(),
                github_issue_number: None,
                baseline_days: None,
                threshold_ratio: None,
                reflect_window_days: None,
                reflect_min_runs: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(incompatible.code(), tonic::Code::InvalidArgument);

    let unknown_project = control
        .create_insight(bearer_request(
            crate::proto::CreateInsightRequest {
                project_slug: "nonexistent".to_owned(),
                metric: Some(crate::proto::InsightMetricInput {
                    metric: Some(crate::proto::insight_metric_input::Metric::RunDurationP95(())),
                }),
                scope: Some(crate::proto::InsightScope {
                    scope: Some(crate::proto::insight_scope::Scope::Project(())),
                }),
                title: "Missing project".to_owned(),
                action: "Should return not found".to_owned(),
                github_issue_number: None,
                baseline_days: None,
                threshold_ratio: None,
                reflect_window_days: None,
                reflect_min_runs: None,
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(unknown_project.code(), tonic::Code::NotFound);

    let missing = control
        .get_project_performance(bearer_request(
            crate::proto::GetProjectPerformanceRequest {
                project_id: 999_999,
                window_days: Some(7),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(missing.code(), tonic::Code::NotFound);

    let bad_window = control
        .get_project_performance(bearer_request(
            crate::proto::GetProjectPerformanceRequest {
                project_id: project.id,
                window_days: Some(365),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_window.code(), tonic::Code::InvalidArgument);

    let swept = control
        .sweep_insights(bearer_request(
            crate::proto::SweepInsightsRequest {
                project_id: Some(project.id),
                window_days: Some(30),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(swept.projects_scanned, 1);

    let handoff_unconfigured = control
        .handoff_insight(bearer_request(
            crate::proto::HandoffInsightRequest { insight_id: created.id, option_index: None },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(handoff_unconfigured.code(), tonic::Code::FailedPrecondition);

    let dismissed = control
        .dismiss_insight(bearer_request(
            crate::proto::DismissInsightRequest { insight_id: created.id },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .insight
        .unwrap();
    assert!(matches!(dismissed.lifecycle, Some(crate::proto::insight::Lifecycle::Dismissed(_))));

    let listed_default = control
        .list_insights(bearer_request(
            crate::proto::ListInsightsRequest {
                focus_id: None,
                project_id: Some(project.id),
                limit: Some(50),
                signal_kind: None,
                include_dismissed: Some(false),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(listed_default.insights.iter().all(|item| item.id != created.id));

    let listed_with_dismissed = control
        .list_insights(bearer_request(
            crate::proto::ListInsightsRequest {
                focus_id: Some(created.id),
                project_id: Some(project.id),
                limit: Some(50),
                signal_kind: Some(i32::from(crate::proto::InsightSignalKind::Ci)),
                include_dismissed: Some(true),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(listed_with_dismissed.insights.iter().any(|item| item.id == created.id));

    let bad_signal = control
        .list_insights(bearer_request(
            crate::proto::ListInsightsRequest {
                focus_id: None,
                project_id: Some(project.id),
                limit: Some(50),
                signal_kind: Some(i32::from(crate::proto::InsightSignalKind::Unspecified)),
                include_dismissed: Some(false),
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(bad_signal.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn lease_job_does_not_reap_expired_leases_and_reap_stale_recovers() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: None,
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "homelab-isolated".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 1_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "isolated".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "isolated".to_owned(),
                github_repo_id: 7007,
                installation_id: 8008,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    let triggered = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "c".repeat(40),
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
                    max_attempts: Some(2),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let run_id = triggered.run.unwrap().id;

    let first = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 1, nanos: 0 }),
                lane: None,
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    assert_eq!(first.job.unwrap().attempt, 1);

    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;

    let idle_response = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 30, nanos: 0 }),
                lane: None,
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(idle_response.assignment.is_none());

    let before_reap = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(before_reap.jobs[0].state, i32::from(crate::proto::JobState::Leased));

    let (database, _close) = database_runtime::Database::build_with_budgeting(
        served.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );
    let pool = database.pool();
    let reaped = features::ci_runs::reap_stale(&pool).await.unwrap();
    assert_eq!(reaped.expired_leases, 1);

    let after_reap = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(after_reap.jobs[0].state, i32::from(crate::proto::JobState::Queued));

    let second = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 30, nanos: 0 }),
                lane: None,
            },
            &paired.bearer_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    assert_eq!(second.job.unwrap().attempt, 2);
}

#[tokio::test]
async fn upsert_project_persists_mode_and_default_branch_and_defaults_when_omitted() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;

    let defaulted = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "legacy-client".to_owned(),
                github_owner: "acme".to_owned(),
                github_repo: "legacy-client".to_owned(),
                github_repo_id: 50_001,
                installation_id: 60_001,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    assert_eq!(defaulted.mode, i32::from(crate::proto::ProjectMode::Gate));
    assert_eq!(defaulted.default_branch, "main");

    let request = crate::proto::UpsertProjectRequest {
        slug: "docs-flake".to_owned(),
        github_owner: "acme".to_owned(),
        github_repo: "docs-flake".to_owned(),
        github_repo_id: 50_002,
        installation_id: 60_001,
        visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
        trust_policy: Some(crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(())),
        enabled: true,
        ..Default::default()
    };
    let shadow = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                create_only: true,
                mode: Some(i32::from(crate::proto::ProjectMode::Shadow)),
                default_branch: Some("trunk".to_owned()),
                ..request.clone()
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    assert_eq!(shadow.mode, i32::from(crate::proto::ProjectMode::Shadow));
    assert_eq!(shadow.default_branch, "trunk");

    let collision = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                create_only: true,
                github_owner: "other".to_owned(),
                github_repo_id: 50_003,
                ..request.clone()
            },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(collision.code(), tonic::Code::AlreadyExists);

    let legacy = control
        .upsert_project(bearer_request(request.clone(), &admin_token))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    assert_eq!(legacy.id, shadow.id);
    assert_eq!(legacy.mode, shadow.mode);
    assert_eq!(legacy.default_branch, shadow.default_branch);

    let listed = control
        .list_projects(bearer_request(
            crate::proto::ListProjectsRequest { limit: Some(10) },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .projects;
    let listed_shadow = listed.iter().find(|project| project.slug == "docs-flake").unwrap();
    assert_eq!(listed_shadow.mode, i32::from(crate::proto::ProjectMode::Shadow));
    assert_eq!(listed_shadow.default_branch, "trunk");

    let promoted = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                mode: Some(i32::from(crate::proto::ProjectMode::Gate)),
                ..request.clone()
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    assert_eq!(promoted.mode, i32::from(crate::proto::ProjectMode::Gate));
    assert_eq!(promoted.default_branch, "trunk");

    let renamed = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                default_branch: Some("release/v2".to_owned()),
                ..request.clone()
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    assert_eq!(renamed.mode, promoted.mode);
    assert_eq!(renamed.default_branch, "release/v2");

    for branch in ["   ", "a..b", "a//b", ".hidden", "a/b.lock", "bad name", "-a", "a."] {
        let error = control
            .upsert_project(bearer_request(
                crate::proto::UpsertProjectRequest {
                    default_branch: Some(branch.to_owned()),
                    ..request.clone()
                },
                &admin_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code(), tonic::Code::InvalidArgument, "{branch}");
        assert!(error.message().contains("default_branch"));
    }
    let unknown = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest { mode: Some(999), ..request },
            &admin_token,
        ))
        .await
        .unwrap_err();
    assert_eq!(unknown.code(), tonic::Code::InvalidArgument);
    assert!(unknown.message().contains("mode"));
}

#[tokio::test]
async fn control_list_runs_pages_with_before_id_and_rejects_non_positive_cursor() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;

    for invalid_before_id in [0, -1] {
        let rejected = control
            .list_runs(bearer_request(
                crate::proto::ListRunsRequest {
                    project_id: None,
                    limit: Some(10),
                    before_id: Some(invalid_before_id),
                    ..Default::default()
                },
                &admin_token,
            ))
            .await
            .unwrap_err();
        assert_eq!(rejected.code(), tonic::Code::InvalidArgument);
        assert!(rejected.message().contains("before_id"), "{}", rejected.message());
    }

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "paging".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "paging".to_owned(),
                github_repo_id: 7009,
                installation_id: 8009,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let mut created_ids = Vec::new();
    for ch in ["a", "b", "c"] {
        let triggered = control
            .trigger_run(bearer_request(
                crate::proto::TriggerRunRequest {
                    project_id: project.id,
                    trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                        crate::proto::ManualTriggerInput {
                            base_sha: None,
                            inputs: std::collections::HashMap::new(),
                        },
                    )),
                    ref_name: "refs/heads/main".to_owned(),
                    head_sha: ch.repeat(40),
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
                },
                &admin_token,
            ))
            .await
            .unwrap()
            .into_inner();
        created_ids.push(triggered.run.unwrap().id);
    }

    let first = control
        .list_runs(bearer_request(
            crate::proto::ListRunsRequest {
                project_id: Some(project.id),
                limit: Some(2),
                before_id: None,
                ..Default::default()
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let first_ids: Vec<i64> = first.runs.iter().map(|run| run.id).collect();
    assert_eq!(first_ids, vec![created_ids[2], created_ids[1]]);
    assert_eq!(first.next_before_id, Some(created_ids[1]));

    let second = control
        .list_runs(bearer_request(
            crate::proto::ListRunsRequest {
                project_id: Some(project.id),
                limit: Some(2),
                before_id: first.next_before_id,
                ..Default::default()
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let second_ids: Vec<i64> = second.runs.iter().map(|run| run.id).collect();
    assert_eq!(second_ids, vec![created_ids[0]]);
    assert_eq!(second.next_before_id, None);

    let matching = crate::proto::ListRunsRequest {
        project_id: Some(project.id),
        state: Some(crate::proto::RunState::Pending.into()),
        ref_name: Some("main".to_owned()),
        trigger_event: Some(crate::proto::RunTriggerEvent::Manual.into()),
        actor: Some("lorenzolfm".to_owned()),
        head_sha: Some("AAAA".to_owned()),
        limit: Some(1),
        before_id: None,
    };
    let filtered = control
        .list_runs(bearer_request(matching.clone(), &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(filtered.runs.len(), 1);
    assert_eq!(filtered.runs[0].id, created_ids[0]);
    assert_eq!(filtered.next_before_id, None);

    for request in [
        crate::proto::ListRunsRequest {
            state: Some(crate::proto::RunState::Failed.into()),
            ..matching.clone()
        },
        crate::proto::ListRunsRequest {
            ref_name: Some("refs/tags/main".to_owned()),
            ..matching.clone()
        },
        crate::proto::ListRunsRequest {
            trigger_event: Some(crate::proto::RunTriggerEvent::Push.into()),
            ..matching.clone()
        },
        crate::proto::ListRunsRequest { actor: Some("other".to_owned()), ..matching.clone() },
        crate::proto::ListRunsRequest { head_sha: Some("dddd".to_owned()), ..matching },
    ] {
        let empty =
            control.list_runs(bearer_request(request, &admin_token)).await.unwrap().into_inner();
        assert_eq!(empty.runs, []);
        assert_eq!(empty.next_before_id, None);
    }
}

#[tokio::test]
async fn control_project_secrets_list_rotate_and_delete_roundtrip() {
    let served = crate::testing::Served::start().await.unwrap();
    let admin_channel = tonic::transport::Endpoint::from_shared(served.admin_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let (revoked, _) = super::schedules_tests::create_admin_session(&served).await;
    let token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let mut anonymous = ControlClient::new(admin_channel.clone());
    let list = crate::proto::ListProjectSecretsRequest { project_id: 1 };
    let denied = anonymous.list_project_secrets(list).await.unwrap_err();
    assert_eq!(denied.code(), tonic::Code::Unauthenticated);
    let denied = anonymous.list_project_secrets(bearer_request(list, &revoked)).await.unwrap_err();
    assert_eq!(denied.code(), tonic::Code::Unauthenticated);
    let denied = anonymous
        .delete_project_secret(crate::proto::DeleteProjectSecretRequest {
            project_id: 1,
            secret_id: 1,
        })
        .await
        .unwrap_err();
    assert_eq!(denied.code(), tonic::Code::Unauthenticated);
    let mut control =
        ControlClient::with_interceptor(admin_channel, move |mut request: tonic::Request<()>| {
            request
                .metadata_mut()
                .insert("authorization", format!("Bearer {token}").parse().unwrap());
            Ok(request)
        });

    let bad_list = control
        .list_project_secrets(crate::proto::ListProjectSecretsRequest { project_id: 0 })
        .await
        .unwrap_err();
    assert_eq!(bad_list.code(), tonic::Code::InvalidArgument);

    let negative_list = control
        .list_project_secrets(crate::proto::ListProjectSecretsRequest { project_id: -1 })
        .await
        .unwrap_err();
    assert_eq!(negative_list.code(), tonic::Code::InvalidArgument);

    let missing_list = control
        .list_project_secrets(crate::proto::ListProjectSecretsRequest { project_id: 999_999 })
        .await
        .unwrap_err();
    assert_eq!(missing_list.code(), tonic::Code::NotFound);

    let missing_delete = control
        .delete_project_secret(crate::proto::DeleteProjectSecretRequest {
            project_id: 999_999,
            secret_id: 1,
        })
        .await
        .unwrap_err();
    assert_eq!(missing_delete.code(), tonic::Code::NotFound);

    let bad_delete_project = control
        .delete_project_secret(crate::proto::DeleteProjectSecretRequest {
            project_id: 0,
            secret_id: 1,
        })
        .await
        .unwrap_err();
    assert_eq!(bad_delete_project.code(), tonic::Code::InvalidArgument);

    let bad_delete_secret = control
        .delete_project_secret(crate::proto::DeleteProjectSecretRequest {
            project_id: 1,
            secret_id: -5,
        })
        .await
        .unwrap_err();
    assert_eq!(bad_delete_secret.code(), tonic::Code::InvalidArgument);

    let project_a = control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "secrets-a".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "secrets-a".to_owned(),
            github_repo_id: 7101,
            installation_id: 8101,
            visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
            trust_policy: Some(crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(())),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            create_only: false,
            mode: None,
            default_branch: None,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let project_b = control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "secrets-b".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "secrets-b".to_owned(),
            github_repo_id: 7102,
            installation_id: 8102,
            visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
            trust_policy: Some(crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(())),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            create_only: false,
            mode: None,
            default_branch: None,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let initial = control
        .list_project_secrets(crate::proto::ListProjectSecretsRequest { project_id: project_a.id })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(initial.secrets, Vec::new());

    let save = |mode, value: &[u8]| crate::proto::SaveProjectSecretRequest {
        secret: Some(crate::proto::UpsertProjectSecretRequest {
            project_id: project_a.id,
            name: "DEPLOY_TOKEN".to_owned(),
            branch_pattern: "refs/heads/main".to_owned(),
            plaintext_value: value.to_vec(),
        }),
        mode,
    };
    let create = Some(crate::proto::save_project_secret_request::Mode::Create(()));
    let rotate = |id| Some(crate::proto::save_project_secret_request::Mode::RotateId(id));
    for mode in [None, rotate(0), rotate(-1)] {
        let bad_save = control.save_project_secret(save(mode, b"value")).await.unwrap_err();
        assert_eq!(bad_save.code(), tonic::Code::InvalidArgument);
    }

    let denied = anonymous.save_project_secret(save(create, b"denied")).await.unwrap_err();
    assert_eq!(denied.code(), tonic::Code::Unauthenticated);
    let created = control
        .save_project_secret(save(create, b"first-secret-value"))
        .await
        .unwrap()
        .into_inner()
        .secret
        .unwrap();
    assert_eq!(created.project_id, project_a.id);
    assert_eq!(created.name, "DEPLOY_TOKEN");
    assert_eq!(created.branch_pattern, "refs/heads/main");
    assert!(created.created_at.is_some());
    assert!(created.updated_at.is_some());

    let duplicate = control.save_project_secret(save(create, b"duplicate")).await.unwrap_err();
    assert_eq!(duplicate.code(), tonic::Code::AlreadyExists);
    let mut wrong_name = save(rotate(created.id), b"wrong-name");
    wrong_name.secret.as_mut().unwrap().name = "OTHER".to_owned();
    let mut wrong_branch = save(rotate(created.id), b"wrong-branch");
    wrong_branch.secret.as_mut().unwrap().branch_pattern = "refs/heads/other".to_owned();
    let mut wrong_project = save(rotate(created.id), b"wrong-project");
    wrong_project.secret.as_mut().unwrap().project_id = project_b.id;
    for stale in [wrong_name, wrong_branch, wrong_project] {
        let rejected = control.save_project_secret(stale).await.unwrap_err();
        assert_eq!(rejected.code(), tonic::Code::NotFound);
    }

    let rotated = control
        .save_project_secret(save(rotate(created.id), b"rotated-secret-value"))
        .await
        .unwrap()
        .into_inner()
        .secret
        .unwrap();
    assert_eq!(rotated.id, created.id);
    assert_eq!(rotated.created_at, created.created_at);
    let created_updated = created.updated_at.unwrap();
    let rotated_updated = rotated.updated_at.unwrap();
    assert!(
        (rotated_updated.seconds, rotated_updated.nanos)
            >= (created_updated.seconds, created_updated.nanos)
    );

    let listed = control
        .list_project_secrets(crate::proto::ListProjectSecretsRequest { project_id: project_a.id })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.secrets.len(), 1);
    assert_eq!(listed.secrets[0].id, created.id);
    assert_eq!(listed.secrets[0].name, "DEPLOY_TOKEN");
    assert_eq!(listed.secrets[0].branch_pattern, "refs/heads/main");

    let cross_project = control
        .delete_project_secret(crate::proto::DeleteProjectSecretRequest {
            project_id: project_b.id,
            secret_id: created.id,
        })
        .await
        .unwrap_err();
    assert_eq!(cross_project.code(), tonic::Code::NotFound);

    drop(
        control
            .delete_project_secret(crate::proto::DeleteProjectSecretRequest {
                project_id: project_a.id,
                secret_id: created.id,
            })
            .await
            .unwrap(),
    );

    let repeat_delete = control
        .delete_project_secret(crate::proto::DeleteProjectSecretRequest {
            project_id: project_a.id,
            secret_id: created.id,
        })
        .await
        .unwrap_err();
    assert_eq!(repeat_delete.code(), tonic::Code::NotFound);

    let stale = control.save_project_secret(save(rotate(created.id), b"stale")).await.unwrap_err();
    assert_eq!(stale.code(), tonic::Code::NotFound);

    let after_delete = control
        .list_project_secrets(crate::proto::ListProjectSecretsRequest { project_id: project_a.id })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(after_delete.secrets, Vec::new());

    let recreated = control
        .save_project_secret(save(create, b"replacement"))
        .await
        .unwrap()
        .into_inner()
        .secret
        .unwrap();
    assert_ne!(recreated.id, created.id);
    let stale = control.save_project_secret(save(rotate(created.id), b"stale")).await.unwrap_err();
    assert_eq!(stale.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn control_rerun_run_maps_outcomes_and_enqueues_github_check_run() {
    let served = crate::testing::Served::start().await.unwrap();
    let admin_channel = tonic::transport::Endpoint::from_shared(served.admin_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let mut control =
        ControlClient::with_interceptor(admin_channel, move |mut request: tonic::Request<()>| {
            request
                .metadata_mut()
                .insert("authorization", format!("Bearer {token}").parse().unwrap());
            Ok(request)
        });
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["nix".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "rerun-rpc-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 20_000,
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
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let project = control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "rerun-rpc".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "rerun-rpc".to_owned(),
            github_repo_id: 901_001,
            installation_id: 901_002,
            visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
            trust_policy: Some(crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(())),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            create_only: false,
            mode: None,
            default_branch: None,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let triggered = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Push(
                crate::proto::PushTriggerInput { base_sha: None },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "c".repeat(40),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![
                crate::proto::NewJobInput {
                    name: "eval".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::NixEval(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: Vec::new(),
                    spec_json: "{}".to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                },
                crate::proto::NewJobInput {
                    name: "build".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
                    }),
                    depends_on: vec!["eval".to_owned()],
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: Vec::new(),
                    spec_json: "{}".to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                },
            ],
        })
        .await
        .unwrap()
        .into_inner();
    let run_id = triggered.run.unwrap().id;

    let bad_id = control
        .rerun_run(crate::proto::RerunRunRequest {
            run_id: 0,
            mode: i32::from(crate::proto::RerunRunMode::All),
        })
        .await
        .unwrap_err();
    assert_eq!(bad_id.code(), tonic::Code::InvalidArgument);

    for mode in [i32::from(crate::proto::RerunRunMode::Unspecified), 999] {
        let bad_mode =
            control.rerun_run(crate::proto::RerunRunRequest { run_id, mode }).await.unwrap_err();
        assert_eq!(bad_mode.code(), tonic::Code::InvalidArgument);
    }

    let missing = control
        .rerun_run(crate::proto::RerunRunRequest {
            run_id: 999_999,
            mode: i32::from(crate::proto::RerunRunMode::All),
        })
        .await
        .unwrap_err();
    assert_eq!(missing.code(), tonic::Code::NotFound);

    let active = control
        .rerun_run(crate::proto::RerunRunRequest {
            run_id,
            mode: i32::from(crate::proto::RerunRunMode::All),
        })
        .await
        .unwrap_err();
    assert_eq!(active.code(), tonic::Code::FailedPrecondition);

    let leased = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let eval_job = leased.job.unwrap();
    let worker = paired.worker.unwrap();
    let mut root_client = worker_client.clone();
    let mut released = async || {
        let request = crate::proto::HeartbeatRequest {
            budget_limit: None,
            nix_daemon_memory: None,
            build: None,
            owner_budget: None,
            hardware: worker.hardware,
            capabilities: worker.capabilities,
            accepting_work: true,
            rooted_run_ids: vec![run_id],
            ..Default::default()
        };
        root_client
            .heartbeat(bearer_request(request, &bearer))
            .await
            .unwrap()
            .into_inner()
            .release_rooted_run_ids
    };
    assert_eq!(released().await, Vec::<i64>::new());
    drop(
        worker_client
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: eval_job.id,
                    lease_id: leased.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Failed(
                        crate::proto::JobFailedInput { exit_code: Some(1), summary_markdown: None },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap(),
    );

    assert_eq!(released().await, [run_id]);

    let (pg_client, pg_conn) =
        tokio_postgres::connect(served.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(pg_conn);
    let assert_reports = async || {
        let reports: Vec<features::github::ReportCheckRun> = pg_client
            .query("SELECT payload::text FROM outbox", &[])
            .await
            .unwrap()
            .into_iter()
            .map(|row| serde_json::from_str(row.get(0)).unwrap())
            .collect();
        assert_eq!(reports.len(), 3, "{reports:?}");
        for job in &triggered.jobs {
            let id = database::types::JobId::try_from(job.id).unwrap();
            assert!(reports.contains(&features::github::ReportCheckRun::queued(id)));
        }
        let id = database::types::RunId::try_from(run_id).unwrap();
        assert!(reports.contains(&features::github::ReportCheckRun::run_in_progress(id)));
    };
    pg_client.execute("DELETE FROM outbox", &[]).await.unwrap();

    let reopened = control
        .rerun_run(crate::proto::RerunRunRequest {
            run_id,
            mode: i32::from(crate::proto::RerunRunMode::FailedOnly),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(reopened.run.unwrap().state, i32::from(crate::proto::RunState::Waiting));
    assert_eq!(reopened.jobs.len(), 2);
    for job in &reopened.jobs {
        assert_eq!(job.state, i32::from(crate::proto::JobState::Queued));
    }

    assert_reports().await;

    for _ in 0..2 {
        let leased = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .unwrap();
        let job = leased.job.unwrap();
        drop(
            worker_client
                .renew_lease(bearer_request(
                    crate::proto::RenewLeaseRequest {
                        job_id: job.id,
                        lease_id: leased.lease_id,
                        lease_ttl: None,
                        mark_running: true,
                    },
                    &bearer,
                ))
                .await
                .unwrap(),
        );
        drop(
            worker_client
                .complete_job(bearer_request(
                    crate::proto::CompleteJobRequest {
                        job_id: job.id,
                        lease_id: leased.lease_id,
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
    }

    let no_failed = control
        .rerun_run(crate::proto::RerunRunRequest {
            run_id,
            mode: i32::from(crate::proto::RerunRunMode::FailedOnly),
        })
        .await
        .unwrap_err();
    assert_eq!(no_failed.code(), tonic::Code::FailedPrecondition);

    pg_client.execute("DELETE FROM outbox", &[]).await.unwrap();

    let reopened_all = control
        .rerun_run(crate::proto::RerunRunRequest {
            run_id,
            mode: i32::from(crate::proto::RerunRunMode::All),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(reopened_all.run.unwrap().state, i32::from(crate::proto::RunState::Waiting));
    for job in &reopened_all.jobs {
        assert_eq!(job.state, i32::from(crate::proto::JobState::Queued));
    }

    assert_reports().await;

    control
        .cancel_run(crate::proto::CancelRunRequest {
            run_id,
            reason: Some(crate::proto::cancel_run_request::Reason::UserRequested(())),
        })
        .await
        .unwrap();
    pg_client.execute("DELETE FROM outbox", &[]).await.unwrap();
    let rerun = control
        .rerun_job(crate::proto::RerunJobRequest { job_id: eval_job.id, include_downstream: None })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(rerun.job.unwrap().id, eval_job.id);
    assert_eq!(rerun.requeued_dependents.len(), 1);
    assert_reports().await;

    control
        .cancel_run(crate::proto::CancelRunRequest {
            run_id,
            reason: Some(crate::proto::cancel_run_request::Reason::UserRequested(())),
        })
        .await
        .unwrap();
    let rerun_only = control
        .rerun_job(crate::proto::RerunJobRequest {
            job_id: eval_job.id,
            include_downstream: Some(false),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(rerun_only.job.unwrap().id, eval_job.id);
    assert_eq!(rerun_only.requeued_dependents.len(), 0);
}

#[tokio::test]
async fn heartbeat_blocked_ci_slots_gates_server_leases_clamps_on_update_and_clears_on_release() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel =
        tonic::transport::Endpoint::from_shared(served.grpc_url).unwrap().connect().await.unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let pairing = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec!["homelab".to_owned()],
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "homelab-2".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 8,
                memory_mib: 32_768,
                disk_free_mib: 100_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: false,
                docker: false,
                fuzz: true,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 4,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let worker_id = paired.worker.as_ref().unwrap().id;
    let bearer = paired.bearer_token;

    let make_hb = |blocked_ci_slots: u32, blocked_ci_slots_by: Option<&str>| {
        bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 8,
                    memory_mib: 32_768,
                    disk_free_mib: 100_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: true,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 1,
                blocked_ci_slots,
                blocked_ci_slots_by: blocked_ci_slots_by.map(str::to_owned),
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: None,
                supports_budget_leasing: false,
            },
            &bearer,
        )
    };

    let bad_zero =
        worker_client.heartbeat(make_hb(0, Some("mutation:garimpo-mutants"))).await.unwrap_err();
    assert_eq!(bad_zero.code(), tonic::Code::InvalidArgument);

    let bad_missing_by = worker_client.heartbeat(make_hb(2, None)).await.unwrap_err();
    assert_eq!(bad_missing_by.code(), tonic::Code::InvalidArgument);

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: 42_356,
                installation_id: 7,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: vec!["homelab".to_owned()],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                mode: None,
                default_branch: None,
                create_only: false,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let batch_run = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "b".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "mutation:garimpo-mutants".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Mutation(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["homelab".to_owned()],
                    spec_json: r#"{"target":"garimpo-mutants","memory_mib":4096}"#.to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(batch_run.jobs.len(), 1);

    let batch_lease = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    assert_eq!(batch_lease.job.as_ref().unwrap().name, "mutation:garimpo-mutants");

    let recorded = worker_client
        .heartbeat(make_hb(3, Some("mutation:garimpo-mutants")))
        .await
        .unwrap()
        .into_inner()
        .worker
        .unwrap();
    assert_eq!(recorded.blocked_ci_slots, 3);
    assert_eq!(recorded.blocked_ci_slots_by.as_deref(), Some("mutation:garimpo-mutants"));

    let ci_jobs: Vec<crate::proto::NewJobInput> = (0..4)
        .map(|index| crate::proto::NewJobInput {
            name: format!("step-{index}"),
            kind: Some(crate::proto::JobKindInput {
                kind: Some(crate::proto::job_kind_input::Kind::Step(())),
            }),
            depends_on: Vec::new(),
            required_arch: Some(crate::proto::WorkerArchInput {
                arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
            }),
            required_labels: vec!["homelab".to_owned()],
            spec_json: r#"{"run":"true"}"#.to_owned(),
            max_attempts: Some(1),
            reuse_key: None,
        })
        .collect();
    control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "c".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: ci_jobs,
            },
            &admin_token,
        ))
        .await
        .unwrap();

    let first_ci = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment;
    assert!(first_ci.is_some(), "at least 1 CI slot must stay available");
    let second_ci = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment;
    assert!(second_ci.is_none(), "blocked CI slots must prevent leasing a 2nd CI job");

    let shrunk = control
        .update_worker(bearer_request(
            crate::proto::UpdateWorkerRequest {
                worker_id,
                paused: None,
                max_concurrency: Some(2),
                labels: None,
                drain: None,
                budget_leasing: None,
                budget: None,
                clear_budget: false,
                code_rule: None,
                fallback: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .worker
        .unwrap();
    assert_eq!(shrunk.blocked_ci_slots, 1);
    assert_eq!(shrunk.blocked_ci_slots_by.as_deref(), Some("mutation:garimpo-mutants"));

    let restored = control
        .update_worker(bearer_request(
            crate::proto::UpdateWorkerRequest {
                worker_id,
                paused: None,
                max_concurrency: Some(4),
                labels: None,
                drain: None,
                budget_leasing: None,
                budget: None,
                clear_budget: false,
                code_rule: None,
                fallback: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .worker
        .unwrap();
    assert_eq!(restored.max_concurrency, 4);

    worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: batch_lease.job.as_ref().unwrap().id,
                lease_id: batch_lease.lease_id,
                refund_attempt: false,
                require_build_slot: false,
                gate_release: None,
                disk_free_mib: None,
            },
            &bearer,
        ))
        .await
        .unwrap();

    let listed = control
        .list_workers(bearer_request(
            crate::proto::ListWorkersRequest { limit: Some(10) },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .workers;
    let listed_worker = listed.iter().find(|w| w.id == worker_id).unwrap();
    assert_eq!(listed_worker.blocked_ci_slots, 0);
    assert_eq!(listed_worker.blocked_ci_slots_by, None);

    for _ in 0..3 {
        let next_ci = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment;
        assert!(next_ci.is_some(), "all 4 CI slots must be leasable after batch lease release");
    }

    control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "d".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "mutation:retried".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Mutation(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["homelab".to_owned()],
                    spec_json: r#"{"target":"retried","memory_mib":4096}"#.to_owned(),
                    max_attempts: Some(2),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap();

    for (name, expected_state) in [
        ("mutation:garimpo-mutants", crate::proto::JobState::WorkerLost),
        ("mutation:retried", crate::proto::JobState::Queued),
    ] {
        let leased = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .unwrap();
        let leased_job = leased.job.unwrap();
        assert_eq!(leased_job.name, name);
        let held = worker_client
            .heartbeat(make_hb(3, Some(name)))
            .await
            .unwrap()
            .into_inner()
            .worker
            .unwrap();
        assert_eq!(held.blocked_ci_slots, 3);
        let completed = worker_client
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: leased_job.id,
                    lease_id: leased.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::InfraFailed(
                        crate::proto::JobInfraFailedInput {
                            summary_markdown: Some("Network failure: a fetch".to_owned()),
                            network_failure: true,
                            out_of_memory: false,
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner();
        let completed = completed.job.unwrap();
        assert_eq!(completed.state, i32::from(expected_state));
        assert_eq!(
            completed.network_failure,
            expected_state == crate::proto::JobState::WorkerLost,
            "a job that runs again has not failed on the network"
        );
        let listed = control
            .list_workers(bearer_request(
                crate::proto::ListWorkersRequest { limit: Some(10) },
                &admin_token,
            ))
            .await
            .unwrap()
            .into_inner()
            .workers;
        let listed_worker = listed.iter().find(|w| w.id == worker_id).unwrap();
        assert_eq!(listed_worker.blocked_ci_slots, 0, "{name} must clear its held CI slots");
        assert_eq!(listed_worker.blocked_ci_slots_by, None);
    }
}

#[tokio::test]
async fn a_worker_reports_the_memory_of_its_nix_daemon_and_each_job_that_ran_out_of_it() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel =
        tonic::transport::Endpoint::from_shared(served.grpc_url).unwrap().connect().await.unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let pairing = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: None,
                machine_name: Some("homelab-2".to_owned()),
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let hardware =
        crate::proto::WorkerHardware { cpu_cores: 8, memory_mib: 32_768, disk_free_mib: 100_000 };
    let capabilities = crate::proto::WorkerCapabilities {
        nix: true,
        nix_eval_jobs: true,
        podman: false,
        docker: false,
        fuzz: false,
        batch_lane: None,
    };
    let bearer = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "homelab-2".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(hardware),
            capabilities: Some(capabilities),
            labels: Vec::new(),
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner()
        .bearer_token;

    let beat = |nix_daemon_memory: Option<crate::proto::NixDaemonMemoryReport>| {
        bearer_request(
            crate::proto::HeartbeatRequest {
                hardware: Some(hardware),
                capabilities: Some(capabilities),
                accepting_work: true,
                nix_daemon_memory,
                ..Default::default()
            },
            &bearer,
        )
    };
    let report = |limit| Some(crate::proto::NixDaemonMemoryReport { limit: Some(limit) });
    let limit = |mib| report(crate::proto::nix_daemon_memory_report::Limit::LimitMib(mib));
    let unreadable = report(crate::proto::nix_daemon_memory_report::Limit::Unreadable(()));
    let ten_gib = Some(crate::proto::NixDaemonMemory { limit_mib: 10_240, room_mib: 9_216 });
    for (report, expected) in [
        (None, None),
        (unreadable, None),
        (limit(10_240), ten_gib),
        (unreadable, ten_gib),
        (limit(2_048), Some(crate::proto::NixDaemonMemory { limit_mib: 2_048, room_mib: 1_536 })),
        (None, None),
        (limit(10_240), ten_gib),
    ] {
        let beaten = worker_client.heartbeat(beat(report)).await.unwrap().into_inner();
        assert_eq!(beaten.worker.unwrap().nix_daemon_memory, expected, "after {report:?}");
    }
    let refused_reports = [0, 511, 16_777_217, u32::MAX]
        .map(limit)
        .into_iter()
        .chain([Some(crate::proto::NixDaemonMemoryReport { limit: None })]);
    for report in refused_reports {
        let refused = worker_client.heartbeat(beat(report)).await.unwrap_err();
        assert_eq!(refused.code(), tonic::Code::InvalidArgument, "{report:?}");
    }
    let listed = control
        .list_workers(bearer_request(
            crate::proto::ListWorkersRequest { limit: Some(10) },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .workers;
    assert_eq!(listed[0].nix_daemon_memory, ten_gib);

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: 42_723,
                installation_id: 7,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                mode: None,
                default_branch: None,
                create_only: false,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "a".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "test".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: Vec::new(),
                    spec_json: r#"{"run":"true"}"#.to_owned(),
                    max_attempts: Some(2),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap();
    for out_of_memory in [true, false] {
        let leased = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .unwrap();
        let job_id = leased.job.unwrap().id;
        let completion = |network_failure| {
            bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id,
                    lease_id: leased.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::InfraFailed(
                        crate::proto::JobInfraFailedInput {
                            summary_markdown: Some("Infrastructure failure".to_owned()),
                            network_failure,
                            out_of_memory,
                        },
                    )),
                    stats: None,
                    summary_json: None,
                },
                &bearer,
            )
        };
        if out_of_memory {
            let refused = worker_client.complete_job(completion(true)).await.unwrap_err();
            assert_eq!(refused.code(), tonic::Code::InvalidArgument, "one failure, two causes");
        }
        let ended = worker_client.complete_job(completion(false)).await.unwrap().into_inner();
        assert_eq!(
            ended.job.unwrap().state,
            i32::from(crate::proto::JobState::Queued),
            "an infrastructure failure runs again"
        );
    }

    meters.force_flush().unwrap();
    let snapshot = exporter.get_finished_metrics().unwrap().pop().unwrap();
    let metric = snapshot
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .find(|metric| metric.name() == features::metrics::JOBS_OUT_OF_MEMORY)
        .unwrap();
    let opentelemetry_sdk::metrics::data::AggregatedMetrics::U64(
        opentelemetry_sdk::metrics::data::MetricData::Sum(sum),
    ) = metric.data()
    else {
        panic!("{} must be a u64 counter", metric.name());
    };
    let counts: Vec<_> = sum
        .data_points()
        .map(|point| {
            let labels: std::collections::BTreeMap<_, _> = point
                .attributes()
                .map(|label| (label.key.as_str().to_owned(), label.value.to_string()))
                .collect();
            (labels, point.value())
        })
        .collect();
    let labels = [("check.name", "test"), ("worker.name", "homelab-2")];
    let labels = labels.map(|(key, value)| (key.to_owned(), value.to_owned())).into();
    assert_eq!(counts, [(labels, 1)], "only the attempt that ran out of memory counts");
}

const _: () = assert!(
    database::queries::ci_runs::NIX_ROOTED_RUNS_MAX == garimpo_worker::nix::roots::ROOTED_RUNS_MAX
);
const _: () = assert!(
    database::queries::ci_runs::NIX_ROOTED_RUNS_NORMAL_MAX
        == garimpo_worker::nix::roots::ROOTED_RUNS_NORMAL_MAX
);
const _: () = assert!(
    database::queries::ci_runs::NIX_ROOTED_RUNS_LOW_MAX
        == garimpo_worker::nix::roots::ROOTED_RUNS_LOW_MAX
);
const _: () = assert!(
    database::queries::ci_runs::NIX_EVAL_CONCURRENCY_MAX == 1
        && garimpo_worker::agent::NIX_EVAL_LANES == 1
);
const _: () = assert!(
    database::queries::ci_runs::NIX_CACHED_BUILD_CONCURRENCY_MAX == 2
        && garimpo_worker::agent::NIX_CACHED_BUILD_LANES == 2
);

#[tokio::test]
async fn grpc_release_lease_refund_attempt_requeues_nix_eval_and_rejects_steps() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec!["homelab-2".to_owned()],
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "homelab-2".to_owned(),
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
            max_concurrency: 2,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "root-requeue".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "root-requeue".to_owned(),
                github_repo_id: 9001,
                installation_id: 9002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: vec!["homelab-2".to_owned()],
                config_override_toml: None,
                enabled: true,
                create_only: false,
                mode: None,
                cache_name: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let created = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "c".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![
                    crate::proto::NewJobInput {
                        name: "nix-eval".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::NixEval(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["homelab-2".to_owned()],
                        spec_json: "{}".to_owned(),
                        max_attempts: Some(1),
                        reuse_key: None,
                    },
                    crate::proto::NewJobInput {
                        name: "step".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["homelab-2".to_owned()],
                        spec_json: "{}".to_owned(),
                        max_attempts: Some(1),
                        reuse_key: None,
                    },
                ],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let run_id = created.run.unwrap().id;

    let first_lease = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let eval_job = first_lease.job.unwrap();
    assert_eq!(eval_job.name, "nix-eval");
    assert_eq!(eval_job.attempt, 1);

    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: eval_job.id,
                lease_id: first_lease.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();

    let released = worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: eval_job.id,
                lease_id: first_lease.lease_id,
                refund_attempt: true,
                require_build_slot: false,
                gate_release: None,
                disk_free_mib: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    let released_job = released.job.unwrap();
    assert_eq!(released_job.state, i32::from(crate::proto::JobState::Queued));
    assert_eq!(released_job.attempt, 0);
    assert_eq!(released_job.max_attempts, 1);
    assert_eq!(released.run.unwrap().state, i32::from(crate::proto::RunState::Waiting));

    let step_lease = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let eval_or_step = step_lease.job.unwrap();
    let step_assignment = if eval_or_step.name == "step" {
        (eval_or_step, step_lease.lease_id)
    } else {
        let next = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .unwrap();
        (next.job.unwrap(), next.lease_id)
    };
    assert_eq!(step_assignment.0.name, "step");

    let rejected = worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: step_assignment.0.id,
                lease_id: step_assignment.1,
                refund_attempt: true,
                require_build_slot: false,
                gate_release: None,
                disk_free_mib: None,
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(rejected.code(), tonic::Code::InvalidArgument);

    let fetched = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(fetched.run.unwrap().state, i32::from(crate::proto::RunState::Running));
}

#[tokio::test]
async fn dedicated_lanes_grpc_heartbeat_lease_and_cached_demotion() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec!["homelab-2".to_owned()],
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "homelab-2".to_owned(),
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
            labels: vec!["nix".to_owned()],
            max_concurrency: 4,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "dedicated-lanes".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "dedicated-lanes".to_owned(),
                github_repo_id: 9524,
                installation_id: 9525,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: vec!["homelab-2".to_owned()],
                config_override_toml: None,
                enabled: true,
                create_only: false,
                mode: None,
                cache_name: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    let project_id = project.id;

    let beat = worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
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
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: None,
                supports_budget_leasing: false,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(beat.dedicated_lanes, "server must advertise dedicated_lanes in HeartbeatResponse");

    let build_job_input = |name: &str, cache_status: &str| crate::proto::NewJobInput {
        name: name.to_owned(),
        kind: Some(crate::proto::JobKindInput {
            kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
        }),
        depends_on: Vec::new(),
        required_arch: Some(crate::proto::WorkerArchInput {
            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
        }),
        required_labels: vec!["homelab-2".to_owned()],
        spec_json: serde_json::json!({
            "flake_ref": ".",
            "flake_attr": format!("checks.x86_64-linux.{name}"),
            "drv_path": format!("/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-{name}.drv"),
            "derivation_name": name,
            "system": "x86_64-linux",
            "outputs": { "out": format!("/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-{name}") },
            "cache_status": cache_status,
            "rebuild": false,
            "required_system_features": []
        })
        .to_string(),
        max_attempts: Some(1),
        reuse_key: None,
    };

    control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Push(
                    crate::proto::PushTriggerInput { base_sha: None },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "1".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![
                    build_job_input("slow-1", "not_built"),
                    build_job_input("slow-2", "not_built"),
                    build_job_input("slow-3", "not_built"),
                    build_job_input("slow-4", "not_built"),
                ],
            },
            &admin_token,
        ))
        .await
        .unwrap();

    for _ in 0..4 {
        let leased = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest {
                    lease_ttl: None,
                    lane: Some(crate::proto::LeaseLaneInput {
                        lane: Some(crate::proto::lease_lane_input::Lane::Build(())),
                    }),
                },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment;
        assert!(leased.is_some());
    }

    let cached_run = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Push(
                    crate::proto::PushTriggerInput { base_sha: None },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "2".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "nix-eval".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::NixEval(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["homelab-2".to_owned()],
                    spec_json: "{}".to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let cached_run_id = cached_run.run.unwrap().id;

    let eval_lease = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: None,
                lane: Some(crate::proto::LeaseLaneInput {
                    lane: Some(crate::proto::lease_lane_input::Lane::NixEval(())),
                }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("nix_eval lane must lease while all 4 build slots are busy");
    let eval_job = eval_lease.job.unwrap();

    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: eval_job.id,
                lease_id: eval_lease.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();

    worker_client
        .report_eval_jobs(bearer_request(
            crate::proto::ReportEvalJobsRequest {
                eval_job_id: eval_job.id,
                lease_id: eval_lease.lease_id,
                jobs: vec![
                    build_job_input("hit-local", "local"),
                    build_job_input("demote-me", "cached"),
                ],
                head_tree: None,
            },
            &bearer,
        ))
        .await
        .unwrap();

    worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: eval_job.id,
                lease_id: eval_lease.lease_id,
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

    let first_cached = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: None,
                lane: Some(crate::proto::LeaseLaneInput {
                    lane: Some(crate::proto::lease_lane_input::Lane::CachedBuild(())),
                }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("cached_build lane must lease hit-local");
    let second_cached = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: None,
                lane: Some(crate::proto::LeaseLaneInput {
                    lane: Some(crate::proto::lease_lane_input::Lane::CachedBuild(())),
                }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("cached_build lane must lease demote-me");

    let hit_job = first_cached.job.unwrap();
    let demote_job = second_cached.job.unwrap();
    assert_eq!(hit_job.name, "hit-local");
    assert_eq!(demote_job.name, "demote-me");

    let invalid = worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: demote_job.id,
                lease_id: second_cached.lease_id,
                refund_attempt: false,
                require_build_slot: true,
                gate_release: None,
                disk_free_mib: None,
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(invalid.code(), tonic::Code::InvalidArgument);

    let demoted = worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: demote_job.id,
                lease_id: second_cached.lease_id,
                refund_attempt: true,
                require_build_slot: true,
                gate_release: None,
                disk_free_mib: None,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(demoted.job.as_ref().unwrap().state, i32::from(crate::proto::JobState::Queued));
    assert_eq!(demoted.job.as_ref().unwrap().attempt, 0);

    let no_loop = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: None,
                lane: Some(crate::proto::LeaseLaneInput {
                    lane: Some(crate::proto::lease_lane_input::Lane::CachedBuild(())),
                }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment;
    assert!(no_loop.is_none(), "demoted job must not re-enter cached_build lane");

    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: hit_job.id,
                lease_id: first_cached.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();
    worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: hit_job.id,
                lease_id: first_cached.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput {
                        summary_markdown: Some(
                            "`nix build .#checks.x86_64-linux.hit-local` succeeded \
                             (cached locally in 0.0s): \
                             `/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-hit-local`."
                                .to_owned(),
                        ),
                    },
                )),
                stats: None,
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap();

    let fetched = control
        .get_run(bearer_request(
            crate::proto::GetRunRequest { run_id: cached_run_id },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let hit_state = fetched.jobs.iter().find(|job| job.name == "hit-local").unwrap().state;
    let demote_state = fetched.jobs.iter().find(|job| job.name == "demote-me").unwrap().state;
    assert_eq!(hit_state, i32::from(crate::proto::JobState::Succeeded));
    assert_eq!(demote_state, i32::from(crate::proto::JobState::Queued));
}

#[tokio::test]
async fn gated_worker_reports_reason_and_queued_jobs_surface_wait_reason() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let pairing = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec!["macbook".to_owned()],
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: Some("macbook".to_owned()),
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: pairing.token,
            name: "macbook".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::Aarch64Darwin(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 12,
                memory_mib: 32_768,
                disk_free_mib: 68_000,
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
    let bearer = paired.bearer_token;

    let invalid_hb = worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 12,
                    memory_mib: 32_768,
                    disk_free_mib: 68_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: Some(crate::proto::WorkerGateState {
                    kind: i32::from(crate::proto::WorkerGateKind::Disk),
                    reason: "root disk at 85%, limit 85%".to_owned(),
                    since: None,
                }),
                headroom: None,
                supports_budget_leasing: false,
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(invalid_hb.code(), tonic::Code::InvalidArgument);

    worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 12,
                    memory_mib: 32_768,
                    disk_free_mib: 68_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: false,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: Some(crate::proto::WorkerGateState {
                    kind: i32::from(crate::proto::WorkerGateKind::Disk),
                    reason: "root disk at 85%, limit 85%".to_owned(),
                    since: None,
                }),
                headroom: None,
                supports_budget_leasing: false,
            },
            &bearer,
        ))
        .await
        .unwrap();

    let listed = control
        .list_workers(bearer_request(crate::proto::ListWorkersRequest::default(), &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.workers.len(), 1);
    let macbook = &listed.workers[0];
    assert_eq!(macbook.status, i32::from(crate::proto::WorkerStatus::Gated));
    assert!(!macbook.accepting_work);
    let gate = macbook.gate.as_ref().expect("gated worker must include gate details");
    assert_eq!(gate.kind, i32::from(crate::proto::WorkerGateKind::Disk));
    assert_eq!(gate.reason, "root disk at 85%, limit 85%");
    assert!(gate.since.is_some());

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "ios-app".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "ios-app".to_owned(),
                github_repo_id: 4242,
                installation_id: 2002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let run = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "c".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "ios-build".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::Aarch64(())),
                    }),
                    required_labels: Vec::new(),
                    spec_json: r#"{"cmd":"true"}"#.to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    let fetched = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id: run.id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        fetched.jobs[0].wait_reason.as_deref(),
        Some("waiting for macbook: root disk at 85%, limit 85%")
    );

    worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 12,
                    memory_mib: 32_768,
                    disk_free_mib: 95_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: None,
                supports_budget_leasing: false,
            },
            &bearer,
        ))
        .await
        .unwrap();

    let listed_online = control
        .list_workers(bearer_request(crate::proto::ListWorkersRequest::default(), &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed_online.workers[0].status, i32::from(crate::proto::WorkerStatus::Online));
    assert!(listed_online.workers[0].gate.is_none());

    let fetched_ready = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id: run.id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(fetched_ready.jobs[0].wait_reason, None);
}

#[tokio::test]
async fn gate_release_loop_is_bounded_and_clears_when_disk_recovers() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let pair_worker = |name: &str, labels: Vec<String>| {
        let mut control = control.clone();
        let mut worker_client = worker_client.clone();
        let admin_token = admin_token.clone();
        let name = name.to_owned();
        async move {
            let pairing = control
                .create_pairing_token(bearer_request(
                    crate::proto::CreatePairingTokenRequest {
                        labels,
                        ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                        machine_name: Some(name.clone()),
                        code_rule: Some(crate::proto::WorkerCodeRule {
                            rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                        }),
                    },
                    &admin_token,
                ))
                .await
                .unwrap()
                .into_inner();
            let paired = worker_client
                .pair(crate::proto::PairRequest {
                    pairing_token: pairing.token,
                    name,
                    target: Some(crate::proto::WorkerTargetInput {
                        target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
                    }),
                    hardware: Some(crate::proto::WorkerHardware {
                        cpu_cores: 8,
                        memory_mib: 16_384,
                        disk_free_mib: 60_000,
                    }),
                    capabilities: Some(crate::proto::WorkerCapabilities {
                        nix: true,
                        nix_eval_jobs: true,
                        podman: false,
                        docker: false,
                        fuzz: false,
                        batch_lane: None,
                    }),
                    labels: Vec::new(),
                    max_concurrency: 1,
                    accepting_work: true,
                    budget: None,
                    supports_budget_leasing: false,
                })
                .await
                .unwrap()
                .into_inner();
            (paired.worker.unwrap(), paired.bearer_token)
        }
    };

    let (_macbook, macbook_bearer) = pair_worker("macbook", vec!["nix".to_owned()]).await;
    let (homelab, homelab_bearer) = pair_worker("homelab", vec!["nix".to_owned()]).await;

    control
        .update_worker(bearer_request(
            crate::proto::UpdateWorkerRequest {
                worker_id: homelab.id,
                max_concurrency: None,
                labels: None,
                paused: Some(true),
                drain: None,
                budget_leasing: None,
                budget: None,
                clear_budget: false,
                code_rule: None,
                fallback: None,
            },
            &admin_token,
        ))
        .await
        .unwrap();

    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "loop-guard".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "loop-guard".to_owned(),
                github_repo_id: 5151,
                installation_id: 2002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: vec!["nix".to_owned()],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let run = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "d".repeat(40),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![
                    crate::proto::NewJobInput {
                        name: "job-big".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["nix".to_owned()],
                        spec_json: r#"{"cmd":"true"}"#.to_owned(),
                        max_attempts: Some(1),
                        reuse_key: None,
                    },
                    crate::proto::NewJobInput {
                        name: "job-small".to_owned(),
                        kind: Some(crate::proto::JobKindInput {
                            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                        }),
                        depends_on: Vec::new(),
                        required_arch: Some(crate::proto::WorkerArchInput {
                            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                        }),
                        required_labels: vec!["nix".to_owned()],
                        spec_json: r#"{"cmd":"true"}"#.to_owned(),
                        max_attempts: Some(1),
                        reuse_key: None,
                    },
                ],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    for release_round in 0..database::queries::ci_runs::GATE_RELEASE_HOLD_AFTER {
        let leased = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
                &macbook_bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .expect("macbook must lease job-big before reaching hold limit");
        let job = leased.job.unwrap();
        assert_eq!(job.name, "job-big", "round {release_round}");
        worker_client
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: job.id,
                    lease_id: leased.lease_id,
                    lease_ttl: None,
                    mark_running: true,
                },
                &macbook_bearer,
            ))
            .await
            .unwrap();
        let released = worker_client
            .release_lease(bearer_request(
                crate::proto::ReleaseLeaseRequest {
                    shed: false,
                    job_id: job.id,
                    lease_id: leased.lease_id,
                    refund_attempt: false,
                    require_build_slot: false,
                    gate_release: Some(crate::proto::WorkerGateState {
                        kind: i32::from(crate::proto::WorkerGateKind::Disk),
                        reason: "root disk at 85%, limit 85%".to_owned(),
                        since: None,
                    }),
                    disk_free_mib: Some(60_000),
                },
                &macbook_bearer,
            ))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(released.job.unwrap().state, i32::from(crate::proto::JobState::Queued));
    }

    let fetched_held = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id: run.id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    let big_job = fetched_held.jobs.iter().find(|j| j.name == "job-big").unwrap();
    assert_eq!(
        big_job.wait_reason.as_deref(),
        Some("held from macbook after 2 gate releases (root disk at 85%, limit 85%)")
    );

    let next_for_macbook = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &macbook_bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("macbook must still lease other jobs");
    let small_job = next_for_macbook.job.unwrap();
    assert_eq!(small_job.name, "job-small");
    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: small_job.id,
                lease_id: next_for_macbook.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &macbook_bearer,
        ))
        .await
        .unwrap();
    worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: small_job.id,
                lease_id: next_for_macbook.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: None,
                summary_json: None,
            },
            &macbook_bearer,
        ))
        .await
        .unwrap();

    let blocked = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &macbook_bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment;
    assert!(blocked.is_none(), "held job must not loop back onto macbook");

    let hb_client = worker_client.clone();
    let send_macbook_hb = |disk_free_mib: u64| {
        let mut worker_client = hb_client.clone();
        let bearer = macbook_bearer.clone();
        async move {
            worker_client
                .heartbeat(bearer_request(
                    crate::proto::HeartbeatRequest {
                        budget_limit: None,
                        nix_daemon_memory: None,
                        build: None,
                        owner_budget: None,
                        hardware: Some(crate::proto::WorkerHardware {
                            cpu_cores: 8,
                            memory_mib: 16_384,
                            disk_free_mib,
                        }),
                        capabilities: Some(crate::proto::WorkerCapabilities {
                            nix: true,
                            nix_eval_jobs: true,
                            podman: false,
                            docker: false,
                            fuzz: false,
                            batch_lane: None,
                        }),
                        accepting_work: true,
                        active_jobs: 0,
                        blocked_ci_slots: 0,
                        blocked_ci_slots_by: None,
                        rooted_run_ids: Vec::new(),
                        gate: None,
                        headroom: None,
                        supports_budget_leasing: false,
                    },
                    &bearer,
                ))
                .await
                .unwrap();
        }
    };

    send_macbook_hb(62_000).await;
    let still_held = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &macbook_bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment;
    assert!(still_held.is_none(), "+2 GiB is below the +5 GiB clear headroom");

    send_macbook_hb(66_000).await;
    let resumed = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &macbook_bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("hold must clear once +5 GiB of disk is free");
    let resumed_job = resumed.job.unwrap();
    assert_eq!(resumed_job.name, "job-big");

    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: resumed_job.id,
                lease_id: resumed.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &macbook_bearer,
        ))
        .await
        .unwrap();
    let invalid_disk_without_gate = worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: resumed_job.id,
                lease_id: resumed.lease_id,
                refund_attempt: false,
                require_build_slot: false,
                gate_release: None,
                disk_free_mib: Some(60_000),
            },
            &macbook_bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(invalid_disk_without_gate.code(), tonic::Code::InvalidArgument);

    let invalid_disk_on_power_gate = worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: resumed_job.id,
                lease_id: resumed.lease_id,
                refund_attempt: false,
                require_build_slot: false,
                gate_release: Some(crate::proto::WorkerGateState {
                    kind: i32::from(crate::proto::WorkerGateKind::Power),
                    reason: "on battery power".to_owned(),
                    since: None,
                }),
                disk_free_mib: Some(60_000),
            },
            &macbook_bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(invalid_disk_on_power_gate.code(), tonic::Code::InvalidArgument);

    let invalid_refund_with_gate = worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: resumed_job.id,
                lease_id: resumed.lease_id,
                refund_attempt: true,
                require_build_slot: false,
                gate_release: Some(crate::proto::WorkerGateState {
                    kind: i32::from(crate::proto::WorkerGateKind::Disk),
                    reason: "root disk at 85%, limit 85%".to_owned(),
                    since: None,
                }),
                disk_free_mib: Some(60_000),
            },
            &macbook_bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(invalid_refund_with_gate.code(), tonic::Code::InvalidArgument);

    worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: resumed_job.id,
                lease_id: resumed.lease_id,
                refund_attempt: false,
                require_build_slot: false,
                gate_release: Some(crate::proto::WorkerGateState {
                    kind: i32::from(crate::proto::WorkerGateKind::Disk),
                    reason: "root disk at 85%, limit 85%".to_owned(),
                    since: None,
                }),
                disk_free_mib: Some(50_000),
            },
            &macbook_bearer,
        ))
        .await
        .unwrap();
    let leased_second = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &macbook_bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: resumed_job.id,
                lease_id: leased_second.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &macbook_bearer,
        ))
        .await
        .unwrap();
    worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: resumed_job.id,
                lease_id: leased_second.lease_id,
                refund_attempt: false,
                require_build_slot: false,
                gate_release: Some(crate::proto::WorkerGateState {
                    kind: i32::from(crate::proto::WorkerGateKind::Disk),
                    reason: "root disk at 85%, limit 85%".to_owned(),
                    since: None,
                }),
                disk_free_mib: Some(50_000),
            },
            &macbook_bearer,
        ))
        .await
        .unwrap();

    let (pg, pg_conn) =
        tokio_postgres::connect(served.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    let pg_task = tokio::spawn(pg_conn);
    let stored_baseline: i64 = pg
        .query_one(
            "SELECT baseline_disk_free_mib FROM job_worker_gate_releases \
             WHERE job_id = $1 AND held_at IS NOT NULL",
            &[&resumed_job.id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        stored_baseline, 50_000,
        "post-cleanup disk_free_mib must not be polluted by stale pre-job heartbeat (66_000)"
    );
    pg_task.abort();

    control
        .update_worker(bearer_request(
            crate::proto::UpdateWorkerRequest {
                worker_id: homelab.id,
                max_concurrency: None,
                labels: None,
                paused: Some(false),
                drain: None,
                budget_leasing: None,
                budget: None,
                clear_budget: false,
                code_rule: None,
                fallback: None,
            },
            &admin_token,
        ))
        .await
        .unwrap();
    let other_worker_leased = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &homelab_bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .expect("another worker must be able to lease a job held from macbook");
    assert_eq!(other_worker_leased.job.unwrap().name, "job-big");
}

#[tokio::test]
async fn running_gate_veto_stops_worker_job_without_endless_loop_and_alerts_once() {
    use std::os::unix::fs::PermissionsExt as _;

    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;

    let temp_root = std::env::temp_dir().join(format!(
        "garimpo-gate-e2e-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    let git_root = temp_root.join("git");
    let author = git_root.join("author");
    let bare = git_root.join("lorenzolfm").join("gatedemo.git");
    std::fs::create_dir_all(&author).unwrap();
    std::fs::create_dir_all(git_root.join("lorenzolfm")).unwrap();
    let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?} failed");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    run_git(&author, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(author.join("README.md"), "gatedemo\n").unwrap();
    run_git(&author, &["add", "README.md"]);
    run_git(&author, &["commit", "--quiet", "-m", "initial"]);
    let head_sha = run_git(&author, &["rev-parse", "HEAD"]);
    run_git(
        &git_root,
        &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
    );
    run_git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

    let project_one = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "gatedemo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "gatedemo".to_owned(),
                github_repo_id: 6262,
                installation_id: 2002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: vec!["gate-test".to_owned()],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let project_two = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "gatedemo-two".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "gatedemo-two".to_owned(),
                github_repo_id: 6263,
                installation_id: 2002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: vec!["gate-test".to_owned()],
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let starts_log = temp_root.join("starts.log");
    let gate_mode_file = temp_root.join("gate-mode");
    std::fs::write(&gate_mode_file, "running_only").unwrap();
    let gate_script = temp_root.join("gate.sh");
    std::fs::write(
        &gate_script,
        format!(
            concat!(
                "#!/bin/sh\n",
                "set -eu\n",
                "mode=$(cat '{}')\n",
                "if [ \"$mode\" = both ] || [ \"$GARIMPO_GATE_MODE\" = running ]; then\n",
                "  printf 'disk\\troot disk at 85%%, limit 85%%\\n' >&2\n",
                "  exit 1\n",
                "fi\n",
                "exit 0\n",
            ),
            gate_mode_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&gate_script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let state_dir = temp_root.join("worker-state");
    std::fs::create_dir_all(&state_dir).unwrap();
    let pairing = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: vec!["gate-test".to_owned()],
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: Some("gate-worker".to_owned()),
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let token_file = state_dir.join("token");
    std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();

    let options = garimpo_worker::options::RunOptions {
        role: garimpo_worker::options::Role::Server(garimpo_worker::node::Config::default()),
        pause_file: None,
        server: served.grpc_url.clone(),
        name: "gate-worker".to_owned(),
        state_dir,
        token_file: Some(token_file),
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: Vec::new(),
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl: std::time::Duration::from_secs(10),
        job_timeout: std::time::Duration::from_secs(30),
        nix_binary: "/nonexistent/garimpo-no-nix".to_owned(),
        nix_eval_jobs_binary: "/nonexistent/garimpo-no-nix-eval-jobs".to_owned(),
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
        batch: None,
        gate: Some(garimpo_worker::gate::GateConfig {
            command: gate_script,
            interval: std::time::Duration::from_millis(50),
            hysteresis: std::time::Duration::from_millis(100),
        }),
        nix_gc: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        budget: None,
    };
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker_task = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal(),
        std::time::Duration::from_millis(50),
        shutdown.clone(),
    ));

    let run = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project_one.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha,
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "slow-build".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["gate-test".to_owned()],
                    spec_json: serde_json::json!({
                        "command": [
                            "sh",
                            "-c",
                            format!("echo started >> '{}' && sleep 30", starts_log.display()),
                        ],
                    })
                    .to_string(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    let (pg, conn) =
        tokio_postgres::connect(served.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    let pg_task = tokio::spawn(conn);

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let held_count: i64 = pg
            .query_one(
                "SELECT count(*) FROM job_worker_gate_releases WHERE held_at IS NOT NULL \
                 AND release_count >= 2",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        if held_count == 1 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "expected job to be held after 2 running-gate vetoes"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let release_count: i16 = pg
        .query_one(
            "SELECT release_count FROM job_worker_gate_releases WHERE held_at IS NOT NULL",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(release_count, 2, "must not loop past 2 gate releases");
    let starts = std::fs::read_to_string(&starts_log).unwrap_or_default();
    assert!(starts.lines().count() <= 2, "must not start job more than twice: {starts:?}");

    let fetched = control
        .get_run(bearer_request(crate::proto::GetRunRequest { run_id: run.id }, &admin_token))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(fetched.jobs[0].state, i32::from(crate::proto::JobState::Queued));
    assert_eq!(
        fetched.jobs[0].wait_reason.as_deref(),
        Some("held from gate-worker after 2 gate releases (root disk at 85%, limit 85%)")
    );

    std::fs::write(&gate_mode_file, "both").unwrap();
    let gate_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let workers = control
            .list_workers(bearer_request(crate::proto::ListWorkersRequest::default(), &admin_token))
            .await
            .unwrap()
            .into_inner()
            .workers;
        if let Some(worker) = workers.first()
            && worker.status == i32::from(crate::proto::WorkerStatus::Gated)
        {
            let gate = worker.gate.as_ref().unwrap();
            assert_eq!(gate.kind, i32::from(crate::proto::WorkerGateKind::Disk));
            assert_eq!(gate.reason, "root disk at 85%, limit 85%");
            break;
        }
        assert!(
            tokio::time::Instant::now() < gate_deadline,
            "expected worker to report gated state"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();

    let pool_options = database_runtime::PoolOptions::new(
        "ci-gate-test",
        std::num::NonZeroU16::new(4).unwrap(),
        database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
    );
    let (db, db_closer) =
        database_runtime::Database::build(served.test_database.database_url(), pool_options);
    let pool = db.pool();
    let cipher = seal::testing::cipher();
    for project_id in [project_one.id, project_two.id] {
        let created = database::within(
            database::Budget::of(1),
            features::notifications::create_project_notification_channel(
                &pool,
                &cipher,
                None,
                features::notifications::CreateChannelRequest {
                    project_id: database::types::ProjectId::try_from(project_id).unwrap(),
                    name: database::types::notifications::NotificationChannelName::parse(
                        "ops-webhook",
                    )
                    .unwrap(),
                    target: features::notifications::CreateChannelTarget::Webhook {
                        url: "https://hooks.example.com/garimpo".to_owned().into(),
                        signing_secret: None,
                    },
                    enabled: true,
                    notify_on_failure: true,
                    notify_on_recovery: false,
                    notify_on_fuzz_crash: false,
                    branch_pattern: None,
                    trigger_events: vec![database::types::RunTriggerEvent::Push],
                },
            ),
        )
        .await
        .unwrap();
        assert!(matches!(
            created,
            database::queries::notifications::CreateNotificationChannelOutcome::Created(_)
        ));
    }

    let too_early = database::within(
        database::Budget::of(1),
        features::notifications::alert_long_disk_gated_workers_after(
            &pool,
            database::queries::ci_workers::WORKER_DISK_GATE_ALERT_AFTER_DEFAULT,
        ),
    )
    .await
    .unwrap();
    assert_eq!(too_early, 0, "must not alert before the 15-minute threshold");

    let first_enqueued = database::within(
        database::Budget::of(1),
        features::notifications::alert_long_disk_gated_workers_after(
            &pool,
            std::time::Duration::ZERO,
        ),
    )
    .await
    .unwrap();
    assert_eq!(first_enqueued, 1, "shared channel across two projects must receive one alert");

    let second_enqueued = database::within(
        database::Budget::of(1),
        features::notifications::alert_long_disk_gated_workers_after(
            &pool,
            std::time::Duration::ZERO,
        ),
    )
    .await
    .unwrap();
    assert_eq!(second_enqueued, 0, "must alert only once per disk-gating episode");
    db_closer.close();

    let outbox_rows: i64 = pg
        .query_one("SELECT count(*) FROM outbox WHERE address = 'deliver-worker-gate-alert'", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(outbox_rows, 1);

    pg_task.abort();
    drop(std::fs::remove_dir_all(&temp_root));
}

async fn wait_for_worker(
    control: &mut ControlClient,
    admin_token: &str,
    description: &str,
    is_ready: impl Fn(&crate::proto::Worker) -> bool,
) -> crate::proto::Worker {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let workers = control
            .list_workers(bearer_request(crate::proto::ListWorkersRequest::default(), admin_token))
            .await
            .unwrap()
            .into_inner()
            .workers;
        let seen = format!("{workers:?}");
        if let Some(worker) = workers.into_iter().find(&is_ready) {
            return worker;
        }
        assert!(tokio::time::Instant::now() < deadline, "no worker {description}: {seen}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_server_worker_leases_by_budget_only_while_its_node_has_memory_to_spare() {
    let served = crate::testing::Served::start().await.unwrap();
    let (mut control, admin_token) = connect_control(&served).await;
    let project = control
        .upsert_project(bearer_request(
            crate::proto::UpsertProjectRequest {
                slug: "nodedemo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "nodedemo".to_owned(),
                github_repo_id: 6263,
                installation_id: 2003,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    let host = garimpo_worker::HostInfo::detect().unwrap();
    let arch = match host.arch() {
        "aarch64" => crate::proto::worker_arch_input::Arch::Aarch64(()),
        _ => crate::proto::worker_arch_input::Arch::X8664(()),
    };
    let run = control
        .trigger_run(bearer_request(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "1111111111111111111111111111111111111111".to_owned(),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "build".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput { arch: Some(arch) }),
                    required_labels: Vec::new(),
                    spec_json: serde_json::json!({ "command": ["true"] }).to_string(),
                    max_attempts: Some(1),
                    reuse_key: None,
                }],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    let state_dir = std::env::temp_dir().join(format!("garimpo-node-e2e-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&state_dir).unwrap();
    let pairing = control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: None,
                machine_name: Some("full-node".to_owned()),
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let token_file = state_dir.join("token");
    std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();
    let arguments = [
        ["--server", &served.grpc_url],
        ["--name", "full-node"],
        ["--state-dir", state_dir.to_str().unwrap()],
        ["--token-file", token_file.to_str().unwrap()],
        ["--git-base-url", "file:///nonexistent"],
        ["--nix-binary", "/nonexistent/nix"],
        ["--budget-cores-millicores", "1000"],
        ["--budget-memory-mib", "256"],
        ["--budget-limit-cores-millicores", "2000"],
        ["--budget-limit-memory-mib", "512"],
        ["--pressure", "memory-available-mib=16777216:16777215"],
    ];
    let arguments = arguments.concat().into_iter().map(str::to_owned).collect();
    let options = garimpo_worker::options::RunOptions::parse(arguments).unwrap();
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker_task = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal(),
        std::time::Duration::from_millis(50),
        shutdown.clone(),
    ));

    let gated = wait_for_worker(&mut control, &admin_token, "that is gated", |worker| {
        worker.status == i32::from(crate::proto::WorkerStatus::Gated)
    })
    .await;
    assert!(gated.budget_leasing);
    assert_eq!(
        gated.budget_limit,
        Some(crate::proto::WorkerBudgetLimit { cores_millicores: 2_000, memory_mib: 512 })
    );
    let gate = gated.gate.unwrap();
    assert_eq!(gate.kind, i32::from(crate::proto::WorkerGateKind::Memory));
    assert!(gate.reason.ends_with("MiB of memory available, limit 16777216 MiB"), "{gate:?}");
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let state = async |control: &mut ControlClient| {
        let request = bearer_request(crate::proto::GetRunRequest { run_id: run.id }, &admin_token);
        control.get_run(request).await.unwrap().into_inner().jobs[0].state
    };
    let queued = i32::from(crate::proto::JobState::Queued);
    assert_eq!(state(&mut control).await, queued);

    let update = |budget_leasing, budget| crate::proto::UpdateWorkerRequest {
        worker_id: gated.id,
        max_concurrency: None,
        labels: None,
        paused: None,
        drain: None,
        budget_leasing: Some(budget_leasing),
        budget,
        clear_budget: false,
        code_rule: None,
        fallback: None,
    };
    let too_large = crate::proto::WorkerBudget {
        cores_millicores: 2_000,
        memory_mib: 513,
        max_jobs: None,
        memory_floor_mib: None,
    };
    let refused = control
        .update_worker(bearer_request(update(true, Some(too_large)), &admin_token))
        .await
        .unwrap_err();
    assert_eq!(refused.code(), tonic::Code::InvalidArgument);
    assert!(refused.message().contains("2000m and 512 MiB"), "{refused:?}");

    control.update_worker(bearer_request(update(false, None), &admin_token)).await.unwrap();
    wait_for_worker(&mut control, &admin_token, "that is online", |worker| {
        worker.status == i32::from(crate::proto::WorkerStatus::Online)
    })
    .await;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    while state(&mut control).await == queued {
        assert!(tokio::time::Instant::now() < deadline, "fixed slots ignore the node's memory");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();
    std::fs::remove_dir_all(&state_dir).unwrap();
}

#[tokio::test]
async fn worker_headroom_and_job_resource_sizing_end_to_end() {
    let served = crate::testing::Served::start().await.unwrap();
    let admin_channel = tonic::transport::Endpoint::from_shared(served.admin_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let mut control =
        ControlClient::with_interceptor(admin_channel, move |mut request: tonic::Request<()>| {
            request
                .metadata_mut()
                .insert("authorization", format!("Bearer {token}").parse().unwrap());
            Ok(request)
        });
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);
    let project = control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "sizing-proj".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "sizing-proj".to_owned(),
            github_repo_id: 90_001,
            installation_id: 90_002,
            visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
            trust_policy: Some(crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(())),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            create_only: false,
            mode: None,
            default_branch: Some("main".to_owned()),
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let mut pair_box = async |name: &str| {
        let issued = control
            .create_pairing_token(crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: Some(name.to_owned()),
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            })
            .await
            .unwrap()
            .into_inner();
        let paired = worker_client
            .pair(crate::proto::PairRequest {
                pairing_token: issued.token,
                name: name.to_owned(),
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
                labels: Vec::new(),
                max_concurrency: 2,
                accepting_work: true,
                budget: None,
                supports_budget_leasing: false,
            })
            .await
            .unwrap()
            .into_inner();
        (paired.worker.unwrap().id, paired.bearer_token)
    };

    let (old_worker_id, old_bearer) = pair_box("old-box").await;
    let (new_worker_id, new_bearer) = pair_box("new-box").await;

    worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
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
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: None,
                supports_budget_leasing: false,
            },
            &old_bearer,
        ))
        .await
        .unwrap();

    worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 16,
                    memory_mib: 65_536,
                    disk_free_mib: 200_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 1,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: Some(crate::proto::WorkerHeadroomReport {
                    cores_free_millicores: Some(6_500),
                    memory_available_mib: Some(12_288),
                    root_disk_free_mib: Some(200_000),
                    nix_store_disk_free_mib: Some(180_000),
                    owner_active: Some(false),
                }),
                supports_budget_leasing: false,
            },
            &new_bearer,
        ))
        .await
        .unwrap();

    let listed = control
        .list_workers(crate::proto::ListWorkersRequest::default())
        .await
        .unwrap()
        .into_inner();
    let old_view = listed.workers.iter().find(|w| w.id == old_worker_id).unwrap();
    assert_eq!(old_view.headroom, None, "older worker without headroom must read as unknown");
    let new_view = listed.workers.iter().find(|w| w.id == new_worker_id).unwrap();
    let fresh = new_view.headroom.as_ref().expect("newer worker must expose fresh headroom");
    assert!(!fresh.stale);
    assert_eq!(fresh.cores_free_millicores, Some(6_500));
    assert_eq!(fresh.memory_available_mib, Some(12_288));
    assert_eq!(fresh.root_disk_free_mib, Some(200_000));
    assert_eq!(fresh.nix_store_disk_free_mib, Some(180_000));
    assert_eq!(fresh.owner_active, Some(false));
    assert!(fresh.reported_at.is_some());

    let (pg, pg_conn) =
        tokio_postgres::connect(served.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    let pg_task = tokio::spawn(async move {
        drop(pg_conn.await);
    });
    pg.execute("ALTER TABLE workers DISABLE TRIGGER workers_revoked_is_terminal", &[])
        .await
        .unwrap();
    pg.execute(
        "UPDATE workers \
         SET created_at = created_at - INTERVAL '2 minutes', \
             headroom_reported_at = headroom_reported_at - INTERVAL '45 seconds' \
         WHERE id = $1",
        &[&new_worker_id],
    )
    .await
    .unwrap();
    pg.execute("ALTER TABLE workers ENABLE TRIGGER workers_revoked_is_terminal", &[])
        .await
        .unwrap();

    let after_stale = control
        .list_workers(crate::proto::ListWorkersRequest::default())
        .await
        .unwrap()
        .into_inner();
    let stale_view = after_stale.workers.iter().find(|w| w.id == new_worker_id).unwrap();
    let stale =
        stale_view.headroom.as_ref().expect("stale worker keeps reported_at and stale flag");
    assert!(stale.stale);
    assert_eq!(stale.cores_free_millicores, None);
    assert_eq!(stale.memory_available_mib, None);
    assert_eq!(stale.root_disk_free_mib, None);
    assert_eq!(stale.nix_store_disk_free_mib, None);
    assert_eq!(stale.owner_active, None);
    assert!(stale.reported_at.is_some());

    let unseen = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "build-app".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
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
        .unwrap()
        .into_inner();
    let unseen_run_id = unseen.run.as_ref().unwrap().id;
    let fetched_unseen = control
        .get_run(crate::proto::GetRunRequest { run_id: unseen_run_id })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(fetched_unseen.jobs[0].measured_size, None);
    let default_expected = fetched_unseen.jobs[0].expected_size.as_ref().unwrap();
    assert_eq!(default_expected.memory_mib, 2_048);
    assert_eq!(default_expected.cores_millicores, 2_000);
    assert_eq!(default_expected.memory_sample_count, 0);
    assert_eq!(
        default_expected.memory_source,
        i32::from(crate::proto::JobExpectedSizeSource::Default)
    );

    let leased_first = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &new_bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let first_job_id = leased_first.job.as_ref().unwrap().id;
    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: first_job_id,
                lease_id: leased_first.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &new_bearer,
        ))
        .await
        .unwrap();

    let zero_err = worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: first_job_id,
                lease_id: leased_first.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: Some(crate::proto::JobExecutionStats {
                    resources: Some(crate::proto::JobResourceUsage {
                        peak_memory_mib: Some(0),
                        cpu_time_ms: None,
                        cpu_cores_millicores: None,
                        wall_time_ms: None,
                    }),
                    ..Default::default()
                }),
                summary_json: None,
            },
            &new_bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(zero_err.code(), tonic::Code::InvalidArgument);

    let default_branch_samples = [
        ("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 1_024_u32, 1_500_u32, 3_000_u64, 2_000_u64),
        ("cccccccccccccccccccccccccccccccccccccccc", 3_072_u32, 2_500_u32, 7_500_u64, 3_000_u64),
        ("dddddddddddddddddddddddddddddddddddddddd", 4_096_u32, 4_000_u32, 16_000_u64, 4_000_u64),
    ];

    worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: first_job_id,
                lease_id: leased_first.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: Some(crate::proto::JobExecutionStats {
                    nix_builds: Some(crate::proto::NixBuildCounts { built: 1, cached: 0 }),
                    resources: Some(crate::proto::JobResourceUsage {
                        peak_memory_mib: Some(default_branch_samples[0].1),
                        cpu_time_ms: Some(default_branch_samples[0].3),
                        cpu_cores_millicores: Some(default_branch_samples[0].2),
                        wall_time_ms: Some(default_branch_samples[0].4),
                    }),
                    ..Default::default()
                }),
                summary_json: None,
            },
            &new_bearer,
        ))
        .await
        .unwrap();

    for (sha, mem, cores, cpu_ms, wall_ms) in &default_branch_samples[1..] {
        control
            .trigger_run(crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: (*sha).to_owned(),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "build-app".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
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
            .unwrap();
        let leased = worker_client
            .lease_job(bearer_request(
                crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
                &new_bearer,
            ))
            .await
            .unwrap()
            .into_inner()
            .assignment
            .unwrap();
        let jid = leased.job.as_ref().unwrap().id;
        worker_client
            .renew_lease(bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: jid,
                    lease_id: leased.lease_id,
                    lease_ttl: None,
                    mark_running: true,
                },
                &new_bearer,
            ))
            .await
            .unwrap();
        worker_client
            .complete_job(bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: jid,
                    lease_id: leased.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: None },
                    )),
                    stats: Some(crate::proto::JobExecutionStats {
                        nix_builds: Some(crate::proto::NixBuildCounts { built: 1, cached: 0 }),
                        resources: Some(crate::proto::JobResourceUsage {
                            peak_memory_mib: Some(*mem),
                            cpu_time_ms: Some(*cpu_ms),
                            cpu_cores_millicores: Some(*cores),
                            wall_time_ms: Some(*wall_ms),
                        }),
                        ..Default::default()
                    }),
                    summary_json: None,
                },
                &new_bearer,
            ))
            .await
            .unwrap();
    }

    let pr_run = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::PullRequest(
                crate::proto::PullRequestTriggerInput {
                    base_sha: "dddddddddddddddddddddddddddddddddddddddd".to_owned(),
                    pr_number: 7,
                },
            )),
            ref_name: "refs/pull/7/head".to_owned(),
            head_sha: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee".to_owned(),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "build-app".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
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
        .unwrap()
        .into_inner();
    let pr_run_id = pr_run.run.as_ref().unwrap().id;
    let leased_pr = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &new_bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let pr_job_id = leased_pr.job.as_ref().unwrap().id;
    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id: pr_job_id,
                lease_id: leased_pr.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &new_bearer,
        ))
        .await
        .unwrap();
    worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id: pr_job_id,
                lease_id: leased_pr.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: Some(crate::proto::JobExecutionStats {
                    nix_builds: Some(crate::proto::NixBuildCounts { built: 1, cached: 0 }),
                    resources: Some(crate::proto::JobResourceUsage {
                        peak_memory_mib: Some(16),
                        cpu_time_ms: Some(100),
                        cpu_cores_millicores: Some(100),
                        wall_time_ms: Some(1_000),
                    }),
                    ..Default::default()
                }),
                summary_json: None,
            },
            &new_bearer,
        ))
        .await
        .unwrap();

    let fetched_pr = control
        .get_run(crate::proto::GetRunRequest { run_id: pr_run_id })
        .await
        .unwrap()
        .into_inner();
    let pr_measured = fetched_pr.jobs[0].measured_size.as_ref().unwrap();
    assert_eq!(pr_measured.peak_memory_mib, Some(16));
    assert_eq!(pr_measured.cpu_time_ms, Some(100));
    assert_eq!(pr_measured.cpu_cores_millicores, Some(100));
    assert_eq!(pr_measured.wall_time_ms, Some(1_000));
    let pr_expected = fetched_pr.jobs[0].expected_size.as_ref().unwrap();
    assert_eq!(pr_expected.memory_mib, 4_096, "PR attempt must never lower expected memory");
    assert_eq!(pr_expected.cores_millicores, 4_000, "PR attempt must never lower expected cores");
    assert_eq!(pr_expected.memory_sample_count, 3);
    assert_eq!(pr_expected.memory_source, i32::from(crate::proto::JobExpectedSizeSource::Measured));

    pg_task.abort();
}

#[tokio::test]
async fn grpc_budget_leasing_assigns_cores_advertises_limit_and_rolls_back_to_fixed_slots() {
    let served = crate::testing::Served::start().await.unwrap();
    let admin_channel = tonic::transport::Endpoint::from_shared(served.admin_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let mut control =
        ControlClient::with_interceptor(admin_channel, move |mut request: tonic::Request<()>| {
            request
                .metadata_mut()
                .insert("authorization", format!("Bearer {token}").parse().unwrap());
            Ok(request)
        });
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let project = control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "budget-grpc".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "budget-grpc".to_owned(),
            github_repo_id: 91_001,
            installation_id: 91_002,
            visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
            trust_policy: Some(crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(())),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            mode: None,
            default_branch: Some("main".to_owned()),
            create_only: false,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let token = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: Vec::new(),
            ttl: None,
            machine_name: Some("budget-worker".to_owned()),
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner()
        .token;

    let pair_request = |budget| crate::proto::PairRequest {
        pairing_token: token.clone(),
        name: "budget-worker".to_owned(),
        target: Some(crate::proto::WorkerTargetInput {
            target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
        }),
        hardware: Some(crate::proto::WorkerHardware {
            cpu_cores: 16,
            memory_mib: 32_768,
            disk_free_mib: 200_000,
        }),
        capabilities: Some(crate::proto::WorkerCapabilities {
            nix: true,
            nix_eval_jobs: true,
            podman: false,
            docker: false,
            fuzz: false,
            batch_lane: None,
        }),
        labels: Vec::new(),
        max_concurrency: 2,
        accepting_work: true,
        budget,
        supports_budget_leasing: true,
    };
    let over_machine = crate::proto::WorkerBudget {
        cores_millicores: 8_000,
        memory_mib: 32_769,
        max_jobs: None,
        memory_floor_mib: None,
    };
    let refused = worker_client.pair(pair_request(Some(over_machine))).await.map(drop).unwrap_err();
    assert_eq!(refused.code(), tonic::Code::InvalidArgument);
    assert!(refused.message().contains("32768 MiB of memory in this worker's machine"));
    let paired = worker_client.pair(pair_request(None)).await.unwrap().into_inner();
    let worker_id = paired.worker.as_ref().unwrap().id;
    let bearer = paired.bearer_token;

    let zero_max_jobs_err = control
        .update_worker(crate::proto::UpdateWorkerRequest {
            code_rule: None,
            worker_id,
            paused: None,
            max_concurrency: None,
            labels: None,
            drain: None,
            budget_leasing: Some(true),
            budget: Some(crate::proto::WorkerBudget {
                cores_millicores: 8_000,
                memory_mib: 8_192,
                max_jobs: Some(0),
                memory_floor_mib: Some(2_048),
            }),
            clear_budget: false,
            fallback: None,
        })
        .await
        .unwrap_err();
    assert_eq!(zero_max_jobs_err.code(), tonic::Code::InvalidArgument);

    let zero_floor_err = control
        .update_worker(crate::proto::UpdateWorkerRequest {
            code_rule: None,
            worker_id,
            paused: None,
            max_concurrency: None,
            labels: None,
            drain: None,
            budget_leasing: Some(true),
            budget: Some(crate::proto::WorkerBudget {
                cores_millicores: 8_000,
                memory_mib: 8_192,
                max_jobs: Some(6),
                memory_floor_mib: Some(0),
            }),
            clear_budget: false,
            fallback: None,
        })
        .await
        .unwrap_err();
    assert_eq!(zero_floor_err.code(), tonic::Code::InvalidArgument);

    let defaulted = control
        .update_worker(crate::proto::UpdateWorkerRequest {
            code_rule: None,
            worker_id,
            paused: None,
            max_concurrency: None,
            labels: None,
            drain: None,
            budget_leasing: Some(true),
            budget: Some(crate::proto::WorkerBudget {
                cores_millicores: 8_000,
                memory_mib: 8_192,
                max_jobs: None,
                memory_floor_mib: None,
            }),
            clear_budget: false,
            fallback: None,
        })
        .await
        .unwrap()
        .into_inner()
        .worker
        .unwrap();
    assert_eq!(defaulted.budget.as_ref().unwrap().max_jobs, Some(8));
    assert_eq!(defaulted.budget.as_ref().unwrap().memory_floor_mib, Some(2_048));

    let updated = control
        .update_worker(crate::proto::UpdateWorkerRequest {
            code_rule: None,
            worker_id,
            paused: None,
            max_concurrency: None,
            labels: None,
            drain: None,
            budget_leasing: Some(true),
            budget: Some(crate::proto::WorkerBudget {
                cores_millicores: 8_000,
                memory_mib: 8_192,
                max_jobs: Some(6),
                memory_floor_mib: Some(2_048),
            }),
            clear_budget: false,
            fallback: None,
        })
        .await
        .unwrap()
        .into_inner()
        .worker
        .unwrap();
    assert!(updated.budget_leasing);
    assert_eq!(updated.budget.as_ref().unwrap().max_jobs, Some(6));

    let beat_without_headroom = worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 16,
                    memory_mib: 32_768,
                    disk_free_mib: 200_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: None,
                supports_budget_leasing: true,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        beat_without_headroom.build_concurrency_limit,
        Some(2),
        "without fresh headroom, HeartbeatResponse must advertise fixed slots"
    );

    let beat = worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 16,
                    memory_mib: 32_768,
                    disk_free_mib: 200_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 0,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: Some(crate::proto::WorkerHeadroomReport {
                    cores_free_millicores: Some(8_000),
                    memory_available_mib: Some(12_000),
                    root_disk_free_mib: Some(200_000),
                    nix_store_disk_free_mib: Some(200_000),
                    owner_active: Some(false),
                }),
                supports_budget_leasing: true,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(beat.build_concurrency_limit, Some(6));

    control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "1111111111111111111111111111111111111111".to_owned(),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "small-check".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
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
        .unwrap();

    let leased_unseen = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: None,
                lane: Some(crate::proto::LeaseLaneInput {
                    lane: Some(crate::proto::lease_lane_input::Lane::Build(())),
                }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    assert_eq!(
        leased_unseen.assigned_cores,
        Some(4),
        "unseen job on 8000m / 2 fixed slots gets slot share 4000m -> 4 cores"
    );

    let job_id = leased_unseen.job.as_ref().unwrap().id;
    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id: leased_unseen.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();
    worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: leased_unseen.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: Some(crate::proto::JobExecutionStats {
                    nix_builds: Some(crate::proto::NixBuildCounts { built: 1, cached: 0 }),
                    resources: Some(crate::proto::JobResourceUsage {
                        peak_memory_mib: Some(512),
                        cpu_time_ms: Some(1_200),
                        cpu_cores_millicores: Some(600),
                        wall_time_ms: Some(2_000),
                    }),
                    ..Default::default()
                }),
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap();

    control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "2222222222222222222222222222222222222222".to_owned(),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "small-check".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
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
        .unwrap();

    let leased_measured = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest {
                lease_ttl: None,
                lane: Some(crate::proto::LeaseLaneInput {
                    lane: Some(crate::proto::lease_lane_input::Lane::Build(())),
                }),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    assert_eq!(
        leased_measured.assigned_cores,
        Some(1),
        "measured 600m job must receive assigned_cores = 1"
    );

    let rolled_back = control
        .update_worker(crate::proto::UpdateWorkerRequest {
            worker_id,
            paused: None,
            max_concurrency: None,
            labels: None,
            drain: None,
            budget_leasing: Some(false),
            budget: None,
            clear_budget: false,
            code_rule: None,
            fallback: None,
        })
        .await
        .unwrap()
        .into_inner()
        .worker
        .unwrap();
    assert!(!rolled_back.budget_leasing);
    assert!(rolled_back.budget.is_some());

    let beat_after_rollback = worker_client
        .heartbeat(bearer_request(
            crate::proto::HeartbeatRequest {
                budget_limit: None,
                nix_daemon_memory: None,
                build: None,
                owner_budget: None,
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 16,
                    memory_mib: 32_768,
                    disk_free_mib: 200_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: true,
                    nix_eval_jobs: true,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                accepting_work: true,
                active_jobs: 1,
                blocked_ci_slots: 0,
                blocked_ci_slots_by: None,
                rooted_run_ids: Vec::new(),
                gate: None,
                headroom: Some(crate::proto::WorkerHeadroomReport {
                    cores_free_millicores: Some(8_000),
                    memory_available_mib: Some(12_000),
                    root_disk_free_mib: Some(200_000),
                    nix_store_disk_free_mib: Some(200_000),
                    owner_active: Some(false),
                }),
                supports_budget_leasing: true,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(beat_after_rollback.build_concurrency_limit, Some(2));
}

#[tokio::test]
async fn watch_run_announces_the_annotations_version_that_list_run_annotations_serves() {
    let served = crate::testing::Served::start().await.unwrap();
    let admin_channel = tonic::transport::Endpoint::from_shared(served.admin_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let token = crate::testing::control_admin_token(
        served.test_database.database_url(),
        &served.admin_url,
        &features::admin_permissions::Permission::CONTROL_PLANE,
    )
    .await;
    let mut control =
        ControlClient::with_interceptor(admin_channel, move |mut request: tonic::Request<()>| {
            request
                .metadata_mut()
                .insert("authorization", format!("Bearer {token}").parse().unwrap());
            Ok(request)
        });
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut worker_client = WorkerClient::new(channel);

    let issued = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: Vec::new(),
            ttl: None,
            machine_name: None,
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: issued.token,
            name: "ann-watch-worker".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 1_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                fuzz: false,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let project = control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "ann-watch".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "ann-watch".to_owned(),
            github_repo_id: 9101,
            installation_id: 9102,
            visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
            trust_policy: Some(crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(())),
            default_labels: Vec::new(),
            config_override_toml: None,
            enabled: true,
            cache_name: None,
            create_only: false,
            mode: None,
            default_branch: None,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();

    let triggered = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "d".repeat(40),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "step-a".to_owned(),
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
        .unwrap()
        .into_inner();
    let run_id = triggered.run.unwrap().id;
    let job_id = triggered.jobs[0].id;

    let mut stream =
        control.watch_run(crate::proto::WatchRunRequest { run_id }).await.unwrap().into_inner();
    let first = stream.message().await.unwrap().unwrap();
    assert_eq!(first.run.unwrap().annotations_version, 0);

    let assignment = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id: assignment.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();
    worker_client
        .upsert_run_annotations(bearer_request(
            crate::proto::UpsertRunAnnotationsRequest {
                job_id,
                lease_id: assignment.lease_id,
                annotations: vec![
                    crate::proto::RunAnnotationInput {
                        context: "alpha".to_owned(),
                        style: i32::from(crate::proto::AnnotationStyle::Info),
                        markdown: "first body".to_owned(),
                    },
                    crate::proto::RunAnnotationInput {
                        context: "beta".to_owned(),
                        style: i32::from(crate::proto::AnnotationStyle::Warning),
                        markdown: "second body".to_owned(),
                    },
                ],
            },
            &bearer,
        ))
        .await
        .unwrap();
    worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id: assignment.lease_id,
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

    let mut saw_terminal = false;
    while let Some(frame) = stream.message().await.unwrap() {
        let run = frame.run.unwrap();
        if run.state == i32::from(crate::proto::RunState::Succeeded) {
            assert_eq!(run.annotations_version, 1);
            saw_terminal = true;
            break;
        }
    }
    assert!(saw_terminal, "WatchRun stream must deliver terminal run frame");

    let listed = control
        .list_run_annotations(crate::proto::ListRunAnnotationsRequest { run_id })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(listed.annotations_version, 1);
    let contexts: Vec<&str> = listed.annotations.iter().map(|item| item.context.as_str()).collect();
    assert_eq!(contexts, vec!["alpha", "beta"]);

    let got = control.get_run(crate::proto::GetRunRequest { run_id }).await.unwrap().into_inner();
    assert_eq!(got.run.unwrap().annotations_version, 1);
    assert_eq!(got.annotations.len(), 2);

    let missing = control
        .list_run_annotations(crate::proto::ListRunAnnotationsRequest { run_id: 999_999 })
        .await
        .unwrap_err();
    assert_eq!(missing.code(), tonic::Code::NotFound);
}
