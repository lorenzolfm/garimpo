type ControlClient =
    crate::proto::control_service_client::ControlServiceClient<tonic::transport::Channel>;
type WorkerClient =
    garimpo_worker::proto::worker_service_client::WorkerServiceClient<tonic::transport::Channel>;

const RETRIES: garimpo_worker::upload::Retries = garimpo_worker::upload::Retries {
    attempts_max: std::num::NonZeroU32::new(4).unwrap(),
    backoff: std::time::Duration::from_millis(1),
    window: std::time::Duration::from_secs(45),
};

#[derive(Debug, Clone, Copy)]
enum Fault {
    BeforeStore,
    AfterStore,
    AfterFirst(usize),
}

struct Server {
    served: crate::testing::Served,
    control: ControlClient,
    admin_bearer: String,
    worker: WorkerClient,
    bearer: String,
    project_id: i64,
    look: tokio_postgres::Client,
}

struct Lease {
    job_id: i64,
    id: i64,
    delivery: garimpo_worker::upload::Delivery,
}

impl Lease {
    fn chunk(
        &self,
        data: &str,
        offset: u64,
        lost_before: u64,
    ) -> Vec<garimpo_worker::proto::StreamLogsRequest> {
        vec![garimpo_worker::proto::StreamLogsRequest {
            job_id: self.job_id,
            lease_id: self.id,
            stream: Some(garimpo_worker::proto::JobLogStreamInput {
                stream: Some(garimpo_worker::proto::job_log_stream_input::Stream::Stdout(())),
            }),
            data: data.as_bytes().to_vec(),
            position: Some(garimpo_worker::proto::LogPosition { offset, lost_before }),
            received_at: None,
        }]
    }
}

struct StoredChunk {
    offset: Option<i64>,
    stream: String,
    data: Vec<u8>,
}

fn bearer_request<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

impl Server {
    async fn start() -> Result<Self, Box<dyn std::error::Error>> {
        Self::on(crate::testing::Served::start().await?, 1).await
    }

    async fn on(
        served: crate::testing::Served,
        max_concurrency: u32,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let admin_channel =
            tonic::transport::Endpoint::from_shared(served.admin_url.clone())?.connect().await?;
        let admin_bearer = crate::testing::control_admin_token(
            served.test_database.database_url(),
            &served.admin_url,
            &features::admin_permissions::Permission::CONTROL_PLANE,
        )
        .await;
        let channel =
            tonic::transport::Endpoint::from_shared(served.grpc_url.clone())?.connect().await?;
        let mut control = ControlClient::new(admin_channel);
        let mut worker = WorkerClient::new(channel);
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
                &admin_bearer,
            ))
            .await?
            .into_inner();
        let paired = worker
            .pair(garimpo_worker::proto::PairRequest {
                pairing_token: issued.token,
                name: "uploader".to_owned(),
                target: Some(garimpo_worker::proto::WorkerTargetInput {
                    target: Some(
                        garimpo_worker::proto::worker_target_input::Target::X8664Linux(()),
                    ),
                }),
                hardware: Some(garimpo_worker::proto::WorkerHardware {
                    cpu_cores: 8,
                    memory_mib: 16_384,
                    disk_free_mib: 50_000,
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
                max_concurrency,
                accepting_work: true,
                budget: None,
                supports_budget_leasing: false,
            })
            .await?
            .into_inner();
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
                    default_labels: Vec::new(),
                    config_override_toml: None,
                    enabled: true,
                    cache_name: None,
                    create_only: false,
                    mode: None,
                    default_branch: None,
                },
                &admin_bearer,
            ))
            .await?
            .into_inner()
            .project
            .ok_or("no project")?;
        let look = served.look().await?;
        let (bearer, project_id) = (paired.bearer_token, project.id);
        Ok(Self { served, control, admin_bearer, worker, bearer, project_id, look })
    }

    fn authorized<T>(&self, message: T) -> tonic::Request<T> {
        bearer_request(message, &self.bearer)
    }

    async fn lease(&mut self) -> Result<Lease, Box<dyn std::error::Error>> {
        self.control
            .trigger_run(bearer_request(
                crate::proto::TriggerRunRequest {
                    project_id: self.project_id,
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
                        name: "logs".to_owned(),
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
                &self.admin_bearer,
            ))
            .await?;
        let request = self.authorized(garimpo_worker::proto::LeaseJobRequest {
            lease_ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            lane: None,
        });
        let assignment =
            self.worker.lease_job(request).await?.into_inner().assignment.ok_or("no lease")?;
        assert!(assignment.log_positions);
        let lease = Lease {
            job_id: assignment.job.ok_or("no job")?.id,
            id: assignment.lease_id,
            delivery: garimpo_worker::upload::Delivery::Once(RETRIES),
        };
        let request = self.authorized(garimpo_worker::proto::RenewLeaseRequest {
            job_id: lease.job_id,
            lease_id: lease.id,
            lease_ttl: None,
            mark_running: true,
        });
        self.worker.renew_lease(request).await?;
        Ok(lease)
    }

    async fn complete(&mut self, lease: &Lease) -> Result<(), tonic::Status> {
        let request = self.authorized(garimpo_worker::proto::CompleteJobRequest {
            job_id: lease.job_id,
            lease_id: lease.id,
            outcome: Some(garimpo_worker::proto::complete_job_request::Outcome::Succeeded(
                garimpo_worker::proto::JobSucceededInput { summary_markdown: None },
            )),
            stats: None,
            summary_json: None,
        });
        self.worker.complete_job(request).await.map(drop)
    }

    async fn store(
        &self,
        requests: garimpo_worker::upload::Requests,
    ) -> garimpo_worker::upload::Answer {
        let request = self.authorized(tokio_stream::iter(requests));
        self.worker.clone().stream_logs(request).await.map(tonic::Response::into_inner)
    }

    async fn upload(
        &self,
        lease: &Lease,
        faults: &[Fault],
        receiver: garimpo_worker::upload::Receiver,
    ) -> (garimpo_worker::upload::Uploaded, usize) {
        let mut attempts = 0;
        let uploaded = garimpo_worker::upload::pump(
            async |mut requests, _| {
                let fault = faults.get(attempts);
                attempts += 1;
                match fault {
                    None => return self.store(requests).await,
                    Some(Fault::BeforeStore) => {},
                    Some(Fault::AfterStore) => drop(self.store(requests).await?),
                    Some(Fault::AfterFirst(chunks)) => {
                        requests.truncate((*chunks).max(1));
                        self.store(requests).await.map(|_| ())?;
                    },
                }
                Err(tonic::Status::unknown("the change may or may not have been made"))
            },
            lease.job_id,
            lease.id,
            lease.delivery,
            receiver,
        )
        .await;
        (uploaded, attempts)
    }

    async fn stored(&self, lease: &Lease) -> Result<Vec<StoredChunk>, tokio_postgres::Error> {
        let rows = self
            .look
            .query(
                "SELECT lease_offset::bigint, stream::text, data::bytea
                   FROM job_log_chunks WHERE job_id = $1 ORDER BY seq",
                &[&lease.job_id],
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| StoredChunk { offset: row.get(0), stream: row.get(1), data: row.get(2) })
            .collect())
    }

    async fn log(&self, lease: &Lease) -> Result<String, Box<dyn std::error::Error>> {
        let chunks = self.stored(lease).await?;
        Ok(String::from_utf8(chunks.into_iter().flat_map(|chunk| chunk.data).collect())?)
    }
}

async fn queued(pieces: &[&str]) -> garimpo_worker::upload::Receiver {
    let (sender, receiver) = garimpo_worker::upload::channel();
    for piece in pieces {
        sender.send(garimpo_worker::upload::Stream::Stdout, piece.as_bytes().to_vec()).await;
    }
    receiver
}

#[tokio::test]
async fn log_receipt_times_survive_queueing_and_retry_in_the_stream_and_mcp()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start().await?;
    let lease = server.lease().await?;
    let (sender, receiver) = garimpo_worker::upload::channel();
    let stream = garimpo_worker::upload::Stream::Stdout;
    sender.send(stream, b"first\n".to_vec()).await;
    tokio::time::sleep(garimpo_worker::upload::FLUSH_EVERY * 2).await;
    sender.send(stream, b"last\n".to_vec()).await;
    drop(sender);
    let (uploaded, _) = server.upload(&lease, &[Fault::AfterStore], receiver).await;
    assert_eq!(uploaded.dropped_bytes, 0);
    server.complete(&lease).await?;

    let mut logs = server
        .control
        .stream_job_logs(bearer_request(
            crate::proto::StreamJobLogsRequest {
                job_id: lease.job_id,
                after_seq: None,
                follow: false,
            },
            &server.admin_bearer,
        ))
        .await?
        .into_inner();
    let mut times = Vec::new();
    while let Some(message) = logs.message().await? {
        let at = message.chunk.unwrap().received_at.unwrap();
        times.push(
            time::OffsetDateTime::from_unix_timestamp(at.seconds)?
                .replace_nanosecond(u32::try_from(at.nanos)?)?,
        );
    }
    assert_eq!(times.len(), 2);
    assert!(times[1] - times[0] >= time::Duration::milliseconds(500));

    let (pool, closer, _client) = super::mcp_tests::pool_of(&server.served.test_database).await;
    let token = super::mcp_tests::mint_writer(&pool, "log-times").await;
    let router = handlers::mcp::router(handlers::mcp::McpState::new(
        pool,
        std::sync::Arc::new(seal::testing::cipher()),
    ));
    let page = super::mcp_tests::tool_json(
        &super::mcp_tests::call_tool(
            &router,
            &token,
            "job_log",
            serde_json::json!({"job_id": lease.job_id.to_string(), "timestamps": true}),
        )
        .await,
    );
    assert_eq!(page["content"], "first\nlast\n");
    assert_eq!(page["timestamps"].as_array().unwrap().len(), 2);
    for (index, at) in times.iter().enumerate() {
        assert_eq!(
            page["timestamps"][index]["received_at"],
            at.format(&time::format_description::well_known::Rfc3339)?
        );
    }
    closer.close();
    Ok(())
}

#[tokio::test]
async fn a_chunk_is_stored_once_when_postgres_cancels_the_commit()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start().await?;
    server
        .look
        .batch_execute(
            "CREATE SEQUENCE commits;
             CREATE FUNCTION cancel_first_commit() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
               IF nextval('commits') = 1 THEN
                 RAISE EXCEPTION 'canceling statement' USING ERRCODE = 'query_canceled';
               END IF;
               RETURN NULL;
             END $$;
             CREATE CONSTRAINT TRIGGER cancel_first_commit AFTER INSERT ON job_log_chunks
               DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
               EXECUTE FUNCTION cancel_first_commit();",
        )
        .await?;
    let lease = server.lease().await?;

    let (uploaded, attempts) =
        server.upload(&lease, &[], queued(&["one line\n", "another\n"]).await).await;

    assert_eq!((uploaded.dropped_bytes, attempts), (0, 2));
    assert_eq!(server.log(&lease).await?, "one line\nanother\n");
    server.complete(&lease).await?;
    Ok(())
}

#[tokio::test]
async fn a_chunk_is_stored_once_whether_the_commit_was_lost_before_or_after_it()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start().await?;
    for fault in [Fault::BeforeStore, Fault::AfterStore] {
        let lease = server.lease().await?;
        let receiver = queued(&["same\n", "same\n"]).await;
        let (uploaded, attempts) = server.upload(&lease, &[fault], receiver).await;
        assert_eq!((uploaded.dropped_bytes, attempts), (0, 2), "{fault:?}");
        assert_eq!(server.log(&lease).await?, "same\nsame\n", "{fault:?}");
        server.complete(&lease).await?;
    }
    Ok(())
}

#[tokio::test]
async fn an_upload_that_fails_every_attempt_is_reported_in_the_log_only_if_it_was_lost()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start().await?;
    for (last, expected) in [
        (
            Fault::BeforeStore,
            "[garimpo-worker] 6 bytes of log were lost to a failed upload\nsecond\n",
        ),
        (Fault::AfterStore, "first\nsecond\n"),
    ] {
        let lease = server.lease().await?;
        let (sender, receiver) = garimpo_worker::upload::channel();
        let faults = [Fault::BeforeStore, Fault::BeforeStore, Fault::BeforeStore, last];
        let write = async move {
            let stdout = garimpo_worker::upload::Stream::Stdout;
            sender.send(stdout, b"first\n".to_vec()).await;
            tokio::time::sleep(garimpo_worker::upload::FLUSH_EVERY * 4).await;
            sender.send(stdout, b"second\n".to_vec()).await;
        };
        let ((uploaded, attempts), ()) =
            tokio::join!(server.upload(&lease, &faults, receiver), write);
        assert_eq!((uploaded.dropped_bytes, attempts), (6, 5), "{last:?}");
        assert_eq!(server.log(&lease).await?, expected, "{last:?}");
        server.complete(&lease).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_worker_without_positions_still_uploads() -> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start().await?;
    let lease = Lease {
        delivery: garimpo_worker::upload::Delivery::of_lease(false),
        ..server.lease().await?
    };
    for piece in ["same\n", "same\n"] {
        let (uploaded, attempts) = server.upload(&lease, &[], queued(&[piece]).await).await;
        assert_eq!((uploaded.dropped_bytes, attempts), (0, 1));
    }
    assert_eq!(server.log(&lease).await?, "same\nsame\n");
    assert!(server.stored(&lease).await?.iter().all(|chunk| chunk.offset.is_none()));
    Ok(())
}

#[tokio::test]
async fn an_undeclared_gap_and_a_different_overlap_are_refused()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start().await?;
    let lease = server.lease().await?;
    let chunk = |data, offset, lost_before| lease.chunk(data, offset, lost_before);
    server.store(chunk("stored", 0, 0)).await?;
    for (requests, code) in [
        (chunk("gap", 7, 0), tonic::Code::OutOfRange),
        (chunk("gap", 9, 2), tonic::Code::OutOfRange),
        (chunk("differs", 0, 0), tonic::Code::AlreadyExists),
        (chunk("ored", 2, 0), tonic::Code::AlreadyExists),
        (chunk("lost", 1, 2), tonic::Code::InvalidArgument),
        (chunk("huge", u64::MAX, 0), tonic::Code::InvalidArgument),
    ] {
        let status = server.store(requests.clone()).await.unwrap_err();
        assert_eq!(status.code(), code, "{requests:?}: {status}");
    }
    assert_eq!(server.store(chunk("stored", 0, 0)).await?.total_bytes, 6);
    assert_eq!(server.log(&lease).await?, "stored");
    Ok(())
}

#[derive(Debug, Clone)]
struct LogCase {
    pieces: Vec<(bool, Vec<u8>)>,
    faults: Vec<Fault>,
}

fn log_cases() -> impl proptest::strategy::Strategy<Value = LogCase> {
    use proptest::strategy::Strategy as _;
    let piece = || {
        let bytes = proptest::prop_oneof![
            400 => 1_usize..=8,
            1 => 60_000_usize..=140_000,
        ];
        (proptest::arbitrary::any::<bool>(), bytes, proptest::arbitrary::any::<bool>()).prop_map(
            |(stderr, bytes, newline)| (stderr, vec![if newline { b'\n' } else { b'.' }; bytes]),
        )
    };
    let fault = || {
        proptest::prop_oneof![
            proptest::strategy::Just(Fault::BeforeStore),
            proptest::strategy::Just(Fault::AfterStore),
            (1_usize..=512).prop_map(Fault::AfterFirst),
        ]
    };
    let losing = || {
        proptest::prop_oneof![
            proptest::strategy::Just(Fault::BeforeStore),
            (1_usize..=200).prop_map(Fault::AfterFirst),
        ]
    };
    let attempts = usize::try_from(RETRIES.attempts_max.get()).unwrap();
    let faults = proptest::prop_oneof![
        3 => proptest::collection::vec(fault(), 0..attempts),
        2 => proptest::collection::vec(losing(), attempts),
        1 => proptest::collection::vec(fault(), attempts..=2 * attempts),
    ];
    (proptest::collection::vec(piece(), 1..=2500), faults)
        .prop_map(|(pieces, faults)| LogCase { pieces, faults })
}

#[derive(Default)]
struct LogCoverage {
    recovered: usize,
    reported: usize,
    resumed: usize,
}

async fn check_log_case(
    server: &mut Server,
    case: LogCase,
    coverage: &mut LogCoverage,
) -> Result<(), Box<dyn std::error::Error>> {
    let lease = server.lease().await?;
    let written: Vec<(&str, u8)> = case
        .pieces
        .iter()
        .flat_map(|(stderr, data)| {
            let stream = if *stderr { "stderr" } else { "stdout" };
            data.iter().map(move |byte| (stream, *byte))
        })
        .collect();
    let (sender, receiver) = garimpo_worker::upload::channel();
    let write = async {
        for (stderr, data) in &case.pieces {
            let stream = if *stderr {
                garimpo_worker::upload::Stream::Stderr
            } else {
                garimpo_worker::upload::Stream::Stdout
            };
            sender.send(stream, data.clone()).await;
        }
        drop(sender);
    };
    let ((uploaded, attempts), ()) =
        tokio::join!(server.upload(&lease, &case.faults, receiver), write);

    let mut end = 0;
    let mut reported = 0;
    for chunk in server.stored(&lease).await? {
        let Some(offset) = chunk.offset else {
            assert_eq!(chunk.stream, "system");
            let line = String::from_utf8(chunk.data)?;
            let lost: usize = line
                .strip_prefix("[garimpo-worker] ")
                .and_then(|line| line.split(' ').next())
                .ok_or("not a notice")?
                .parse()?;
            end += lost;
            reported += lost;
            continue;
        };
        assert_eq!(usize::try_from(offset)?, end);
        for byte in chunk.data {
            assert_eq!((chunk.stream.as_str(), byte), written[end]);
            end += 1;
        }
    }
    let dropped = usize::try_from(uploaded.dropped_bytes)?;
    assert!(reported + (written.len() - end) <= dropped);
    if dropped == 0 {
        assert_eq!((end, reported), (written.len(), 0));
        coverage.recovered += usize::from(!case.faults.is_empty());
        coverage.resumed += usize::from(
            case.faults.iter().take(attempts).any(|f| matches!(f, Fault::AfterFirst(_))),
        );
    } else {
        coverage.reported += usize::from(reported > 0);
    }
    server.complete(&lease).await?;
    Ok(())
}

#[test]
fn random_failures_and_retries_leave_the_exact_log_with_every_loss_reported() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let config = proptest::test_runner::Config {
        cases: proptest::test_runner::Config::default().cases.div_ceil(4),
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    };
    let mut runner = proptest::test_runner::TestRunner::new(config);
    let coverage = std::cell::RefCell::new(LogCoverage::default());
    let server = std::cell::RefCell::new(runtime.block_on(Server::start()).unwrap());
    runner
        .run(&log_cases(), |case| {
            let mut server = server.borrow_mut();
            runtime
                .block_on(check_log_case(&mut server, case, &mut coverage.borrow_mut()))
                .map_err(|error| proptest::test_runner::TestCaseError::fail(error.to_string()))
        })
        .unwrap();
    let LogCoverage { recovered, reported, resumed } = coverage.into_inner();
    assert!(recovered > 0 && reported > 0 && resumed > 0, "{recovered} {reported} {resumed}");
}

mod wakes;
