use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

const WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(30);

async fn within<T>(what: &str, future: impl Future<Output = T>) -> T {
    let waited = tokio::time::timeout(WAIT_MAX, future).await;
    waited.unwrap_or_else(|_| panic!("{what}, still not after {WAIT_MAX:?}"))
}

async fn health(
    grpc_url: &str,
) -> tonic_health::pb::health_client::HealthClient<tonic::transport::Channel> {
    let endpoint = tonic::transport::Endpoint::from_shared(grpc_url.to_owned()).unwrap();
    tonic_health::pb::health_client::HealthClient::new(endpoint.connect().await.unwrap())
}

async fn next_status(
    watch: &mut tonic::Streaming<tonic_health::pb::HealthCheckResponse>,
) -> Option<tonic_health::pb::health_check_response::ServingStatus> {
    let next = within("the health's next status", watch.message()).await.unwrap();
    next.map(|response| response.status())
}

async fn readyz(address: std::net::SocketAddr) -> String {
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let request = b"GET /readyz HTTP/1.1\r\nHost: garimpo\r\nConnection: close\r\n\r\n";
    stream.write_all(request).await.unwrap();
    let mut response = String::new();
    within("/readyz's answer", stream.read_to_string(&mut response)).await.unwrap();
    response.lines().next().unwrap().to_owned()
}

#[tokio::test]
async fn not_ready_is_said_on_open_listeners_and_only_the_windows_end_closes_them() {
    let crate::testing::Served {
        test_database: _test_database,
        grpc_url,
        rest_address,
        drain,
        tasks,
        ..
    } = crate::testing::Served::start().await.unwrap();

    let service_names: Vec<_> = crate::serve::services(handlers::proto::FILE_DESCRIPTOR_SET)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let mut client = health(&grpc_url).await;
    let mut watches = Vec::new();
    for service in crate::serve::names(&service_names) {
        let request = tonic_health::pb::HealthCheckRequest { service: service.to_owned() };
        let mut watch = client.watch(request).await.unwrap().into_inner();
        let serving = tonic_health::pb::health_check_response::ServingStatus::Serving;
        assert_eq!(next_status(&mut watch).await, Some(serving), "{service:?}");
        watches.push((service, watch));
    }
    assert_eq!(readyz(rest_address).await, "HTTP/1.1 200 OK");

    let mut signals = crate::shutdown::Signals::new().unwrap();
    let (end_window, window_ended) = tokio::sync::oneshot::channel::<()>();
    let stopped = tokio::spawn(async move {
        let signalled = tokio::time::Instant::now();
        let window = async { window_ended.await.unwrap() };
        crate::drain_and_stop(signalled, drain, window, tasks, &mut signals).await
    });

    let not_serving = tonic_health::pb::health_check_response::ServingStatus::NotServing;
    for (service, watch) in &mut watches {
        assert_eq!(next_status(watch).await, Some(not_serving), "{service:?}");
    }
    assert_eq!(readyz(rest_address).await, "HTTP/1.1 503 Service Unavailable");
    let overall = tonic_health::pb::HealthCheckRequest { service: String::new() };
    let checked = health(&grpc_url).await.check(overall).await.unwrap();
    assert_eq!(checked.into_inner().status(), not_serving);

    end_window.send(()).unwrap();
    for (service, watch) in &mut watches {
        assert_eq!(next_status(watch).await, None, "{service:?}");
    }
    let ran = within("the stop", stopped).await.unwrap();
    assert!(matches!(ran, crate::Ran::Stopped { .. }), "{ran:?}");
    let grpc_address = grpc_url.strip_prefix("http://").unwrap();
    assert!(tokio::net::TcpStream::connect(grpc_address).await.is_err());
    assert!(tokio::net::TcpStream::connect(rest_address).await.is_err());
}

#[tokio::test]
async fn active_worker_streams_terminate_with_unavailable_on_shutdown() {
    type ControlClient =
        crate::proto::control_service_client::ControlServiceClient<crate::test_admin::Channel>;
    type WorkerClient = garimpo_worker::proto::worker_service_client::WorkerServiceClient<
        tonic::transport::Channel,
    >;
    fn authorized<T>(bearer: &str, message: T) -> tonic::Request<T> {
        let mut request = tonic::Request::new(message);
        request.metadata_mut().insert("authorization", format!("Bearer {bearer}").parse().unwrap());
        request
    }

    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(served.signed_in().await);
    let mut worker = WorkerClient::new(channel);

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
    let paired = worker
        .pair(garimpo_worker::proto::PairRequest {
            pairing_token: issued.token,
            name: "drain-worker".to_owned(),
            target: Some(garimpo_worker::proto::WorkerTargetInput {
                target: Some(garimpo_worker::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(garimpo_worker::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 20_000,
            }),
            capabilities: Some(garimpo_worker::proto::WorkerCapabilities {
                nix: true,
                nix_eval_jobs: true,
                podman: true,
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
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "garimpo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "garimpo".to_owned(),
            github_repo_id: 2001,
            installation_id: 3002,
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
        })
        .await
        .unwrap()
        .into_inner()
        .project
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
            head_sha: "b".repeat(40),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "stream".to_owned(),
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
        .unwrap();

    let assignment = worker
        .lease_job(authorized(
            &paired.bearer_token,
            garimpo_worker::proto::LeaseJobRequest {
                lease_ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                lane: None,
            },
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let job_id = assignment.job.unwrap().id;
    let lease_id = assignment.lease_id;
    worker
        .renew_lease(authorized(
            &paired.bearer_token,
            garimpo_worker::proto::RenewLeaseRequest {
                job_id,
                lease_id,
                lease_ttl: None,
                mark_running: true,
            },
        ))
        .await
        .unwrap();

    let look = served.look().await.unwrap();
    let batch_max = usize::from(database::queries::ci_runs::LOG_CHUNKS_APPEND_MAX);
    let (log_tx, log_rx) = tokio::sync::mpsc::channel(batch_max + 2);
    for offset in 0..batch_max {
        log_tx
            .send(garimpo_worker::proto::StreamLogsRequest {
                job_id,
                lease_id,
                stream: Some(garimpo_worker::proto::JobLogStreamInput {
                    stream: Some(garimpo_worker::proto::job_log_stream_input::Stream::Stdout(())),
                }),
                data: b"x".to_vec(),
                position: Some(garimpo_worker::proto::LogPosition {
                    offset: u64::try_from(offset).unwrap(),
                    lost_before: 0,
                }),
                received_at: None,
            })
            .await
            .unwrap();
    }
    let mut log_worker = worker.clone();
    let log_request =
        authorized(&paired.bearer_token, tokio_stream::wrappers::ReceiverStream::new(log_rx));
    let log_call = tokio::spawn(async move { log_worker.stream_logs(log_request).await });

    let (artifact_tx, artifact_rx) = tokio::sync::mpsc::channel(4);
    artifact_tx
        .send(garimpo_worker::proto::UploadJobArtifactRequest {
            payload: Some(garimpo_worker::proto::upload_job_artifact_request::Payload::Metadata(
                garimpo_worker::proto::UploadJobArtifactMetadata {
                    job_id,
                    lease_id,
                    kind: Some(garimpo_worker::proto::ArtifactKindInput {
                        kind: Some(garimpo_worker::proto::artifact_kind_input::Kind::StepArtifact(
                            (),
                        )),
                    }),
                    relative_path: "out.txt".to_owned(),
                    size_bytes: 128,
                    sha256: vec![3_u8; 32],
                    metadata_json: "{}".to_owned(),
                    has_payload: true,
                },
            )),
        })
        .await
        .unwrap();
    artifact_tx
        .send(garimpo_worker::proto::UploadJobArtifactRequest {
            payload: Some(garimpo_worker::proto::upload_job_artifact_request::Payload::Chunk(
                vec![1_u8; 16],
            )),
        })
        .await
        .unwrap();
    let mut artifact_worker = worker.clone();
    let artifact_request =
        authorized(&paired.bearer_token, tokio_stream::wrappers::ReceiverStream::new(artifact_rx));
    let artifact_call =
        tokio::spawn(async move { artifact_worker.upload_job_artifact(artifact_request).await });

    within("initial log batch flush and artifact stream send", async {
        loop {
            let count: i64 = look
                .query_one("SELECT count(*) FROM job_log_chunks WHERE job_id = $1", &[&job_id])
                .await
                .unwrap()
                .get(0);
            if count == i64::try_from(batch_max).unwrap()
                && artifact_tx.capacity() == artifact_tx.max_capacity()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await;

    log_tx
        .send(garimpo_worker::proto::StreamLogsRequest {
            job_id,
            lease_id,
            stream: Some(garimpo_worker::proto::JobLogStreamInput {
                stream: Some(garimpo_worker::proto::job_log_stream_input::Stream::Stdout(())),
            }),
            data: b"buffered before stop\n".to_vec(),
            position: Some(garimpo_worker::proto::LogPosition {
                offset: u64::try_from(batch_max).unwrap(),
                lost_before: 0,
            }),
            received_at: None,
        })
        .await
        .unwrap();
    within("buffered log chunk send", async {
        while log_tx.capacity() < log_tx.max_capacity() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let crate::testing::Served { test_database: _test_database, drain, tasks, .. } = served;
    drop(drain);
    let deadline = tokio::time::Instant::now() + crate::shutdown::WAIT_MIN;
    let waited = within("stopping gRPC with open streams", tasks.stop().wait(deadline)).await;
    assert!(waited.is_ok(), "{waited:?}");

    let log_status = within("stream_logs termination", log_call).await.unwrap().unwrap_err();
    assert_eq!(log_status.code(), tonic::Code::Unavailable);
    let artifact_status =
        within("upload_job_artifact termination", artifact_call).await.unwrap().unwrap_err();
    assert_eq!(artifact_status.code(), tonic::Code::Unavailable);

    drop(log_tx);
    drop(artifact_tx);

    let rows = look
        .query("SELECT data FROM job_log_chunks WHERE job_id = $1 ORDER BY seq", &[&job_id])
        .await
        .unwrap();
    assert_eq!(rows.len(), batch_max + 1);
    let stored: Vec<u8> = rows[batch_max].get(0);
    assert_eq!(stored, b"buffered before stop\n");
}
